//! Run only explicitly selected documentation examples through the linked checker and simulator.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use qleisli::contract::{DEFAULT_EXACT_WORK, exact::Budget};
use qleisli::edition::Edition;
use qleisli::frontend::compile::ParsedProgram;
use qleisli::frontend::project::{SourcePolicy, bundled_std, read_source_file};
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

mod dependencies;
mod readout;
use dependencies::referenced_modules;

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
// Named-entry budgets imposed by the pinned Qleisli loader.
const MAX_MODULE_BYTES: usize = 65_536;
const MAX_COMBINED_BYTES: usize = 1_048_576;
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
                let manifest_paths = qrate.configuration_paths(&configuration);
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
    // Keep the scope alive until the private checker and source stages drop.
    #[cfg(unix)]
    let _scope = crate::tools::ToolScope::enter()?;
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
        #[cfg(unix)]
        crate::tools::check_interruption()?;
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
    #[cfg(unix)]
    crate::tools::check_interruption()?;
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

pub(super) fn checker_handoff() -> String {
    format!("_QLIRGO_DOC_TEST_KERNEL_{}", std::process::id())
}

fn capture_checker() -> Result<SelectedExecutable, Diagnostic> {
    if std::env::var_os("QLEISLI_KERNEL").is_some_and(|path| !path.is_empty()) {
        return Err(Diagnostic::error(
            "doc_test_checker",
            "qlirgo",
            "Run examples through the qlirgo CLI to isolate the native checker.",
        ));
    }
    let path = std::env::var_os(checker_handoff())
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

fn compilation_code(code: &str) -> &'static str {
    match code {
        "invalid_ir" | "kernel" => "doc_test_native",
        "limit" => "doc_test_limit",
        _ => "doc_test_compile",
    }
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
    let code = compilation_code(failure.code());
    at_example(
        example,
        code,
        format!("{source}{}: {message}", failure.code()),
    )
}

