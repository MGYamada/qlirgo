//! Compare occurrences within the captured graph. A baseline never changes lint policy.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use qleisli::frontend::ast::Span;
use qleisli::qrate_graph::{FrozenGraph, GraphReport, PROFILE, PROTOCOL};
use serde::{Deserialize, Serialize};

use super::super::super::policy::JsonObject;
use super::{Diagnostic, Finding, Source, digest, mismatch, rules};
use crate::report::Envelope;
use crate::snapshot::read_record;

fn hash(value: impl Serialize) -> Result<String, Diagnostic> {
    Ok(digest(&serde_json::to_vec(&value).map_err(|_| mismatch())?))
}

fn invalid() -> Diagnostic {
    Diagnostic::error(
        "invalid_lint_baseline",
        "lint_config",
        "Supply the complete JSON output of a checked lint review with its original baseline.",
    )
}

/// Compare actual token spellings, including external path markers. Cache
/// one index per file and both forms of the digest per declaration.
#[derive(Default)]
pub(super) struct Context {
    spans: Option<Vec<Span>>,
    declarations: BTreeMap<(usize, usize), (String, String)>,
}

impl Context {
    fn tokens(&mut self, text: &str) -> Result<&[Span], Diagnostic> {
        if self.spans.is_none() {
            let tokens = crate::support::syntax::lex(text).map_err(|_| mismatch())?;
            self.spans = Some(
                tokens
                    .into_iter()
                    .map(|t| t.span)
                    .filter(|s| s.start < s.end)
                    .collect(),
            );
        }
        Ok(self.spans.as_deref().unwrap_or_default())
    }
}

fn token_range(spans: &[Span], start: usize, end: usize) -> std::ops::Range<usize> {
    spans.partition_point(|s| s.end <= start)..spans.partition_point(|s| s.start < end)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    format: String,
    version: u32,
    subject_id: String,
    scope_id: String,
    tool_id: String,
    policy_id: String,
    entries: Vec<JsonObject<Occurrence>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    id: String,
    anchor: String,
    declaration: String,
    context: String,
}

// Project only the independent comparison record and its enclosing identities.
// A different parent or review version cannot silently select the same fields.
#[derive(Deserialize)]
struct SavedReport {
    format: String,
    version: u32,
    command: String,
    result: JsonObject<SavedResult>,
}

#[derive(Deserialize)]
struct SavedResult {
    source_count: usize,
    input_id: String,
    source_id: String,
    source_configuration_id: String,
    qleisli_check: serde_json::Value,
    graph: JsonObject<Subject>,
    tool: JsonObject<Tool>,
    review: JsonObject<SavedReview>,
}

#[derive(Deserialize)]
struct Tool {
    name: String,
    version: String,
    executable_sha256: String,
    qleisli_version: String,
}

#[derive(Deserialize)]
struct Subject {
    root: String,
    instances: BTreeMap<String, JsonObject<Instance>>,
    subject_id: String,
    route: String,
    frontend: String,
    std_id: String,
    checker_sha256: Option<String>,
    profile: String,
    protocol: String,
}

#[derive(Deserialize)]
struct Instance {
    instance_id: String,
    input_id: String,
    source_id: String,
    configuration_id: String,
    modules: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct SavedReview {
    format: String,
    version: u32,
    engine: String,
    engine_version: String,
    catalog_version: u32,
    lint_config_id: Option<String>,
    deny_warnings: bool,
    #[serde(default)]
    root_only: bool,
    baseline: JsonObject<Baseline>,
    baseline_id: String,
    diagnostic_paths: BTreeMap<String, BTreeMap<String, String>>,
    findings: Vec<JsonObject<SavedFinding>>,
}

#[derive(Deserialize)]
struct SavedFinding {
    finding_id: String,
    owner: String,
    module: String,
    message: String,
    severity: String,
    next_action: String,
    source_sha256: String,
    rule: String,
    primary: JsonObject<super::Location>,
}

impl SavedFinding {
    fn matches(&self, diagnostic: &Diagnostic, graph: &Subject) -> bool {
        let Some(primary) = diagnostic.primary.as_ref() else {
            return false;
        };
        let location = &self.primary.0;
        let Some(owner) = graph.instances.get(&self.owner) else {
            return false;
        };
        diagnostic.category == "lint"
            && diagnostic.id == self.rule
            && diagnostic.severity == self.severity
            && diagnostic.message == self.message
            && diagnostic.suggestion.as_deref() == Some(&self.next_action)
            && owner.0.modules.get(&self.module) == Some(&location.path)
            && (primary.start, primary.end, primary.line, primary.column)
                == (location.start, location.end, location.line, location.column)
            && (self.owner != graph.root || primary.path == location.path)
    }
}

impl Baseline {
    /// Bind the complete parent payload independently of the occurrence
    /// snapshot. The parent assigns its own format version at dispatch.
    pub fn bind_report(envelope: &mut Envelope) -> Result<(), Diagnostic> {
        let result = envelope.result.as_mut().ok_or_else(invalid)?;
        result
            .get_mut("review")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(invalid)?
            .remove("record_id");
        let record = hash((&envelope.outcome, &envelope.diagnostics, &*result))?;
        result["review"]["record_id"] = record.into();
        Ok(())
    }

