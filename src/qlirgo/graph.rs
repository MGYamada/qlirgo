//! Offline qrate selection, lock effects and the bound ordinary graph report.
mod lock;
mod nested;
mod repair;
mod resolve;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use qleisli::interchange::native::Kernel;
use serde_json::{Value, json};

use super::{
    FORMAT, environment::EffectiveStd, error, manifest::CapturedQrate, request::QrateOperation,
};
use crate::qlilint::review::{Review, baseline::Baseline};
use crate::qlilint_engine::policy::CapturedPolicy;
use crate::report::{Diagnostic, Location, Report, ToolIdentity};
use qleisli::qrate_graph::{self, Binding, FrozenGraph};
use resolve::Graph;

pub(super) struct Selection<'a> {
    pub(super) path: &'a Path,
    pub(super) sha256: &'a str,
    pub(super) route: Value,
}

fn run_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

struct Checker {
    path: PathBuf,
    digest: String,
}

impl Checker {
    fn select(selection: Option<&Selection<'_>>) -> Result<Self, Diagnostic> {
        let wrong = || {
            error(
                "checker_identity",
                "tool",
                "Select a matching Qleisli native checker with QLEISLI_KERNEL or a qualified installation.",
            )
        };
        let path = Kernel::select_executable(selection.map(|s| s.path)).map_err(|_| wrong())?;
        let path = std::fs::canonicalize(path).map_err(|_| wrong())?;
        if !path.is_file() {
            return Err(wrong());
        }
        let digest =
            crate::executable::digest_file(std::fs::File::open(&path).map_err(|_| wrong())?)?;
        if selection.is_some_and(|s| s.path != path || s.sha256 != digest) {
            return Err(wrong());
        }
        Ok(Self { path, digest })
    }
    fn verify(&self) -> Result<(), Diagnostic> {
        if crate::snapshot::digest_path(&self.path)? != self.digest {
            return Err(error(
                "checker_identity",
                "tool",
                "The native checker changed during this operation.",
            ));
        }
        Ok(())
    }
}

fn relative_source(base: &std::path::Path, file: &std::path::Path) -> std::path::PathBuf {
    let base_components: Vec<std::path::Component<'_>> = base.components().collect();
    let file_components: Vec<std::path::Component<'_>> = file.components().collect();
    let mut common = 0;
    while common < base_components.len()
        && common < file_components.len()
        && base_components[common] == file_components[common]
    {
        common += 1;
    }
    let mut result = std::path::PathBuf::new();
    for _ in common..base_components.len() {
        result.push("..");
    }
    for component in &file_components[common..] {
        result.push(component.as_os_str());
    }
    result
}

fn diagnostic(failure: qrate_graph::Failure, graph: &Graph, result: &mut Value) -> Diagnostic {
    let mut d = error(failure.class, "compiler", failure.message);
    if let Some(p) = failure.primary {
        let node = &graph.nodes[&p.instance];
        let chain = &node.chain;
        let file = node.qrate.directory().join(&p.source.path);
        let relative = relative_source(graph.nodes[&graph.root].qrate.directory(), &file);
        let path = p.source.path.to_string_lossy().into_owned();
        d.primary = Some(Box::new(Location {
            path: relative.to_string_lossy().into_owned(),
            start: p.source.span.start,
            end: p.source.span.end,
            line: p.source.line,
            column: p.source.column,
        }));
        d.message = format!("{} ({}): {}", chain.join(" -> "), p.module, d.message);
        result["graph"]["failure"] = json!({
            "class": d.id,
            "instance": p.instance,
            "module": p.module,
            "path": path,
            "chain": chain,
            "primary": d.primary
        });
    }
    d
}

