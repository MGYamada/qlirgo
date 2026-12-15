//! Render bundled observations from the developer verifier.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::support::report::Diagnostic;
use crate::support::snapshot::{Files, digest_files};

use super::model::Document;
use super::{StdIdentity, html, markdown, relative_link};

pub(super) const BUNDLED: Inputs<'static> = Inputs {
    plan: include_bytes!("../evidence/stdlib-plan.json"),
    record: include_bytes!("../evidence/stdlib-record.json"),
};
pub(super) const PROOF_ANCHOR: &str = "lean-proof";

#[derive(Clone, Copy)]
pub(super) struct Inputs<'a> {
    plan: &'a [u8],
    record: &'a [u8],
}

impl Inputs<'_> {
    pub(super) fn identity(self) -> String {
        digest_files(
            "qlidoc.stdlib-evidence.v1",
            &Files::from([
                ("plan.json".into(), self.plan.to_vec()),
                ("record.json".into(), self.record.to_vec()),
            ]),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    qleisli_commit: String,
    edition: String,
    probability_tolerance: f64,
    examples: BTreeMap<String, Example>,
    proof: ProofPlan,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    api: String,
    anchor: String,
    source: String,
    expected: Expectation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Expectation {
    Deterministic {
        bits: String,
    },
    Distribution {
        probabilities: BTreeMap<String, f64>,
    },
}

impl Expectation {
    fn matches(&self, observed: &BTreeMap<String, f64>, tolerance: f64) -> bool {
        match self {
            Self::Deterministic { bits } => observed.len() == 1 && observed.get(bits) == Some(&1.0),
            Self::Distribution { probabilities } => {
                observed.len() == probabilities.len()
                    && (observed.values().sum::<f64>() - 1.0).abs() <= tolerance
                    && probabilities.iter().all(|(bits, expected)| {
                        observed.get(bits).is_some_and(|value| {
                            (0.0 < *value && *value <= 1.0) && (value - expected).abs() <= tolerance
                        })
                    })
            }
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Deterministic { bits } => format!("{bits} with probability 1"),
            Self::Distribution { probabilities } => distribution_text(probabilities),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProofPlan {
    api: String,
    anchor: String,
    module: String,
    theorem: String,
    qleisli_commit: Option<String>,
    lean_toolchain: String,
    lean_commit: String,
    lake_manifest_sha256: String,
    mathlib_revision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: String,
    version: u32,
    plan_sha256: String,
    qleisli_commit: String,
    std_source_id: String,
    std_manifest_sha256: String,
    tools: Tools,
    examples: BTreeMap<String, Observation>,
    proof: Proof,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tools {
    qleisli: String,
    checker: String,
    qlirgo: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    source_id: String,
    manifest_sha256: String,
    check: String,
    execution: String,
    observed: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    theorem: String,
    qleisli_commit: Option<String>,
    proposition: String,
    parameters: Vec<String>,
    axioms: Vec<String>,
    status: String,
    replay: String,
    lean_commit: String,
    mathlib_revision: String,
    lake_manifest_sha256: String,
    compiled_module_sha256: String,
    lean_sha256: String,
    lake_sha256: String,
    leanchecker_sha256: String,
    driver_sha256: String,
}

enum RecordState {
    Current(Box<Record>),
    Missing,
    Mismatched,
}

pub(super) struct Evidence {
    plan: Plan,
    state: RecordState,
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn valid_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

impl Evidence {
    pub(super) fn load(
        document: &Document<'_>,
        std: &StdIdentity,
        sources: &Files,
        inputs: Inputs<'_>,
    ) -> Result<Self, Diagnostic> {
        let plan: Plan = serde_json::from_slice(inputs.plan)
            .map_err(|_| super::super::output_error("Invalid embedded stdlib evidence plan."))?;
        let target_exists = |api: &str, anchor: &str| {
            document.resolve(api).is_some_and(|(module, item)| {
                item.visibility == "public"
                    && item.anchor == anchor
                    && api == format!("{}::{}", module.name, item.name)
            })
        };
        if plan.version != 1
            || !(0.0 < plan.probability_tolerance && plan.probability_tolerance <= 1e-6)
            || plan.edition != std.edition
            || plan.examples.is_empty()
            || !plan
                .examples
                .values()
                .all(|item| target_exists(&item.api, &item.anchor))
            || !target_exists(&plan.proof.api, &plan.proof.anchor)
        {
            return Err(super::super::output_error(
                "Embedded examples or proof references do not target this stdlib.",
            ));
        }
        let state = record_state(
            &plan,
            inputs.plan,
            std,
            &digest_files("qleisli.source.v1", sources),
            inputs.record,
        );
        Ok(Self { plan, state })
    }

    pub(super) fn links(&self, api: &str) -> impl Iterator<Item = (&str, &str)> {
        self.plan
            .examples
            .iter()
            .filter(move |(_, example)| example.api == api)
            .map(|(id, _)| (id.as_str(), id.as_str()))
            .chain(
                (self.plan.proof.api == api)
                    .then_some((PROOF_ANCHOR, self.plan.proof.theorem.as_str())),
            )
    }

    fn example_result(&self, id: &str, example: &Example) -> Option<&Observation> {
        let RecordState::Current(record) = &self.state else {
            return None;
        };
        let item = record.examples.get(id)?;
        let source = Files::from([("main.qli".into(), example.source.as_bytes().to_vec())]);
        (item.source_id == digest_files("qleisli.source.v1", &source)
            && valid_digest(&item.manifest_sha256))
        .then_some(item)
    }

    fn proof_result(&self) -> Option<&Proof> {
        let RecordState::Current(record) = &self.state else {
            return None;
        };
        let plan = &self.plan.proof;
        let proof = &record.proof;
        (proof.theorem == plan.theorem
            && proof.qleisli_commit == plan.qleisli_commit
            && proof.replay == "module_with_pinned_imports"
            && proof.lean_commit == plan.lean_commit
            && proof.mathlib_revision == plan.mathlib_revision
            && proof.lake_manifest_sha256 == plan.lake_manifest_sha256
            && proof.driver_sha256 == digest(include_bytes!("../evidence/Docproof.lean"))
            && !proof.proposition.is_empty()
            && !proof.parameters.is_empty()
            && proof.axioms.iter().all(|axiom| {
                matches!(
                    axiom.as_str(),
                    "propext" | "Classical.choice" | "Quot.sound"
                )
            })
            && [
                &proof.lean_sha256,
                &proof.lake_sha256,
                &proof.leanchecker_sha256,
                &proof.compiled_module_sha256,
            ]
            .into_iter()
            .all(|id| valid_digest(id)))
        .then_some(proof)
    }

    fn absent_status(&self) -> &str {
        match self.state {
            RecordState::Missing => "Not verified",
            RecordState::Mismatched | RecordState::Current(_) => "Mismatched record",
        }
    }

    fn statuses(&self, example: &Example, observation: Option<&Observation>) -> (&str, &str) {
        let Some(observation) = observation else {
            let status = self.absent_status();
            return (status, status);
        };
        if observation.check != "passed" {
            return ("Failed", "Not run");
        }
        let execution = if observation.execution == "passed"
            && example
                .expected
                .matches(&observation.observed, self.plan.probability_tolerance)
        {
            "Matched"
        } else {
            "Failed"
        };
        ("Passed", execution)
    }

    fn proof_status(&self, proof: Option<&Proof>) -> &str {
        match proof {
            Some(proof) if proof.status == "verified" => "Verified",
            Some(_) => "Failed",
            None => self.absent_status(),
        }
    }

    fn facts(&self) -> Vec<(&str, &str)> {
        let mut facts = vec![("Qleisli source commit", self.plan.qleisli_commit.as_str())];
        if let RecordState::Current(record) = &self.state {
            facts.extend([
                ("Stdlib source ID", record.std_source_id.as_str()),
                (
                    "Stdlib manifest digest",
                    record.std_manifest_sha256.as_str(),
                ),
                ("Ordinary check executable", record.tools.qlirgo.as_str()),
                ("Qleisli runner", record.tools.qleisli.as_str()),
                ("Native checker", record.tools.checker.as_str()),
            ]);
        }
        facts
    }

    fn proof_facts<'a>(&'a self, proof: &'a Proof) -> impl Iterator<Item = (&'a str, &'a str)> {
        proof
            .qleisli_commit
            .as_deref()
            .map(|commit| ("Proof source commit", commit))
            .into_iter()
            .chain([
                ("Lean toolchain", self.plan.proof.lean_toolchain.as_str()),
                ("Lean commit", proof.lean_commit.as_str()),
                ("mathlib revision", proof.mathlib_revision.as_str()),
                ("Replay scope", "The theorem module with pinned imports"),
                ("Lake manifest", proof.lake_manifest_sha256.as_str()),
                ("Lean executable", proof.lean_sha256.as_str()),
                ("Lake executable", proof.lake_sha256.as_str()),
                ("Lean replay executable", proof.leanchecker_sha256.as_str()),
                ("Replayed module", proof.compiled_module_sha256.as_str()),
                ("Theorem inspection source", proof.driver_sha256.as_str()),
            ])
    }

    pub(super) fn html(&self, document: &Document<'_>) -> String {
        let mut page = String::from(
            r#"<h1>Stdlib verification records</h1><p>These records describe checks, simulations and Lean replay performed separately from documentation generation.</p>"#,
        );
        html_facts(&mut page, self.facts());
        for (id, example) in &self.plan.examples {
            let observation = self.example_result(id, example);
            let (check, executed) = self.statuses(example, observation);
            let link = api_link(document, &example.api, "html");
            write!(
                page,
                r#"<section class="item" id="{}"><h2>{}</h2><p>API <a href="{link}"><code>{}</code></a></p>"#,
                html::escaped(id),
                html::escaped(id),
                html::escaped(&example.api),
            )
            .unwrap();
            let expected = example.expected.display();
            let actual = observation.map(|item| distribution_text(&item.observed));
            let tolerance = self.plan.probability_tolerance.to_string();
            html_facts(
                &mut page,
                [
                    ("Ordinary check", check),
                    ("Execution", executed),
                    ("Expected", &expected),
                    ("Observed", actual.as_deref().unwrap_or("Unavailable")),
                    ("Distribution tolerance", &tolerance),
                ],
            );
            if let Some(item) = observation {
                html_facts(
                    &mut page,
                    [
                        ("Example source ID", item.source_id.as_str()),
                        ("Example manifest", item.manifest_sha256.as_str()),
                    ],
                );
            }
            page.push_str(&html::code_block(&example.source));
            page.push_str("</section>");
        }
        let proof = self.proof_result();
        let plan = &self.plan.proof;
        let link = api_link(document, &plan.api, "html");
        write!(page, r#"<section class="item" id="{PROOF_ANCHOR}"><h2>Lean theorem</h2><p>Editorial reference for <a href="{link}"><code>{}</code></a></p>"#, html::escaped(&plan.api)).unwrap();
        html_facts(
            &mut page,
            [
                ("Theorem", plan.theorem.as_str()),
                ("Module", plan.module.as_str()),
                ("Lean replay", self.proof_status(proof)),
            ],
        );
        if let Some(proof) = proof {
            write!(page, "<h3>Proposition</h3><pre tabindex=\"0\"><code>{}</code></pre><h3>Parameters and premises</h3><ul>", html::escaped(&proof.proposition)).unwrap();
            for parameter in &proof.parameters {
                write!(page, "<li><code>{}</code></li>", html::escaped(parameter)).unwrap();
            }
            let axioms = axioms_text(proof);
            page.push_str("</ul>");
            html_facts(&mut page, [("Axioms", axioms.as_str())]);
            html_facts(&mut page, self.proof_facts(proof));
        }
        page.push_str("</section>");
        page
    }

    pub(super) fn markdown(&self, document: &Document<'_>) -> String {
        let mut page = String::from(
            "# Stdlib verification records\n\nThese records describe checks, simulations and Lean replay performed separately from documentation generation.\n\n",
        );
        markdown_facts(&mut page, self.facts());
        for (id, example) in &self.plan.examples {
            let observation = self.example_result(id, example);
            let (check, executed) = self.statuses(example, observation);
            let link = api_link(document, &example.api, "md");
            writeln!(
                page,
                "<a id=\"{}\"></a>\n\n## {}\n\nAPI [{}]({link})\n",
                html::escaped(id),
                markdown::markdown_text(id),
                markdown::markdown_text(&example.api)
            )
            .unwrap();
            let expected = example.expected.display();
            let actual = observation.map(|item| distribution_text(&item.observed));
            let tolerance = self.plan.probability_tolerance.to_string();
            markdown_facts(
                &mut page,
                [
                    ("Ordinary check", check),
                    ("Execution", executed),
                    ("Expected", &expected),
                    ("Observed", actual.as_deref().unwrap_or("Unavailable")),
                    ("Distribution tolerance", &tolerance),
                ],
            );
            if let Some(item) = observation {
                markdown_facts(
                    &mut page,
                    [
                        ("Example source ID", item.source_id.as_str()),
                        ("Example manifest", item.manifest_sha256.as_str()),
                    ],
                );
            }
            page.push_str(&markdown::fenced_code(&example.source, "qli"));
        }
        let proof = self.proof_result();
        let plan = &self.plan.proof;
        let link = api_link(document, &plan.api, "md");
        writeln!(page, "<a id=\"{PROOF_ANCHOR}\"></a>\n\n## Lean theorem\n\nEditorial reference for [{}]({link}).\n", markdown::markdown_text(&plan.api)).unwrap();
        markdown_facts(
            &mut page,
            [
                ("Theorem", plan.theorem.as_str()),
                ("Module", plan.module.as_str()),
                ("Lean replay", self.proof_status(proof)),
            ],
        );
        if let Some(proof) = proof {
            page.push_str("### Proposition\n\n");
            page.push_str(&markdown::fenced_code(&proof.proposition, "lean"));
            page.push_str("### Parameters and premises\n\n");
            page.push_str(&markdown::fenced_code(&proof.parameters.join("\n"), "lean"));
            markdown_facts(&mut page, [("Axioms", axioms_text(proof).as_str())]);
            markdown_facts(&mut page, self.proof_facts(proof));
        }
        page
    }
}

fn record_state(
    plan: &Plan,
    plan_bytes: &[u8],
    std: &StdIdentity,
    source_id: &str,
    bytes: &[u8],
) -> RecordState {
    match serde_json::from_slice::<Option<Record>>(bytes) {
        Ok(None) => RecordState::Missing,
        Ok(Some(record))
            if record.format == "qlidoc.stdlib-evidence"
                && record.version == 1
                && record.plan_sha256 == digest(plan_bytes)
                && record.qleisli_commit == plan.qleisli_commit
                && record.std_source_id == source_id
                && record.std_manifest_sha256 == std.manifest_sha256
                && record.examples.keys().eq(plan.examples.keys())
                && [
                    &record.tools.qleisli,
                    &record.tools.checker,
                    &record.tools.qlirgo,
                ]
                .into_iter()
                .all(|value| valid_digest(value)) =>
        {
            RecordState::Current(Box::new(record))
        }
        _ => RecordState::Mismatched,
    }
}

fn api_link(document: &Document<'_>, api: &str, extension: &str) -> String {
    let (module, item) = document.resolve(api).expect("evidence target validated");
    relative_link(
        &format!("evidence.{extension}"),
        &module.path(extension),
        Some(&item.anchor),
    )
}

fn distribution_text(distribution: &BTreeMap<String, f64>) -> String {
    distribution
        .iter()
        .map(|(bits, probability)| format!("{bits}: {probability}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn axioms_text(proof: &Proof) -> String {
    if proof.axioms.is_empty() {
        "None".into()
    } else {
        proof.axioms.join(", ")
    }
}

fn html_facts<'a>(page: &mut String, facts: impl IntoIterator<Item = (&'a str, &'a str)>) {
    page.push_str("<dl class=\"evidence-facts\">");
    for (label, text) in facts {
        write!(page, "<dt>{label}</dt><dd>{}</dd>", html::escaped(text)).unwrap();
    }
    page.push_str("</dl>");
}

fn markdown_facts<'a>(page: &mut String, facts: impl IntoIterator<Item = (&'a str, &'a str)>) {
    for (label, text) in facts {
        writeln!(page, "- **{label}** {}", markdown::markdown_text(text)).unwrap();
    }
    page.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded_std() -> (StdIdentity, String) {
        let record: Record = serde_json::from_slice(BUNDLED.record).unwrap();
        (
            StdIdentity {
                version: env!("CARGO_PKG_VERSION"),
                edition: "2026",
                manifest_sha256: record.std_manifest_sha256,
            },
            record.std_source_id,
        )
    }

    #[test]
    fn unavailable_records_do_not_report_success() {
        let (std, recorded_id) = recorded_std();
        let plan = serde_json::from_slice(BUNDLED.plan).unwrap();

        assert!(matches!(
            record_state(&plan, BUNDLED.plan, &std, &recorded_id, b"null"),
            RecordState::Missing
        ));
        assert!(matches!(
            record_state(
                &plan,
                BUNDLED.plan,
                &std,
                "different-stdlib",
                BUNDLED.record
            ),
            RecordState::Mismatched
        ));
        let other_manifest = StdIdentity {
            manifest_sha256: digest(b"different bundled std manifest"),
            ..std.clone()
        };
        assert!(matches!(
            record_state(
                &plan,
                BUNDLED.plan,
                &other_manifest,
                &recorded_id,
                BUNDLED.record
            ),
            RecordState::Mismatched
        ));

        let mut stale: serde_json::Value = serde_json::from_slice(BUNDLED.record).unwrap();
        stale["proof"]["mathlib_revision"] = "different-mathlib".into();
        stale["examples"]["bell-pair"]["observed"] = serde_json::json!({"00": 0.6, "11": 0.4});
        let evidence = Evidence {
            state: record_state(
                &plan,
                BUNDLED.plan,
                &std,
                &recorded_id,
                &serde_json::to_vec(&stale).unwrap(),
            ),
            plan,
        };
        assert_eq!(
            evidence.proof_status(evidence.proof_result()),
            "Mismatched record"
        );
        let id = "bell-pair";
        let example = &evidence.plan.examples[id];
        assert_eq!(
            evidence.statuses(example, evidence.example_result(id, example)),
            ("Passed", "Failed")
        );
    }

    #[test]
    fn a_different_proof_commit_does_not_invalidate_the_runtime_records() {
        let (std, recorded_id) = recorded_std();
        let plan = serde_json::from_slice(BUNDLED.plan).unwrap();
        let mut record: serde_json::Value = serde_json::from_slice(BUNDLED.record).unwrap();
        record["proof"]["qleisli_commit"] = "unrelated-proof-checkout".into();
        let evidence = Evidence {
            state: record_state(
                &plan,
                BUNDLED.plan,
                &std,
                &recorded_id,
                &serde_json::to_vec(&record).unwrap(),
            ),
            plan,
        };
        assert_eq!(
            evidence.proof_status(evidence.proof_result()),
            "Mismatched record"
        );
        let id = "identity-measurement";
        let example = &evidence.plan.examples[id];
        assert_eq!(
            evidence.statuses(example, evidence.example_result(id, example)),
            ("Passed", "Matched")
        );
    }
}
