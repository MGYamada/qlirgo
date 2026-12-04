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
    let output = command.output().unwrap();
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
        "# Reader's Guide\n\n## Try it\n\n[Jump](#try-it)\n\n<!-- qlirgo-example {\"expect\":\"run\"} -->\n\n<script>bad()</script>\n",
    ).unwrap();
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
    assert!(guide.contains("&lt;script&gt;"));
    assert!(!guide.contains("qlirgo-example"));
}

#[test]
fn managed_markdown_is_a_frozen_html_input_with_links() {
    let root = qrate();
    let path = root.path();
    fs::write(path.join("README.md"), "# Outside the declared root\n").unwrap();
    fs::write(
        path.join("handbook/Overview.md"),
        "# Overview\n\n[Details](nested/Next%20Steps.md?mode=guide#start)\n",
    )
    .unwrap();
    fs::write(
        path.join("handbook/nested/Next Steps.md"),
        "# Next Steps\n\n## Start\n",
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
    assert!(
        binary_text(&rendered.join("guides/Overview.html"))
            .contains("href=\"nested/Next%20Steps.html?mode=guide#start\"")
    );
    assert!(binary_text(&rendered.join("guides/nested/Next Steps.html")).contains("id=\"start\""));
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
}

#[test]
fn executes_named_documentation_entries_and_compares_real_distributions() {
    if std::env::var_os("QLEISLI_KERNEL").is_none() {
        return;
    }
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
    fs::write(path.join("handbook/Guide.md"), &local).unwrap();
    fs::write(path.join("README.md"), &bell).unwrap();
    let (output, response) = document_test(path, &["doc", "--test"], true);
    assert!(output.status.success(), "{response}");
    assert_eq!(
        response["result"]["examples"][0]["document"],
        "handbook/Guide.md"
    );
    assert_eq!(response["result"]["examples"][0]["observed"]["0"], 1.0);
    assert_eq!(response["result"]["summary"]["matched"], 1);

    let (output, response) = document_test(path, &["doc", "--test", "README.md"], true);
    assert!(output.status.success(), "{response}");
    let row = &response["result"]["examples"][0];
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
