#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use qlirgo_tools::snapshot::{Files, digest_files, digest_path};
use serde_json::{Value, json};

fn quote(path: &Path) -> String {
    format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"))
}

fn copy_executable(source: &str, destination: &Path) {
    // Other tests fork concurrently. Keep the writable descriptor in a separate
    // process so Linux cannot see a pending writer when the fixture starts.
    let status = Command::new("/bin/cp")
        .arg(source)
        .arg(destination)
        .status()
        .unwrap();
    assert!(
        status.success(),
        "copy to {}: {status}",
        destination.display()
    );
}

fn empty_qrate(root: &Path) {
    for name in ["src", "tests", "docs"] {
        fs::create_dir(root.join(name)).unwrap();
    }
    fs::write(root.join("Qlirgo.toml"), "schema-version=2\n[qrate]\nname=\"example\"\nversion=\"0.1.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n").unwrap();
}

#[test]
fn explicit_sibling_and_path_selection_share_the_same_captured_object_contract() {
    for selection in ["explicit", "sibling", "PATH"] {
        let root = tempfile::tempdir().unwrap();
        empty_qrate(root.path());
        let host = root.path().join("host");
        let tools = if selection == "sibling" {
            host.clone()
        } else {
            root.path().join("tools")
        };
        fs::create_dir(&host).unwrap();
        if tools != host {
            fs::create_dir(&tools).unwrap();
        }
        let qlirgo = host.join("qlirgo");
        copy_executable(env!("CARGO_BIN_EXE_qlirgo"), &qlirgo);
        for (name, binary) in [
            ("qlilint", env!("CARGO_BIN_EXE_qlilint")),
            ("qlifmt", env!("CARGO_BIN_EXE_qlifmt")),
            ("qlidoc", env!("CARGO_BIN_EXE_qlidoc")),
        ] {
            copy_executable(binary, &tools.join(name));
            let target = format!("{name}.binary");
            fs::rename(tools.join(name), tools.join(&target)).unwrap();
            symlink(target, tools.join(name)).unwrap();
        }
        for (operation, name) in [("lint", "qlilint"), ("fmt", "qlifmt"), ("doc", "qlidoc")] {
            let mut command = Command::new(&qlirgo);
            command
                .current_dir(root.path())
                .arg(operation)
                .arg("--format=json");
            if selection == "explicit" {
                command.arg(format!("--{name}={}", tools.join(name).display()));
            }
            if selection == "PATH" {
                command.env("PATH", &tools);
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{selection}/{operation}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                report["result"]["tool"]["executable_sha256"],
                digest_path(&tools.join(name)).unwrap()
            );
            assert_eq!(
                report["result"]["orchestrator"]["executable_sha256"],
                digest_path(&qlirgo).unwrap()
            );
        }
    }
}

#[test]
fn replacing_the_host_path_never_reports_the_replacement_digest() {
    let root = tempfile::tempdir().unwrap();
    let sources = root.path().join("src");
    fs::create_dir(&sources).unwrap();
    let qlirgo = root.path().join("qlirgo");
    let original = root.path().join("running-qlirgo");
    copy_executable(env!("CARGO_BIN_EXE_qlirgo"), &qlirgo);
    let expected = digest_path(&qlirgo).unwrap();
    let tool = root.path().join("tool");
    let response = root.path().join("response.json");
    fs::write(
        &tool,
        format!(
            "#!/bin/sh\n/bin/mv {} {}\n/bin/cp /usr/bin/true {}\n/bin/cat {}\n",
            quote(&qlirgo),
            quote(&original),
            quote(&qlirgo),
            quote(&response)
        ),
    )
    .unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    let report = json!({"format":"qlilint.result","version":1,"command":"lint","outcome":"ok","diagnostics":[],"result":{
        "source_count":0,"source_id":digest_files("qleisli.source.v1", &Files::new()),
        "qleisli_check":{"status":"not_run","reason":"no_sources"},
        "tool":{"name":"qlilint","version":qlirgo_tools::VERSION,"executable_sha256":digest_path(&tool).unwrap(),"qleisli_version":qlirgo_tools::QLEISLI_VERSION,"profile":"finite-v0"}}});
    fs::write(&response, serde_json::to_vec(&report).unwrap()).unwrap();
    let output = Command::new(&qlirgo)
        .arg("lint")
        .arg(&sources)
        .arg(format!("--qlilint={}", tool.display()))
        .arg("--format=json")
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    #[cfg(target_os = "linux")]
    {
        assert!(output.status.success());
        assert_eq!(
            result["result"]["orchestrator"]["executable_sha256"],
            expected
        );
    }
    #[cfg(target_os = "macos")]
    {
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(result["diagnostics"][0]["id"], "tool_identity");
        assert!(result["result"].is_null());
    }
    assert_eq!(digest_path(&original).unwrap(), expected);
    assert_ne!(digest_path(&qlirgo).unwrap(), expected);
}

