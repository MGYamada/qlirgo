//! Offline pair qualification after an independent acquisition verifier has
//! authenticated the expected snapshot and revocation digests for one route.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{File, Metadata, symlink_metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use qleisli::edition::Edition;
use qleisli::interchange::native::Kernel;
use rustix::fs::{Mode, OFlags, open};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::executable::{digest_file, same_file_state};
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::tools;

use super::request::{QrateOperation, Request};
use super::{FORMAT, doctor, environment::EffectiveStd, manifest, operations, run_request};

mod compatibility;
pub(super) mod installed;
pub(super) mod operator;
pub mod trial;
pub use compatibility::RinfProfile;
pub use installed::{provision_prebuilt_pair, provision_registry_pair};

const RECORD_LIMIT: usize = 1 << 20;
const FILE_LIMIT: u64 = 256 << 20;
const LINUX_GNU: &str = "x86_64-unknown-linux-gnu";
const LINUX_MUSL: &str = "x86_64-unknown-linux-musl";
const MACOS_ARM: &str = "aarch64-apple-darwin";
const MACOS_INTEL: &str = "x86_64-apple-darwin";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Candidate,
    CratesIo,
    Prebuilt,
}

/// Inputs from the trusted acquisition verifier. The two pins must come
/// from its authenticated route, independently of the untrusted record bytes.
/// Times are Unix seconds. The caller supplies the approved time source.
pub struct Acquisition<'a> {
    pub route: Route,
    /// Target of the upstream Qleisli package and checker.
    pub target: &'a str,
    /// Target of the installed qlirgo bundle or registry build.
    pub companion_target: &'a str,
    pub os_abi: &'a str,
    pub snapshot_sha256: &'a str,
    pub revocations_sha256: &'a str,
    pub acquired_at: u64,
    pub verification_time: u64,
    pub max_offline_seconds: u64,
}

/// Install paths are selected by the caller's route, outside project inputs.
pub struct Installed<'a> {
    pub upstream_prefix: &'a Path,
    pub companion_bin: &'a Path,
}

/// Actual payloads from the acquisition route. These paths are not inputs to
/// the later installed check, which can run after the archives are removed.
pub struct AcquiredAssets<'a> {
    pub upstream_package: &'a Path,
    pub companion_payload: &'a Path,
    pub support_crate: &'a Path,
}

/// Records retained from one route. The authenticated snapshot pins the
/// exact compatibility declaration used during acquisition and offline use.
#[derive(Clone, Copy)]
pub struct PairRecords<'a> {
    pub snapshot: &'a [u8],
    pub revocations: &'a [u8],
    pub compatibility: &'a [u8],
}

