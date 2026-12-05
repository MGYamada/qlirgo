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
}
