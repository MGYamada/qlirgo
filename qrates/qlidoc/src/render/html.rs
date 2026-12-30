use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

use crate::support::syntax::lex;
use pulldown_cmark::{
    BrokenLink, CodeBlockKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html,
};
use qleisli::frontend::lexer::TokenKind;

use super::super::examples::{extract_document, normalize_fence_tabs};
use crate::support::{
    document_examples::{Example, Expectation},
    report::Diagnostic,
    snapshot::{Files, portable_relative},
};

use super::budget::{Page, Site};
use super::model::{Declaration, Document, Module};
use super::supplemental::{Reference, ReferenceRoot};
use super::{
    DISCLAIMER, STDLIB_DISCLAIMER, StdIdentity, evidence::Evidence, relative_link, url_path,
};

const STYLESHEET: &str = "assets/qlidoc.css";
const SCRIPT: &str = "assets/qlidoc.js";
const CLIENT: &str = include_str!("client.js");
const STYLES: &str = include_str!("style.css");
const MARKDOWN: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH);
const PROSE_OPTIONS: Options = MARKDOWN.union(Options::ENABLE_MATH);

fn insert_assets(output: &mut Site) -> Result<(), Diagnostic> {
    // Use the existing two local assets so the deployment inventory and
    // publication limits also cover the renderer and its embedded fonts.
    let math = output.files.iter().any(|(path, bytes)| {
        // Author HTML and code are escaped. Only Markdown math events
        // produce these spans in the pages that survived visibility filtering.
        path.ends_with(".html")
            && std::str::from_utf8(bytes)
                .is_ok_and(|html| html.contains(r#"<span class="math math-"#))
    });
    let mut css = STYLES.as_bytes().to_vec();
    let mut script = CLIENT.as_bytes().to_vec();
    if math {
        css.extend_from_slice(include_bytes!("katex/katex.min.css"));
        css.extend_from_slice(include_bytes!("math.css"));
        script.extend_from_slice(
            concat!("\n/*!\n", include_str!("katex/LICENSE.txt"), "*/\n").as_bytes(),
        );
        // The pinned renderer duplicates two SVG width attributes as inline
        // styles. Keep the vendored bytes intact. Omit the blocked styles in
        // the local bundle and use the existing width attributes in math.js.
        let renderer = include_str!("katex/katex.min.js")
            .replace(r#"style:"width:"+N(o),"#, "")
            .replace(r#"style:"width:"+N(n),"#, "");
        script.extend_from_slice(renderer.as_bytes());
        script.extend_from_slice(concat!("\n", include_str!("math.js")).as_bytes());
    }
    output.insert(STYLESHEET.into(), css)?;
    output.insert(SCRIPT.into(), script)
}

pub(super) fn render(
    output: &mut Site,
    document: &Document<'_>,
    std: Option<&StdIdentity>,
    inputs: &super::super::ReferenceInputs<'_>,
    evidence: Option<&Evidence>,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    let module_stems: BTreeSet<_> = document.modules.iter().map(|module| module.stem).collect();
    let mut warnings = LinkWarnings::default();
    let guides = prepare_guides(
        inputs.markdown,
        inputs.qrate_link_roots.map(|[_, docs]| docs),
        &mut warnings,
    )?;
    let include_source = std.is_some() || inputs.html.include_source;
    let links = ReferenceLinks {
        module_stems: &module_stems,
        guides: &guides,
        qrate_roots: inputs.qrate_link_roots,
        include_source,
    };
    let brand = if let Some(name) = inputs.qrate_name {
        name
    } else if std.is_some() {
        "Qleisli std"
    } else if document.modules.is_empty() && !inputs.markdown.is_empty() {
        "Qleisli documentation"
    } else {
        "Qleisli API"
    };
    let heading = if let Some(name) = inputs.qrate_name {
        format!("{name} documentation")
    } else if std.is_some() {
        "Standard library".to_owned()
    } else {
        "Documentation".to_owned()
    };
    let disclaimer = if evidence.is_some() {
        STDLIB_DISCLAIMER
    } else {
        DISCLAIMER
    };
    let mut index = output.page("index.html");
    write!(
        index,
        r#"<h1>{}</h1><p class="notice">{disclaimer}</p>"#,
        escaped(&heading)
    )?;
    if let Some(std) = std {
        write!(
            index,
            r#"<p class="metadata">Qleisli {} · Edition {}</p>"#,
            std.version, std.edition
        )?;
    }
    // Keep the full module sidebar for the fixed-size bundled library.
    let sidebar = if std.is_some() {
        &document.modules[..]
    } else {
        &[]
    };
    if let Some(evidence) = evidence {
        index.push_str(r#"<p><a href="evidence.html">Stdlib verification records</a></p>"#)?;
        output.insert(
            "evidence.html".into(),
            layout(
                "evidence.html",
                brand,
                "Verification records",
                sidebar,
                &evidence.html(document),
            )
            .into_bytes(),
        )?;
    }
    if document.modules.is_empty() {
        index.push_str("<p>No source modules.</p>")?;
    } else {
        index.push_str(r#"<h2>Modules</h2><ul class="module-grid">"#)?;
        for module in &document.modules {
            let module_url = url_path(&module.path("html"));
            write!(
                index,
                r#"<li><a href="{module_url}"><code>{}</code></a>"#,
                escaped(&module.name),
            )?;
            // A preview is optional. Never expand an unbounded first line
            // into a list of individually rebased URLs on the index.
            if let Some(summary) = module
                .docs
                .lines()
                .find(|line| !line.trim().is_empty())
                .filter(|line| line.len() <= 4096)
            {
                let markdown = normalize_prose(&module.docs);
                let module_parser = Parser::new_ext(&markdown, PROSE_OPTIONS);
                let references = module_parser.reference_definitions();
                let parser = Parser::new_with_broken_link_callback(
                    summary,
                    PROSE_OPTIONS,
                    Some(|link: BrokenLink<'_>| {
                        references.get(&link.reference).map(|definition| {
                            (
                                definition.dest.clone(),
                                definition.title.clone().unwrap_or(CowStr::Borrowed("")),
                            )
                        })
                    }),
                );
                let from = module.path("md");
                render_prose(&mut index, parser, |url| {
                    links.destination(&from, Some(&module_url), url)
                })?;
            }
            index.push_str("</li>")?;
        }
        index.push_str("</ul>")?;
    }
    render_guides(output, &mut index, &links, brand, sidebar, &mut warnings)?;
    let mut extra = Vec::new();
    for (root, files) in [
        (ReferenceRoot::Source, Some(inputs.html.qlt)),
        (ReferenceRoot::Tests, Some(inputs.qrate_tests)),
        (ReferenceRoot::Proofs, inputs.html.proofs),
    ] {
        let Some(files) = files else { continue };
        if files.is_empty() {
            continue;
        }
        write!(
            index,
            r#"<h2>{}</h2><ul class="module-grid">"#,
            root.heading()
        )?;
        for (label, bytes) in files {
            let reference = Reference::parse(label, bytes, root)?;
            write!(
                index,
                r#"<li><a href="{}"><code>{}</code></a></li>"#,
                url_path(&reference.path()),
                escaped(reference.label)
            )?;
            extra.push(reference);
        }
        index.push_str("</ul>")?;
    }
    index.push_str(r#"<p><a href="search.html">Browse all declarations</a></p>"#)?;
    output.insert(
        "index.html".into(),
        layout("index.html", brand, &heading, &[], &index.text).into_bytes(),
    )?;
    let mut items = output.page("search.html");
    let mut languages = BTreeSet::new();
    for module in &document.modules {
        for item in &module.items {
            languages.insert("qli");
            let qualified = format!("{}::{}", module.name, item.name);
            let (target, declaration) = document.resolve(&qualified).unwrap_or((module, item));
            let kind = match item.declaration {
                Declaration::Reexport(_) => "reexport",
                Declaration::Type { .. } => "type",
                Declaration::Function => "function",
            };
            search_entry(
                &mut items,
                "qli",
                kind,
                &qualified,
                &relative_link(
                    "search.html",
                    &target.path("html"),
                    Some(&declaration.anchor),
                ),
                &item.signature,
                &summary_html(&item.docs),
            )?;
        }
    }
    for reference in extra {
        if !reference.headers.is_empty() {
            languages.insert(reference.root.language().key());
        }
        supplemental_page(
            output,
            reference,
            brand,
            inputs.html.include_source,
            &mut items,
        )?;
    }
    output.insert(
        "search.html".into(),
        layout(
            "search.html",
            brand,
            "All items",
            &[],
            &search_page(&items.text, &languages),
        )
        .into_bytes(),
    )?;
    for module in &document.modules {
        let path = module.path("html");
        let content = module_page(
            output,
            document,
            module,
            include_source,
            &links,
            evidence,
            &mut warnings,
        )?;
        output.insert(
            path.clone(),
            layout(&path, brand, &module.name, sidebar, &content).into_bytes(),
        )?;
        if include_source {
            let source_path = module.source_path("html");
            let heading = format!("Source for {}", module.name);
            let listing = format!(
                r#"<h1>{}</h1><p><a href="{}">Module reference</a></p>{}"#,
                escaped(&heading),
                relative_link(&source_path, &path, None),
                source_listing(output.page(&source_path), module.source, true)?,
            );
            output.insert(
                source_path.clone(),
                layout(&source_path, brand, &heading, sidebar, &listing).into_bytes(),
            )?;
        }
    }
    insert_assets(output)?;
    Ok(warnings.finish())
}

struct Guide<'a> {
    source: &'a str,
    heading_ids: Vec<String>,
    summaries: BTreeMap<usize, [Event<'static>; 3]>,
    heading: Option<String>,
    aliases: BTreeMap<String, String>,
    fragments: BTreeMap<String, String>,
}

// Hide block syntax between stand-alone display delimiters from the
// Markdown block parser, preserving all offsets. Restore the original
// bytes only in a math event, never as HTML. Code and HTML are opaque.
fn normalize_prose(source: &str) -> Cow<'_, str> {
    let mut normalized = normalize_fence_tabs(source);
    if !source.contains("$$") {
        return normalized;
    }
    let protected = Parser::new_ext(&normalized, MARKDOWN)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(
                event,
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) | Event::Code(_) | Event::Html(_)
            )
            .then_some(range)
        })
        .collect::<Vec<_>>();
    let mut open = None;
    let mut offset = 0;
    let mut regions = protected.into_iter().peekable();
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        while regions.peek().is_some_and(|r| r.end <= start) {
            regions.next();
        }
        if regions.peek().is_some_and(|r| r.start < offset) {
            open = None;
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent > 3 || line[indent..].trim_end_matches([' ', '\t', '\r', '\n']) != "$$" {
            continue;
        }
        let marker = start + indent;
        if let Some(from) = open.take() {
            normalized
                .to_mut()
                .replace_range(from..marker, &"x".repeat(marker - from));
        } else {
            open = Some(marker + 2);
        }
    }
    normalized
}

fn prose_parser<'a>(
    original: &'a str,
    normalized: &'a str,
) -> impl Iterator<Item = (Event<'a>, std::ops::Range<usize>)> {
    let mut code_block = false;
    Parser::new_ext(normalized, PROSE_OPTIONS)
        .into_offset_iter()
        .map(move |(event, range)| {
            let event = match event {
                Event::Start(Tag::CodeBlock(_)) => {
                    code_block = true;
                    event
                }
                Event::End(TagEnd::CodeBlock) => {
                    code_block = false;
                    event
                }
                Event::DisplayMath(_) if original[range.clone()] != normalized[range.clone()] => {
                    Event::DisplayMath(original[range.start + 2..range.end - 2].into())
                }
                Event::Text(text)
                    if code_block
                        && original[range.clone()] != normalized[range.clone()]
                        && normalized[range.clone()] == *text =>
                {
                    Event::Text(original[range.clone()].into())
                }
                event => event,
            };
            (event, range)
        })
}

fn prepare_guides<'a>(
    guides: &'a Files,
    docs_root: Option<&str>,
    warnings: &mut LinkWarnings,
) -> Result<BTreeMap<&'a str, Guide<'a>>, Diagnostic> {
    let mut prepared = BTreeMap::new();
    for (label, bytes) in guides {
        label
            .strip_suffix(".md")
            .filter(|stem| !stem.is_empty())
            .filter(|_| portable_relative(Path::new(label)).ok().as_deref() == Some(label.as_str()))
            .ok_or_else(|| super::super::output_error("Expected a canonical Markdown path."))?;
        let source = std::str::from_utf8(bytes).map_err(|_| {
            super::super::output_error(format!("Markdown input must be UTF-8: {label}"))
        })?;
        let mut examples = Vec::new();
        let display_label =
            docs_root.map_or_else(|| label.clone(), |root| format!("{root}/{label}"));
        if let Err(diagnostic) = extract_document(&display_label, bytes, &mut examples) {
            warnings.annotation(diagnostic);
        }
        let summaries = examples
            .iter()
            .map(|example| (example.location.start, example_summary(example)))
            .collect();
        // Keep only information needed for links between guides. In particular,
        // do not copy a reference definition into every use before rendering.
        let normalized = normalize_prose(source);
        // Keep existing guide titles, links and bookmarks even when a
        // heading contains TeX that is typeset in the visible heading.
        let (heading, heading_ids, aliases, fragments) =
            guide_headings(Parser::new_ext(&normalized, MARKDOWN));
        prepared.insert(
            label.as_str(),
            Guide {
                source,
                heading_ids,
                summaries,
                heading,
                aliases,
                fragments,
            },
        );
    }
    Ok(prepared)
}

