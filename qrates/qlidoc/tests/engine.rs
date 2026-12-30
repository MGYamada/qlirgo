// Documentation is parsed syntax, never compiler or mathematical evidence.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use qleisli::frontend::parser::parse_module;

use qlidoc_engine::support::snapshot::{Files, digest_files, digest_path};
use qlidoc_engine::{
    HtmlInputs, OutputFormat, publish, render_files, render_files_with_format, render_reference,
    run,
};
use serde_json::Value;

fn sources(label: &str, source: &str) -> Files {
    Files::from([(label.to_owned(), source.as_bytes().to_vec())])
}

fn page(files: &Files, path: &str) -> String {
    String::from_utf8(files[path].clone()).unwrap()
}

fn canonical_temp() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let path = fs::canonicalize(temp.path()).unwrap();
    (temp, path)
}

fn command_args(input: &Path, output: &Path) -> Vec<OsString> {
    vec![
        input.as_os_str().to_owned(),
        format!("--output={}", output.display()).into(),
    ]
}

#[test]
fn deployment_prepares_only_the_reported_html_bytes() {
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    fs::create_dir(&input).unwrap();
    fs::write(
        input.join("api.qli"),
        "/// Probability $P(1)=1$.\npub classical fn yes() -> Bit { 1 }\n",
    )
    .unwrap();
    let site = root.join("html");
    let output = root.join("pages");
    let report_path = root.join("generation.json");
    let mut args = command_args(&input, &site);
    args.push("--output-format=html".into());
    let generation = run(&args);
    assert_eq!(generation.exit_code, 0, "{:?}", generation.envelope);
    fs::write(
        &report_path,
        serde_json::to_vec(&generation.envelope).unwrap(),
    )
    .unwrap();
    let deploy = [
        "--format=json".into(),
        "deploy".into(),
        site.as_os_str().to_owned(),
        "--target=github-pages".into(),
        "--report".into(),
        report_path.into_os_string(),
        "--output".into(),
        output.as_os_str().to_owned(),
    ];
    for tree in ["Target/QLIRGO", "target/QLIDOC"] {
        let directory = root.join(tree);
        let path = directory.join("pages");
        let mut nested = deploy.clone();
        nested[7] = path.clone().into_os_string();
        for args in [nested.as_slice(), &command_args(&input, &path)] {
            let refused = run(args);
            assert_eq!(refused.exit_code, 1);
            assert_eq!(refused.envelope.diagnostics[0].id, "read_only_artifact");
            assert!(!directory.exists());
        }
    }
    for tree in ["target/qlirgo", "target/qlidoc"] {
        let snapshot = root.join(tree).join("snapshot");
        fs::create_dir_all(&snapshot).unwrap();
        let mut nested = deploy.clone();
        nested[7] = snapshot.join("pages").into_os_string();
        let refused = run(&nested);
        assert_eq!(refused.exit_code, 1);
        assert_eq!(refused.envelope.diagnostics[0].id, "read_only_artifact");
        assert!(!snapshot.join("pages").exists());
    }
    let prepared = run(&deploy);
    assert_eq!(prepared.exit_code, 0, "{:?}", prepared.envelope);
    let result = prepared.envelope.result.unwrap();
    assert_eq!(result["deployment_status"], "prepared");
    assert_eq!(result["target"], "github-pages");
    let files = generation.envelope.result.unwrap()["files"].clone();
    for row in files.as_array().unwrap() {
        let path = row["path"].as_str().unwrap();
        assert_eq!(
            fs::read(site.join(path)).unwrap(),
            fs::read(output.join(path)).unwrap()
        );
    }
    assert_eq!(run(&deploy).envelope.result.unwrap(), result);

    let mut invalid = deploy.clone();
    invalid[3] = "--target=other".into();
    assert_eq!(run(&invalid).exit_code, 2);
    let mut overlapping = deploy.clone();
    overlapping[7] = site.join("pages").into_os_string();
    assert_eq!(run(&overlapping).exit_code, 1);
    assert!(!site.join("pages").exists());

    fs::write(site.join("extra.html"), "unreported content").unwrap();
    let failed = run(&deploy);
    assert_eq!(failed.exit_code, 1);
    assert_eq!(failed.envelope.diagnostics[0].id, "deploy_site");
    fs::remove_file(site.join("extra.html")).unwrap();

    let published_index = fs::read(output.join("index.html")).unwrap();
    fs::write(site.join("index.html"), "wrong bytes").unwrap();
    assert_eq!(run(&deploy).envelope.diagnostics[0].id, "deploy_site");
    assert_eq!(
        fs::read(output.join("index.html")).unwrap(),
        published_index
    );
}

#[test]
fn html_generation_names_a_page_exceeding_deployment_limits() {
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    fs::create_dir(&input).unwrap();
    let mut module = String::new();
    for index in 0..1000 {
        module.push_str(&format!(
            "/// Returns its input unchanged, number {index}.\npub unitary fn keep_{index}(q: Q<Bit>) -> Q<Bit> {{\n    q\n}}\n\n"
        ));
    }
    fs::write(input.join("api.qli"), module).unwrap();
    let output = root.join("html");
    let mut args = command_args(&input, &output);
    args.push("--output-format=html".into());
    let generation = run(&args);
    assert_eq!(generation.exit_code, 1, "{:?}", generation.envelope);
    let diagnostic = &generation.envelope.diagnostics[0];
    assert_eq!(diagnostic.id, "limit");
    assert!(
        diagnostic.message.contains("modules/api.html"),
        "{diagnostic}"
    );
    assert!(diagnostic.message.contains("1048576"), "{diagnostic}");
    assert!(!output.exists());
}

#[test]
fn oversized_html_report_is_rejected_before_publication() {
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    fs::create_dir(&input).unwrap();
    for i in 0..2_000 {
        let label = format!("m{i:04}_{}.qli", "a".repeat(194));
        fs::write(input.join(label), "").unwrap();
    }
    let output = root.join("site");
    let mut args = command_args(&input, &output);
    args.extend(["--output-format=html".into(), "--include-source".into()]);
    let report = run(&args);
    assert_eq!(report.exit_code, 1);
    let diagnostic = &report.envelope.diagnostics[0];
    assert_eq!(diagnostic.id, "limit");
    assert!(
        diagnostic.message.contains("deployment report"),
        "{diagnostic}"
    );
    let result = report.envelope.result.unwrap();
    assert!(result["artifact_path"].is_null());
    assert!(result["files"].as_array().unwrap().is_empty());
    assert!(!output.exists());
}