fn combined(suite: &Suite, example: &Example) -> Result<FrozenSources, Diagnostic> {
    let names: BTreeSet<_> = suite
        .local
        .keys()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    for label in example.files.keys() {
        if names.contains(&label.to_ascii_lowercase()) {
            return Err(at_example(
                example,
                "doc_test_input",
                format!("Example module {label:?} conflicts with a captured module."),
            ));
        }
    }
    let bundled =
        bundled_std().map_err(|error| at_example(example, "doc_test_compile", error.message))?;
    let module_limit = MAX_INPUT_MODULES - bundled.modules().len();
    let mut pending: BTreeSet<_> = example.files.keys().collect();
    let mut seen = BTreeSet::new();
    let mut manifests = BTreeSet::new();
    let mut bytes_used: usize = bundled.modules().map(|(_, source)| source.len()).sum();
    let mut inputs = Files::new();
    while let Some(label) = pending.pop_first() {
        if !seen.insert(label) {
            continue;
        }
        if seen.len() > module_limit {
            return Err(at_example(
                example,
                "doc_test_limit",
                format!(
                    "The example requires at least {} local and example modules, exceeding the named-entry maximum of {module_limit} after reserving {} for bundled std. Split the example or reduce its imported modules.",
                    seen.len(),
                    bundled.modules().len()
                ),
            ));
        }
        let (bytes, path) = match suite.local.get(label) {
            Some(bytes) => (
                bytes,
                format!("{}/{label}", suite.source_root.as_deref().unwrap_or("")),
            ),
            None => (&example.files[label], label.to_string()),
        };
        if bytes.len() > MAX_MODULE_BYTES {
            return Err(at_example(
                example,
                "doc_test_limit",
                format!(
                    "Required module {path:?} is {} bytes and exceeds the {MAX_MODULE_BYTES}-byte named-entry file limit. Split the module or reduce the example's imports.",
                    bytes.len()
                ),
            ));
        }
        if let Some((manifest, bytes)) = nearest_manifest(Path::new(label), &suite.configuration) {
            if manifests.insert(manifest) {
                bytes_used += bytes.len();
            }
        }
        bytes_used += bytes.len();
        if bytes_used > MAX_COMBINED_BYTES {
            return Err(at_example(
                example,
                "doc_test_limit",
                format!(
                    "Named-entry input totals at least {bytes_used} bytes through {path:?}, including selected manifests and bundled std, and exceeds the {MAX_COMBINED_BYTES}-byte limit. Split the example or reduce its imported modules."
                ),
            ));
        }
        if let Ok(source) = std::str::from_utf8(bytes) {
            for dependency in referenced_modules(source) {
                let label = format!("{}.qli", dependency.replace("::", "/"));
                if let Some((path, _)) = suite.local.get_key_value(&label) {
                    pending.insert(path);
                }
            }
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
    let observed = simulate(&verified).map_err(|error| {
        row.execution = "failed";
        at_example(example, "doc_test_execution", error)
    })?;
    row.execution = "passed";
    let comparison = compare(example, &verified, &observed);
    row.comparison = match &comparison {
        Ok(()) => "matched",
        Err(error) if error.id == "doc_test_uncertain" => "uncertain",
        Err(_) => "mismatched",
    };
    row.observed = Some(observed);
    comparison
}

fn compare(
    example: &Example,
    program: &qleisli::AcceptedProgram,
    observed: &BTreeMap<String, f64>,
) -> Result<(), Diagnostic> {
    if example.expected.matches(observed) {
        return Ok(());
    }
    // Only unrequested outcomes are candidates for zero classification.
    // A missing key or a wrong requested probability remains a mismatch.
    let requested = |word: &String| match &example.expected {
        Expectation::Bits { bits } => bits == word,
        Expectation::Distribution { probabilities } => probabilities.contains_key(word),
    };
    let (declared, extra): (BTreeMap<_, _>, BTreeMap<_, _>) = observed
        .clone()
        .into_iter()
        .partition(|(word, _)| requested(word));
    if !extra.is_empty()
        && extra.values().sum::<f64>() <= TOLERANCE
        && example.expected.matches(&declared)
        && match &example.expected {
            Expectation::Bits { bits } => (declared[bits] - 1.0).abs() <= TOLERANCE,
            Expectation::Distribution { .. } => true,
        }
    {
        let zeros = readout::exact_zeros(program).map_err(|reason| {
            at_example(
                example,
                "doc_test_uncertain",
                format!(
                    "Cannot classify small unexpected outcomes: {reason}.{} Observed {}.",
                    readout::profile_hint(program),
                    distribution(observed)
                ),
            )
        })?;
        if extra
            .keys()
            .all(|word| zeros.contains(&word.bytes().map(|bit| bit == b'1').collect::<Vec<_>>()))
        {
            return Ok(());
        }
    }
    Err(mismatch(example, observed))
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
    if let Expectation::Distribution { probabilities } = &example.expected {
        for (bits, expected) in probabilities {
            if let Some(actual) = observed.get(bits) {
                let delta = (actual - expected).abs();
                if delta > TOLERANCE {
                    message.push_str(&format!(
                        " Outcome {bits:?} differs by {delta:.8e} (tolerance {TOLERANCE:e})."
                    ));
                }
            }
        }
    }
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

fn append_entry_location(
    message: &mut String,
    entry: &str,
    label: &str,
    (line, column): (usize, usize),
) {
    if !message.ends_with('.') {
        message.push('.');
    }
    message.push_str(&format!(" Entry {entry} at {label}:{line}:{column}"));
}

fn compile(
    suite: &Suite,
    example: &Example,
    checker: &SelectedExecutable,
    row: &mut Observation<'_>,
) -> Result<qleisli::AcceptedProgram, Diagnostic> {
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
    let Some(entry) = parsed.syntax(module).and_then(|syntax| {
        syntax.decls.iter().find(|declaration| {
            declaration.name.text == name
                && declaration.public
                && declaration.params.is_empty()
                && declaration.static_params.is_empty()
        })
    }) else {
        return Err(at_example(
            example,
            "doc_test_compile",
            "The entry must be a public function without parameters in the example.",
        ));
    };
    let with_entry = |mut diagnostic: Diagnostic| {
        if diagnostic.id == "doc_test_limit" {
            if let Some(text) = parsed.source(module) {
                let label = format!("{}.qli", module.replace("::", "/"));
                append_entry_location(
                    &mut diagnostic.message,
                    &example.entry,
                    &label,
                    crate::report::coordinates(text, entry.name.span.start),
                );
                let calls = dependencies::entry_calls(&entry.body)
                    .into_iter()
                    .map(|(name, offset)| {
                        let (line, column) = crate::report::coordinates(text, offset);
                        format!("{name} at {line}:{column}")
                    })
                    .collect::<Vec<_>>();
                if !calls.is_empty() {
                    diagnostic
                        .message
                        .push_str(&format!(" calls {}", calls.join(", ")));
                }
            }
        }
        diagnostic
    };
    let checker_path = checker.launch_path()?;
    let prepare_error = |error| {
        let mut diagnostic = preparation_error(suite, example, &sources, &error, stage.root());
        diagnostic.message = diagnostic
            .message
            .replace(checker_path.to_string_lossy().as_ref(), "<checker>");
        with_entry(diagnostic)
    };
    let kernel = Kernel::new(checker_path, Edition::E2026);
    let typed = parsed
        .requires_typed_runtime_transport(&example.entry)
        .map_err(prepare_error)?;
    let raw_source = if typed {
        None
    } else {
        match parsed
            .instantiate_with_types(
                &example.entry,
                BTreeMap::new(),
                BTreeMap::new(),
                BTreeMap::new(),
            )
            .and_then(|instance| instance.elaborate())
        {
            Ok(source) => Some(source),
            // Select typed preparation when the legacy source projection cannot
            // represent the body. A native verification refusal remains final.
            Err(error) if error.code() == "unsupported" => None,
            Err(error) => return Err(prepare_error(error)),
        }
    };
    let result = if let Some(source) = raw_source {
        let mut budget = Budget::new(DEFAULT_EXACT_WORK);
        let source = if source.has_function_contracts() {
            source
                .check_function_contracts(&kernel, &mut budget)
                .map_err(prepare_error)?
        } else {
            source
        };
        let proposal = if source.has_operation_meanings() {
            source
                .check_operation_meanings(&kernel, &mut budget)
                .and_then(|source| source.lower_raw(&kernel, &mut budget))
        } else {
            source.lower_raw_with_kernel(&kernel, &mut budget)
        }
        .map_err(prepare_error)?;
        let program = kernel.accept(proposal.proposal()).map_err(|error| {
            let message = error
                .to_string()
                .replace(checker_path.to_string_lossy().as_ref(), "<checker>")
                .replace(stage_path.as_ref(), "<private>");
            at_example(example, "doc_test_native", message)
        })?;
        proposal
            .validate_source_steps(&program)
            .map_err(prepare_error)?;
        Ok(program)
    } else {
        let selected = parsed
            .instantiate_runtime_with_types(
                &example.entry,
                BTreeMap::new(),
                BTreeMap::new(),
                BTreeMap::new(),
            )
            .map_err(prepare_error)?;
        selected
            .compile_runtime_with_kernel(&kernel)
            .map(|selected| selected.program().clone())
            .map_err(|error| {
                let code = compilation_code(error.code);
                let source = error
                    .primary
                    .and_then(|primary| {
                        let label =
                            portable_relative(primary.path.strip_prefix(stage.root()).ok()?)
                                .ok()?;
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
                with_entry(at_example(
                    example,
                    code,
                    format!("{source}{}: {message}", error.code),
                ))
            })
    };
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

#[cfg(test)]
mod tests {
    use super::append_entry_location;

    #[test]
    fn entry_location_follows_a_single_period_with_or_without_a_width_location() {
        for (detail, expected) in [
            (
                "word limit exceeded",
                "word limit exceeded. Entry main::main at main.qli:20:16",
            ),
            (
                "Width checked at main.qli:4:24.",
                "Width checked at main.qli:4:24. Entry main::main at main.qli:20:16",
            ),
        ] {
            let mut message = detail.to_owned();
            append_entry_location(&mut message, "main::main", "main.qli", (20, 16));
            assert_eq!(message, expected);
        }
    }
}