fn example_summary(example: &Example) -> [Event<'static>; 3] {
    let expected = match &example.expected {
        Expectation::Bits { bits } if bits.is_empty() => "(no bits)".to_owned(),
        Expectation::Bits { bits } => bits.to_owned(),
        Expectation::Distribution { probabilities } => probabilities
            .iter()
            .map(|(bits, probability)| format!("{bits}: {probability}"))
            .collect::<Vec<_>>()
            .join(", "),
    };
    let text = format!(
        "qlirgo doc --test example {}. Files: {}. Entry: {}. Expected: {expected}. Rendering did not execute this example.",
        example.id,
        example.files.keys().cloned().collect::<Vec<_>>().join(", "),
        example.entry,
    );
    [
        Event::Start(Tag::Paragraph),
        Event::Text(text.into()),
        Event::End(TagEnd::Paragraph),
    ]
}

fn render_guides(
    output: &mut Site,
    index: &mut Page,
    links: &ReferenceLinks<'_>,
    brand: &str,
    sidebar: &[Module<'_>],
    warnings: &mut LinkWarnings,
) -> Result<(), Diagnostic> {
    if links.guides.is_empty() {
        return Ok(());
    }
    index.push_str(r#"<h2>Guides</h2><ul class="module-grid">"#)?;
    for (&label, guide) in links.guides {
        let stem = label.strip_suffix(".md").expect("validated guide");
        let path = format!("guides/{stem}.html");
        let origin = format!("guides/{label}");
        let title = guide.heading.as_deref().unwrap_or(label);
        let mut content = output.page(&path);
        if guide.heading.is_none() {
            write!(content, "<h1>{}</h1>", escaped(title))?;
        }
        let normalized = normalize_prose(guide.source);
        let mut headings = guide.heading_ids.iter();
        let events = prose_parser(guide.source, &normalized)
            .flat_map(|(mut event, range)| {
                if let Event::Start(Tag::Heading { id, .. }) = &mut event {
                    *id = headings.next().map(|name| name.as_str().into());
                }
                if matches!(event, Event::Html(_)) {
                    if let Some(summary) = guide.summaries.get(&range.start) {
                        return summary.clone().map(Some);
                    }
                }
                [Some(event), None, None]
            })
            .flatten();
        let prose = prose_events(hide_markdown_comments(events), |url| {
            links.guide_destination(&origin, label, url, warnings)
        });
        html::write_html_fmt(
            &mut content,
            prose.flat_map(|event| {
                let alias = match &event {
                    Event::Start(Tag::Heading { id: Some(id), .. }) => {
                        guide.aliases.get(id.as_ref())
                    }
                    _ => None,
                };
                let anchor = alias.map(|id| {
                    Event::Html(
                        format!(r#"<span id="{}" aria-hidden="true"></span>"#, escaped(id)).into(),
                    )
                });
                [anchor, Some(event)].into_iter().flatten()
            }),
        )
        .map_err(|_| content.exceeded())?;
        write!(
            index,
            r#"<li><a href="{}">{}</a></li>"#,
            url_path(&path),
            escaped(title)
        )?;
        output.insert(
            path.clone(),
            layout(&path, brand, title, sidebar, &content.text).into_bytes(),
        )?;
    }
    index.push_str("</ul>")
}

fn hide_markdown_comments<'a>(
    events: impl Iterator<Item = Event<'a>>,
) -> impl Iterator<Item = Event<'a>> {
    let mut in_comment = false;
    events.filter_map(move |event| match event {
        // CommonMark emits HTML blocks one line at a time. Preserve any
        // non-comment text after the closing delimiter as escaped prose.
        Event::Html(text) if in_comment || text.trim_start().starts_with("<!--") => {
            let mut tail = text.as_ref();
            while in_comment || tail.trim_start().starts_with("<!--") {
                let Some((_, rest)) = tail.split_once("-->") else {
                    in_comment = true;
                    return None;
                };
                in_comment = false;
                tail = rest;
            }
            (!tail.trim().is_empty()).then(|| Event::Html(tail.to_owned().into()))
        }
        Event::InlineHtml(text) if text.starts_with("<!--") => None,
        Event::End(TagEnd::HtmlBlock) => {
            in_comment = false;
            Some(event)
        }
        _ => Some(event),
    })
}

#[derive(Default)]
struct HeadingIds {
    used: BTreeSet<String>,
    next_suffix: BTreeMap<String, usize>,
}

impl HeadingIds {
    fn allocate(
        &mut self,
        base: String,
        first_suffix: usize,
        available: impl Fn(&str) -> bool,
    ) -> String {
        let base = if base.is_empty() {
            "section".into()
        } else {
            base
        };
        if available(&base) && self.used.insert(base.clone()) {
            return base;
        }
        let number = self.next_suffix.entry(base.clone()).or_insert(first_suffix);
        loop {
            let anchor = format!("{base}-{number}");
            *number += 1;
            if available(&anchor) && self.used.insert(anchor.clone()) {
                return anchor;
            }
        }
    }
}

type GuideHeadings = (
    Option<String>,
    Vec<String>,
    BTreeMap<String, String>,
    BTreeMap<String, String>,
);

fn guide_headings<'a>(mut events: impl Iterator<Item = Event<'a>>) -> GuideHeadings {
    let mut title = None;
    let mut current = HeadingIds::default();
    let mut legacy = HeadingIds::default();
    let mut authored = HeadingIds::default();
    let mut fragments = BTreeMap::new();
    let mut aliases = BTreeMap::new();
    let mut headings = Vec::new();
    while let Some(event) = events.next() {
        let Event::Start(Tag::Heading { level, .. }) = event else {
            continue;
        };
        let text: String = events
            .by_ref()
            .take_while(|event| !matches!(event, Event::End(TagEnd::Heading(_))))
            .filter_map(|event| match event {
                Event::Text(text) | Event::Code(text) => Some(text.into_string()),
                Event::SoftBreak | Event::HardBreak => Some(" ".to_owned()),
                _ => None,
            })
            .collect();
        if level == HeadingLevel::H1 && title.is_none() && !text.trim().is_empty() {
            title = Some(text.trim().to_owned());
        }
        let old_base = text
            .split(|character: char| !(character.is_alphanumeric() || character == '_'))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        let base: String = text
            .trim()
            .to_lowercase()
            .chars()
            .filter_map(|character| {
                if character.is_whitespace() {
                    Some('-')
                } else {
                    (character.is_alphanumeric() || matches!(character, '-' | '_'))
                        .then_some(character)
                }
            })
            .collect();
        let previous = legacy.allocate(old_base, 2, |_| true);
        headings.push((base, previous));
    }
    // Reserve each previously published fragment for its original heading.
    let mut ids = Vec::with_capacity(headings.len());
    for (base, previous) in headings {
        let fragment = authored.allocate(base.clone(), 1, |_| true);
        let anchor = current.allocate(base, 1, |id| id == previous || !legacy.used.contains(id));
        fragments.insert(fragment, anchor.clone());
        if previous != anchor {
            aliases.insert(anchor.clone(), previous);
        }
        ids.push(anchor);
    }
    (title, ids, aliases, fragments)
}

