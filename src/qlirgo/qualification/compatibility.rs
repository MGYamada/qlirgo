//! Compatibility declaration retained with one authenticated pair snapshot.
// Copyright 2026 Qleisli Project Contributors. SPDX-License-Identifier: Apache-2.0

use serde::{Deserialize, Serialize};

use super::{Diagnostic, Snapshot, failure, pinned};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RinfProfile {
    WordU64,
    WideGmp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    format: String,
    schema: u32,
    qleisli_version: String,
    qlirgo_version: String,
    edition: String,
    qrate_schema: u32,
    profile: String,
    std_content_id: String,
    support_crate_sha256: String,
    native: NativeProtocol,
    rinfty: ScalarWire,
    #[serde(default, deserialize_with = "runtime")]
    runtime: Option<Runtime>,
}

// Schema 1 predates the matrix cutover. An explicit null must not be
// interpreted as an omitted field in an archived declaration.
fn runtime<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Runtime>, D::Error> {
    Runtime::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Runtime {
    finite_matrix: MatrixWire,
    gmp: GmpLinkage,
    tooling_requires_gmp: bool,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum GmpLinkage {
    Static,
    Bundled,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MatrixWire {
    format: String,
    domain: String,
    read: Vec<u32>,
    write: u32,
    max_dimension: u32,
}

impl Runtime {
    fn verify(&self, snapshot: &Snapshot) -> Result<(), Diagnostic> {
        let matrix = &self.finite_matrix;
        if matrix.format != "qleisli.finite-matrix"
            || matrix.domain != "rinfty-dyadic"
            || matrix.read != [2]
            || matrix.write != 2
            || matrix.max_dimension != 256
        {
            return Err(failure(
                "incompatible sparse finite matrix wire or dimension",
            ));
        }
        let linkage_matches = match (&self.gmp, &snapshot.upstream_gmp) {
            (GmpLinkage::Static, None) => true,
            (GmpLinkage::Bundled, Some(library)) => matches!(
                (snapshot.target.as_str(), library.name.as_str()),
                (super::LINUX_GNU, "libgmp.so.10")
                    | (super::MACOS_ARM | super::MACOS_INTEL, "libgmp.10.dylib")
            ),
            _ => false,
        };
        if self.tooling_requires_gmp || !linkage_matches {
            return Err(failure(
                "GMP linkage must match the upstream target and inventory with GMP-free tooling",
            ));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeProtocol {
    request: String,
    response: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScalarWire {
    format: String,
    read: Vec<RinfProfile>,
    write: RinfProfile,
    max_wire_bytes: u32,
    max_terms: u32,
    max_exponent: u32,
}

pub(super) fn verify(snapshot: &Snapshot, bytes: &[u8]) -> Result<RinfProfile, Diagnostic> {
    let declaration: Declaration = pinned(bytes, &snapshot.compatibility_id, "compatibility")?;
    if declaration.format != "qlirgo.pair-compatibility" {
        return Err(failure("unsupported pair compatibility declaration"));
    }
    if declaration.qleisli_version != snapshot.product_version
        || declaration.qlirgo_version != snapshot.product_version
        || declaration.edition != snapshot.edition
        || declaration.qrate_schema != snapshot.qrate_schema
        || declaration.profile != snapshot.profile
    {
        return Err(failure(
            "compatibility does not describe the qualified product pair, edition, schema and profile",
        ));
    }
    if declaration.std_content_id != snapshot.std_content_id
        || declaration.support_crate_sha256 != snapshot.support_crate.sha256
    {
        return Err(failure(
            "compatibility binds a different standard library or support package",
        ));
    }
    // The ordinary linked checker actually exercises this request and reply
    // in the doctor probe and the nonempty qrate check.
    if declaration.native.request != "QLR1"
        || declaration.native.response != "qleisli.native-result 4"
    {
        return Err(failure(
            "compatibility requires a different ordinary native protocol",
        ));
    }

    use RinfProfile::{WideGmp, WordU64};
    let (reads, writes): (&[RinfProfile], _) = match (
        snapshot.product_version.as_str(),
        declaration.schema,
        &declaration.runtime,
    ) {
        ("0.3.1", 1, None) => (&[WordU64], WordU64),
        ("0.3.2", 1, None) => (&[WordU64, WideGmp], WideGmp),
        ("0.3.3" | "0.3.4" | "0.3.5" | "0.3.6", 2, Some(runtime)) => {
            runtime.verify(snapshot)?;
            (&[WordU64, WideGmp], WideGmp)
        }
        ("0.3.1" | "0.3.2" | "0.3.3" | "0.3.4" | "0.3.5" | "0.3.6", _, _) => {
            return Err(failure("unsupported pair compatibility declaration"));
        }
        _ => {
            return Err(failure(
                "no reviewed R∞ profile for the qualified product pair",
            ));
        }
    };
    if declaration.rinfty.format != "rinfty-sparse-v1"
        || declaration.rinfty.read != reads
        || declaration.rinfty.write != writes
        || declaration.rinfty.max_wire_bytes != 256 * 1024
        || declaration.rinfty.max_terms != 4096
        || declaration.rinfty.max_exponent != 1_000_000
    {
        return Err(failure(
            "compatibility requires different R∞ wire format, read/write profile or limits",
        ));
    }
    Ok(writes)
}