fn coverage(graph: &Graph, binding: &Binding) -> Result<Value, Diagnostic> {
    let mismatch = || {
        error(
            "graph_binding",
            "tool",
            "The checked input or module inventory differs from the captured qrate graph.",
        )
    };
    if binding.instances.len() != graph.nodes.len() || binding.root != graph.root {
        return Err(mismatch());
    }
    let mut instances = serde_json::Map::new();
    for (name, node) in &graph.nodes {
        let q = &node.qrate;
        let id = binding.instances.get(name).ok_or_else(mismatch)?;
        let prefix = format!("{}/", q.manifest().source.root);
        if id.input_id != q.input_id()
            || id.manifest_label != q.manifest_label()
            || id.modules.len() != q.sources().count()
            || id.modules.iter().any(|(module, path)| {
                let Some(local) = path.strip_prefix(&prefix) else {
                    return true;
                };
                local != format!("{}.qli", module.replace("::", "/"))
                    || q.sources().files().get(local) != q.files().get(path)
            })
        {
            return Err(mismatch());
        }
        let mut edges = serde_json::Map::new();
        for (alias, edge) in &node.edges {
            let target = binding.instances.get(&edge.target).ok_or_else(mismatch)?;
            edges.insert(
                alias.clone(),
                json!({
                    "target": edge.target,
                    "instance_id": target.instance_id
                }),
            );
        }
        instances.insert(
            name.clone(),
            json!({
                "instance_id": id.instance_id,
                "version": q.manifest().qrate.version,
                "input_id": id.input_id,
                "selected_manifest": id.manifest_label,
                "source_id": q.sources().source_id(),
                "configuration_id": id.configuration_id,
                "modules": id.modules,
                "direct": edges
            }),
        );
    }
    Ok(instances.into())
}

pub(super) fn has_lock(qrate: &CapturedQrate) -> Result<bool, Diagnostic> {
    // Selecting the graph path must never open the lock, even for a trial
    // after removing the final dependency.
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, statat};
        let held = qrate.held_directory().held_file()?;
        match statat(&held, lock::NAME, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => Ok(true),
            Err(rustix::io::Errno::NOENT) => Ok(false),
            Err(e) => Err(error("input", "qlirgo", e.to_string())),
        }
    }
    #[cfg(not(unix))]
    Ok(lock::previous(qrate.held_directory())?.is_some())
}

