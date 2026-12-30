use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const MANIFEST: &str = r#"schema-version = 2
[qrate]
name = "guides"
version = "0.1.0"
edition = "2026"
[source]
root = "src"
[tests]
root = "tests"
[docs]
root = "handbook"
"#;

fn qrate() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for directory in ["src", "tests", "handbook/nested"] {
        fs::create_dir_all(root.path().join(directory)).unwrap();
    }
    fs::write(root.path().join("Qlirgo.toml"), MANIFEST).unwrap();
    root
}

fn document_test(root: &Path, args: &[&str], native: bool) -> (Output, Value) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_qlirgo"));
    command.current_dir(root).args(args).arg("--format=json");
    if !native {
        command.env_remove("QLEISLI_KERNEL");
    }
    json_response(command.output().unwrap())
}

fn json_response(output: Output) -> (Output, Value) {
    let response = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!("{error}: {}", String::from_utf8_lossy(&output.stderr));
    });
    (output, response)
}

fn binary_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[cfg(unix)]
#[test]
fn deploy_source_paths_and_published_artifact_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let root = qrate();
    let path = root.path();
    fs::create_dir(path.join("deploy")).unwrap();
    fs::write(
        path.join("deploy/main.qli"),
        "pub classical fn zero() -> Bit { 0 }",
    )
    .unwrap();
    let qlidoc = env!("CARGO_BIN_EXE_qlidoc");
    let run = |tool: &str, args: &[&str]| {
        json_response(
            Command::new("sh")
                .current_dir(path)
                .args(["-c", "umask 022 && exec \"$@\"", "artifact-mode", tool])
                .args(args)
                .arg("--format=json")
                .output()
                .unwrap(),
        )
    };
    let (output, generation) = run(qlidoc, &["deploy", "--output-format=html", "--output=site"]);
    assert!(output.status.success(), "{generation}");
    assert_eq!(generation["result"]["source_count"], 1);
    fs::write(path.join("generation.json"), &output.stdout).unwrap();
    let args = [
        "deploy",
        "site",
        "--target=github-pages",
        "--report=generation.json",
        "--output=pages",
    ];
    let (output, report) = run(qlidoc, &args);
    assert!(output.status.success(), "{report}");
    for name in ["site", "pages", "pages/assets"] {
        assert_eq!(
            fs::metadata(path.join(name)).unwrap().permissions().mode() & 0o777,
            0o755,
            "{name}"
        );
    }
    fs::set_permissions(path.join("pages"), fs::Permissions::from_mode(0o700)).unwrap();
    let (output, repeat) = run(qlidoc, &args);
    assert!(output.status.success(), "{repeat}");
    assert_eq!(
        fs::metadata(path.join("pages"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );

    if std::env::var_os("QLEISLI_KERNEL").is_some() {
        fs::write(
            path.join("src/lib.qli"),
            "pub unitary fn keep(q: Q<Bit>) -> Q<Bit> { q }",
        )
        .unwrap();
        let (output, build) = run(env!("CARGO_BIN_EXE_qlirgo"), &["build"]);
        assert!(output.status.success(), "{build}");
        let artifact = path.join(build["result"]["artifact_path"].as_str().unwrap());
        assert_eq!(
            fs::metadata(artifact).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

#[test]
fn qrate_check_identifies_the_actual_invalid_manifest() {
    let root = qrate();
    let path = root.path();
    fs::write(
        path.join("src/lib.qli"),
        "pub classical fn zero() -> Bit { 0 }",
    )
    .unwrap();
    fs::write(
        path.join("src/Qargo.toml"),
        "schema-version=2\n[qrate]\nedition=\"2031\"\n",
    )
    .unwrap();
    let (output, report) = document_test(path, &["check"], false);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("src/Qargo.toml"),
        "{report}"
    );

    fs::remove_file(path.join("src/Qargo.toml")).unwrap();
    fs::remove_file(path.join("Qlirgo.toml")).unwrap();
    for name in ["Qargo.toml", "Custom.toml"] {
        fs::write(
            path.join(name),
            format!("{MANIFEST}\n[unknown]\nfield = 1\n"),
        )
        .unwrap();
        let arg = format!("--manifest-path={name}");
        let (output, report) = document_test(path, &["check", &arg], false);
        assert_eq!(output.status.code(), Some(1), "{report}");
        let diagnostic = &report["diagnostics"][0];
        assert_eq!(diagnostic["primary"]["path"], name, "{report}");
        assert_eq!(diagnostic["primary"]["column"], 2);
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("unknown field")
        );
        fs::remove_file(path.join(name)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn symlinked_qlirgo_can_select_tools_beside_its_real_executable() {
    use std::os::unix::fs::symlink;

    let root = qrate();
    let link = root.path().join("qlirgo-link");
    symlink(env!("CARGO_BIN_EXE_qlirgo"), &link).unwrap();
    let (output, report) = json_response(
        Command::new(link)
            .current_dir(root.path())
            .env("PATH", "/usr/bin:/bin")
            .args(["fmt", "--check", "--format=json"])
            .output()
            .unwrap(),
    );
    assert!(output.status.success(), "{report}");
    assert_eq!(report["command"], "fmt", "{report}");
}

#[test]
fn renders_standalone_markdown_without_sources_or_checker() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("README.md");
    fs::write(
        &source,
        r#"# Reader's Guide

## Try it

[Jump](#try-it)

## Query

[Search concepts](#query)

<!-- qlirgo-example {"expect":"run"} -->

<!--
Unpublished draft text.

Another private paragraph.
--> Text after the comment.

Text before an inline <!-- hidden inline comment --> end.

```markdown
<!-- This is a literal example. -->
```

<script>bad()</script>
"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlidoc"))
        .current_dir(root.path())
        .env_remove("QLEISLI_KERNEL")
        .args(["README.md", "--output=rendered", "--format=json"])
        .output()
        .unwrap();
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{response}");
    assert_eq!(response["result"]["source_count"], 0);
    assert_eq!(response["result"]["qleisli_check"]["reason"], "no_sources");
    assert_eq!(response["result"]["output_format"], "html");
    let rendered = root.path().join("rendered");
    assert!(binary_text(&rendered.join("index.html")).contains("guides/README.html"));
    let guide = binary_text(&rendered.join("guides/README.html"));
    assert!(guide.contains("<h2 id=\"try-it\">Try it</h2>"), "{guide}");
    assert!(guide.contains("href=\"#try-it\""));
    assert!(guide.contains("<h2 id=\"query\">Query</h2>"));
    assert!(guide.contains("href=\"#query\""));
    assert!(guide.contains("&lt;script&gt;"));
    assert!(guide.contains("Text after the comment."));
    assert!(guide.contains("This is a literal example."));
    for hidden in [
        "qlirgo-example",
        "Unpublished draft text.",
        "Another private paragraph.",
        "hidden inline comment",
    ] {
        assert!(!guide.contains(hidden), "{hidden:?} appeared in {guide}");
    }
}

#[test]
fn managed_markdown_is_a_frozen_html_input_with_links() {
    let root = qrate();
    let path = root.path();
    fs::write(path.join("README.md"), "# Outside the declared root\n").unwrap();
    fs::write(
        path.join("handbook/Overview.md"),
        "# Overview\n\n[Details](nested/Next%20Steps.md?mode=guide#start)\n\n[API](nested/Next%20Steps%2Emd?mode=guide#api-v029)\n\n[Second examples](nested/Next%20Steps.md#examples-2)\n\n[Content section](#content)\n\n## Content\n\n## Color Scheme\n",
    )
    .unwrap();
    fs::write(
        path.join("handbook/nested/Next Steps.md"),
        "# Next Steps\n\n## Start\n\n## API v0.2.9\n\n## Examples\n\nFirst.\n\n## Examples\n\nSecond.\n\n## Examples-1\n\n## A.B\n\n## A B\n",
    )
    .unwrap();
    let render = || {
        let (output, response) = document_test(path, &["doc", "--output-format=both"], false);
        assert!(output.status.success(), "{response}");
        response["result"].clone()
    };
    let first = render();
    assert_eq!(first["source_count"], 0);
    let rendered = path.join(first["artifact_path"].as_str().unwrap());
    assert!(binary_text(&rendered.join("index.html")).contains("guides/Overview.html"));
    assert!(rendered.join("index.md").is_file());
    assert!(!rendered.join("guides/README.html").exists());
    let overview = binary_text(&rendered.join("guides/Overview.html"));
    assert!(overview.contains("href=\"nested/Next%20Steps.html?mode=guide#start\""));
    assert!(overview.contains("href=\"nested/Next%20Steps.html?mode=guide#api-v029\""));
    assert!(overview.contains("href=\"nested/Next%20Steps.html#examples-2\""));
    assert_eq!(overview.matches("id=\"content\"").count(), 1);
    assert_eq!(overview.matches("id=\"color-scheme\"").count(), 1);
    assert!(overview.contains("<h2 id=\"content\">Content</h2>"));
    assert!(overview.contains("<h2 id=\"color-scheme\">Color Scheme</h2>"));
    assert!(overview.contains("class=\"skip\" href=\"#qlidoc:content\""));
    assert!(overview.contains("<main id=\"qlidoc:content\""));
    assert!(overview.contains("<label for=\"qlidoc:color-scheme\""));
    assert!(overview.contains("<select id=\"qlidoc:color-scheme\""));
    let next = binary_text(&rendered.join("guides/nested/Next Steps.html"));
    assert!(next.contains(r#"<h2 id="start">Start</h2>"#));
    assert!(next.contains(
        "id=\"api-v0-2-9\" aria-hidden=\"true\"></span>\n<h2 id=\"api-v029\">API v0.2.9</h2>"
    ));
    assert!(next.contains("<h2 id=\"examples\">Examples</h2>\n<p>First.</p>"));
    assert!(next.contains("<h2 id=\"examples-2\">Examples</h2>\n<p>Second.</p>"));
    assert_eq!(next.matches("id=\"examples-1\"").count(), 1);
    assert!(next.contains(r#"<h2 id="examples-1">Examples-1</h2>"#));
    assert!(next.contains("id=\"a-b\" aria-hidden=\"true\"></span>\n<h2 id=\"ab\">A.B</h2>"));
    assert!(next.contains("id=\"a-b-2\" aria-hidden=\"true\"></span>\n<h2 id=\"a-b-1\">A B</h2>"));
    fs::write(path.join("handbook/nested/Next Steps.md"), "# Revised\n").unwrap();
    let second = render();
    assert_eq!(second["source_id"], first["source_id"]);
    assert_ne!(
        second["documentation_input_id"],
        first["documentation_input_id"]
    );
}

fn example(id: &str, outcome: &str, body: &str) -> String {
    format!(
        "<!-- qlirgo-example {{\"id\":\"{id}\",\"edition\":\"2026\",\"expect\":\"run\",\"files\":[\"example.qli\"],\"entry\":\"example::run_example\",{outcome}}} -->\n```qli\n{body}\n```\n\n"
    )
}

#[test]
fn links_between_captured_guides_and_modules_keep_fragments_and_legacy_bookmarks() {
    let temp = qrate();
    let root = temp.path();
    fs::write(root.join("src/lib.qli"), concat!(
        "//! See [the guide](../guides/guide.md#examples-2), [invalid](lib::identity), and [mail](mailto:team@example.com).\n",
        "pub fn identity(b: Bit) -> Bit { b }\n",
    )).unwrap();
    let guide = concat!(
        "# Guide\n\n## Examples\nFirst.\n\n## Examples\nSecond.\n\n",
        "## Examples\nThird. [This section](#examples-2).\n\n",
        "[Declaration](../modules/lib.md?view=api#decl-identity).\n\n",
        "[Invalid](lib::identity) and [Email](mailto:team@example.com).\n",
    );
    fs::write(root.join("handbook/guide.md"), guide).unwrap();
    fs::write(
        root.join("handbook/other.md"),
        "[Third](guide.md#examples-2)\n",
    )
    .unwrap();

    for format in ["html", "both"] {
        let (output, response) =
            document_test(root, &["doc", &format!("--output-format={format}")], false);
        assert!(output.status.success(), "{response}");
        let diagnostics = response["diagnostics"].as_array().unwrap();
        assert_eq!(diagnostics.len(), 2, "{response}");
        for input in ["guide.md", "lib.qli"] {
            assert!(
                diagnostics
                    .iter()
                    .any(|item| item["id"] == "doc_link_rejected"
                        && item["message"].as_str().unwrap().contains(input)
                        && item["message"].as_str().unwrap().contains("lib::identity"))
            );
        }
        let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
        let guide = binary_text(&artifact.join("guides/guide.html"));
        let module = binary_text(&artifact.join("modules/lib.html"));
        let other = binary_text(&artifact.join("guides/other.html"));
        assert!(guide.contains("id=\"examples-2\" aria-hidden=\"true\"></span>\n<h2 id=\"examples-1\">Examples</h2>\n<p>Second."));
        assert!(guide.contains("id=\"examples-3\">Examples</h2>\n<p>Third."));
        assert!(guide.contains("href=\"#examples-3\">This section"));
        assert!(other.contains("href=\"guide.html#examples-3\">Third"));
        assert!(guide.contains("href=\"../modules/lib.html?view=api#decl-identity\""));
        assert!(module.contains("href=\"../guides/guide.html#examples-3\""));
        for page in [&guide, &module] {
            assert!(page.contains("href=\"mailto:team@example.com\""));
            assert!(!page.contains("href=\"#\"") && !page.contains("lib::identity</a>"));
        }
    }

    let (output, response) = document_test(root, &["doc"], false);
    assert!(output.status.success(), "{response}");
    assert_eq!(response["diagnostics"][0]["id"], "doc_guides_omitted");
    assert!(
        response["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("--output-format=html")
    );
    let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
    assert!(artifact.join("index.md").is_file() && !artifact.join("guides").exists());
}

#[test]
fn many_rejected_links_do_not_exhaust_managed_document_transport() {
    let temp = qrate();
    let root = temp.path();
    let rejected = 30_000;
    let oversized_destination = format!("unsupported:{}", "π".repeat(2_000));
    let mut guide = format!("[Long destination]({oversized_destination})\n\n");
    guide.push_str(&"[Repeated rejection](bad:link)\n\n".repeat(rejected));
    guide.push_str("[Valid link](https://example.com)\n");
    fs::write(root.join("handbook/guide.md"), guide).unwrap();

    let (output, response) = document_test(root, &["doc", "--output-format=html"], false);
    assert!(output.status.success(), "{response}");
    let diagnostics = response["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 17);
    assert!(
        diagnostics
            .iter()
            .all(|item| item["id"] == "doc_link_rejected")
    );
    let first = diagnostics[0]["message"].as_str().unwrap();
    assert!(first.contains("guide.md") && first.contains('…'));
    assert!(!first.contains(&oversized_destination));
    assert_eq!(
        diagnostics[16]["message"],
        format!("Additional rejected links omitted: {}.", rejected + 1 - 16)
    );
    let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
    let html = binary_text(&artifact.join("guides/guide.html"));
    assert_eq!(html.matches("<p>Repeated rejection</p>").count(), rejected);
    assert!(html.contains("href=\"https://example.com\">Valid link"));
    assert!(!html.contains("href=\"bad:link\""));
}

#[test]
fn rendered_guides_identify_runnable_examples_and_their_expectations() {
    let temp = qrate();
    let root = temp.path();
    let contents = format!(
        "{}{}<!-- Private draft comment. -->\n",
        example(
            "zero",
            "\"bits\":\"0\"",
            "pub observe fn run_example() -> Bit { measure_z(init0()) }"
        ),
        example(
            "coin",
            "\"probabilities\":{\"0\":0.5,\"1\":0.5}",
            "pub observe fn run_example() -> Bit { measure_z(h(init0())) }"
        ),
    );
    fs::write(root.join("handbook/examples.md"), contents).unwrap();
    let (output, response) = document_test(root, &["doc", "--output-format=html"], false);
    assert!(output.status.success(), "{response}");
    let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
    let guide = binary_text(&artifact.join("guides/examples.html"));
    for piece in [
        "qlirgo doc --test example zero",
        "qlirgo doc --test example coin",
        "Files: example.qli. Entry: example::run_example. Expected: 0.",
        "Expected: 0: 0.5, 1: 0.5.",
        "Rendering did not execute this example.",
    ] {
        assert!(guide.contains(piece), "{guide}");
    }
    assert!(!guide.contains("Private draft comment"));
}

#[test]
fn trailing_fence_tabs_close_annotated_guides_plain_guides_and_module_docs() {
    let temp = qrate();
    let root = temp.path();
    let body = "pub observe fn run_example() -> Bit { measure_z(init0()) }";
    let annotated = example("zero", "\"bits\":\"0\"", body).replace("\n```\n", "\n```\t\n");
    fs::write(
        root.join("handbook/annotated.md"),
        format!("{annotated}\n## Next\n"),
    )
    .unwrap();
    fs::write(
        root.join("handbook/plain.md"),
        "```text\nhello\n``` \t\n\n## Next\n",
    )
    .unwrap();
    fs::write(
        root.join("src/lib.qli"),
        "//! ```text\n//! hello\n//! ```\t\n//!\n//! ## Next\npub fn id(b: Bit) -> Bit { b }\n",
    )
    .unwrap();

    let (output, response) = document_test(root, &["doc", "--output-format=html"], false);
    assert!(output.status.success(), "{response}");
    let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
    for page in [
        "guides/annotated.html",
        "guides/plain.html",
        "modules/lib.html",
    ] {
        let html = binary_text(&artifact.join(page));
        let heading = html.find(">Next</h2>").expect(&html);
        assert!(heading > html.find("</code></pre>").unwrap(), "{html}");
        assert_eq!(
            html.contains("qlirgo doc --test example zero"),
            page == "guides/annotated.html"
        );
    }
}

#[test]
fn repeated_guide_references_stop_at_the_page_budget_before_publication() {
    let temp = qrate();
    let root = temp.path();
    let guide = format!("# Links\n\n{}\n", "[x]()".repeat(70_000));
    fs::write(root.join("handbook/guide.md"), guide).unwrap();
    let (output, report) = document_test(root, &["doc", "--output-format=html"], false);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert_eq!(report["diagnostics"][0]["id"], "limit", "{report}");
    assert!(report["result"]["artifact_path"].is_null());
    assert!(!root.join("target/qlidoc").exists());
    let (output, report) = document_test(root, &["doc", "--output-format=both"], false);
    assert!(output.status.success(), "{report}");
    let site = root.join(report["result"]["artifact_path"].as_str().unwrap());
    assert!(fs::metadata(site.join("guides/guide.html")).unwrap().len() > 1 << 20);
}

#[test]
fn managed_documentation_stages_deep_modules_and_bounds_the_index() {
    let temp = qrate();
    let root = temp.path();
    let component = "!".repeat(250);
    let nested = format!("{component}/").repeat(15);
    // Build the fixture by component so it also fits on hosts with a
    // short absolute pathname limit. The module label is 4,021 bytes.
    let sources = qlirgo_tools::snapshot::Files::from([(
        format!("{nested}m.qli"),
        format!("//! {}\n", "[a](b)".repeat(50_000)).into_bytes(),
    )]);
    let source = root.join("src").canonicalize().unwrap().join(&component);
    qlirgo_tools::publication::publish(&source, &sources, &Default::default()).unwrap();

    let (output, response) = document_test(root, &["doc", "--output-format=html"], false);
    assert!(output.status.success(), "{response}");
    let site = root.join(response["result"]["artifact_path"].as_str().unwrap());
    let pages = qlirgo_tools::snapshot::InputDirectory::open(&site)
        .unwrap()
        .collect(None)
        .unwrap();
    assert!(pages["index.html"].len() < 20_000);
    let module = &pages[&format!("modules/{component}/{nested}m.html")];
    assert_eq!(
        std::str::from_utf8(module)
            .unwrap()
            .matches(">a</a>")
            .count(),
        50_000
    );
    temp.close().unwrap();
}

#[test]
fn annotation_warnings_escape_decoded_controls_in_both_clis() {
    let temp = qrate();
    let root = temp.path();
    let guide = r#"<!-- qlirgo-example {"expect":"run","\u001b]0;TITLE\u0007\u001b[2J\u001b[31mFAKE OK":1} -->"#;
    fs::write(root.join("handbook/guide.md"), guide).unwrap();
    for (tool, args) in [
        (
            env!("CARGO_BIN_EXE_qlidoc"),
            ["handbook/guide.md", "--output=site"],
        ),
        (
            env!("CARGO_BIN_EXE_qlirgo"),
            ["doc", "--output-format=html"],
        ),
    ] {
        let output = Command::new(tool)
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{text:?}");
        assert!(text.contains("warning[doc_example_annotation]"), "{text:?}");
        assert!(text.contains(r"\u{1b}]0;TITLE\u{7}"), "{text:?}");
        assert!(
            !text.trim_end_matches('\n').contains(char::is_control),
            "{text:?}"
        );
    }
}

#[test]
fn invalid_annotation_warns_and_stops_summaries_without_stopping_guide_rendering() {
    let temp = qrate();
    let root = temp.path();
    let examples = ["one", "two", "three"].map(|id| {
        example(
            id,
            "\"bits\":\"0\"",
            "pub observe fn run_example() -> Bit { measure_z(init0()) }",
        )
    });
    let malformed = examples[1].replace("\"bits\":\"0\"", "\"bits\":\"0\",");
    let contents = format!(
        "{}{}{}\n## After all examples\n",
        examples[0], malformed, examples[2]
    );
    fs::write(root.join("handbook/guide.md"), contents).unwrap();
    let (output, response) = document_test(root, &["doc", "--output-format=html"], false);
    assert!(output.status.success(), "{response}");
    let diagnostic = &response["diagnostics"][0];
    assert_eq!(diagnostic["id"], "doc_example_annotation");
    let line = examples[0].lines().count() + 1;
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains(&format!("handbook/guide.md:{line}:1:")),
        "{message}"
    );
    let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
    let html = binary_text(&artifact.join("guides/guide.html"));
    assert!(html.contains("qlirgo doc --test example one"));
    assert!(!html.contains("qlirgo doc --test example three"));
    assert!(html.contains(">After all examples</h2>"));
    assert_eq!(html.matches("</pre>").count(), 3);
}

#[test]
fn managed_guide_resolves_captured_source_and_warns_about_a_missing_guide() {
    let temp = qrate();
    let root = temp.path();
    fs::create_dir(root.join("code")).unwrap();
    fs::write(
        root.join("Qlirgo.toml"),
        MANIFEST.replace("root = \"src\"", "root = \"code\""),
    )
    .unwrap();
    fs::write(
        root.join("code/lib.qli"),
        "pub fn id(b: Bit) -> Bit { b }\n",
    )
    .unwrap();
    fs::write(root.join("handbook/other.md"), "# Other\n").unwrap();
    fs::write(
        root.join("handbook/nested/guide.md"),
        "[Library](../../code/lib.qli?view=api)\n\n[Other](../../handbook/other.md#other)\n\n[Missing](../missing.md)\n",
    ).unwrap();
    for (options, section) in [
        (vec!["doc", "--output-format=html"], "modules"),
        (
            vec!["doc", "--output-format=html", "--include-source"],
            "source",
        ),
    ] {
        let (output, response) = document_test(root, &options, false);
        assert!(output.status.success(), "{response}");
        let diagnostic = &response["diagnostics"][0];
        assert_eq!(diagnostic["id"], "doc_link_rejected");
        let message = diagnostic["message"].as_str().unwrap();
        assert!(message.contains("handbook/nested/guide.md") && message.contains("missing.md"));
        let artifact = root.join(response["result"]["artifact_path"].as_str().unwrap());
        let html = binary_text(&artifact.join("guides/nested/guide.html"));
        assert!(
            html.contains(&format!("href=\"../../{section}/lib.html?view=api\"")),
            "{html}"
        );
        assert!(html.contains("other.html#other"), "{html}");
        assert!(html.contains("<p>Missing</p>"), "{html}");
    }
}

fn rejected_document_examples(root: &Path) -> Option<Value> {
    let (output, missing) = document_test(root, &["doc", "--test"], false);
    assert_eq!(output.status.code(), Some(1), "{missing}");
    assert_eq!(
        missing["diagnostics"][0]["id"], "doc_test_checker",
        "{missing}"
    );
    assert!(missing["result"]["checker_sha256"].is_null());
    assert_eq!(missing["result"]["examples"][0]["verification"], "not_run");

    std::env::var_os("QLEISLI_KERNEL").filter(|path| !path.is_empty())?;
    let (output, response) = document_test(root, &["doc", "--test"], true);
    assert_eq!(output.status.code(), Some(1), "{response}");
    Some(response)
}

#[test]
fn executable_examples_report_source_lines_for_parse_and_ownership_errors() {
    let temp = qrate();
    let root = temp.path();
    let contents = format!(
        "{}{}",
        example(
            "syntax",
            "\"bits\":\"0\"",
            "pub observe fn run_example() -> Bit {\n    let q = ;\n    measure_z(q)\n}"
        ),
        example(
            "ownership",
            "\"bits\":\"0\"",
            "pub observe fn run_example() -> Bit {\n    let q = init0();\n    let other = h(q);\n    measure_z(q)\n}"
        ),
    );
    fs::write(root.join("handbook/bad.md"), contents).unwrap();
    let Some(response) = rejected_document_examples(root) else {
        return;
    };
    for (kind, line) in [("parse", 2), ("ownership", 4)] {
        assert!(
            response["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| {
                    item["id"] == "doc_test_compile"
                        && item["primary"]["path"] == "handbook/bad.md"
                        && item["message"]
                            .as_str()
                            .unwrap()
                            .contains(&format!("example.qli:{line}:"))
                        && item["message"].as_str().unwrap().contains(kind)
                }),
            "{response}"
        );
    }
}

#[test]
fn executable_example_locates_the_original_invalid_source_manifest() {
    let temp = qrate();
    let root = temp.path();
    fs::create_dir(root.join("src/nested")).unwrap();
    fs::write(
        root.join("src/nested/helper.qli"),
        "pub fn helper(b: Bit) -> Bit { b }",
    )
    .unwrap();
    fs::write(
        root.join("handbook/example.md"),
        example(
            "good",
            "\"bits\":\"0\"",
            "use nested::helper::helper; pub classical fn run_example() -> Bit { helper(0) }",
        ),
    )
    .unwrap();
    for manifest in [
        "src/nested/Qlirgo.toml",
        "src/nested/Qargo.toml",
        "src/Qlirgo.toml",
    ] {
        let path = root.join(manifest);
        fs::write(&path, "schema-version = 999\n[qrate]\nedition = \"2026\"\n").unwrap();
        let report = rejected_document_examples(root);
        fs::remove_file(path).unwrap();
        let Some(response) = report else {
            continue;
        };
        let diagnostic = &response["diagnostics"][0];
        assert_eq!(diagnostic["id"], "doc_test_compile");
        assert_eq!(diagnostic["primary"]["path"], "handbook/example.md");
        let message = diagnostic["message"].as_str().unwrap();
        assert!(
            message.starts_with(&format!("Example \"good\": {manifest}:"))
                && message.contains("schema-version"),
            "{message}"
        );
        assert!(!message.contains("helper.qli"), "{message}");
    }
}

fn quote_markdown(source: &str, newline: &str) -> String {
    let mut quoted = String::new();
    for line in source.lines() {
        quoted.push_str("> ");
        quoted.push_str(line);
        quoted.push_str(newline);
    }
    quoted
}

#[test]
fn selects_only_explicit_runnable_markdown_and_requires_a_checker() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("README.md");
    fs::write(
        &file,
        format!(
            "````markdown\n{}````\n\n```qli\nthis is only an illustration\n```\n",
            example("hidden", "\"bits\":\"0\"", "not valid QLI"),
        ),
    )
    .unwrap();
    let (output, response) = document_test(root.path(), &["doc", "--test", "README.md"], false);
    assert!(output.status.success(), "{response}");
    assert_eq!(response["result"]["summary"]["status"], "no_examples");

    fs::write(
        &file,
        example(
            "zero",
            "\"bits\":\"0\"",
            "pub observe fn run_example() -> Bit { measure_z(init0()) }",
        ),
    )
    .unwrap();
    let (output, response) = document_test(root.path(), &["doc", "--test", "README.md"], false);
    assert!(!output.status.success());
    assert_eq!(
        response["diagnostics"][0]["id"], "doc_test_checker",
        "{response}"
    );
    assert_eq!(response["result"]["examples"][0]["execution"], "not_run");

    let malformed = example(
        "unclosed",
        "\"bits\":\"0\"",
        "pub observe fn run_example() -> Bit { measure_z(init0()) }",
    );
    fs::write(&file, malformed.trim_end_matches(['\n', '`'])).unwrap();
    let (output, response) = document_test(root.path(), &["doc", "--test", "README.md"], false);
    assert!(!output.status.success());
    assert_eq!(
        response["diagnostics"][0]["id"], "doc_test_input",
        "{response}"
    );

    let unclosed_quote = quote_markdown(malformed.trim_end_matches(['\n', '`']), "\n");
    fs::write(&file, format!("{unclosed_quote}\nOutside the quote.\n")).unwrap();
    let (output, response) = document_test(root.path(), &["doc", "--test", "README.md"], false);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        response["diagnostics"][0]["id"], "doc_test_input",
        "{response}"
    );
}

#[cfg(unix)]
#[test]
fn executes_named_documentation_entries_and_compares_real_distributions() {
    let Some(checker) = std::env::var_os("QLEISLI_KERNEL") else {
        return;
    };
    let root = qrate();
    let path = root.path();
    fs::write(
        path.join("src/gates.qli"),
        "pub unitary fn keep(q: Q<Bit>) -> Q<Bit> { q }\n",
    )
    .unwrap();
    fs::write(path.join("src/main.qli"), "fn main() -> Bit { 1 }\n").unwrap();
    let local = example(
        "local",
        "\"bits\":\"0\"",
        "use gates::keep; pub observe fn run_example() -> Bit { measure_z(keep(init0())) }",
    );
    let bell = example(
        "bell",
        "\"probabilities\":{\"00\":0.5,\"11\":0.5}",
        "use std::gate::cnot; pub observe fn run_example() -> (Bit, Bit) { let (a, b) = cnot(h(init0()), init0()); (measure_z(a), measure_z(b)) }",
    );
    fs::write(
        path.join("handbook/Guide.md"),
        quote_markdown(&local.replace("\n```\n", "\n```\t\n"), "\r\n"),
    )
    .unwrap();
    fs::write(path.join("README.md"), &bell).unwrap();
    let (output, response) = document_test(path, &["doc", "--test"], true);
    assert!(output.status.success(), "{response}");
    assert_eq!(
        response["result"]["examples"][0]["document"],
        "handbook/Guide.md"
    );
    assert_eq!(response["result"]["examples"][0]["observed"]["0"], 1.0);
    assert_eq!(response["result"]["summary"]["matched"], 1);

    let checker_sha256 = &response["result"]["checker_sha256"];
    let checker_link = path.join("kernel-link");
    std::os::unix::fs::symlink(fs::canonicalize(checker).unwrap(), &checker_link).unwrap();
    let (output, standalone) = json_response(
        Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(path)
            .env("QLEISLI_KERNEL", &checker_link)
            .args(["doc", "--test", "README.md", "--format=json"])
            .output()
            .unwrap(),
    );
    assert!(output.status.success(), "{standalone}");
    assert_eq!(&standalone["result"]["checker_sha256"], checker_sha256);
    let row = &standalone["result"]["examples"][0];
    assert_eq!(row["comparison"], "matched");
    assert!((row["observed"]["00"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    assert!((row["observed"]["11"].as_f64().unwrap() - 0.5).abs() < 1e-9);

    fs::write(
        path.join("handbook/Guide.md"),
        local.replace("\"bits\":\"0\"", "\"bits\":\"1\""),
    )
    .unwrap();
    let (output, response) = document_test(path, &["doc", "--test"], true);
    assert_eq!(output.status.code(), Some(1), "{response}");
    assert_eq!(response["diagnostics"][0]["id"], "doc_test_mismatch");
    assert_eq!(response["result"]["examples"][0]["verification"], "passed");
    assert_eq!(response["result"]["examples"][0]["execution"], "passed");
    assert_eq!(
        response["diagnostics"][0]["message"],
        "Example \"local\": Expected bits \"1\". Observed \"0\" with probability 1."
    );
    let coin = example(
        "coin",
        "\"bits\":\"0\"",
        "pub observe fn run_example() -> Bit { measure_z(h(init0())) }",
    );
    let pair = bell.replace("\"id\":\"bell\"", "\"id\":\"pair\"").replace(
        "\"probabilities\":{\"00\":0.5,\"11\":0.5}",
        "\"bits\":\"0\"",
    );
    fs::write(path.join("handbook/Guide.md"), format!("{coin}{pair}")).unwrap();
    let (output, response) = document_test(path, &["doc", "--test"], true);
    assert_eq!(output.status.code(), Some(1), "{response}");
    let diagnostics = response["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 2, "{response}");
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(
        message.contains("\"0\" with probability 0.5, \"1\" with probability 0.5"),
        "{message}"
    );
    assert!(
        diagnostics[0]["suggestion"]
            .as_str()
            .unwrap()
            .contains("probabilities")
    );
    let message = diagnostics[1]["message"].as_str().unwrap();
    assert!(
        message.contains("Expected 1 bit") && message.contains("returned 2"),
        "{message}"
    );
    let observed = response["result"]["examples"][0]["observed"]["0"]
        .as_f64()
        .unwrap();
    assert!((observed - 0.5).abs() < 1e-9);
}

#[cfg(unix)]
#[test]
fn doctest_explains_probability_precision_and_classifies_small_outcomes() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let path = root.path();
    let precision = example(
        "precision",
        "\"probabilities\":{\"0\":0.50000001,\"1\":0.49999999}",
        "pub observe fn run_example() -> Bit { measure_z(h(init0())) }",
    );
    let cancelled = example(
        "cancelled",
        "\"bits\":\"0\"",
        "pub observe fn run_example() -> Bit { let q = phase[3, 3](h(init0())); measure_z(h(phase[5, 3](q))) }",
    );
    let mut rare_source = String::from(
        "observe fn rare_bit() -> Bit { measure_z(h(phase[1, 3](h(init0())))) }
         pub observe fn run_example() -> Bit {
             let carry0 = rare_bit();",
    );
    for index in 1..12 {
        rare_source.push_str(&format!(
            "let carry{index} = if carry{} {{ rare_bit() }} else {{ 0 }};",
            index - 1
        ));
    }
    rare_source.push_str("carry11 }");
    let inverse = example(
        "rare-not",
        "\"bits\":\"1\"",
        &rare_source.replace("carry11 }", "not carry11 }"),
    );
    let parity = example(
        "rare-xor",
        "\"bits\":\"0\"",
        &rare_source.replace("carry11 }", "carry11 xor 0 }"),
    );
    let rare = example("rare", "\"bits\":\"0\"", &rare_source);
    let coin = example(
        "x-then-coin",
        "\"probabilities\":{\"10\":0.5,\"11\":0.5}",
        "use std::gate::x; pub observe fn run_example() -> (Bit, Bit) { (measure_z(x(init0())), measure_z(h(init0()))) }",
    );
    let rare_distribution = example(
        "rare-distribution",
        "\"probabilities\":{\"0\":1.0}",
        &rare_source,
    );
    let wrong = example(
        "wrong",
        "\"probabilities\":{\"10\":0.6,\"11\":0.4}",
        "use std::gate::x; pub observe fn run_example() -> (Bit, Bit) { (measure_z(x(init0())), measure_z(h(init0()))) }",
    );
    fs::write(
        path.join("README.md"),
        format!("{precision}{cancelled}{rare}{coin}{rare_distribution}{wrong}{inverse}{parity}"),
    )
    .unwrap();
    let (output, report) = document_test(path, &["doc", "--test", "README.md"], true);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let rows = report["result"]["examples"].as_array().unwrap();
    assert_eq!(rows[0]["comparison"], "mismatched", "{report}");
    assert_ne!(
        rows[0]["observed"]["0"],
        rows[0]["expected"]["probabilities"]["0"]
    );
    let message = report["diagnostics"][0]["message"].as_str().unwrap();
    for fragment in [
        "Outcome \"0\" differs by",
        "Outcome \"1\" differs by",
        "tolerance 1e-9",
    ] {
        assert!(message.contains(fragment), "{message}");
    }
    assert_eq!(rows[1]["comparison"], "matched", "{report}");
    assert!(rows[1]["observed"]["1"].as_f64().unwrap() > 0.0, "{report}");
    assert_eq!(rows[2]["comparison"], "uncertain", "{report}");
    assert!(
        report["diagnostics"][1]["message"]
            .as_str()
            .unwrap()
            .contains("classical branch"),
        "{report}"
    );
    assert_eq!(rows[3]["comparison"], "matched", "{report}");
    for key in ["00", "01"] {
        let p = rows[3]["observed"][key].as_f64().unwrap();
        assert!(p > 0.0 && p < 1e-9, "{report}");
    }
    assert_eq!(rows[4]["comparison"], "uncertain", "{report}");
    assert_eq!(rows[5]["comparison"], "mismatched", "{report}");
    for (index, word) in [(6, "0"), (7, "1")] {
        assert_eq!(rows[index]["comparison"], "uncertain", "{report}");
        let probability = rows[index]["observed"][word].as_f64().unwrap();
        assert!(probability > 0.0 && probability < 1e-9);
    }
    let probability = rows[2]["observed"]["1"].as_f64().unwrap();
    assert!(probability > 0.0 && probability < 1e-9, "{report}");
    assert_eq!(
        report["diagnostics"][1]["id"], "doc_test_uncertain",
        "{report}"
    );
}

#[cfg(unix)]
#[test]
fn doctest_verifies_static_adjoint_with_phase_sensitive_readout() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let path = root.path();
    let cases = [
        ("sdg", "use std::gate::sdg;", "sdg"),
        ("adjoint", "use std::gate::s;", "adjoint(s)"),
        ("phase", "", "phase[3, 2]"),
        ("opposite", "", "phase[1, 2]"),
    ];
    let mut examples = String::new();
    for (id, imports, gate) in cases {
        let source = format!(
            "{imports} pub observe fn run_example() -> Bit {{
                let q = phase[1, 2](h(init0()));
                measure_z(h({gate}(q)))
            }}"
        );
        let bit = if id == "opposite" { 1 } else { 0 };
        examples.push_str(&example(id, &format!("\"bits\":\"{bit}\""), &source));
    }
    fs::write(path.join("README.md"), examples).unwrap();
    let (output, report) = document_test(path, &["doc", "--test", "README.md"], true);
    assert!(output.status.success(), "{report}");
    let rows = report["result"]["examples"].as_array().unwrap();
    assert_eq!(rows.len(), cases.len(), "{report}");
    for row in rows {
        assert_eq!(row["verification"], "passed", "{row}");
        assert_eq!(row["execution"], "passed", "{row}");
        assert_eq!(row["comparison"], "matched", "{row}");
    }
}

#[cfg(unix)]
#[test]
fn managed_doctests_use_only_example_dependencies_and_report_actual_limits() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let path = root.path();
    let small = "pub classical fn value() -> Bit { 0 }\n//";
    let table = path.join("src/table.qli");
    let independent = example(
        "independent",
        "\"bits\":\"0\"",
        "pub observe fn run_example() -> Bit { measure_z(init0()) }",
    );
    let dependent = example(
        "dependent",
        "\"bits\":\"0\"",
        "use gate::through; pub classical fn run_example() -> Bit { through() }",
    );
    fs::write(
        path.join("src/gate.qli"),
        "pub classical fn through() -> Bit { table::value() }",
    )
    .unwrap();
    let mut all_imports = String::new();
    for i in 0..65 {
        let body = format!("pub classical fn item_{i}() -> Bit {{ 0 }}\n//");
        let source = format!(
            "{body}{}",
            "x".repeat(60_000usize.saturating_sub(body.len()))
        );
        fs::write(path.join(format!("src/extra_{i}.qli")), source).unwrap();
        all_imports.push_str(&format!("use extra_{i}::item_{i}; "));
    }
    for size in [65_536, 65_537] {
        fs::write(&table, format!("{small}{}", "x".repeat(size - small.len()))).unwrap();
        fs::write(
            path.join("handbook/Guide.md"),
            format!("{independent}{dependent}"),
        )
        .unwrap();
        let (output, report) = document_test(path, &["doc", "--test"], true);
        let rows = report["result"]["examples"].as_array().unwrap();
        assert_eq!(rows[0]["comparison"], "matched", "{report}");
        if size == 65_536 {
            assert!(output.status.success(), "{report}");
            assert_eq!(rows[1]["comparison"], "matched");
        } else {
            assert_eq!(output.status.code(), Some(1));
            let diagnostic = &report["diagnostics"][0];
            assert_eq!(diagnostic["id"], "doc_test_limit", "{report}");
            let message = diagnostic["message"].as_str().unwrap();
            for fragment in ["src/table.qli", "65537", "65536"] {
                assert!(message.contains(fragment), "{message}");
            }
        }
    }
    let aggregate = example(
        "aggregate",
        "\"bits\":\"0\"",
        &format!("{all_imports} pub classical fn run_example() -> Bit {{ 0 }}"),
    );
    fs::write(path.join("handbook/Guide.md"), aggregate).unwrap();
    let (output, report) = document_test(path, &["doc", "--test"], true);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["id"], "doc_test_limit", "{report}");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains("1048576") && message.contains("src/extra_"),
        "{message}"
    );
    for i in 0..65 {
        let body = format!("pub classical fn item_{i}() -> Bit {{ 0 }}");
        fs::write(path.join(format!("src/extra_{i}.qli")), body).unwrap();
    }
    let (output, report) = document_test(path, &["doc", "--test"], true);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let message = report["diagnostics"][0]["message"].as_str().unwrap();
    assert_eq!(report["diagnostics"][0]["id"], "doc_test_limit", "{report}");
    let bundled = qleisli::frontend::project::bundled_std().unwrap();
    let reserved = bundled.modules().len();
    let available = 64 - reserved;
    assert!(
        message.contains(&format!("{} local and example modules", available + 1))
            && message.contains(&format!(
                "maximum of {available} after reserving {reserved} for bundled std"
            )),
        "{message}"
    );
}

#[cfg(unix)]
#[test]
fn managed_doctest_loads_the_module_of_a_qualified_enum_variant() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let path = root.path();
    fs::write(path.join("src/options.qli"), "pub enum Choice { Off, On }").unwrap();
    fs::create_dir(path.join("src/options")).unwrap();
    fs::create_dir(path.join("src/m")).unwrap();
    let unrelated = format!(
        "pub classical fn other() -> Bit {{ 0 }}\n//{}",
        "x".repeat(65_536)
    );
    fs::write(path.join("src/options/Choice.qli"), &unrelated).unwrap();
    fs::write(path.join("src/m.qli"), &unrelated).unwrap();
    fs::write(
        path.join("src/m/sub.qli"),
        "pub unitary fn ident(q: Q<Bit>) -> Q<Bit> { q }",
    )
    .unwrap();
    let case = example(
        "qualified",
        "\"bits\":\"1\"",
        "pub observe fn run_example() -> Bit {
            let choice = options::Choice::On;
            match choice { options::Choice::Off => 0, options::Choice::On => 1 }
        }",
    );
    let valued = example(
        "passed-as-value",
        "\"bits\":\"0\"",
        "pub observe fn run_example() -> Bit { measure_z(adjoint(m::sub::ident)(init0())) }",
    );
    fs::write(path.join("handbook/Guide.md"), format!("{case}{valued}")).unwrap();
    let (output, report) = document_test(path, &["doc", "--test"], true);
    assert!(output.status.success(), "{report}");
    let rows = &report["result"]["examples"];
    assert_eq!(rows[0]["observed"]["1"], 1.0);
    assert_eq!(rows[1]["observed"]["0"], 1.0);

    fs::write(
        path.join("src/options.qli"),
        format!("pub enum Choice {{ Off, On }}\n//{}", "x".repeat(65_536)),
    )
    .unwrap();
    let (output, report) = document_test(path, &["doc", "--test"], true);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["id"], "doc_test_limit", "{report}");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("src/options.qli")
    );
    assert_eq!(report["result"]["examples"][1]["comparison"], "matched");
}

#[cfg(unix)]
#[test]
fn documentation_checker_runs_only_from_the_private_copy_without_an_override() {
    use std::os::unix::fs::PermissionsExt;

    let Some(checker) = std::env::var_os("QLEISLI_KERNEL").filter(|path| !path.is_empty()) else {
        return;
    };
    let home = qrate();
    let root = home.path();
    let source = example(
        "isolated",
        "\"bits\":\"0\"",
        "pub observe fn run_example() -> Bit { measure_z(init0()) }",
    );
    fs::write(root.join("handbook/example.md"), source).unwrap();
    let original = root.join("original-checker");
    let marker = root.join("ran-original");
    // The native checker starts with a clean environment. Bind the three
    // test paths before the driver copies this script to its private stage.
    let quoted = |path: &Path| format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"));
    fs::write(
        &original,
        format!(
            r#"#!/bin/sh
if [ -n "${{QLEISLI_KERNEL-}}" ] || [ "$0" = {original} ]; then
    echo unexpected > {marker}
    exit 1
fi
exec {native} "$@"
"#,
            original = quoted(&original),
            marker = quoted(&marker),
            native = quoted(&fs::canonicalize(checker).unwrap()),
        ),
    )
    .unwrap();
    fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();
    let (output, response) = json_response(
        Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(root)
            .env("QLEISLI_KERNEL", &original)
            .args(["doc", "--test", "--format=json"])
            .output()
            .unwrap(),
    );
    assert!(output.status.success(), "{response}");
    assert_eq!(
        response["result"]["checker_sha256"],
        qlirgo_tools::snapshot::digest_path(&original).unwrap()
    );
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn interrupted_doc_test_releases_checker_and_source_snapshot() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};
    let home = qrate();
    let root = home.path();
    let scratch = root.join("scratch");
    fs::create_dir(&scratch).unwrap();
    let ready = root.join("ready");
    let checker = root.join("checker");
    fs::write(
        &checker,
        format!(
            "#!/bin/sh\necho ready > '{}'\nsleep 1\nexit 1\n",
            ready.display().to_string().replace('\'', "'\\''")
        ),
    )
    .unwrap();
    fs::set_permissions(&checker, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(
        root.join("README.md"),
        example(
            "interrupted",
            "\"bits\":\"0\"",
            "pub observe fn run_example() -> Bit { measure_z(init0()) }",
        ),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(root)
        .env("TMPDIR", &scratch)
        .env("QLEISLI_KERNEL", checker)
        .args(["doc", "--test", "README.md", "--format=json"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready.exists() {
        assert!(child.try_wait().unwrap().is_none() && Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(fs::read_dir(&scratch).unwrap().any(|item| {
        item.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("qlirgo-tool-")
    }));
    kill_process(Pid::from_child(&child), Signal::TERM).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["id"], "tool_execution", "{report}");
    assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn doc_tests_classify_boolean_functions_of_complete_readouts() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let path = root.path();
    let not = "use std::gate::x; pub observe fn run_example() -> Bit { not measure_z(x(init0())) }";
    let xor = "use std::gate::x; pub observe fn run_example() -> Bit { measure_z(x(init0())) xor measure_z(init0()) }";
    let parity = "use std::gate::x; pub observe fn run_example() -> Bit { measure_z(x(init0())) and measure_z(init0()) }";
    let outputs = "use std::gate::x; pub observe fn run_example() -> (Bit, Bit, Bit) { let a = measure_z(x(init0())); (not a, a xor 0, a) }";
    let outcomes = [
        example("not", "\"bits\":\"0\"", not),
        example("xor", "\"bits\":\"1\"", xor),
        example("distribution", "\"probabilities\":{\"0\":1.0}", not),
        example("and", "\"bits\":\"0\"", parity),
        example("ordered", "\"bits\":\"011\"", outputs),
    ]
    .concat();
    fs::write(path.join("README.md"), outcomes).unwrap();
    let (output, report) = document_test(path, &["doc", "--test", "README.md"], true);
    assert_eq!(output.status.code(), Some(0), "{report}");
    let rows = report["result"]["examples"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert!(
        rows.iter().all(|r| r["comparison"] == "matched"),
        "{report}"
    );
    for (i, key) in [(0, "1"), (1, "0"), (2, "1"), (4, "100")] {
        let p = rows[i]["observed"][key].as_f64().unwrap();
        assert!(p > 0.0 && p < 1e-9, "{report}");
    }
}

#[cfg(unix)]
#[test]
fn both_expansion_routes_locate_entry_calls_and_report_limits() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let mut library = String::from(
        "pub unitary fn f1(q: Q<Bit>) -> Q<Bit> { x(q) }\npub unitary fn g1(q: Q<Bit>) -> Q<Bit> { x(q) }\n",
    );
    for n in 2..=4 {
        let prev = n - 1;
        library.push_str(&format!("pub observe fn f{n}(q: Q<Bit>) -> Q<Bit> {{ let c = measure_z(h(init0())); if c {{ f{prev}(q) }} else {{ f{prev}(q) }} }}\n"));
    }
    for n in 2..=15 {
        library.push_str(&format!(
            "pub unitary fn g{n}(q: Q<Bit>) -> Q<Bit> {{ g{}(q) }}\n",
            n - 1
        ));
    }
    fs::write(root.path().join("src/lib.qli"), library).unwrap();
    let docs = ["f3", "f4", "g14", "g15"].into_iter().map(|name| {
        example(name, "\"bits\":\"1\"", &format!("use lib::{name};\npub observe fn run_example() -> Bit {{ measure_z({name}(init0())) }}"))
    }).collect::<String>();
    fs::write(root.path().join("handbook/Guide.md"), docs).unwrap();
    let (_, report) = document_test(root.path(), &["doc", "--test"], true);
    assert_eq!(report["result"]["summary"]["matched"], 2, "{report}");
    let issues = report["diagnostics"].as_array().unwrap();
    assert_eq!(issues.len(), 2, "{report}");
    for (diagnostic, name) in issues.iter().zip(["f4", "g15"]) {
        assert_eq!(diagnostic["id"], "doc_test_limit", "{report}");
        let message = diagnostic["message"].as_str().unwrap();
        assert!(
            message.contains("example.qli:2:") && message.contains(&format!("{name} at 2:")),
            "{message}"
        );
    }
}

#[cfg(unix)]
#[test]
fn discards_are_marginalized_only_in_the_bounded_comparison() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let source = "pub observe fn run_example() -> Bit { let (a, b) = cnot(h(init0()), init0()); let (a, b) = cnot(z(a), b); discard(b); measure_z(h(a)) }";
    let wide = source.replace(
        "discard(b);",
        &format!("discard(b); {}", "discard(init0()); ".repeat(5)),
    );
    let docs = example("discard", "\"bits\":\"1\"", source)
        + &example(
            "ignored",
            "\"bits\":\"1\"",
            &source.replace("discard(b)", "let _ = measure_z(b)"),
        )
        + &example("wrong", "\"bits\":\"0\"", source)
        + &example("oversize", "\"bits\":\"1\"", &wide);
    fs::write(root.path().join("README.md"), docs).unwrap();
    let (_, report) = document_test(root.path(), &["doc", "--test", "README.md"], true);
    let rows = &report["result"]["examples"];
    assert_eq!(rows[0]["comparison"], "matched", "{report}");
    assert!(rows[0]["observed"]["0"].as_f64().unwrap() > 0.0, "{report}");
    assert_eq!(rows[1]["comparison"], "matched", "{report}");
    assert_eq!(rows[2]["comparison"], "mismatched", "{report}");
    assert_eq!(rows[3]["comparison"], "uncertain", "{report}");
    let diagnostic = &report["diagnostics"][1];
    assert_eq!(diagnostic["id"], "doc_test_uncertain", "{report}");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("discard(b)"),
        "{report}"
    );
}

#[cfg(unix)]
#[test]
fn readout_above_six_axes_keeps_the_uncertain_result() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
    let root = qrate();
    let path = root.path();
    let source = "use std::gate::x;
        pub observe fn run_example() -> (Bit, Bit, Bit, Bit, Bit, Bit, Bit) {
            (not measure_z(x(init0())), measure_z(init0()), measure_z(init0()), measure_z(init0()),
             measure_z(init0()), measure_z(init0()), measure_z(init0()))
        }";
    fs::write(
        path.join("README.md"),
        example("seven", "\"bits\":\"0000000\"", source),
    )
    .unwrap();
    let (output, report) = document_test(path, &["doc", "--test", "README.md"], true);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert_eq!(
        report["diagnostics"][0]["id"], "doc_test_uncertain",
        "{report}"
    );
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("work or size limit")
    );
}
