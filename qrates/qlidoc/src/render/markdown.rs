use std::fmt::Write;

use crate::support::snapshot::Files;

use super::model::{Declaration, Document, Module};
use super::{DISCLAIMER, StdIdentity, html, relative_link};

pub(super) fn render(output: &mut Files, document: &Document<'_>, std: Option<&StdIdentity>) {
    let mut index = if let Some(std) = std {
        format!(
            "# Qleisli standard library\n\nQleisli {} · edition {}\n\n{DISCLAIMER}\n\n",
            std.version, std.edition
        )
    } else {
        format!("# Qleisli documentation\n\n{DISCLAIMER}\n\n")
    };
    if document.modules.is_empty() {
        index.push_str("No source modules.\n");
    } else {
        index.push_str("## Modules\n\n");
    }
    for module in &document.modules {
        let path = module.path("md");
        writeln!(
            index,
            "- [{}]({})",
            markdown_text(&module.name),
            relative_link("index.md", &path, None)
        )
        .unwrap();
        output.insert(
            path,
            module_page(document, module, std.is_some()).into_bytes(),
        );
        if std.is_some() {
            // Use real anchors on the complete source listing, with escaped code.
            let listing = format!(
                "# Source {}\n\n[API reference]({})\n\n{}",
                markdown_text(&module.name),
                relative_link(&module.source_path("md"), &module.path("md"), None),
                html::source_listing(module.source, false)
            );
            output.insert(module.source_path("md"), listing.into_bytes());
        }
    }
    output.insert("index.md".into(), index.into_bytes());
}

fn module_page(document: &Document<'_>, module: &Module<'_>, show_source: bool) -> String {
    let mut page = format!(
        "# Module {}\n\n{DISCLAIMER}\n\n",
        markdown_text(&module.name)
    );
    page.push_str(&module.docs);
    if module.no_implicit_prelude {
        page.push_str("Implicit prelude: disabled.\n\n");
    }
    let path = module.path("md");
    for item in &module.items {
        if show_source {
            writeln!(page, "<a id=\"{}\"></a>\n", html::escaped(&item.anchor)).unwrap();
        }
        writeln!(
            page,
            "## {} ({})\n",
            markdown_text(&item.name),
            item.label()
        )
        .unwrap();
        if show_source {
            let source_path = module.source_path("md");
            let location = format!("L{}", item.line);
            let link = relative_link(&path, &source_path, Some(&location));
            writeln!(page, "[Source, line {}]({link})\n", item.line).unwrap();
            if let Declaration::Reexport(target) = &item.declaration {
                if let Some((module, target_item)) = document.resolve(target) {
                    let link = relative_link(&path, &module.path("md"), Some(&target_item.anchor));
                    writeln!(page, "[Declaration: {}]({link})\n", markdown_text(target)).unwrap();
                }
            }
        }
        render_source(&mut page, &item.signature);
        page.push_str(&item.docs);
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
                )
                .unwrap();
                render_source(&mut page, member.signature);
                page.push_str(&member.docs);
            }
            if *omitted_fields {
                page.push_str("Private fields are omitted.\n\n");
            }
        }
    }
    if module.items.is_empty() {
        page.push_str("No visible declarations.\n");
    }
    page
}

fn markdown_text(text: &str) -> String {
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

fn render_source(output: &mut String, source: &str) {
    let signature = source.trim_end().replace("\r\n", "\n");
    let longest = signature
        .split(|ch| ch != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    write!(output, "{fence}qli\n{signature}\n{fence}\n\n").unwrap();
}
