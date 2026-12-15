use super::*;

#[test]
fn trial_is_a_separate_process_request_with_exact_arguments() {
    let digest = hash(b"control");
    let valid = ["qualification-trial", "/verifier", &digest, "--format=json"];
    let args = |values: &[&str]| values.iter().map(OsString::from).collect::<Vec<_>>();
    let embedded = crate::qlirgo::run(&args(&valid));
    assert_eq!(embedded.exit_code, 1);
    assert!(embedded.envelope.result.is_none());
    assert!(
        embedded.envelope.diagnostics[0]
            .message
            .contains("executable")
    );
    let (snapshot, revocations) = records(Route::Candidate);
    let fixture = FixtureRecords::new(&snapshot, &revocations);
    let report = run_qualified(
        &args(&valid),
        &fixture.acquisition(Route::Candidate),
        fixture.records(),
        layout(Path::new("/unused")),
    );
    assert_eq!(report.exit_code, 1);
    assert!(report.envelope.result.is_none());

    let fmt = "--format=json";
    for values in [
        &valid[..3],
        &["qualification-trial", "relative", &digest, fmt][..],
        &[
            "qualification-trial",
            "/verifier",
            &digest.to_uppercase(),
            fmt,
        ],
        &["qualification-trial", "/verifier", "sha256:123", fmt],
        &["qualification-trial", "/verifier", &digest, fmt, "--help"],
        &["qualification-trial", "/verifier", &digest, fmt, fmt],
        &[fmt, "qualification-trial", "/verifier", &digest],
        &["doctor", "qualification-trial", "/verifier", &digest, fmt],
        &["check", "qualification-trial", "/verifier", &digest, fmt],
    ] {
        let result = crate::qlirgo::run(&args(values));
        assert_eq!(result.exit_code, 2, "{values:?}");
        assert!(result.envelope.result.is_none());
    }
}
