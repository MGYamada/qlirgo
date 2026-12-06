//! Local qrate management and standard source tools; no acceptance authority beyond Qleisli.

#[path = "../tool-support/mod.rs"]
pub mod support;

#[path = "../qrates/qlidoc/src/lib.rs"]
pub mod qlidoc_engine;
#[path = "../qrates/qlifmt/src/lib.rs"]
pub mod qlifmt_engine;
#[path = "../qrates/qlilint/src/lib.rs"]
pub mod qlilint_engine;

pub mod qlirgo;
mod tools;
pub use qlilint_engine::{adapter, qlilint, rules};
pub use support::{PROFILE, QLEISLI_VERSION, executable, publication, report, snapshot, source};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
