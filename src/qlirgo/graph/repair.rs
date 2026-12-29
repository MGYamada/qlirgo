//! Explicit, single-file effects after the lint engine regenerates a repair.
//! Only a path selected from the current captured qrate can reach this adapter.

use std::ffi::OsStr;
use std::path::Path;

use serde_json::json;

use super::{
    CapturedPolicy, Diagnostic, Graph, Report, ReviewOptions, ToolIdentity, error, inspect_review,
};
use crate::qlilint::review::repair::Plan;
use crate::snapshot::InputDirectory;

fn changed() -> Diagnostic {
    error(
        "stale_lint_repair",
        "qlirgo",
        "The repair input changed or is no longer editable. Preview again.",
    )
}

struct Target<'a> {
    staging: &'a InputDirectory,
    source: &'a InputDirectory,
    parent: InputDirectory,
    name: &'a str,
    original: (Vec<u8>, (u64, u64)),
}

impl<'a> Target<'a> {
    fn capture(graph: &'a Graph, path: &'a str) -> Result<Self, Diagnostic> {
        if graph.lock_overlap.is_some() || graph.nested_dependency {
            return Err(error(
                "repair_overlap",
                "qlirgo",
                "Repair requires a root source tree separate from dependency inputs.",
            ));
        }
        let root = &graph.nodes[&graph.root].qrate;
        let staging = root.held_directory();
        let source = root.held_source();
        staging.editable_root()?;
        source.editable_root()?;
        let local = path
            .strip_prefix(&format!("{}/", root.manifest().source.root))
            .ok_or_else(changed)?;
        let mut parts = local.split('/').rev();
        let name = parts.next().ok_or_else(changed)?;
        let mut parent = source.clone();
        for part in parts.rev() {
            parent = parent.child(OsStr::new(part))?;
        }
        parent.editable_root()?;
        let original = parent.read_regular_with_identity(OsStr::new(name))?;
        if root.sources().files().get(local) != Some(&original.0) {
            return Err(changed());
        }
        Ok(Self {
            staging,
            source,
            parent,
            name,
            original,
        })
    }

    #[cfg(unix)]
    fn install(
        &self,
        bytes: &[u8],
        confirm: impl FnOnce() -> Result<(), Diagnostic>,
    ) -> Result<(), Diagnostic> {
        use crate::publication::{FileInstallError, replace_file_from};
        use rustix::fs::{
            AtFlags, FileType, FlockOperation, Mode, OFlags, flock, fstat, openat, statat,
        };

        let source = self.source.held_file()?;
        flock(&source, FlockOperation::NonBlockingLockExclusive).map_err(|_| {
            error(
                "repair_lock",
                "qlirgo",
                "Cannot acquire an exclusive lock on the source directory.",
            )
        })?;
        let parent = self.parent.held_file()?;
        let requirement = |reason: &str| {
            error(
                "stale_lint_repair",
                "qlirgo",
                format!("Cannot repair {:?}. {reason}", self.name),
            )
        };
        let writable = openat(
            &parent,
            self.name,
            OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| requirement(&format!("The source must be writable. {e}")))?;
        let stat = fstat(&writable).map_err(|_| changed())?;
        #[allow(clippy::unnecessary_cast)] // Unix device and inode types differ.
        let identity = (stat.st_dev as u64, stat.st_ino as u64);
        if !matches!(FileType::from_raw_mode(stat.st_mode), FileType::RegularFile)
            || identity != self.original.1
        {
            return Err(changed());
        }
        if stat.st_uid != rustix::process::geteuid().as_raw() {
            return Err(requirement("The effective user must own the source file."));
        }
        if stat.st_nlink != 1 {
            return Err(requirement("The source must have exactly one hard link."));
        }
        if stat.st_mode & 0o222 == 0 {
            return Err(requirement("The source must be writable."));
        }
        #[allow(clippy::unnecessary_cast)] // Hosts use different mode types.
        let mode = (stat.st_mode & 0o777) as u32;
        let _scope = crate::tools::ToolScope::enter()?;
        replace_file_from(
            self.staging,
            &self.parent,
            self.name,
            bytes,
            mode,
            stat.st_gid,
            || {
                crate::tools::check_interruption()?;
                confirm()?;
                let current =
                    statat(&parent, self.name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| changed())?;
                if current.st_mode != stat.st_mode
                    || current.st_uid != stat.st_uid
                    || current.st_gid != stat.st_gid
                    || current.st_nlink != 1
                    || self
                        .parent
                        .read_regular_with_identity(OsStr::new(self.name))?
                        != self.original
                {
                    return Err(changed());
                }
                crate::tools::check_interruption()
            },
        )
        .map_err(|failure| match failure {
            FileInstallError::BeforeInstall(diagnostic) => diagnostic,
            FileInstallError::Publication(failure) => {
                error("repair_write", "qlirgo", failure.to_string())
            }
        })
    }

