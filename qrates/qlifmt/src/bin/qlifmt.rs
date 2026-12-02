use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let json = qlifmt_engine::support::report::json_requested(&args);
    let mut report = qlifmt_engine::run(&args);
    if !json && report.envelope.command == "fmt-buffer" {
        let result = report.envelope.result.as_ref();
        if !result.is_some_and(|value| value["check"] == true) {
            if let Some(text) = result.and_then(|value| value["formatted"].as_str()) {
                return match io::stdout().lock().write_all(text.as_bytes()) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("Could not write formatted source: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
            report.envelope.result = None;
        }
    }
    qlifmt_engine::support::report::emit(report, json)
}
