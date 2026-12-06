//! Run only explicitly selected documentation examples through the linked checker and simulator.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use qleisli::edition::Edition;
use qleisli::frontend::compile::ParsedProgram;
use qleisli::frontend::project::{SourcePolicy, read_source_file};
use qleisli::interchange::native::Kernel;
use qleisli::sim::{SimulationLimits, run_closed};
use serde::Serialize;
use serde_json::json;

use crate::qlidoc_engine::examples::extract_document;
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{Files, FrozenSources, digest_files, portable_relative};
use crate::support::document_examples::{
    Example, Expectation, MAX_BITS, MAX_INPUT_MODULES, MAX_OUTCOMES, TOLERANCE, module_name,
    normalized,
};
use crate::support::source::capture_markdown;
use crate::tools::SelectedExecutable;

use super::environment::EffectiveStd;
use super::request::DocumentTestSelection;
use super::{FORMAT, manifest};

impl Expectation {
    pub fn matches(&self, observed: &BTreeMap<String, f64>) -> bool {
        match self {
            Self::Bits { bits } => observed.len() == 1 && observed.contains_key(bits),
            Self::Distribution { probabilities } => {
                probabilities.len() == observed.len()
                    && probabilities.iter().all(|(bits, expected)| {
                        observed
                            .get(bits)
                            .is_some_and(|p| (p - expected).abs() <= TOLERANCE)
                    })
            }
        }
    }
}

const COMMAND: &str = "doc-test";
const EXAMPLE_MANIFEST: &[u8] = b"schema-version = 2\n[qrate]\nname = \"documentation-example\"\nversion = \"0.1.0\"\nedition = \"2026\"\n[source]\nroot = \"src\"\n[tests]\nroot = \"tests\"\n[docs]\nroot = \"docs\"\n";
const SIMULATION: SimulationLimits = SimulationLimits {
    max_qubits: 16,
    max_components: MAX_OUTCOMES,
    max_amplitude_cells: 1 << 20,
    max_execution_steps: 1_000_000,
};

struct Suite {
    documents: Files,
    local: Files,
    configuration: Files,
    manifest_paths: BTreeMap<String, String>,
    source_root: Option<String>,
}

impl Suite {
    fn capture(selection: &DocumentTestSelection) -> Result<Self, Diagnostic> {
        match selection {
            DocumentTestSelection::File(path) => Ok(Self {
                documents: capture_markdown(path)?,
                local: Files::new(),
                configuration: Files::from([("Qlirgo.toml".into(), EXAMPLE_MANIFEST.to_vec())]),
                manifest_paths: BTreeMap::new(),
                source_root: None,
            }),
            DocumentTestSelection::Qrate { manifest } => {
                let qrate = manifest::capture(manifest.as_deref())?;
                let configuration = qrate.source_configuration();
                let docs = &qrate.manifest().docs.root;
                let source_root = &qrate.manifest().source.root;
                // Configuration capture prefers the canonical spelling and can
                // stage either original name under it.
                let manifest_paths = configuration
                    .keys()
                    .filter_map(|label| {
                        crate::support::manifest::NAMES
                            .iter()
                            .map(|name| {
                                let path = Path::new(label).with_file_name(name);
                                format!("{source_root}/{}", path.display())
                            })
                            .find(|path| qrate.files().contains_key(path))
                            .map(|path| (label.clone(), path))
                    })
                    .collect();
                Ok(Self {
                    documents: qrate
                        .documentation_markdown()
                        .into_iter()
                        .map(|(label, bytes)| (format!("{docs}/{label}"), bytes))
                        .collect(),
                    local: qrate.sources().files().clone(),
                    configuration,
                    manifest_paths,
                    source_root: Some(source_root.clone()),
                })
            }
        }
    }
}

#[derive(Serialize)]
struct Observation<'a> {
    id: &'a str,
    entry: &'a str,
    document: &'a str,
    line: usize,
    expected: &'a Expectation,
    source_id: Option<String>,
    verification: &'static str,
    execution: &'static str,
    comparison: &'static str,
    observed: Option<BTreeMap<String, f64>>,
}

impl<'a> Observation<'a> {
    fn new(example: &'a Example) -> Self {
        Self {
            id: &example.id,
            entry: &example.entry,
            document: &example.location.path,
            line: example.location.line,
            expected: &example.expected,
            source_id: None,
            verification: "not_run",
            execution: "not_run",
            comparison: "not_run",
            observed: None,
        }
    }
}

