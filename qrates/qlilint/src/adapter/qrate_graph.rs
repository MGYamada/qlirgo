//! Ordinary checks for an immutable, closed graph of local qrates.
//!
//! A key identifies one selected logical qrate in this request. Independent
//! manifest checks bind direct aliases to those keys. Semantic instance IDs
//! include the resolved targets and module bodies. A separate request ID
//! binds every captured input, including storage labels and non-source files.
//! Only the ordinary checker can discharge a concrete verification request.
//! No graph report is an execution handle or a proof of source preservation.
// Copyright 2026 Qleisli Project Contributors. SPDX-License-Identifier: Apache-2.0.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::digest::{Sha256, sha256};
use super::edition::Edition;
use super::frontend::{
    ast::Span,
    compile::ProjectCheckReport,
    diagnostic::{Diagnostic, SourceLocation},
    lexer::{Token, TokenKind, lex},
    parser::parse_module,
    project::{ModuleOrigin, Project, SourceModule, bundled_std},
};
use super::interchange::native::Kernel;

mod binding;
mod modules;
mod variants;

pub const PROFILE: &str = "local-qrate-ordinary-2026-v1";
pub const PROTOCOL: &str = "QLV3";

/// The referring manifest selects its own path and optional exact version.
/// Paths are provenance only. The checker never opens one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub target: String,
    pub path: String,
    pub version: Option<String>,
}

pub struct Instance<'a> {
    pub version: &'a str,
    pub source_root: &'a str,
    /// Top-level file selected by the caller, including a custom root name.
    pub manifest_label: &'a str,
    /// Original manifest labels and all relative paths in the declared roots.
    pub files: &'a BTreeMap<String, Vec<u8>>,
    pub direct: BTreeMap<String, Edge>,
}

pub struct FrozenGraph<'a> {
    pub run: &'a str,
    /// Caller-observed linked image and acquisition route. The host is
    /// responsible for verifying these observations around the call.
    pub host_image: &'a str,
    pub route: &'a str,
    pub root: &'a str,
    pub instances: BTreeMap<&'a str, Instance<'a>>,
    pub frontend: &'a str,
    pub std_id: &'a str,
    /// Lowercase SHA-256 of the checker executable. Absent only for no sources.
    pub checker: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub instance_id: String,
    pub input_id: String,
    pub manifest_label: String,
    pub configuration_id: String,
    /// Canonical module name to original qrate-relative path.
    pub modules: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub run: String,
    pub host_image: String,
    pub route: String,
    pub root: String,
    pub instances: BTreeMap<String, Identity>,
    pub subject_id: String,
    pub request_id: String,
    pub frontend: String,
    pub std_id: String,
    pub checker: Option<String>,
}

#[derive(Debug)]
pub struct Failure {
    pub class: &'static str,
    pub message: String,
    pub primary: Option<Box<Location>>,
}

#[derive(Debug)]
pub struct Location {
    pub instance: String,
    pub module: String,
    pub source: SourceLocation,
}

impl Failure {
    fn new(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            primary: None,
        }
    }
    fn graph(message: impl Into<String>) -> Self {
        Self::new("invalid_graph", message)
    }
}

#[derive(Debug)]
pub struct GraphReport {
    binding: Binding,
    ordinary: Option<ProjectCheckReport>,
    origins: BTreeMap<String, String>,
}

impl GraphReport {
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn ordinary(&self) -> Option<&ProjectCheckReport> {
        self.ordinary.as_ref()
    }

    /// Observations of successful imports and qualified references.
    pub fn origins(&self) -> &BTreeMap<String, String> {
        &self.origins
    }
}

pub use binding::linked_std_id;

/// Check the exact request afresh. Only the checker itself is a live path.
/// An image digest binds observed bytes and does not authenticate a publisher.
pub fn check_graph(
    graph: &FrozenGraph<'_>,
    executable: Option<&Path>,
) -> Result<GraphReport, Failure> {
    let binding = graph.bind()?;
    let Some(expected) = graph.checker else {
        if executable.is_some() {
            return Err(Failure::graph("Unexpected checker for an empty graph"));
        }
        return Ok(GraphReport {
            binding,
            ordinary: None,
            origins: BTreeMap::new(),
        });
    };
    let selected = executable.ok_or_else(|| Failure::graph("Missing native checker"))?;
    let modules = modules::Collection::read(graph, &binding)?;
    let error = |e: std::io::Error| Failure::new("checker_identity", e.to_string());
    // The ordinary native layer records a canonical path for each decision.
    // Bind the same target for hashing, invocation and receipt comparison.
    let canonical = std::fs::canonicalize(selected).map_err(error)?;
    let executable = canonical.as_path();
    let verify = || -> Result<(), Failure> {
        use std::io::Read;
        if std::fs::canonicalize(selected).map_err(error)? != executable
            || !std::fs::metadata(executable).map_err(error)?.is_file()
        {
            return Err(Failure::new(
                "checker_identity",
                "Expected the selected checker file",
            ));
        }
        let mut file = std::fs::File::open(executable).map_err(error)?;
        if !file.metadata().map_err(error)?.is_file() {
            return Err(Failure::new("checker_identity", "Expected a checker file"));
        }
        let mut digest = Sha256::new();
        let mut bytes = vec![0; 65536];
        loop {
            let n = file.read(&mut bytes).map_err(error)?;
            if n == 0 {
                break;
            }
            digest.update(&bytes[..n]);
        }
        if digest.finish() != expected {
            return Err(Failure::new(
                "checker_identity",
                "Native checker image changed",
            ));
        }
        Ok(())
    };
    verify()?;
    let checked = modules
        .project
        .check_report_with_kernel(&Kernel::new(executable, Edition::E2026));
    verify()?;
    let ordinary = checked.map_err(|d| modules.diagnostic(d))?;
    let decisions = ordinary.native_decisions();
    if !decisions.complete()
        || decisions.decisions() == 0
        || decisions.checker_paths().any(|path| path != executable)
    {
        return Err(Failure::new(
            "native_decision",
            "Incomplete or mismatched native decisions",
        ));
    }
    let origins = modules.origins()?;
    Ok(GraphReport {
        binding,
        ordinary: Some(ordinary),
        origins,
    })
}