#[cfg(target_os = "macos")]
#[test]
fn a_rejected_host_identity_prevents_an_otherwise_valid_format_write() {
    let root = tempfile::tempdir().unwrap();
    let sources = root.path().join("src");
    fs::create_dir(&sources).unwrap();
    let original_bytes = b"pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    fs::write(sources.join("module.qli"), original_bytes).unwrap();
    let inputs = Files::from([("module.qli".into(), original_bytes.to_vec())]);
    let formatted = qlirgo_tools::qlifmt_engine::format_files(&inputs).unwrap();
    assert_ne!(inputs, formatted);
    let candidate = root.path().join("formatted.qli");
    fs::write(&candidate, &formatted["module.qli"]).unwrap();

    let qlirgo = root.path().join("qlirgo");
    copy_executable(env!("CARGO_BIN_EXE_qlirgo"), &qlirgo);
    let tool = root.path().join("formatter");
    let response = root.path().join("response.json");
    fs::write(&tool, format!(
        "#!/bin/sh\n/bin/cp {} \"$1/module.qli\"\n/bin/mv {} {}\n/bin/cp /usr/bin/true {}\n/bin/cat {}\n",
        quote(&candidate), quote(&qlirgo), quote(&root.path().join("running-qlirgo")),
        quote(&qlirgo), quote(&response),
    )).unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(&response, serde_json::to_vec(&json!({
        "format":"qlifmt.result","version":1,"command":"fmt","outcome":"ok","diagnostics":[],
        "result":{
            "source_count":1,"source_id":digest_files("qleisli.source.v1", &inputs),
            "qleisli_check":{"status":"not_run","reason":"syntax_only"},
            "tool":{"name":"qlifmt","version":qlirgo_tools::VERSION,
                "executable_sha256":digest_path(&tool).unwrap(),"qleisli_version":qlirgo_tools::QLEISLI_VERSION,"profile":"finite-v0"},
            "formatted_source_id":digest_files("qleisli.source.v1", &formatted),
            "changed_files":["module.qli"],"updated_files":["module.qli"],"check":false,"diff":""
        }
    })).unwrap()).unwrap();
    let output = Command::new(qlirgo)
        .arg("fmt")
        .arg(&sources)
        .arg(format!("--qlifmt={}", tool.display()))
        .arg("--format=json")
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(report["diagnostics"][0]["id"], "tool_identity");
    assert!(report["result"].is_null());
    assert_eq!(
        fs::read(sources.join("module.qli")).unwrap(),
        original_bytes
    );
}