#[test]
fn default_markdown_matches_v026_bytes() {
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    fs::create_dir_all(input.join("nested")).unwrap();
    fs::write(
        input.join("facade.qli"),
        r#"//! Facade.
#![no_implicit_prelude]
/// An alias for the gate.
pub use nested::core::id;
/// Public label.
pub enum Label {
    /// First variant.
    First,
}
pub struct Pair {
    /// Public field.
    pub exposed: Bit,
    /// Private field.
    hidden: Bit,
}
"#,
    )
    .unwrap();
    fs::write(
        input.join("nested/core.qli"),
        "//! Definitions.\npub unitary fn id(q: Q<Bit>) -> Q<Bit> { q }\nunitary fn hidden(q: Q<Bit>) -> Q<Bit> { q }\n",
    )
    .unwrap();
    // File digests captured from the v0.2.6 executable for these same inputs.
    for (visibility, facade, core) in [
        (
            "public",
            "cac4d487c0c89d395ef1ea33e153220bdb2914322ca38cee87b01d5417cff2bf",
            "09afe172c273bcd9b35f92c36761b9f15147476139c759c0014f55ac4a086726",
        ),
        (
            "all",
            "358931d8fa715b2438df4510090cfc0eedd0d947a8d009ab8414efecb6ccad33",
            "6a910219971fd97cd978bcb08f4c33340bd54b42ba4372422c4fa0611b123ad7",
        ),
    ] {
        let output = root.join(visibility);
        let mut args = command_args(&input, &output);
        if visibility == "all" {
            args.push("--document-private-items".into());
        }
        let report = run(&args);
        assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
        let result = report.envelope.result.unwrap();
        assert!(result.get("output_format").is_none());
        assert_eq!(result["files"].as_array().unwrap().len(), 3);
        for (path, sha256) in [
            (
                "index.md",
                "b87f354b6004dc51ef1696b758911628cc518c3e337b72fef857fca2b63b907c",
            ),
            ("modules/facade.md", facade),
            ("modules/nested/core.md", core),
        ] {
            assert_eq!(
                digest_path(&output.join(path)).unwrap(),
                format!("sha256:{sha256}"),
                "{path}"
            );
        }
        args.push("--output-format=markdown".into());
        assert_eq!(run(&args).exit_code, 0);
    }
}

