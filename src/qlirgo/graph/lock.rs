//! Canonical, portable lock bytes. Reading a lock can only detect drift.
//! The checker never consumes a lock as a source or as prior evidence.
use super::super::{
    error,
    manifest::{Dependency, editor_artifact},
};
use super::resolve::Graph;
use crate::report::Diagnostic;
use crate::snapshot::{Files, InputDirectory, digest_files};
use qleisli::qrate_graph::{Binding, PROFILE, PROTOCOL};
use serde::Serialize;
use std::collections::BTreeMap;
use std::ffi::OsStr;

pub(super) const NAME: &str = "Qlirgo.lock";

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct Lock<'a> {
    schema_version: u32,
    root: &'a str,
    frontend: &'a str,
    frontend_image: &'a str,
    route: &'a str,
    native_checker: Option<String>,
    std_content_id: &'a str,
    profile: &'static str,
    protocol: &'static str,
    qrate: Vec<Selection<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct Selection<'a> {
    name: &'a str,
    version: &'a str,
    edition: &'a str,
    selected_manifest: &'a str,
    manifest_id: String,
    content_id: Option<&'a str>,
    instance_id: Option<&'a str>,
    dependencies: &'a BTreeMap<String, Dependency>,
}

pub(super) fn encode(graph: &Graph, binding: &Binding) -> Result<Vec<u8>, Diagnostic> {
    let mut qrate = Vec::new();
    for (name, node) in &graph.nodes {
        let selected = node.qrate.manifest();
        let labels: Files = node
            .qrate
            .files()
            .iter()
            .filter(|(k, _)| !k.contains('/'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let id = &binding.instances[name];
        let dep = name != &graph.root;
        qrate.push(Selection {
            name,
            version: &selected.qrate.version,
            edition: super::super::manifest::QLEISLI_EDITION,
            selected_manifest: node.qrate.manifest_label(),
            manifest_id: digest_files("qlirgo.manifests.v1", &labels),
            content_id: dep.then_some(node.qrate.input_id()),
            instance_id: dep.then_some(&id.instance_id),
            dependencies: &selected.dependencies,
        });
    }
    let lock = Lock {
        schema_version: 1,
        root: &graph.root,
        frontend: &binding.frontend,
        frontend_image: &binding.host_image,
        route: &binding.route,
        native_checker: binding.checker.as_ref().map(|id| format!("sha256:{id}")),
        std_content_id: &binding.std_id,
        profile: PROFILE,
        protocol: PROTOCOL,
        qrate,
    };
    toml::to_string(&lock)
        .map(String::into_bytes)
        .map_err(|e| error("lock_encoding", "qlirgo", e.to_string()))
}

pub(super) fn previous(dir: &InputDirectory) -> Result<Option<Vec<u8>>, Diagnostic> {
    dir.read_regular_if_exists(OsStr::new(NAME))
}

// Only the diagnostic compares a normalized view. Acceptance always checks
// the complete canonical lock bytes, including every derived instance ID.
fn changes(graph: &Graph, old: &toml::Table, new: &toml::Table) -> Result<String, Diagnostic> {
    let mut changed: Vec<_> = new
        .keys()
        .chain(old.keys().filter(|key| !new.contains_key(*key)))
        .filter(|key| *key != "qrate" && old.get(*key) != new.get(*key))
        .map(|k| k.to_owned())
        .collect();
    let semantic_change = changed
        .iter()
        .any(|key| matches!(key.as_str(), "frontend" | "std-content-id"));
    let tool_only = !changed.is_empty()
        && changed.iter().all(|key| {
            matches!(
                key.as_str(),
                "frontend" | "frontend-image" | "std-content-id" | "native-checker" | "route"
            ) && old.get(key).is_some_and(toml::Value::is_str)
                && new.get(key).is_some_and(toml::Value::is_str)
        });
    let previous = old.get("qrate").and_then(toml::Value::as_array);
    let rows = new.get("qrate").and_then(toml::Value::as_array);
    let same = |a: &toml::Value, b: &toml::Value| {
        if a == b {
            return true;
        }
        if !semantic_change || b.get("instance-id").is_none() {
            return false;
        }
        let valid_id = a
            .get("instance-id")
            .and_then(toml::Value::as_str)
            .and_then(|s| s.strip_prefix("sha256:"))
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()));
        valid_id
            && a.as_table().zip(b.as_table()).is_some_and(|(old, new)| {
                old.len() == new.len()
                    && new
                        .iter()
                        .all(|(key, value)| key == "instance-id" || old.get(key) == Some(value))
            })
    };
    if tool_only
        && previous.zip(rows).is_some_and(|(before, after)| {
            before.len() == after.len() && before.iter().zip(after).all(|(a, b)| same(a, b))
        })
    {
        let version = if old.get("frontend") != new.get("frontend") {
            format!(
                " Recorded with {}, checking with {}.",
                old["frontend"].as_str().unwrap_or_default().escape_debug(),
                new["frontend"].as_str().unwrap_or_default()
            )
        } else {
            String::new()
        };
        let mut diagnostic = error(
            "lock_toolchain",
            "qlirgo",
            format!(
                "{NAME} records the same graph with different checking tools ({}).{version} No locked local input changed.",
                changed.join(", ")
            ),
        );
        diagnostic.suggestion = Some("Use qlirgo check --trial to inspect this toolchain. Review it before running qlirgo lock --update.".into());
        return Err(diagnostic);
    }
    for node in rows.into_iter().flatten() {
        let before =
            previous.and_then(|rows| rows.iter().find(|row| row.get("name") == node.get("name")));
        if before.is_some_and(|a| same(a, node)) {
            continue;
        }
        let name = node["name"].as_str().unwrap_or("qrate");
        changed.push(name.into());
        // The lock has one digest per dependency, no historical file list.
        // Report candidates only for dependencies with changed content.
        if before.is_some_and(|row| row.get("content-id") != node.get("content-id"))
            && name != graph.root
        {
            let candidates = graph.nodes[name]
                .qrate
                .files()
                .keys()
                .filter(|label| editor_artifact(label))
                .take(3)
                .map(|label| format!("{label:?}"))
                .collect::<Vec<_>>();
            if !candidates.is_empty() {
                changed.push(format!(
                    "check captured artifacts in {name}: {}",
                    candidates.join(", ")
                ));
            }
        }
    }
    if changed.is_empty() {
        Ok("noncanonical lock or inventory".into())
    } else {
        Ok(changed.join(", "))
    }
}

