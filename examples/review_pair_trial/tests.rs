//! Synthetic data for the offline reviewer. No real qualification is issued.
use super::*;
use qlirgo_tools::{PROFILE, VERSION};
use serde_json::{Value, json};

const HOST: &str = "x86_64-unknown-linux-gnu";

fn store(root: &Path, name: &str, value: &Value) -> String {
    let bytes = serde_json::to_vec(value).unwrap();
    fs::write(root.join(name), &bytes).unwrap();
    digest(&bytes)
}

fn identity(name: &str) -> Value {
    json!({"sha256":digest(name.as_bytes()),"bytes":name.len()})
}

// Construct the serialized subject independently of the trial implementation.
fn packet(root: &Path) -> (Value, Value) {
    let std = digest(b"stdlib");
    let upstream = digest(b"upstream build");
    let companion = digest(b"companion build");
    let mut declaration = json!({
        "format":"qlirgo.pair-compatibility","schema":1,
        "qleisli_version":VERSION,"qlirgo_version":VERSION,"profile":PROFILE,
        "edition":"2026","qrate_schema":2,"std_content_id":std,
        "support_crate_sha256":identity("support")["sha256"],
        "native":{"request":"QLR1","response":"qleisli.native-result 4"},
        "rinfty":{"format":"rinfty-sparse-v1","read":["word_u64","wide_gmp"],
            "write":"wide_gmp","max_wire_bytes":262144,"max_terms":4096,"max_exponent":1000000}
    });
    if matches!(VERSION, "0.3.3" | "0.3.4" | "0.3.5" | "0.3.6") {
        declaration["schema"] = json!(2);
        declaration["runtime"] = json!({
            "finite_matrix":{"format":"qleisli.finite-matrix","domain":"rinfty-dyadic",
                "read":[2],"write":2,"max_dimension":256},
            "gmp":"static","tooling_requires_gmp":false
        });
    }
    let compatibility = store(root, "compatibility.json", &declaration);
    let snapshot = json!({
        "schema":2,"route":"candidate","target":HOST,"companion_target":HOST,"os_abi":"test",
        "issued_at":100,"expires_at":200,"product_version":VERSION,"profile":PROFILE,
        "edition":"2026","qrate_schema":2,"compatibility_id":compatibility,"std_content_id":std,
        "upstream_asset":identity("upstream"),"companion_asset":identity("companion"),
        "support_crate":identity("support"),"executables":{
            "qleisli":identity("qleisli"),"kernel":identity("qleisli-kernel"),"qlirgo":identity("qlirgo"),
            "qlilint":identity("qlilint"),"qlifmt":identity("qlifmt"),"qlidoc":identity("qlidoc")},
        "test_scope":{"stage":"candidate","trust_root_id":digest(b"root"),"time_source_id":digest(b"time"),
            "upstream_build_id":upstream,"companion_build_id":companion,"max_offline_seconds":15}
    });
    let input = store(root, "snapshot.json", &snapshot);
    let revocations = store(
        root,
        "revocations.json",
        &json!({
            "schema":1,"target":HOST,"companion_target":HOST,"route":"candidate",
            "issued_at":101,"expires_at":180,"revoked":[]
        }),
    );
    let subject = json!({
        "stage":"candidate","input_id":input,
        "upstream_id":digest(json!(["qlirgo.trial.upstream.v1",VERSION,HOST,"test",upstream,
            identity("upstream"),identity("qleisli"),identity("qleisli-kernel"),null,std,PROFILE,
            "2026",2]).to_string().as_bytes()),
        "companion_id":digest(json!(["qlirgo.trial.companion.v1","candidate",HOST,companion,
            identity("companion"),identity("support"),compatibility,identity("qlirgo"),
            identity("qlilint"),identity("qlifmt"),identity("qlidoc")]).to_string().as_bytes())
    });
    let mut review = json!({
        "schema":1,"product_version":VERSION,"stage":"candidate","route":"candidate",
        "target":HOST,"companion_target":HOST,"os_abi":"test","snapshot_sha256":input,
        "revocations_sha256":revocations,"max_offline_seconds":15
    });
    let first = pass(root, &subject, &review, "online", json!("online"), 110);
    let second = pass(
        root,
        &subject,
        &review,
        "fresh-offline",
        json!("fresh_offline"),
        120,
    );
    review["review"] =
        json!({"kind":"draft","online":first,"fresh_offline":second,"issued_at":130});
    (review, subject)
}

