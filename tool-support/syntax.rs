//! Syntax tools only. Remove this adapter when the pinned frontend includes
//! Qleisli #1369. Never use the parser's temporary input for checking or output.

use std::collections::BTreeMap;

use qleisli::frontend::ast::{Ident, Module, Span};
use qleisli::frontend::documentation::DocumentedModule;
use qleisli::frontend::lexer::{self, LexError, Token, TokenKind};
use qleisli::frontend::parser::{self, ParseError};

/// Let the linked lexer distinguish markers from comment text, including
/// nested comments. A marker and its alias form one original-source token.
pub fn lex(source: &str) -> Result<Vec<Token>, LexError> {
    if !source.contains('@') {
        return lexer::lex(source);
    }
    let masked = source.replace('@', "#");
    let mut input = lexer::lex(&masked)?.into_iter().peekable();
    let mut tokens: Vec<Token> = Vec::with_capacity(input.len());
    while let Some(token) = input.next() {
        let at = token.span;
        if token.kind != TokenKind::Hash || source.as_bytes()[at.start] != b'@' {
            tokens.push(token);
            continue;
        }
        if tokens.last().is_some_and(|prev| {
            prev.kind == TokenKind::DoubleColon
                || (prev.kind != TokenKind::Use
                    && prev.span.end == at.start
                    && source[..at.start]
                        .ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
        }) {
            return Err(LexError {
                message: "Expected a separate external path.".into(),
                span: at,
            });
        }
        if let Some(Token {
            kind: TokenKind::Ident(name),
            span,
        }) = input.next()
        {
            if name != "_"
                && input
                    .peek()
                    .is_some_and(|t| t.kind == TokenKind::DoubleColon)
            {
                tokens.push(Token {
                    kind: TokenKind::Ident(format!("@{name}")),
                    span: at.cover(span),
                });
                continue;
            }
        }
        return Err(LexError {
            message: "Expected a dependency alias followed by `::`.".into(),
            span: at,
        });
    }
    Ok(tokens)
}

pub fn parse_documented_module(source: &str) -> Result<DocumentedModule, ParseError> {
    parse_with_external_paths(source).map(|(module, _)| module)
}

/// The pinned AST omits the marker on references. Preserve its presence
/// when comparing written names, including paths with intervening trivia.
#[derive(Clone, Default)]
pub struct ExternalPaths(BTreeMap<usize, usize>);

impl ExternalPaths {
    pub fn key<'a>(&self, name: &'a Ident) -> (&'a str, bool) {
        (&name.text, self.0.contains_key(&name.span.start))
    }

    pub fn original_span(&self, mut span: Span) -> Span {
        if let Some(&start) = self.0.get(&span.start) {
            span.start = start;
        }
        span
    }
}

pub fn parse_with_external_paths(
    source: &str,
) -> Result<(DocumentedModule, ExternalPaths), ParseError> {
    if !source.contains('@') {
        return Ok((
            parser::parse_documented_module(source)?,
            ExternalPaths::default(),
        ));
    }
    // The 0.3.4 graph grammar parses a space in place of each marker.
    // Mask only actual tokens so doc comments retain their exact contents.
    let mut input = source.to_owned();
    let mut aliases = BTreeMap::new();
    for token in lex(source)? {
        if let TokenKind::Ident(name) = token.kind {
            if let Some(alias) = name.strip_prefix('@') {
                let start = token.span.start;
                input.replace_range(start..start + 1, " ");
                aliases.insert(token.span.end - alias.len(), start);
            }
        }
    }
    let paths = ExternalPaths(aliases);
    let mut documented = parser::parse_documented_module(&input).map_err(|mut error| {
        error.span = paths.original_span(error.span);
        error
    })?;
    // Imports are printed from expanded paths. Other signatures, layout
    // and source views use the original bytes at the parser's offsets.
    for import in &mut documented.syntax.uses {
        for (index, segment) in import.path.iter_mut().enumerate() {
            if let Some(&start) = paths.0.get(&segment.span.start) {
                if index != 0 {
                    return Err(ParseError {
                        message: "An external alias must start its path.".into(),
                        span: Span::new(start, start + 1),
                    });
                }
                segment.text.insert(0, '@');
                segment.span.start = start;
            }
        }
    }
    Ok((documented, paths))
}

pub fn parse_module(source: &str) -> Result<Module, ParseError> {
    parse_documented_module(source).map(|m| m.syntax)
}
