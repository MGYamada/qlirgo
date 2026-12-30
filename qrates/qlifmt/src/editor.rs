//! Original-buffer line selections and UTF-8 byte replacements.

use std::ops::Range;

use qleisli::frontend::ast::Span;
use serde::Serialize;

use crate::support::report::Diagnostic;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct LineRange {
    pub start: usize,
    pub end: usize,
}

impl LineRange {
    pub fn expand(mut self, units: &[Self]) -> Self {
        let first = units.partition_point(|u| u.end < self.start);
        for unit in &units[first..] {
            if unit.start > self.end {
                break;
            }
            self.start = self.start.min(unit.start);
            self.end = self.end.max(unit.end);
        }
        self
    }

    pub fn parse(value: &str) -> Option<Self> {
        let number = |text: &str| {
            text.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| text.parse::<usize>().ok())
                .flatten()
        };
        let (start, end) = value.split_once(':')?;
        let (start, end) = (number(start)?, number(end)?);
        (start != 0 && start <= end).then_some(Self { start, end })
    }
}

pub(super) struct SourceLines {
    starts: Vec<usize>,
    end: usize,
}

impl SourceLines {
    pub fn new(source: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(offset, _)| offset + 1))
            .collect();
        Self {
            starts,
            end: source.len(),
        }
    }

    pub fn validate_range(&self, requested: LineRange) -> Result<(), Diagnostic> {
        if requested.end > self.starts.len() {
            return Err(Diagnostic::error(
                "invalid_line_range",
                "qlirgo",
                format!(
                    "Line range {}:{} exceeds the {} lines in the captured source.",
                    requested.start,
                    requested.end,
                    self.starts.len()
                ),
            ));
        }
        Ok(())
    }

    pub fn units(&self, units: impl IntoIterator<Item = Span>) -> Vec<LineRange> {
        let mut ranges: Vec<_> = units
            .into_iter()
            .map(|span| LineRange {
                start: self.line_at(span.start),
                end: self.line_at(span.end - 1),
            })
            .collect();
        ranges.sort_unstable_by_key(|range| (range.start, range.end));

        // Merge units sharing a physical line before testing intersection.
        // Selecting the end of a chain also includes its earlier units.
        let mut merged: Vec<LineRange> = Vec::new();
        for r in ranges {
            if let Some(last) = merged.last_mut().filter(|l| l.end >= r.start) {
                last.end = last.end.max(r.end);
            } else {
                merged.push(r);
            }
        }
        merged
    }

    pub fn bytes(&self, range: LineRange) -> Range<usize> {
        self.start(range.start)..self.starts.get(range.end).copied().unwrap_or(self.end)
    }

    pub fn line_at(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset)
    }

    pub fn start(&self, line: usize) -> usize {
        self.starts[line - 1]
    }
}

#[derive(Serialize)]
pub(super) struct ByteEdit<'a> {
    start: usize,
    end: usize,
    replacement: &'a str,
}

fn edit_boundary(text: &str, offset: usize) -> bool {
    text.is_char_boundary(offset)
        && (offset == 0 || text.as_bytes().get(offset - 1..offset + 1) != Some(b"\r\n"))
}

pub(super) fn byte_edit<'a>(before: &str, after: &'a str, offset: usize) -> Option<ByteEdit<'a>> {
    if before == after {
        return None;
    }
    let mut start = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !edit_boundary(before, start) || !edit_boundary(after, start) {
        start -= 1;
    }
    let mut suffix = before.as_bytes()[start..]
        .iter()
        .rev()
        .zip(after.as_bytes()[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !edit_boundary(before, before.len() - suffix)
        || !edit_boundary(after, after.len() - suffix)
    {
        suffix -= 1;
    }
    Some(ByteEdit {
        start: offset + start,
        end: offset + before.len() - suffix,
        replacement: &after[start..after.len() - suffix],
    })
}
