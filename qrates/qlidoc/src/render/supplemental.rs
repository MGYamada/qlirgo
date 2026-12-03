//! Conservative header extraction for QLT design fixtures and written Lean declarations.

use crate::support::report::Diagnostic;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Qlt,
    Lean,
}

impl Language {
    pub fn key(self) -> &'static str {
        match self {
            Self::Qlt => "qlt",
            Self::Lean => "lean",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Qlt => "QLT Draft",
            Self::Lean => "Lean",
        }
    }

    pub fn directory(self) -> &'static str {
        match self {
            Self::Qlt => "tests",
            Self::Lean => "proofs",
        }
    }

    pub fn scope(self) -> &'static str {
        match self {
            Self::Qlt => {
                "Draft #[test] and #[test(name in start..=end)] headers followed by a single-line function header. Tests are not executed."
            }
            Self::Lean => {
                "Single-line, unindented theorem, lemma and def headers in named namespaces and sections. Proofs are not included or checked."
            }
        }
    }
}

pub(super) struct Header {
    pub name: String,
    pub qualified: String,
    pub signature: String,
    pub docs: String,
    pub line: usize,
}

pub(super) struct Reference<'a> {
    pub source: &'a str,
    pub language: Language,
    pub label: &'a str,
    pub headers: Vec<Header>,
    pub omitted: Vec<usize>,
}

impl<'a> Reference<'a> {
    pub fn parse(label: &'a str, bytes: &'a [u8], language: Language) -> Result<Self, Diagnostic> {
        let suffix = format!(".{}", language.key());
        if !label.ends_with(&suffix)
            || crate::support::snapshot::portable_relative(std::path::Path::new(label))? != label
        {
            return Err(super::super::output_error("Invalid reference input path."));
        }
        let source = std::str::from_utf8(bytes).map_err(|_| {
            Diagnostic::error(
                "source_encoding",
                "tool",
                format!("Reference source must be UTF-8: {label}"),
            )
        })?;
        let stem = label.strip_suffix(&suffix).expect("validated extension");
        let (headers, omitted) = match language {
            Language::Qlt => qlt(source, &stem.replace('/', "::")),
            Language::Lean => lean(source),
        };
        Ok(Self {
            source,
            language,
            label,
            headers,
            omitted,
        })
    }

    pub fn path(&self) -> String {
        format!("{}/{}.html", self.language.directory(), self.label)
    }

    pub fn source_path(&self) -> String {
        format!("test-source/{}.html", self.label)
    }
}

fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_alphabetic())
        && chars.all(|ch| ch == '_' || ch == '\'' || ch.is_alphanumeric())
}

fn qualified_identifier(name: &str) -> bool {
    name.split('.').all(identifier)
}

fn test_attribute(text: &str) -> bool {
    if text == "#[test]" {
        return true;
    }
    let Some(binding) = text
        .strip_prefix("#[test(")
        .and_then(|text| text.strip_suffix(")]"))
    else {
        return false;
    };
    let Some((name, range)) = binding.split_once(" in ") else {
        return false;
    };
    let Some((start, end)) = range.split_once("..=") else {
        return false;
    };
    identifier(name)
        && [start, end]
            .into_iter()
            .all(|bound| !bound.is_empty() && bound.bytes().all(|byte| byte.is_ascii_digit()))
}

fn qlt(source: &str, module: &str) -> (Vec<Header>, Vec<usize>) {
    let mut headers = Vec::new();
    let mut omitted = Vec::new();
    let mut docs = Vec::new();
    let mut pending = None;
    let mut lexer = LexicalState::default();
    for (index, raw) in source.lines().enumerate() {
        let line = index + 1;
        let top_level = lexer.at_top_level();
        let text = lexer.uncomment(raw, Language::Qlt);
        let trimmed = text.trim();
        if top_level {
            if let Some((attribute_line, attribute)) = pending.take() {
                if let Some((signature, name)) = test_function(trimmed) {
                    headers.push(Header {
                        qualified: format!("{module}::{name}"),
                        name: name.into(),
                        signature: format!("{attribute}\n{signature}"),
                        docs: docs.join("\n"),
                        line: attribute_line,
                    });
                    docs.clear();
                    continue;
                }
                omitted.push(attribute_line);
                docs.clear();
            }
            if let Some(comment) = raw.trim_start().strip_prefix("///") {
                docs.push(comment.trim_start().to_owned());
            } else if test_attribute(trimmed) {
                pending = Some((line, trimmed.to_owned()));
            } else {
                if trimmed.starts_with("#[test") {
                    omitted.push(line);
                }
                docs.clear();
            }
        }
    }
    if let Some((line, _)) = pending {
        omitted.push(line);
    }
    (headers, omitted)
}