pub(super) fn execute(
    root: CapturedQrate,
    operation: QrateOperation,
    selected: Option<&Selection<'_>>,
    orchestrator: &ToolIdentity,
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Result<Report, Diagnostic> {
    let graph = Graph::capture(root)?;
    Ok(inspect(&graph, operation, selected, orchestrator, verify, None)?.report)
}

struct Inspection {
    report: Report,
    review: Option<Review>,
    checker: Option<Checker>,
}

impl From<Report> for Inspection {
    fn from(report: Report) -> Self {
        Self {
            report,
            review: None,
            checker: None,
        }
    }
}

struct ReviewOptions {
    root_only: bool,
    policy: Option<CapturedPolicy>,
    deny_warnings: bool,
    baseline: Option<Baseline>,
    deny_new_warnings: bool,
    preview: bool,
}

pub(super) fn review(
    root: CapturedQrate,
    selection: &super::request::ReviewSelection,
    lint_config: Option<&Path>,
    deny_warnings: bool,
) -> Result<Report, Diagnostic> {
    use super::request::ReviewAction;
    let host = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    let graph = Graph::capture(root)?;
    let options = ReviewOptions {
        root_only: selection.root_only,
        policy: lint_config.map(CapturedPolicy::capture).transpose()?,
        deny_warnings,
        baseline: selection
            .baseline
            .as_deref()
            .map(Baseline::capture)
            .transpose()?,
        deny_new_warnings: selection.deny_new_warnings,
        preview: !matches!(selection.action, ReviewAction::Inspect),
    };
    if let ReviewAction::Apply { path, findings } = &selection.action {
        return repair::apply(graph, &host, options, lint_config, path, findings);
    }
    Ok(inspect_review(&graph, &host, &options)?.report)
}

fn inspect_review(
    graph: &Graph,
    host: &ToolIdentity,
    options: &ReviewOptions,
) -> Result<Inspection, Diagnostic> {
    inspect(
        graph,
        QrateOperation::Trial,
        None,
        host,
        ToolIdentity::verify,
        Some(options),
    )
}

fn inspect(
    graph: &Graph,
    operation: QrateOperation,
    selected: Option<&Selection<'_>>,
    orchestrator: &ToolIdentity,
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
    review: Option<&ReviewOptions>,
) -> Result<Inspection, Diagnostic> {
    let command = if review.is_some() {
        "lint-review"
    } else {
        operation.name()
    };
    let root = &graph.nodes[&graph.root].qrate;
    let total = graph
        .nodes
        .values()
        .map(|node| node.qrate.sources().count())
        .sum::<usize>();
    let tool = orchestrator.to_value();
    let std = EffectiveStd::capture(&tool)?;
    let std_id = std.value()["std"]["content_id"]
        .as_str()
        .ok_or_else(|| error("std_identity", "tool", "Missing bundled std identity."))?;
    let checker = (total > 0).then(|| Checker::select(selected)).transpose()?;
    let run = run_id();
    let request = FrozenGraph {
        run: &run,
        host_image: tool["executable_sha256"]
            .as_str()
            .ok_or_else(|| error("tool_identity", "tool", "Missing frontend image."))?,
        route: selected
            .and_then(|s| s.route.as_str())
            .unwrap_or("developer"),
        root: &graph.root,
        instances: graph.inputs(),
        frontend: crate::QLEISLI_VERSION,
        std_id,
        checker: checker
            .as_ref()
            .map(|c| c.digest.trim_start_matches("sha256:")),
    };
    let expected = request
        .bind()
        .map_err(|e| error(e.class, "qlirgo", e.message))?;
    let instances = coverage(graph, &expected)?;
    let bytes = lock::encode(graph, &expected)?;
    let mode = match operation {
        QrateOperation::Trial => "trial",
        QrateOperation::Lock { .. } => "lock",
        _ => "locked",
    };
    let mut result = json!({
        "input_id": root.input_id(),
        "source_id": root.sources().source_id(),
        "source_count": total,
        "source_configuration_id": expected.instances[&graph.root].configuration_id,
        "effective_std": std.value(),
        "tool": tool,
        "native_decisions": null,
        "qleisli_check": {"status": "not_run"},
        "graph": {
            "root": graph.root,
            "mode": mode,
            "run_id": run,
            "request_id": expected.request_id,
            "subject_id": expected.subject_id,
            "instances": instances,
            "root_source_count": root.sources().count(),
            "profile": qrate_graph::PROFILE,
            "protocol": qrate_graph::PROTOCOL,
            "frontend": expected.frontend,
            "std_id": std_id,
            "checker_sha256": checker.as_ref().map(|c| &c.digest),
            "route": expected.route,
            "lockfile": lock::NAME,
            "lock_schema": 1,
            "source_preservation_verified": false
        }
    });
    let confirm = || {
        if let Some(checker) = &checker {
            checker.verify()?;
        }
        verify(orchestrator)
    };
    if !matches!(operation, QrateOperation::Trial) {
        let previous = lock::previous(root.held_directory())?;
        let changed = previous.as_deref() != Some(bytes.as_slice());
        if let QrateOperation::Lock { update } = operation {
            if changed && previous.is_some() && !update {
                return Err(lock::drift(graph, previous.as_deref(), &bytes));
            }
            if changed {
                lock::install(graph, previous.as_deref(), &bytes, confirm)?;
            } else {
                confirm()?;
            }
            result["qleisli_check"]["reason"] = json!("lock_only");
            result["graph"]["lock_changed"] = json!(changed);
            return Ok(Report::ok(FORMAT, command, result).into());
        }
        if changed {
            return Err(lock::drift(graph, previous.as_deref(), &bytes));
        }
    }
    let report = qrate_graph::check_graph(&request, checker.as_ref().map(|c| c.path.as_path()));
    confirm()?;
    let report = match report {
        Ok(report) => report,
        Err(failure) => {
            let diagnostic = diagnostic(failure, graph, &mut result);
            result["qleisli_check"] = json!({"status":"failed","reason":"compiler_error"});
            let mut failed = Report::fail(FORMAT, command, diagnostic, 1);
            failed.envelope.result = Some(result);
            return Ok(failed.into());
        }
    };
    if report.binding() != &expected || report.ordinary().is_some() != (total > 0) {
        return Err(error(
            "graph_binding",
            "tool",
            "Mismatched graph report or missing ordinary checks.",
        ));
    }
    result["graph"]["origins"] = json!(report.origins());
    if let Some(ordinary) = report.ordinary() {
        let native = ordinary.native_decisions();
        let paths = native.checker_paths().collect::<Vec<_>>();
        if !native.complete()
            || native.decisions() == 0
            || checker.as_ref().is_none_or(|c| paths != [c.path.as_path()])
        {
            return Err(error(
                "graph_binding",
                "tool",
                "Unaccounted graph decisions.",
            ));
        }
        result["native_decisions"] = json!({
            "checker_identity": "sha256",
            "checker_paths": paths,
            "count": native.decisions(),
            "requests_checked": native.requests_checked(),
            "complete": native.complete(),
            "entry_request_checked": ordinary.entry_request_checked(),
            "concrete_ir_roots": {
                "local": ordinary.concrete_local_roots(),
                "bundled": ordinary.concrete_bundled_roots()
            },
            "source_preservation_verified": false
        });
        result["qleisli_check"] = json!({"status":"passed","reason":null});
    } else {
        result["qleisli_check"] = json!({"status":"not_run","reason":"no_sources"});
    }
    if let Some(options) = review {
        let review = crate::qlilint::review::analyze(
            &request,
            &report,
            options.policy.as_ref(),
            options.baseline.as_ref(),
            crate::qlilint::review::Options {
                root_only: options.root_only,
                deny_warnings: options.deny_warnings,
                deny_new_warnings: options.deny_new_warnings,
                preview: options.preview,
            },
        )?;
        orchestrator.verify()?;
        let report = review_report(graph, result, &review)?;
        return Ok(Inspection {
            report,
            review: Some(review),
            checker,
        });
    }
    Ok(Report::ok(FORMAT, command, result).into())
}

fn review_report(graph: &Graph, mut result: Value, review: &Review) -> Result<Report, Diagnostic> {
    let root = graph.nodes[&graph.root].qrate.directory();
    let mut diagnostics = Vec::new();
    let mut paths = std::collections::BTreeMap::<_, std::collections::BTreeMap<_, _>>::new();
    for finding in &review.findings {
        let owner = &graph.nodes[&finding.owner].qrate;
        let mut primary = finding.primary.clone();
        let file = owner.directory().join(&primary.path);
        primary.path = relative_source(root, &file)
            .to_str()
            .ok_or_else(|| error("input", "qlirgo", "Review paths must be UTF-8."))?
            .to_owned();
        paths
            .entry(&finding.owner)
            .or_default()
            .insert(&finding.module, primary.path.clone());
        diagnostics.push(Diagnostic {
            id: finding.rule.into(),
            category: "lint".into(),
            severity: finding.severity.clone(),
            primary: Some(Box::new(primary)),
            message: finding.message.clone(),
            suggestion: Some(finding.next_action.clone().into()),
        });
    }
    let denied = review.denied();
    result["review"] = json!(review);
    result["review"]["diagnostic_paths"] = json!(paths);
    let mut report = Report::ok(FORMAT, "lint-review", result);
    report.envelope.diagnostics = diagnostics;
    if denied {
        report.envelope.outcome = "error".into();
        report.exit_code = 1;
    }
    bound_review(report)
}

fn bound_review(mut report: Report) -> Result<Report, Diagnostic> {
    Baseline::bind_report(&mut report.envelope)?;
    if serde_json::to_vec(&report.envelope)
        .map_or(true, |bytes| bytes.len() >= crate::snapshot::TOTAL_BYTES)
    {
        return Err(error(
            "review_limit",
            "tool",
            "The lint review exceeds the 16 MiB record limit.",
        ));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qlirgo::{manifest, project};
    use std::fs;

    fn project_graph(home: &Path) -> Graph {
        for name in ["app", "lib"] {
            let dir = home.join(name);
            for root in ["src", "docs", "tests"] {
                fs::create_dir_all(dir.join(root)).unwrap();
            }
            let mut bytes = project::manifest_bytes(name);
            if name == "app" {
                bytes.extend_from_slice(b"\n[dependencies]\nlib = { path = \"../lib\" }\n");
            }
            fs::write(dir.join("Qlirgo.toml"), bytes).unwrap();
        }
        fs::write(home.join("lib/src/api.qli"), project::STARTER).unwrap();
        fs::write(
            home.join("app/src/main.qli"),
            "pub unitary fn pass(q: Q<Bit>) -> Q<Bit> { @lib::api::identity(q) }",
        )
        .unwrap();
        Graph::capture(manifest::capture_graph(Some(&home.join("app/Qlirgo.toml"))).unwrap())
            .unwrap()
    }

    #[test]
    fn checker_consumes_the_frozen_graph_and_rejects_rebound_inputs() {
        let home = tempfile::tempdir().unwrap();
        let graph = project_graph(home.path());
        let std_id = qrate_graph::linked_std_id().unwrap();
        let image = crate::executable::running_digest().unwrap();
        let mut request = FrozenGraph {
            root: "app",
            run: "first",
            host_image: &image,
            route: "developer",
            instances: graph.inputs(),
            frontend: crate::QLEISLI_VERSION,
            std_id: &std_id,
            checker: Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        };
        let original = request.bind().unwrap();
        let mut wrong = original.clone();
        wrong.instances.get_mut("lib").unwrap().modules.clear();
        assert!(coverage(&graph, &wrong).is_err());
        wrong = original.clone();
        wrong.instances.get_mut("lib").unwrap().input_id.clear();
        assert!(coverage(&graph, &wrong).is_err());
        request
            .instances
            .get_mut("app")
            .unwrap()
            .direct
            .get_mut("lib")
            .unwrap()
            .target = "app".into();
        assert!(request.bind().is_err());
        request.instances = graph.inputs();
        request.std_id = "different";
        assert!(request.bind().is_err());
        request.std_id = &std_id;
        request.run = "second";
        assert_ne!(request.bind().unwrap(), original);
        if std::env::var_os("QLEISLI_KERNEL").is_none_or(|x| x.is_empty()) {
            return;
        }
        let checker = Checker::select(None).unwrap();
        let error = qrate_graph::check_graph(&request, Some(&checker.path)).unwrap_err();
        assert_eq!(error.class, "checker_identity");
        request.checker = checker.digest.strip_prefix("sha256:");
        let expected = request.bind().unwrap();
        fs::write(home.path().join("app/Qlirgo.toml"), "invalid").unwrap();
        fs::write(home.path().join("lib/src/api.qli"), "invalid").unwrap();
        fs::write(home.path().join("app/src/extra.qli"), "invalid").unwrap();
        let accepted = qrate_graph::check_graph(&request, Some(&checker.path)).unwrap();
        assert_eq!(accepted.binding(), &expected);
        assert!(accepted.ordinary().unwrap().native_decisions().complete());
        assert_eq!(
            accepted.origins()["app::main::@lib::api::identity"],
            "lib::api::identity"
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_preinstall_validation_preserves_previous_bytes() {
        let home = tempfile::tempdir().unwrap();
        let graph = project_graph(home.path());
        let path = home.path().join("app/Qlirgo.lock");
        fs::write(&path, b"old capture").unwrap();
        let fail = || Err(error("tool_identity", "tool", "host changed"));
        let result = lock::install(&graph, Some(b"old capture"), b"replacement", fail);
        assert_eq!(result.unwrap_err().id, "tool_identity");
        assert_eq!(fs::read(&path).unwrap(), b"old capture");
        assert!(lock::install(&graph, Some(b"stale capture"), b"replacement", || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old capture");
    }
}
