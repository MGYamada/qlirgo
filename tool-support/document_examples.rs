//! Shared input and result types for executable documentation examples.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::support::report::Location;
use crate::support::snapshot::Files;

pub const MAX_INPUT_MODULES: usize = 64;
pub const MAX_OUTCOMES: usize = 256;
pub const MAX_BITS: usize = 256;
pub const TOLERANCE: f64 = 1e-9;

pub struct Example {
    pub id: String,
    pub entry: String,
    pub expected: Expectation,
    pub files: Files,
    pub location: Location,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Expectation {
    Bits {
        bits: String,
    },
    Distribution {
        probabilities: BTreeMap<String, f64>,
    },
}

pub fn valid_bits(bits: &str) -> bool {
    bits.len() <= MAX_BITS && bits.bytes().all(|byte| matches!(byte, b'0' | b'1'))
}

pub fn normalized(probabilities: &BTreeMap<String, f64>) -> bool {
    probabilities.first_key_value().is_some_and(|(first, _)| {
        probabilities.len() <= MAX_OUTCOMES
            && probabilities.iter().all(|(bits, p)| {
                bits.len() == first.len() && valid_bits(bits) && 0.0 < *p && *p <= 1.0
            })
            && (probabilities.values().sum::<f64>() - 1.0).abs() <= TOLERANCE
    })
}

pub fn identifier(name: &str) -> bool {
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

pub fn module_name(path: &str) -> Option<String> {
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
