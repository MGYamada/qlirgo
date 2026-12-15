//! Release rehearsals only. An independent verifier authenticates the input,
//! the environment and time, and any issued record. Nothing in this module
//! provisions an installation or grants authority to the installed CLI.

use super::{
    AcquiredAssets, Acquisition, BoundPair, Diagnostic, Installed, PairRecords, Path, Report,
    Route, Snapshot, check_archives, digest_text, failure, hash, pinned, verify_for,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Candidate,
    Public,
    Pair,
}

/// Only a separately authenticated digest may authorize use of these bytes.
#[derive(Clone, Copy)]
pub struct Pin<'a> {
    pub bytes: &'a [u8],
    pub sha256: &'a str,
}

#[derive(Clone, Copy)]
pub enum Pass<'a> {
    Online,
    FreshOffline,
    Replay(Pin<'a>),
}

pub struct Trial<'a> {
    pub stage: Stage,
    pub pass: Pass<'a>,
    /// Attested clean environment identity, different for every pass.
    pub environment_id: &'a str,
    /// Exact replay receipt pinned by this stage's authenticated input.
    pub previous_replay: Option<&'a [u8]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    stage: Stage,
    trust_root_id: String,
    time_source_id: String,
    upstream_build_id: String,
    companion_build_id: String,
    max_offline_seconds: u64,
    previous_replay_id: Option<String>,
}