    pub fn capture(path: &Path) -> Result<Self, Diagnostic> {
        let bytes = read_record(path).map_err(|_| invalid())?;
        Self::parse(&bytes)
    }

    pub(super) fn parse(bytes: &[u8]) -> Result<Self, Diagnostic> {
        let JsonObject(mut envelope): JsonObject<Envelope> =
            serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let record = envelope.result.as_ref().ok_or_else(invalid)?["review"]["record_id"].clone();
        Self::bind_report(&mut envelope)?;
        if envelope.result.take().ok_or_else(invalid)?["review"]["record_id"] != record {
            return Err(invalid());
        }
        let JsonObject(report): JsonObject<SavedReport> =
            serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let result = report.result.0;
        let graph = result.graph.0;
        let tool = result.tool.0;
        let review = result.review.0;
        let baseline = review.baseline.0;
        let root = &graph.instances.get(&graph.root).ok_or_else(invalid)?.0;
        let count = graph
            .instances
            .values()
            .map(|instance| instance.0.modules.len())
            .sum::<usize>();
        let expected_check = if count == 0 {
            serde_json::json!({"status":"not_run","reason":"no_sources"})
        } else {
            serde_json::json!({"status":"passed","reason":null})
        };
        if !matches!(envelope.outcome.as_str(), "ok" | "error")
            || envelope.diagnostics.len() != review.findings.len()
            || result.qleisli_check != expected_check
            || result.source_count != count
            || (count == 0) != graph.checker_sha256.is_none()
            || graph.subject_id != root.instance_id
            || result.source_id != root.source_id
            || result.input_id != root.input_id
            || result.source_configuration_id != root.configuration_id
        {
            return Err(invalid());
        }
        let checker = graph
            .checker_sha256
            .as_deref()
            .map(|digest| digest.strip_prefix("sha256:").ok_or_else(invalid))
            .transpose()?;
        let tool_id = hash((
            &review.engine_version,
            review.catalog_version,
            &tool.executable_sha256,
            &graph.route,
            &graph.frontend,
            &graph.std_id,
            checker,
            &graph.profile,
            &graph.protocol,
        ))?;
        let mut seen = BTreeSet::new();
        if report.format != "qlirgo.result"
            || report.version != 2
            || report.command != "lint-review"
            || review.format != "qlilint.review"
            || review.version != 1
            || review.engine != "qlilint"
            || tool.name != "qlirgo"
            || tool.version != review.engine_version
            || tool.qleisli_version != graph.frontend
            || baseline.format != "qlilint.baseline"
            || baseline.version != 1
            || baseline.subject_id != graph.subject_id
            || baseline.tool_id != tool_id
            || baseline.policy_id != hash((&review.lint_config_id, review.deny_warnings))?
            || hash(&baseline)? != review.baseline_id
            || baseline.entries.len() != review.findings.len()
            || (review.root_only && review.findings.iter().any(|f| f.0.owner != graph.root))
        {
            return Err(invalid());
        }
        let mut paths = BTreeMap::<_, BTreeMap<_, _>>::new();
        for ((JsonObject(entry), JsonObject(finding)), diagnostic) in baseline
            .entries
            .iter()
            .zip(&review.findings)
            .zip(&envelope.diagnostics)
        {
            let id = super::finding_id(
                &finding.owner,
                &finding.source_sha256,
                &finding.rule,
                &finding.primary.0,
            )?;
            if entry.id != finding.finding_id
                || entry.id != id
                || !seen.insert(&entry.id)
                || !finding.matches(diagnostic, &graph)
            {
                return Err(invalid());
            }
            let path = &diagnostic.primary.as_ref().ok_or_else(invalid)?.path;
            let modules = paths.entry(finding.owner.clone()).or_default();
            if modules
                .entry(finding.module.clone())
                .or_insert_with(|| path.clone())
                != path
            {
                return Err(invalid());
            }
        }
        if paths != review.diagnostic_paths {
            return Err(invalid());
        }
        Ok(baseline)
    }

