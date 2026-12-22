//! Internal shared contracts. This layer must not depend on tool products.

pub mod document_examples;
pub mod executable;
pub mod manifest;
pub mod publication;
pub mod report;
pub mod snapshot;
pub mod source;
pub mod syntax;

pub const QLEISLI_VERSION: &str = "0.3.4";
pub const PROFILE: &str = "finite-v0";