pub(super) fn drift(graph: &Graph, previous: Option<&[u8]>, expected: &[u8]) -> Diagnostic {
    let mut d = if let Some(bytes) = previous {
        let parse = |b: &[u8]| {
            let text = std::str::from_utf8(b).ok()?;
            if crate::support::manifest::excessive_nesting(text).is_some() {
                return None;
            }
            text.parse::<toml::Table>().ok()
        };
        let reason = match (parse(bytes), parse(expected)) {
            (Some(old), Some(new)) => match changes(graph, &old, &new) {
                Ok(reason) => reason,
                Err(diagnostic) => return diagnostic,
            },
            _ => "invalid lock".into(),
        };
        error(
            "lock_drift",
            "qlirgo",
            format!("{NAME} differs from the selected graph ({reason})."),
        )
    } else {
        error(
            "lock_missing",
            "qlirgo",
            format!("The root qrate needs {NAME}."),
        )
    };
    let command = if previous.is_some() {
        "qlirgo lock --update"
    } else {
        "qlirgo lock"
    };
    d.suggestion = Some(format!(
        "Use qlirgo check --trial to inspect local edits. Use {command} to record the selected inputs."
    ).into());
    d
}

#[cfg(unix)]
pub(super) fn install(
    graph: &Graph,
    before: Option<&[u8]>,
    bytes: &[u8],
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    use crate::publication::{FileInstallError, install_file_at};
    use rustix::fs::{AtFlags, FileType, FlockOperation, flock, statat};
    let problem = |message: String| error("lock_write", "qlirgo", message);
    if bytes.len() as u64 > crate::snapshot::FILE_BYTES {
        return Err(error(
            "limit",
            "qlirgo",
            format!(
                "{NAME} would be {} bytes and exceed the 1 MiB input limit.",
                bytes.len()
            ),
        ));
    }
    if let Some(name) = &graph.lock_overlap {
        return Err(error(
            "lock_overlap",
            "qlirgo",
            format!(
                "{NAME} would change a captured input of dependency {name}. Move the consumer outside its declared roots."
            ),
        ));
    }
    let root = graph.nodes[&graph.root].qrate.held_directory();
    root.editable_root()?;
    let held = root.held_file()?;
    flock(&held, FlockOperation::NonBlockingLockExclusive).map_err(|e| problem(e.to_string()))?;
    let state = || {
        let stat = match statat(&held, NAME, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => stat,
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            Err(e) => return Err(problem(e.to_string())),
        };
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
            || stat.st_nlink != 1
            || stat.st_uid != rustix::process::geteuid().as_raw()
            || stat.st_mode & 0o222 == 0
        {
            return Err(problem(format!(
                "{NAME} must be a writable, singly linked file owned by this user."
            )));
        }
        #[allow(clippy::unnecessary_cast)]
        Ok(Some((
            stat.st_dev,
            stat.st_ino,
            (stat.st_mode & 0o777) as u32,
        )))
    };
    let expected = state()?;
    if expected.is_some() != before.is_some() {
        return Err(problem(format!("{NAME} changed during capture.")));
    }
    let _scope = crate::tools::ToolScope::enter()?;
    install_file_at(root, NAME, bytes, expected.map(|s| s.2), || {
        for node in graph.nodes.values() {
            node.qrate.held_directory().verify()?;
        }
        if state()? != expected || previous(root)?.as_deref() != before {
            return Err(problem(format!("{NAME} changed during capture.")));
        }
        verify()?;
        crate::tools::check_interruption()
    })
    .map_err(|failure| match failure {
        FileInstallError::BeforeInstall(d) => d,
        FileInstallError::Publication(e) => problem(e.to_string()),
    })
}

#[cfg(not(unix))]
pub(super) fn install(
    _: &Graph,
    _: Option<&[u8]>,
    _: &[u8],
    _: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    Err(error(
        "lock_write",
        "qlirgo",
        "Atomic lock installation requires a supported Unix host.",
    ))
}