    #[cfg(not(unix))]
    fn install(
        &self,
        _: &[u8],
        _: impl FnOnce() -> Result<(), Diagnostic>,
    ) -> Result<(), Diagnostic> {
        Err(error(
            "repair_write",
            "qlirgo",
            "Atomic lint repair requires Unix.",
        ))
    }
}

pub(super) fn apply(
    graph: Graph,
    host: &ToolIdentity,
    mut options: ReviewOptions,
    lint_config: Option<&Path>,
    path: &Path,
    findings: &[String],
) -> Result<Report, Diagnostic> {
    let plan = Plan::capture(path)?;
    let before = inspect_review(&graph, host, &options)?;
    let Some(original) = &before.review else {
        // The ordinary compiler failure remains the authoritative diagnostic.
        return Ok(before.report);
    };
    let root = &graph.nodes[&graph.root].qrate;
    let proposal = plan.select(original, findings, root.files())?;
    let target = Target::capture(&graph, &proposal.path)?;
    let mut candidate = graph.recapture()?;
    candidate
        .nodes
        .get_mut(&graph.root)
        .ok_or_else(changed)?
        .qrate
        .with_repair(&proposal.path, &proposal.bytes)?;
    options.preview = false;
    let trial = inspect_review(&candidate, host, &options)?;
    let Some(next) = &trial.review else {
        return Ok(trial.report);
    };
    proposal.verify(original, next)?;
    let with_repair = |mut report: Report| {
        let result = report.envelope.result.as_mut().ok_or_else(changed)?;
        result["repair"] = json!({
            "status":"applied",
            "path":proposal.path,
            "finding_ids":findings,
            "original_input_id":root.input_id(),
            "candidate_input_id":candidate.nodes[&candidate.root].qrate.input_id(),
            "original_findings":original.findings.len(),
            "remaining_findings":next.findings.len(),
            "candidate_check":"passed",
            "candidate_lint":if next.denied() { "failed" } else { "passed" },
            "recheck":"passed",
            "relint":if report.exit_code == 0 { "passed" } else { "failed" }
        });
        super::bound_review(report)
    };
    // Check the full record budget, including selected IDs, before replacing.
    with_repair(trial.report)?;
    let confirm_policy = || {
        let current = lint_config.map(CapturedPolicy::capture).transpose()?;
        if current.as_ref().map(CapturedPolicy::id)
            != options.policy.as_ref().map(CapturedPolicy::id)
        {
            return Err(changed());
        }
        Ok(())
    };
    target.install(&proposal.bytes, || {
        graph.recapture()?;
        confirm_policy()?;
        before.checker.as_ref().ok_or_else(changed)?.verify()?;
        host.verify()
    })?;

    // From this point a failure must clearly state that replacement occurred.
    let verify_installed = || -> Result<Report, Diagnostic> {
        let installed = candidate.recapture()?;
        confirm_policy()?;
        let after = inspect_review(&installed, host, &options)?;
        let checked = after.review.as_ref().ok_or_else(changed)?;
        proposal.verify(original, checked)?;
        with_repair(after.report)
    };
    verify_installed().map_err(|problem| {
        error(
            "lint_postcheck",
            "qlirgo",
            format!(
                "Applied the repair to {:?}, but could not verify the resulting input. {}",
                proposal.path, problem.message
            ),
        )
    })
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::qlirgo::manifest;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn installation_rejects_late_file_replacement_edits_and_symlinks() {
        let original = b"fn sample(b: Bit) -> Bit { not not b }";
        for change in ["edit", "replace", "link"] {
            let home = tempfile::tempdir().unwrap();
            let root = home.path();
            let manifest = root.join("Qlirgo.toml");
            fs::write(&manifest, "schema-version=2\n[qrate]\nname=\"check\"\nversion=\"0.1.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[docs]\nroot=\"docs\"\n[tests]\nroot=\"tests\"\n").unwrap();
            for directory in ["src", "docs", "tests"] {
                fs::create_dir(root.join(directory)).unwrap();
            }
            let file = root.join("src/lib.qli");
            let other = root.join("another.qli");
            fs::write(&file, original).unwrap();
            fs::write(&other, original).unwrap();
            let graph = Graph::capture(manifest::capture_graph(Some(&manifest)).unwrap()).unwrap();
            let target = Target::capture(&graph, "src/lib.qli").unwrap();
            let outcome = target.install(b"fn sample(b: Bit) -> Bit { b }", || {
                match change {
                    "edit" => fs::write(&file, "later edit").unwrap(),
                    "replace" => fs::rename(&other, &file).unwrap(),
                    _ => {
                        fs::remove_file(&file).unwrap();
                        symlink(&other, &file).unwrap();
                    }
                }
                Ok(())
            });
            assert!(outcome.is_err());
            let expected: &[u8] = if change == "edit" {
                b"later edit"
            } else {
                original
            };
            assert_eq!(fs::read(&file).unwrap(), expected);
            if change == "link" {
                assert!(file.is_symlink());
                assert_eq!(fs::read(&other).unwrap(), original);
            }
            assert!(fs::read_dir(root).unwrap().all(|e| {
                !e.unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".qlirgo-stage-")
            }));
        }
    }
}