fn test_function(text: &str) -> Option<(&str, &str)> {
    let (signature, _) = text.split_once('{')?;
    let declaration = signature.strip_prefix("fn ")?;
    let (name, parameters) = declaration.split_once('(')?;
    let parameters = parameters.trim_end().strip_suffix(')')?.trim();
    (identifier(name.trim())
        && (parameters.is_empty()
            || parameters.split(',').all(|param| {
                param
                    .split_once(':')
                    .is_some_and(|(name, ty)| identifier(name.trim()) && identifier(ty.trim()))
            })))
    .then_some((signature.trim_end(), name.trim()))
}

fn lean(source: &str) -> (Vec<Header>, Vec<usize>) {
    let mut headers = Vec::new();
    let mut omitted = Vec::new();
    let mut scopes = Vec::new();
    let mut lexer = LexicalState::default();
    for (index, raw) in source.lines().enumerate() {
        let top_level = lexer.at_top_level();
        let text = lexer.uncomment(raw, Language::Lean);
        if !top_level {
            continue;
        }
        let (keyword, rest) = text.split_once(char::is_whitespace).unwrap_or((&text, ""));
        let rest = rest.trim();
        match keyword {
            "namespace" => {
                if let Some(components) = lean_scope_components(rest) {
                    scopes.extend(
                        components
                            .into_iter()
                            .map(|name| LeanScope::Namespace(name.into())),
                    );
                } else {
                    scopes.push(LeanScope::UnknownNamespace);
                }
            }
            "section" => {
                let depth = lean_scope_components(rest).map_or(1, |components| components.len());
                scopes.extend((0..depth).map(|_| LeanScope::Section));
            }
            "end" => {
                let depth = lean_scope_components(rest).map_or(1, |components| components.len());
                scopes.truncate(scopes.len().saturating_sub(depth));
            }
            "theorem" | "lemma" | "def" => {
                let Some((signature, name)) = lean_header(&text, rest) else {
                    omitted.push(index + 1);
                    continue;
                };
                let Some(qualified) = lean_qualified_name(&scopes, name) else {
                    omitted.push(index + 1);
                    continue;
                };
                headers.push(Header {
                    name: name.into(),
                    qualified,
                    signature: signature.to_owned(),
                    docs: String::new(),
                    line: index + 1,
                });
            }
            _ => {}
        }
    }
    (headers, omitted)
}

enum LeanScope {
    Namespace(String),
    Section,
    UnknownNamespace,
}

fn lean_scope_components(mut header: &str) -> Option<Vec<&str>> {
    let mut components = Vec::new();
    loop {
        let length = if let Some(quoted) = header.strip_prefix('«') {
            '«'.len_utf8() + quoted.find('»')? + '»'.len_utf8()
        } else {
            let length = header.find('.').unwrap_or(header.len());
            if !identifier(header[..length].trim_end_matches(['!', '?'])) {
                return None;
            }
            length
        };
        let (component, rest) = header.split_at(length);
        components.push(component);
        if rest.is_empty() {
            return Some(components);
        }
        header = rest.strip_prefix('.')?;
    }
}

fn lean_qualified_name(scopes: &[LeanScope], name: &str) -> Option<String> {
    if let Some(root) = name.strip_prefix("_root_.") {
        return Some(root.to_owned());
    }
    let mut path = Vec::new();
    for scope in scopes {
        match scope {
            LeanScope::Namespace(name) => path.push(name.as_str()),
            LeanScope::Section => {}
            LeanScope::UnknownNamespace => return None,
        }
    }
    path.push(name);
    Some(path.join("."))
}

fn lean_header<'a>(text: &'a str, rest: &'a str) -> Option<(&'a str, &'a str)> {
    let mut binders = Vec::new();
    let name = rest
        .split(|ch: char| ch.is_whitespace() || ":([{".contains(ch))
        .next()?;
    if !qualified_identifier(name) {
        return None;
    }
    let mut tail = text;
    while let Some(ch) = tail.chars().next() {
        if let Some((literal, opening)) = Literal::opening(text, tail, Language::Lean) {
            let closing = literal.closing_end(&tail[opening..])?;
            tail = &tail[opening + closing..];
            continue;
        }
        match ch {
            '(' => binders.push(')'),
            '[' => binders.push(']'),
            '{' => binders.push('}'),
            '⦃' => binders.push('⦄'),
            ')' | ']' | '}' | '⦄' if binders.pop() != Some(ch) => return None,
            ':' if binders.is_empty() && tail.starts_with(":=") => {
                return Some((text[..text.len() - tail.len()].trim_end(), name));
            }
            _ => {}
        }
        tail = &tail[ch.len_utf8()..];
    }
    None
}

