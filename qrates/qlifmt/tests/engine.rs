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
    let legacy = format_files(&original).unwrap();
    assert_ne!(legacy, formatted);
    assert_eq!(
        format_files_with_style(&original, FormatStyle::Legacy).unwrap(),
        legacy
    );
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
    assert!(text.contains("use std::gate::{\n    z,\n    /* retained λ */\n    x\n};"));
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
    assert_eq!(result["style"], "legacy");
    assert!(result["diff"].as_str().unwrap().starts_with("--- a/stdin.qli\n"));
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
    assert_eq!(envelope.result.unwrap()["formatted"], serde_json::Value::Null);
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
fn mixed_line_endings_show_the_affected_line() {
    let original = files("// first\r\n// second\n");
    let formatted = format_files(&original).unwrap();
    let changes = diff(&original, &formatted);
    assert!(changes.contains("@@ -2,1 +2,1 @@\n-// second\n+// second\n\\ CRLF line ending\n"), "{changes}");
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
            .output().unwrap();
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
            assert_eq!(result["tool"]["qleisli_version"], "0.3.0");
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
        vec!["source", "other"],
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
