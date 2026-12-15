//! Deterministic source documentation and format-specific renderers.

mod budget;
mod evidence;
mod html;
mod markdown;
mod model;
mod supplemental;

use serde::{Deserialize, Serialize};

use crate::support::report::Diagnostic;
use crate::support::snapshot::Files;

use model::Document;

pub(super) const DISCLAIMER: &str = "Source documentation only; no type, ownership or contract verification is implied. Examples are not executed.";
const STDLIB_DISCLAIMER: &str = "Documentation generation is syntax-only. See the verification records for separately checked examples and Lean theorems.";

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    #[default]
    Markdown,
    Html,
    Both,
}

impl OutputFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "markdown" => Some(Self::Markdown),
            "html" => Some(Self::Html),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Html => "html",
            Self::Both => "both",
        }
    }

    pub fn output_leaf(self, include_private: bool) -> String {
        let visibility = if include_private { "all" } else { "public" };
        match self {
            Self::Markdown => visibility.into(),
            _ => format!("{visibility}-{}", self.name()),
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct StdIdentity {
    pub version: &'static str,
    pub edition: &'static str,
    pub manifest_sha256: String,
}

pub(super) struct StdReference<'a> {
    pub(super) identity: &'a StdIdentity,
    evidence: evidence::Inputs<'static>,
}

impl<'a> StdReference<'a> {
    pub(super) fn bundled(identity: &'a StdIdentity) -> Self {
        Self {
            identity,
            evidence: evidence::BUNDLED,
        }
    }

    pub(super) fn evidence_id(&self) -> String {
        self.evidence.identity()
    }
}

pub(crate) struct Rendered {
    pub(crate) files: Files,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

pub(super) fn render(
    files: &Files,
    include_private: bool,
    output_format: OutputFormat,
    std: Option<&StdReference<'_>>,
    reference: &super::ReferenceInputs<'_>,
) -> Result<Rendered, Diagnostic> {
    let document = Document::parse(files, include_private)?;
    let evidence = std
        .map(|stdlib| evidence::Evidence::load(&document, stdlib.identity, files, stdlib.evidence))
        .transpose()?;
    let std = std.map(|stdlib| stdlib.identity);
    let mut output = budget::Site::new(output_format);
    if output_format != OutputFormat::Html {
        markdown::render(&mut output, &document, std, evidence.as_ref())?;
    }
    let diagnostics = if output_format != OutputFormat::Markdown {
        html::render(&mut output, &document, std, reference, evidence.as_ref())?
    } else {
        Vec::new()
    };
    Ok(Rendered {
        files: output.files,
        diagnostics,
    })
}

fn url_path(path: &str) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            write!(output, "%{byte:02X}").expect("writing to a string");
        }
    }
    output
}

fn relative_link(from: &str, to: &str, fragment: Option<&str>) -> String {
    let prefix = "../".repeat(from.bytes().filter(|&byte| byte == b'/').count());
    let mut link = prefix + &url_path(to);
    if let Some(fragment) = fragment {
        link.push('#');
        link.push_str(&url_path(fragment));
    }
    link
}
