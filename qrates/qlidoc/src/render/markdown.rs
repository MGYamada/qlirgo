use std::fmt::Write;

use super::budget::Site;
use crate::support::report::Diagnostic;

use super::model::{Declaration, Document, Module};
use super::{DISCLAIMER, STDLIB_DISCLAIMER, StdIdentity, evidence::Evidence, html, relative_link};

pub(super) fn render(
    output: &mut Site,
    document: &Document<'_>,
    std: Option<&StdIdentity>,
    evidence: Option<&Evidence>,
) -> Result<(), Diagnostic> {
    let mut index = output.page("index.md");
    index.push_str(&if let Some(std) = std {
        format!(
            "# Qleisli standard library\n\nQleisli {} · edition {}\n\n{STDLIB_DISCLAIMER}\n\n",
            std.version, std.edition
        )
    } else {
        format!("# Qleisli documentation\n\n{DISCLAIMER}\n\n")
    })?;
    if let Some(evidence) = evidence {
        index.push_str("[Stdlib verification records](evidence.md)\n\n")?;
        output.insert(
            "evidence.md".into(),
            evidence.markdown(document).into_bytes(),
        )?;
    }
    if document.modules.is_empty() {
        index.push_str("No source modules.\n")?;
    } else {
        index.push_str("## Modules\n\n")?;
    }
    for module in &document.modules {
        let path = module.path("md");
        writeln!(
            index,
            "- [{}]({})",
            markdown_text(&module.name),
            relative_link("index.md", &path, None)
        )?;
        output.insert(
            path,
            module_page(output, document, module, std.is_some(), evidence)?.into_bytes(),
        )?;
        if std.is_some() {
            // Use real anchors on the complete source listing, with escaped code.
            let listing = format!(
                "# Source {}\n\n[API reference]({})\n\n{}",
                markdown_text(&module.name),
                relative_link(&module.source_path("md"), &module.path("md"), None),
                html::source_listing(output.page(&module.source_path("md")), module.source, false)?
            );
            output.insert(module.source_path("md"), listing.into_bytes())?;
        }
    }
    output.insert("index.md".into(), index.text.into_bytes())
}

fn module_page(
    output: &Site,
    document: &Document<'_>,
    module: &Module<'_>,
    show_source: bool,
    evidence: Option<&Evidence>,
) -> Result<String, Diagnostic> {
    let disclaimer = if evidence.is_some() {
        STDLIB_DISCLAIMER
    } else {
        DISCLAIMER
    };
    let path = module.path("md");
    let mut page = output.page(&path);
    write!(
        page,
        "# Module {}\n\n{disclaimer}\n\n",
        markdown_text(&module.name)
    )?;
    page.push_str(&module.docs)?;
    if module.no_implicit_prelude {
        page.push_str("Implicit prelude: disabled.\n\n")?;
    }
    for item in &module.items {
        if show_source {
            writeln!(page, "<a id=\"{}\"></a>\n", html::escaped(&item.anchor))?;
        }
        writeln!(
            page,
            "## {} ({})\n",
            markdown_text(&item.name),
            item.label()
        )?;
        if show_source {
            let source_path = module.source_path("md");
            let location = format!("L{}", item.line);
            let link = relative_link(&path, &source_path, Some(&location));
            writeln!(page, "[Source, line {}]({link})\n", item.line)?;
            if let Declaration::Reexport(target) = &item.declaration {
                if let Some((module, target_item)) = document.resolve(target) {
                    let link = relative_link(&path, &module.path("md"), Some(&target_item.anchor));
                    writeln!(page, "[Declaration: {}]({link})\n", markdown_text(target))?;
                }
            }
        }
        page.push_str(&fenced_code(&item.signature, "qli"))?;
        page.push_str(&item.docs)?;
        if let Some(evidence) = evidence {
            let api = format!("{}::{}", module.name, item.name);
            for (anchor, label) in evidence.links(&api) {
                let link = relative_link(&path, "evidence.md", Some(anchor));
                writeln!(
                    page,
                    "[Verification record: {}]({link})\n",
                    markdown_text(label)
                )?;
            }
        }
        if let Declaration::Type {
            members,
            omitted_fields,
        } = &item.declaration
        {
            for member in members {
                writeln!(
                    page,
                    "### {} ({})\n",
                    markdown_text(&member.name),
                    member.kind
                )?;
                page.push_str(&fenced_code(member.signature, "qli"))?;
                page.push_str(&member.docs)?;
            }
            if *omitted_fields {
                page.push_str("Private fields are omitted.\n\n")?;
            }
        }
    }
    if module.items.is_empty() {
        page.push_str("No visible declarations.\n")?;
    }
    Ok(page.text)
}

pub(super) fn markdown_text(text: &str) -> String {
    let mut output = String::new();
    for ch in text.chars() {
        match ch {
            '\\' | '`' | '*' | '_' | '[' | ']' | '#' | '<' | '>' | '&' | '|' => {
                write!(output, "&#{};", ch as u32).unwrap();
            }
            '\r' | '\n' => output.push(' '),
            _ => output.push(ch),
        }
    }
    output
}

pub(super) fn fenced_code(source: &str, language: &str) -> String {
    let signature = source.trim_end().replace("\r\n", "\n");
    let longest = signature
        .split(|ch| ch != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    format!("{fence}{language}\n{signature}\n{fence}\n\n")
}