fn marker_tool(path: &Path, marker: &Path, name: &str) {
    fs::write(
        path,
        format!(
            "#!/bin/sh\nprintf '%s' {name} > {}\nexit 3\n",
            quote(marker)
        ),
    )
    .unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn automatic_lookup_skips_empty_and_relative_search_paths() {
    use std::os::unix::process::CommandExt;

    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    empty_qrate(root);
    for dir in ["host", "bin", "absolute"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    let host = root.join("host/qlirgo");
    copy_executable(env!("CARGO_BIN_EXE_qlirgo"), &host);
    let marker = root.join("picked");
    for (command, name) in [("fmt", "qlifmt"), ("lint", "qlilint"), ("doc", "qlidoc")] {
        marker_tool(&root.join(name), &marker, "cwd");
        marker_tool(&root.join("bin").join(name), &marker, "relative");
        let invoke = |explicit: bool| {
            let mut cli = Command::new(&host);
            cli.arg0("qlirgo")
                .current_dir(root)
                .env(
                    "PATH",
                    format!(":.:bin::{}:", root.join("absolute").display()),
                )
                .args([command, "--format=json"]);
            if explicit {
                cli.arg(format!("--{name}=./{name}"));
            }
            let output = cli.output().unwrap();
            serde_json::from_slice::<Value>(&output.stdout).unwrap()
        };
        let missing = invoke(false);
        assert_eq!(missing["diagnostics"][0]["id"], "tool_missing", "{missing}");
        assert!(!marker.exists());
        marker_tool(&root.join("absolute").join(name), &marker, "absolute");
        invoke(false);
        assert_eq!(fs::read_to_string(&marker).unwrap(), "absolute");
        invoke(true);
        assert_eq!(fs::read_to_string(&marker).unwrap(), "cwd");
        fs::remove_file(&marker).unwrap();
    }
}

#[test]
fn a_symlink_launch_uses_bundle_then_verified_launch_directory() {
    let root = tempfile::tempdir().unwrap();
    let bundle = root.path().join("bundle");
    let launch = root.path().join("launch");
    fs::create_dir(&bundle).unwrap();
    fs::create_dir(&launch).unwrap();
    empty_qrate(root.path());
    copy_executable(env!("CARGO_BIN_EXE_qlirgo"), &bundle.join("qlirgo"));
    symlink("../bundle/qlirgo", launch.join("qlirgo")).unwrap();
    let marker = root.path().join("picked");
    let run = |expected| {
        let output = Command::new(launch.join("qlirgo"))
            .current_dir(root.path())
            .env("PATH", "/usr/bin:/bin")
            .args(["fmt", "--check", "--format=json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(fs::read_to_string(&marker).as_deref().unwrap(), expected);
        fs::remove_file(&marker).unwrap();
    };
    marker_tool(&launch.join("qlifmt"), &marker, "launch");
    run("launch");
    marker_tool(&bundle.join("qlifmt"), &marker, "bundle");
    run("bundle");
}

#[test]
fn interruption_stops_the_tool_group_and_removes_all_private_stages() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    for args in [
        &["fmt", "--check", "--format=json", "--qlifmt=./slow"][..],
        &["doc", "--format=json", "--qlidoc=./slow"][..],
    ] {
        for signal in [Signal::INT, Signal::TERM] {
            let root = tempfile::tempdir().unwrap();
            empty_qrate(root.path());
            let scratch = root.path().join("scratch");
            fs::create_dir(&scratch).unwrap();
            let ready = root.path().join("ready");
            let tool = root.path().join("slow");
            fs::write(
                &tool,
                format!(
                    r#"#!/bin/sh
mkdir "$TMPDIR/qlirgo-snapshot-child"
echo source > "$TMPDIR/qlirgo-snapshot-child/source.qli"
sleep 60 &
printf '%s' "$!" > {}
wait
"#,
                    quote(&ready)
                ),
            )
            .unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
            let mut child = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
                .current_dir(root.path())
                .env("TMPDIR", &scratch)
                .args(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            let pid = loop {
                if let Some(pid) = fs::read_to_string(&ready).ok().filter(|s| !s.is_empty()) {
                    break pid;
                }
                assert!(child.try_wait().unwrap().is_none() && Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            };
            kill_process(Pid::from_child(&child), signal).unwrap();
            let started = Instant::now();
            let output = child.wait_with_output().unwrap();
            assert!(started.elapsed() < Duration::from_secs(5));
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["diagnostics"][0]["id"], "tool_execution", "{report}");
            assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
            loop {
                let state = Command::new("ps")
                    .args(["-p", &pid, "-o", "stat="])
                    .output()
                    .unwrap();
                let status = String::from_utf8_lossy(&state.stdout);
                if status.trim().is_empty() || status.trim().starts_with('Z') {
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "descendant {pid} survived"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}
