use super::*;
use trial::{Pass, Pin, Stage, Trial};

fn input(original: &Value, stage: Stage, route: Route, time: u64) -> Value {
    let mut snapshot = original.clone();
    let fields = snapshot.as_object_mut().unwrap();
    for id in ["candidate_id", "public_id", "pair_id"] {
        fields.remove(id);
    }
    snapshot["schema"] = json!(2);
    snapshot["issued_at"] = json!(time);
    snapshot["route"] = json!(route);
    snapshot["test_scope"] = json!({
        "stage":stage, "trust_root_id":hash(b"test authority"),
        "time_source_id":hash(b"test clock"), "max_offline_seconds":60,
        "upstream_build_id":hash(b"source and build"),
        "companion_build_id":hash(b"source and locks"),
    });
    snapshot
}

#[test]
fn no_crossing_between_test_inputs_and_installed_qualifications() {
    let route = Route::Candidate;
    let (original, revocations) = records(route);
    let snapshot = input(&original, Stage::Candidate, route, 100);
    let environment = hash(b"online");
    let trial = Trial {
        stage: Stage::Candidate,
        pass: Pass::Online,
        environment_id: &environment,
        previous_replay: None,
    };
    let check = |s: &Value, r: &Value| {
        let f = FixtureRecords::new(s, r);
        verify_for(&f.acquisition(route), f.records(), Some(&trial))
    };
    check(&snapshot, &revocations).unwrap();
    let f = FixtureRecords::new(&snapshot, &revocations);
    assert!(verify_records(&f.acquisition(route), f.records()).is_err());
    assert!(check(&original, &revocations).is_err());
    let mut changed = original.clone();
    changed["test_scope"] = Value::Null;
    let f = FixtureRecords::new(&changed, &revocations);
    assert!(verify_records(&f.acquisition(route), f.records()).is_err());
    for key in ["candidate_id", "public_id", "pair_id"] {
        let mut changed = snapshot.clone();
        changed[key] = json!(hash(b"not yet issued"));
        assert!(check(&changed, &revocations).is_err());
    }
    for (key, value) in [
        ("stage", json!("pair")),
        ("max_offline_seconds", json!(600)),
        ("time_source_id", json!("")),
        ("trust_root_id", json!("self")),
        ("previous_replay_id", json!(hash(b"unexpected"))),
    ] {
        let mut changed = snapshot.clone();
        changed["test_scope"][key] = value;
        assert!(check(&changed, &revocations).is_err(), "{key}");
    }
    let mut changed = revocations.clone();
    changed["revoked"] = json!([snapshot["test_scope"]["trust_root_id"]]);
    assert!(
        check(&snapshot, &changed)
            .unwrap_err()
            .message
            .contains("revoked")
    );
}

#[test]
fn revoked_artifacts_stop_acquisition_on_every_route() {
    for route in [Route::CratesIo, Route::Prebuilt, Route::Candidate] {
        let (mut snapshot, mut revocations) = records(route);
        snapshot["executables"]["kernel"] = id(b"checker");
        snapshot["upstream_gmp"] = json!({"name":"libgmp.10.dylib", "identity":id(b"gmp")});
        for identity in [
            snapshot["executables"]["kernel"]["sha256"].clone(),
            snapshot["upstream_gmp"]["identity"]["sha256"].clone(),
            snapshot["support_crate"]["sha256"].clone(),
            snapshot["upstream_asset"]["sha256"].clone(),
            snapshot["companion_asset"]["sha256"].clone(),
            snapshot["std_content_id"].clone(),
            json!(hash(&encode(&declaration(&snapshot)))),
        ] {
            revocations["revoked"] = json!([identity]);
            let f = FixtureRecords::new(&snapshot, &revocations);
            let error = verify_records(&f.acquisition(route), f.records()).unwrap_err();
            assert!(error.message.contains("revoked"), "{identity}: {error:?}");
        }
    }
}