#[derive(Clone, Copy)]
enum Literal {
    String,
    RawString(usize),
    QuotedIdentifier,
    Character,
}

impl Literal {
    fn opening(line: &str, tail: &str, language: Language) -> Option<(Self, usize)> {
        let ch = tail.chars().next()?;
        if ch == '"' {
            return Some((Self::String, 1));
        }
        if language != Language::Lean {
            return None;
        }
        if ch == '«' {
            return Some((Self::QuotedIdentifier, ch.len_utf8()));
        }
        if !matches!(ch, 'r' | '\'') {
            return None;
        }
        let previous = line[..line.len() - tail.len()].chars().next_back();
        if previous.is_some_and(|ch| ch.is_alphanumeric() || "_'.!?»".contains(ch)) {
            return None;
        }
        match ch {
            'r' => {
                let hashes = tail[1..].bytes().take_while(|&byte| byte == b'#').count();
                tail[1 + hashes..]
                    .starts_with('"')
                    .then_some((Self::RawString(hashes), 2 + hashes))
            }
            '\'' if Self::Character.closing_end(&tail[1..]).is_some() => Some((Self::Character, 1)),
            _ => None,
        }
    }

    /// Count through the closing delimiter from a position inside the literal.
    fn closing_end(self, text: &str) -> Option<usize> {
        match self {
            Self::String => {
                let mut chars = text.char_indices();
                while let Some((offset, ch)) = chars.next() {
                    match ch {
                        '"' => return Some(offset + 1),
                        '\\' => {
                            chars.next();
                        }
                        _ => {}
                    }
                }
                None
            }
            Self::RawString(hashes) => text.match_indices('"').find_map(|(offset, _)| {
                let end = offset + 1 + hashes;
                text.as_bytes()
                    .get(offset + 1..end)
                    .filter(|suffix| suffix.iter().all(|&byte| byte == b'#'))
                    .map(|_| end)
            }),
            Self::QuotedIdentifier => text.find('»').map(|offset| offset + '»'.len_utf8()),
            Self::Character => {
                let mut chars = text.chars();
                if chars.next()? == '\\' {
                    let digits = match chars.next()? {
                        'x' => 2,
                        'u' => 4,
                        '\\' | '"' | '\'' | 'r' | 'n' | 't' => 0,
                        _ => return None,
                    };
                    for _ in 0..digits {
                        if !chars.next()?.is_ascii_hexdigit() {
                            return None;
                        }
                    }
                }
                (chars.next()? == '\'').then(|| text.len() - chars.as_str().len())
            }
        }
    }
}

#[derive(Default)]
struct LexicalState {
    block_comments: usize,
    braces: usize,
    literal: Option<Literal>,
}

impl LexicalState {
    fn at_top_level(&self) -> bool {
        self.block_comments == 0 && self.braces == 0 && self.literal.is_none()
    }

    fn uncomment(&mut self, raw: &str, language: Language) -> String {
        let (open, close, line_comment) = match language {
            Language::Qlt => ("/*", "*/", "//"),
            Language::Lean => ("/-", "-/", "--"),
        };
        let mut text = String::new();
        let mut tail = raw;
        while let Some(ch) = tail.chars().next() {
            if let Some(literal) = self.literal {
                let Some(end) = literal.closing_end(tail) else {
                    text.push_str(tail);
                    break;
                };
                text.push_str(&tail[..end]);
                tail = &tail[end..];
                self.literal = None;
                continue;
            }
            if tail.starts_with(open) {
                self.block_comments += 1;
                tail = &tail[open.len()..];
                if self.block_comments == 1 {
                    text.push(' ');
                }
                continue;
            }
            if self.block_comments != 0 {
                if tail.starts_with(close) {
                    self.block_comments -= 1;
                    tail = &tail[close.len()..];
                } else {
                    tail = &tail[ch.len_utf8()..];
                }
                continue;
            }
            if tail.starts_with(line_comment) {
                break;
            }
            if let Some((literal, opening)) = Literal::opening(raw, tail, language) {
                self.literal = Some(literal);
                text.push_str(&tail[..opening]);
                tail = &tail[opening..];
                continue;
            }
            if language == Language::Qlt {
                match ch {
                    '{' => self.braces += 1,
                    '}' => self.braces = self.braces.saturating_sub(1),
                    _ => {}
                }
            }
            text.push(ch);
            tail = &tail[ch.len_utf8()..];
        }
        text
    }
}