fn pass(root: &Path, subject: &Value, review: &Value, name: &str, run: Value, time: u64) -> Value {
    let names = [
        "qleisli-kernel",
        "qleisli",
        "qlirgo",
        "qlilint",
        "qlifmt",
        "qlidoc",
    ];
    let files =
        names.map(|name| json!({"path":format!("/test/{name}"),"sha256":digest(name.as_bytes())}));
    let tool = |name: &str| json!({"executable_sha256":digest(name.as_bytes())});
    let q = json!({
        "route":"candidate","upstream_target":HOST,"companion_target":HOST,
        "snapshot_sha256":review["snapshot_sha256"], "revocations_sha256":review["revocations_sha256"],
        "compatibility_sha256":digest(&read(root,"compatibility.json").unwrap()),
        "declared_rinfty_write_profile":"wide_gmp","revocations_as_of":101,"verification_time":time,
        "checker_sha256":files[0]["sha256"],"native_requests":1,"components":files,"checker_path":files[0]["path"]
    });
    let input = digest(b"first qrate");
    let doctor = store(
        root,
        &format!("{name}-doctor.json"),
        &json!({
            "qualification":q,"tool":tool("qlirgo"),
            "checks":(["qlilint","qlifmt","qlidoc","native_checker"].map(|name|
                json!({"name":name,"tool":tool(name),"status":"ready"})))
        }),
    );
    let check = store(
        root,
        &format!("{name}-check.json"),
        &json!({
            "qualification":q,"input_id":input,"source_count":1,"qleisli_check":{"status":"passed"},
            "native_decisions":{"complete":true,"requests_checked":1,"checker_paths":[files[0]["path"]]}
        }),
    );
    let environment = digest(name.as_bytes());
    let receipt = store(
        root,
        &format!("{name}-receipt.json"),
        &json!({
            "schema":1,"subject":subject,"run":run,"environment_id":environment,
            "revocations_sha256":review["revocations_sha256"],"revocations_as_of":101,
            "acquired_at":time-1,"verified_at":time,"qrate_input_id":input,
            "doctor_sha256":doctor,"check_sha256":check
        }),
    );
    json!({"environment_id":environment,"acquired_at":time-1,"verified_at":time,"receipt_sha256":receipt})
}

fn run(root: &Path, request: &Value) -> Result<Vec<u8>> {
    review(root, &store(root, "review.json", request))
}

#[test]
fn draft_and_replay_keep_exact_bytes_and_require_three_environments() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (mut input, subject) = packet(root);
    let draft = run(root, &input).unwrap();
    let issued = digest(&draft);
    fs::write(root.join("issued.json"), &draft).unwrap();
    let third = pass(
        root,
        &subject,
        &input,
        "replay",
        json!({"replay":issued}),
        140,
    );
    input["review"] = json!({"kind":"replay","issued_sha256":issued,"replay":third});
    assert_eq!(
        run(root, &input).unwrap(),
        read(root, "replay-receipt.json").unwrap()
    );
    input["review"]["replay"]["environment_id"] = json!(digest(b"online"));
    assert!(run(root, &input).is_err());
    input["review"]["replay"] = third;
    input["review"]["issued_sha256"] = json!(digest(b"wrong stage"));
    assert!(run(root, &input).is_err());
}

#[test]
fn refuse_unpinned_reordered_mixed_and_expired_records() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (input, _) = packet(root);
    run(root, &input).unwrap();
    assert!(review(root, &digest(b"other control")).is_err());
    for (pointer, value) in [
        ("/review/issued_at", json!(119)),
        ("/review/issued_at", json!(180)),
        ("/review/online", input["review"]["fresh_offline"].clone()),
        ("/review/fresh_offline/verified_at", json!(121)),
        ("/route", json!("crates_io")),
        ("/stage", json!("public")),
        ("/max_offline_seconds", json!(16)),
        ("/companion_target", json!("x86_64-unknown-linux-musl")),
        ("/product_version", json!("0.0.1")),
        ("/snapshot_sha256", json!(digest(b"untrusted"))),
    ] {
        let mut changed = input.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert!(run(root, &changed).is_err(), "{pointer}");
    }
    let mut extra = input.clone();
    extra["review"]["replay"] = Value::Null;
    assert!(run(root, &extra).is_err());
}

#[test]
fn each_input_is_required_and_bound_to_its_pass() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (input, _) = packet(root);
    for entry in fs::read_dir(root)
        .unwrap()
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap()
    {
        let path = entry.path();
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, b"{}").unwrap();
        assert!(run(root, &input).is_err(), "{path:?}");
        fs::remove_file(&path).unwrap();
        assert!(run(root, &input).is_err(), "{path:?}");
        fs::write(&path, bytes).unwrap();
    }
    run(root, &input).unwrap();
}
