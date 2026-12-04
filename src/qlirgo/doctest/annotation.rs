//! Extract explicitly runnable examples from captured Markdown.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::report::{Diagnostic, Location, coordinates};
use crate::snapshot::Files;

pub(super) const MAX_EXAMPLES: usize = 64;
pub(super) const MAX_INPUT_MODULES: usize = 64;
pub(super) const MAX_SOURCE_BYTES: usize = 1 << 16;
pub(super) const MAX_OUTCOMES: usize = 256;
pub(super) const MAX_BITS: usize = 256;
pub(super) const TOLERANCE: f64 = 1e-9;
const MARKER: &str = "<!-- qlirgo-example";

pub(super) struct Example {
    pub id: String,
    pub entry: String,
    pub expected: Expectation,
    pub files: Files,
    pub location: Location,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Expectation {
    Bits {
        bits: String,
    },
    Distribution {
        probabilities: BTreeMap<String, f64>,
    },
}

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

pub(super) fn valid_bits(bits: &str) -> bool {
    bits.len() <= MAX_BITS && bits.bytes().all(|byte| matches!(byte, b'0' | b'1'))
}

pub(super) fn normalized(probabilities: &BTreeMap<String, f64>) -> bool {
    probabilities.first_key_value().is_some_and(|(first, _)| {
        probabilities.len() <= MAX_OUTCOMES
            && probabilities.iter().all(|(bits, p)| {
                bits.len() == first.len() && valid_bits(bits) && 0.0 < *p && *p <= 1.0
            })
            && (probabilities.values().sum::<f64>() - 1.0).abs() <= TOLERANCE
    })
}

struct Probabilities(BTreeMap<String, f64>);

impl<'de> Deserialize<'de> for Probabilities {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DistributionVisitor;
        impl<'de> Visitor<'de> for DistributionVisitor {
            type Value = Probabilities;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object with unique bit outcomes and numeric probabilities")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut result = BTreeMap::new();
                while let Some((key, value)) = map.next_entry()? {
                    if result.len() == MAX_OUTCOMES || result.insert(key, value).is_some() {
                        return Err(M::Error::custom(
                            "too many outcomes or a duplicate bit outcome",
                        ));
                    }
                }
                Ok(Probabilities(result))
            }
        }
        deserializer.deserialize_map(DistributionVisitor)
    }
}

#[derive(Deserialize)]
struct Header {
    expect: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunAnnotation {
    id: String,
    edition: String,
    expect: String,
    files: Vec<String>,
    entry: String,
    bits: Option<String>,
    probabilities: Option<Probabilities>,
}

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || (byte == b'_' && name.len() > 1))
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && qleisli::frontend::lexer::lex(name)
            .ok()
            .and_then(|tokens| tokens.into_iter().next())
            .is_some_and(|token| {
                matches!(token.kind, qleisli::frontend::lexer::TokenKind::Ident(_))
            })
}

pub(super) fn module_name(path: &str) -> Option<String> {
    let stem = path.strip_suffix(".qli")?;
    let mut parts = stem.split('/');
    if parts
        .next()
        .is_some_and(|root| root != "std" && identifier(root))
        && parts.all(identifier)
    {
        Some(stem.replace('/', "::"))
    } else {
        None
    }
}

fn example_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn at_document(path: &str, text: &str, range: Range<usize>) -> Location {
    let (line, column) = coordinates(text, range.start);
    Location {
        path: path.to_owned(),
        start: range.start,
        end: range.end,
        line,
        column,
    }
}

fn bad(location: &Location, message: impl Into<String>) -> Diagnostic {
    let mut diagnostic = Diagnostic::error("doc_test_input", "qlirgo", message);
    diagnostic.primary = Some(Box::new(location.clone()));
    diagnostic
}

fn read_fence<'a>(
    text: &str,
    events: &mut impl Iterator<Item = (Event<'a>, Range<usize>)>,
    location: &Location,
) -> Result<Vec<u8>, Diagnostic> {
    let Some((Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(kind))), span)) = events.next()
    else {
        return Err(bad(
            location,
            "Expected a fenced qli block for each declared file.",
        ));
    };
    if kind.as_ref() != "qli" || !closed_fence(&text[span]) {
        return Err(bad(
            location,
            "Expected a closed fenced block with the qli language.",
        ));
    }
    let mut bytes = Vec::new();
    for (event, _) in events {
        match event {
            Event::End(TagEnd::CodeBlock) => return Ok(bytes),
            Event::Text(text) if bytes.len() + text.len() <= MAX_SOURCE_BYTES => {
                bytes.extend_from_slice(text.as_bytes());
            }
            _ => return Err(bad(location, "An example module exceeds the 64 KiB limit.")),
        }
    }
    Err(bad(location, "Unclosed qli fence."))
}