fn html_destination(path: &str, suffix: &str) -> Option<String> {
    let (prefix, name) = path.split_at(path.rfind('/').map_or(0, |index| index + 1));
    let name = decode_path_segment(name)?;
    let stem = name.strip_suffix(".md")?;
    Some(format!("{prefix}{}.html{suffix}", url_path(stem)))
}

fn supplemental_page(
    output: &mut Site,
    reference: Reference<'_>,
    brand: &str,
    include_source: bool,
    items: &mut Page,
) -> Result<(), Diagnostic> {
    let path = reference.path();
    let source_path = reference.source_path().filter(|_| include_source);
    let mut content = output.page(&path);
    write!(
        content,
        r#"<h1><code>{}</code></h1><p class="metadata">{}</p><p class="notice">{}</p>"#,
        escaped(reference.label),
        reference.root.heading(),
        escaped(reference.root.language().scope()),
    )?;
    if let Some(source_path) = &source_path {
        write!(
            content,
            r#"<p><a href="{}">File source</a></p>"#,
            relative_link(&path, source_path, None)
        )?;
        let listing = format!(
            r#"<h1>Source for <code>{}</code></h1><p><a href="{}">File reference</a></p><pre class="source-code" tabindex="0"><code>{}</code></pre>"#,
            escaped(reference.label),
            relative_link(source_path, &path, None),
            escaped_lines(output.page(source_path), reference.source)?,
        );
        output.insert(
            source_path.clone(),
            layout(source_path, brand, reference.label, &[], &listing).into_bytes(),
        )?;
    }
    if !reference.omitted.is_empty() {
        let lines = reference
            .omitted
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        write!(
            content,
            "<p>Unsupported declaration headers at lines {lines}.</p>"
        )?;
    }
    if reference.headers.is_empty() {
        content.push_str("<p>No supported declarations.</p>")?;
    }
    for header in reference.headers {
        let anchor = format!("decl-{}-{}", header.name, header.line);
        let link = relative_link("index.html", &path, Some(&anchor));
        search_entry(
            items,
            reference.root.language().key(),
            header
                .signature
                .split_whitespace()
                .next()
                .filter(|_| reference.root.language().key() == "lean")
                .unwrap_or("test"),
            &header.qualified,
            &link,
            &header.signature,
            &summary_html(&header.docs),
        )?;
        write!(
            content,
            r##"<section class="item" id="{}"><div class="item-heading"><h2><a class="item-name" href="#{}"><code>{}</code></a></h2>"##,
            escaped(&anchor),
            url_path(&anchor),
            escaped(&header.qualified)
        )?;
        if let Some(source_path) = &source_path {
            let location = format!("L{}", header.line);
            write!(
                content,
                r#"<a class="source-link" href="{}">Source · line {}</a>"#,
                relative_link(&path, source_path, Some(&location)),
                header.line
            )?;
        }
        content.push_str("</div>")?;
        item_actions(&mut content, &anchor, &header.qualified, &link)?;
        write!(
            content,
            r#"<pre tabindex="0"><code>{}</code></pre>"#,
            escaped(&header.signature)
        )?;
        if !header.docs.is_empty() {
            write!(content, "<p>{}</p>", summary_html(&header.docs))?;
        }
        content.push_str("</section>")?;
    }
    output.insert(
        path.clone(),
        layout(&path, brand, reference.label, &[], &content.text).into_bytes(),
    )?;
    Ok(())
}

