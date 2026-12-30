//! Expand all requests on one syntax tree. Render once in original coordinates.
use super::*;
use serde::Serialize;

#[derive(Serialize)]
struct Request {
    requested: LineRange,
    expanded: LineRange,
    reason: &'static str,
}

#[derive(Serialize)]
struct Region {
    lines: LineRange,
    original: Range<usize>,
    formatted: Range<usize>,
}

#[derive(Serialize, Default)]
pub(in super::super) struct Plan {
    requests: Vec<Request>,
    regions: Vec<Region>,
}

impl Plan {
    pub(in super::super) fn first(&self) -> LineRange {
        self.regions[0].lines
    }

    pub(in super::super) fn edits<'a>(
        &self,
        before: &str,
        after: &'a str,
    ) -> Vec<super::super::editor::ByteEdit<'a>> {
        self.regions
            .iter()
            .filter_map(|region| {
                super::super::editor::byte_edit(
                    &before[region.original.clone()],
                    &after[region.formatted.clone()],
                    region.original.start,
                )
            })
            .collect()
    }

    pub(in super::super) fn summary(&self, edits: usize) -> serde_json::Value {
        let length = |range: LineRange| range.end - range.start + 1;
        let requested: usize = self.requests.iter().map(|r| length(r.requested)).sum();
        let expanded: usize = self.regions.iter().map(|r| length(r.lines)).sum();
        serde_json::json!({
            "requests": self.requests.len(), "regions": self.regions.len(), "edits": edits,
            "requested_lines": requested, "extra_lines": expanded - requested
        })
    }
}

pub(in super::super) struct RangeFormat {
    pub candidate: Vec<u8>,
    pub plan: Plan,
    pub recovery: Option<Diagnostic>,
}

pub(in super::super) fn format_selected_lines(
    label: &str,
    bytes: &[u8],
    settings: Settings,
    requested: &[LineRange],
    allow_recovery: bool,
) -> Result<RangeFormat, Diagnostic> {
    let source = source_text(label, bytes)?;
    let lines = SourceLines::new(source);
    for &range in requested {
        lines.validate_range(range)?;
    }
    match parse_documented_module(source) {
        Ok(parsed) => {
            format_parsed_selection(label, source, "", &parsed, &lines, settings, requested)
        }
        Err(failure) => {
            let diagnostic = parse_diagnostic(label, source, &failure);
            // A partial syntax tree is never sufficient for a multi-range or writable plan.
            if !allow_recovery || requested.len() != 1 {
                return Err(diagnostic);
            }
            let Some(mut result) = recover_selection(
                label,
                source,
                &lines,
                settings,
                requested[0],
                failure.span.start,
            )?
            else {
                return Err(diagnostic);
            };
            result.recovery = Some(Diagnostic {
                id: "format_selection_recovered".into(),
                category: "qlirgo".into(),
                severity: "warning".into(),
                message: format!(
                    "Only the validated selection was formatted. The unchanged suffix has a syntax error: {}",
                    diagnostic.message
                ),
                ..diagnostic
            });
            Ok(result)
        }
    }
}