fn closed_fence(raw: &str) -> bool {
    let mut lines = raw.lines();
    let Some(opening) = lines.next().map(str::trim_start) else {
        return false;
    };
    let Some(marker) = opening.as_bytes().first().copied() else {
        return false;
    };
    let needed = opening.bytes().take_while(|&byte| byte == marker).count();
    lines.last().is_some_and(|line| {
        let line = line.trim();
        matches!(marker, b'`' | b'~')
            && line.len() >= needed
            && line.bytes().all(|byte| byte == marker)
    })
}

pub(super) fn extract(documents: &Files) -> Result<Vec<Example>, Diagnostic> {
    let mut examples = Vec::new();
    for (label, bytes) in documents {
        let text = std::str::from_utf8(bytes).map_err(|_| {
            bad(
                &at_document(label, "", 0..0),
                "Markdown input must be UTF-8.",
            )
        })?;
        let mut ids = BTreeSet::new();
        let mut events = Parser::new(text).into_offset_iter().filter(|(event, _)| {
            !matches!(
                event,
                Event::Start(Tag::HtmlBlock) | Event::End(TagEnd::HtmlBlock)
            )
        });
        while let Some((event, span)) = events.next() {
            let Event::Html(comment) = event else {
                continue;
            };
            let comment = comment.trim_end_matches(['\r', '\n']);
            if !comment.starts_with(MARKER) {
                continue;
            }
            let location = at_document(label, text, span);
            let payload = comment
                .strip_prefix(MARKER)
                .and_then(|text| text.strip_prefix(' '))
                .and_then(|text| text.strip_suffix(" -->"))
                .filter(|text| !text.contains(['\r', '\n']))
                .ok_or_else(|| bad(&location, "Expected a one-line qlirgo-example annotation."))?;
            let Header { expect } = serde_json::from_str(payload)
                .map_err(|error| bad(&location, format!("Invalid example annotation: {error}")))?;
            match expect.as_str() {
                "check" | "reject" | "syntax" | "illustrative" => continue,
                "run" => {}
                _ => return Err(bad(&location, "Unknown documentation example expectation.")),
            }
            if examples.len() >= MAX_EXAMPLES {
                return Err(bad(
                    &location,
                    "At most 64 executable examples can be selected at once.",
                ));
            }
            let RunAnnotation {
                id,
                edition,
                expect,
                files,
                entry,
                bits,
                probabilities,
            } = serde_json::from_str(payload)
                .map_err(|error| bad(&location, format!("Invalid run annotation: {error}")))?;
            debug_assert_eq!(expect, "run");
            if edition != "2026" {
                return Err(bad(
                    &location,
                    "Executable examples require explicit edition 2026.",
                ));
            }
            if !example_id(&id) || !ids.insert(id.clone()) {
                return Err(bad(
                    &location,
                    "Invalid or repeated example ID in this document.",
                ));
            }
            let expected = match (bits, probabilities) {
                (Some(bits), None) if valid_bits(&bits) => Expectation::Bits { bits },
                (None, Some(Probabilities(probabilities))) if normalized(&probabilities) => {
                    Expectation::Distribution { probabilities }
                }
                _ => {
                    return Err(bad(
                        &location,
                        "Declare one expected bit string or normalized probability distribution.",
                    ));
                }
            };
            let mut modules = BTreeSet::new();
            if files.is_empty()
                || files.len() > MAX_INPUT_MODULES
                || !files
                    .iter()
                    .all(|label| module_name(label).is_some_and(|module| modules.insert(module)))
            {
                return Err(bad(
                    &location,
                    "Expected distinct, portable .qli module paths.",
                ));
            }
            if !entry
                .rsplit_once("::")
                .is_some_and(|(module, name)| modules.contains(module) && identifier(name))
            {
                return Err(bad(
                    &location,
                    "The entry must name a function in one of the example's modules.",
                ));
            }
            let captured = files
                .into_iter()
                .map(|label| {
                    read_fence(text, &mut events, &location).map(|content| (label, content))
                })
                .collect::<Result<_, _>>()?;
            examples.push(Example {
                id,
                entry,
                expected,
                files: captured,
                location,
            });
        }
    }
    Ok(examples)
}