fn layout(path: &str, brand: &str, title: &str, sidebar: &[Module<'_>], content: &str) -> String {
    // Every page loads the shared stylesheet, including its font rules.
    // Permit embedded font data only, even on pages without equations.
    let css = relative_link(path, STYLESHEET, None);
    let index = relative_link(path, "index.html", None);
    let script = relative_link(path, SCRIPT, None);
    let search = relative_link(path, "search.html", None);
    let current = if path == "search.html" {
        r#" aria-current="page""#
    } else {
        ""
    };
    let title = escaped(title);
    let brand = escaped(brand);
    // Markdown heading IDs never contain a colon. Reserve it for the
    // navigation controls on guide pages.
    let (content_id, color_scheme_id) = if path.starts_with("guides/") {
        ("qlidoc:content", "qlidoc:color-scheme")
    } else {
        ("content", "color-scheme")
    };
    let layout_class = if sidebar.is_empty() {
        "layout single"
    } else {
        "layout"
    };
    let mut page = format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'self' file:; script-src 'self' file:; font-src data:; base-uri 'none'; form-action 'none'">
<script src="{script}"></script>
<title>{title} · {brand}</title>
<link rel="stylesheet" href="{css}">
</head>
<body>
<a class="skip" href="#{content_id}">Skip to main content</a>
<header class="site-header"><div class="header-inner">
<a class="brand" href="{index}"><span class="brand-mark" aria-hidden="true">Q</span>{brand}</a>
<nav aria-label="Reference" class="site-nav"><a class="control search-link" data-search-link href="{search}"{current}>Search <kbd hidden data-enhance>/</kbd></a></nav>
<details class="appearance" hidden data-enhance><summary class="control">Appearance</summary>
<div class="settings"><label for="{color_scheme_id}">Color scheme</label>
<select id="{color_scheme_id}"><option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option></select></div>
</details></div></header>
<div class="{layout_class}">
"##
    );
    if !sidebar.is_empty() {
        page.push_str(r#"<nav class="module-nav" aria-label="Modules"><details class="module-disclosure" open><summary>Modules</summary><ul>"#);
    }
    for module in sidebar {
        let module_path = module.path("html");
        write!(
            page,
            r#"<li><a href="{}"{}><code>{}</code></a></li>"#,
            relative_link(path, &module_path, None),
            if path == module_path {
                r#" aria-current="page""#
            } else {
                ""
            },
            escaped(&module.name),
        )
        .unwrap();
    }
    if !sidebar.is_empty() {
        page.push_str("</ul></details></nav>");
    }
    write!(
        page,
        r#"<main id="{content_id}" tabindex="-1">{content}</main></div>
</body>
</html>
"#
    )
    .unwrap();
    page
}

fn module_page(
    output: &Site,
    document: &Document<'_>,
    module: &Module<'_>,
    show_source: bool,
    links: &ReferenceLinks<'_>,
    evidence: Option<&Evidence>,
    warnings: &mut LinkWarnings,
) -> Result<String, Diagnostic> {
    let path = module.path("html");
    let origin = module.path("md");
    let label = format!("{}.qli", module.stem);
    let mut destination = |url| links.reported_destination(&origin, &label, url, warnings);
    let mut page = output.page(&path);
    write!(page, "<h1><code>{}</code></h1>", escaped(&module.name))?;
    render_prose(
        &mut page,
        prose_parser(&module.docs, &normalize_prose(&module.docs))
            .map(|(event, _)| event.into_static()),
        &mut destination,
    )?;
    if module.no_implicit_prelude {
        page.push_str(r#"<p class="metadata">Implicit prelude: disabled.</p>"#)?;
    }
    if show_source {
        let link = relative_link(&path, &module.source_path("html"), None);
        write!(page, r#"<p><a href="{link}">Module source</a></p>"#)?;
    }
    if module.items.is_empty() {
        page.push_str("<p>No visible declarations.</p>")?;
        return Ok(page.text);
    }
    page.push_str(r#"<nav class="items" aria-label="On this page"><h2>On this page</h2><ul>"#)?;
    for item in &module.items {
        write!(
            page,
            r##"<li><a href="#{}"><code>{}</code></a></li>"##,
            url_path(&item.anchor),
            escaped(&item.name)
        )?;
    }
    page.push_str("</ul></nav>")?;
    for item in &module.items {
        write!(
            page,
            r##"<section class="item" id="{}"><div class="item-heading"><h2><a class="item-name" href="#{}"><code>{}</code></a></h2><span class="metadata">{}</span>"##,
            escaped(&item.anchor),
            url_path(&item.anchor),
            escaped(&item.name),
            item.label(),
        )?;
        if show_source {
            let location = format!("L{}", item.line);
            let link = relative_link(&path, &module.source_path("html"), Some(&location));
            write!(
                page,
                r#"<a class="source-link" href="{link}">Source · line {}</a>"#,
                item.line
            )?;
        }
        page.push_str("</div>")?;
        let qualified = format!("{}::{}", module.name, item.name);
        let link = relative_link("index.html", &path, Some(&item.anchor));
        item_actions(&mut page, &item.anchor, &qualified, &link)?;
        if let Declaration::Reexport(target) = &item.declaration {
            if let Some((module, declaration)) = document.resolve(target) {
                let link = relative_link(&path, &module.path("html"), Some(&declaration.anchor));
                write!(
                    page,
                    r#"<p>Declaration <a href="{link}"><code>{}</code></a></p>"#,
                    escaped(&format!("{}::{}", module.name, declaration.name))
                )?;
            }
        }
        render_code(&mut page, item.signature.trim_end()).map_err(|_| page.exceeded())?;
        render_prose(
            &mut page,
            prose_parser(&item.docs, &normalize_prose(&item.docs))
                .map(|(event, _)| event.into_static()),
            &mut destination,
        )?;
        if let Some(evidence) = evidence {
            for (anchor, label) in evidence.links(&qualified) {
                let link = relative_link(&path, "evidence.html", Some(anchor));
                write!(
                    page,
                    r#"<p><a href="{link}">Verification record: {}</a></p>"#,
                    escaped(label)
                )?;
            }
        }
        if let Declaration::Type {
            members,
            omitted_fields,
        } = &item.declaration
        {
            for member in members {
                write!(
                    page,
                    "<h3><code>{}</code> <span class=\"metadata\">{}</span></h3>",
                    escaped(&member.name),
                    member.kind
                )?;
                render_code(&mut page, member.signature).map_err(|_| page.exceeded())?;
                render_prose(
                    &mut page,
                    prose_parser(&member.docs, &normalize_prose(&member.docs))
                        .map(|(event, _)| event.into_static()),
                    &mut destination,
                )?;
            }
            if *omitted_fields {
                page.push_str(r#"<p class="metadata">Private fields are omitted.</p>"#)?;
            }
        }
        page.push_str("</section>")?;
    }
    Ok(page.text)
}

// Only escaped text and renderer-owned math spans can enter a summary.
// Search indexes their textContent before the optional typesetter runs.
fn summary_html(markdown: &str) -> String {
    let normalized = normalize_prose(markdown);
    let mut start = 0;
    let mut paragraphs = normalized.split("\n\n");
    let paragraph = loop {
        let Some(part) = paragraphs.next() else {
            return String::new();
        };
        if !part.trim().is_empty() {
            break part;
        }
        start += part.len() + 2;
    };
    let mut brief = String::new();
    let mut remaining = 200;
    let mut space = false;
    for (event, _) in prose_parser(&markdown[start..start + paragraph.len()], paragraph) {
        let text = match &event {
            Event::Text(text)
            | Event::Code(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text) => text,
            Event::SoftBreak | Event::HardBreak => {
                space = true;
                continue;
            }
            _ => continue,
        };
        let math = matches!(&event, Event::InlineMath(_) | Event::DisplayMath(_));
        let mut plain = String::new();
        let mut truncated = false;
        for ch in text.chars() {
            if !math && ch.is_whitespace() {
                space = true;
                continue;
            }
            if space && (!brief.is_empty() || !plain.is_empty()) {
                if remaining < 2 {
                    truncated = true;
                    break;
                }
                if plain.is_empty() {
                    brief.push(' ');
                } else {
                    plain.push(' ');
                }
                remaining -= 1;
            }
            space = false;
            if remaining == 0 {
                truncated = true;
                break;
            }
            remaining -= 1;
            plain.push(ch);
        }
        if math && !truncated {
            html::push_html(&mut brief, std::iter::once(event));
        } else if !math {
            brief.push_str(&escaped(&plain));
        }
        if truncated {
            brief.push('…');
            break;
        }
    }
    brief
}

fn search_entry(
    output: &mut Page,
    language: &str,
    kind: &str,
    qualified: &str,
    link: &str,
    signature: &str,
    brief_html: &str,
) -> Result<(), Diagnostic> {
    let label = language_label(language);
    write!(
        output,
        r#"<li class="result" data-language="{language}" data-kind="{}"><div class="result-heading"><a href="{link}"><code>{}</code></a><span class="language">{label}</span></div><code class="result-signature">{}</code>"#,
        escaped(kind),
        escaped(qualified),
        escaped(signature.trim()),
    )?;
    if !brief_html.is_empty() {
        write!(output, "<p>{brief_html}</p>")?;
    }
    output.push_str("</li>")
}

fn language_label(language: &str) -> &'static str {
    match language {
        "qli" => "QLI",
        "qlt" => "QLT Draft",
        "lean" => "Lean",
        _ => unreachable!("known documentation language"),
    }
}

fn search_page(items: &str, languages: &BTreeSet<&str>) -> String {
    let empty = if items.is_empty() {
        "<p>No declarations.</p>"
    } else {
        ""
    };
    let mut options = String::new();
    for language in ["qli", "qlt", "lean"]
        .into_iter()
        .filter(|lang| languages.contains(lang))
    {
        write!(
            options,
            r#"<option value="{language}">{}</option>"#,
            language_label(language)
        )
        .unwrap();
    }
    format!(
        r#"<h1>All items</h1>
<form class="search-form" role="search" hidden data-enhance>
<div><label for="query">Search declarations</label><input id="query" type="search" name="q" autocomplete="off" placeholder="Name, path, signature, or kind"></div>
<div><label for="language">Language</label><select id="language" name="language"><option value="">All languages</option>{options}</select></div>
<button type="submit" class="control">Search</button>
</form>
<p class="metadata search-status" role="status"></p>
{empty}<ul class="results">{items}</ul>"#
    )
}

fn item_actions(
    output: &mut Page,
    anchor: &str,
    qualified: &str,
    link: &str,
) -> Result<(), Diagnostic> {
    let target = escaped(anchor);
    write!(
        output,
        r#"<div class="item-actions" hidden data-enhance data-item-path="{}" data-item-link="{link}">
<span class="copy-control"><button type="button" class="control" command="--copy-path" commandfor="{target}">Copy path</button><span class="copy-status" role="status"></span></span>
<span class="copy-control"><button type="button" class="control" command="--copy-link" commandfor="{target}">Copy link</button><span class="copy-status" role="status"></span></span>
<label class="manual-copy" hidden>Copy the selected text<input type="text" readonly></label></div>"#,
        escaped(qualified),
    )
}

fn render_prose<'a>(
    output: &mut Page,
    parser: impl Iterator<Item = Event<'a>>,
    destination: impl FnMut(CowStr<'a>) -> Option<CowStr<'a>>,
) -> Result<(), Diagnostic> {
    html::write_html_fmt(&mut *output, prose_events(parser, destination))
        .map_err(|_| output.exceeded())
}

fn prose_events<'a>(
    parser: impl Iterator<Item = Event<'a>>,
    mut destination: impl FnMut(CowStr<'a>) -> Option<CowStr<'a>>,
) -> impl Iterator<Item = Event<'a>> {
    enum Fence {
        Qli(String),
        Math(String),
    }
    let mut code: Option<Fence> = None;
    let mut open_links = Vec::new();
    // Resolve at most one URL ahead of the bounded HTML writer.
    parser.filter_map(move |event| {
        if let Some(Fence::Qli(source) | Fence::Math(source)) = &mut code {
            match event {
                Event::End(TagEnd::CodeBlock) => {
                    return code.take().map(|block| match block {
                        Fence::Qli(source) => Event::Html(code_block(&source).into()),
                        Fence::Math(source) => Event::DisplayMath(source.into()),
                    });
                }
                Event::Text(text) => source.push_str(&text),
                _ => {}
            }
            return None;
        }
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(ref language))) => {
                code = match language.split_whitespace().next() {
                    Some("qli") => Some(Fence::Qli(String::new())),
                    Some("math") => Some(Fence::Math(String::new())),
                    _ => return Some(event),
                };
                None
            }
            Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest_url = destination(dest_url);
                open_links.push(dest_url.is_some());
                dest_url.map(|dest_url| {
                    Event::Start(Tag::Link {
                        link_type,
                        dest_url,
                        title,
                        id,
                    })
                })
            }
            Event::End(TagEnd::Link) => (open_links.pop() == Some(true)).then_some(event),
            // Keep image descriptions as text without loading author-controlled resources.
            Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
            event => Some(event),
        }
    })
}

