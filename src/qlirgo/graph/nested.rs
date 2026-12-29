//! Give the pinned frontend's nested manifest checks a route and a source span.
use super::super::{
    error,
    manifest::{CapturedQrate, MANIFEST_SCHEMA_VERSION, QLEISLI_EDITION},
};
use crate::report::Diagnostic;
use crate::support::manifest::{CANONICAL, LEGACY, is_manifest, locate, text};
use serde::Deserialize;
use std::path::Path;
use toml::Spanned;

// Nested files can select only an edition. Do not impose the top-level
// qrate layout or require source, tests, docs, a name or a version here.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Nested {
    schema_version: Option<Spanned<i64>>,
    qrate: Option<Edition>,
    dependencies: Option<Spanned<toml::Value>>,
    dev_dependencies: Option<Spanned<toml::Value>>,
}

#[derive(Deserialize)]
struct Edition {
    edition: Option<Spanned<String>>,
}

pub(super) fn validate(qrate: &CapturedQrate, root: &Path, route: &str) -> Result<(), Diagnostic> {
    for (label, bytes) in qrate.files() {
        if !label.contains('/') || !is_manifest(Path::new(label)) {
            continue;
        }
        let path = super::relative_source(root, &qrate.directory().join(label));
        let name = path.to_string_lossy();
        let source = text(&name, bytes)?;
        let problem = |reason: &str, span| {
            let mut d = error("invalid_graph", "qlirgo", format!("{route}. {reason}"));
            d.suggestion = Some("Use schema 2 and edition 2026 without dependency declarations, or give the fixture a different filename.".into());
            locate(d, &name, source, span)
        };
        if let Some(parent) = label.strip_suffix(LEGACY) {
            if let Some(other) = qrate.files().get(&format!("{parent}{CANONICAL}")) {
                if bytes != other {
                    return Err(problem("Conflicting nested manifest labels.", 0..0));
                }
                continue;
            }
        }
        let nested: Nested = toml::from_str(source).map_err(|e| {
            problem(
                &format!("Invalid nested manifest. {}", e.message()),
                e.span().unwrap_or(0..0),
            )
        })?;
        if nested.schema_version.as_ref().map(Spanned::get_ref)
            != Some(&i64::from(MANIFEST_SCHEMA_VERSION))
        {
            return Err(problem(
                "Expected schema 2 and edition 2026.",
                nested.schema_version.map_or(0..0, |s| s.span()),
            ));
        }
        let edition = nested.qrate.and_then(|q| q.edition);
        if edition.as_ref().map(|s| s.get_ref().as_str()) != Some(QLEISLI_EDITION) {
            return Err(problem(
                "Expected schema 2 and edition 2026.",
                edition.map_or(0..0, |s| s.span()),
            ));
        }
        if let Some(deps) = nested.dependencies.or(nested.dev_dependencies) {
            return Err(problem(
                "Nested manifests cannot select dependencies.",
                deps.span(),
            ));
        }
    }
    Ok(())
}