    pub(super) fn new(
        graph: &FrozenGraph<'_>,
        checked: &GraphReport,
        config_id: Option<&str>,
        deny_warnings: bool,
        root_only: bool,
    ) -> Result<Self, Diagnostic> {
        let mut scope = Vec::new();
        for (owner, node) in &graph.instances {
            // Graph configuration IDs include transitive instance IDs, which
            // change with ordinary dependency source edits. Bind only selected
            // configuration paths and contents from the same capture.
            let manifest = node.files.get(node.manifest_label).ok_or_else(mismatch)?;
            let (nested, selected) =
                crate::support::manifest::source_manifests(node.files, node.source_root)?;
            let contents = nested
                .into_iter()
                .map(|(path, bytes)| (path, digest(&bytes)))
                .collect::<BTreeMap<_, _>>();
            scope.push((
                owner,
                node.manifest_label,
                digest(manifest),
                selected,
                contents,
            ));
        }
        let tool = (
            super::super::super::VERSION,
            rules::CATALOG_VERSION,
            graph.host_image,
            graph.route,
            graph.frontend,
            graph.std_id,
            graph.checker,
            PROFILE,
            PROTOCOL,
        );
        Ok(Self {
            format: "qlilint.baseline".into(),
            version: 1,
            subject_id: checked.binding().subject_id.clone(),
            scope_id: if root_only {
                hash(("root_only", graph.root, scope))?
            } else {
                hash((graph.root, scope))?
            },
            tool_id: hash(tool)?,
            policy_id: hash((config_id, deny_warnings))?,
            entries: Vec::new(),
        })
    }

    pub(super) fn id(&self) -> Result<String, Diagnostic> {
        hash(self)
    }

    pub(super) fn observe(
        &mut self,
        source: &Source<'_>,
        finding: &Finding,
        context: &mut Context,
    ) -> Result<(), Diagnostic> {
        let start = finding.primary.start;
        let end = finding.primary.end;
        let text = source.text;
        let chain = finding
            .related
            .iter()
            .map(|site| (site.role, &site.owner, &site.module, &site.name))
            .collect::<Vec<_>>();
        let tokens = context.tokens(text)?;
        let matched = token_range(tokens, start, end);
        let spelling: Vec<_> = tokens[matched.clone()]
            .iter()
            .map(|s| &text[start.max(s.start)..end.min(s.end)])
            .collect();
        let anchor = hash((
            &finding.owner,
            &finding.module,
            &finding.primary.path,
            &finding.enclosing,
            finding.rule,
            &finding.message,
            &finding.next_action,
            spelling,
            chain,
        ))?;
        // The token ordinal is meaningful only in the same sequence.
        // A line of identical text in the opposite branch cannot match it.
        let bounds = source
            .ast
            .decls
            .iter()
            .find(|d| d.span.start <= start && end <= d.span.end)
            .map(|d| (d.span.start, d.span.end))
            .unwrap_or((0, text.len()));
        let mut range = token_range(tokens, bounds.0, bounds.1);
        if range.start < matched.start
            && text.get(tokens[range.start].start..tokens[range.start].end) == Some("pub")
        {
            range.start += 1;
        }
        let ordinal = matched
            .start
            .checked_sub(range.start)
            .ok_or_else(mismatch)?;
        let spans = context.spans.as_deref().ok_or_else(mismatch)?;
        if let std::collections::btree_map::Entry::Vacant(entry) =
            context.declarations.entry(bounds)
        {
            let words = spans[range]
                .iter()
                .map(|s| &text[s.start..s.end])
                .collect::<Vec<_>>();
            entry.insert((digest(&text.as_bytes()[bounds.0..bounds.1]), hash(words)?));
        }
        let (raw, normalized) = &context.declarations[&bounds];
        let declaration = hash((&anchor, raw, start - bounds.0))?;
        let context = hash((&anchor, normalized, ordinal))?;
        self.entries.push(JsonObject(Occurrence {
            id: finding.finding_id.clone(),
            anchor,
            declaration,
            context,
        }));
        Ok(())
    }
}

#[derive(Serialize)]
pub(super) struct Disposition {
    status: &'static str,
    previous_finding_id: Option<String>,
}

impl Disposition {
    pub(super) fn fails_gate(&self) -> bool {
        self.status != "existing"
    }
}

#[derive(Serialize)]
pub(super) struct Comparison {
    pub status: &'static str,
    baseline_id: String,
    previous_subject_id: String,
    existing: usize,
    new: usize,
    ambiguous: usize,
    minimum_new: usize,
    unmatched_previous: usize,
}

impl Baseline {
    pub(super) fn anchor(&self, index: usize) -> Option<&str> {
        Some(&self.entries.get(index)?.0.anchor)
    }

