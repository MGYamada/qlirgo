//! Generate source-bound proposals and check explicit selections against fresh results.
//! This engine has no authority to write files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use qleisli::frontend::ast::{
    BasisExprKind, ExprKind, FnBody, FnKind, PatternKind, Span, TypeKind,
};
use qleisli::qrate_graph::{FrozenGraph, GraphReport};
use serde::{Deserialize, Serialize};

use super::super::super::policy::JsonObject;
use super::{Diagnostic, Finding, Index, Review, Source, baseline::Baseline, digest, mismatch};
use crate::snapshot::{Files, portable_relative, read_record};

fn rejected() -> Diagnostic {
    Diagnostic::error(
        "invalid_lint_repair",
        "lint_config",
        "Select distinct, machine-applicable findings in one file from an unchanged JSON preview.",
    )
}

fn stale() -> Diagnostic {
    Diagnostic::error(
        "stale_lint_repair",
        "lint_config",
        "The preview differs from the current inputs, tools, policy or regenerated edits. Preview again.",
    )
}

fn invalid_candidate() -> Diagnostic {
    Diagnostic::error(
        "lint_recheck",
        "lint",
        "The proposed input must pass checking and resolve the selected findings without new or changed findings.",
    )
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Edit {
    format: String,
    version: u32,
    path: String,
    source_sha256: String,
    start: usize,
    end: usize,
    replacement: String,
    applicability: String,
}

fn canonical(path: &str) -> bool {
    let bytes = path.as_bytes();
    !(bytes.get(1) == Some(&b':') && bytes[0].is_ascii_alphabetic())
        && Path::new(path)
            .extension()
            .is_some_and(|value| value == "qli")
        && portable_relative(Path::new(path)).as_deref().ok() == Some(path)
}

impl Edit {
    fn valid_for(&self, path: &str, source: &str, sha256: &str) -> bool {
        let boundary = |at: usize| {
            source.is_char_boundary(at)
                && !(at > 0 && source.as_bytes().get(at - 1..=at) == Some(b"\r\n"))
        };
        self.format == "qleisli.source-edit"
            && self.version == 1
            && self.applicability == "machine_applicable"
            && self.path == path
            && self.source_sha256 == sha256
            && self.start < self.end
            && boundary(self.start)
            && boundary(self.end)
    }
}

fn replace(path: &str, source: &str, edits: &mut [&Edit]) -> Result<String, Diagnostic> {
    if edits.is_empty() || !canonical(path) {
        return Err(rejected());
    }
    let sha256 = digest(source.as_bytes());
    edits.sort_unstable_by_key(|edit| edit.start);
    let mut result = String::new();
    let mut position = 0;
    for edit in edits {
        if edit.start < position || !edit.valid_for(path, source, &sha256) {
            return Err(rejected());
        }
        result.push_str(&source[position..edit.start]);
        result.push_str(&edit.replacement);
        position = edit.end;
    }
    result.push_str(&source[position..]);
    Ok(result)
}

/// Check the upstream byte protocol in memory. This does not authorize a repair.
pub fn preview_edits(path: &str, source: &str, edits: &[u8]) -> Result<String, Diagnostic> {
    let parsed: Vec<JsonObject<Edit>> = serde_json::from_slice(edits).map_err(|_| rejected())?;
    replace(
        path,
        source,
        &mut parsed.iter().map(|e| &e.0).collect::<Vec<_>>(),
    )
}

fn bit_binding<'a>(source: &'a Source<'_>, span: Span) -> Option<&'a str> {
    let decl = source
        .ast
        .decls
        .iter()
        .find(|d| d.span.start <= span.start && span.end <= d.span.end)?;
    let [param] = decl.params.as_slice() else {
        return None;
    };
    let PatternKind::Name(parameter) = &param.pattern.kind else {
        return None;
    };
    if param.access.is_some()
        || !matches!(param.ty.kind, TypeKind::Bit)
        || !matches!(decl.return_type.kind, TypeKind::Bit)
        || !decl.static_params.is_empty()
        || !decl.requires.is_empty()
    {
        return None;
    }
    let binding = match (&decl.kind, &decl.body) {
        (FnKind::Classical, FnBody::Basis(expression)) if expression.span == span => {
            let BasisExprKind::Not(first) = &expression.kind else {
                return None;
            };
            let BasisExprKind::Not(second) = &first.kind else {
                return None;
            };
            let BasisExprKind::Name(name) = &second.kind else {
                return None;
            };
            name
        }
        (FnKind::Inferred, FnBody::Quantum(block))
            if block.result.span == span && block.statements.is_empty() =>
        {
            let ExprKind::Not(first) = &block.result.kind else {
                return None;
            };
            let ExprKind::Not(second) = &first.kind else {
                return None;
            };
            let ExprKind::Name(name) = &second.kind else {
                return None;
            };
            name
        }
        _ => return None,
    };
    (binding.text == parameter.text).then_some(&binding.text)
}

fn attached_comment(source: &Source<'_>, finding: &Finding) -> bool {
    let start = finding.primary.start;
    let end = finding.primary.end;
    let comment = |text: &str| text.contains("//") || text.contains("/*") || text.contains("*/");
    if comment(&source.text[start..end]) {
        return true;
    }
    if finding.rule != "unused_import" {
        return false;
    }
    let before = source.text[..start].trim_end_matches([' ', '\t']);
    let after = source.text[end..].split(['\r', '\n']).next().unwrap_or("");
    let previous = before
        .strip_suffix("\r\n")
        .or_else(|| before.strip_suffix(['\r', '\n']));
    let leading = previous
        .unwrap_or(before)
        .rsplit(['\r', '\n'])
        .next()
        .unwrap_or("")
        .trim_start();
    comment(after) || (comment(leading) && !leading.starts_with("//!"))
}

fn replacement(source: &Source<'_>, finding: &Finding) -> Option<String> {
    let span = Span::new(finding.primary.start, finding.primary.end);
    let text = source.text.get(span.start..span.end)?;
    match finding.rule {
        "unused_import" => {
            let mut imports = source.ast.uses.iter().filter(|u| u.span == span);
            let import = imports.next()?;
            if import.public || imports.next().is_some() || text.contains(['{', '}']) {
                return None;
            }
            Some(String::new())
        }
        "double_negation" => Some(bit_binding(source, span)?.into()),
        _ => None,
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "applicability", rename_all = "snake_case", deny_unknown_fields)]
enum Proposal {
    MachineApplicable {
        finding_id: String,
        original: String,
        edit: JsonObject<Edit>,
    },
    ReviewOnly {
        finding_id: String,
        reason: String,
    },
}

impl Proposal {
    fn id(&self) -> &str {
        match self {
            Self::MachineApplicable { finding_id, .. } | Self::ReviewOnly { finding_id, .. } => {
                finding_id
            }
        }
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    format: String,
    version: u32,
    owner: String,
    baseline_id: String,
    inputs_id: String,
    proposals: Vec<JsonObject<Proposal>>,
}

impl Plan {
    pub(super) fn generate(
        review: &Review,
        index: &Index<'_>,
        graph: &FrozenGraph<'_>,
        checked: &GraphReport,
    ) -> Result<Self, Diagnostic> {
        let inputs = checked
            .binding()
            .instances
            .iter()
            .map(|(owner, identity)| (owner, &identity.input_id))
            .collect::<Vec<_>>();
        let mut proposals = Vec::new();
        let qualified = review
            .findings
            .iter()
            .filter(|f| f.rule == "absolute_paths")
            .flat_map(|f| &f.related)
            .filter(|site| site.role == "import")
            .map(|site| (&site.owner, &site.module, site.location.start))
            .collect::<BTreeSet<_>>();
        for finding in &review.findings {
            let source = index
                .modules
                .get(&format!("{}::{}", finding.owner, finding.module))
                .ok_or_else(mismatch)?;
            let finding_id = finding.finding_id.clone();
            let primary = &finding.primary;
            let manual = |reason: &str| Proposal::ReviewOnly {
                finding_id: finding_id.clone(),
                reason: reason.into(),
            };
            let proposal = if source.owner != graph.root {
                manual("Review dependency sources in their own qrate.")
            } else if attached_comment(source, finding) {
                manual("An attached comment requires manual review.")
            } else if !canonical(&source.path)
                || qualified.contains(&(&finding.owner, &finding.module, primary.start))
            {
                manual("The spelling or another finding requires review.")
            } else if let Some(value) = replacement(source, finding) {
                let edit = Edit {
                    format: "qleisli.source-edit".into(),
                    version: 1,
                    applicability: "machine_applicable".into(),
                    source_sha256: source.sha256.clone(),
                    path: source.path.clone(),
                    start: primary.start,
                    end: primary.end,
                    replacement: value,
                };
                if !edit.valid_for(&source.path, source.text, &source.sha256) {
                    return Err(rejected());
                }
                Proposal::MachineApplicable {
                    finding_id,
                    original: source.text[primary.start..primary.end].into(),
                    edit: JsonObject(edit),
                }
            } else {
                manual("This finding has no mechanical repair that preserves the required context.")
            };
            proposals.push(JsonObject(proposal));
        }
        Ok(Self {
            format: "qlilint.repairs".into(),
            version: 1,
            owner: graph.root.into(),
            baseline_id: review.baseline_id.clone(),
            inputs_id: digest(&serde_json::to_vec(&inputs).map_err(|_| mismatch())?),
            proposals,
        })
    }

    pub fn capture(path: &Path) -> Result<Self, Diagnostic> {
        #[derive(Deserialize)]
        struct Saved {
            result: JsonObject<ResultData>,
        }
        #[derive(Deserialize)]
        struct ResultData {
            review: JsonObject<Preview>,
        }
        #[derive(Deserialize)]
        struct Preview {
            repair_plan: JsonObject<Plan>,
        }
        let bytes = read_record(path).map_err(|e| {
            Diagnostic::error(
                "invalid_lint_repair",
                "lint_config",
                format!("Cannot read repair preview {path:?}. {}", e.message),
            )
        })?;
        let baseline = Baseline::parse(&bytes).map_err(|_| rejected())?;
        let JsonObject(saved): JsonObject<Saved> =
            serde_json::from_slice(&bytes).map_err(|_| rejected())?;
        let plan = saved.result.0.review.0.repair_plan.0;
        if plan.format != "qlilint.repairs"
            || plan.version != 1
            || plan.baseline_id != baseline.id()?
        {
            return Err(rejected());
        }
        Ok(plan)
    }

    /// Never take a replacement or pathname directly from the caller.
    pub fn select(
        &self,
        checked: &Review,
        selected: &[String],
        files: &Files,
    ) -> Result<Candidate, Diagnostic> {
        let generated = checked.repair_plan.as_ref().ok_or_else(rejected)?;
        if generated != self {
            return Err(stale());
        }
        let proposals = generated
            .proposals
            .iter()
            .map(|p| (p.0.id(), &p.0))
            .collect::<BTreeMap<_, _>>();
        let mut edits = Vec::new();
        for id in selected {
            let proposal = proposals.get(id.as_str()).ok_or_else(|| {
                Diagnostic::error(
                    "invalid_lint_repair",
                    "lint_config",
                    format!("Finding {id} is not in this preview."),
                )
            })?;
            let Proposal::MachineApplicable { edit, .. } = proposal else {
                return Err(rejected());
            };
            edits.push(&edit.0);
        }
        let path = edits.first().ok_or_else(rejected)?.path.clone();
        let source =
            std::str::from_utf8(files.get(&path).ok_or_else(stale)?).map_err(|_| stale())?;
        let bytes = replace(&path, source, &mut edits)?.into_bytes();
        let mut removed = 0;
        let mut shifts = Vec::new();
        for edit in edits {
            removed += (edit.end - edit.start)
                .checked_sub(edit.replacement.len())
                .ok_or_else(rejected)?;
            shifts.push(Shift {
                start: edit.start,
                end: edit.end,
                removed,
            });
        }
        Ok(Candidate {
            path,
            bytes,
            owner: generated.owner.clone(),
            shifts,
            selected: selected.iter().cloned().collect(),
        })
    }
}

struct Shift {
    start: usize,
    end: usize,
    removed: usize,
}

pub struct Candidate {
    pub path: String,
    pub bytes: Vec<u8>,
    owner: String,
    shifts: Vec<Shift>,
    selected: BTreeSet<String>,
}

impl Candidate {
    /// Every surviving finding must consume an unselected original with
    /// identical advice, severity and position after the known disjoint edits.
    pub fn verify(&self, original: &Review, next: &Review) -> Result<(), Diagnostic> {
        if next.baseline.compatibility(&original.baseline) != "compared" {
            return Err(invalid_candidate());
        }
        let mut available = BTreeSet::new();
        for (prior, finding) in original.findings.iter().enumerate() {
            if self.selected.contains(&finding.finding_id) {
                continue;
            }
            let location = &finding.primary;
            let mut removed = 0;
            if finding.owner == self.owner && location.path == self.path {
                let count = self
                    .shifts
                    .partition_point(|change| change.end <= location.start);
                if self
                    .shifts
                    .get(count)
                    .is_some_and(|change| change.start < location.end)
                {
                    // A companion finding can disappear with the edit. Its
                    // old span cannot justify any finding in the new file.
                    continue;
                }
                if count != 0 {
                    removed = self.shifts[count - 1].removed;
                }
            }
            let anchor = original
                .baseline
                .anchor(prior)
                .ok_or_else(invalid_candidate)?;
            let start = location
                .start
                .checked_sub(removed)
                .ok_or_else(invalid_candidate)?;
            let end = location
                .end
                .checked_sub(removed)
                .ok_or_else(invalid_candidate)?;
            if !available.insert((anchor, &finding.severity, start, end)) {
                return Err(invalid_candidate());
            }
        }
        for (index, finding) in next.findings.iter().enumerate() {
            let anchor = next.baseline.anchor(index).ok_or_else(invalid_candidate)?;
            if !available.remove(&(
                anchor,
                &finding.severity,
                finding.primary.start,
                finding.primary.end,
            )) {
                return Err(invalid_candidate());
            }
        }
        Ok(())
    }
}