struct ReferenceLinks<'a> {
    module_stems: &'a BTreeSet<&'a str>,
    guides: &'a BTreeMap<&'a str, Guide<'a>>,
    qrate_roots: Option<[&'a str; 2]>,
    include_source: bool,
}

#[derive(Default)]
struct LinkWarnings {
    details: Vec<Diagnostic>,
    omitted: usize,
    omitted_annotations: usize,
}

impl LinkWarnings {
    const MAX_DETAILS: usize = 16;

    fn annotation(&mut self, diagnostic: Diagnostic) {
        if self.details.len() == Self::MAX_DETAILS {
            self.omitted_annotations += 1;
            return;
        }
        let location = diagnostic.primary.expect("example input error location");
        self.details.push(Diagnostic {
            severity: "warning".into(),
            ..Diagnostic::error(
                "doc_example_annotation",
                "qlidoc",
                format!(
                    "{}:{}:{}: {} Example summaries stop at this annotation.",
                    link_preview(&location.path),
                    location.line,
                    location.column,
                    link_preview(&diagnostic.message),
                ),
            )
        });
    }

    fn reject(&mut self, label: &str, url: &str) {
        self.link(label, url, "unsupported link destination");
    }

    fn missing_guide(&mut self, label: &str, url: &str) {
        self.link(label, url, "link to a missing guide");
    }