fn pin<'a>(bytes: &'a [u8], sha256: &'a str) -> Pin<'a> {
    Pin { bytes, sha256 }
}

// The test process uses real tools and native decisions. Synthetic input,
// acquisition, environment and issuer identities confer no release authority.
pub(super) fn exercise(root: &Path, manifest: &Path, base: &Value, route: Route) {
    let upstream = root.join("upstream.pkg");
    let companion = root.join("companion");
    let support = root.join("support.crate");
    let assets = || AcquiredAssets {
        upstream_package: &upstream,
        companion_payload: &companion,
        support_crate: &support,
    };
    let mut previous = None::<Vec<u8>>;
    let mut candidate = None;
    let mut public = None;
    let final_route = if route == Route::Candidate {
        Route::CratesIo
    } else {
        route
    };
    for (stage, route, start) in [
        (Stage::Candidate, Route::Candidate, 105),
        (Stage::Public, Route::Candidate, 125),
        (Stage::Pair, final_route, 145),
    ] {
        let mut snapshot = input(base, stage, route, start);
        snapshot["candidate_id"] = json!(candidate);
        snapshot["public_id"] = json!(public);
        if let Some(prior) = &previous {
            snapshot["test_scope"]["previous_replay_id"] = json!(hash(prior));
        }
        let (_, revocations) = records(route);
        let f = FixtureRecords::new(&snapshot, &revocations);
        let online_id = hash(format!("{stage:?}-online").as_bytes());
        let offline_id = hash(format!("{stage:?}-offline").as_bytes());
        let replay_id = hash(format!("{stage:?}-replay").as_bytes());
        let test = |pass, environment_id| Trial {
            stage,
            pass,
            environment_id,
            previous_replay: previous.as_deref(),
        };
        let anchor = |at| Acquisition {
            acquired_at: at,
            verification_time: at,
            ..f.acquisition(route)
        };
        let run = |pass, environment_id, at| {
            fs::write(&upstream, b"upstream").unwrap();
            fs::write(&companion, b"registry").unwrap();
            fs::write(&support, b"support").unwrap();
            let a = anchor(at);
            let acquired = trial::acquire(test(pass, environment_id), &a, f.records(), assets());
            for file in [&upstream, &companion, &support] {
                fs::remove_file(file).unwrap();
            }
            acquired?.run(at + 1, layout(root), manifest)
        };
        let online = run(Pass::Online, &online_id, start + 1).unwrap();
        let offline = run(Pass::FreshOffline, &offline_id, start + 2).unwrap();
        for output in [&online, &offline] {
            let receipt: Value = serde_json::from_slice(&output.receipt).unwrap();
            assert_eq!(receipt["doctor_sha256"], hash(&output.doctor));
            assert_eq!(receipt["check_sha256"], hash(&output.check));
            for result in [&output.doctor, &output.check] {
                let result: Value = serde_json::from_slice(result).unwrap();
                assert!(result["qualification"]["native_requests"].as_u64().unwrap() > 0);
            }
        }
        let a = hash(&online.receipt);
        let b = hash(&offline.receipt);
        let review_at = |at| Acquisition {
            verification_time: at + 1,
            ..anchor(at)
        };
        let online_pass = test(Pass::Online, &online_id);
        let inputs = review_at(start + 1);
        for (field, changed) in [
            ("/input_id", json!(hash(b"other project"))),
            ("/source_count", json!(0)),
            ("/native_decisions/complete", json!(false)),
            ("/qualification/native_requests", json!(0)),
            (
                "/qualification/checker_sha256",
                json!(hash(b"other checker")),
            ),
            ("/qualification/components", json!([])),
        ] {
            let mut result: Value = serde_json::from_slice(&online.check).unwrap();
            *result.pointer_mut(field).unwrap() = changed;
            let check = encode(&result);
            let mut receipt: Value = serde_json::from_slice(&online.receipt).unwrap();
            receipt["check_sha256"] = json!(hash(&check));
            let bad = trial::Evidence {
                receipt: encode(&receipt),
                doctor: online.doctor.clone(),
                check,
            };
            assert!(
                bad.review(&hash(&bad.receipt), &online_pass, &inputs, f.records())
                    .is_err(),
                "{field}"
            );
        }
        assert!(
            offline
                .review(&b, &online_pass, &inputs, f.records())
                .is_err()
        );
        let online = online
            .review(&a, &online_pass, &inputs, f.records())
            .unwrap();
        let offline = offline
            .review(
                &b,
                &test(Pass::FreshOffline, &offline_id),
                &review_at(start + 2),
                f.records(),
            )
            .unwrap();
        assert!(trial::draft_record(online, online, start + 4).is_err());
        assert!(trial::draft_record(online, offline, start + 1).is_err());
        let issued = trial::draft_record(online, offline, start + 4).unwrap();
        let id = hash(&issued);
        let replay = Pass::Replay(pin(&issued, &id));
        assert!(run(replay, &online_id, start + 5).is_err());
        assert!(run(replay, &replay_id, start + 3).is_err());
        let mut revoked = revocations.clone();
        revoked["issued_at"] = json!(start + 5);
        revoked["revoked"] = json!([id]);
        let bad = FixtureRecords::new(&snapshot, &revoked);
        let acquisition = Acquisition {
            acquired_at: start + 5,
            verification_time: start + 6,
            ..bad.acquisition(route)
        };
        assert!(
            verify_for(&acquisition, bad.records(), Some(&test(replay, &replay_id)))
                .unwrap_err()
                .message
                .contains("revoked")
        );
        let refuse = |different: &Value, pass, env, expected: &str| {
            let bad = FixtureRecords::new(different, &revocations);
            let acquisition = Acquisition {
                acquired_at: start + 5,
                verification_time: start + 6,
                ..bad.acquisition(route)
            };
            let error =
                verify_for(&acquisition, bad.records(), Some(&test(pass, env))).unwrap_err();
            assert!(error.message.contains(expected), "{error:?}");
        };
        let mut different = snapshot.clone();
        different["test_scope"]["time_source_id"] = json!(hash(b"other time policy"));
        refuse(&different, replay, &replay_id, "matching issued record");
        if stage != Stage::Candidate {
            let mut mixed = snapshot.clone();
            mixed["executables"]["kernel"] = super::id(b"different kernel");
            refuse(&mixed, Pass::Online, &online_id, "previous replay");
            let mut mixed = snapshot.clone();
            mixed["candidate_id"] = json!(hash(b"different candidate"));
            refuse(&mixed, Pass::Online, &online_id, "previous replay");
            if stage == Stage::Public {
                let mut mixed = snapshot.clone();
                mixed["companion_asset"] = super::id(b"different companion");
                refuse(&mixed, Pass::Online, &online_id, "previous replay");
            } else {
                let mut missing = snapshot.clone();
                missing["public_id"] = Value::Null;
                refuse(&missing, Pass::Online, &online_id, "prerequisites");
            }
        }
        let replayed = run(replay, &replay_id, start + 5).unwrap();
        replayed
            .review(
                &hash(&replayed.receipt),
                &test(replay, &replay_id),
                &review_at(start + 5),
                f.records(),
            )
            .unwrap();
        if stage == Stage::Candidate {
            let path = manifest.parent().unwrap().join("src/main.qli");
            let original = fs::read(&path).unwrap();
            fs::remove_file(&path).unwrap();
            assert!(run(Pass::Online, &online_id, start + 1).is_err());
            fs::write(&path, [original.as_slice(), b"\n"].concat()).unwrap();
            assert!(
                run(replay, &replay_id, start + 5)
                    .err()
                    .unwrap()
                    .message
                    .contains("different qrate")
            );
            fs::write(path, original).unwrap();
        }
        previous = Some(replayed.receipt);
        match stage {
            Stage::Candidate => candidate = Some(id),
            Stage::Public => public = Some(id),
            Stage::Pair => {}
        }
    }
}