fn format_parsed_selection(
    label: &str,
    source: &str,
    suffix: &str,
    parsed: &DocumentedModule,
    lines: &SourceLines,
    settings: Settings,
    requests: &[LineRange],
) -> Result<RangeFormat, Diagnostic> {
    let original = pieces(source)?;
    let units = lines.units(range_units(parsed, &original.items));
    let mut plan = Plan::default();
    for &requested in requests {
        let statement = suffix
            .is_empty()
            .then(|| statement_selection(source, &parsed.syntax, lines, requested))
            .flatten();
        let expanded = statement.unwrap_or_else(|| LineRange::expand(requested, &units));
        let text = source[lines.bytes(expanded)].trim_start();
        let reason = if statement.is_some() {
            "complete_statement"
        } else if text.starts_with("///") || text.starts_with("//!") {
            "attached_documentation"
        } else if text.starts_with("/*") || text.starts_with("//") {
            "complete_comment"
        } else if text.is_empty() {
            "whitespace"
        } else {
            "complete_syntax_unit"
        };
        plan.requests.push(Request {
            requested,
            expanded,
            reason,
        });
    }
    // The second request can expand *backwards* over an earlier isolated
    // statement. Sort the expansions independently, then coalesce intersections.
    let mut expanded: Vec<_> = plan.requests.iter().map(|r| r.expanded).collect();
    expanded.sort_unstable_by_key(|r| r.start);
    let mut merged: Vec<LineRange> = Vec::new();
    for range in expanded {
        if let Some(last) = merged.last_mut().filter(|l| l.end >= range.start) {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    let newline = settings.newline_style.select(original.layout_newline());
    let complete = if settings.disable_all_formatting {
        None
    } else {
        Some(layout::format(
            &original,
            &parsed.syntax,
            settings,
            newline,
            Candidate::new(label, 0),
        )?)
    };
    let formatted = complete.as_deref().map(pieces).transpose()?;
    if formatted
        .as_ref()
        .is_some_and(|f| !same_pieces(&original.items, &f.items))
    {
        return Err(error(format!(
            "Formatter output changed tokens or comments: {label}"
        )));
    }
    let mut candidate = Candidate::new(label, 0);
    let mut cursor = 0;
    for range in merged {
        let selected = lines.bytes(range);
        candidate.push_str(&source[cursor..selected.start])?;
        let start = candidate.text.len();
        if let Some(formatted) = formatted.as_ref() {
            append_selection(
                &original,
                formatted,
                settings,
                newline,
                selected.clone(),
                &mut candidate,
            )?;
        } else {
            candidate.push_str(&source[selected.clone()])?;
        }
        cursor = selected.end;
        plan.regions.push(Region {
            lines: range,
            original: selected,
            formatted: start..candidate.text.len(),
        });
    }
    candidate.push_str(&source[cursor..])?;
    if candidate.text != source {
        validate_source_candidate(label, parsed, &original.items, &candidate.text)?;
    }
    candidate.push_str(suffix)?;
    Ok(RangeFormat {
        candidate: candidate.text.into_bytes(),
        plan,
        recovery: None,
    })
}

fn append_selection(
    original: &SourcePieces<'_>,
    formatted: &SourcePieces<'_>,
    settings: Settings,
    newline: &str,
    selected: Range<usize>,
    candidate: &mut Candidate<'_>,
) -> Result<(), Diagnostic> {
    let source = original.text;
    let complete = formatted.text;
    let first = original
        .items
        .partition_point(|item| item.start < selected.start);
    let end = original
        .items
        .partition_point(|item| item.start < selected.end);
    if first != end {
        // Select the same tokens and comments in the formatter's output. Its
        // leading indentation belongs to the selection, while earlier lines do not.
        let previous_end = first
            .checked_sub(1)
            .map_or(0, |index| formatted.items[index].span().end);
        let first_start = formatted.items[first].start;
        if settings.style == FormatStyle::Standard && first != 0 {
            let original_start = original.items[first].start;
            if let Some((blank_lines, _)) = source[selected.start..original_start].rsplit_once('\n')
            {
                candidate.push_str(blank_lines)?;
                candidate.push_str("\n")?;
            }
        }
        let indent = if first == 0 {
            &complete[..first_start]
        } else {
            complete[previous_end..first_start]
                .rsplit_once('\n')
                .map_or("", |(_, indent)| indent)
        };
        candidate.push_str(indent)?;
        if selected.end == source.len() {
            candidate.push_str(&complete[first_start..])?;
        } else {
            candidate.push_str(&complete[first_start..formatted.items[end - 1].span().end])?;
            candidate.push_str(newline)?;
            if settings.style == FormatStyle::Standard {
                let original_end = original.items[end - 1].span().end;
                if let Some((_, blank_lines)) = source[original_end..selected.end].split_once('\n')
                {
                    candidate.push_str(blank_lines)?;
                }
            }
        }
    } else if settings.style == FormatStyle::Standard {
        candidate.push_str(&source[selected.clone()])?;
    }
    Ok(())
}

fn recover_selection(
    label: &str,
    source: &str,
    lines: &SourceLines,
    settings: Settings,
    requested: LineRange,
    error_offset: usize,
) -> Result<Option<RangeFormat>, Diagnostic> {
    let Ok(original) = pieces(source) else {
        return Ok(None);
    };
    let Some(cut_line) = recovery_boundary(&original.items, lines, error_offset) else {
        return Ok(None);
    };
    if requested.end >= cut_line {
        return Ok(None);
    }
    let (prefix, suffix) = source.split_at(lines.start(cut_line));
    let Ok(parsed) = parse_documented_module(prefix) else {
        return Ok(None);
    };
    let result = format_parsed_selection(
        label,
        prefix,
        suffix,
        &parsed,
        lines,
        settings,
        &[requested],
    )?;
    let selection = lines.bytes(result.plan.first());
    let contains_decl = parsed
        .syntax
        .decls
        .iter()
        .map(|item| item.span)
        .chain(parsed.syntax.type_decls.iter().map(|item| item.span))
        .any(|span| selection.start <= span.start && span.end <= selection.end);
    if !contains_decl {
        return Ok(None);
    }
    let formatted = pieces(std::str::from_utf8(&result.candidate).expect("parsed source"))?;
    Ok(same_pieces(&original.items, &formatted.items).then_some(result))
}
