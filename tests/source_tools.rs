use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use qlirgo_tools::qlirgo;
use qlirgo_tools::report::Report;
use qlirgo_tools::snapshot::{FrozenSources, digest_files, digest_path};
use serde_json::{Value, json};

const SOURCE: &str = "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";

fn qrate() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for directory in ["src", "tests", "docs"] {
        fs::create_dir(root.path().join(directory)).unwrap();
    }
    fs::write(root.path().join("Qlirgo.toml"), "schema-version=2\n[qrate]\nname=\"example\"\nversion=\"0.2.0\"\nedition = \"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n").unwrap();
    fs::write(root.path().join("src/module.qli"), SOURCE).unwrap();
    root
}

fn run(root: &Path, command: &str, extra: &[String]) -> Report {
    let tool = match command {
        "fmt" => format!("--qlifmt={}", env!("CARGO_BIN_EXE_qlifmt")),
        "doc" => format!("--qlidoc={}", env!("CARGO_BIN_EXE_qlidoc")),
        _ => String::new(),
    };
    let mut args = vec![
        OsString::from(command),
        OsString::from(format!(
            "--manifest-path={}",
            root.join("Qlirgo.toml").display()
        )),
    ];
    if !extra
        .iter()
        .any(|value| value.starts_with("--qlifmt=") || value.starts_with("--qlidoc="))
        && !tool.is_empty()
    {
        args.push(tool.into());
    }
    args.extend(extra.iter().map(OsString::from));
    qlirgo::run(&args)
}

fn result(report: &Report) -> &Value {
    report.envelope.result.as_ref().unwrap()
}