    fn link(&mut self, label: &str, url: &str, reason: &str) {
        // Bound both the number and size of messages for the parent JSON transport.
        if self.details.len() == Self::MAX_DETAILS {
            self.omitted += 1;
        } else {
            let label = link_preview(label);
            let url = link_preview(url);
            self.details
                .push(Self::warning(format!("{label:?}: {reason} {url:?}.")));
        }
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        if self.omitted > 0 {
            self.details.push(Self::warning(format!(
                "Additional rejected links omitted: {}.",
                self.omitted
            )));
        }
        if self.omitted_annotations > 0 {
            self.details.push(Diagnostic {
                severity: "warning".into(),
                ..Diagnostic::error(
                    "doc_example_annotation",
                    "qlidoc",
                    format!(
                        "Additional example annotation warnings omitted: {}.",
                        self.omitted_annotations
                    ),
                )
            });
        }
        self.details
    }

    fn warning(message: String) -> Diagnostic {
        Diagnostic {
            severity: "warning".into(),
            ..Diagnostic::error("doc_link_rejected", "qlidoc", message)
        }
    }
}

fn link_preview(text: &str) -> Cow<'_, str> {
    const MAX_CHARS: usize = 128;
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]).into(),
        None => text.into(),
    }
}

impl ReferenceLinks<'_> {
    fn guide_destination<'a>(
        &self,
        from: &str,
        label: &str,
        url: CowStr<'a>,
        warnings: &mut LinkWarnings,
    ) -> Option<CowStr<'a>> {
        if allowed_link(&url) && !external_link(&url) {
            let split = url.find(['?', '#']).unwrap_or(url.len());
            let (path, suffix) = url.split_at(split);
            let [source, docs] = self.qrate_roots.unwrap_or(["src", "guides"]);
            let guide_path = format!("{docs}/{label}");
            let directory = guide_path.rsplit_once('/').map(|(directory, _)| directory);
            if let Some(target) = resolve_relative(directory, path) {
                if self.qrate_roots.is_some() {
                    let stem = target
                        .strip_prefix(source)
                        .and_then(|tail| tail.strip_prefix('/'))
                        .and_then(|file| file.strip_suffix(".qli"));
                    if let Some(stem) = stem.filter(|stem| self.module_stems.contains(stem)) {
                        let section = if self.include_source {
                            "source"
                        } else {
                            "modules"
                        };
                        let destination =
                            relative_link(from, &format!("{section}/{stem}.html"), None);
                        return Some(format!("{destination}{suffix}").into());
                    }
                }
                if let Some(guide) = target
                    .strip_prefix(docs)
                    .and_then(|tail| tail.strip_prefix('/'))
                    .filter(|file| file.ends_with(".md"))
                {
                    if !self.guides.contains_key(guide) {
                        warnings.missing_guide(&guide_path, &url);
                        return None;
                    }
                    if resolve_relative(from.rsplit_once('/').map(|(directory, _)| directory), path)
                        .as_deref()
                        != Some(&format!("guides/{guide}"))
                    {
                        let destination = relative_link(from, &format!("guides/{guide}"), None);
                        return self.destination(
                            from,
                            None,
                            format!("{destination}{suffix}").into(),
                        );
                    }
                }
            }
        }
        self.reported_destination(from, label, url, warnings)
    }

    fn destination<'a>(
        &self,
        from: &str,
        summary_url: Option<&str>,
        mut url: CowStr<'a>,
    ) -> Option<CowStr<'a>> {
        if !allowed_link(&url) {
            return None;
        }
        if external_link(&url) {
            return Some(url);
        }
        let split = url.find(['?', '#']).unwrap_or(url.len());
        let (path, suffix) = url.split_at(split);
        let directory = from.rsplit_once('/').map(|(directory, _)| directory);
        let target = if path.is_empty() {
            Some(from.to_owned())
        } else {
            resolve_relative(directory, path)
        };
        if let Some(target) = target {
            let guide = target
                .strip_prefix("guides/")
                .and_then(|path| self.guides.get(path));
            let module = target
                .strip_prefix("modules/")
                .and_then(|path| path.strip_suffix(".md"))
                .is_some_and(|stem| self.module_stems.contains(stem));
            if guide.is_some() || module {
                let rewritten =
                    guide
                        .zip(suffix.split_once('#'))
                        .and_then(|(guide, (query, fragment))| {
                            let authored = decode_path_segment(fragment)?;
                            let actual = guide.fragments.get(authored.as_ref())?;
                            (actual != authored.as_ref())
                                .then(|| format!("{query}#{}", url_path(actual)))
                        });
                let suffix = rewritten.as_deref().unwrap_or(suffix);
                if path.is_empty() {
                    url = suffix.to_owned().into();
                } else if let Some(destination) = html_destination(path, suffix) {
                    url = destination.into();
                }
            }
        }
        if let Some(module_url) = summary_url {
            if url.is_empty() || url.starts_with(['#', '?']) {
                return Some(format!("{module_url}{url}").into());
            }
            let (directory, _) = module_url.rsplit_once('/').expect("module URL");
            return Some(format!("{directory}/{url}").into());
        }
        Some(url)
    }

    fn reported_destination<'a>(
        &self,
        from: &str,
        label: &str,
        url: CowStr<'a>,
        warnings: &mut LinkWarnings,
    ) -> Option<CowStr<'a>> {
        if !allowed_link(&url) {
            warnings.reject(label, &url);
            return None;
        }
        self.destination(from, None, url)
    }
}