pub(super) fn execute(selection: &DocumentTestSelection) -> Result<Report, Diagnostic> {
    let suite = Suite::capture(selection)?;
    let mut examples = Vec::new();
    for (label, bytes) in &suite.documents {
        extract_document(label, bytes, &mut examples)?;
    }
    let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    let tool = orchestrator.to_value();
    let standard = EffectiveStd::capture(&tool)?;
    let document_id = digest_files("qlirgo.doctest.markdown.v1", &suite.documents);
    let configuration_id = crate::adapter::configuration_id(&suite.configuration);
    let local_id = digest_files("qleisli.source.v1", &suite.local);
    let mut diagnostics = Vec::new();
    let checker = if examples.is_empty() {
        None
    } else {
        match capture_checker() {
            Ok(checker) => Some(checker),
            Err(diagnostic) => {
                diagnostics.push(diagnostic);
                None
            }
        }
    };
    let mut observations = Vec::new();
    for example in &examples {
        let mut row = Observation::new(example);
        if let Some(checker) = &checker {
            if let Err(diagnostic) = run_example(&suite, example, checker, &mut row) {
                diagnostics.push(diagnostic);
            }
        }
        observations.push(row);
    }
    if let Some(checker) = &checker {
        checker.verify()?;
    }
    orchestrator.verify()?;
    let matched = observations
        .iter()
        .filter(|row| row.comparison == "matched")
        .count();
    let outcome = if !diagnostics.is_empty() {
        "failed"
    } else if observations.is_empty() {
        "no_examples"
    } else {
        "passed"
    };
    let result = json!({
        "doctest_version": 1,
        "document_id": document_id,
        "source_configuration_id": configuration_id,
        "qrate_source_id": local_id,
        "tool":tool,
        "effective_std":standard.value(),
        "checker_sha256":checker.as_ref().map(SelectedExecutable::digest),
        "limits":{
            "max_qubits":SIMULATION.max_qubits,
            "max_components":SIMULATION.max_components,
            "max_amplitude_cells":SIMULATION.max_amplitude_cells,
            "max_execution_steps":SIMULATION.max_execution_steps,
            "max_result_bits":MAX_BITS,
            "probability_tolerance":TOLERANCE
        },
        "summary":{"status":outcome,"selected":observations.len(),"matched":matched},
        "examples":observations
    });
    let mut report = Report::ok(FORMAT, COMMAND, result);
    if !diagnostics.is_empty() {
        report.exit_code = 1;
        report.envelope.outcome = "error".into();
        report.envelope.diagnostics = diagnostics;
    }
    Ok(report)
}

fn capture_checker() -> Result<SelectedExecutable, Diagnostic> {
    let path = std::env::var_os("QLEISLI_KERNEL")
        .filter(|path| !path.is_empty())
        .ok_or_else(|| Diagnostic::error(
            "doc_test_checker", "qlirgo",
            "Set QLEISLI_KERNEL to the matching Qleisli native checker before running documentation examples."
        ))?;
    let resolved = std::fs::canonicalize(&path).map_err(|error| {
        Diagnostic::error(
            "doc_test_checker",
            "qlirgo",
            format!("Cannot resolve selected Qleisli native checker: {error}"),
        )
    })?;
    // Qleisli canonicalizes the checker path before running native acceptance.
    SelectedExecutable::capture_reopenable(&resolved)
        .map_err(|error| Diagnostic::error("doc_test_checker", "qlirgo", error.message))
}

fn at_example(example: &Example, code: &str, message: impl std::fmt::Display) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(
        code,
        "doctest",
        format!("Example {:?}: {message}", example.id),
    );
    diagnostic.primary = Some(Box::new(example.location.clone()));
    diagnostic
}

