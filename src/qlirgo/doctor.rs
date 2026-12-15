use serde_json::{Value, json};

use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{Files, FrozenSources};
use crate::tools;

use super::{FORMAT, project};

pub(super) fn inspect() -> Result<Report, Diagnostic> {
    let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    let mut checks = Vec::new();
    let mut diagnostics = Vec::new();
    for name in ["qlilint", "qlifmt", "qlidoc"] {
        let result = tools::inspect_version(name, &orchestrator).map(Some);
        #[cfg(unix)]
        tools::check_interruption()?;
        record(
            name,
            result,
            "Install all four executables from the same qlirgo release and retry qlirgo doctor.",
            &mut checks,
            &mut diagnostics,
        );
    }
    let native = if std::env::var_os("QLEISLI_KERNEL")
        .filter(|path| std::path::Path::new(path).is_file())
        .is_some()
    {
        probe_native(crate::adapter::check).map(|_| None)
    } else {
        Err(Diagnostic::error(
            "tool_missing",
            "tool",
            "QLEISLI_KERNEL must name an installed checker file.",
        ))
    };
    record(
        "native_checker",
        native,
        "Set QLEISLI_KERNEL to the matching Qleisli native checker. See the qlirgo installation guide.",
        &mut checks,
        &mut diagnostics,
    );
    orchestrator.verify()?;
    let mut report = Report::ok(
        FORMAT,
        "doctor",
        json!({
            "tool": orchestrator.to_value(),
            "checks": checks,
        }),
    );
    if !diagnostics.is_empty() {
        report.exit_code = 1;
        report.envelope.outcome = "error".into();
        report.envelope.diagnostics = diagnostics;
    }
    Ok(report)
}

pub(super) fn probe_native(
    check: impl FnOnce(&FrozenSources, &Files) -> Result<crate::adapter::CheckedSources, Diagnostic>,
) -> Result<crate::adapter::CheckedSources, Diagnostic> {
    let probe = FrozenSources::from_files(Files::from([(
        "probe.qli".into(),
        project::STARTER.as_bytes().to_vec(),
    )]))?;
    let configuration = Files::from([("Qlirgo.toml".into(), project::manifest_bytes("doctor"))]);
    check(&probe, &configuration)
}

fn record(
    name: &str,
    result: Result<Option<Value>, Diagnostic>,
    suggestion: &str,
    checks: &mut Vec<Value>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match result {
        Ok(tool) => checks.push(json!({"name": name, "status": "ready", "tool": tool})),
        Err(mut diagnostic) => {
            let status = match diagnostic.id.as_str() {
                "tool_missing" => "missing",
                "tool_incompatible" => "incompatible",
                _ => "failed",
            };
            checks.push(json!({"name": name, "status": status, "tool": null}));
            diagnostic.message = format!("{name}: {}", diagnostic.message);
            diagnostic.suggestion = Some(suggestion.into());
            diagnostics.push(diagnostic);
        }
    }
}