fn resolve_relative(directory: Option<&str>, path: &str) -> Option<String> {
    let mut components: Vec<_> = directory
        .into_iter()
        .flat_map(|dir| dir.split('/'))
        .map(Cow::Borrowed)
        .collect();
    for part in path.split('/') {
        let part = decode_path_segment(part)?;
        match part.as_ref() {
            "." => {}
            ".." => {
                components.pop()?;
            }
            "" => return None,
            _ => components.push(part),
        }
    }
    Some(components.join("/"))
}

// Decode each segment for the captured-path lookup. Rewriting a Markdown
// destination re-encodes its final filename and preserves its prefix and suffix.
fn decode_path_segment(part: &str) -> Option<Cow<'_, str>> {
    if !part.contains('%') {
        return Some(Cow::Borrowed(part));
    }
    let mut bytes = Vec::with_capacity(part.len());
    let mut remaining = part.as_bytes();
    while let Some((&byte, rest)) = remaining.split_first() {
        remaining = rest;
        if byte == b'%' {
            let [high, low, tail @ ..] = rest else {
                return None;
            };
            let byte = (char::from(*high).to_digit(16)? << 4) | char::from(*low).to_digit(16)?;
            bytes.push(byte as u8);
            remaining = tail;
        } else {
            bytes.push(byte);
        }
    }
    let decoded = String::from_utf8(bytes).ok()?;
    (!decoded.contains(['/', '\\', '\0'])).then_some(Cow::Owned(decoded))
}

