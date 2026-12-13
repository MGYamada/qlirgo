//! Qrate operation boundary: parse a legal request, execute it, and report.

use std::ffi::OsString;

use crate::report::{Diagnostic, Report};

mod build;
mod cli;
mod doctest;
mod doctor;
mod environment;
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

fn error(id: &str, category: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(id, category, message)
}

/// Run a qlirgo command using arguments without the executable name.
pub fn run(args: &[OsString]) -> Report {
    run_request(args, |request| {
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
    })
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
    report.envelope.version = 2;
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