fn preparation_error(
    suite: &Suite,
    example: &Example,
    sources: &FrozenSources,
    failure: &qleisli::frontend::compile::Error,
    stage_root: &Path,
) -> Diagnostic {
    let source = failure
        .module()
        .and_then(|module| {
            let label = format!("{}.qli", module.replace("::", "/"));
            if matches!(failure.code(), "project" | "edition") {
                // The preparation error retains the module name but loses the path
                // of a selecting manifest. Recover it from the same frozen stage.
                let diagnostic =
                    read_source_file(&stage_root.join(&label), SourcePolicy::default())
                        .err()
                        .filter(|diagnostic| {
                            diagnostic.code == failure.code()
                                && diagnostic.message == failure.message()
                        })?;
                let primary = diagnostic.primary?;
                let path = primary.path.strip_prefix(stage_root).ok()?;
                let manifest = suite.manifest_paths.get(&portable_relative(path).ok()?)?;
                return Some(format!("{manifest}:{}:{}: ", primary.line, primary.column));
            }
            let text = std::str::from_utf8(sources.files().get(&label)?).ok()?;
            let span = failure.span();
            if span == Default::default() || text.get(span.start..span.end).is_none() {
                return None;
            }
            let (line, column) = crate::report::coordinates(text, span.start);
            let label = suite
                .source_root
                .as_deref()
                .filter(|_| suite.local.contains_key(&label))
                .map_or_else(|| label.clone(), |root| format!("{root}/{label}"));
            Some(format!("{label}:{line}:{column}: "))
        })
        .unwrap_or_default();
    let message = failure
        .message()
        .replace(stage_root.to_string_lossy().as_ref(), "<private>");
    at_example(
        example,
        "doc_test_compile",
        format!("{source}{}: {message}", failure.code()),
    )
}

fn combined(suite: &Suite, example: &Example) -> Result<FrozenSources, Diagnostic> {
    if suite.local.len() + example.files.len() > MAX_INPUT_MODULES {
        return Err(at_example(
            example,
            "doc_test_limit",
            "Too many modules for the named-entry profile.",
        ));
    }
    let mut inputs = suite.local.clone();
    let mut names: BTreeSet<_> = inputs
        .keys()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    for (label, bytes) in &example.files {
        if !names.insert(label.to_ascii_lowercase()) {
            return Err(at_example(
                example,
                "doc_test_input",
                format!("Example module {label:?} conflicts with a captured module."),
            ));
        }
        inputs.insert(label.clone(), bytes.clone());
    }
    FrozenSources::from_files(inputs)
        .map_err(|failure| at_example(example, "doc_test_input", failure.message))
}

fn run_example(
    suite: &Suite,
    example: &Example,
    checker: &SelectedExecutable,
    row: &mut Observation<'_>,
) -> Result<(), Diagnostic> {
    let verified = compile(suite, example, checker, row).inspect_err(|_| {
        row.verification = "failed";
    })?;
    row.verification = "passed";
    let observed = simulate(verified.program()).map_err(|error| {
        row.execution = "failed";
        at_example(example, "doc_test_execution", error)
    })?;
    row.execution = "passed";
    let result = if example.expected.matches(&observed) {
        row.comparison = "matched";
        Ok(())
    } else {
        row.comparison = "mismatched";
        Err(mismatch(example, &observed))
    };
    row.observed = Some(observed);
    result
}