#[test]
fn linked_stdlib_produces_matching_markdown_and_html_references() {
    let (_temp, root) = canonical_temp();
    let output = root.join("api");
    let args = [
        "--stdlib".into(),
        "--output-format=both".into(),
        format!("--output={}", output.display()).into(),
    ];
    let report = run(&args);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let result = report.envelope.result.as_ref().unwrap();
    assert_eq!(result["bundled_std"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(result["bundled_std"]["edition"], "2026");
    assert_eq!(result["qleisli_check"]["reason"], "syntax_only");
    assert_eq!(result["output_format"], "both");

    let record: Value =
        serde_json::from_slice(include_bytes!("../src/evidence/stdlib-record.json")).unwrap();
    let matching_record = result["source_id"] == record["std_source_id"]
        && result["bundled_std"]["manifest_sha256"] == record["std_manifest_sha256"];

    let stdlib = qleisli::frontend::project::bundled_std().unwrap();
    let files: Files = stdlib
        .modules()
        .map(|(name, source)| {
            (
                format!("{}.qli", name.replace("::", "/")),
                source.as_bytes().to_vec(),
            )
        })
        .collect();
    assert_eq!(
        result["source_id"],
        digest_files("qleisli.source.v1", &files)
    );
    assert_eq!(result["source_count"], files.len());
    assert_eq!(
        result["files"].as_array().unwrap().len(),
        4 * files.len() + 7
    );
    for file in result["files"].as_array().unwrap() {
        let path = output.join(file["path"].as_str().unwrap());
        assert_eq!(file["sha256"], digest_path(&path).unwrap());
    }
    for extension in ["md", "html"] {
        for (label, bytes) in &files {
            let syntax = parse_module(std::str::from_utf8(bytes).unwrap()).unwrap();
            let public_functions = syntax.decls.iter().filter(|item| item.public).count();
            let public_types = syntax.type_decls.iter().filter(|item| item.public).count();
            let public_reexports = syntax.uses.iter().filter(|item| item.public).count();
            let stem = label.strip_suffix(".qli").unwrap();
            let module =
                fs::read_to_string(output.join(format!("modules/{stem}.{extension}"))).unwrap();
            assert_eq!(
                module.matches("id=\"decl-").count(),
                public_functions + public_types,
                "{label}.{extension}",
            );
            assert_eq!(
                module.matches("id=\"reexport-").count(),
                public_reexports,
                "{label}.{extension}",
            );
            let source =
                fs::read_to_string(output.join(format!("source/{stem}.{extension}"))).unwrap();
            assert!(source.contains("id=\"L1\""));
            assert!(module.contains(&format!("source/{stem}.{extension}#L")));
        }
        let prelude =
            fs::read_to_string(output.join(format!("modules/std/prelude.{extension}"))).unwrap();
        assert!(prelude.contains(&format!("modules/std/gate.{extension}#decl-id")));
        let gate =
            fs::read_to_string(output.join(format!("modules/std/gate.{extension}"))).unwrap();
        let transform =
            fs::read_to_string(output.join(format!("modules/std/transform.{extension}"))).unwrap();
        let evidence = fs::read_to_string(output.join(format!("evidence.{extension}"))).unwrap();
        assert!(gate.contains(&format!("evidence.{extension}#identity-measurement")));
        assert!(gate.contains(&format!("evidence.{extension}#bell-pair")));
        assert!(transform.contains(&format!("evidence.{extension}#lean-proof")));
        if matching_record {
            for fragment in [
                "Proposition",
                "Parameters and premises",
                "Axioms",
                "mathlib revision",
            ] {
                assert!(
                    evidence.contains(fragment),
                    "missing {fragment} from {extension}"
                );
            }
        } else {
            assert!(evidence.contains("Mismatched record"));
            assert!(!evidence.contains("Parameters and premises"));
        }
    }
    let transform = fs::read_to_string(output.join("source/std/transform.html")).unwrap();
    assert!(transform.contains(r#"<span class="kw-quantum">qfor</span>"#));
    let evidence = fs::read_to_string(output.join("evidence.html")).unwrap();
    if matching_record {
        assert_eq!(
            evidence
                .matches("<dt>Execution</dt><dd>Matched</dd>")
                .count(),
            2
        );
        assert!(evidence.contains("<dt>Lean replay</dt><dd>Verified</dd>"));
        assert!(evidence.contains("<dt>Lean toolchain</dt><dd>leanprover/lean4:v4.35.0</dd>"));
        assert!(evidence.contains("<dt>Proof source commit</dt>"));
    } else {
        assert!(!evidence.contains("<dt>Execution</dt><dd>Matched</dd>"));
        assert!(evidence.contains("<dt>Lean replay</dt><dd>Mismatched record</dd>"));
    }
    let search = fs::read_to_string(output.join("search.html")).unwrap();
    assert!(
        search.contains(r#"<a href="modules/std/gate.html#decl-id"><code>std::prelude::id</code>"#)
    );
    assert_eq!(run(&args).envelope, report.envelope);

    let copied = root.join("copied");
    for (label, source) in &files {
        let path = copied.join(label);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    let cli = |input| {
        let output = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
            .args([input, "--format=json", "--output-format=html"])
            .current_dir(&root)
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{report}");
        report
    };
    let std_report = cli("--stdlib");
    let copied_report = cli("copied");
    assert_eq!(
        std_report["result"]["source_id"],
        copied_report["result"]["source_id"]
    );
    assert_ne!(
        std_report["result"]["documentation_input_id"],
        copied_report["result"]["documentation_input_id"],
    );
    for (report, leaf) in [
        (&std_report, "stdlib-public-html"),
        (&copied_report, "public-html"),
    ] {
        let path = Path::new(report["result"]["artifact_path"].as_str().unwrap());
        assert_eq!(path.file_name().unwrap(), leaf);
        assert!(root.join(path).join("index.html").is_file());
        assert!(!root.join(path).join("index.md").exists());
    }
    let copied_path = root.join(copied_report["result"]["artifact_path"].as_str().unwrap());
    assert!(!copied_path.join("evidence.html").exists());

    let invalid = ["--stdlib".into(), "src".into()];
    assert_eq!(run(&invalid).exit_code, 2);
}

#[test]
fn equations_are_escaped_and_scoped_to_html_prose() {
    let input = sources(
        "nested/gates.qli",
        r#"//! Prepare $\ket{0}$. See [a declaration](#decl-hadamard).

/// A gate with $H^\dagger=H$.
///
/// $$
/// H\ket{0}=\frac{\ket{0}+\ket{1}}{\sqrt{2}}
/// $$
///
/// Keep `$literal$` and \$5 as written.
/// ```qli
/// // $code$
/// ```
pub unitary fn hadamard(q: Q<Bit>) -> Q<Bit> { h(q) }

pub struct Sample {
    /// A value $a < b$.
    pub value: Bit,
}

/// $hidden$
fn hidden() -> Bit { 0 }
"#,
    );
    let markdown = render_files(&input, false).unwrap();
    let both = render_files_with_format(&input, false, OutputFormat::Both).unwrap();
    for (path, bytes) in &markdown {
        assert_eq!(&both[path], bytes);
    }
    let html = render_files_with_format(&input, false, OutputFormat::Html).unwrap();
    for (path, bytes) in &html {
        assert_eq!(&both[path], bytes);
    }
    let module = page(&html, "modules/nested/gates.html");
    let index = page(&html, "index.html");
    assert!(index.contains(r#"<span class="math math-inline">\ket{0}</span>"#));
    assert!(index.contains("modules/nested/gates.html#decl-hadamard"));
    assert_eq!(module.matches(r#"class="math math-inline""#).count(), 3);
    assert_eq!(module.matches(r#"class="math math-display""#).count(), 1);
    assert!(module.contains(r"H\ket{0}=\frac{\ket{0}+\ket{1}}{\sqrt{2}}"));
    assert!(module.contains("a &lt; b"));
    assert!(module.contains("<code>$literal$</code> and $5"));
    assert!(module.contains("$code$"));
    assert!(!module.contains(">hidden</span>"));
    let search = page(&html, "search.html");
    assert!(search.contains(r"H^\dagger=H"));
    assert!(search.contains(r#"<span class="math math-inline">H^\dagger=H</span>"#));
    let css = page(&html, "assets/qlidoc.css");
    assert_eq!(css.matches("url(data:font/woff2;base64,").count(), 20);
    assert!(!css.contains("url(fonts/"));
    assert!(page(&html, "assets/qlidoc.js").contains("katex.render("));
}

#[test]
fn display_delimiters_preserve_markdown_like_tex_and_do_not_consume_code() {
    for line in ["+ y", "- y", "1. y", "> y", "# y", "=", "", "α & β"] {
        let source = format!(
            "/// $$\n/// x\n/// {line}\n/// z\n/// $$\n///\n/// + outside\n///\n/// ```text\n/// $$\n/// + code\n/// $$\n/// ```\npub fn sample(b: Bit) -> Bit {{ b }}"
        );
        let files = sources("api.qli", &source);
        let output = render_files_with_format(&files, false, OutputFormat::Both).unwrap();
        let module = page(&output, "modules/api.html");
        let expected = format!("x\n{}\nz", line.replace('&', "&amp;").replace('>', "&gt;"));
        assert_eq!(
            module.matches("class=\"math math-display\"").count(),
            1,
            "{line} {module}"
        );
        assert!(module.contains(&expected), "{line} {module}");
        assert!(module.contains("<li>outside</li>"));
        assert!(module.contains("$$\n+ code\n$$"));
        assert!(page(&output, "modules/api.md").contains(&format!("x\n{line}\nz")));
    }
}

#[test]
fn hidden_equations_and_code_do_not_add_math_assets() {
    let input = sources(
        "api.qli",
        r#"//! `$inline$`
/// ```text
/// $$literal$$
/// ```
pub fn visible() -> Bit { 1 }
/// $\ket{0}$
fn private() -> Bit { 0 }
"#,
    );
    let public = render_files_with_format(&input, false, OutputFormat::Html).unwrap();
    assert!(!page(&public, "assets/qlidoc.js").contains("katex.render("));
    assert!(!page(&public, "assets/qlidoc.css").contains("data:font/"));
    let all = render_files_with_format(&input, true, OutputFormat::Html).unwrap();
    assert!(page(&all, "assets/qlidoc.js").contains("katex.render("));
}

#[test]
fn html_uses_lexer_highlights_and_escapes_author_html() {
    let input = sources(
        "example.qli",
        r#"//! [Guide](guide.html) [unsafe](javascript:alert%281%29)
//!
//! <script>alert(1)</script>
//!
//! ```qli
//! qif qmatch qfor
//! if match for static i
//! for(0)
//! qif_extra // qif qfor qmatch if for match
//! ```
pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}
"#,
    );
    let rendered = render_files_with_format(&input, false, OutputFormat::Html).unwrap();
    assert_eq!(rendered.len(), 5);
    let html = page(&rendered, "modules/example.html");
    for (class, keywords) in [
        ("kw-quantum", ["qif", "qfor", "qmatch"]),
        ("kw-control", ["if", "for", "match"]),
    ] {
        for keyword in keywords {
            assert_eq!(
                html.matches(&format!(r#"<span class="{class}">{keyword}</span>"#))
                    .count(),
                1,
                "{keyword}"
            );
        }
    }
    assert!(html.contains("for(0)"));
    assert!(html.contains("qif_extra // qif qfor qmatch if for match"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>") && !html.contains("javascript:"));
    assert!(html.contains("href=\"guide.html\""));
}

#[test]
fn large_first_lines_do_not_expand_into_repeated_module_urls() {
    for (depth, length, link, count) in [(4, 200, "[a]()", 20_000), (16, 250, "[a](b)", 50_000)] {
        let base = format!("{}/", "!".repeat(length)).repeat(depth);
        let input = sources(
            &format!("{base}m.qli"),
            &format!("//! {}\n", link.repeat(count)),
        );
        for format in [OutputFormat::Html, OutputFormat::Both] {
            let rendered = render_files_with_format(&input, false, format).unwrap();
            assert!(rendered["index.html"].len() < 20_000);
            let body = page(&rendered, &format!("modules/{base}m.html"));
            assert_eq!(body.matches(">a</a>").count(), count);
            assert!(body.len() < 1 << 20);
        }
    }
}

#[test]
fn short_previews_and_source_listings_stop_while_writing() {
    let base = format!("{}/", "!".repeat(250)).repeat(16);
    let input = sources(
        &format!("{base}m.qli"),
        &format!("//! {}\n", "[a]()".repeat(800)),
    );
    for format in [OutputFormat::Html, OutputFormat::Both] {
        let diagnostic = render_files_with_format(&input, false, format).unwrap_err();
        assert_eq!(diagnostic.id, "limit");
        assert!(diagnostic.message.contains("index.html"), "{diagnostic}");
        let source = sources("m.qli", &"\n".repeat(200_000));
        let diagnostic = render_reference(
            &source,
            false,
            format,
            &HtmlInputs {
                qlt: &Files::new(),
                proofs: None,
                include_source: true,
            },
        )
        .unwrap_err();
        assert_eq!(diagnostic.id, "limit");
        assert!(diagnostic.message.contains("source/m.html"), "{diagnostic}");
    }
}

#[test]
fn markdown_and_dual_generation_share_the_site_budget() {
    let mut input = Files::new();
    let directory = format!("{}/", "_".repeat(250)).repeat(16);
    for i in 0..400 {
        let name = format!("{directory}m{i:04}.qli");
        input.insert(name, Vec::new());
    }
    for format in [OutputFormat::Markdown, OutputFormat::Both] {
        let diagnostic = render_files_with_format(&input, false, format).unwrap_err();
        assert_eq!(diagnostic.id, "limit");
        assert!(diagnostic.message.contains("index.md"), "{diagnostic}");
    }
}

#[test]
fn html_index_preserves_relative_links_from_module_summaries() {
    let input = sources(
        "nested path/雪.qli",
        r#"//! See [identity](#decl-identity), [peer](peer.html#decl-other), [parent](../parent.html), [query](?view=api#decl-identity), [this page](), and [reference](https://example.com/).
pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}
"#,
    );
    let rendered = render_files_with_format(&input, false, OutputFormat::Html).unwrap();
    let index = page(&rendered, "index.html");
    let module = page(&rendered, "modules/nested path/雪.html");
    for (original, rebased) in [
        (
            "#decl-identity",
            "modules/nested%20path/%E9%9B%AA.html#decl-identity",
        ),
        (
            "peer.html#decl-other",
            "modules/nested%20path/peer.html#decl-other",
        ),
        ("../parent.html", "modules/nested%20path/../parent.html"),
        (
            "?view=api#decl-identity",
            "modules/nested%20path/%E9%9B%AA.html?view=api#decl-identity",
        ),
        ("", "modules/nested%20path/%E9%9B%AA.html"),
        ("https://example.com/", "https://example.com/"),
    ] {
        assert!(index.contains(&format!(r#"href="{rebased}""#)), "{rebased}");
        assert!(
            module.contains(&format!(r#"href="{original}""#)),
            "{original}"
        );
    }
    assert!(module.contains(r#"id="decl-identity""#));
    assert!(!index.contains(r##"href="#decl-identity""##));
}

#[test]
fn html_links_follow_generated_modules_and_keep_other_markdown_destinations() {
    let mut input = sources(
        "nested/a.qli",
        r#"//! See [module b](b.md) and [its declaration][peer]. Also see [the guide](<雪 guide.html>), [the guide declaration](%E9%9B%AA%20guide.md#decl-guide), [project notes](../../notes.md) and [remote notes](https://example.com/b.md).
//!
//! [peer]: b.md?view=api#decl-b "Sibling module"
/// See [top](../top.md#decl-top).
pub fn a(b: Bit) -> Bit { b }
"#,
    );
    for (label, name) in [
        ("nested/b.qli", "b"),
        ("nested/雪 guide.qli", "guide"),
        ("top.qli", "top"),
    ] {
        input.insert(
            label.into(),
            format!("pub fn {name}(b: Bit) -> Bit {{ b }}\n").into_bytes(),
        );
    }

    let markdown = render_files(&input, false).unwrap();
    let markdown_page = page(&markdown, "modules/nested/a.md");
    assert!(markdown_page.contains("[module b](b.md)"));
    assert!(markdown_page.contains("[peer]: b.md?view=api#decl-b"));
    for format in [OutputFormat::Html, OutputFormat::Both] {
        let rendered = render_files_with_format(&input, false, format).unwrap();
        let index = page(&rendered, "index.html");
        let module = page(&rendered, "modules/nested/a.html");
        for (href, index_href, label) in [
            ("b.html", "modules/nested/b.html", "module b"),
            (
                "b.html?view=api#decl-b",
                "modules/nested/b.html?view=api#decl-b",
                "its declaration",
            ),
            (
                "%E9%9B%AA%20guide.html",
                "modules/nested/%E9%9B%AA%20guide.html",
                "the guide",
            ),
            (
                "%E9%9B%AA%20guide.html#decl-guide",
                "modules/nested/%E9%9B%AA%20guide.html#decl-guide",
                "the guide declaration",
            ),
            (
                "../../notes.md",
                "modules/nested/../../notes.md",
                "project notes",
            ),
            (
                "https://example.com/b.md",
                "https://example.com/b.md",
                "remote notes",
            ),
        ] {
            for (contents, target) in [(&module, href), (&index, index_href)] {
                assert!(
                    contents.contains(&format!(r#"href="{target}""#)),
                    "{target}"
                );
                assert!(contents.contains(&format!(">{label}</a>")), "{label}");
            }
        }
        assert!(index.contains(r#"title="Sibling module""#));
        assert!(module.contains(r##"href="../top.html#decl-top""##));
        for (label, anchor) in [
            ("modules/nested/b.html", "decl-b"),
            ("modules/nested/雪 guide.html", "decl-guide"),
            ("modules/top.html", "decl-top"),
        ] {
            assert!(page(&rendered, label).contains(&format!(r#"id="{anchor}""#)));
        }
        if format == OutputFormat::Both {
            for (label, bytes) in &markdown {
                assert_eq!(&rendered[label], bytes, "{label}");
            }
        } else {
            assert!(rendered.keys().all(|label| !label.ends_with(".md")));
        }
    }
}

#[test]
fn public_reexports_retain_paths_comments_and_explicit_prelude_mode() {
    let input = sources(
        "facade.qli",
        "//! Facade\n#![no_implicit_prelude]\n//! Explicit lookup\n/// Public gate\npub use std::gate::{x,z};\nuse std::state::init0;",
    );
    let rendered = render_files(&input, false).unwrap();
    let text = page(&rendered, "modules/facade.md");
    assert!(text.contains("Implicit prelude: disabled."));
    for name in ["x", "z"] {
        assert!(text.contains(&format!("{name} (public reexport)")));
        assert!(text.contains(&format!("pub use std::gate::{name};")));
    }
    assert!(text.contains("Public gate") && text.contains("Explicit lookup"));
    assert!(!text.contains("init0") && !text.contains("No visible declarations."));
}
#[test]
fn output_paths_accept_both_forms_and_reject_missing_or_repeated_values() {
    let (_temp, root) = canonical_temp();
    let input = root.join("sources with spaces");
    fs::create_dir(&input).unwrap();
    fs::write(
        input.join("module.qli"),
        "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    let output = root.join("docs with spaces");
    let equal = run(&command_args(&input, &output));
    let spaced_args = vec![
        "--output".into(),
        output.as_os_str().to_owned(),
        input.as_os_str().to_owned(),
    ];
    let spaced = run(&spaced_args);
    assert_eq!(equal.exit_code, 0);
    assert_eq!(spaced.exit_code, 0);
    assert_eq!(equal.envelope, spaced.envelope);
    for args in [
        vec!["source", "--output"],
        vec!["source", "--output", ""],
        vec!["source", "--output", "--format=json"],
        vec!["source", "--output", "--document-private-items"],
        vec!["source", "--output=a", "--output", "b"],
        vec!["source", "--output", "a", "--output=b"],
    ] {
        let args: Vec<_> = args.into_iter().map(OsString::from).collect();
        assert_eq!(run(&args).exit_code, 2);
    }
}

#[test]
fn public_default_and_private_option_preserve_all_module_pages() {
    let mut files = sources(
        "main.qli",
        "//! Visible module.\n/// Public notes.\npub unitary fn shown(q:Q<Bit>)->Q<Bit>{q}\n/// Secret notes.\nunitary fn hidden(q:Q<Bit>)->Q<Bit>{q}",
    );
    files.insert(
        "nested/private.qli".into(),
        b"unitary fn internal(q:Q<Bit>)->Q<Bit>{q}".to_vec(),
    );
    let public = render_files(&files, false).unwrap();
    let main = page(&public, "modules/main.md");
    assert!(main.contains("Visible module.") && main.contains("Public notes."));
    assert!(main.contains("shown (public)") && !main.contains("hidden"));
    assert!(!main.contains("Secret notes."));
    assert!(page(&public, "index.md").contains("nested::private"));
    assert!(page(&public, "modules/nested/private.md").contains("No visible declarations."));
    let all = render_files(&files, true).unwrap();
    assert!(page(&all, "modules/main.md").contains("hidden (private)"));
    assert!(page(&all, "modules/main.md").contains("Secret notes."));
    assert!(page(&all, "modules/nested/private.md").contains("internal (private)"));
}

#[test]
fn signatures_retain_static_parameters_constraints_and_meaning_bindings() {
    let input = sources(
        "api.qli",
        "pub meaning M:Bit=permutation_by(flip);\npub unitary fn apply[const U:Op<Bit,M>](q:Q<Bit>)->Q<Bit> requires Applicable(U), Adjointable(U), Controllable(U) {U(q)}\npub classical fn flip(b:Bit)->Bit{not b}",
    );
    let output = render_files(&input, false).unwrap();
    let text = page(&output, "modules/api.md");
    assert!(text.contains("pub meaning M:Bit=permutation_by(flip);"));
    assert!(text.contains("[const U:Op<Bit,M>]"));
    assert!(text.contains("requires Applicable(U), Adjointable(U), Controllable(U)"));
    assert!(!text.contains("{U(q)}"));
    assert!(text.contains("pub classical fn flip(b:Bit)->Bit\n```"));
}

#[test]
fn every_declaration_kind_and_signature_comment_is_documented() {
    let input = sources(
        "kinds.qli",
        "pub meaning P:Bit=phase_by(phase);\npub classical fn phase(b:Bit)->Bit /* { comment } */ {b}\npub isometry fn preparation(q:Q<Bit>)->Q<Bit>{q}\npub unitary fn unit(q:Q<Bit>)->Q<Bit>{q}\npub observe fn measurement(q:Q<Bit>)->Bit{1}",
    );
    let output = render_files(&input, false).unwrap();
    let text = page(&output, "modules/kinds.md");
    for name in ["P", "phase", "preparation", "unit", "measurement"] {
        assert!(text.contains(&format!("## {name} (public)")));
    }
    assert!(text.contains("pub classical fn phase(b:Bit)->Bit /* { comment } */\n```"));
    assert!(!text.contains("{1}"));
}

#[test]
fn quantum_match_bodies_remain_outside_syntax_only_function_signatures() {
    let input = sources(
        "control.qli",
        "/// Selector notes.\npub unitary fn select(s:Q<Bits<2>>,q:Q<Bit>)->(Q<Bits<2>>,Q<Bit>){qmatch(s,q){3=>third,0=>zero,2=>second,1=>first}}",
    );
    let output = render_files(&input, false).unwrap();
    let text = page(&output, "modules/control.md");
    assert!(text.contains("Selector notes."));
    assert!(
        text.contains("pub unitary fn select(s:Q<Bits<2>>,q:Q<Bit>)->(Q<Bits<2>>,Q<Bit>)\n```")
    );
    assert!(!text.contains("qmatch"));
    assert!(!text.contains("third"));
}

#[test]
fn nominal_type_docs_preserve_member_order_and_public_visibility() {
    let input = sources(
        "types.qli",
        "/// Choice notes.\npub enum Choice {\n/// Third notes.\nThird,\n/// First notes.\nFirst, Second }\n/// Record notes.\npub struct Record {\n/// Visible notes.\npub visible: Choice,\n/// Secret notes.\nhidden: Unit }\n/// Hidden type notes.\nstruct Hidden { pub field: Bit }\npub struct Empty {}",
    );
    let public = render_files(&input, false).unwrap();
    let text = page(&public, "modules/types.md");
    assert!(text.contains("## Choice (public)"));
    assert!(text.contains("pub enum Choice\n```"));
    assert!(text.contains("Choice notes."));
    assert!(text.contains("Third notes.") && text.contains("First notes."));
    assert!(text.find("### Third (variant)").unwrap() < text.find("### First (variant)").unwrap());
    assert!(text.find("### First (variant)").unwrap() < text.find("### Second (variant)").unwrap());
    assert!(text.contains("pub struct Record\n```"));
    assert!(text.contains("pub visible: Choice\n```"));
    assert!(text.contains("Visible notes."));
    assert!(text.contains("Private fields are omitted."));
    assert!(!text.contains("hidden") && !text.contains("Secret notes."));
    assert!(!text.contains("Hidden"));
    assert!(text.contains("## Empty (public)"));
    assert!(!text.contains("No visible declarations."));
    let all = render_files(&input, true).unwrap();
    let text = page(&all, "modules/types.md");
    assert!(text.contains("### hidden (private field)"));
    assert!(text.contains("hidden: Unit\n```") && text.contains("Secret notes."));
    assert!(text.contains("## Hidden (private)") && text.contains("Hidden type notes."));
    assert!(!text.contains("Private fields are omitted."));
    assert_eq!(render_files(&input, true).unwrap(), all);
}

#[test]
fn nominal_member_fences_and_inner_docs_use_original_source_spans() {
    let input = sources(
        "fences.qli",
        "pub struct R {\r\n/*! Inner type notes. */\r\n/// Member notes.\r\npub value: /* ```` retained */ Bits<2>, private_value: Unit }",
    );
    let output = render_files(&input, false).unwrap();
    let text = page(&output, "modules/fences.md");
    assert!(text.contains("Inner type notes."));
    assert!(text.contains("Member notes."));
    assert!(text.contains("`````qli\npub value: /* ```` retained */ Bits<2>\n`````"));
    assert!(!text.contains("private_value"));
    assert!(!text.contains('\r'));
}

#[test]
fn inner_outer_utf8_crlf_and_markdown_fences_survive_rendering() {
    let input = sources(
        "雪 [module].qli",
        "//! 雪 module.\r\n/** Outer documentation.\r\n```qli\r\nexample\r\n```\r\n*/\r\npub unitary fn example(/* ```` signature */ q:Q<Bit>)->Q<Bit>{\r\n/*! Inner documentation. */\r\nq\r\n}",
    );
    let output = render_files(&input, false).unwrap();
    let text = page(&output, "modules/雪 [module].md");
    assert!(text.contains("雪 module."));
    assert!(text.contains("Outer documentation."));
    assert!(text.contains("Inner documentation."));
    assert!(text.contains("`````qli\npub unitary fn example(/* ```` signature */"));
    assert!(text.contains("```qli\nexample\n```"));
    assert!(!text.contains('\r'));
    let index = page(&output, "index.md");
    assert!(index.contains("%E9%9B%AA%20%5Bmodule%5D.md"));
    assert!(index.contains("&#91;module&#93;"));
}

#[test]
fn syntax_only_generation_accepts_type_and_name_errors_without_executing_examples() {
    let input = sources(
        "bad_types.qli",
        "/// ```qli\n/// this is not executable source\n/// ```\npub unitary fn invalid()->Q<Bit>{missing()}",
    );
    let output = render_files(&input, false).unwrap();
    let text = page(&output, "modules/bad_types.md");
    assert!(text.contains("invalid (public)"));
    assert!(text.contains("this is not executable source"));
    assert!(text.contains("no type, ownership or contract verification"));
}

#[test]
fn empty_sources_generate_a_deterministic_index() {
    let output = render_files(&Files::new(), false).unwrap();
    assert_eq!(output.len(), 1);
    assert!(page(&output, "index.md").contains("No source modules."));
    assert_eq!(output, render_files(&Files::new(), true).unwrap());
}

#[test]
fn parse_failures_preserve_original_utf8_coordinates_and_do_not_publish() {
    let (_temp, root) = canonical_temp();
    fs::write(root.join("invalid.qli"), "// 雪\r\ninvalid").unwrap();
    let output = root.join("docs");
    let report = run(&command_args(&root.join("invalid.qli"), &output));
    assert_eq!(report.exit_code, 1);
    let result = report.envelope.result.unwrap();
    assert_eq!(result["source_count"], 1);
    assert_eq!(result["qleisli_check"]["reason"], "syntax_only");
    assert!(result["artifact_path"].is_null());
    assert_eq!(result["files"], serde_json::json!([]));
    assert_eq!(result["tool"]["version"], env!("CARGO_PKG_VERSION"));
    let location = report.envelope.diagnostics[0].primary.as_ref().unwrap();
    assert_eq!(location.path, "invalid.qli");
    assert_eq!((location.line, location.column), (2, 1));
    assert_eq!(location.start, "// 雪\r\n".len());
    assert!(!output.exists());
}

#[test]
fn relocation_and_repeated_publication_are_deterministic() {
    let (_first, first) = canonical_temp();
    let (_second, second) = canonical_temp();
    let source = "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    for root in [&first, &second] {
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/module.qli"), source).unwrap();
    }
    let one = run(&command_args(&first.join("src"), &first.join("docs")));
    let two = run(&command_args(&second.join("src"), &second.join("docs")));
    let again = run(&command_args(&first.join("src"), &first.join("docs")));
    assert_eq!((one.exit_code, two.exit_code, again.exit_code), (0, 0, 0));
    let one = one.envelope.result.unwrap();
    let two = two.envelope.result.unwrap();
    assert_eq!(one["source_id"], two["source_id"]);
    assert_eq!(one["files"], two["files"]);
    assert_eq!(
        fs::read(first.join("docs/index.md")).unwrap(),
        fs::read(second.join("docs/index.md")).unwrap()
    );
    for file in one["files"].as_array().unwrap() {
        assert_eq!(
            file["sha256"].as_str().unwrap(),
            digest_path(&first.join("docs").join(file["path"].as_str().unwrap())).unwrap()
        );
    }
}

#[test]
fn conflicting_and_extra_artifacts_are_never_overwritten() {
    let (_temp, root) = canonical_temp();
    let generated = render_files(
        &sources("module.qli", "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}"),
        false,
    )
    .unwrap();
    let output = root.join("docs");
    publish(&output, &generated).unwrap();
    fs::write(output.join("index.md"), "unrelated content").unwrap();
    assert_eq!(
        publish(&output, &generated).unwrap_err().id,
        "artifact_mismatch"
    );
    assert_eq!(
        fs::read_to_string(output.join("index.md")).unwrap(),
        "unrelated content"
    );
    fs::write(output.join("index.md"), &generated["index.md"]).unwrap();
    fs::create_dir(output.join("extra")).unwrap();
    assert_eq!(
        publish(&output, &generated).unwrap_err().id,
        "artifact_mismatch"
    );
    assert!(output.join("extra").exists());
}

#[test]
fn output_failure_retains_input_binding_and_intended_artifact_inventory() {
    let (_temp, root) = canonical_temp();
    let input = root.join("module.qli");
    fs::write(&input, "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}").unwrap();
    let output = root.join("docs");
    fs::write(&output, "unrelated").unwrap();
    let report = run(&command_args(&input, &output));
    assert_eq!(report.exit_code, 1);
    let result = report.envelope.result.unwrap();
    assert_eq!(result["source_count"], 1);
    assert!(result["artifact_path"].is_null());
    assert_eq!(result["files"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(output).unwrap(), "unrelated");
}

#[test]
fn source_overlap_is_rejected_but_a_file_can_write_a_sibling_directory() {
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    fs::create_dir(&input).unwrap();
    fs::write(
        input.join("module.qli"),
        "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    let child = input.join("docs");
    assert_eq!(run(&command_args(&input, &child)).exit_code, 1);
    assert!(!child.exists());
    assert_eq!(run(&command_args(&input, &root)).exit_code, 1);
    assert_eq!(
        run(&command_args(&input.join("module.qli"), &child)).exit_code,
        0
    );
}

#[test]
fn overlapping_default_output_suggests_an_explicit_directory() {
    let (_temp, root) = canonical_temp();
    let source = root.join("src");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("module.qli"), "pub fn identity(b:Bit)->Bit{b}").unwrap();

    let binary = env!("CARGO_BIN_EXE_qlidoc");
    let help = Command::new(binary).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("If the default output is inside the source root")
    );

    let output = Command::new(binary)
        .current_dir(&source)
        .args([".", "--format=json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["id"], "doc_output");
    assert_eq!(
        report["diagnostics"][0]["suggestion"],
        "Use --output=PATH to choose a separate output directory."
    );
    assert!(report["result"]["artifact_path"].is_null());
    assert!(!source.join("target").exists());

    let destination = root.join("docs");
    let output = Command::new(binary)
        .current_dir(&source)
        .arg(".")
        .arg(format!("--output={}", destination.display()))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(destination.join("index.md").is_file());
}

#[test]
fn artifact_path_traversal_and_file_directory_collisions_are_rejected() {
    let (_temp, root) = canonical_temp();
    let output = root.join("docs");
    assert!(
        publish(
            &output,
            &Files::from([("../escape".into(), b"bad".to_vec())])
        )
        .is_err()
    );
    assert!(
        publish(
            &output,
            &Files::from([("dir".into(), vec![]), ("dir/file".into(), vec![])])
        )
        .is_err()
    );
    assert!(!output.exists());
    assert!(!root.join("escape").exists());
}

#[test]
fn source_names_that_produce_conflicting_output_paths_fail_before_publication() {
    let (_temp, root) = canonical_temp();
    let input = Files::from([
        (
            "a.qli".into(),
            b"pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}".to_vec(),
        ),
        (
            "a.md/b.qli".into(),
            b"pub unitary fn g(q:Q<Bit>)->Q<Bit>{q}".to_vec(),
        ),
    ]);
    let output = root.join("docs");
    let rendered = render_files(&input, false).unwrap();
    assert!(publish(&output, &rendered).is_err());
    assert!(!output.exists());
}

#[test]
fn concurrent_identical_publications_reuse_one_complete_output() {
    let (_temp, root) = canonical_temp();
    let output = root.join("docs");
    let rendered = render_files(
        &sources("module.qli", "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}"),
        false,
    )
    .unwrap();
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    publish(&output, &rendered)
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap().unwrap();
        }
    });
    assert_eq!(
        fs::read(output.join("index.md")).unwrap(),
        rendered["index.md"]
    );
    assert_eq!(
        fs::read(output.join("modules/module.md")).unwrap(),
        rendered["modules/module.md"]
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn special_output_files_are_rejected_without_changing_them() {
    let (_temp, root) = canonical_temp();
    let rendered = render_files(&Files::new(), false).unwrap();
    let output = root.join("docs");
    assert!(
        Command::new("mkfifo")
            .arg(&output)
            .status()
            .unwrap()
            .success()
    );
    assert!(publish(&output, &rendered).is_err());
    assert!(!fs::symlink_metadata(&output).unwrap().is_dir());
}

#[cfg(unix)]
#[test]
fn symlink_inputs_outputs_ancestors_and_entries_are_rejected() {
    use std::os::unix::fs::symlink;
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    fs::create_dir(&input).unwrap();
    fs::write(
        input.join("module.qli"),
        "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    symlink(input.join("module.qli"), root.join("alias.qli")).unwrap();
    assert_eq!(
        run(&command_args(&root.join("alias.qli"), &root.join("docs"))).exit_code,
        1
    );
    let generated = render_files(
        &sources("module.qli", "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}"),
        false,
    )
    .unwrap();
    fs::create_dir(root.join("elsewhere")).unwrap();
    symlink(root.join("elsewhere"), root.join("alias")).unwrap();
    assert!(publish(&root.join("alias/docs"), &generated).is_err());
    assert!(publish(&root.join("alias"), &generated).is_err());
    assert!(
        fs::read_dir(root.join("elsewhere"))
            .unwrap()
            .next()
            .is_none()
    );
    let output = root.join("docs");
    publish(&output, &generated).unwrap();
    symlink(input.join("module.qli"), output.join("extra.md")).unwrap();
    assert!(publish(&output, &generated).is_err());
}

#[test]
fn cli_is_one_json_envelope_with_portable_relative_paths_and_usage_exit_codes() {
    let (_temp, root) = canonical_temp();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("src/module.qli"),
        "pub unitary fn f(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
        .current_dir(&root)
        .args(["src", "--output=docs", "--format=json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["format"], "qlidoc.result");
    assert_eq!(envelope["version"], 1);
    assert_eq!(envelope["command"], "doc");
    assert_eq!(envelope["result"]["artifact_path"], "docs");
    assert_eq!(envelope["result"].as_object().unwrap().len(), 7);
    let version = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
        .args(["--version", "--format=json"])
        .output()
        .unwrap();
    assert!(version.status.success());
    let version: Value = serde_json::from_slice(&version.stdout).unwrap();
    assert_eq!(version["result"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        version["result"]["qleisli_version"],
        env!("CARGO_PKG_VERSION")
    );
    for args in [
        vec!["--format=json"],
        vec!["", "--format=json"],
        vec!["src", "--output=", "--format=json"],
        vec![
            "src",
            "--document-private-items",
            "--document-private-items",
            "--format=json",
        ],
        vec!["--help", "src", "--format=json"],
        vec!["src", "--format=json", "--format=json"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["diagnostics"][0]["category"],
            "usage"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let output = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
            .arg(OsString::from_vec(vec![0xff]))
            .arg("--format=json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["diagnostics"][0]["category"],
            "usage"
        );
    }
}

#[test]
fn cli_empty_root_and_default_identity_output_are_supported() {
    let (_temp, root) = canonical_temp();
    fs::create_dir(root.join("src")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
        .current_dir(&root)
        .args(["src", "--format=json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    let result = &envelope["result"];
    assert_eq!(result["qleisli_check"]["reason"], "no_sources");
    assert_eq!(result["source_count"], 0);
    assert_eq!(result["files"].as_array().unwrap().len(), 1);
    let expected = format!(
        "target/qlidoc/{}/{}/public",
        result["source_id"]
            .as_str()
            .unwrap()
            .trim_start_matches("sha256:"),
        result["tool"]["executable_sha256"]
            .as_str()
            .unwrap()
            .trim_start_matches("sha256:")
    );
    assert_eq!(result["artifact_path"], expected);
    assert!(root.join(expected).join("index.md").exists());
}

#[test]
fn reference_search_indexes_only_selected_declaration_information() {
    let (_temp, root) = canonical_temp();
    let input = root.join("src");
    let proofs = root.join("proofs");
    fs::create_dir_all(input.join("nested")).unwrap();
    fs::create_dir(&proofs).unwrap();
    fs::write(
        input.join("nested/gate.qli"),
        "/// Apply the *Hadamard* gate.\n///\n/// LaterParagraphOnly.\npub unitary fn hadamard(q:Q<Bit>)->Q<Bit>{q}\nunitary fn private_source_only(q:Q<Bit>)->Q<Bit>{q}\n",
    )
    .unwrap();
    fs::write(
        input.join("nested/identity.qlt"),
        r#"/// Compare the transform to a direct reference.
#[test(n in 1..=3)]
fn compare_transform(n: usize) {
    // TestBodyOnly.
    #[test]
    fn nested_ignored() {}
}
#[test]
fn plain() {}
#[test(values)]
fn unsupported() {}
"#,
    )
    .unwrap();
    fs::write(
        proofs.join("Quantum.lean"),
        r#"namespace Quantum
section
/- theorem hidden_in_comment : True := trivial -/
-- LeanCommentOnly
theorem identity (n : Nat) : n = n := by
  -- LeanProofOnly
  rfl
def text : String := "
theorem hidden_in_string : True := trivial
"
end
end Quantum
"#,
    )
    .unwrap();
    let output = root.join("api");
    let mut args = command_args(&input, &output);
    args.push("--output-format=both".into());
    let public = run(&args);
    assert_eq!(public.exit_code, 0, "{:?}", public.envelope);
    let public_search = fs::read_to_string(output.join("search.html")).unwrap();
    assert!(
        public_search.contains("nested::identity::compare_transform")
            && public_search.contains("QLT Draft")
    );
    assert!(!public_search.contains("Quantum.identity"));
    assert!(!output.join("source").exists());
    let ordinary_markdown = fs::read(output.join("index.md")).unwrap();

    let expanded = root.join("expanded");
    let mut args = command_args(&input, &expanded);
    args.extend([
        "--output-format=both".into(),
        "--include-source".into(),
        "--proofs".into(),
        proofs.as_os_str().to_owned(),
    ]);
    let report = run(&args);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let public = public.envelope.result.unwrap();
    let expanded_result = report.envelope.result.unwrap();
    assert_ne!(
        expanded_result["documentation_input_id"],
        public["documentation_input_id"]
    );
    assert_eq!(expanded_result["source_id"], public["source_id"]);
    assert_eq!(expanded_result["source_count"], 1);
    assert_eq!(
        fs::read(expanded.join("index.md")).unwrap(),
        ordinary_markdown
    );
    let search = fs::read_to_string(expanded.join("search.html")).unwrap();
    for expected in [
        "modules/nested/gate.html#decl-hadamard",
        "Apply the Hadamard gate.",
        "tests/nested/identity.qlt.html#decl-compare_transform-2",
        "tests/nested/identity.qlt.html#decl-plain-8",
        "proofs/Quantum.lean.html#decl-identity-5",
        "Quantum.identity",
    ] {
        assert!(search.contains(expected), "missing {expected}");
    }
    for private in [
        "private_source_only",
        "LaterParagraphOnly",
        "TestBodyOnly",
        "nested_ignored",
        "unsupported",
        "hidden_in_comment",
        "hidden_in_string",
        "LeanCommentOnly",
        "LeanProofOnly",
    ] {
        assert!(!search.contains(private), "indexed {private}");
    }
    let reference = fs::read_to_string(expanded.join("tests/nested/identity.qlt.html")).unwrap();
    assert!(reference.contains("Unsupported declaration headers at lines 10"));
    assert!(reference.contains("test-source/nested/identity.qlt.html#L2"));
    let qlt = fs::read_to_string(expanded.join("test-source/nested/identity.qlt.html")).unwrap();
    assert!(qlt.contains("TestBodyOnly") && qlt.contains("id=\"L2\""));
    let qli = fs::read_to_string(expanded.join("source/nested/gate.html")).unwrap();
    assert!(qli.contains("private_source_only"));
    let lean = fs::read_to_string(expanded.join("proofs/Quantum.lean.html")).unwrap();
    assert!(!lean.contains("LeanCommentOnly") && !lean.contains("LeanProofOnly"));
    assert!(lean.contains("theorem identity (n : Nat) : n = n"));
}

#[test]
fn lean_raw_strings_cannot_contribute_declarations_from_proof_bodies() {
    let proofs = sources(
        "Example.lean",
        r###"namespace Example
theorem real : True := by
  let hidden := r##"embedded "#
theorem fake : True := trivial
" more content"##
  trivial
def quote : Char := '"'
theorem afterLiteral : True := trivial
theorem inHeader : r##"embedded " := inside_signature"## = r##"embedded " := inside_signature"## := by rfl
end Example
"###,
    );
    let rendered = render_reference(
        &Files::new(),
        false,
        OutputFormat::Html,
        &HtmlInputs {
            qlt: &Files::new(),
            proofs: Some(&proofs),
            include_source: false,
        },
    )
    .unwrap();
    for path in ["search.html", "proofs/Example.lean.html"] {
        let html = page(&rendered, path);
        assert!(!html.contains("fake"), "proof body appeared in {path}");
        assert!(
            html.contains("Example.real"),
            "missing original theorem in {path}"
        );
        assert!(
            html.contains("Example.afterLiteral"),
            "missing subsequent theorem in {path}"
        );
        assert!(
            html.contains("inside_signature"),
            "truncated written signature in {path}"
        );
    }
}

#[test]
fn lean_quoted_namespaces_preserve_qualified_paths_inside_and_after_the_scope() {
    let proofs = sources(
        "Example.lean",
        r#"namespace Outer
namespace «with space»
section
theorem inside : True := trivial
end
end «with space»
theorem afterInner : True := trivial
end Outer
theorem outside : True := trivial
"#,
    );
    let rendered = render_reference(
        &Files::new(),
        false,
        OutputFormat::Html,
        &HtmlInputs {
            qlt: &Files::new(),
            proofs: Some(&proofs),
            include_source: false,
        },
    )
    .unwrap();
    let search = page(&rendered, "search.html");
    let reference = page(&rendered, "proofs/Example.lean.html");
    for qualified in ["Outer.«with space».inside", "Outer.afterInner", "outside"] {
        assert!(search.contains(&format!("<code>{qualified}</code>")));
        assert!(reference.contains(&format!("data-item-path=\"{qualified}\"")));
    }
}

fn lean_reference(source: &str) -> Files {
    render_reference(
        &Files::new(),
        false,
        OutputFormat::Html,
        &HtmlInputs {
            qlt: &Files::new(),
            proofs: Some(&sources("Example.lean", source)),
            include_source: false,
        },
    )
    .unwrap()
}

#[test]
fn lean_command_quotations_in_proof_bodies_are_omitted() {
    let rendered = lean_reference(
        r#"import Lean
open Lean
namespace Outer
theorem original : True := by
  let stmt : TSyntax `command := Unhygienic.run `(command|
theorem quotedOnly (x : Nat) : x = x := by rfl
)
  trivial
theorem following : True := trivial
end Outer
"#,
    );
    for path in ["search.html", "proofs/Example.lean.html"] {
        let html = page(&rendered, path);
        assert!(!html.contains("quotedOnly"));
        assert!(html.contains("Outer.original") && html.contains("Outer.following"));
    }
}

#[test]
fn lean_modified_sections_preserve_the_enclosing_namespace() {
    let rendered = lean_reference(
        r#"module
namespace Outer
public noncomputable section Proofs
def inside : Nat := 1
end Proofs
noncomputable section
def anonymous : Nat := 2
end
theorem afterSection : True := trivial
end Outer
theorem outside : True := trivial
"#,
    );
    let search = page(&rendered, "search.html");
    let reference = page(&rendered, "proofs/Example.lean.html");
    for qualified in [
        "Outer.inside",
        "Outer.anonymous",
        "Outer.afterSection",
        "outside",
    ] {
        assert!(search.contains(&format!("<code>{qualified}</code>")));
        assert!(reference.contains(&format!("data-item-path=\"{qualified}\"")));
    }
}

#[test]
fn lean_inline_let_bindings_stay_in_the_written_header() {
    let rendered = lean_reference(
        "theorem written : let n := (0 : Nat); n = 0 := by rfl\n\
         theorem nested : let m := let n := (0 : Nat); n; m = 0 := by rfl\n",
    );
    for path in ["search.html", "proofs/Example.lean.html"] {
        let html = page(&rendered, path);
        assert!(html.contains("theorem written : let n := (0 : Nat); n = 0</code>"));
        assert!(html.contains("theorem nested : let m := let n := (0 : Nat); n; m = 0</code>"));
        assert!(!html.contains("by rfl"));
    }
}

#[test]
fn documentation_expansion_requires_html_and_disjoint_input_and_output() {
    let (_temp, root) = canonical_temp();
    let source = root.join("src");
    let proof = root.join("proofs");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&proof).unwrap();
    let mut args = command_args(&source, &root.join("api"));
    args.push("--include-source".into());
    assert_eq!(run(&args).exit_code, 2);
    args.extend([
        "--output-format=html".into(),
        "--proofs".into(),
        source.into(),
    ]);
    assert_eq!(run(&args).exit_code, 1);
    let mut args = command_args(&root.join("src"), &proof.join("api"));
    args.extend([
        "--output-format=html".into(),
        "--proofs".into(),
        proof.clone().into(),
    ]);
    assert_eq!(run(&args).exit_code, 1);
    assert!(!proof.join("api").exists());
}

#[test]
fn standalone_qrate_brand_is_escaped_in_titles_and_navigation() {
    let (_temp, root) = canonical_temp();
    let input = root.join("lib.qli");
    let output = root.join("doc");
    fs::write(&input, "pub fn keep(b: Bit) -> Bit { b }\n").unwrap();
    let mut args = command_args(&input, &output);
    args.extend([
        "--output-format=html".into(),
        "--qrate-name=R&D <core>".into(),
    ]);
    let result = run(&args);
    assert_eq!(result.exit_code, 0, "{:?}", result.envelope);
    for name in ["index.html", "modules/lib.html", "search.html"] {
        let html = fs::read_to_string(output.join(name)).unwrap();
        assert!(html.contains(" · R&amp;D &lt;core&gt;</title>"));
        assert!(html.contains("R&amp;D &lt;core&gt;</a>"));
        assert!(!html.contains("R&D <core>"));
    }
}

#[test]
fn external_reexports_and_types_keep_their_alias_in_both_formats() {
    let input = sources(
        "lib.qli",
        concat!(
            "/// See @a::m::f.\npub use @a::{m::f, m::Y};\n",
            "pub unitary fn pass(q: Q<@a::m::Y>) -> Q<@a::m::Y> { @a::m::f(q) }\n",
        ),
    );
    let docs = render_reference(
        &input,
        false,
        OutputFormat::Both,
        &HtmlInputs {
            qlt: &Files::new(),
            proofs: None,
            include_source: true,
        },
    )
    .unwrap();
    let markdown = page(&docs, "modules/lib.md");
    assert!(markdown.contains("pub use @a::m::f;"));
    assert!(markdown.contains("pub use @a::m::Y;"));
    assert!(markdown.contains("Q<@a::m::Y>"));
    assert_eq!(markdown.matches("See @a::m::f.").count(), 2);
    assert!(page(&docs, "modules/lib.html").contains("@a::m::Y"));
    assert!(page(&docs, "source/lib.html").contains("@a::m::f(q)"));
}