#[test]
fn formatter_config_option_requires_a_value_at_both_entry_points() {
    use std::process::Command;

    let root = qrate();
    for (tool, args) in [
        (
            env!("CARGO_BIN_EXE_qlifmt"),
            &["--config-option", "--check", "src/module.qli"][..],
        ),
        (
            env!("CARGO_BIN_EXE_qlirgo"),
            &["fmt", "--config-option", "--check"][..],
        ),
    ] {
        let output = Command::new(tool)
            .current_dir(root.path())
            .args(args)
            .arg("--format=json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            response["diagnostics"][0]["id"], "invalid_arguments",
            "{response}"
        );
        assert!(
            response["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains("--config-option")
        );
    }
    for (tool, base) in [
        (env!("CARGO_BIN_EXE_qlifmt"), &["src/module.qli"][..]),
        (env!("CARGO_BIN_EXE_qlirgo"), &["fmt"][..]),
    ] {
        for args in [
            &["--config-option=tab_spaces=4"][..],
            &["--config-option", "tab_spaces=4"][..],
        ] {
            let output = Command::new(tool)
                .current_dir(root.path())
                .args(base)
                .args(args)
                .arg("--format=json")
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn formatting_many_sources_works_with_a_low_descriptor_limit() {
    let root = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..280)
        .map(|index| root.path().join(format!("module{index:03}.qli")))
        .collect();
    for path in &paths {
        fs::write(path, SOURCE).unwrap();
    }
    let run = |tool, args: &[&str]| {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", "ulimit -n 256 && exec \"$@\"", "sh", tool])
            .args(args)
            .arg(root.path())
            .arg("--format=json")
            .output()
            .unwrap();
        assert!(
            output.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report = serde_json::from_slice::<Value>(&output.stdout).unwrap();
        (output.status.code(), report)
    };
    let (exit, checked) = run(env!("CARGO_BIN_EXE_qlirgo"), &["fmt", "--check"]);
    assert_eq!(exit, Some(1));
    assert_eq!(
        checked["diagnostics"][0]["id"], "formatting_required",
        "{checked}"
    );
    assert_eq!(
        checked["result"]["changed_files"].as_array().unwrap().len(),
        paths.len()
    );
    for path in &paths {
        assert_eq!(fs::read_to_string(path).unwrap(), SOURCE);
    }
    let (exit, written) = run(env!("CARGO_BIN_EXE_qlifmt"), &[]);
    assert_eq!(exit, Some(0), "{written}");
    assert_eq!(
        written["result"]["updated_files"],
        checked["result"]["changed_files"]
    );
    assert!(
        paths
            .iter()
            .all(|path| fs::read_to_string(path).unwrap() != SOURCE)
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), paths.len());
}

#[test]
fn formatting_check_and_apply_bind_original_inputs_and_preserve_checker_behavior() {
    let root = qrate();
    let before = run(root.path(), "check", &[]);
    let check = run(root.path(), "fmt", &["--check".into()]);
    assert_eq!(check.exit_code, 1, "{:?}", check.envelope);
    assert_eq!(check.envelope.diagnostics[0].id, "formatting_required");
    assert_eq!(
        fs::read_to_string(root.path().join("src/module.qli")).unwrap(),
        SOURCE
    );
    assert_eq!(result(&check)["input_id"], result(&before)["input_id"]);
    assert_eq!(result(&check)["updated_files"], json!([]));
    assert!(!result(&check)["diff"].as_str().unwrap().is_empty());
    let applied = run(root.path(), "fmt", &[]);
    assert_eq!(applied.exit_code, 0, "{:?}", applied.envelope);
    assert_eq!(result(&applied)["updated_files"], json!(["module.qli"]));
    assert_eq!(
        result(&applied)["qleisli_check"],
        json!({"status":"not_run","reason":"syntax_only"})
    );
    let after = run(root.path(), "check", &[]);
    assert_eq!(after.exit_code, 0);
    assert_eq!(result(&after)["qleisli_check"]["status"], "passed");
    assert_ne!(result(&after)["input_id"], result(&before)["input_id"]);
    assert_eq!(run(root.path(), "fmt", &["--check".into()]).exit_code, 0);
}

#[test]
fn distant_format_changes_are_visible_in_human_and_json_check_output() {
    let root = qrate();
    let file = root.path().join("src/module.qli");
    let mut source = String::new();
    for index in 0..2201 {
        use std::fmt::Write as _;
        let separator = if index == 0 || index == 2200 { "" } else { " " };
        writeln!(source, "fn f{index}(b:{separator}Bit) -> Bit {{\n    b\n}}").unwrap();
    }
    fs::write(&file, &source).unwrap();
    for (binary, args) in [
        (env!("CARGO_BIN_EXE_qlifmt"), vec![file.to_str().unwrap()]),
        (
            env!("CARGO_BIN_EXE_qlirgo"),
            vec!["fmt", concat!("--qlifmt=", env!("CARGO_BIN_EXE_qlifmt"))],
        ),
    ] {
        for json_mode in [false, true] {
            let mut command = std::process::Command::new(binary);
            command
                .current_dir(root.path())
                .args(&args)
                .args(["--style=standard", "--check"]);
            if json_mode {
                command.arg("--format=json");
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            let text = if json_mode {
                let report: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(report["diagnostics"][0]["id"], "formatting_required");
                assert_eq!(report["result"]["updated_files"], json!([]));
                report["result"]["diff"].as_str().unwrap().to_owned()
            } else {
                String::from_utf8(output.stdout).unwrap()
            };
            assert!(text.contains("--- a/module.qli"), "{text}");
            assert!(text.contains("+fn f0(b: Bit)"), "{text}");
            assert!(text.contains("+fn f2200(b: Bit)"), "{text}");
            assert!(!text.contains("fn f1000("), "{text}");
            assert!(!text.contains("diff truncated"), "{text}");
            assert_eq!(fs::read_to_string(&file).unwrap(), source);
        }
    }
}

#[test]
fn managed_format_selects_and_reports_the_same_explicit_style_as_the_engine() {
    let root = qrate();
    let file = root.path().join("src/module.qli");
    let source = "pub use std::gate::{z,x};";
    fs::write(&file, source).unwrap();
    let checked = run(
        root.path(),
        "fmt",
        &["--style".into(), "standard".into(), "--check".into()],
    );
    assert_eq!(checked.exit_code, 1, "{:?}", checked.envelope);
    assert_eq!(checked.envelope.diagnostics[0].id, "formatting_required");
    assert_eq!(result(&checked)["style"], "standard");
    assert_eq!(result(&checked)["updated_files"], json!([]));
    assert_eq!(fs::read_to_string(&file).unwrap(), source);

    let applied = run(root.path(), "fmt", &["--style=standard".into()]);
    assert_eq!(applied.exit_code, 0, "{:?}", applied.envelope);
    assert_eq!(result(&applied)["style"], "standard");
    assert_eq!(
        result(&applied)["formatted_source_id"],
        result(&checked)["formatted_source_id"]
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "pub use std::gate::{z, x};\n"
    );
    let default = run(root.path(), "fmt", &["--check".into()]);
    assert_eq!(default.exit_code, 0, "{:?}", default.envelope);
    assert!(result(&default).get("style").is_none());
    let legacy = run(
        root.path(),
        "fmt",
        &["--check".into(), "--style=legacy".into()],
    );
    assert_eq!(legacy.exit_code, 1, "{:?}", legacy.envelope);
    assert_eq!(result(&legacy)["style"], "legacy");
}

#[cfg(unix)]
#[test]
fn formatter_cannot_report_standard_style_for_a_legacy_candidate() {
    let root = qrate();
    let original = root.path().join("src/module.qli");
    let source = "pub use std::gate::{z,x};";
    fs::write(&original, source).unwrap();
    let sources = FrozenSources::capture(&root.path().join("src")).unwrap();
    let legacy = qlirgo_tools::qlifmt_engine::format_files_with_style(
        sources.files(),
        qlirgo_tools::qlifmt_engine::FormatStyle::Legacy,
    )
    .unwrap();
    let tools = tempfile::tempdir().unwrap();
    let candidate = tools.path().join("legacy.qli");
    let response_path = tools.path().join("response.json");
    fs::write(&candidate, &legacy["module.qli"]).unwrap();
    let tool = script(
        tools.path(),
        &format!(
            "/bin/cp {} \"$1/module.qli\"\n/bin/cat {}",
            quote(&candidate),
            quote(&response_path)
        ),
    );
    let mut result = response(&tool, &sources, "fmt");
    result["result"]["style"] = json!("standard");
    result["result"]["formatted_source_id"] = json!(digest_files("qleisli.source.v1", &legacy));
    result["result"]["changed_files"] = json!(["module.qli"]);
    result["result"]["updated_files"] = json!(["module.qli"]);
    fs::write(response_path, serde_json::to_vec(&result).unwrap()).unwrap();
    let report = run(
        root.path(),
        "fmt",
        &[
            format!("--qlifmt={}", tool.display()),
            "--style=standard".into(),
        ],
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(report.envelope.diagnostics[0].id, "invalid_tool_response");
    assert!(
        report.envelope.diagnostics[0]
            .message
            .contains("does not match the requested style")
    );
    assert_eq!(fs::read_to_string(original).unwrap(), source);
}

#[test]
fn syntax_errors_prevent_any_format_writes_or_doc_publication() {
    let root = qrate();
    fs::write(
        root.path().join("src/zbroken.qli"),
        "pub unitary fn broken(",
    )
    .unwrap();
    for command in ["fmt", "doc"] {
        let report = run(root.path(), command, &[]);
        assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
        let diagnostic = &report.envelope.diagnostics[0];
        assert_eq!(diagnostic.category, "compiler");
        assert_eq!(diagnostic.primary.as_ref().unwrap().path, "src/zbroken.qli");
        assert_eq!(result(&report)["qleisli_check"]["status"], "not_run");
    }
    assert_eq!(
        fs::read_to_string(root.path().join("src/module.qli")).unwrap(),
        SOURCE
    );
    assert!(!root.path().join("target/qlidoc").exists());
}

#[test]
fn documentation_is_syntax_only_private_opt_in_and_conflicts_are_preserved() {
    let root = qrate();
    fs::write(root.path().join("src/module.qli"), "//! Module prose.\n/// Public prose.\npub unitary fn visible(q:Q<Bit>)->Q<Bit>{missing}\n/// Private prose.\nunitary fn hidden(q:Q<Bit>)->Q<Bit>{q}\n").unwrap();
    fs::write(root.path().join("docs/README.md"), "Handwritten guide").unwrap();
    assert_eq!(run(root.path(), "check", &[]).exit_code, 1);
    let report = run(root.path(), "doc", &[]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let output = root
        .path()
        .join(result(&report)["artifact_path"].as_str().unwrap());
    let markdown = fs::read_to_string(output.join("modules/module.md")).unwrap();
    assert!(markdown.contains("visible") && markdown.contains("Public prose."));
    assert!(!markdown.contains("hidden") && !markdown.contains("Private prose."));
    assert_eq!(run(root.path(), "doc", &[]).envelope, report.envelope);
    let private = run(root.path(), "doc", &["--document-private-items".into()]);
    assert_eq!(private.exit_code, 0);
    let all = root
        .path()
        .join(result(&private)["artifact_path"].as_str().unwrap());
    assert_ne!(all, output);
    assert!(
        fs::read_to_string(all.join("modules/module.md"))
            .unwrap()
            .contains("hidden")
    );
    fs::write(output.join("index.md"), "Conflicting user content").unwrap();
    let conflict = run(root.path(), "doc", &[]);
    assert_eq!(conflict.exit_code, 1);
    assert_eq!(conflict.envelope.diagnostics[0].id, "artifact_mismatch");
    assert!(result(&conflict)["artifact_path"].is_null());
    assert_eq!(
        fs::read_to_string(output.join("index.md")).unwrap(),
        "Conflicting user content"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("docs/README.md")).unwrap(),
        "Handwritten guide"
    );
}

#[test]
fn managed_documentation_validates_and_publishes_the_selected_formats() {
    let root = qrate();
    let markdown = run(root.path(), "doc", &[]);
    assert_eq!(markdown.exit_code, 0, "{:?}", markdown.envelope);
    assert!(result(&markdown).get("output_format").is_none());
    let input_id = &result(&markdown)["input_id"];
    for (format, has_markdown) in [("html", false), ("both", true)] {
        let args = ["--output-format".into(), format.into()];
        let report = run(root.path(), "doc", &args);
        assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
        assert_eq!(result(&report)["output_format"], format);
        assert_eq!(&result(&report)["input_id"], input_id);
        let path = result(&report)["artifact_path"].as_str().unwrap();
        assert!(path.ends_with(&format!("/public-{format}")));
        let output = root.path().join(path);
        assert!(output.join("index.html").is_file());
        assert!(output.join("modules/module.html").is_file());
        assert_eq!(output.join("index.md").is_file(), has_markdown);
        assert_eq!(run(root.path(), "doc", &args).envelope, report.envelope);
        fs::write(output.join("assets/qlidoc.css"), "conflicting stylesheet").unwrap();
        let conflict = run(root.path(), "doc", &args);
        assert_eq!(conflict.envelope.diagnostics[0].id, "artifact_mismatch");
        assert!(result(&conflict)["artifact_path"].is_null());
        assert_eq!(
            fs::read_to_string(output.join("assets/qlidoc.css")).unwrap(),
            "conflicting stylesheet"
        );
    }
}

#[test]
fn managed_doc_publishes_equations_from_guides_with_unchanged_source_listings() {
    let root = qrate();
    fs::write(
        root.path().join("src/module.qli"),
        format!("// $raw$\n{SOURCE}"),
    )
    .unwrap();
    fs::write(
        root.path().join("docs/intro.md"),
        r#"# Axis $x$

[Jump](#axis-x)

```math
\begin{pmatrix}1&0\\0&1\end{pmatrix}
```
"#,
    )
    .unwrap();
    let args = ["--output-format=html".into(), "--include-source".into()];
    let report = run(root.path(), "doc", &args);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    let site = root
        .path()
        .join(result(&report)["artifact_path"].as_str().unwrap());
    let guide = fs::read_to_string(site.join("guides/intro.html")).unwrap();
    assert!(guide.contains(r#"id="axis-x""#));
    assert!(guide.contains("href=\"#axis-x\""));
    assert!(guide.contains(r#"class="math math-display""#));
    assert!(guide.contains(r"1&amp;0\\0&amp;1"));
    let source = fs::read_to_string(site.join("source/module.html")).unwrap();
    assert!(source.contains("$raw$") && !source.contains("math-inline"));
    assert!(
        fs::read_to_string(site.join("assets/qlidoc.js"))
            .unwrap()
            .contains("katex.render(")
    );
    assert_eq!(run(root.path(), "doc", &args).envelope, report.envelope);
}

#[test]
fn managed_html_binds_the_qrate_name_and_lists_only_indexed_languages() {
    let root = qrate();
    let generate = |format: &str| {
        let report = run(root.path(), "doc", &[format!("--output-format={format}")]);
        assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
        let result = result(&report);
        let output = root.path().join(result["artifact_path"].as_str().unwrap());
        (result.clone(), output)
    };
    let (first, output) = generate("both");
    let markdown = fs::read(output.join("index.md")).unwrap();
    let index = fs::read_to_string(output.join("index.html")).unwrap();
    let module = fs::read_to_string(output.join("modules/module.html")).unwrap();
    let search = fs::read_to_string(output.join("search.html")).unwrap();
    assert!(index.contains("<h1>example documentation</h1>"));
    assert!(module.contains(" · example</title>"));
    assert!(search.contains(r#"<option value="qli">QLI</option>"#));
    for language in ["qlt", "lean"] {
        assert!(!search.contains(&format!(r#"<option value="{language}">"#)));
    }

    let manifest = root.path().join("Qlirgo.toml");
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replace("name=\"example\"", "name=\"renamed\"");
    fs::write(manifest, text).unwrap();
    let (second, output) = generate("both");
    assert_eq!(first["source_id"], second["source_id"]);
    assert_ne!(
        first["documentation_input_id"],
        second["documentation_input_id"]
    );
    assert_eq!(fs::read(output.join("index.md")).unwrap(), markdown);
    assert!(
        fs::read_to_string(output.join("index.html"))
            .unwrap()
            .contains("<h1>renamed documentation</h1>")
    );
}

#[test]
fn managed_rendering_keeps_link_heavy_summaries_small_in_both_formats() {
    let root = qrate();
    let nested = vec!["!".repeat(200); 4].join("/");
    let directory = root.path().join("src").join(&nested);
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("m.qli"),
        format!("//! {}\n", "[a]()".repeat(20_000)),
    )
    .unwrap();
    let report = run(root.path(), "doc", &["--output-format=both".into()]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    let output = root
        .path()
        .join(result(&report)["artifact_path"].as_str().unwrap());
    // The published paths can exceed macOS PATH_MAX when joined to the
    // absolute temporary root. Read by directory descriptor as the CLI does.
    let pages = qlirgo_tools::snapshot::InputDirectory::open(&output)
        .unwrap()
        .collect(None)
        .unwrap();
    assert!(pages["index.html"].len() < 20_000);
    assert!(pages.contains_key(&format!("modules/{nested}/m.md")));
    assert!(pages.contains_key(&format!("modules/{nested}/m.html")));
}

#[test]
fn managed_documentation_publishes_both_formats_for_a_large_qrate() {
    let root = qrate();
    let nested = ["a", "b", "c", "d"]
        .map(|component| component.repeat(180))
        .join("/");
    let directory = root.path().join("src").join(&nested);
    fs::create_dir_all(&directory).unwrap();
    for index in 0..2_650 {
        fs::write(
            directory.join(format!("module{index:04}.qli")),
            "//! Module documentation.\n",
        )
        .unwrap();
    }

    let report = run(root.path(), "doc", &["--output-format=both".into()]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    let result = result(&report);
    assert_eq!(result["source_count"], 2_651);
    assert_eq!(result["output_format"], "both");
    let files = result["files"].as_array().unwrap();
    assert_eq!(files.len(), 2 * 2_651 + 5);
    assert!(serde_json::to_vec(files).unwrap().len() > 4 * 1024 * 1024);
    let output = root.path().join(result["artifact_path"].as_str().unwrap());
    for extension in ["md", "html"] {
        assert!(output.join(format!("index.{extension}")).is_file());
        let label = format!("modules/{nested}/module2649.{extension}");
        let published = files.iter().find(|file| file["path"] == label).unwrap();
        assert_eq!(
            digest_path(&output.join(label)).unwrap(),
            published["sha256"]
        );
    }
}

#[test]
fn failed_document_output_creation_has_no_artifact_path() {
    let root = qrate();
    // An ordinary file cannot serve as the publication parent.
    fs::write(root.path().join("target"), "Keep this file").unwrap();
    let failed = run(root.path(), "doc", &[]);
    assert_eq!(failed.exit_code, 1, "{:?}", failed.envelope);
    assert_eq!(failed.envelope.diagnostics[0].id, "doc_output");
    assert!(result(&failed)["artifact_path"].is_null());
    assert_eq!(
        fs::read_to_string(root.path().join("target")).unwrap(),
        "Keep this file"
    );
}

#[test]
fn source_tool_options_are_closed_and_command_specific() {
    for args in [
        vec!["check", "--check"],
        vec!["lint", "--qlifmt=x"],
        vec!["fmt", "--qlidoc=x"],
        vec!["doc", "--check"],
        vec!["doc", "--output-format"],
        vec!["doc", "--output-format=md"],
        vec!["doc", "--output-format=html", "--output-format=both"],
        vec!["fmt", "--output-format=html"],
        vec!["fmt", "--document-private-items"],
        vec![
            "doc",
            "--document-private-items",
            "--document-private-items",
        ],
        vec!["fmt", "--check", "--check"],
        vec!["doc", "src"],
        vec!["fmt", "--qlifmt="],
        vec!["doc", "--qlidoc="],
    ] {
        let report = qlirgo::run(&args.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(report.exit_code, 2, "{args:?}: {:?}", report.envelope);
    }
    let root = qrate();
    for (command, flag) in [("fmt", "qlifmt"), ("doc", "qlidoc")] {
        let report = run(
            root.path(),
            command,
            &[format!("--{flag}=/missing/source-tool")],
        );
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.envelope.diagnostics[0].id, "tool_missing");
    }
}

#[cfg(unix)]
fn quote(path: &Path) -> String {
    format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"))
}

#[cfg(unix)]
fn script(root: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join("selected-tool");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
fn response(tool: &Path, sources: &FrozenSources, command: &str) -> Value {
    let name = if command == "fmt" { "qlifmt" } else { "qlidoc" };
    let mut result = json!({"source_count":sources.count(), "source_id":sources.source_id(),
        "qleisli_check":{"status":"not_run","reason":"syntax_only"},
        "tool":{"name":name,"version":qlirgo_tools::VERSION,"executable_sha256":digest_path(tool).unwrap(),"qleisli_version":qlirgo_tools::QLEISLI_VERSION,"profile":"finite-v0"}});
    if command == "fmt" {
        result["formatted_source_id"] = json!(sources.source_id());
        result["changed_files"] = json!([]);
        result["updated_files"] = json!([]);
        result["check"] = json!(false);
        result["diff"] = json!("");
    } else {
        result["document_private_items"] = json!(false);
        result["artifact_path"] = json!("/forged/output");
        result["files"] = json!([]);
    }
    json!({"format":format!("{name}.result"),"version":1,"command":command,"outcome":"ok","diagnostics":[],"result":result})
}

#[cfg(unix)]
#[test]
fn closed_child_responses_reject_versions_binding_fields_and_duplicate_keys() {
    let root = qrate();
    let sources = FrozenSources::capture(&root.path().join("src")).unwrap();
    let tools = tempfile::tempdir().unwrap();
    let response_path = tools.path().join("response.json");
    let tool = script(tools.path(), &format!("/bin/cat {}", quote(&response_path)));
    for command in ["fmt", "doc"] {
        let valid = response(&tool, &sources, command);
        let mut variants = Vec::new();
        for (pointer, value) in [
            ("/version", json!(2)),
            ("/result/source_id", json!("sha256:wrong")),
            ("/result/tool/version", json!("0.1.0")),
            ("/result/tool/qleisli_version", json!("0.3.0-beta")),
            ("/result/tool/executable_sha256", json!("sha256:wrong")),
            ("/result/qleisli_check/status", json!("passed")),
            ("/result/tool/profile", json!("unsupported")),
            ("/outcome", json!("error")),
        ] {
            let mut bad = valid.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            variants.push(serde_json::to_vec(&bad).unwrap());
        }
        let mut bad = valid.clone();
        bad["extra"] = json!(true);
        variants.push(serde_json::to_vec(&bad).unwrap());
        let mut bad = valid.clone();
        bad["result"]["extra"] = json!(true);
        variants.push(serde_json::to_vec(&bad).unwrap());
        let mut bad = valid.clone();
        bad["result"]["tool"]["extra"] = json!(true);
        variants.push(serde_json::to_vec(&bad).unwrap());
        variants.push(
            serde_json::to_string(&valid)
                .unwrap()
                .replace("\"version\":1", "\"version\":1,\"version\":1")
                .into_bytes(),
        );
        for bytes in variants {
            fs::write(&response_path, bytes).unwrap();
            let flag = if command == "fmt" { "qlifmt" } else { "qlidoc" };
            let report = run(
                root.path(),
                command,
                &[format!("--{flag}={}", tool.display())],
            );
            assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
            assert_eq!(report.envelope.diagnostics[0].id, "invalid_tool_response");
        }
    }
    assert_eq!(
        fs::read_to_string(root.path().join("src/module.qli")).unwrap(),
        SOURCE
    );
}

#[cfg(unix)]
#[test]
fn formatter_cannot_change_tokens_or_add_files_to_the_user_root() {
    let root = qrate();
    let sources = FrozenSources::capture(&root.path().join("src")).unwrap();
    let tools = tempfile::tempdir().unwrap();
    let response_path = tools.path().join("response.json");
    for body in [
        "printf 'pub unitary fn changed(q:Q<Bit>)->Q<Bit>{q}' > \"$1/module.qli\"",
        "printf injected > \"$1/extra.txt\"",
    ] {
        let tool = script(
            tools.path(),
            &format!("{body}\n/bin/cat {}", quote(&response_path)),
        );
        fs::write(
            &response_path,
            serde_json::to_vec(&response(&tool, &sources, "fmt")).unwrap(),
        )
        .unwrap();
        let report = run(
            root.path(),
            "fmt",
            &[format!("--qlifmt={}", tool.display())],
        );
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.envelope.diagnostics[0].id, "invalid_tool_response");
        assert_eq!(
            fs::read_to_string(root.path().join("src/module.qli")).unwrap(),
            SOURCE
        );
        assert!(!root.path().join("src/extra.txt").exists());
    }
}

#[cfg(unix)]
#[test]
fn concurrent_source_changes_are_preserved_instead_of_overwritten() {
    let root = qrate();
    let sources = FrozenSources::capture(&root.path().join("src")).unwrap();
    let formatted = qlirgo_tools::qlifmt_engine::format_files(sources.files()).unwrap();
    let tools = tempfile::tempdir().unwrap();
    let candidate = tools.path().join("candidate.qli");
    let response_path = tools.path().join("response.json");
    fs::write(&candidate, &formatted["module.qli"]).unwrap();
    let user_file = root.path().join("src/module.qli");
    let tool = script(
        tools.path(),
        &format!(
            "/bin/cp {} \"$1/module.qli\"\nprintf 'concurrent edit' > {}\n/bin/cat {}",
            quote(&candidate),
            quote(&user_file),
            quote(&response_path)
        ),
    );
    let mut valid = response(&tool, &sources, "fmt");
    valid["result"]["formatted_source_id"] = json!(digest_files("qleisli.source.v1", &formatted));
    valid["result"]["changed_files"] = json!(["module.qli"]);
    valid["result"]["updated_files"] = json!(["module.qli"]);
    fs::write(&response_path, serde_json::to_vec(&valid).unwrap()).unwrap();
    let report = run(
        root.path(),
        "fmt",
        &[format!("--qlifmt={}", tool.display())],
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(report.envelope.diagnostics[0].id, "input_changed");
    assert_eq!(result(&report)["updated_files"], json!([]));
    assert_eq!(fs::read_to_string(user_file).unwrap(), "concurrent edit");
}

#[cfg(unix)]
#[test]
fn document_success_without_the_requested_artifacts_is_rejected() {
    let root = qrate();
    let tools = tempfile::tempdir().unwrap();
    let response_path = tools.path().join("response.json");
    let tool = script(tools.path(), &format!("/bin/cat {}", quote(&response_path)));
    let sources = FrozenSources::capture(&root.path().join("src")).unwrap();
    fs::write(
        &response_path,
        serde_json::to_vec(&response(&tool, &sources, "doc")).unwrap(),
    )
    .unwrap();
    let report = run(
        root.path(),
        "doc",
        &[format!("--qlidoc={}", tool.display())],
    );
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.envelope.diagnostics[0].id, "invalid_tool_response");
    assert!(!root.path().join("target/qlidoc").exists());
}

#[cfg(unix)]
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let destination = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &destination);
        } else {
            fs::copy(entry.path(), destination).unwrap();
        }
    }
}

#[cfg(unix)]
#[test]
fn captured_source_root_and_ancestors_cannot_be_replaced_before_format_effects() {
    for replaced in [
        "standalone-root",
        "standalone-parent",
        "qrate",
        "source",
        "source-parent",
    ] {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("qrate");
        let fixture = qrate();
        copy_tree(fixture.path(), &root);
        fs::create_dir(root.join("inputs")).unwrap();
        fs::rename(root.join("src"), root.join("inputs/src")).unwrap();
        let manifest = fs::read_to_string(root.join("Qlirgo.toml"))
            .unwrap()
            .replace("root=\"src\"", "root=\"inputs/src\"");
        fs::write(root.join("Qlirgo.toml"), manifest).unwrap();
        let sources_path = root.join("inputs/src");
        let sources = FrozenSources::capture(&sources_path).unwrap();
        let formatted = qlirgo_tools::qlifmt_engine::format_files(sources.files()).unwrap();
        let replace = match replaced {
            "qrate" => root.clone(),
            "source-parent" | "standalone-parent" => root.join("inputs"),
            _ => sources_path.clone(),
        };
        let replacement = home.path().join("replacement");
        let old = home.path().join("old");
        copy_tree(&replace, &replacement);
        let tools = tempfile::tempdir().unwrap();
        let candidate = tools.path().join("candidate.qli");
        fs::write(&candidate, &formatted["module.qli"]).unwrap();
        let response_path = tools.path().join("response.json");
        let tool = script(
            tools.path(),
            &format!(
                "/bin/mv {} {} || exit 9\n/bin/mv {} {} || exit 9\n/bin/cp {} \"$1/module.qli\" || exit 9\n/bin/cat {}",
                quote(&replace),
                quote(&old),
                quote(&replacement),
                quote(&replace),
                quote(&candidate),
                quote(&response_path)
            ),
        );
        let mut report = response(&tool, &sources, "fmt");
        report["result"]["formatted_source_id"] =
            json!(digest_files("qleisli.source.v1", &formatted));
        report["result"]["changed_files"] = json!(["module.qli"]);
        report["result"]["updated_files"] = json!(["module.qli"]);
        fs::write(response_path, serde_json::to_vec(&report).unwrap()).unwrap();
        let failed = if replaced.starts_with("standalone") {
            qlirgo::run(&[
                "fmt".into(),
                sources_path.as_os_str().to_owned(),
                format!("--qlifmt={}", tool.display()).into(),
            ])
        } else {
            run(&root, "fmt", &[format!("--qlifmt={}", tool.display())])
        };
        assert_eq!(failed.exit_code, 1, "{replaced}: {:?}", failed.envelope);
        assert_eq!(
            failed.envelope.diagnostics[0].id, "input",
            "{replaced}: {:?}",
            failed.envelope
        );
        let suffix = sources_path.strip_prefix(&replace).unwrap();
        for source_root in [&sources_path, &old.join(suffix)] {
            assert_eq!(
                fs::read(source_root.join("module.qli")).unwrap(),
                SOURCE.as_bytes()
            );
            assert_eq!(fs::read_dir(source_root).unwrap().count(), 1);
        }
    }
}

#[cfg(unix)]
#[test]
fn replaced_qrate_cannot_receive_validated_document_artifacts() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("qrate");
    let fixture = qrate();
    copy_tree(fixture.path(), &root);
    let replacement = home.path().join("replacement");
    copy_tree(&root, &replacement);
    let old = home.path().join("old");
    let sources = FrozenSources::capture(&root.join("src")).unwrap();
    let rendered = qlirgo_tools::qlidoc_engine::render_files(sources.files(), false).unwrap();
    let tools = tempfile::tempdir().unwrap();
    let candidate = tools.path().join("candidate");
    qlirgo_tools::qlidoc_engine::publish(
        &fs::canonicalize(tools.path()).unwrap().join("candidate"),
        &rendered,
    )
    .unwrap();
    let response_path = tools.path().join("response.json");
    let tool = script(
        tools.path(),
        &format!(
            "/bin/mv {} {} || exit 9\n/bin/mv {} {} || exit 9\noutput=${{3#--output=}}\n/bin/cp -R {} \"$output\" || exit 9\n/usr/bin/sed \"s|__OUTPUT__|$output|g\" {}",
            quote(&root),
            quote(&old),
            quote(&replacement),
            quote(&root),
            quote(&candidate),
            quote(&response_path)
        ),
    );
    let mut report = response(&tool, &sources, "doc");
    report["result"]["artifact_path"] = json!("__OUTPUT__");
    report["result"]["files"] = json!(
        rendered
            .keys()
            .map(|path| json!({"path":path,"sha256":digest_path(&candidate.join(path)).unwrap()}))
            .collect::<Vec<_>>()
    );
    fs::write(response_path, serde_json::to_vec(&report).unwrap()).unwrap();
    let failed = run(&root, "doc", &[format!("--qlidoc={}", tool.display())]);
    assert_eq!(failed.exit_code, 1, "{:?}", failed.envelope);
    assert_eq!(failed.envelope.diagnostics[0].id, "doc_output");
    assert!(result(&failed)["artifact_path"].is_null());
    assert!(!root.join("target").exists());
    assert!(!old.join("target").exists());
}

#[test]
fn managed_formatter_human_output_can_list_only_changed_paths() {
    let qrate = qrate();
    let source = qrate.path().join("src/module.qli");
    fs::write(
        qrate.path().join("src/qlifmt.toml"),
        "print_misformatted_file_names=true\n",
    )
    .unwrap();
    let format = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(qrate.path())
            .arg("fmt")
            .args(args)
            .output()
            .unwrap()
    };
    let check = format(&["--check"]);
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(check.stdout, b"module.qli\n");
    assert!(String::from_utf8_lossy(&check.stderr).contains("formatting_required"));
    assert_eq!(fs::read_to_string(&source).unwrap(), SOURCE);

    let write = format(&[]);
    assert!(write.status.success(), "{:?}", write);
    assert_eq!(write.stdout, b"module.qli\n");
    assert_ne!(fs::read_to_string(&source).unwrap(), SOURCE);
}

#[test]
fn managed_formatter_validates_discovered_configuration_and_backup_bytes() {
    let root = qrate();
    let path = root.path().join("src/module.qli");
    let source = "/// Public.\npub use std::gate::{z,x};\nfn f(b:Bit)->Bit{((b))}";
    fs::write(&path, source).unwrap();
    fs::write(
        root.path().join("src/qlifmt.toml"),
        "style='legacy'\nreorder_imports=true\n",
    )
    .unwrap();
    fs::write(root.path().join("qlifmt.toml"), "invalid root config").unwrap();
    let opts = [
        "--style=standard".to_owned(),
        "--config-option=remove_nested_parens=true".to_owned(),
    ];
    let checked = run(
        root.path(),
        "fmt",
        &[opts[0].clone(), opts[1].clone(), "--check".into()],
    );
    assert_eq!(checked.exit_code, 1, "{:?}", checked.envelope);
    assert_eq!(
        checked
            .envelope
            .diagnostics
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["format_transform_skipped", "formatting_required"]
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    let config = &result(&checked)["format_config"];
    assert_eq!(config["origins"]["reorder_imports"], "file");
    assert_eq!(config["origins"]["style"], "command_line");
    let applied = run(
        root.path(),
        "fmt",
        &[opts[0].clone(), opts[1].clone(), "--backup".into()],
    );
    assert_eq!(applied.exit_code, 0, "{:?}", applied.envelope);
    assert_eq!(result(&applied)["format_config"], *config);
    assert_eq!(
        result(&applied)["formatted_source_id"],
        result(&checked)["formatted_source_id"]
    );
    assert_eq!(result(&applied)["updated_files"], json!(["module.qli"]));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "/// Public.\npub use std::gate::{z, x};\nfn f(b: Bit) -> Bit {\n    (b)\n}\n"
    );
    assert_eq!(
        fs::read_to_string(path.with_extension("qli.bk")).unwrap(),
        source
    );
}

#[test]
fn managed_html_binds_explicit_proof_bytes_and_keeps_qlt_root_roles_distinct() {
    let root = qrate();
    fs::create_dir(root.path().join("proofs")).unwrap();
    fs::write(
        root.path().join("src/direct.qlt"),
        "#[test]\nfn indexed() {}\n",
    )
    .unwrap();
    fs::write(
        root.path().join("tests/direct.qlt"),
        "#[test]\nfn indexed() {}\n",
    )
    .unwrap();
    let proof = root.path().join("proofs/Example.lean");
    fs::write(
        &proof,
        "namespace Example\ntheorem one : True := trivial\nend Example\n",
    )
    .unwrap();

    let html = [String::from("--output-format=html")];
    let public = run(root.path(), "doc", &html);
    assert_eq!(public.exit_code, 0, "{:?}", public.envelope);
    let expanded = [
        html[0].clone(),
        "--include-proofs".into(),
        "--include-source".into(),
    ];
    let first = run(root.path(), "doc", &expanded);
    assert_eq!(first.exit_code, 0, "{:?}", first.envelope);
    assert_eq!(run(root.path(), "doc", &expanded).envelope, first.envelope);
    let first = result(&first);
    let path = root.path().join(first["artifact_path"].as_str().unwrap());
    let search = fs::read_to_string(path.join("search.html")).unwrap();
    for (page, qualified) in [
        ("tests/direct.qlt.html", "direct::indexed"),
        ("qrate-tests/direct.qlt.html", "[tests] direct::indexed"),
    ] {
        assert!(search.contains(&format!(
            r#"<a href="{page}#decl-indexed-1"><code>{qualified}</code>"#
        )));
        let reference = fs::read_to_string(path.join(page)).unwrap();
        assert!(reference.contains(r#"id="decl-indexed-1""#));
    }
    assert!(search.contains("Example.one"));
    assert!(path.join("source/module.html").is_file());
    assert!(path.join("test-source/direct.qlt.html").is_file());
    assert!(path.join("qrate-test-source/direct.qlt.html").is_file());
    assert_ne!(
        first["documentation_input_id"],
        result(&public)["documentation_input_id"]
    );

    fs::write(
        &proof,
        "namespace Example\ntheorem one : True := by trivial\nend Example\n",
    )
    .unwrap();
    let changed = run(root.path(), "doc", &expanded);
    assert_eq!(changed.exit_code, 0, "{:?}", changed.envelope);
    let changed = result(&changed);
    assert_eq!(first["input_id"], changed["input_id"]);
    assert_eq!(first["source_id"], changed["source_id"]);
    assert_ne!(
        first["documentation_input_id"],
        changed["documentation_input_id"]
    );
    assert_ne!(first["artifact_path"], changed["artifact_path"]);
    let next = root.path().join(changed["artifact_path"].as_str().unwrap());
    assert_eq!(
        fs::read(next.join("search.html")).unwrap(),
        search.as_bytes()
    );
    assert_eq!(run(root.path(), "doc", &html).envelope, public.envelope);
}

#[test]
fn managed_docs_index_and_bind_qlt_from_a_custom_test_root() {
    let root = qrate();
    let path = root.path();
    let manifest = path.join("Qlirgo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        text.replace(
            "[tests]\nroot=\"tests\"",
            "[tests]\nroot=\"verification/draft\"",
        ),
    )
    .unwrap();
    fs::create_dir_all(path.join("verification/draft/nested")).unwrap();
    let fixture = path.join("verification/draft/nested/identity.qlt");
    let test = "/// Compare the transform.\n#[test(n in 1..=3)]\nfn compare_transform(n: usize) {\n    // OldBody.\n}\n";
    fs::write(&fixture, test).unwrap();
    fs::write(path.join("tests/ignored.qlt"), "#[test]\nfn ignored() {}\n").unwrap();

    let html = run(path, "doc", &["--output-format=html".into()]);
    assert_eq!(html.exit_code, 0, "{:?}", html.envelope);
    let html = path.join(result(&html)["artifact_path"].as_str().unwrap());
    assert!(!html.join("qrate-test-source").exists());
    let search = fs::read_to_string(html.join("search.html")).unwrap();
    let reference = "qrate-tests/nested/identity.qlt.html";
    let anchor = "decl-compare_transform-2";
    assert!(search.contains(&format!(r#"href="{reference}#{anchor}""#)));
    assert!(search.contains("Compare the transform."));
    assert!(!search.contains("ignored") && !search.contains("OldBody"));
    let page = fs::read_to_string(html.join(reference)).unwrap();
    assert!(page.contains(&format!(r#"id="{anchor}""#)));
    assert!(page.contains("Tests are not executed.") && !page.contains("OldBody"));

    let opts = ["--output-format=both".into(), "--include-source".into()];
    let first = run(path, "doc", &opts);
    assert_eq!(first.exit_code, 0, "{:?}", first.envelope);
    let first = result(&first);
    assert_eq!(first["source_count"], 1);
    assert_eq!(
        first["qleisli_check"],
        json!({"status":"not_run","reason":"syntax_only"})
    );
    let output = path.join(first["artifact_path"].as_str().unwrap());
    let listing = "qrate-test-source/nested/identity.qlt.html";
    let page = fs::read_to_string(output.join(reference)).unwrap();
    assert!(page.contains(&format!(r#"href="../../{listing}#L2""#)));
    let source = fs::read_to_string(output.join(listing)).unwrap();
    assert!(source.contains(r#"id="L2""#) && source.contains("OldBody"));

    fs::write(&fixture, test.replace("OldBody", "NewBody")).unwrap();
    let changed = run(path, "doc", &opts);
    assert_eq!(changed.exit_code, 0, "{:?}", changed.envelope);
    let changed = result(&changed);
    assert_eq!(first["source_id"], changed["source_id"]);
    for field in ["input_id", "documentation_input_id", "artifact_path"] {
        assert_ne!(first[field], changed[field]);
    }
    let next = path.join(changed["artifact_path"].as_str().unwrap());
    assert_eq!(
        fs::read(output.join("index.md")).unwrap(),
        fs::read(next.join("index.md")).unwrap()
    );
    assert_eq!(
        fs::read_to_string(next.join("search.html")).unwrap(),
        search
    );
    assert!(
        fs::read_to_string(next.join(listing))
            .unwrap()
            .contains("NewBody")
    );

    let markdown = run(path, "doc", &[]);
    assert_eq!(markdown.exit_code, 0, "{:?}", markdown.envelope);
    let markdown = result(&markdown);
    assert!(markdown.get("documentation_input_id").is_none());
    let output = path.join(markdown["artifact_path"].as_str().unwrap());
    assert!(!output.join(reference).exists());
    assert_eq!(
        fs::read(output.join("index.md")).unwrap(),
        fs::read(next.join("index.md")).unwrap()
    );
}

#[cfg(unix)]
#[test]
fn managed_formatter_resolves_explicit_config_parent_only() {
    let dir = qrate();
    fs::create_dir(dir.path().join("real")).unwrap();
    fs::write(dir.path().join("real/style.toml"), "tab_spaces = 2\n").unwrap();
    std::os::unix::fs::symlink("real", dir.path().join("alias")).unwrap();
    std::os::unix::fs::symlink("style.toml", dir.path().join("real/leaf")).unwrap();
    let fmt = |file: &str| {
        run(
            dir.path(),
            "fmt",
            &[format!("--config={}/alias/{file}", dir.path().display())],
        )
    };
    assert_eq!(fmt("style.toml").exit_code, 0);
    assert!(
        fs::read_to_string(dir.path().join("src/module.qli"))
            .unwrap()
            .contains("\n  q\n")
    );
    assert_eq!(fmt("leaf").exit_code, 1);
}