// Reject an explicit null on the historical closed schema as well.
pub(super) fn scope<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Scope>, D::Error> {
    Scope::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Run {
    Online,
    FreshOffline,
    Replay(String),
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Subject {
    stage: Stage,
    input_id: String,
    upstream_id: String,
    companion_id: String,
    candidate_id: Option<String>,
    public_id: Option<String>,
}

impl Subject {
    fn capture(snapshot: &Snapshot, scope: &Scope, acquisition: &Acquisition<'_>) -> Self {
        // A registry build and a bundle may have different companion targets,
        // inventories and support archives. They must use the same upstream.
        let upstream = json!([
            "qlirgo.trial.upstream.v1",
            snapshot.product_version,
            snapshot.target,
            snapshot.os_abi,
            scope.upstream_build_id,
            snapshot.upstream_asset,
            snapshot.executables.qleisli,
            snapshot.executables.kernel,
            snapshot.upstream_gmp,
            snapshot.std_content_id,
            snapshot.profile,
            snapshot.edition,
            snapshot.qrate_schema
        ]);
        let tools = &snapshot.executables;
        let companion = json!([
            "qlirgo.trial.companion.v1",
            snapshot.route,
            snapshot.companion_target,
            scope.companion_build_id,
            snapshot.companion_asset,
            snapshot.support_crate,
            snapshot.compatibility_id,
            tools.qlirgo,
            tools.qlilint,
            tools.qlifmt,
            tools.qlidoc
        ]);
        Self {
            stage: scope.stage,
            input_id: acquisition.snapshot_sha256.into(),
            upstream_id: hash(upstream.to_string().as_bytes()),
            companion_id: hash(companion.to_string().as_bytes()),
            candidate_id: snapshot.candidate_id.clone(),
            public_id: snapshot.public_id.clone(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: u32,
    subject: Subject,
    run: Run,
    environment_id: String,
    revocations_sha256: String,
    revocations_as_of: u64,
    acquired_at: u64,
    verified_at: u64,
    qrate_input_id: String,
    doctor_sha256: String,
    check_sha256: String,
}

impl Receipt {
    fn validate(&self) -> Result<(), Diagnostic> {
        let subject = &self.subject;
        let valid_parents = match subject.stage {
            Stage::Candidate => subject.candidate_id.is_none() && subject.public_id.is_none(),
            Stage::Public => subject.candidate_id.is_some() && subject.public_id.is_none(),
            Stage::Pair => subject.candidate_id.is_some() && subject.public_id.is_some(),
        };
        if self.schema != 1
            || !valid_parents
            || self.revocations_as_of == 0
            || self.revocations_as_of > self.acquired_at
            || !digest_text(&self.revocations_sha256)
            || self.acquired_at == 0
            || self.acquired_at > self.verified_at
            || [
                &subject.input_id,
                &subject.upstream_id,
                &subject.companion_id,
                &self.environment_id,
                &self.qrate_input_id,
                &self.doctor_sha256,
                &self.check_sha256,
            ]
            .into_iter()
            .chain(&subject.candidate_id)
            .chain(&subject.public_id)
            .any(|id| !digest_text(id))
            || matches!(&self.run, Run::Replay(id) if !digest_text(id))
        {
            return Err(failure("invalid qualification trial receipt"));
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u32,
    issued_at: u64,
    online: Receipt,
    offline: Receipt,
}

impl Record {
    fn validate(&self) -> Result<(), Diagnostic> {
        self.online.validate()?;
        self.offline.validate()?;
        if self.schema != 1
            || self.online.run != Run::Online
            || self.offline.run != Run::FreshOffline
            || self.online.environment_id == self.offline.environment_id
            || self.online.subject != self.offline.subject
            || self.online.revocations_sha256 != self.offline.revocations_sha256
            || self.online.revocations_as_of != self.offline.revocations_as_of
            || self.online.qrate_input_id != self.offline.qrate_input_id
            || self.online.verified_at.max(self.offline.verified_at) > self.issued_at
        {
            return Err(failure(
                "stage requires matching online and fresh offline results before issuance",
            ));
        }
        Ok(())
    }
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, Diagnostic> {
    serde_json::to_vec(value)
        .map_err(|e| failure(format!("cannot encode qualification result: {e}")))
}

/// Assemble a summary for independent review and authentication. A digest
/// computed by this process is never sufficient authority to replay it.
pub fn draft_record(
    online: Pin<'_>,
    offline: Pin<'_>,
    issued_at: u64,
) -> Result<Vec<u8>, Diagnostic> {
    let record = Record {
        schema: 1,
        issued_at,
        online: pinned(online.bytes, online.sha256, "online trial")?,
        offline: pinned(offline.bytes, offline.sha256, "offline trial")?,
    };
    record.validate()?;
    encode(&record)
}

impl Trial<'_> {
    pub(super) fn lineage<'a>(
        &'a self,
        acquisition: &'a Acquisition<'_>,
        snapshot: &'a Snapshot,
        revocations: &super::Revocations,
    ) -> Result<Vec<&'a str>, Diagnostic> {
        let scope = snapshot
            .test_scope
            .as_ref()
            .ok_or_else(|| failure("missing test scope"))?;
        if scope.stage != self.stage
            || snapshot.pair_id.is_some()
            || !digest_text(self.environment_id)
            || scope.max_offline_seconds != acquisition.max_offline_seconds
        {
            return Err(failure(
                "test stage, environment or freshness policy differs",
            ));
        }
        let mut ids = vec![
            acquisition.snapshot_sha256,
            scope.trust_root_id.as_str(),
            &scope.time_source_id,
            &scope.upstream_build_id,
            &scope.companion_build_id,
        ];
        let subject = Subject::capture(snapshot, scope, acquisition);
        match (
            self.stage,
            snapshot.route,
            &snapshot.candidate_id,
            &snapshot.public_id,
            &scope.previous_replay_id,
            self.previous_replay,
        ) {
            (Stage::Candidate, Route::Candidate, None, None, None, None) => {}
            (Stage::Public, Route::Candidate, Some(candidate), None, Some(pin), Some(bytes))
            | (
                Stage::Pair,
                Route::CratesIo | Route::Prebuilt,
                Some(candidate),
                Some(_),
                Some(pin),
                Some(bytes),
            ) => {
                let prior: Receipt = pinned(bytes, pin, "previous replay")?;
                prior.validate()?;
                let (previous_stage, issued) = if let Some(public) = &snapshot.public_id {
                    ids.push(public);
                    (Stage::Public, public)
                } else {
                    (Stage::Candidate, candidate)
                };
                if prior.subject.stage != previous_stage
                    || prior.subject.upstream_id != subject.upstream_id
                    || (self.stage == Stage::Public
                        && prior.subject.companion_id != subject.companion_id)
                    || prior.run != Run::Replay(issued.clone())
                    || (previous_stage == Stage::Public
                        && prior.subject.candidate_id.as_ref() != Some(candidate))
                    || prior.verified_at > snapshot.issued_at
                    || prior.environment_id == self.environment_id
                {
                    return Err(failure(
                        "previous replay does not qualify this upstream or lineage",
                    ));
                }
                ids.extend([candidate.as_str(), pin.as_str()]);
            }
            _ => {
                return Err(failure(
                    "wrong prerequisites or route for qualification trial",
                ));
            }
        }
        if let Pass::Replay(pin) = self.pass {
            let issued: Record = pinned(pin.bytes, pin.sha256, "issued stage")?;
            issued.validate()?;
            if issued.online.subject != subject
                || issued.issued_at > acquisition.acquired_at
                || revocations.issued_at < issued.online.revocations_as_of
                || (revocations.issued_at == issued.online.revocations_as_of
                    && acquisition.revocations_sha256 != issued.online.revocations_sha256)
                || [&issued.online, &issued.offline].iter().any(|r| {
                    r.environment_id == self.environment_id
                        || r.acquired_at < snapshot.issued_at
                        || r.verified_at - r.acquired_at > scope.max_offline_seconds
                })
            {
                return Err(failure(
                    "replay needs a fresh environment and the matching issued record",
                ));
            }
            ids.push(pin.sha256);
        }
        Ok(ids)
    }
}

/// Holds the exact authenticated inputs checked against all three archives.
/// The first-use pass can then run without the archives or a network.
pub struct AcquiredTrial<'a> {
    trial: Trial<'a>,
    acquisition: &'a Acquisition<'a>,
    records: PairRecords<'a>,
}

pub fn acquire<'a>(
    trial: Trial<'a>,
    acquisition: &'a Acquisition<'a>,
    records: PairRecords<'a>,
    assets: AcquiredAssets<'_>,
) -> Result<AcquiredTrial<'a>, Diagnostic> {
    let verified = verify_for(acquisition, records, Some(&trial))?;
    check_archives(&verified.snapshot, assets)?;
    Ok(AcquiredTrial {
        trial,
        acquisition,
        records,
    })
}

/// Retain the two full result payloads alongside the receipt for review.
pub struct Evidence {
    pub receipt: Vec<u8>,
    pub doctor: Vec<u8>,
    pub check: Vec<u8>,
}

fn result(report: Report) -> Result<serde_json::Value, Diagnostic> {
    if report.exit_code != 0 {
        return Err(report
            .envelope
            .diagnostics
            .into_iter()
            .next()
            .unwrap_or_else(|| failure("qualification command failed")));
    }
    report
        .envelope
        .result
        .ok_or_else(|| failure("missing trial result"))
}

impl AcquiredTrial<'_> {
    /// Run ordinary doctor and check under the same verified installation.
    /// The verifier supplies fresh time and enforces clean-host isolation.
    pub fn run(
        self,
        verification_time: u64,
        installed: Installed<'_>,
        manifest: &Path,
    ) -> Result<Evidence, Diagnostic> {
        if verification_time < self.acquisition.verification_time {
            return Err(failure("trial verification clock moved backwards"));
        }
        let acquisition = Acquisition {
            verification_time,
            ..*self.acquisition
        };
        let verified = verify_for(&acquisition, self.records, Some(&self.trial))?;
        let scope = verified
            .snapshot
            .test_scope
            .as_ref()
            .ok_or_else(|| failure("missing test scope"))?;
        let subject = Subject::capture(&verified.snapshot, scope, &acquisition);
        let pair = BoundPair::bind(&acquisition, verified, installed)?;
        let doctor = encode(&result(pair.doctor(&acquisition)?)?)?;
        let check = result(pair.check(Some(manifest), &acquisition)?)?;
        let qrate = check["input_id"]
            .as_str()
            .ok_or_else(|| failure("missing qrate identity"))?;
        if check["qleisli_check"]["status"] != "passed"
            || check["qualification"]["native_requests"]
                .as_u64()
                .unwrap_or_default()
                == 0
        {
            return Err(failure("qualification requires a nonempty checked qrate"));
        }
        let run = match self.trial.pass {
            Pass::Online => Run::Online,
            Pass::FreshOffline => Run::FreshOffline,
            Pass::Replay(pin) => {
                let issued: Record = pinned(pin.bytes, pin.sha256, "issued stage")?;
                if qrate != issued.online.qrate_input_id {
                    return Err(failure("replay used a different qrate"));
                }
                Run::Replay(pin.sha256.into())
            }
        };
        let check_bytes = encode(&check)?;
        let receipt = Receipt {
            schema: 1,
            subject,
            run,
            environment_id: self.trial.environment_id.into(),
            revocations_as_of: pair.records.revocations_as_of,
            revocations_sha256: acquisition.revocations_sha256.into(),
            acquired_at: acquisition.acquired_at,
            verified_at: verification_time,
            qrate_input_id: qrate.into(),
            doctor_sha256: hash(&doctor),
            check_sha256: hash(&check_bytes),
        };
        receipt.validate()?;
        Ok(Evidence {
            receipt: encode(&receipt)?,
            doctor,
            check: check_bytes,
        })
    }
}