    pub(super) fn compatibility(&self, previous: &Self) -> &'static str {
        if self.scope_id != previous.scope_id {
            "incompatible_scope"
        } else if self.tool_id != previous.tool_id {
            "incompatible_toolchain"
        } else if self.policy_id != previous.policy_id {
            "policy_changed"
        } else {
            "compared"
        }
    }

    pub(super) fn compare(
        &self,
        previous: &Self,
        findings: &mut [Finding],
    ) -> Result<Comparison, Diagnostic> {
        let status = self.compatibility(previous);
        let mut result = Comparison {
            status,
            baseline_id: previous.id()?,
            previous_subject_id: previous.subject_id.clone(),
            existing: 0,
            new: 0,
            ambiguous: 0,
            minimum_new: 0,
            unmatched_previous: previous.entries.len(),
        };
        if status != "compared" {
            for finding in findings {
                finding.comparison = Some(Disposition {
                    status: "uncompared",
                    previous_finding_id: None,
                });
            }
            return Ok(result);
        }
        let mut consumed = BTreeSet::new();
        for method in [Key::Exact, Key::Declaration, Key::Context] {
            let old = method.groups(
                previous
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !consumed.contains(i)),
            );
            let current = method.groups(
                self.entries
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| findings[*i].comparison.is_none()),
            );
            for (key, indexes) in current {
                let (Some([prior]), [now]) = (old.get(key).map(Vec::as_slice), indexes.as_slice())
                else {
                    continue;
                };
                let entry = &previous.entries[*prior].0;
                if entry.anchor != self.entries[*now].0.anchor {
                    continue;
                }
                consumed.insert(*prior);
                findings[*now].comparison = Some(Disposition {
                    status: "existing",
                    previous_finding_id: Some(entry.id.clone()),
                });
                result.existing += 1;
                result.unmatched_previous -= 1;
            }
        }

        // Two identical candidates cannot be distinguished by iteration order.
        // Keep all of them visible, while recording the minimum possible growth.
        let mut remaining = BTreeMap::<&str, usize>::new();
        for (index, entry) in previous.entries.iter().enumerate() {
            if !consumed.contains(&index) {
                *remaining.entry(&entry.0.anchor).or_default() += 1;
            }
        }
        for (finding, entry) in findings.iter_mut().zip(&self.entries) {
            if finding.comparison.is_some() {
                continue;
            }
            let status = if let Some(count) = remaining.get_mut(entry.0.anchor.as_str()) {
                result.ambiguous += 1;
                if *count == 0 {
                    result.minimum_new += 1;
                } else {
                    *count -= 1;
                }
                "ambiguous"
            } else {
                result.new += 1;
                result.minimum_new += 1;
                "new"
            };
            finding.comparison = Some(Disposition {
                status,
                previous_finding_id: None,
            });
        }
        Ok(result)
    }
}

#[derive(Clone, Copy)]
enum Key {
    Exact,
    Declaration,
    Context,
}

impl Key {
    fn groups<'a>(
        self,
        entries: impl Iterator<Item = (usize, &'a JsonObject<Occurrence>)>,
    ) -> BTreeMap<&'a str, Vec<usize>> {
        let mut groups = BTreeMap::<&str, Vec<usize>>::new();
        for (index, entry) in entries {
            let entry = &entry.0;
            let key = match self {
                Self::Exact => &entry.id,
                Self::Declaration => &entry.declaration,
                Self::Context => &entry.context,
            };
            groups.entry(key).or_default().push(index);
        }
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_executable_or_checker_cannot_supply_matching_occurrences() {
        let make = |tool: &str| Baseline {
            format: "qlilint.baseline".into(),
            version: 1,
            subject_id: "subject".into(),
            scope_id: "scope".into(),
            tool_id: tool.into(),
            policy_id: "policy".into(),
            entries: Vec::new(),
        };
        let new = make("new");
        let old = make("old");
        assert_eq!(
            new.compare(&old, &mut []).unwrap().status,
            "incompatible_toolchain"
        );
    }
}
