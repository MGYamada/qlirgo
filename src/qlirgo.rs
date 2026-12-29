//! Qrate operation boundary: parse a legal request, execute it, and report.

use std::ffi::OsString;

use crate::report::{Diagnostic, Report};

mod build;
mod cli;
mod doctest;
mod doctor;
mod environment;
mod graph;
mod manifest;
mod operations;
mod project;
#[cfg(unix)]
#[doc(hidden)]
pub mod qualification;
mod request;
mod subject;
mod version;

const FORMAT: &str = "qlirgo.result";
const RESULT_VERSION: u32 = 2;

fn error(id: &str, category: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(id, category, message)
}

// qleisli-tooling 0.3.2 can resolve QLEISLI_KERNEL again while explaining a
// rejected contract, even when the caller passed an explicit kernel. Keep it
// absent for the whole operation. Never mutate an embedding process's environment.
#[cfg(unix)]
fn isolate_checker(request: &request::Request, args: &[OsString]) -> Result<(), Diagnostic> {
    use request::{QrateOperation, Request};
    use std::os::unix::process::CommandExt;

    let Some(checker) = std::env::var_os("QLEISLI_KERNEL").filter(|path| !path.is_empty()) else {
        return Ok(());
    };
    let document = match request {
        Request::DocumentTest(_) => true,
        Request::Doctor
        | Request::Qrate {
            operation: QrateOperation::Check | QrateOperation::Trial | QrateOperation::Lock { .. },
            ..
        } if qualification::installed::qualified_cli()? => false,
        _ => return Ok(()),
    };
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let image = std::path::PathBuf::from("/proc/self/exe");
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let image = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|failure| crate::executable::identity_error(failure.to_string()))?;
    if crate::snapshot::digest_path(&image)? != crate::executable::running_digest()? {
        return Err(crate::executable::identity_error(
            "Cannot re-enter the running qlirgo image.",
        ));
    }
    let mut isolated = std::process::Command::new(image);
    isolated.args(args).env_remove("QLEISLI_KERNEL");
    if document {
        // exec preserves the PID. Keep the explicit input separate from the
        // linked checker's environment lookup and capture it only for examples.
        isolated.env(doctest::checker_handoff(), checker);
    }
    Err(crate::executable::identity_error(format!(
        "Cannot isolate the checker environment: {}",
        isolated.exec()
    )))
}

/// Process entry point for the qlirgo binary. May replace the current process.
#[doc(hidden)]
pub fn run_cli(args: &[OsString]) -> Report {
    run_request(args, |request| {
        #[cfg(unix)]
        if let request::Request::QualificationTrial {
            directory,
            control_sha256,
        } = request
        {
            crate::tools::install_cli_handlers()?;
            return qualification::operator::run(directory, control_sha256);
        }
        #[cfg(unix)]
        isolate_checker(request, args)?;
        #[cfg(unix)]
        if matches!(
            request,
            request::Request::Doctor
                | request::Request::Qrate {
                    operation: request::QrateOperation::Lock { .. },
                    ..
                }
                | request::Request::Lint { .. }
                | request::Request::Format { .. }
                | request::Request::Document { .. }
                | request::Request::DocumentTest(_)
        ) {
            crate::tools::install_cli_handlers()?;
        }
        dispatch(request)
    })
}

/// Run a qlirgo command using arguments without the executable name.
pub fn run(args: &[OsString]) -> Report {
    run_request(args, dispatch)
}

fn dispatch(request: &request::Request) -> Result<Report, Diagnostic> {
    let binding = option_env!("QLIRGO_INSTALLED_PAIR");
    #[cfg(unix)]
    {
        qualification::installed::execute(request, binding)
    }
    #[cfg(not(unix))]
    {
        if binding.is_some() {
            Err(error(
                "pair_qualification",
                "tool",
                "installed pairs require Unix",
            ))
        } else {
            operations::execute(request)
        }
    }
}

fn run_request(
    args: &[OsString],
    execute: impl FnOnce(&request::Request) -> Result<Report, Diagnostic>,
) -> Report {
    let mut report = match cli::parse(args) {
        Ok(request) => execute(&request)
            .unwrap_or_else(|diagnostic| Report::fail(FORMAT, request.name(), diagnostic, 1)),
        Err(diagnostic) => Report::fail(FORMAT, "usage", diagnostic, 2),
    };
    // Only qlirgo's envelope evolves; shared/standalone child schemas stay at 1.
    report.envelope.version = RESULT_VERSION;
    report
}

#[cfg(test)]
mod envelope_tests {
    use super::*;

    #[test]
    fn qlirgo_only_finalizes_version_two_on_success_and_early_error() {
        for args in [
            vec![OsString::from("--help")],
            vec![OsString::from("--bad-option")],
        ] {
            let report = run(&args);
            assert_eq!(report.envelope.format, FORMAT);
            assert_eq!(report.envelope.version, 2);
        }
        assert_eq!(
            Report::ok("qlilint.result", "help", serde_json::json!({}))
                .envelope
                .version,
            1
        );
    }
}
