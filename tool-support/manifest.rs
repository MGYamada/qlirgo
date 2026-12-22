//! Transitional manifest names and byte-exact configuration selection.

use std::collections::BTreeMap;
use std::path::Path;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{Files, portable_relative};

pub const CANONICAL: &str = "Qlirgo.toml";
pub const LEGACY: &str = "Qargo.toml";
pub const NAMES: [&str; 2] = [CANONICAL, LEGACY];
pub const MAX_MANIFEST_BYTES: usize = 65_536;

// Adapted from Qleisli src/frontend/project/edition.rs (Apache-2.0).
// Copyright 2026 Qleisli Project Contributors.
// Keep the preflight in sync until the pinned frontend exports this check.
const MAX_MANIFEST_NESTING: usize = 64;

// The TOML parser limits each dotted key and the inline syntax separately.
// Their combination can still create thousands of implicit tables, including
// in a partial tree dropped on a parse error. Check the active path first.
pub(crate) fn excessive_nesting(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut containers = Vec::new();
    let (mut header, mut depth, mut dots) = (0, 0, 0);
    let mut assignment = false;
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'#' => {
                while bytes.get(i).is_some_and(|&b| b != b'\n') {
                    i += 1;
                }
                continue;
            }
            b'"' | b'\'' => {
                i = after_quoted(bytes, i);
                continue;
            }
            b'.' => dots += 1,
            // Each absolute table header replaces the previous prefix.
            b'[' if !assignment => (),
            b']' if !assignment => {
                header = dots + 1;
                depth = header;
            }
            b'=' => {
                assignment = true;
                depth += dots;
                dots = 0;
            }
            b'[' | b'{' => {
                depth += 1;
                containers.push(depth);
            }
            b']' | b'}' | b',' => {
                if byte != b',' {
                    containers.pop();
                }
                depth = containers.last().copied().unwrap_or(header);
                dots = 0;
            }
            b'\n' if containers.is_empty() => {
                assignment = false;
                depth = header;
                dots = 0;
            }
            _ => (),
        }
        if depth > MAX_MANIFEST_NESTING {
            return Some(i);
        }
        i += 1;
    }
    None
}

// Ignore punctuation inside basic and literal strings, including multiline
// terminators with one or two extra quotes. TOML still decides syntax validity.
fn after_quoted(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let multiline = bytes[start..].starts_with(&[quote; 3]);
    let mut i = start + if multiline { 3 } else { 1 };
    while let Some(&byte) = bytes.get(i) {
        if byte == b'\\' && quote == b'"' {
            i += 2;
        } else if byte == quote {
            let first = i;
            while bytes.get(i) == Some(&quote) {
                i += 1;
            }
            if !multiline || i - first >= 3 {
                break;
            }
        } else {
            i += 1;
        }
    }
    i
}

pub(crate) fn locate(
    mut diagnostic: Diagnostic,
    name: &str,
    source: &str,
    span: std::ops::Range<usize>,
) -> Diagnostic {
    let (line, column) = crate::support::report::coordinates(source, span.start);
    diagnostic.primary = Some(Box::new(crate::support::report::Location {
        path: name.into(),
        start: span.start,
        end: span.end,
        line,
        column,
    }));
    diagnostic
}

pub fn text<'a>(name: &str, bytes: &'a [u8]) -> Result<&'a str, Diagnostic> {
    if bytes.len() <= MAX_MANIFEST_BYTES {
        if let Ok(text) = std::str::from_utf8(bytes) {
            if let Some(offset) = excessive_nesting(text) {
                let d = Diagnostic::error(
                    "invalid_manifest",
                    "qlirgo",
                    format!("{name} exceeds the manifest nesting limit of {MAX_MANIFEST_NESTING}."),
                );
                return Err(locate(d, name, text, offset..offset + 1));
            }
            return Ok(text);
        }
    }
    Err(Diagnostic::error(
        "invalid_manifest",
        "qlirgo",
        format!("{name} must be UTF-8 and at most {MAX_MANIFEST_BYTES} bytes."),
    ))
}

pub fn is_manifest(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| NAMES.contains(&name))
}

/// Select only after validating every present name; absence is not a parse fallback.
pub fn selected_name(files: &Files) -> Result<Option<&'static str>, Diagnostic> {
    if files
        .get(CANONICAL)
        .zip(files.get(LEGACY))
        .is_some_and(|(a, b)| a != b)
    {
        return Err(Diagnostic::error(
            "manifest_conflict",
            "qlirgo",
            "Qlirgo.toml and Qargo.toml must contain exactly identical bytes when both exist.",
        ));
    }
    for name in NAMES {
        if let Some(bytes) = files.get(name) {
            text(name, bytes)?;
        }
    }
    match (files.get(CANONICAL), files.get(LEGACY)) {
        (Some(_), _) => Ok(Some(CANONICAL)),
        (_, Some(_)) => Ok(Some(LEGACY)),
        _ => Ok(None),
    }
}

/// Normalize effective configuration only; original qrate inputs retain real labels.
pub fn normalize(files: &Files) -> Result<Files, Diagnostic> {
    normalize_with_paths(files).map(|(bytes, _)| bytes)
}

/// Select the captured configurations at and below a declared source root.
pub fn source_manifests(
    files: &Files,
    source_root: &str,
) -> Result<(Files, BTreeMap<String, String>), Diagnostic> {
    let prefix = format!("{source_root}/");
    let nested = files
        .iter()
        .filter_map(|(path, bytes)| {
            let relative = path.strip_prefix(&prefix)?;
            is_manifest(Path::new(relative)).then(|| (relative.to_owned(), bytes.clone()))
        })
        .collect();
    normalize_with_paths(&nested)
}

/// Preserve the selected filesystem label independently of the staged name.
pub fn normalize_with_paths(
    files: &Files,
) -> Result<(Files, BTreeMap<String, String>), Diagnostic> {
    let mut groups = BTreeMap::<String, Files>::new();
    for (label, bytes) in files {
        let path = Path::new(label);
        if portable_relative(path)? != *label || !is_manifest(path) {
            return Err(Diagnostic::error(
                "input",
                "qlirgo",
                "Expected a captured manifest path.",
            ));
        }
        let parent = path.parent().unwrap_or(Path::new(""));
        groups
            .entry(parent.to_string_lossy().into_owned())
            .or_default()
            .insert(
                path.file_name().unwrap().to_str().unwrap().into(),
                bytes.clone(),
            );
    }
    let mut result = Files::new();
    let mut paths = BTreeMap::new();
    for (parent, pair) in groups {
        if let Some(name) = selected_name(&pair)? {
            let label = if parent.is_empty() {
                CANONICAL.into()
            } else {
                format!("{parent}/{CANONICAL}")
            };
            let actual = Path::new(&parent).join(name);
            paths.insert(label.clone(), portable_relative(&actual)?);
            result.insert(label, pair[name].clone());
        }
    }
    Ok((result, paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_differing_pair_is_a_conflict_before_manifest_decoding() {
        let files = Files::from([
            (CANONICAL.into(), vec![255]),
            (LEGACY.into(), b"valid UTF-8".to_vec()),
        ]);
        assert_eq!(selected_name(&files).unwrap_err().id, "manifest_conflict");
        let same_invalid = Files::from([(CANONICAL.into(), vec![255]), (LEGACY.into(), vec![255])]);
        assert_eq!(
            selected_name(&same_invalid).unwrap_err().id,
            "invalid_manifest"
        );
    }
}
