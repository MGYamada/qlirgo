use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};

use qlifmt_engine::support::report::Envelope;
use qlifmt_engine::support::snapshot::{FILE_BYTES, Files, digest_files};
use qlifmt_engine::{
    FormatStyle, apply_files, changed_files, diff, format_files, format_files_with_style, run,
    validate_formatted,
};
use tempfile::TempDir;

#[path = "selections.rs"]
mod selections;

const SOURCE: &str = "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
const FORMATTED: &str = "pub unitary fn identity(q: Q<Bit>) -> Q<Bit> {\n    q\n}\n";

fn files(source: &str) -> Files {
    Files::from([("library.qli".into(), source.as_bytes().to_vec())])
}

fn root(sources: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    for (label, source) in sources {
        let path = root.path().join(label);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    root
}

#[test]
fn prelude_headers_and_public_reexports_survive_formatting() {
    let source = "//! Module\n#![no_implicit_prelude]\n//! Explicit lookup\n/// Public gate\npub use std::gate::{x,z};\npub unitary fn f(q:Q<Bit>)->Q<Bit>{std::gate::x(q)}";
    let original = files(source);
    let formatted = format_files(&original).unwrap();
    validate_formatted(&original, &formatted).unwrap();
    let text = String::from_utf8(formatted["library.qli"].clone()).unwrap();
    assert!(text.contains("#![no_implicit_prelude]\n"));
    assert!(text.contains("pub use std::gate::"));
    assert!(text.contains("std::gate::x(q)"));
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}
#[test]
fn initial_style_is_four_spaces_and_idempotent() {
    let formatted = format_files(&files(SOURCE)).unwrap();
    assert_eq!(formatted["library.qli"], FORMATTED.as_bytes());
    assert_eq!(format_files(&formatted).unwrap(), formatted);
    assert_eq!(changed_files(&files(SOURCE), &formatted), ["library.qli"]);
    assert!(
        diff(&files(SOURCE), &formatted).starts_with("--- a/library.qli\n+++ b/library.qli\n@@")
    );
}

#[test]
fn standard_style_lays_out_members_arms_and_grouped_imports() {
    let source = concat!(
        "//! 雪\r\n",
        "/// Gates\r\n",
        "pub use {std::gate::{z,x},std::basis::xor2};\r\n",
        "pub struct R{pub flags:(Bit,Bit),hidden:Bit}\r\n",
        "fn record(a:Bit)->R{R{flags:(a,a),hidden:a}}\r\n",
        "unitary fn choose(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{qif(s,q){0=>x,1=>z}}\r\n",
        "unitary fn nested(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{",
        "qmatch(s,q){1=>then_op(power(x,2),adjoint(z)),0=>{qif(s,q){0=>z,1=>x}}}}\r\n",
    );
    let original = files(source);
    let formatted = format_files_with_style(&original, FormatStyle::Standard).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert!(text.contains("/// Gates\r\npub use {std::gate::{z, x}, std::basis::xor2};\r\n"));
    assert!(text.contains("    pub flags: (Bit, Bit),\r\n    hidden: Bit\r\n"));
    assert!(text.contains("        flags: (a, a),\r\n        hidden: a\r\n"));
    assert!(text.contains("        0 => x,\r\n        1 => z\r\n"));
    assert!(text.contains("        1 => then_op(power(x, 2), adjoint(z)),\r\n        0 => {"));
    assert!(text.contains("                0 => z,\r\n                1 => x\r\n"));
    validate_formatted(&original, &formatted).unwrap();
    assert_eq!(
        format_files_with_style(&formatted, FormatStyle::Standard).unwrap(),
        formatted
    );
    let legacy = format_files_with_style(&original, FormatStyle::Legacy).unwrap();
    assert_ne!(legacy, formatted);
    assert_eq!(format_files(&original).unwrap(), formatted);
}

#[test]
fn legacy_style_keeps_the_line_break_before_record_projection() {
    let source = files("struct R{field:Bit}\nfn f(b:Bit)->Bit{R{field:b}.field}\n");
    let legacy = format_files_with_style(&source, FormatStyle::Legacy).unwrap();
    let standard = format_files_with_style(&source, FormatStyle::Standard).unwrap();

    assert_eq!(
        legacy["library.qli"],
        b"struct R {\n    field: Bit\n}\nfn f(b: Bit) -> Bit {\n    R {\n        field: b\n    }\n    . field\n}\n",
    );
    assert!(
        std::str::from_utf8(&standard["library.qli"])
            .unwrap()
            .contains("    }.field\n")
    );
    assert_eq!(
        format_files_with_style(&legacy, FormatStyle::Legacy).unwrap(),
        legacy
    );
}

#[test]
fn static_comparisons_do_not_change_type_delimiter_indentation() {
    let source = concat!(
        "/// Check sizes.\n",
        "fn f[const n:Nat](b:Bit)->Bit requires n > 0 {",
        "if static n /* bound */ < 2 {b}else{not b}}\n",
        "fn g(q:Q<Bits<2>>)->Q<Bits<2>>{q}\n",
    );
    let original = files(source);
    for style in [FormatStyle::Legacy, FormatStyle::Standard] {
        let formatted = format_files_with_style(&original, style).unwrap();
        let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
        assert!(
            text.contains("requires n > 0 {\n    if static n /* bound */ < 2 {\n        b\n"),
            "{text}"
        );
        assert!(
            text.contains("}\nfn g(q: Q<Bits<2>>) -> Q<Bits<2>> {\n    q\n}"),
            "{text}"
        );
        validate_formatted(&original, &formatted).unwrap();
        assert_eq!(
            format_files_with_style(&formatted, style).unwrap(),
            formatted
        );
    }
}

#[test]
fn standard_style_starts_full_width_imports_on_a_new_line_after_declarations() {
    for (declaration, prefix) in [
        ("struct R{field:Bit}", "use std::gate::{"),
        ("fn same(b:Bit)->Bit{b}", "pub use std::gate::{"),
        (
            "fn select[const n:Nat](b:Bit)->Bit{if static n < 1 {b} else {not b}}",
            "use std::gate::{",
        ),
    ] {
        let suffix = ", x};";
        let member = "g".repeat(100 - prefix.len() - suffix.len());
        let import = format!("{prefix}{member}{suffix}");
        assert_eq!(import.chars().count(), 100);
        let source = format!("{declaration}\n{import}\n");
        let formatted = format_files_with_style(&files(&source), FormatStyle::Standard).unwrap();
        let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();

        assert!(text.ends_with(&format!("}}\n{import}\n")), "{text}");
        assert!(text.lines().all(|line| line.chars().count() <= 100));
    }
}

#[test]
fn standard_style_keeps_commented_and_overlong_imports_multiline() {
    let source = format!(
        "use std::gate::{{z,/* retained λ */x}}; use library::{{{},second}};",
        "first".repeat(18),
    );
    let original = files(&source);
    let formatted = format_files_with_style(&original, FormatStyle::Standard).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert!(
        text.contains("use std::gate::{\n    z, /* retained λ */ x\n};"),
        "{text}"
    );
    assert!(text.contains("use library::{\n"));
    assert!(text.contains(",\n    second\n};"));
    assert!(text.lines().all(|line| line.chars().count() <= 100));
    validate_formatted(&original, &formatted).unwrap();
    assert_eq!(
        format_files_with_style(&formatted, FormatStyle::Standard).unwrap(),
        formatted
    );
}

fn buffer(root: &std::path::Path, source: &[u8], args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
        .current_dir(root)
        .arg("-")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn buffer_formatting_uses_stdin_even_when_the_synthetic_path_exists() {
    let root = root(&[("stdin.qli", "unrelated disk bytes")]);
    let source = b"use std::gate::{z,x};\r\n";
    let expected = b"use std::gate::{z, x};\r\n";
    let raw = buffer(root.path(), source, &["--style", "standard"]);
    assert!(raw.status.success(), "{raw:?}");
    assert!(raw.stderr.is_empty());
    assert_eq!(raw.stdout, expected);

    let json = buffer(root.path(), source, &["--style=standard", "--format=json"]);
    assert!(json.status.success(), "{json:?}");
    assert!(json.stderr.is_empty());
    let envelope: Envelope = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(envelope.command, "fmt-buffer");
    assert_eq!(envelope.version, 1);
    let result = envelope.result.unwrap();
    let identity = |bytes: &[u8]| {
        digest_files(
            "qleisli.source.v1",
            &Files::from([("stdin.qli".into(), bytes.to_vec())]),
        )
    };
    assert_eq!(result["source_id"], identity(source));
    assert_eq!(result["formatted_source_id"], identity(expected));
    assert_eq!(result["style"], "standard");
    assert_eq!(result["formatted"], std::str::from_utf8(expected).unwrap());
    assert_eq!(result["updated_files"], serde_json::json!([]));

    let checked = buffer(root.path(), source, &["--check", "--format=json"]);
    assert_eq!(checked.status.code(), Some(1));
    let envelope: Envelope = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(envelope.diagnostics[0].id, "formatting_required");
    let result = envelope.result.unwrap();
    assert_eq!(result["style"], "standard");
    assert!(
        result["diff"]
            .as_str()
            .unwrap()
            .starts_with("--- a/stdin.qli\n")
    );
    assert_eq!(
        fs::read(root.path().join("stdin.qli")).unwrap(),
        b"unrelated disk bytes"
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn buffer_failures_emit_no_candidate_and_empty_buffers_succeed() {
    let root = root(&[]);
    let invalid = buffer(root.path(), b"fn incomplete(", &[]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).starts_with("stdin.qli:1:"));
    let invalid = buffer(root.path(), b"\xff", &["--format=json"]);
    assert_eq!(invalid.status.code(), Some(1));
    let envelope: Envelope = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(
        envelope.result.unwrap()["formatted"],
        serde_json::Value::Null
    );
    let oversized = buffer(root.path(), &vec![b' '; FILE_BYTES as usize + 1], &[]);
    assert_eq!(oversized.status.code(), Some(1));
    assert!(oversized.stdout.is_empty());
    assert!(String::from_utf8_lossy(&oversized.stderr).contains("1 MiB"));
    let empty = buffer(root.path(), b"", &[]);
    assert!(empty.status.success(), "{empty:?}");
    assert!(empty.stdout.is_empty());
    assert!(empty.stderr.is_empty());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn editor_range_expands_to_documented_item_and_replays_against_utf8_crlf() {
    let root = root(&[]);
    let prefix = "fn before(x:Bit)->Bit{x}\r\n";
    let suffix = "fn after(x:Bit)->Bit{x}\n";
    let source = format!("{prefix}/// 雪😀\r\nfn selected(x:Bit)->Bit{{\r\nx\r\n}}\r\n{suffix}");
    let expected =
        format!("{prefix}/// 雪😀\r\nfn selected(x: Bit) -> Bit {{\r\n    x\r\n}}\r\n{suffix}");
    let source_id = |source: &str| {
        digest_files(
            "qleisli.source.v1",
            &Files::from([("stdin.qli".into(), source.as_bytes().to_vec())]),
        )
    };
    let captured_id = source_id(&source);
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &[
            "--style=standard",
            "--line-range",
            "4:4",
            "--edits",
            "--expect-source-id",
            &captured_id,
            "--format=json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    let result = envelope.result.unwrap();
    assert_eq!(envelope.command, "fmt-buffer");
    assert_eq!(result["source_id"], captured_id);
    assert_eq!(result["formatted_source_id"], source_id(&expected));
    assert_eq!(result["formatted"], expected);
    assert_eq!(
        result["line_range"],
        serde_json::json!({"requested":{"start":4,"end":4},"expanded":{"start":2,"end":5}})
    );
    let [edit] = result["edits"].as_array().unwrap().as_slice() else {
        panic!("expected one replacement: {:?}", result["edits"]);
    };
    let start = edit["start"].as_u64().unwrap() as usize;
    let end = edit["end"].as_u64().unwrap() as usize;
    assert!(start >= prefix.len() && end <= source.len() - suffix.len());
    for boundary in [start, end] {
        assert!(source.is_char_boundary(boundary));
        assert_ne!(
            source
                .as_bytes()
                .get(boundary.saturating_sub(1)..boundary + 1),
            Some(b"\r\n".as_slice())
        );
    }
    let mut replayed = source.clone();
    replayed.replace_range(start..end, edit["replacement"].as_str().unwrap());
    assert_eq!(replayed, expected);

    let stale = buffer(
        root.path(),
        expected.as_bytes(),
        &[
            "--line-range=4:4",
            "--edits",
            "--expect-source-id",
            &captured_id,
            "--format=json",
        ],
    );
    assert_eq!(stale.status.code(), Some(1));
    let envelope: Envelope = serde_json::from_slice(&stale.stdout).unwrap();
    let result = envelope.result.unwrap();
    assert_eq!(envelope.diagnostics[0].id, "source_changed");
    assert_eq!(result["source_id"], source_id(&expected));
    assert!(result["edits"].is_null());
    assert!(result["formatted_source_id"].is_null());
    assert!(result["formatted"].is_null());

    let raw = buffer(root.path(), source.as_bytes(), &["--line-range=4:4"]);
    assert!(raw.status.success(), "{raw:?}");
    assert_eq!(raw.stdout, expected.as_bytes());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn editor_range_keeps_layout_endings_stable_after_removing_leading_whitespace() {
    let root = root(&[]);
    let arguments = ["--line-range=1:4", "--edits", "--format=json"];
    for (layout, comment_ending) in [("\n", "\r\n"), ("\r\n", "\n")] {
        let comment = format!("/* first{comment_ending}second */");
        let source = format!("{layout}{comment}{layout}fn f(b:Bit)->Bit{{b}}{layout}");
        let expected =
            format!("{comment}{layout}fn f(b: Bit) -> Bit {{{layout}    b{layout}}}{layout}");

        let first = buffer(root.path(), source.as_bytes(), &arguments);
        assert!(first.status.success(), "{first:?}");
        let result = serde_json::from_slice::<Envelope>(&first.stdout)
            .unwrap()
            .result
            .unwrap();
        assert_eq!(result["formatted"], expected);
        assert!(!result["edits"].as_array().unwrap().is_empty());

        let second = buffer(root.path(), expected.as_bytes(), &arguments);
        assert!(second.status.success(), "{second:?}");
        let result = serde_json::from_slice::<Envelope>(&second.stdout)
            .unwrap()
            .result
            .unwrap();
        assert_eq!(result["formatted"], expected);
        assert_eq!(result["edits"], serde_json::json!([]));
        assert_eq!(format_files(&files(&expected)).unwrap(), files(&expected));
    }
}

#[test]
fn editor_edits_recover_before_an_isolated_trailing_syntax_error() {
    let root = root(&[]);
    let plain = "fn okay(b:Bit)->Bit{b}\nfn incomplete(\n";
    let plain_output = buffer(
        root.path(),
        plain.as_bytes(),
        &[
            "--style=standard",
            "--line-range=1:1",
            "--edits",
            "--format=json",
        ],
    );
    assert!(plain_output.status.success(), "{plain_output:?}");
    let plain_report: Envelope = serde_json::from_slice(&plain_output.stdout).unwrap();
    assert_eq!(
        plain_report.result.unwrap()["formatted"],
        "fn okay(b: Bit) -> Bit {\n    b\n}\nfn incomplete(\n"
    );

    let prefix = "fn untouched(b:Bit)->Bit{b}\r\n";
    let suffix = "/// 雪: documentation for the unfinished item\nfn incomplete(\n";
    let source =
        format!("{prefix}/// 😀 Selected declaration\r\nfn okay(b:Bit)->Bit{{b}}\r\n{suffix}");
    let expected = format!(
        "{prefix}/// 😀 Selected declaration\r\nfn okay(b: Bit) -> Bit {{\r\n    b\r\n}}\r\n{suffix}"
    );
    let source_id = |text: &str| {
        digest_files(
            "qleisli.source.v1",
            &Files::from([("stdin.qli".into(), text.as_bytes().to_vec())]),
        )
    };
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &[
            "--line-range=3:3",
            "--edits",
            "--expect-source-id",
            &source_id(&source),
            "--format=json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    let [warning] = envelope.diagnostics.as_slice() else {
        panic!("expected a recovery warning: {:?}", envelope.diagnostics);
    };
    assert_eq!(warning.id, "format_selection_recovered");
    assert_eq!(warning.severity, "warning");
    assert_eq!(warning.primary.as_ref().unwrap().start, source.len());
    let report = envelope.result.unwrap();
    assert_eq!(report["source_id"], source_id(&source));
    assert_eq!(report["formatted_source_id"], source_id(&expected));
    assert_eq!(
        report["line_range"],
        serde_json::json!({"requested":{"start":3,"end":3},"expanded":{"start":2,"end":3}})
    );
    assert_eq!(report["formatted"], expected);
    assert_eq!(report["updated_files"], serde_json::json!([]));
    let [edit] = report["edits"].as_array().unwrap().as_slice() else {
        panic!("expected a byte edit: {:?}", report["edits"]);
    };
    let start = edit["start"].as_u64().unwrap() as usize;
    let end = edit["end"].as_u64().unwrap() as usize;
    assert!(start >= prefix.len() && end <= source.len() - suffix.len());
    let mut replay = source.clone();
    replay.replace_range(start..end, edit["replacement"].as_str().unwrap());
    assert_eq!(replay, expected);
}

#[test]
fn editor_recovery_refuses_ambiguous_boundaries_and_non_editor_modes() {
    let root = root(&[]);
    let valid_selection = "fn okay(b:Bit)->Bit{b}\nfn incomplete(\n";
    for (source, arguments) in [
        (valid_selection, vec!["--line-range=2:2", "--edits"]),
        (
            "fn okay(b:Bit)->Bit{b} fn incomplete(\n",
            vec!["--line-range=1:1", "--edits"],
        ),
        (
            "fn okay(b:Bit)->Bit{b} /// Documentation for the next item\nfn incomplete(\n",
            vec!["--line-range=1:1", "--edits"],
        ),
        (
            "fn outer(b:Bit)->Bit{\nif b { b } else { b }\nfn incomplete(\n",
            vec!["--line-range=2:2", "--edits"],
        ),
        (
            "fn okay(b:Bit)->Bit{b}\n/* unclosed\nfn incomplete(\n",
            vec!["--line-range=1:1", "--edits"],
        ),
        (
            "fn okay(b:Bit)->Bit{b}\nelse {\n",
            vec!["--line-range=1:1", "--edits"],
        ),
        (
            valid_selection,
            vec!["--line-range=1:1", "--edits", "--check"],
        ),
        (valid_selection, vec!["--line-range=1:1"]),
        (valid_selection, vec!["--edits"]),
    ] {
        let mut args = arguments;
        args.push("--format=json");
        let output = buffer(root.path(), source.as_bytes(), &args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{source:?} {args:?} {output:?}"
        );
        let report: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.diagnostics[0].id, "parse", "{source:?} {args:?}");
        let result = report.result.unwrap();
        assert!(result["formatted"].is_null());
        assert!(result["edits"].is_null());
    }

    let path = root.path().join("editor.qli");
    fs::write(&path, valid_selection).unwrap();
    for (flags, exit) in [(&["--edits"][..], 0), (&[][..], 1)] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(&path)
            .args(["--line-range=1:1", "--format=json"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), valid_selection);
    }
}

#[test]
fn editor_range_merges_items_sharing_lines_and_check_keeps_the_candidate() {
    let root = root(&[]);
    let source = "use std::gate::{x,\nz};fn f(b:Bit)->Bit{\nb}\nfn untouched(b:Bit)->Bit{b}";
    let expected =
        "use std::gate::{x, z};\nfn f(b: Bit) -> Bit {\n    b\n}\nfn untouched(b:Bit)->Bit{b}";
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &[
            "--line-range=3:3",
            "--style=standard",
            "--edits",
            "--check",
            "--format=json",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope.diagnostics[0].id, "formatting_required");
    let result = envelope.result.unwrap();
    assert_eq!(result["formatted"], expected);
    assert_eq!(
        result["line_range"]["expanded"],
        serde_json::json!({"start":1,"end":3})
    );
    assert!(!result["edits"].as_array().unwrap().is_empty());
    assert_eq!(result["updated_files"], serde_json::json!([]));

    let stable = buffer(
        root.path(),
        expected.as_bytes(),
        &[
            "--line-range=3:3",
            "--style=standard",
            "--edits",
            "--check",
            "--format=json",
        ],
    );
    assert!(stable.status.success(), "{stable:?}");
    let envelope: Envelope = serde_json::from_slice(&stable.stdout).unwrap();
    let result = envelope.result.unwrap();
    assert_eq!(result["formatted"], expected);
    assert_eq!(result["edits"], serde_json::json!([]));
}

#[test]
fn editor_replacement_covers_an_entire_crlf_pair() {
    let root = root(&[]);
    let source = "// outside\n// inside\r\n";
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &["--line-range=2:2", "--edits", "--format=json"],
    );
    assert!(output.status.success(), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    let result = envelope.result.unwrap();
    assert_eq!(result["formatted"], "// outside\n// inside\n");
    assert_eq!(
        result["edits"],
        serde_json::json!([{"start":source.len() - 2,"end":source.len(),"replacement":"\n"}])
    );
}

#[test]
fn file_editor_preview_and_stale_identity_keep_sources_unchanged() {
    let source =
        "fn preserve(b:Bit)->Bit{b}\r\nfn selected(b:Bit)->Bit{b}\r\nfn outside(b:Bit)->Bit{b}\n";
    let expected = "fn preserve(b:Bit)->Bit{b}\r\nfn selected(b: Bit) -> Bit {\r\n    b\r\n}\r\nfn outside(b:Bit)->Bit{b}\n";
    let root = root(&[("module.qli", source)]);
    let file = root.path().join("module.qli");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(&file)
            .args(args)
            .arg("--format=json")
            .output()
            .unwrap()
    };
    let preview = run(&["--line-range=2:2", "--edits"]);
    assert!(preview.status.success(), "{preview:?}");
    let envelope: Envelope = serde_json::from_slice(&preview.stdout).unwrap();
    let report = envelope.result.unwrap();
    assert_eq!(envelope.command, "fmt");
    assert_eq!(report["updated_files"], serde_json::json!([]));
    assert_eq!(fs::read_to_string(&file).unwrap(), source);
    let source_id = report["source_id"].as_str().unwrap();

    let changed = source.replace("preserve", "changed");
    fs::write(&file, &changed).unwrap();
    let rejected = run(&["--line-range=2:2", "--expect-source-id", source_id]);
    assert_eq!(rejected.status.code(), Some(1));
    let rejected: Envelope = serde_json::from_slice(&rejected.stdout).unwrap();
    assert_eq!(rejected.diagnostics[0].id, "source_changed");
    assert_eq!(fs::read_to_string(&file).unwrap(), changed);

    fs::write(&file, source).unwrap();
    let applied = run(&["--line-range=2:2", "--expect-source-id", source_id]);
    assert!(applied.status.success(), "{applied:?}");
    let applied: Envelope = serde_json::from_slice(&applied.stdout).unwrap();
    assert_eq!(
        applied.result.unwrap()["formatted_source_id"],
        report["formatted_source_id"]
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);
}

#[test]
fn editor_range_usage_and_empty_source_are_explicit() {
    let root = root(&[]);
    for arguments in [
        vec!["--line-range=0:1"],
        vec!["--line-range=2:1"],
        vec!["--line-range=+1:2"],
        vec!["--line-range=1:2:3"],
        vec!["--line-range=1:1", "--line-range", "1:1"],
        vec!["--expect-source-id=invalid"],
        vec!["--edits"],
    ] {
        assert_eq!(
            buffer(root.path(), b"", &arguments).status.code(),
            Some(2),
            "{arguments:?}"
        );
    }
    let directory = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
        .arg(root.path())
        .args(["--line-range=1:1", "--format=json"])
        .output()
        .unwrap();
    assert_eq!(directory.status.code(), Some(2), "{directory:?}");

    let empty = buffer(
        root.path(),
        b"",
        &["--line-range=1:1", "--edits", "--format=json"],
    );
    assert!(empty.status.success(), "{empty:?}");
    let result = serde_json::from_slice::<Envelope>(&empty.stdout)
        .unwrap()
        .result
        .unwrap();
    assert_eq!(result["edits"], serde_json::json!([]));
    assert_eq!(result["formatted"], "");
    let off_end = buffer(
        root.path(),
        b"\r\n",
        &["--line-range=3:3", "--edits", "--format=json"],
    );
    assert_eq!(off_end.status.code(), Some(1));
    let envelope: Envelope = serde_json::from_slice(&off_end.stdout).unwrap();
    assert_eq!(envelope.diagnostics[0].id, "invalid_line_range");
    let result = envelope.result.unwrap();
    assert!(result["line_range"]["expanded"].is_null());
    assert!(result["edits"].is_null());
}

#[test]
fn editor_range_checks_line_count_before_parsing_an_incomplete_buffer() {
    let root = root(&[]);
    for (range, diagnostic) in [
        ("--line-range=2:2", "invalid_line_range"),
        ("--line-range=1:1", "parse"),
    ] {
        let output = buffer(
            root.path(),
            b"fn incomplete(",
            &[range, "--edits", "--format=json"],
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope.diagnostics[0].id, diagnostic);
        let result = envelope.result.unwrap();
        assert!(result["line_range"]["expanded"].is_null());
        assert!(result["edits"].is_null());
    }
}

#[test]
fn directory_rejects_single_source_options_before_capture() {
    let dir = root(&[]);
    let oversized = dir.path().join("large.qli");
    fs::write(&oversized, vec![b' '; FILE_BYTES as usize + 1]).unwrap();
    let expected_id = format!("--expect-source-id=sha256:{}", "0".repeat(64));
    for option in ["--line-range=1:1", "--edits", expected_id.as_str()] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(dir.path())
            .args([option, "--format=json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope.diagnostics[0].id, "invalid_arguments");
        assert!(envelope.result.is_none());
    }
}

#[test]
fn input_and_candidate_byte_limits_are_distinct_without_writes() {
    let dir = root(&[("a.qli", SOURCE)]);
    let source = format!("/*{}*/", "a".repeat(FILE_BYTES as usize - 4));
    let path = dir.path().join("large.qli");
    fs::write(&path, &source).unwrap();
    let format_files = |input: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(input)
            .args(["--style=standard", "--format=json"])
            .output()
            .unwrap()
    };
    let assert_limit = |output: Output, label, expected_id, bound| {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        let diagnostic = &envelope.diagnostics[0];
        assert_eq!(diagnostic.id, expected_id);
        for value in [label, "1048577", "1048576", "per-file"] {
            assert!(diagnostic.message.contains(value), "{diagnostic:?}");
        }
        assert_eq!(envelope.result.is_some(), bound);
        if let Some(result) = envelope.result {
            assert!(result["formatted_source_id"].is_null());
            assert!(result["formatted"].is_null());
            assert_eq!(result["updated_files"], serde_json::json!([]));
        }
    };
    assert_limit(
        format_files(&path),
        "large.qli",
        "format_candidate_limit",
        true,
    );
    assert_limit(
        format_files(dir.path()),
        "large.qli",
        "format_candidate_limit",
        true,
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    assert_eq!(
        fs::read_to_string(dir.path().join("a.qli")).unwrap(),
        SOURCE
    );

    assert_limit(
        buffer(
            dir.path(),
            source.as_bytes(),
            &["--style=standard", "--format=json"],
        ),
        "stdin.qli",
        "format_candidate_limit",
        true,
    );
    let raw = buffer(dir.path(), source.as_bytes(), &[]);
    assert_eq!(raw.status.code(), Some(1));
    assert!(raw.stdout.is_empty());

    let oversized = source + "\n";
    fs::write(&path, &oversized).unwrap();
    assert_limit(format_files(&path), "large.qli", "limit", false);
    assert_eq!(fs::read_to_string(&path).unwrap(), oversized);
    assert_limit(
        buffer(dir.path(), oversized.as_bytes(), &["--format=json"]),
        "stdin.qli",
        "limit",
        false,
    );
}

#[test]
fn aggregate_candidate_limit_is_distinct_from_the_file_limit() {
    let original = (0..17)
        .map(|i| (format!("{i:02}.qli"), Vec::new()))
        .collect();
    let oversized = (0..17)
        .map(|i| (format!("{i:02}.qli"), vec![b' '; FILE_BYTES as usize]))
        .collect();
    let error = validate_formatted(&original, &oversized).unwrap_err();
    assert_eq!(error.id, "format_candidate_limit");
    assert!(error.message.contains("16 MiB aggregate"), "{error:?}");
    assert!(error.message.contains("17825792"), "{error:?}");
    let error = validate_formatted(&oversized, &oversized).unwrap_err();
    assert_eq!(error.id, "limit");
    assert!(error.message.contains("16 MiB aggregate"), "{error:?}");
}

#[test]
fn nominal_members_and_quantum_match_preserve_tokens_docs_and_arm_order() {
    // Syntax-only: the formatter does not grant nominal transport or control access.
    let source = "/// Choices\r\npub enum E{/// Third\r\nC,/// First\r\nA,B}\r\n/// Record\r\npub struct R{/// Public member\r\npub value:E,/// Private member\r\nhidden:Unit}\r\nfn f(s:Q<E>,q:Q<Bit>)->Unit{qmatch(s,q){E::C=>third,/* written order */ E::A=>first,E::B=>second}}\r\nfn bits(s:Q<Bits<2>>,q:Q<Bit>)->Unit{qmatch(s,q){3=>d,0=>a,2=>c,1=>b}}";
    let original = files(source);
    let formatted = format_files(&original).unwrap();
    validate_formatted(&original, &formatted).unwrap();
    let text = String::from_utf8(formatted["library.qli"].clone()).unwrap();
    assert!(text.contains("qmatch (s, q)"));
    assert!(text.find("E::C => third").unwrap() < text.find("E::A => first").unwrap());
    assert!(text.find("E::A => first").unwrap() < text.find("E::B => second").unwrap());
    assert!(text.find("3 => d").unwrap() < text.find("0 => a").unwrap());
    assert!(!text.replace("\r\n", "").contains('\n'));
    let before = qleisli::frontend::parser::parse_documented_module(source).unwrap();
    let after = qleisli::frontend::parser::parse_documented_module(&text).unwrap();
    let attached = |module: &qleisli::frontend::documentation::DocumentedModule| {
        module
            .type_declaration_docs
            .iter()
            .map(|comments| {
                comments
                    .iter()
                    .map(|comment| comment.text.clone())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let members = |module: &qleisli::frontend::documentation::DocumentedModule| {
        module
            .type_member_docs
            .iter()
            .map(|items| {
                items
                    .iter()
                    .map(|comments| {
                        comments
                            .iter()
                            .map(|comment| comment.text.clone())
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(attached(&before), attached(&after));
    assert_eq!(members(&before), members(&after));
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn check_preserves_input_while_write_updates_all_files() {
    let root = root(&[("library.qli", SOURCE), ("nested/other.qli", SOURCE)]);
    let report = run(&[root.path().as_os_str().to_owned(), "--check".into()]);
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.envelope.diagnostics[0].id, "formatting_required");
    let result = report.envelope.result.unwrap();
    assert_eq!(result["check"], true);
    assert_eq!(
        result["changed_files"],
        serde_json::json!(["library.qli", "nested/other.qli"])
    );
    assert_eq!(result["updated_files"], serde_json::json!([]));
    assert!(!result["diff"].as_str().unwrap().is_empty());
    assert_eq!(
        fs::read_to_string(root.path().join("library.qli")).unwrap(),
        SOURCE
    );
    let report = run(&[root.path().as_os_str().to_owned()]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let result = report.envelope.result.unwrap();
    assert_eq!(result["diff"], "");
    assert_eq!(
        result["updated_files"],
        serde_json::json!(["library.qli", "nested/other.qli"])
    );
    assert_eq!(
        fs::read_to_string(root.path().join("nested/other.qli")).unwrap(),
        FORMATTED
    );
    assert_eq!(
        run(&[root.path().as_os_str().to_owned(), "--check".into()]).exit_code,
        0
    );
}

#[test]
fn single_file_input_leaves_sibling_sources_alone() {
    let root = root(&[("library.qli", SOURCE), ("other.qli", SOURCE)]);
    let report = run(&[root.path().join("library.qli").as_os_str().to_owned()]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        fs::read_to_string(root.path().join("library.qli")).unwrap(),
        FORMATTED
    );
    assert_eq!(
        fs::read_to_string(root.path().join("other.qli")).unwrap(),
        SOURCE
    );
}

#[test]
fn parser_failure_prevents_every_write_and_retains_binding() {
    let root = root(&[
        ("a.qli", SOURCE),
        ("nested/b.qli", "// 雪\r\nunitary fn broken(\r\n"),
    ]);
    let report = run(&[root.path().as_os_str().to_owned()]);
    assert_eq!(report.exit_code, 1);
    let result = report.envelope.result.unwrap();
    assert_eq!(result["source_count"], 2);
    assert_eq!(result["formatted_source_id"], serde_json::Value::Null);
    assert_eq!(result["changed_files"], serde_json::json!([]));
    assert_eq!(result["updated_files"], serde_json::json!([]));
    assert_eq!(result["qleisli_check"]["status"], "not_run");
    assert_eq!(result["qleisli_check"]["reason"], "syntax_only");
    assert_eq!(report.envelope.diagnostics[0].category, "compiler");
    assert_eq!(
        report.envelope.diagnostics[0]
            .primary
            .as_ref()
            .unwrap()
            .path,
        "nested/b.qli"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("a.qli")).unwrap(),
        SOURCE
    );
}

#[test]
fn formatting_accepts_type_ownership_and_unresolved_name_errors() {
    for source in [
        "unitary fn bad(q:Q<Bit>)->Bit{q}",
        "unitary fn bad(q:Q<Bit>)->(Q<Bit>,Q<Bit>){(q,q)}",
        "use missing::module::function; unitary fn bad(q:Q<Bit>)->Q<Bit>{unknown(q)}",
        "unitary fn bad[const U:Op<Bit>](q:Q<Bit>)->Q<Bit>{U(q)}",
    ] {
        let formatted = format_files(&files(source)).unwrap();
        validate_formatted(&files(source), &formatted).unwrap();
        assert_eq!(format_files(&formatted).unwrap(), formatted);
    }
}

#[test]
fn ordinary_doc_nested_and_utf8_comments_retain_bytes_and_attachment() {
    let source = "//! Module 雪\n/** Outer λ */pub unitary fn identity(q:Q<Bit>)->Q<Bit>{/*! Inner */\n/* first\n  /* nested */ last */ let q=/* between */q; // trailing 雪\nq}//// ordinary\n/// Other\nunitary fn other(q:Q<Bit>)->Q<Bit>{q}";
    let formatted = format_files(&files(source)).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    for comment in [
        "//! Module 雪",
        "/** Outer λ */",
        "/*! Inner */",
        "/* first\n  /* nested */ last */",
        "/* between */",
        "// trailing 雪",
        "//// ordinary",
        "/// Other",
    ] {
        assert!(text.contains(comment), "{text}");
    }
    validate_formatted(&files(source), &formatted).unwrap();
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn crlf_and_comment_only_files_are_preserved() {
    let source = format!("// 雪\r\n{SOURCE}\r\n");
    let formatted = format_files(&files(&source)).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert_eq!(
        text,
        format!("// 雪\r\n{}", FORMATTED.replace('\n', "\r\n"))
    );
    assert!(!text.replace("\r\n", "").contains('\n'));
    for source in ["", "   \n\t", "//! Empty module\n", "/* ordinary */"] {
        let formatted = format_files(&files(source)).unwrap();
        assert_eq!(format_files(&formatted).unwrap(), formatted);
    }
}

#[test]
fn syntax_forms_and_static_combinators_are_preserved() {
    let source = "use std::basis::xor2;\n\
        pub classical fn labels((a,b): (Bit,Bit), c:Bit)->(Bit,Bit){(not a and b xor c,1)}\n\
        pub meaning Perm:(Bit,Bit)=permutation_by(labels);\n\
        meaning Phase:Bit=phase_by(labels);\n\
        isometry fn prepare(q:Unit)->Q<Bit>{let q=init0(); q}\n\
        observe fn observe_bit(q:Q<Bit>)->Bit{if 1 { measure_z(q) } else { 0 }}\n\
        unitary fn lift(q:Q<Bit>)->Q<Bit>{basis q as b { not b }}\n\
        unitary fn operations[const U:Op<Bit,Phase>,const V:Op<Bit>](q:Q<Bit>)->Q<Bit> requires Applicable(U),Adjointable(U),Controllable(V){\n\
            let q=adjoint(U)(q); let q=power(provider, 2)(q);\n\
            let q=apply[conjugate_op(tensor_op(checked_op(provider,Phase),controlled(V)),then_op(power(U, 2),adjoint(V)))](q);\n\
            let q=apply_contract(provider,Phase,q);\n\
            with_computed(q,labels,Phase){|data,auxiliary| (data,auxiliary)}\n\
        }\n\
        unitary fn choose(q:Q<Bit>)->Q<Bit>{qif(q,q){0=>provider,1=>provider}}";
    let formatted = format_files(&files(source)).unwrap();
    validate_formatted(&files(source), &formatted).unwrap();
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn standard_layout_preserves_paragraphs_and_joins_closure_and_range_tokens() {
    let source = r#"// Copyright notice.


// Section.

unitary fn f(q: Q<Bit>) -> Q<Bit> {

    let q = qfor static k in 0 .. 3 carry owner = q { yield owner; };

    // Stage two.
    with_computed(q, labels, Phase) { | data, auxiliary | (data, auxiliary) }

}
"#;
    let original = files(source);
    let formatted = format_files(&original).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert!(
        text.contains("// Copyright notice.\n\n// Section.\n\nunitary"),
        "{text}"
    );
    assert!(
        text.contains("-> Q<Bit> {\n    let q = qfor static k in 0..3"),
        "{text}"
    );
    assert!(text.contains("};\n\n    // Stage two."), "{text}");
    assert!(
        text.contains("|data, auxiliary| (data, auxiliary)"),
        "{text}"
    );
    assert!(text.ends_with("    }\n}\n"), "{text}");
    validate_formatted(&original, &formatted).unwrap();
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn default_width_prioritizes_outer_parameter_and_call_boundaries() {
    let source = concat!(
        "pub unitary fn combine(first_register: Q<((Bit, Bit), (Bit, Bit))>, second_register: Q<((Bit, Bit), (Bit, Bit))>, third: Q<Bit>) -> Q<Bit> { third }\n",
        "pub isometry fn prepare_a_rather_long_named_register_for_the_demonstration() -> Q<(((Bit, Bit), (Bit, Bit)), ((Bit, Bit), (Bit, Bit)))> {\n",
        "    let prepared_register_with_long_name = combine_everything_together(join(join(init0(), init0()), join(init0(), init0())), join(join(init0(), init0()), join(init0(), init0())));\n",
        "    prepared_register_with_long_name\n",
        "}\n",
    );
    let original = files(source);
    let formatted = format_files(&original).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert!(text.contains("combine(\n        first_register: Q<((Bit, Bit), (Bit, Bit))>,\n        second_register: Q<((Bit, Bit), (Bit, Bit))>,"), "{text}");
    assert!(
        text.contains(
            "demonstration()\n        -> Q<(((Bit, Bit), (Bit, Bit)), ((Bit, Bit), (Bit, Bit)))>"
        ),
        "{text}"
    );
    assert!(text.contains("combine_everything_together(\n"), "{text}");
    assert!(
        text.contains("join(join(init0(), init0()), join(init0(), init0())),\n"),
        "{text}"
    );
    assert!(
        text.lines().all(|line| line.chars().count() <= 100),
        "{text}"
    );
    validate_formatted(&original, &formatted).unwrap();
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn width_target_wraps_long_signatures_and_expressions() {
    let parameters = (0..12)
        .map(|index| format!("parameter_{index}: Q<Bit>"))
        .collect::<Vec<_>>()
        .join(",");
    let source = format!(
        "unitary fn long_name({parameters})->Q<Bit>{{provider(parameter_0,parameter_1,parameter_2,parameter_3,parameter_4,parameter_5,parameter_6)}}"
    );
    let formatted = format_files(&files(&source)).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert!(
        text.lines().all(|line| line.chars().count() <= 100),
        "{text}"
    );
    assert_eq!(format_files(&formatted).unwrap(), formatted);
    let source = format!("unitary fn {}(q:Q<Bit>)->Q<Bit>{{q}}", "x".repeat(150));
    assert!(format_files(&files(&source)).is_ok());
}

#[test]
fn output_validation_rejects_token_comment_and_file_set_changes() {
    let original = files("/// Identity\nunitary fn identity(q:Q<Bit>)->Q<Bit>{/* keep */q}");
    for invalid in [
        files("/// Identity\nunitary fn identity(q:Q<Bit>)->Q<Bit>{/* keep */unknown}"),
        files("/// Identity\nunitary fn identity(q:Q<Bit>)->Q<Bit>{/* removed */q}"),
        files("unitary fn identity(q:Q<Bit>)->Q<Bit>{q}"),
        Files::new(),
        Files::from([("../escape.qli".into(), SOURCE.as_bytes().to_vec())]),
    ] {
        assert!(validate_formatted(&original, &invalid).is_err());
    }
}

#[test]
fn output_validation_rejects_line_ending_changes() {
    let lf = files(FORMATTED);
    let crlf_text = FORMATTED.replace('\n', "\r\n");
    let crlf = files(&crlf_text);
    let lf_then_crlf = files(&FORMATTED.replacen("    q\n", "    q\r\n", 1));
    let crlf_then_lf = files(&crlf_text.replacen("    q\r\n", "    q\n", 1));
    for (original, candidate) in [
        (&lf, &crlf),
        (&crlf, &lf),
        (&lf, &lf_then_crlf),
        (&crlf, &crlf_then_lf),
    ] {
        let error = validate_formatted(original, candidate).unwrap_err();
        assert!(error.message.contains("line endings"), "{error}");
    }
}

#[test]
fn output_validation_accepts_preserved_line_endings_inside_comments() {
    let source = format!("\r\n/* first\n   second */ {SOURCE}\n");
    let original = files(&source);
    let formatted = format_files(&original).unwrap();
    let expected = format!(
        "/* first\n   second */\r\n{}",
        FORMATTED.replace('\n', "\r\n")
    );
    assert_eq!(formatted, files(&expected));
    validate_formatted(&original, &original).unwrap();

    let comment_only = files("/* first\r\n   second */");
    let expected = files("/* first\r\n   second */\n");
    assert_eq!(format_files(&comment_only).unwrap(), expected);
    validate_formatted(&comment_only, &expected).unwrap();
}

#[test]
fn input_change_preflight_prevents_all_updates() {
    let root = root(&[("a.qli", SOURCE), ("b.qli", SOURCE)]);
    let original = Files::from([
        ("a.qli".into(), SOURCE.as_bytes().to_vec()),
        ("b.qli".into(), SOURCE.as_bytes().to_vec()),
    ]);
    let formatted = format_files(&original).unwrap();
    fs::write(root.path().join("b.qli"), format!("{SOURCE}\n")).unwrap();
    let failed = apply_files(root.path(), &original, &formatted).unwrap_err();
    assert_eq!(failed.diagnostic.id, "source_changed");
    assert!(failed.updated_files.is_empty());
    assert_eq!(
        fs::read_to_string(root.path().join("a.qli")).unwrap(),
        SOURCE
    );
}

#[cfg(unix)]
#[test]
fn atomic_application_preserves_permissions_and_rejects_symlinks() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = root(&[("library.qli", SOURCE)]);
    let path = root.path().join("library.qli");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    let original = files(SOURCE);
    let formatted = format_files(&original).unwrap();
    assert_eq!(
        apply_files(root.path(), &original, &formatted).unwrap(),
        ["library.qli"]
    );
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let target = root.path().join("target.qli");
    fs::rename(&path, &target).unwrap();
    symlink(&target, &path).unwrap();
    assert!(apply_files(root.path(), &formatted, &formatted).is_err());
    assert_eq!(fs::read(&target).unwrap(), formatted["library.qli"]);
    fs::create_dir(root.path().join("nested-real")).unwrap();
    fs::write(root.path().join("nested-real/a.qli"), SOURCE).unwrap();
    symlink(root.path().join("nested-real"), root.path().join("nested")).unwrap();
    let original = Files::from([("nested/a.qli".into(), SOURCE.as_bytes().to_vec())]);
    assert!(apply_files(root.path(), &original, &format_files(&original).unwrap()).is_err());
}

#[test]
fn diff_is_utf8_line_oriented_and_bounded() {
    let source = "// 雪\n".repeat(30_000);
    let original = files(&source);
    let formatted = files(&source.replace('雪', "雨"));
    let diff = diff(&original, &formatted);
    assert!(diff.len() <= 64 * 1024);
    assert!(diff.ends_with("... diff truncated ...\n"));
}

#[test]
fn diff_realigns_repeated_unchanged_lines_after_an_insertion() {
    let repeated = "// first\n// second\n".repeat(10_000);
    let original = files(&format!("// old top\n{repeated}// old bottom\n"));
    let formatted = files(&format!(
        "// new top\n// inserted\n{repeated}// new bottom\n"
    ));
    let changes = diff(&original, &formatted);
    assert!(changes.contains("+// new top\n+// inserted\n"), "{changes}");
    assert!(changes.contains("+// new bottom\n"), "{changes}");
    assert!(!changes.contains("// second"), "{changes}");
    assert!(!changes.contains("truncated"), "{changes}");
}

#[test]
fn check_keeps_distant_changes_after_large_shifts_of_repeated_lines() {
    let root = root(&[]);
    let comment = format!("// {}\n", "x".repeat(4096));
    let source = format!(
        "fn first(b:Bit)->Bit{{{}x}}\n{}fn last(b:Bit)->Bit{{b}}\n",
        "let x=b;".repeat(30),
        comment.repeat(32),
    );
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &["--check", "--format=json"],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let report: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics[0].id, "formatting_required");
    let result = report.result.unwrap();
    let diff = result["diff"].as_str().unwrap();
    assert!(diff.contains("+fn first(b: Bit) -> Bit {"));
    assert!(diff.contains("+fn last(b: Bit) -> Bit {"));
    assert!(!diff.contains("// "));
    assert!(!diff.contains("truncated"));
}

#[test]
fn mixed_line_endings_show_the_affected_line() {
    let original = files("// first\r\n// second\n");
    let formatted = format_files(&original).unwrap();
    let changes = diff(&original, &formatted);
    assert!(
        changes.contains("@@ -2,1 +2,1 @@\n-// second\n+// second\n\\ CRLF line ending\n"),
        "{changes}"
    );
}

#[test]
fn patch_and_file_list_modes_conflict_in_human_and_json_output() {
    let root = root(&[("main.qli", SOURCE)]);
    for (args, json) in [
        (vec!["--emit=diff", "-l"], false),
        (
            vec!["--files-with-diff", "--emit", "diff", "--format=json"],
            true,
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(root.path())
            .arg("main.qli")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let message = "--emit=diff cannot be combined with --files-with-diff.";
        if json {
            let report: Envelope = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report.diagnostics[0].category, "usage");
            assert_eq!(report.diagnostics[0].message, message);
            assert!(report.result.is_none());
        } else {
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr).contains(message));
        }
    }
    assert_eq!(
        fs::read_to_string(root.path().join("main.qli")).unwrap(),
        SOURCE
    );
}

#[test]
fn emitted_patches_replay_exactly_with_git_apply() {
    let large = format!(
        "{}fn f(b:Bit)->Bit{{b}}\r\n",
        "// a long comment for the diff\r\n".repeat(2500),
    );
    let distant = format!(
        "fn first(b:Bit)->Bit{{b}}\n{}fn last(b:Bit)->Bit{{b}}",
        "// matching context\n".repeat(12),
    );
    for (label, source, configure_lf) in [
        ("lf.qli", "fn f(b:Bit)->Bit{b}\n", false),
        ("whitespace.qli", "  \n", false),
        ("crlf.qli", "fn f(b:Bit)->Bit{b}\r\n", false),
        (
            "mixed.qli",
            "// first\r\n// second\nfn f(b:Bit)->Bit{b}\r\n",
            false,
        ),
        ("雪 with space.qli", "fn f(b:Bit)->Bit{b}", false),
        (
            "mixed\tpath.qli",
            "// first\n// second\r\nfn f(b:Bit)->Bit{b}",
            false,
        ),
        ("distant.qli", distant.as_str(), false),
        ("large.qli", large.as_str(), true),
    ] {
        let root = root(&[(label, source)]);
        let run = |options: &[&str]| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_qlifmt"));
            command.current_dir(root.path()).arg(label).args(options);
            if configure_lf {
                command.arg("--config-option=newline_style='lf'");
            }
            command.output().unwrap()
        };
        let candidate = run(&["--emit=stdout"]);
        assert!(candidate.status.success(), "{label} {candidate:?}");
        let patch = run(&["--emit=diff", "--color=always"]);
        assert!(patch.status.success(), "{label} {patch:?}");
        assert_eq!(
            fs::read(root.path().join(label)).unwrap(),
            source.as_bytes()
        );
        if configure_lf {
            assert!(patch.stdout.len() > 64 * 1024);
            let check = run(&["--check", "--color=never"]);
            assert_eq!(check.status.code(), Some(1));
            assert!(String::from_utf8_lossy(&check.stdout).contains("diff truncated"));
        }
        let check = run(&["--emit=diff", "--check", "--format=json"]);
        assert_eq!(check.status.code(), Some(1), "{label} {check:?}");
        let report: Envelope = serde_json::from_slice(&check.stdout).unwrap();
        assert_eq!(report.diagnostics[0].id, "formatting_required");
        let result = report.result.unwrap();
        assert_eq!(result["diff"].as_str().unwrap().as_bytes(), patch.stdout);
        assert_eq!(run(&["--emit=diff", "--check"]).stdout, patch.stdout);

        let mut git = Command::new("git")
            .current_dir(root.path())
            .args([
                "-c",
                "core.autocrlf=false",
                "apply",
                "--whitespace=nowarn",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        git.stdin.take().unwrap().write_all(&patch.stdout).unwrap();
        let applied = git.wait_with_output().unwrap();
        assert!(applied.status.success(), "{label} {applied:?}");
        assert_eq!(
            fs::read(root.path().join(label)).unwrap(),
            candidate.stdout,
            "{label}"
        );
        let clean = run(&["--emit=diff"]);
        assert!(
            clean.status.success() && clean.stdout.is_empty(),
            "{label} {clean:?}"
        );
    }
}

#[test]
fn parent_directory_input_matches_its_absolute_spelling() {
    let root = root(&[("library.qli", SOURCE)]);
    let child = root.path().join("child");
    fs::create_dir(&child).unwrap();
    let formatted = format_files(&files(SOURCE)).unwrap();
    fs::write(root.path().join("library.qli"), &formatted["library.qli"]).unwrap();
    let run = |path: &std::path::Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(&child)
            .arg(path)
            .args(["--check", "--format=json"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    assert_eq!(run(std::path::Path::new("..")), run(root.path()));
}

#[test]
fn empty_roots_and_json_metadata_do_not_claim_a_check() {
    let root = root(&[]);
    for args in [
        vec!["--help".into()],
        vec!["--version".into()],
        vec![root.path().as_os_str().to_owned()],
        vec![root.path().as_os_str().to_owned(), "--check".into()],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg("--format=json")
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(
            output.stdout.iter().filter(|byte| **byte == b'\n').count(),
            1
        );
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope.format, "qlifmt.result");
        assert_eq!(envelope.version, 1);
        if envelope.command == "fmt" {
            let result = envelope.result.unwrap();
            assert_eq!(result["source_count"], 0);
            assert_eq!(
                result["qleisli_check"],
                serde_json::json!({"status":"not_run", "reason":"no_sources"})
            );
            assert_eq!(result["tool"]["version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(result["tool"]["qleisli_version"], env!("CARGO_PKG_VERSION"));
        }
    }
}

#[test]
fn cli_rejects_repeated_unknown_and_conflicting_options() {
    for args in [
        vec![],
        vec![""],
        vec!["--check"],
        vec!["--help", "--version"],
        vec!["--version", "--check"],
        vec!["--help", "source"],
        vec!["source", "other", "--line-range=1:1"],
        vec!["-", "source"],
        vec!["-", "-"],
        vec!["-", "--style=unknown"],
        vec!["-", "--style=", "--format=json"],
        vec!["-", "--style"],
        vec!["-", "--style=legacy", "--style", "standard"],
        vec!["--version", "--style=standard"],
        vec!["source", "--check", "--check"],
        vec!["source", "--format=json", "--format=json"],
        vec!["source", "--unknown"],
        vec!["source", "--format=xml"],
    ] {
        let args: Vec<_> = args.into_iter().map(OsString::from).collect();
        let report = run(&args);
        assert_eq!(report.exit_code, 2, "{args:?}");
        assert_eq!(report.envelope.diagnostics[0].category, "usage");
        assert!(report.envelope.result.is_none());
    }
}

#[test]
fn configuration_precedence_reports_effective_settings_and_exact_file_identity() {
    let root = root(&[("nested/main.qli", "fn f(c:Bit,b:Bit)->Bit{if c {b}else{0}}")]);
    let config = b"style = 'legacy'\ntab_spaces = 2\nnewline_style = 'crlf'\nhard_tabs = true\nsingle_line_if_else_max_width = 30\n";
    fs::write(root.path().join("nested/.qlifmt.toml"), config).unwrap();
    fs::write(
        root.path().join("qlifmt.toml"),
        "this is deliberately invalid",
    )
    .unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap()
    };
    let defaults = cli(&["--print-config=default"]);
    assert!(defaults.status.success(), "{defaults:?}");
    assert!(
        String::from_utf8(defaults.stdout)
            .unwrap()
            .contains("style = \"standard\"")
    );
    let current = cli(&[
        "nested/main.qli",
        "--print-config=current",
        "--style=standard",
        "--config-option=tab_spaces=3",
        "--format=json",
    ]);
    assert!(current.status.success(), "{current:?}");
    let envelope: Envelope = serde_json::from_slice(&current.stdout).unwrap();
    assert_eq!(envelope.command, "fmt-config");
    let result = envelope.result.unwrap();
    let resolved = &result["format_config"];
    assert_eq!(resolved["settings"]["style"], "standard");
    assert_eq!(resolved["settings"]["tab_spaces"], 3);
    assert_eq!(resolved["origins"]["style"], "command_line");
    assert_eq!(resolved["origins"]["hard_tabs"], "file");
    assert_eq!(resolved["origins"]["max_width"], "default");
    assert_eq!(
        resolved["config_id"],
        digest_files(
            "qlifmt.configuration.v1",
            &Files::from([("qlifmt.toml".into(), config.to_vec())]),
        )
    );
    let formatted = cli(&[
        "nested/main.qli",
        "--style=standard",
        "--config-option=tab_spaces=3",
        "--emit=stdout",
    ]);
    assert!(formatted.status.success(), "{formatted:?}");
    assert_eq!(
        formatted.stdout,
        b"fn f(c: Bit, b: Bit) -> Bit {\r\n\tif c { b } else { 0 }\r\n}\r\n"
    );
    let minimal = cli(&[
        "nested/main.qli",
        "--print-config=minimal",
        "--style=standard",
    ]);
    assert!(minimal.status.success(), "{minimal:?}");
    let minimal = String::from_utf8(minimal.stdout).unwrap();
    assert!(minimal.contains("hard_tabs = true"));
    assert!(!minimal.lines().any(|line| line.starts_with("style = ")));
    assert!(!minimal.lines().any(|line| line.starts_with("max_width = ")));

    fs::write(root.path().join("nested/qlifmt.toml"), "").unwrap();
    for args in [
        vec!["nested/main.qli"],
        vec!["nested/main.qli", "--config=qlifmt.toml"],
        vec![
            "nested/main.qli",
            "--config=nested/qlifmt.toml",
            "--config-option=max_width=15",
        ],
        vec![
            "nested/main.qli",
            "--config=nested/qlifmt.toml",
            "--config-option=tab_spaces=4",
            "--config-option=tab_spaces=6",
        ],
    ] {
        let mut args = args;
        args.push("--format=json");
        let failed = cli(&args);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        let envelope: Envelope = serde_json::from_slice(&failed.stdout).unwrap();
        assert_eq!(envelope.diagnostics[0].id, "invalid_format_config");
        assert!(envelope.result.is_none());
    }
    assert_eq!(
        fs::read(root.path().join("nested/main.qli")).unwrap(),
        b"fn f(c:Bit,b:Bit)->Bit{if c {b}else{0}}"
    );
}

#[test]
fn explicit_files_are_captured_together_and_backups_keep_original_bytes() {
    let root = root(&[("a/one.qli", SOURCE), ("b/two.qli", "fn incomplete(")]);
    let run = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(root.path())
            .args(["b/two.qli", "a/one.qli"])
            .args(options)
            .output()
            .unwrap()
    };
    let first = root.path().join("a/one.qli");
    let second = root.path().join("b/two.qli");
    let backup = root.path().join("b/two.qli.bk");
    let failed = run(&["--backup"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert_eq!(fs::read(&first).unwrap(), SOURCE.as_bytes());
    assert!(!root.path().join("a/one.qli.bk").exists());
    fs::write(&second, SOURCE).unwrap();
    let listed = run(&["--files-with-diff"]);
    assert!(listed.status.success(), "{listed:?}");
    assert_eq!(listed.stdout, b"a/one.qli\nb/two.qli\n");
    let check = run(&["--check", "--files-with-diff", "--verbose"]);
    assert_eq!(check.status.code(), Some(1), "{check:?}");
    assert_eq!(check.stdout, listed.stdout);
    assert!(String::from_utf8_lossy(&check.stderr).contains("processed 2 source file(s)"));
    let patch = run(&["--emit=diff", "--color=always"]);
    assert!(patch.status.success(), "{patch:?}");
    assert!(patch.stdout.starts_with(b"--- a/a/one.qli"));
    assert_eq!(fs::read(&first).unwrap(), SOURCE.as_bytes());
    fs::write(&backup, b"preexisting").unwrap();
    let conflict = run(&["--backup"]);
    assert_eq!(conflict.status.code(), Some(1), "{conflict:?}");
    assert_eq!(fs::read(&first).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&backup).unwrap(), b"preexisting");
    fs::remove_file(&backup).unwrap();
    let applied = run(&["--backup", "--quiet"]);
    assert!(applied.status.success(), "{applied:?}");
    assert!(applied.stdout.is_empty());
    assert_eq!(fs::read(&first).unwrap(), FORMATTED.as_bytes());
    assert_eq!(fs::read(&second).unwrap(), FORMATTED.as_bytes());
    assert_eq!(
        fs::read(root.path().join("a/one.qli.bk")).unwrap(),
        SOURCE.as_bytes()
    );
    assert_eq!(fs::read(&backup).unwrap(), SOURCE.as_bytes());
    assert!(run(&["--backup"]).status.success());
}

#[test]
fn transforms_are_independent_opt_ins_and_keep_ineligible_tokens() {
    let root = root(&[]);
    let source = "#![no_implicit_prelude]\nuse std::gate::{z,x};\nfn id(b:Bit)->Bit{((b))}\n";
    let plain = buffer(root.path(), source.as_bytes(), &[]);
    assert!(plain.status.success(), "{plain:?}");
    let plain = String::from_utf8(plain.stdout).unwrap();
    assert!(plain.contains("{z, x}"));
    assert!(plain.contains("((b))"));
    for (setting, imports, result) in [
        ("reorder_imports=true", "{x, z}", "((b))"),
        ("remove_nested_parens=true", "{z, x}", "(b)"),
    ] {
        let output = buffer(
            root.path(),
            source.as_bytes(),
            &["--config-option", setting],
        );
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let formatted = String::from_utf8(output.stdout).unwrap();
        assert!(formatted.contains(imports), "{formatted}");
        assert!(
            formatted.contains(&format!("    {result}\n")),
            "{formatted}"
        );
        let again = buffer(
            root.path(),
            formatted.as_bytes(),
            &["--config-option", setting],
        );
        assert_eq!(again.stdout, formatted.as_bytes());
        assert!(again.stderr.is_empty(), "{again:?}");
    }
    let ineligible = b"#![no_implicit_prelude]\n/// Public gates\npub use std::gate::{z,x};\nfn id(b:Bit)->Bit{((/* retain */b))}\n";
    let output = buffer(
        root.path(),
        ineligible,
        &[
            "--config-option=reorder_imports=true",
            "--config-option=remove_nested_parens=true",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, buffer(root.path(), ineligible, &[]).stdout);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr)
            .matches("format_transform_skipped")
            .count(),
        2
    );
}

#[test]
fn token_transforms_are_quiet_when_no_rewrite_is_needed() {
    let root = root(&[]);
    let options = [
        "--config-option=remove_nested_parens=true",
        "--config-option=reorder_imports=true",
        "--config-option=match_block_trailing_comma=true",
        "--check",
        "--format=json",
    ];
    for source in [
        "fn f(b: Bit) -> Bit {\n    b\n}\n",
        "fn f(b: Bit) -> Bit {\n    (b)\n}\n",
        "pub use std::gate::{x, z};\nfn f(b: Bit) -> Bit {\n    b\n}\n",
        "fn f(a: Bit, b: Bit) -> (Bit, Bit) {\n    ((a), (b))\n}\n",
        "unitary fn f(s: Q<Bit>, q: Q<Bit>) -> Q<Bit> {\n    qif(s, q) {\n        0 => x,\n        1 => {\n            q\n        }\n    }\n}\n",
    ] {
        let formatted = buffer(root.path(), source.as_bytes(), &[]);
        assert!(formatted.status.success(), "{source:?} {formatted:?}");
        let checked = buffer(root.path(), &formatted.stdout, &options);
        assert!(checked.status.success(), "{source:?} {checked:?}");
        let envelope: Envelope = serde_json::from_slice(&checked.stdout).unwrap();
        assert!(envelope.diagnostics.is_empty(), "{source:?} {envelope:?}");
        assert_eq!(
            envelope.result.unwrap()["changed_files"],
            serde_json::json!([])
        );
    }

    let rewritten = buffer(root.path(), b"fn f(b:Bit)->Bit{(((b)))}", &options[..3]);
    assert!(rewritten.status.success(), "{rewritten:?}");
    assert_eq!(rewritten.stdout, b"fn f(b: Bit) -> Bit {\n    (b)\n}\n");
    let checked = buffer(root.path(), &rewritten.stdout, &options);
    assert!(checked.status.success(), "{checked:?}");
    let envelope: Envelope = serde_json::from_slice(&checked.stdout).unwrap();
    assert!(envelope.diagnostics.is_empty(), "{envelope:?}");
}

#[test]
fn editor_can_format_one_complete_statement_without_touching_its_function() {
    let root = root(&[]);
    let source = "fn f(b:Bit)->Bit{\r\nlet first=b;\r\nlet other=first;\nother\n}\n";
    let expected = "fn f(b:Bit)->Bit{\r\n    let first = b;\r\nlet other=first;\nother\n}\n";
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &["--line-range=2:2", "--edits", "--format=json"],
    );
    assert!(output.status.success(), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    let result = envelope.result.unwrap();
    assert_eq!(
        result["line_range"]["expanded"],
        serde_json::json!({"start":2,"end":2})
    );
    assert_eq!(result["formatted"], expected);
    let edit = &result["edits"][0];
    let mut candidate = source.to_owned();
    candidate.replace_range(
        edit["start"].as_u64().unwrap() as usize..edit["end"].as_u64().unwrap() as usize,
        edit["replacement"].as_str().unwrap(),
    );
    assert_eq!(candidate, expected);
}

#[test]
fn standard_layout_supports_call_record_chain_and_parameter_settings() {
    let root = root(&[]);
    let source = concat!(
        "struct R{first:Bit,second:Bit}\n",
        "fn take(first:Bit,second:Bit)->R{R{first:first,second:second}}\n",
        "fn use_record(record:R)->Bit{take(record.first,record.second).second}\n",
    );
    let options = [
        "--config-option=fn_call_width=20",
        "--config-option=fn_params_layout=\"vertical\"",
        "--config-option=struct_lit_width=40",
        "--config-option=chain_width=10",
    ];
    let output = buffer(root.path(), source.as_bytes(), &options);
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(
        text.contains("fn take(\n    first: Bit,\n    second: Bit\n) -> R"),
        "{text}"
    );
    assert!(
        text.contains("    R { first: first, second: second }"),
        "{text}"
    );
    assert!(text.contains("    take(\n"), "{text}");
    assert!(text.contains("        .first,\n"), "{text}");
    assert!(text.contains("        .second\n"), "{text}");
    let again = buffer(root.path(), &output.stdout, &options);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(again.stdout, output.stdout);
}

#[test]
fn record_literal_width_leaves_named_field_types_indented() {
    let root = root(&[]);
    let source = "enum E{A,B}\nstruct Record{first:E,second:E}\n\
                  fn make(e:E)->Record{Record{first:e,second:e}}\n";
    let output = buffer(
        root.path(),
        source.as_bytes(),
        &["--config-option=struct_lit_width=60"],
    );
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(
        text.contains("struct Record {\n    first: E,\n    second: E\n}\n"),
        "{text}"
    );
    assert!(
        text.contains("    Record { first: e, second: e }\n"),
        "{text}"
    );
}

#[test]
fn standard_places_ordinary_match_arms_and_preserves_typed_syntax() {
    let source = "enum Sign{Up,Down}\nfn pick(s:Sign)->Bit{match s{Sign::Up=>1,Sign::Down=>0}}";
    let original = files(source);
    let formatted = format_files(&original).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    assert!(
        text.contains("        Sign::Up => 1,\n        Sign::Down => 0\n"),
        "{text}"
    );
    validate_formatted(&original, &formatted).unwrap();
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn token_rewrites_respect_the_original_and_explicit_newline_conventions() {
    let root = root(&[]);
    let source = b"fn f(b:Bit)->Bit{(\r\n(b))}\n";
    let expected = "fn f(b: Bit) -> Bit {\n    (b)\n}\n";
    for (setting, newline) in [
        (None, "\r\n"),
        (Some("--config-option=newline_style='lf'"), "\n"),
    ] {
        let mut args = vec!["--config-option=remove_nested_parens=true"];
        args.extend(setting);
        let output = buffer(root.path(), source, &args);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected.replace('\n', newline).as_bytes());
    }
}

#[test]
fn token_rewrites_apply_size_limits_to_the_input_and_final_candidate() {
    let root = root(&[]);
    let source = b"enum E{A,B}\nfn f(e:E,b:Bit)->Bit{match e{E::A=>0,E::B=>{b}}}";
    let args = [
        "--config-option=match_block_trailing_comma=true",
        "--format=json",
    ];

    let mut padded = source.to_vec();
    padded.resize(FILE_BYTES as usize, b' ');
    let output = buffer(root.path(), &padded, &args);
    assert!(output.status.success(), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    let result = envelope.result.unwrap();
    let candidate = result["formatted"].as_str().unwrap();
    assert!(candidate.contains("        },\n    }"));
    assert!((candidate.len() as u64) < FILE_BYTES);

    let mut long_comment = b"/*".to_vec();
    long_comment.resize(FILE_BYTES as usize - 3 - source.len(), b'x');
    long_comment.extend(b"*/\n");
    long_comment.extend(source);
    assert_eq!(long_comment.len() as u64, FILE_BYTES);
    let output = buffer(root.path(), &long_comment, &args);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope.diagnostics[0].id, "format_candidate_limit");
    assert!(envelope.result.unwrap()["formatted"].is_null());
}

#[test]
fn block_arm_commas_are_opt_in_and_keep_qif_and_comments_untouched() {
    let root = root(&[]);
    let source = concat!(
        "enum E{A,B}\n",
        "fn choose(e:E,b:Bit)->Bit{match e{E::A=>0,E::B=>{b}}}\n",
        "fn with_comment(e:E,b:Bit)->Bit{match e{E::A=>0,E::B=>{b}/*keep*/}}\n",
        "unitary fn coherent(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{qmatch(s,q){0=>x,1=>{q}}}\n",
        "unitary fn fixed(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{qif(s,q){0=>x,1=>{q}}}\n",
    );
    let args = ["--config-option=match_block_trailing_comma=true"];
    let plain = buffer(root.path(), source.as_bytes(), &[]);
    let output = buffer(root.path(), source.as_bytes(), &args);
    assert!(plain.status.success(), "{plain:?}");
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert_eq!(text.matches("        },\n").count(), 2, "{text}");
    assert!(text.contains("        } /*keep*/\n"), "{text}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("format_transform_skipped"));
    let again = buffer(root.path(), &output.stdout, &args);
    assert_eq!(again.stdout, output.stdout);
}

#[test]
fn a_configuration_can_list_misformatted_files_during_apply() {
    let root = root(&[("one.qli", SOURCE), ("two.qli", FORMATTED)]);
    fs::write(
        root.path().join("qlifmt.toml"),
        "print_misformatted_file_names=true\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
        .current_dir(root.path())
        .arg(".")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"one.qli\n");
    assert_eq!(
        fs::read(root.path().join("one.qli")).unwrap(),
        FORMATTED.as_bytes()
    );
}

#[cfg(unix)]
#[test]
fn explicit_file_lists_reject_aliases_before_any_updates() {
    let root = root(&[("one.qli", SOURCE)]);
    fs::hard_link(root.path().join("one.qli"), root.path().join("alias.qli")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
        .current_dir(root.path())
        .args(["one.qli", "alias.qli", "--format=json", "--backup"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope.diagnostics[0].id, "input");
    assert_eq!(
        fs::read(root.path().join("one.qli")).unwrap(),
        SOURCE.as_bytes()
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

#[test]
fn disabled_formatting_keeps_layout_and_tokens_while_still_parsing() {
    let root = root(&[]);
    let options = [
        "--config-option=disable_all_formatting=true",
        "--config-option=newline_style=\"lf\"",
        "--config-option=remove_nested_parens=true",
    ];
    let source = b"fn f(b:Bit)->Bit{((b))}\r\n";
    let formatted = buffer(root.path(), source, &options);
    assert!(formatted.status.success(), "{formatted:?}");
    assert_eq!(formatted.stdout, source);
    assert!(formatted.stderr.is_empty());
    let invalid = buffer(root.path(), b"fn f(", &options);
    assert_eq!(invalid.status.code(), Some(1), "{invalid:?}");
    assert!(invalid.stdout.is_empty());
}

#[test]
fn format_range_keeps_a_preserved_separator_at_either_edge() {
    let root = root(&[]);
    let source = b"fn a(b: Bit) -> Bit {\n    b\n}\n\nfn c(b: Bit) -> Bit {\n    b\n}\n";
    for range in ["--line-range=1:4", "--line-range=4:7", "--line-range=4:4"] {
        let output = buffer(root.path(), source, &[range]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, source);
    }
}

#[test]
fn standard_preserves_a_paragraph_after_the_module_header() {
    let source = "#![no_implicit_prelude]\n\nuse std::gate::h;\n";
    assert_eq!(format_files(&files(source)).unwrap(), files(source));
}

#[test]
fn wrapped_arguments_keep_closure_parameters_together() {
    let root = root(&[]);
    let source = b"fn sample(b: Bit) -> Bit { combine(|left, right| join(left, right), a_long_second_argument(b)) }";
    let output = buffer(root.path(), source, &["--config-option=fn_call_width=52"]);
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(
        text.contains("combine(\n        |left, right| join(left, right),\n"),
        "{text}"
    );
}

#[test]
fn boundary_width_moves_the_return_type_with_the_opening_brace() {
    for length in [51, 52] {
        let name = "a".repeat(length);
        let source = format!("pub unitary fn {name}(q: Q<Bit>) -> Q<(Bit, Bit, Bit)> {{ q }}");
        let formatted = format_files(&files(&source)).unwrap();
        let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
        assert!(
            text.contains("\n        -> Q<(Bit, Bit, Bit)> {\n    q\n}"),
            "{text}"
        );
        assert_eq!(format_files(&formatted).unwrap(), formatted);
    }
}

#[test]
fn end_of_line_comments_stay_with_statements_fields_and_match_arms() {
    let source = concat!(
        "enum Choice { A, B }\n",
        "struct Pair { first: Bit, // field\nsecond: Bit }\n",
        "fn f(c: Choice, b: Bit) -> Bit { let v = not b; // statement\n",
        "match c { Choice::A => use_b(/* argument */ v, b), // arm\nChoice::B => v } }\n",
    );
    let formatted = format_files(&files(source)).unwrap();
    let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
    for fragment in [
        "first: Bit, // field",
        "let v = not b; // statement",
        "Choice::A => use_b(/* argument */ v, b), // arm",
    ] {
        assert!(text.contains(fragment), "{text}");
    }
    assert_eq!(format_files(&formatted).unwrap(), formatted);
}

#[test]
fn requires_and_its_first_predicate_start_together_on_a_continuation() {
    let root = root(&[]);
    let short = "fn f[const n: Nat](b: Bit) -> Bit requires n > 0 { b }";
    let wide = concat!(
        "fn longer_function_name[const n: Nat](b: Bit) -> Bit ",
        "requires n > 0, n <= 100, n + 2 < 200, n * 3 > 10 { b }",
    );
    let output = buffer(root.path(), short.as_bytes(), &[]);
    assert!(String::from_utf8_lossy(&output.stdout).contains("-> Bit requires n > 0 {\n"));
    let output = buffer(
        root.path(),
        wide.as_bytes(),
        &["--config-option=max_width=55"],
    );
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(text.contains("\n        requires n > 0,"), "{text}");
    assert!(
        text.contains("\n        n ") && text.contains(" {\n    b\n"),
        "{text}"
    );
}

#[test]
fn signature_uses_the_printed_width_at_a_comparison_boundary() {
    let root = root(&[]);
    for operator in [">", "<", ">=", "<="] {
        let header = format!("fn f[const n: Nat](b: Bit) -> Bit requires n {operator} 0 {{");
        let source = format!("{header} b }}");
        let width = header.chars().count();
        let exact = format!("--config-option=max_width={width}");
        let narrow = format!("--config-option=max_width={}", width - 1);
        let output = buffer(root.path(), source.as_bytes(), &[&exact]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{header}\n    b\n}}\n")
        );

        let output = buffer(root.path(), source.as_bytes(), &[&narrow]);
        assert!(output.status.success(), "{output:?}");
        let formatted = std::str::from_utf8(&output.stdout).unwrap();
        assert!(formatted.contains(&format!("\n        requires n {operator} 0 {{\n")));
        assert!(formatted.lines().all(|line| line.chars().count() < width));
        assert_eq!(
            buffer(root.path(), &output.stdout, &[&narrow]).stdout,
            output.stdout
        );
    }
}

#[test]
fn nested_argument_blocks_use_one_body_indentation() {
    for (source, expected) in [
        (
            "pub unitary fn f(q: Q<Bits<0>>) -> Unit { finish(basis q as _ { () }) }",
            "finish(basis q as _ {\n        ()\n    })",
        ),
        (
            "pub observe fn f(b: Bit, q: Q<Bit>) -> Bit { measure_z(if b { x(q) } else { q }) }",
            "measure_z(if b {\n        x(q)\n    } else {\n        q\n    })",
        ),
        (
            "pub fn f(b: Bit) -> (Bit, Bit) { (if b { 1 } else { 0 }, b) }",
            "(if b {\n        1\n    } else {\n        0\n    }, b)",
        ),
    ] {
        let formatted = format_files(&files(source)).unwrap();
        let text = std::str::from_utf8(&formatted["library.qli"]).unwrap();
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn compact_expressions_support_calls_tuples_negation_and_an_opt_in_function_body() {
    let root = root(&[]);
    let options = [
        "--config-option=single_line_if_else_max_width=80",
        "--config-option=single_line_fn_max_width=35",
    ];
    let source = concat!(
        "classical fn copy(value: Bit) -> Bit { value }\n",
        "fn f(b: Bit) -> (Bit, Bit) { let next = if b { copy(b) } else { not b }; if b { (next, b) } else { (b, next) } }",
    );
    let output = buffer(root.path(), source.as_bytes(), &options);
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(
        text.contains("classical fn copy(value: Bit) -> Bit { value }"),
        "{text}"
    );
    assert!(text.contains("if b { copy(b) } else { not b }"), "{text}");
    assert!(
        text.contains("if b { (next, b) } else { (b, next) }"),
        "{text}"
    );
    assert_eq!(
        buffer(root.path(), &output.stdout, &options).stdout,
        output.stdout
    );
}

#[test]
fn trailing_block_comments_end_the_statement_line() {
    let source = concat!(
        "pub fn c1(b: Bit) -> Bit { /* why */ b }\n",
        "pub fn second(b: Bit) -> Bit { let x = b; /* after */ let y = x; y }\n",
        "pub fn third(b: Bit) -> Bit { if b { /* t */ b } else { /* e */ b } }\n",
        "pub fn chain(b: Bit) -> Bit { /* first */ /* second */ b }\n",
        "pub fn a_function_with_a_rather_long_name_to_fill(first_parameter: Bit) -> Bit { /* explanatory comment */ first_parameter }\n",
    );
    let root = root(&[]);
    let first = buffer(root.path(), source.as_bytes(), &[]);
    assert!(first.status.success(), "{first:?}");
    let text = std::str::from_utf8(&first.stdout).unwrap();
    for expected in [
        "{ /* why */\n    b",
        "; /* after */\n    let y",
        "{ /* t */\n        b",
        "{ /* e */\n        b",
        "{ /* first */ /* second */\n    b",
        "/* explanatory comment */\n    first_parameter",
    ] {
        assert!(text.contains(expected), "{text}");
    }
    let second = buffer(root.path(), &first.stdout, &[]);
    assert!(second.status.success(), "{second:?}");
    assert_eq!(second.stdout, first.stdout);
}

#[test]
fn compact_function_width_includes_spaces_around_angle_comparisons() {
    let root = root(&[]);
    for comparator in ["<", ">"] {
        let body = format!("{{ if static n {comparator} m {{ b }} else {{ b }} }}");
        let source = format!("pub fn p[const n: Nat, const m: Nat](b: Bit) -> Bit {body}\n");
        for width in [body.len() - 1, body.len()] {
            let config = format!("--config-option=single_line_fn_max_width={width}");
            let first = buffer(root.path(), source.as_bytes(), &[&config]);
            assert!(first.status.success(), "{first:?}");
            let text = std::str::from_utf8(&first.stdout).unwrap();
            assert_eq!(text.contains(&body), width == body.len(), "{text}");
            assert_eq!(
                buffer(root.path(), &first.stdout, &[&config]).stdout,
                first.stdout
            );
        }
    }
}

#[test]
fn wrapped_inline_comments_are_stable_after_one_write_in_both_styles() {
    for style in ["--style=standard", "--style=legacy"] {
        let input = format!(
            "fn f(b: Bit) -> Bit {{\n    let x = /* {} */ b;\n    x\n}}\n",
            "c".repeat(84)
        );
        let dir = root(&[("wrapped.qli", &input)]);
        let path = dir.path().join("wrapped.qli");
        let write = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(&path)
            .arg(style)
            .output()
            .unwrap();
        assert!(write.status.success(), "{write:?}");
        let first = fs::read_to_string(&path).unwrap();
        assert!(first.contains("*/\n    b;"), "{first}");
        let check = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(&path)
            .args([style, "--check"])
            .output()
            .unwrap();
        assert!(check.status.success(), "{check:?}");
        assert_eq!(fs::read_to_string(path).unwrap(), first);
    }
}

#[test]
fn indentation_expansion_is_bounded_during_full_and_range_layout() {
    let dir = root(&[]);
    let source = format!(
        "fn f(b: Bit) -> Bit {{\n{}{}b{}\n}}\n",
        "g(\n".repeat(62),
        "//\n".repeat(3000),
        ")".repeat(62)
    );
    for selection in [None, Some("--line-range=1:1")] {
        let mut args = vec!["--format=json", "--config-option=tab_spaces=16"];
        args.extend(selection);
        let output = buffer(dir.path(), source.as_bytes(), &args);
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(1));
        let failure = &envelope.diagnostics[0];
        assert_eq!(failure.id, "format_candidate_limit", "{failure:?}");
        // Stop at the first fragment that will not fit, not after all 3000 lines.
        let attempted = failure
            .message
            .split(" is ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        assert!(
            (FILE_BYTES + 1..=FILE_BYTES + 16).contains(&attempted),
            "{failure:?}"
        );
        assert!(envelope.result.unwrap()["formatted"].is_null());
    }
}

#[cfg(unix)]
#[test]
fn write_preflight_refuses_linked_and_read_only_inputs_before_any_effects() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    for linked in [false, true] {
        let dir = root(&[("a.qli", SOURCE), ("z.qli", SOURCE)]);
        let path = dir.path().join("z.qli");
        if linked {
            fs::hard_link(&path, dir.path().join("alias")).unwrap();
        } else {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        }
        let identity = fs::metadata(&path).unwrap().ino();
        let output = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .arg(dir.path())
            .args(["--backup", "--format=json"])
            .output()
            .unwrap();
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(envelope.diagnostics[0].id, "format_write");
        assert_eq!(
            envelope.result.unwrap()["updated_files"],
            serde_json::json!([])
        );
        assert_eq!(fs::metadata(&path).unwrap().ino(), identity);
        for name in ["a.qli", "z.qli"] {
            assert_eq!(fs::read_to_string(dir.path().join(name)).unwrap(), SOURCE);
            assert!(!dir.path().join(format!("{name}.bk")).exists());
        }
    }
}

#[test]
fn inline_comments_before_clauses_and_list_elements_stabilize_after_one_write() {
    let first = format!(
        "fn f[const U: Op<Bit>](q: Q<Bit>) -> Q<Bit> /* {} */ requires Applicable(U) {{\n    U(q)\n}}\n",
        "c".repeat(40)
    );
    let second = format!(
        "observe fn main(message: Bit, left: Q<Bit>, right: Q<Bit>) -> (Bit, (Bit, Bit)) {{\n    (message, measure(left, /* {} */ right))\n}}\n",
        "c".repeat(59)
    );
    let dir = root(&[("a.qli", &first), ("b.qli", &second)]);
    for args in [vec!["."], vec![".", "--check"]] {
        let result = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    assert!(
        fs::read_to_string(dir.path().join("a.qli"))
            .unwrap()
            .contains("\n        requires Applicable(U)")
    );
}

#[cfg(unix)]
#[test]
fn explicit_config_resolves_parent_alias_but_refuses_leaf_alias() {
    let dir = root(&[
        ("src/a.qli", SOURCE),
        ("real/style.toml", "tab_spaces = 2\n"),
    ]);
    std::os::unix::fs::symlink("real", dir.path().join("alias")).unwrap();
    std::os::unix::fs::symlink("style.toml", dir.path().join("real/leaf")).unwrap();
    let format = |path: &str| {
        Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(dir.path())
            .args(["src", "--config", path])
            .output()
            .unwrap()
    };
    assert!(format("alias/style.toml").status.success());
    assert!(
        fs::read_to_string(dir.path().join("src/a.qli"))
            .unwrap()
            .contains("\n  q\n")
    );
    assert!(!format("alias/leaf").status.success());
}

#[test]
fn external_paths_survive_layout_and_validation() {
    let input = files(concat!(
        "//! λ @literal\r\n#![no_implicit_prelude]\r\n",
        "/// Export @a::m::f.\r\npub use@a::{m::f,m::Y};\r\n",
        "use {@a::m::x,@b::n::z};\r\n",
        "pub unitary fn pass(q:Q<@a::m::Y>)->Q<@a::m::Y>{",
        "/* @ignored /* @ */ */@a::m::f(@ /* λ */ b::n::g(q))}",
    ));
    for style in [FormatStyle::Standard, FormatStyle::Legacy] {
        let output = format_files_with_style(&input, style).unwrap();
        validate_formatted(&input, &output).unwrap();
        let text = std::str::from_utf8(&output["library.qli"]).unwrap();
        for fragment in [
            "//! λ @literal",
            "/// Export @a::m::f.",
            "pub use @a::",
            "@a::m::x",
            "@b::n::z",
            "Q<@a::m::Y>",
            "/* @ignored /* @ */ */",
            "@a::m::f(",
            "@ /* λ */ b::n::g(q)",
        ] {
            assert!(text.contains(fragment), "{text}");
        }
        assert_eq!(format_files_with_style(&output, style).unwrap(), output);
        assert!(validate_formatted(&input, &files(&text.replace("@a::", "a::"))).is_err());
    }
}

#[test]
fn misplaced_external_markers_are_parse_errors() {
    for source in [
        "fn @a() -> Bit { 1 }",
        "fn f() -> Bit { @a }",
        "fn f() -> Bit { @fn::m::x() }",
        "fn f() -> Bit { local::@a::m::x() }",
        "use @a::{@b::m::x};",
        "use @a::m::@b;",
        "use @@a::m::x;",
        "use @_::m::x;",
    ] {
        let error = format_files(&files(source)).unwrap_err();
        assert_eq!(error.id, "parse", "{source}");
        let location = error.primary.unwrap();
        assert_eq!(&source[location.start..location.end], "@", "{source}");
    }
}