/// Both subjects require actual native decisions from the selected installation.
pub enum Subject<'a> {
    DoctorProbe,
    Qrate(&'a Path),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: u32,
    route: Route,
    target: String,
    companion_target: String,
    os_abi: String,
    issued_at: u64,
    expires_at: u64,
    product_version: String,
    profile: String,
    edition: String,
    qrate_schema: u32,
    compatibility_id: String,
    std_content_id: String,
    candidate_id: Option<String>,
    #[serde(default, deserialize_with = "trial::scope")]
    test_scope: Option<trial::Scope>,
    public_id: Option<String>,
    pair_id: Option<String>,
    upstream_asset: FileIdentity,
    companion_asset: FileIdentity,
    support_crate: FileIdentity,
    executables: Executables,
    upstream_gmp: Option<Library>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Executables {
    qleisli: FileIdentity,
    kernel: FileIdentity,
    qlirgo: FileIdentity,
    qlilint: FileIdentity,
    qlifmt: FileIdentity,
    qlidoc: FileIdentity,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FileIdentity {
    sha256: String,
    bytes: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Library {
    name: String,
    identity: FileIdentity,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Revocations {
    schema: u32,
    route: Route,
    target: String,
    companion_target: String,
    issued_at: u64,
    expires_at: u64,
    revoked: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub route: Route,
    pub upstream_target: String,
    pub companion_target: String,
    pub snapshot_sha256: String,
    pub revocations_sha256: String,
    pub compatibility_sha256: String,
    pub declared_rinfty_write_profile: RinfProfile,
    pub revocations_as_of: u64,
    pub verification_time: u64,
    pub checker_path: PathBuf,
    pub checker_sha256: String,
    pub native_requests: u64,
    pub source_count: usize,
    pub qrate_input_id: Option<String>,
}

/// Compare the actual archives obtained by one acquisition with the retained
/// records before handing the installation to the offline check.
pub fn verify_acquired_assets(
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    assets: AcquiredAssets<'_>,
) -> Result<(), Diagnostic> {
    verified_assets(acquisition, records, assets).map(|_| ())
}

fn verified_assets(
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    assets: AcquiredAssets<'_>,
) -> Result<VerifiedRecords, Diagnostic> {
    let accepted = verify_records(acquisition, records)?;
    check_archives(&accepted.snapshot, assets)?;
    Ok(accepted)
}

fn check_archives(snapshot: &Snapshot, assets: AcquiredAssets<'_>) -> Result<(), Diagnostic> {
    let files = [
        (assets.upstream_package, &snapshot.upstream_asset),
        (assets.companion_payload, &snapshot.companion_asset),
        (assets.support_crate, &snapshot.support_crate),
    ];
    let verified = files
        .into_iter()
        .map(|(path, identity)| {
            let name = path
                .file_name()
                .ok_or_else(|| failure("acquired archive needs a file name"))?;
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            CheckedFile::capture(install_directory(parent)?.join(name), identity, false)
        })
        .collect::<Result<Vec<_>, _>>()?;
    for file in verified {
        file.verify()?;
    }
    Ok(())
}

/// Verify the retained records and installed bytes, and check a nonempty
/// subject with the matching checker in its original package layout.
/// The running image must be the qlirgo executable named in the snapshot.
pub fn check_installed_pair(
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    installed: Installed<'_>,
    subject: Subject<'_>,
) -> Result<Observation, Diagnostic> {
    let pair = BoundPair::capture(acquisition, records, installed)?;
    let kernel = pair.kernel();
    let (checked, qrate_input_id) = match subject {
        Subject::DoctorProbe => (probe(&kernel)?, None),
        Subject::Qrate(path) => {
            let qrate = manifest::capture(Some(path))?;
            let configuration = qrate.source_configuration();
            let checked = crate::adapter::check_qrate_with_kernel(
                qrate.sources(),
                &configuration,
                &qrate.configuration_paths(&configuration),
                &kernel,
            )
            .map_err(|diagnostic| qrate.remap(diagnostic))?;
            (checked, Some(qrate.input_id().to_owned()))
        }
    };
    let requests = pair.native_requests(checked.native_summary())?;
    pair.verify()?;
    Ok(Observation {
        route: acquisition.route,
        upstream_target: pair.records.snapshot.target,
        companion_target: pair.records.snapshot.companion_target,
        snapshot_sha256: acquisition.snapshot_sha256.into(),
        revocations_sha256: acquisition.revocations_sha256.into(),
        compatibility_sha256: pair.records.snapshot.compatibility_id,
        declared_rinfty_write_profile: pair.records.declared_rinfty_write_profile,
        revocations_as_of: pair.records.revocations_as_of,
        verification_time: acquisition.verification_time,
        checker_path: pair.checker.path,
        checker_sha256: pair.checker.sha256,
        native_requests: requests,
        source_count: checked.source_count(),
        qrate_input_id,
    })
}

/// Execute `doctor` or `check` with the installed pair selected by an
/// independent acquisition verifier. The caller supplies the authenticated
/// pins and time, and selects the installation directories outside the qrate.
pub fn run_qualified(
    args: &[OsString],
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    installed: Installed<'_>,
) -> Report {
    run_request(args, |request| {
        execute_qualified(request, acquisition, records, installed)
            .map_err(|error| repair(acquisition.route, error))
    })
}

fn execute_qualified(
    request: &Request,
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    installed: Installed<'_>,
) -> Result<Report, Diagnostic> {
    let capture = || BoundPair::capture(acquisition, records, installed);
    match request {
        Request::Doctor => capture().and_then(|pair| pair.doctor(acquisition)),
        Request::Qrate {
            operation: QrateOperation::Check,
            manifest,
        } => capture().and_then(|pair| pair.check(manifest.as_deref(), acquisition)),
        Request::Qrate {
            operation: operation @ (QrateOperation::Trial | QrateOperation::Lock { .. }),
            manifest,
        } => {
            capture().and_then(|pair| pair.operation(*operation, manifest.as_deref(), acquisition))
        }
        _ => Err(failure("qualified execution supports doctor and check")),
    }
}

fn repair(route: Route, mut diagnostic: Diagnostic) -> Diagnostic {
    if diagnostic.id == "pair_qualification" {
        let advice = match route {
            Route::Candidate => {
                "Reacquire the pinned candidate tools and their qualification records."
            }
            Route::CratesIo => {
                "Reinstall Qleisli from its matching release package and the exact qlirgo release from crates.io, then reacquire the registry qualification records."
            }
            Route::Prebuilt => {
                "Reinstall the matching Qleisli package and verified prebuilt qlirgo bundle, then reacquire the bundle qualification records."
            }
        };
        diagnostic.suggestion = Some(advice.into());
    }
    diagnostic
}

fn probe(kernel: &Kernel) -> Result<crate::adapter::CheckedSources, Diagnostic> {
    doctor::probe_native(|sources, configuration| {
        crate::adapter::check_with_kernel(sources, configuration, kernel)
    })
}

struct BoundPair {
    records: VerifiedRecords,
    orchestrator: ToolIdentity,
    checker: CheckedFile,
    files: Vec<CheckedFile>,
}

impl BoundPair {
    fn capture(
        acquisition: &Acquisition<'_>,
        records: PairRecords<'_>,
        installed: Installed<'_>,
    ) -> Result<Self, Diagnostic> {
        Self::bind(
            acquisition,
            verify_records(acquisition, records)?,
            installed,
        )
    }

    fn bind(
        acquisition: &Acquisition<'_>,
        records: VerifiedRecords,
        installed: Installed<'_>,
    ) -> Result<Self, Diagnostic> {
        if running_companion_target() != Some(acquisition.companion_target) {
            return Err(failure(
                "qualified companion target differs from the running qlirgo target",
            ));
        }
        if std::env::vars_os().any(|(name, _)| {
            let bytes = name.as_encoded_bytes();
            bytes.starts_with(b"LD_") || bytes.starts_with(b"DYLD_")
        }) {
            return Err(failure("native loader overrides are present"));
        }
        // The CLI clears the override before entering the linked library.
        // Embedded callers must supply an equally isolated process.
        if std::env::var_os("QLEISLI_KERNEL").is_some_and(|value| !value.is_empty()) {
            return Err(failure(
                "unset QLEISLI_KERNEL before qualified verification",
            ));
        }
        let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
        let tool = orchestrator.to_value();
        if tool["executable_sha256"].as_str() != Some(&records.snapshot.executables.qlirgo.sha256) {
            return Err(failure("running qlirgo differs from the qualified image"));
        }
        let std = EffectiveStd::capture(&tool)?;
        if std.value()["std"]["content_id"].as_str() != Some(&records.snapshot.std_content_id) {
            return Err(failure(
                "linked standard library differs from the qualified standard library",
            ));
        }
        let (checker, files) = verify_installed(&records.snapshot, installed)?;
        let pair = Self {
            records,
            orchestrator,
            checker,
            files,
        };
        pair.verify()?;
        Ok(pair)
    }

    fn kernel(&self) -> Kernel {
        Kernel::new(&self.checker.path, Edition::E2026)
    }

    fn verify(&self) -> Result<(), Diagnostic> {
        for file in [&self.checker].into_iter().chain(&self.files) {
            file.verify()?;
        }
        self.orchestrator.verify()
    }

    fn native_requests(&self, native: Option<&Value>) -> Result<u64, Diagnostic> {
        let checked = native.ok_or_else(|| failure("subject has no native decision report"))?;
        let checker = self
            .checker
            .path
            .to_str()
            .ok_or_else(|| failure("qualified checker path is not UTF-8"))?;
        let requests = checked["requests_checked"].as_u64().unwrap_or_default();
        if requests == 0
            || checked["complete"].as_bool() != Some(true)
            || checked["checker_paths"] != json!([checker])
        {
            return Err(failure(
                "subject was not checked with the qualified checker",
            ));
        }
        Ok(requests)
    }

    fn doctor(&self, acquisition: &Acquisition<'_>) -> Result<Report, Diagnostic> {
        let mut checks = Vec::new();
        for name in ["qlilint", "qlifmt", "qlidoc"] {
            let file = self
                .files
                .iter()
                .find(|file| file.path.file_name() == Some(name.as_ref()))
                .ok_or_else(|| failure(format!("qualified installation did not bind {name}")))?;
            let tool = tools::inspect_qualified_version(
                name,
                &file.path,
                &file.sha256,
                &self.orchestrator,
            )
            .map_err(|error| failure(format!("{}: {}", file.path.display(), error.message)))?;
            checks.push(json!({"name": name, "status": "ready", "tool": tool}));
        }
        self.verify()?;
        let checked = probe(&self.kernel())?;
        let requests = self.native_requests(checked.native_summary())?;
        self.verify()?;
        checks.push(json!({"name": "native_checker", "status": "ready", "tool": null}));
        Ok(Report::ok(
            FORMAT,
            "doctor",
            json!({
                "tool": self.orchestrator.to_value(), "checks": checks,
                "qualification": self.report(acquisition, Some(requests)),
            }),
        ))
    }

    fn check(
        &self,
        manifest: Option<&Path>,
        acquisition: &Acquisition<'_>,
    ) -> Result<Report, Diagnostic> {
        self.operation(QrateOperation::Check, manifest, acquisition)
    }

    fn operation(
        &self,
        operation: QrateOperation,
        manifest: Option<&Path>,
        acquisition: &Acquisition<'_>,
    ) -> Result<Report, Diagnostic> {
        let selection = super::graph::Selection {
            path: &self.checker.path,
            sha256: &self.checker.sha256,
            route: json!(acquisition.route),
        };
        let mut report =
            operations::qualified_operation(operation, manifest, selection, || self.verify())?;
        if report.exit_code == 0 {
            let result = report
                .envelope
                .result
                .as_mut()
                .ok_or_else(|| failure("qualified check returned no result"))?;
            let requests = if matches!(operation, QrateOperation::Lock { .. })
                || (result["source_count"].as_u64() == Some(0)
                    && result["native_decisions"].is_null())
            {
                None
            } else {
                Some(self.native_requests(result.get("native_decisions"))?)
            };
            result["qualification"] = self.report(acquisition, requests);
        }
        self.verify()?;
        Ok(report)
    }

    fn report(&self, acquisition: &Acquisition<'_>, requests: Option<u64>) -> Value {
        let components = [&self.checker]
            .into_iter()
            .chain(&self.files)
            .map(|file| {
                json!({
                    "path": file.path, "sha256": file.sha256,
                })
            })
            .collect::<Vec<_>>();
        json!({
            "route": acquisition.route, "upstream_target": acquisition.target,
            "companion_target": acquisition.companion_target,
            "snapshot_sha256": acquisition.snapshot_sha256, "revocations_sha256": acquisition.revocations_sha256,
            "compatibility_sha256": self.records.snapshot.compatibility_id,
            "declared_rinfty_write_profile": self.records.declared_rinfty_write_profile,
            "revocations_as_of": self.records.revocations_as_of, "verification_time": acquisition.verification_time,
            "checker_path": self.checker.path, "checker_sha256": self.checker.sha256,
            "native_requests": requests, "components": components,
        })
    }
}

fn running_companion_target() -> Option<&'static str> {
    use std::env::consts::{ARCH, OS};

    match (OS, ARCH) {
        ("macos", "aarch64") => Some(MACOS_ARM),
        ("macos", "x86_64") => Some(MACOS_INTEL),
        ("linux", "x86_64") if cfg!(target_env = "gnu") => Some(LINUX_GNU),
        ("linux", "x86_64") if cfg!(target_env = "musl") => Some(LINUX_MUSL),
        _ => None,
    }
}

fn compatible_targets(route: Route, upstream: &str, companion: &str) -> bool {
    match (upstream, companion) {
        (MACOS_ARM, MACOS_ARM) | (MACOS_INTEL, MACOS_INTEL) | (LINUX_GNU, LINUX_MUSL) => true,
        (LINUX_GNU, LINUX_GNU) => route != Route::Prebuilt,
        _ => false,
    }
}

#[derive(Debug)]
struct VerifiedRecords {
    snapshot: Snapshot,
    revocations_as_of: u64,
    declared_rinfty_write_profile: RinfProfile,
}

fn verify_records(
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
) -> Result<VerifiedRecords, Diagnostic> {
    verify_for(acquisition, records, None)
}

fn verify_for(
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    trial: Option<&trial::Trial<'_>>,
) -> Result<VerifiedRecords, Diagnostic> {
    let snapshot: Snapshot = pinned(
        records.snapshot,
        acquisition.snapshot_sha256,
        "qualification",
    )?;
    let revocations: Revocations = pinned(
        records.revocations,
        acquisition.revocations_sha256,
        "revocation",
    )?;
    if revocations.schema != 1
        || !matches!(
            (snapshot.schema, &snapshot.test_scope, trial),
            (1, None, None) | (2, Some(_), Some(_))
        )
    {
        return Err(failure("unsupported qualification or revocation schema"));
    }
    if acquisition.os_abi.is_empty()
        || snapshot.route != acquisition.route
        || revocations.route != acquisition.route
        || snapshot.target != acquisition.target
        || revocations.target != acquisition.target
        || snapshot.companion_target != acquisition.companion_target
        || revocations.companion_target != acquisition.companion_target
        || snapshot.os_abi != acquisition.os_abi
    {
        return Err(failure(
            "snapshot or revocations are for a different route, target or ABI",
        ));
    }
    if !compatible_targets(
        acquisition.route,
        acquisition.target,
        acquisition.companion_target,
    ) {
        return Err(failure(
            "upstream and companion targets are incompatible for the acquisition route",
        ));
    }
    if !acquisition
        .verification_time
        .checked_sub(acquisition.acquired_at)
        .is_some_and(|elapsed| {
            acquisition.max_offline_seconds > 0 && elapsed <= acquisition.max_offline_seconds
        })
        || !valid_window(snapshot.issued_at, snapshot.expires_at, acquisition)
        || !valid_window(revocations.issued_at, revocations.expires_at, acquisition)
    {
        return Err(failure(
            "offline validity cannot be established at the supplied time",
        ));
    }
    if snapshot.product_version != crate::VERSION
        || snapshot.product_version != crate::QLEISLI_VERSION
    {
        return Err(failure(
            "snapshot requires a different Qleisli and qlirgo product pair",
        ));
    }
    if snapshot.profile != crate::PROFILE
        || snapshot.edition != "2026"
        || snapshot.qrate_schema != 2
    {
        return Err(failure(
            "snapshot requires a different linked profile, edition or qrate schema",
        ));
    }

    let lineage = if let Some(trial) = trial {
        trial.lineage(acquisition, &snapshot, &revocations)?
    } else {
        match (
            snapshot.route,
            &snapshot.candidate_id,
            &snapshot.public_id,
            &snapshot.pair_id,
        ) {
            (Route::Candidate, Some(candidate), None, None) => vec![candidate.as_str()],
            (Route::CratesIo | Route::Prebuilt, Some(candidate), Some(public), Some(pair)) => {
                vec![candidate.as_str(), public.as_str(), pair.as_str()]
            }
            _ => {
                return Err(failure(
                    "snapshot lineage does not match the acquisition route",
                ));
            }
        }
    };
    let mut selected = lineage.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != lineage.len()
        || lineage.iter().any(|id| !digest_text(id))
        || !digest_text(&snapshot.std_content_id)
        || !digest_text(&snapshot.compatibility_id)
        || revocations.revoked.iter().any(|id| !digest_text(id))
    {
        return Err(failure(
            "invalid qualification, revocation or standard library identity",
        ));
    }
    let files = &snapshot.executables;
    let inventory = [
        &snapshot.upstream_asset,
        &snapshot.companion_asset,
        &snapshot.support_crate,
        &files.qleisli,
        &files.kernel,
        &files.qlirgo,
        &files.qlilint,
        &files.qlifmt,
        &files.qlidoc,
    ]
    .into_iter()
    .chain(snapshot.upstream_gmp.iter().map(|lib| &lib.identity));
    selected.extend([
        acquisition.snapshot_sha256,
        snapshot.std_content_id.as_str(),
        &snapshot.compatibility_id,
    ]);
    for identity in inventory {
        if !(1..=FILE_LIMIT).contains(&identity.bytes) || !digest_text(&identity.sha256) {
            return Err(failure("invalid acquired asset identity"));
        }
        selected.insert(&identity.sha256);
    }
    if revocations
        .revoked
        .iter()
        .any(|id| selected.contains(id.as_str()))
    {
        return Err(failure(
            "the selected qualification or component is revoked in the acquired snapshot",
        ));
    }
    let declared_rinfty_write_profile = compatibility::verify(&snapshot, records.compatibility)?;
    Ok(VerifiedRecords {
        snapshot,
        revocations_as_of: revocations.issued_at,
        declared_rinfty_write_profile,
    })
}

fn pinned<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    expected: &str,
    label: &str,
) -> Result<T, Diagnostic> {
    if bytes.len() > RECORD_LIMIT || !digest_text(expected) || hash(bytes) != expected {
        return Err(failure(format!("missing or mismatched {label} record")));
    }
    serde_json::from_slice(bytes)
        .map_err(|error| failure(format!("invalid {label} record: {error}")))
}

fn hash(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

pub(super) fn digest_text(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

fn valid_window(issued: u64, expires: u64, acquisition: &Acquisition<'_>) -> bool {
    issued != 0 && issued <= acquisition.acquired_at && acquisition.verification_time < expires
}

struct CheckedFile {
    path: PathBuf,
    state: Metadata,
    sha256: String,
}

impl CheckedFile {
    fn capture(
        path: PathBuf,
        expected: &FileIdentity,
        executable: bool,
    ) -> Result<Self, Diagnostic> {
        let report = |message: &str| failure(format!("{}: {message}", path.display()));
        if !(1..=FILE_LIMIT).contains(&expected.bytes) || !digest_text(&expected.sha256) {
            return Err(report("invalid installed file identity"));
        }
        if !path
            .parent()
            .is_some_and(|parent| parent.canonicalize().is_ok_and(|current| current == parent))
        {
            return Err(report("parent directory is outside the qualified layout"));
        }
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file = File::from(
            open(&path, flags, Mode::empty())
                .map_err(|error| report(&format!("cannot open qualified component: {error}")))?,
        );
        let state = file
            .metadata()
            .map_err(|error| report(&format!("cannot inspect qualified component: {error}")))?;
        if !state.is_file()
            || state.len() != expected.bytes
            || (executable && state.mode() & 0o111 == 0)
        {
            return Err(report(
                "file type, size or executable mode differs from the qualification",
            ));
        }
        if digest_file(file).map_err(|diagnostic| report(&diagnostic.message))? != expected.sha256 {
            return Err(report("file SHA-256 differs from the qualification"));
        }
        let checked = Self {
            path,
            state,
            sha256: expected.sha256.clone(),
        };
        checked.verify()?;
        Ok(checked)
    }

    fn verify(&self) -> Result<(), Diagnostic> {
        if !self.path.canonicalize().is_ok_and(|path| path == self.path)
            || !symlink_metadata(&self.path).is_ok_and(|state| same_file_state(&state, &self.state))
        {
            return Err(failure(format!(
                "{} changed or lies outside the qualified layout",
                self.path.display()
            )));
        }
        Ok(())
    }
}

fn verify_installed(
    snapshot: &Snapshot,
    installed: Installed<'_>,
) -> Result<(CheckedFile, Vec<CheckedFile>), Diagnostic> {
    let upstream = install_directory(installed.upstream_prefix)?;
    let companion = install_directory(installed.companion_bin)?;
    let bin = upstream.join("bin");
    let files = &snapshot.executables;
    let checker = CheckedFile::capture(bin.join("qleisli-kernel"), &files.kernel, true)?;
    let mut installed = Vec::new();
    for (path, identity) in [
        (bin.join("qleisli"), &files.qleisli),
        (companion.join("qlirgo"), &files.qlirgo),
        (companion.join("qlilint"), &files.qlilint),
        (companion.join("qlifmt"), &files.qlifmt),
        (companion.join("qlidoc"), &files.qlidoc),
    ] {
        installed.push(CheckedFile::capture(path, identity, true)?);
    }
    if let Some(library) = &snapshot.upstream_gmp {
        if !matches!(library.name.as_str(), "libgmp.10.dylib" | "libgmp.so.10") {
            return Err(failure("qualified runtime library must name bundled GMP"));
        }
        let path = upstream.join("lib").join(&library.name);
        installed.push(CheckedFile::capture(path, &library.identity, false)?);
    }
    Ok((checker, installed))
}

fn install_directory(path: &Path) -> Result<PathBuf, Diagnostic> {
    let directory = path.canonicalize().map_err(|error| {
        failure(format!(
            "cannot resolve install directory {}: {error}",
            path.display()
        ))
    })?;
    if !directory.is_dir() {
        return Err(failure(format!(
            "{} is not an install directory",
            path.display()
        )));
    }
    Ok(directory)
}

pub(super) fn failure(message: impl Into<String>) -> Diagnostic {
    let mut diagnostic = Diagnostic::error("pair_qualification", "tool", message);
    diagnostic.suggestion = Some("Reacquire the matching tools and qualification records through the same distribution route.".into());
    diagnostic
}

#[cfg(test)]
mod tests;