fn distribution(outcomes: &BTreeMap<String, f64>) -> String {
    outcomes
        .iter()
        .map(|(bits, probability)| {
            let rounded = format!("{probability:.6}");
            let probability = if *probability > 0.0 && rounded == "0.000000" {
                format!("{probability:.5e}")
            } else {
                rounded
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            };
            format!("{bits:?} with probability {probability}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn mismatch(example: &Example, observed: &BTreeMap<String, f64>) -> Diagnostic {
    let (expected, width) = match &example.expected {
        Expectation::Bits { bits } => (format!("bits {bits:?}"), Some(bits.len())),
        Expectation::Distribution { probabilities } => (
            format!("probabilities {}", distribution(probabilities)),
            probabilities.keys().next().map(String::len),
        ),
    };
    let mut message = format!("Expected {expected}. Observed {}.", distribution(observed));
    if let Some((expected, actual)) = width
        .zip(observed.keys().next().map(String::len))
        .filter(|(expected, actual)| expected != actual)
    {
        message.push_str(&format!(
            " Expected {expected} {}, but the entry returned {actual}.",
            if expected == 1 { "bit" } else { "bits" }
        ));
    }
    let mut diagnostic = at_example(example, "doc_test_mismatch", message);
    if matches!(example.expected, Expectation::Bits { .. }) && observed.len() > 1 {
        diagnostic.suggestion = Some(
            "If multiple outcomes are intended, declare their expected distribution with the probabilities key.".into(),
        );
    }
    diagnostic
}

fn compile(
    suite: &Suite,
    example: &Example,
    checker: &SelectedExecutable,
    row: &mut Observation<'_>,
) -> Result<qleisli::frontend::compile::SelectedRuntimeProgram, Diagnostic> {
    let sources = combined(suite, example)?;
    row.source_id = Some(sources.source_id().into());
    let stage = sources
        .stage_with_configuration(&suite.configuration)
        .map_err(|error| at_example(example, "doc_test_input", error.message))?;
    let modules = sources
        .files()
        .keys()
        .map(|label| {
            module_name(label)
                .map(|name| (name, stage.root().join(label)))
                .ok_or_else(|| {
                    at_example(
                        example,
                        "doc_test_input",
                        format!("Invalid Qleisli module path {label:?}."),
                    )
                })
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let stage_path = stage.root().to_string_lossy();
    let parsed = ParsedProgram::load(modules.clone())
        .map_err(|error| preparation_error(suite, example, &sources, &error, stage.root()))?;
    for (name, path) in modules {
        let label = path.strip_prefix(stage.root()).expect("staged source path");
        let portable = portable_relative(label)?;
        let manifest = parsed.module_manifest(&name);
        let expected = nearest_manifest(label, &suite.configuration);
        if parsed.source(&name).map(str::as_bytes)
            != sources.files().get(&portable).map(Vec::as_slice)
            || !manifest
                .zip(expected)
                .is_some_and(|(actual, (path, bytes))| {
                    actual.path() == stage.root().join(path) && actual.source().as_bytes() == bytes
                })
            || parsed.edition() != Edition::E2026
        {
            return Err(at_example(
                example,
                "doc_test_input",
                "Prepared source or edition differs from the captured input.",
            ));
        }
    }
    let (module, name) = example.entry.rsplit_once("::").expect("validated entry");
    if !parsed.syntax(module).is_some_and(|syntax| {
        syntax.decls.iter().any(|declaration| {
            declaration.name.text == name
                && declaration.public
                && declaration.params.is_empty()
                && declaration.static_params.is_empty()
        })
    }) {
        return Err(at_example(
            example,
            "doc_test_compile",
            "The entry must be a public function without parameters in the example.",
        ));
    }
    let selected = parsed
        .instantiate_runtime_with_types(
            &example.entry,
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
        )
        .map_err(|error| preparation_error(suite, example, &sources, &error, stage.root()))?;
    let checker_path = checker.launch_path()?;
    let kernel = Kernel::new(checker_path, Edition::E2026);
    let result = selected
        .compile_runtime_with_kernel(&kernel)
        .map_err(|error| {
            let code = match error.code {
                "invalid_ir" | "kernel" => "doc_test_native",
                _ => "doc_test_compile",
            };
            let source = error
                .primary
                .and_then(|primary| {
                    let label =
                        portable_relative(primary.path.strip_prefix(stage.root()).ok()?).ok()?;
                    let name = suite
                        .source_root
                        .as_deref()
                        .filter(|_| suite.local.contains_key(&label))
                        .map_or_else(|| label.clone(), |root| format!("{root}/{label}"));
                    Some(format!("{name}:{}:{}: ", primary.line, primary.column))
                })
                .unwrap_or_default();
            let message = error
                .message
                .replace(checker_path.to_string_lossy().as_ref(), "<checker>")
                .replace(stage_path.as_ref(), "<private>");
            at_example(example, code, format!("{source}{}: {message}", error.code))
        });
    checker.verify()?;
    result
}

fn nearest_manifest<'a>(label: &Path, configuration: &'a Files) -> Option<(PathBuf, &'a [u8])> {
    label.ancestors().skip(1).find_map(|directory| {
        let path = directory.join("Qlirgo.toml");
        let name = portable_relative(&path).ok()?;
        configuration
            .get(&name)
            .map(|bytes| (path, bytes.as_slice()))
    })
}

fn simulate(
    program: &qleisli::interchange::native::AcceptedProgram,
) -> Result<BTreeMap<String, f64>, String> {
    let distribution = run_closed(program, SIMULATION).map_err(|error| error.to_string())?;
    let mut observed = BTreeMap::new();
    for (bits, probability) in distribution {
        // Match the upstream runner's endpoint rounding allowance without renormalizing.
        const ENDPOINT_ROUNDOFF: f64 = 1.0 / ((1u64 << 40) as f64);
        if bits.len() > MAX_BITS || !(0.0 < probability && probability <= 1.0 + ENDPOINT_ROUNDOFF) {
            return Err("The simulator returned an invalid outcome or probability.".into());
        }
        let bits = bits
            .into_iter()
            .map(|bit| if bit { '1' } else { '0' })
            .collect();
        observed.insert(bits, probability.min(1.0));
    }
    if !normalized(&observed) {
        return Err("The simulator returned a distribution with invalid support or mass.".into());
    }
    Ok(observed)
}