fn allowed_link(url: &str) -> bool {
    if url.starts_with('/') || url.contains('\\') || url.chars().any(char::is_control) {
        return false;
    }
    let first = url.split(['/', '?', '#']).next().unwrap_or_default();
    // The HTML writer percent-encodes spaces in relative paths.
    !first.contains(':') || (external_link(url) && !url.chars().any(char::is_whitespace))
}

fn external_link(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://")
        || url
            .strip_prefix("mailto:")
            .is_some_and(|address| !address.is_empty())
}

pub(super) fn code_block(source: &str) -> String {
    let mut output = String::new();
    render_code(&mut output, source).expect("writing to a string");
    output
}

fn render_code(output: &mut impl Write, source: &str) -> std::fmt::Result {
    output.write_str(r#"<pre tabindex="0"><code class="language-qli">"#)?;
    highlight(output, source, false)?;
    output.write_str("</code></pre>")
}

pub(super) fn source_listing(
    mut page: Page,
    source: &str,
    color: bool,
) -> Result<String, Diagnostic> {
    page.push_str(r#"<pre class="source-code" tabindex="0"><code class="language-qli">"#)?;
    if color {
        highlight(&mut page, source, true).map_err(|_| page.exceeded())?;
    } else {
        write_lines(&mut page, source).map_err(|_| page.exceeded())?;
    }
    page.push_str("</code></pre>")?;
    Ok(page.text)
}

fn escaped_lines(mut page: Page, source: &str) -> Result<String, Diagnostic> {
    write_lines(&mut page, source).map_err(|_| page.exceeded())?;
    Ok(page.text)
}

fn write_lines(output: &mut impl Write, source: &str) -> std::fmt::Result {
    for (index, line) in source.split_inclusive('\n').enumerate() {
        line_start(output, index + 1)?;
        escape_into(output, line.strip_suffix('\n').unwrap_or(line))?;
        output.write_str("</span>")?;
        if line.ends_with('\n') {
            output.write_char('\n')?;
        }
    }
    Ok(())
}

fn line_start(output: &mut impl Write, line: usize) -> std::fmt::Result {
    write!(
        output,
        r#"<span class="line" id="L{line}" data-line="{line}">"#
    )
}

fn highlight(output: &mut impl Write, source: &str, numbered: bool) -> std::fmt::Result {
    let Ok(tokens) = lex(source) else {
        return if numbered {
            write_lines(output, source)
        } else {
            escape_into(output, source)
        };
    };
    let mut colors = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            let class = match &token.kind {
                TokenKind::Qif | TokenKind::Qfor | TokenKind::Qmatch => "kw-quantum",
                TokenKind::If | TokenKind::Else | TokenKind::Match => "kw-control",
                TokenKind::Ident(word)
                    if word == "for"
                        && tokens
                            .get(index + 1)
                            .is_some_and(|next| next.kind == TokenKind::Static) =>
                {
                    "kw-control"
                }
                TokenKind::Fn
                | TokenKind::Pub
                | TokenKind::Let
                | TokenKind::Static
                | TokenKind::Unitary
                | TokenKind::Isometry
                | TokenKind::Observe
                | TokenKind::Classical
                | TokenKind::Requires
                | TokenKind::Use
                | TokenKind::Struct
                | TokenKind::Enum
                | TokenKind::Meaning => "kw-declaration",
                _ => return None,
            };
            Some((token.span, class))
        })
        .peekable();

    let mut offset = 0;
    for (number, line) in source.split_inclusive('\n').enumerate() {
        let end = offset + line.strip_suffix('\n').unwrap_or(line).len();
        if numbered {
            line_start(output, number + 1)?;
        }
        let mut cursor = offset;
        while colors.peek().is_some_and(|(span, _)| span.start < end) {
            let (span, class) = colors.next().expect("peeked highlight");
            escape_into(output, &source[cursor..span.start])?;
            write!(
                output,
                r#"<span class="{class}">{}</span>"#,
                escaped(&source[span.start..span.end])
            )?;
            cursor = span.end;
        }
        escape_into(output, &source[cursor..end])?;
        if numbered {
            output.write_str("</span>")?;
        }
        if line.ends_with('\n') {
            output.write_char('\n')?;
        }
        offset += line.len();
    }
    Ok(())
}

pub(super) fn escaped(text: &str) -> String {
    let mut output = String::new();
    escape_into(&mut output, text).expect("writing to a string");
    output
}

fn escape_into(output: &mut impl Write, text: &str) -> std::fmt::Result {
    for ch in text.chars() {
        match ch {
            '&' => output.write_str("&amp;"),
            '<' => output.write_str("&lt;"),
            '>' => output.write_str("&gt;"),
            '"' => output.write_str("&quot;"),
            '\'' => output.write_str("&#39;"),
            _ => output.write_char(ch),
        }?
    }
    Ok(())
}
