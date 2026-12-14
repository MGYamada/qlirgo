use qlirgo_tools::qlirgo::qualification::{
    AcquiredAssets, Acquisition, Installed, PairRecords, Route, provision_registry_pair,
};
use std::{env, fs, path::Path};
fn main() {
    let a: Vec<_> = env::args().collect();
    let now = a[1].parse().unwrap();
    let allowed = Acquisition {
        route: Route::CratesIo,
        target: &a[10],
        companion_target: &a[10],
        os_abi: &a[2],
        snapshot_sha256: &a[3],
        revocations_sha256: &a[4],
        acquired_at: now,
        verification_time: now,
        max_offline_seconds: 604800,
    };
    let records = PairRecords {
        snapshot: &fs::read("snapshot.json").unwrap(),
        revocations: &fs::read("revocations.json").unwrap(),
        compatibility: &fs::read("compatibility.json").unwrap(),
    };
    let assets = AcquiredAssets {
        upstream_package: Path::new(&a[5]),
        companion_payload: Path::new(&a[6]),
        support_crate: Path::new(&a[7]),
    };
    if let Err(error) = provision_registry_pair(
        &allowed,
        records,
        assets,
        Installed {
            upstream_prefix: Path::new(&a[8]),
            companion_bin: Path::new(&a[9]),
        },
    ) {
        eprintln!("{error:?}");
        std::process::exit(3);
    }
    println!("Verified test-only installation records.");
}
