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
        let Some((keyword, rest)) = text.split_once(char::is_whitespace) else {
            if text.trim_end() == "end" {
                scopes.pop();
            } else if text.trim_end() == "section" {
                scopes.push(None);
            }
            continue;
        };
        let rest = rest.trim();
        match keyword {
            "namespace" if qualified_identifier(rest) => scopes.push(Some(rest.to_owned())),
            "section" => scopes.push(None),
            "end" => {
                scopes.pop();
            }
            "theorem" | "lemma" | "def" => {
                let Some((signature, name)) = lean_header(&text, rest) else {
                    omitted.push(index + 1);
                    continue;
                };
                let qualified = if let Some(root) = name.strip_prefix("_root_.") {
                    root.to_owned()
                } else {
                    scopes
                        .iter()
                        .filter_map(Option::as_deref)
                        .chain([name])
                        .collect::<Vec<_>>()
                        .join(".")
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

fn lean_header<'a>(text: &'a str, rest: &'a str) -> Option<(&'a str, &'a str)> {
    let mut binders = Vec::new();
    let mut quoted = false;
    let mut escape = false;
    let name = rest
        .split(|ch: char| ch.is_whitespace() || ":([{".contains(ch))
        .next()?;
    if !qualified_identifier(name) {
        return None;
    }
    for (offset, ch) in text.char_indices() {
        if escape {
            escape = false;
        } else if quoted && ch == '\\' {
            escape = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if !quoted {
            match ch {
                '(' => binders.push(')'),
                '[' => binders.push(']'),
                '{' => binders.push('}'),
                '⦃' => binders.push('⦄'),
                ')' | ']' | '}' | '⦄' if binders.pop() != Some(ch) => return None,
                ':' if binders.is_empty() && text[offset..].starts_with(":=") => {
                    return Some((text[..offset].trim_end(), name));
                }
                _ => {}
            }
        }
    }
    None
}

#[derive(Default)]
struct LexicalState {
    block_comments: usize,
    braces: usize,
    in_string: bool,
}

impl LexicalState {
    fn at_top_level(&self) -> bool {
        self.block_comments == 0 && self.braces == 0 && !self.in_string
    }

    fn uncomment(&mut self, raw: &str, language: Language) -> String {
        let (open, close, line_comment) = match language {
            Language::Qlt => ("/*", "*/", "//"),
            Language::Lean => ("/-", "-/", "--"),
        };
        let mut text = String::new();
        let mut tail = raw;
        let mut escaped = false;
        while let Some(ch) = tail.chars().next() {
            if !self.in_string && tail.starts_with(open) {
                self.block_comments += 1;
                tail = &tail[open.len()..];
                if self.block_comments == 1 {
                    text.push(' ');
                }
                continue;
            }
            if self.block_comments != 0 && tail.starts_with(close) {
                self.block_comments -= 1;
                tail = &tail[close.len()..];
                continue;
            }
            if self.block_comments == 0 {
                if !self.in_string && tail.starts_with(line_comment) {
                    break;
                }
                if escaped {
                    escaped = false;
                } else if self.in_string && ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    self.in_string = !self.in_string;
                } else if !self.in_string && language == Language::Qlt {
                    match ch {
                        '{' => self.braces += 1,
                        '}' => self.braces = self.braces.saturating_sub(1),
                        _ => {}
                    }
                }
                text.push(ch);
            }
            tail = &tail[ch.len_utf8()..];
        }
        text
    }
}
