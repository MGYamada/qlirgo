//! Discover, validate, and freeze a local qrate's declared inputs.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::report::Diagnostic;
use crate::snapshot::{self, Files, FrozenSources, InputDirectory};

pub(super) const MANIFEST_SCHEMA_VERSION: u32 = 2;
pub(super) const QLEISLI_EDITION: &str = "2026";
const EDITION_SELECTION: &str = "The edition selects the constitutional regime independently of \
    the compiler release and source grammar.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    #[serde(rename = "schema-version")]
    pub(super) schema_version: u32,
    pub(super) qrate: Qrate,
    pub(super) source: Root,
    pub(super) tests: Root,
    pub(super) docs: Root,
    #[serde(default)]
    pub(super) dependencies: BTreeMap<String, Dependency>,
}

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dependency {
    pub(super) path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) package: Option<String>,
}

impl Dependency {
    pub(super) fn target<'a>(&'a self, alias: &'a str) -> &'a str {
        self.package.as_deref().unwrap_or(alias)
    }
}

fn invalid_dependency(message: impl Into<String>) -> Diagnostic {
    let mut d = Diagnostic::error("invalid_manifest", "qlirgo", message);
    d.suggestion = Some("Use [dependencies] with a direct alias, a local path and optionally an exact version. The linked Qleisli toolchain selects its canonical std. Keep Rust dependencies in developer Cargo.toml outside the qrate.".into());
    d
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Qrate {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) edition: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Root {
    pub(super) root: String,
}

pub(super) struct CapturedQrate {
    directory: PathBuf,
    manifest: Manifest,
    manifest_name: String,
    files: Files,
    input_id: String,
    sources: FrozenSources,
    held_directory: InputDirectory,
    held_source: InputDirectory,
    pub(super) input_identities: Vec<(u64, u64)>,
    proofs: Option<Files>,
}

impl CapturedQrate {
    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn single(self) -> Result<Self, Diagnostic> {
        if !self.manifest.dependencies.is_empty() {
            let mut diagnostic = Diagnostic::error(
                "graph_operation",
                "qlirgo",
                "Local dependency graphs do not support build, test, doc --test, run or sample yet. Track these commands in qlirgo #347 (v0.4.4).",
            );
            diagnostic.suggestion = Some(
                "Use qlirgo check --trial to check the graph. Use fmt, lint or doc for syntax only on the root qrate.".into(),
            );
            return Err(diagnostic);
        }
        Ok(self)
    }

    pub(super) fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub(super) fn manifest_label(&self) -> &str {
        &self.manifest_name
    }

    pub(super) fn files(&self) -> &Files {
        &self.files
    }

    /// Derive an in-memory trial for a strictly shrinking, existing source.
    pub(super) fn with_repair(&mut self, path: &str, bytes: &[u8]) -> Result<(), Diagnostic> {
        let unavailable = || {
            Diagnostic::error(
                "invalid_lint_repair",
                "input",
                "Expected one shorter replacement in the captured source root.",
            )
        };
        let local = path
            .strip_prefix(&format!("{}/", self.manifest.source.root))
            .ok_or_else(unavailable)?;
        let original = self.sources.files().get(local).ok_or_else(unavailable)?;
        if bytes.len() >= original.len() || self.files.get(path) != Some(original) {
            return Err(unavailable());
        }
        let mut files = self.sources.files().clone();
        files.insert(local.to_owned(), bytes.to_vec());
        self.sources = FrozenSources::from_files(files)?;
        self.files.insert(path.to_owned(), bytes.to_vec());
        self.input_id = snapshot::digest_files("qlirgo.qrate.v1", &self.files);
        Ok(())
    }

    /// Classify an explicit auxiliary input without opening its leaf again.
    /// An absent file in a declared root cannot become a new live input.
    pub(super) fn declared_input(&self, path: &Path) -> Result<Option<&[u8]>, Diagnostic> {
        let Some(name) = path.file_name() else {
            return Ok(None);
        };
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let absolute = fs::canonicalize(parent)
            .map_err(|failure| {
                Diagnostic::error(
                    "input",
                    "qlirgo",
                    format!("Cannot resolve input directory: {failure}"),
                )
            })?
            .join(name);
        let Ok(relative) = absolute.strip_prefix(&self.directory) else {
            return Ok(None);
        };
        let manifest = &self.manifest;
        if [&manifest.source, &manifest.tests, &manifest.docs]
            .iter()
            .any(|root| relative.starts_with(&root.root))
        {
            let label = snapshot::portable_relative(relative)?;
            return self
                .files
                .get(&label)
                .map(|bytes| Some(bytes.as_slice()))
                .ok_or_else(|| {
                    Diagnostic::error(
                        "input",
                        "qlirgo",
                        format!("Input {label:?} was absent from the captured qrate."),
                    )
                });
        }
        Ok(None)
    }

    pub(super) fn input_id(&self) -> &str {
        &self.input_id
    }

    pub(super) fn sources(&self) -> &FrozenSources {
        &self.sources
    }

    /// Actual qrate manifest and nested source manifests from this one capture.
    /// Source-root manifests retain their normal nearest-manifest precedence.
    pub(super) fn source_configuration(&self) -> Files {
        let mut configuration = Files::from([(
            "Qlirgo.toml".to_owned(),
            self.files[&self.manifest_name].clone(),
        )]);
        let (nested, _) =
            crate::support::manifest::source_manifests(&self.files, &self.manifest.source.root)
                .expect("captured manifest pairs validated");
        configuration.extend(nested);
        configuration
    }

    pub(super) fn configuration_paths(&self, configuration: &Files) -> BTreeMap<String, String> {
        let root = &self.manifest.source.root;
        configuration
            .keys()
            .map(|label| {
                let actual = crate::support::manifest::NAMES
                    .iter()
                    .map(|name| {
                        let path = Path::new(label).with_file_name(name);
                        format!("{root}/{}", path.display())
                    })
                    .find(|path| self.files.contains_key(path))
                    .unwrap_or_else(|| self.manifest_name.clone());
                (label.clone(), actual)
            })
            .collect()
    }

    pub(super) fn proofs(&self) -> Option<&Files> {
        self.proofs.as_ref()
    }

    pub(super) fn documentation_tests(&self) -> (Files, Files) {
        (
            self.qlt_files(&self.manifest.source.root),
            self.qlt_files(&self.manifest.tests.root),
        )
    }

    pub(super) fn documentation_markdown(&self) -> Files {
        self.files_in_root(&self.manifest.docs.root, "md")
    }

    pub(super) fn has_documentation_markdown(&self) -> bool {
        let prefix = format!("{}/", self.manifest.docs.root);
        self.files
            .keys()
            .any(|name| name.starts_with(&prefix) && name.ends_with(".md"))
    }

    fn qlt_files(&self, root: &str) -> Files {
        self.files_in_root(root, "qlt")
    }

    fn files_in_root(&self, root: &str, extension: &str) -> Files {
        let prefix = format!("{root}/");
        self.files
            .iter()
            .filter_map(|(label, bytes)| {
                let relative = label.strip_prefix(&prefix)?;
                (Path::new(relative)
                    .extension()
                    .is_some_and(|value| value == extension))
                .then(|| (relative.to_owned(), bytes.clone()))
            })
            .collect()
    }

    pub(super) fn held_directory(&self) -> &InputDirectory {
        &self.held_directory
    }

    pub(super) fn held_source(&self) -> &InputDirectory {
        &self.held_source
    }
}

pub(super) fn editor_artifact(s: &str) -> bool {
    let name = match s.rfind('/') {
        Some(idx) => &s[idx + 1..],
        None => s,
    };
    if name == ".DS_Store" || name == "Thumbs.db" {
        return true;
    }
    if name.starts_with("._") {
        return true;
    }
    if name.ends_with('~') {
        return true;
    }
    name.strip_prefix('.')
        .is_some_and(|rest| rest.ends_with(".swp"))
}

fn discover(explicit: Option<&Path>) -> Result<PathBuf, Diagnostic> {
    if let Some(path) = explicit {
        if fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) {
            return Err(Diagnostic::error(
                "input",
                "qlirgo",
                format!(
                    "--manifest-path expects a manifest file, such as {:?}.",
                    path.join(crate::support::manifest::CANONICAL)
                ),
            ));
        }
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|e| {
        Diagnostic::error(
            "manifest_discovery",
            "qlirgo",
            format!("Cannot read current directory: {e}"),
        )
    })?;
    for directory in cwd.ancestors() {
        for name in crate::support::manifest::NAMES {
            let path = directory.join(name);
            match fs::symlink_metadata(&path) {
                Ok(_) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(Diagnostic::error(
                        "manifest_discovery",
                        "qlirgo",
                        format!("Cannot inspect {name}: {e}"),
                    ));
                }
            }
        }
    }
    Err(Diagnostic::error(
        "manifest_missing",
        "qlirgo",
        "No Qlirgo.toml found in the current or ancestor directories.",
    ))
}

fn root_path(value: &str) -> Result<PathBuf, Diagnostic> {
    let path = Path::new(value);
    if value.is_empty()
        || value.contains('\\')
        || value
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path
            .components()
            .next()
            .is_some_and(|part| part.as_os_str() == "target")
    {
        return Err(Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            format!("Invalid qrate-relative root: {value}"),
        ));
    }
    Ok(path.to_path_buf())
}

pub(super) fn valid_qrate_version(value: &str) -> bool {
    let decimal = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|c| c.is_ascii_digit())
            && (part.len() == 1 || !part.starts_with('0'))
    };
    let (core, prerelease) = match value.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (value, None),
    };
    let mut parts = core.split('.');
    if !(0..3).all(|_| parts.next().is_some_and(decimal)) || parts.next().is_some() {
        return false;
    }
    prerelease.is_none_or(|prerelease| {
        prerelease.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && (!part.bytes().all(|c| c.is_ascii_digit()) || decimal(part))
        })
    })
}

pub(super) const QRATE_NAME_RULE: &str = "Qrate names must begin with an ASCII letter and contain only ASCII letters, digits, hyphens and underscores. The name std is reserved for the bundled standard library.";

pub(super) fn valid_qrate_name(name: &str) -> bool {
    if name == "std" {
        return false;
    }
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {
            chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        }
        _ => false,
    }
}

fn validate_manifest_fields(manifest: &Manifest) -> Result<Vec<PathBuf>, Diagnostic> {
    let Some(edition) = &manifest.qrate.edition else {
        let mut diagnostic = Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            format!(
                "[qrate].edition is required and must be an explicit string; there is no default edition. {EDITION_SELECTION}"
            ),
        );
        diagnostic.suggestion = Some("Add edition = \"2026\" under [qrate].".into());
        return Err(diagnostic);
    };
    if edition != QLEISLI_EDITION {
        let mut diagnostic = Diagnostic::error(
            "unsupported_edition",
            "qlirgo",
            format!(
                "Unsupported Qleisli edition {edition:?}; only \"2026\" is supported. {EDITION_SELECTION}"
            ),
        );
        diagnostic.suggestion = Some("Set edition = \"2026\" under [qrate].".into());
        return Err(diagnostic);
    }
    if !valid_qrate_name(&manifest.qrate.name) {
        return Err(Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            QRATE_NAME_RULE,
        ));
    }
    if !valid_qrate_version(&manifest.qrate.version) {
        return Err(Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            "Qrate version must be canonical decimal MAJOR.MINOR.PATCH with an optional -PRERELEASE suffix of nonempty dot-separated ASCII letters, digits or hyphens; numeric identifiers must not have leading zeroes.",
        ));
    }
    let roots = [
        &manifest.source.root,
        &manifest.tests.root,
        &manifest.docs.root,
    ]
    .into_iter()
    .map(|root| root_path(root))
    .collect::<Result<Vec<_>, _>>()?;
    if roots.iter().enumerate().any(|(index, root)| {
        roots
            .iter()
            .enumerate()
            .any(|(other_index, other)| index != other_index && root.starts_with(other))
    }) {
        return Err(Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            "Source, test and documentation roots must not overlap.",
        ));
    }
    Ok(roots)
}

fn open_roots(
    roots: &[PathBuf],
    directory: &InputDirectory,
    proofs: Option<&InputDirectory>,
) -> Result<Vec<InputDirectory>, Diagnostic> {
    let reserved_target = directory.directory_identity_if_exists(std::ffi::OsStr::new("target"))?;
    let proof_id = proofs.map(InputDirectory::identity).transpose()?;
    if proof_id.is_some() && proof_id == reserved_target {
        return Err(Diagnostic::error(
            "doc_output",
            "qlirgo",
            "The proof root overlaps target.",
        ));
    }
    let mut resolved_roots = Vec::new();
    let mut held_roots = Vec::new();
    for root in roots {
        let mut held = directory.clone();
        let mut identities = Vec::new();
        for component in root.components() {
            held = held
                .child_if_exists(component.as_os_str())
                .map_err(|error| {
                    Diagnostic::error(
                        "invalid_manifest",
                        "qlirgo",
                        format!(
                            "Cannot open declared root {root:?} without symlinks: {}",
                            error.message
                        ),
                    )
                })?
                .ok_or_else(|| {
                    Diagnostic::error(
                        "invalid_manifest",
                        "qlirgo",
                        format!(
                            "Declared root {root:?} is missing. Create the directory and try again."
                        ),
                    )
                })?;
            identities.push(held.identity()?);
        }
        resolved_roots.push(identities);
        held_roots.push(held);
    }
    // Compare filesystem objects after rejecting symlinks, not normalized spellings.
    for (index, identities) in resolved_roots.iter().enumerate() {
        if reserved_target
            .as_ref()
            .is_some_and(|target| identities.contains(target))
        {
            return Err(Diagnostic::error(
                "invalid_manifest",
                "qlirgo",
                "Declared roots must not include the reserved target directory or any filesystem alias of it.",
            ));
        }
        if proof_id.is_some_and(|proof| identities.contains(&proof)) {
            return Err(Diagnostic::error(
                "doc_output",
                "qlirgo",
                "The proof root must be separate from declared qrate roots.",
            ));
        }
        let root = identities.last().expect("nonempty declared root");
        if resolved_roots
            .iter()
            .enumerate()
            .any(|(other_index, other)| index != other_index && other.contains(root))
        {
            return Err(Diagnostic::error(
                "invalid_manifest",
                "qlirgo",
                "Source, test and documentation roots must not overlap.",
            ));
        }
    }
    Ok(held_roots)
}

pub(super) fn capture(explicit: Option<&Path>) -> Result<CapturedQrate, Diagnostic> {
    capture_graph(explicit)?.single()
}

pub(super) fn capture_graph(explicit: Option<&Path>) -> Result<CapturedQrate, Diagnostic> {
    capture_inputs(explicit, false, |_| {})
}

pub(super) fn capture_document(
    explicit: Option<&Path>,
    include_proofs: bool,
) -> Result<CapturedQrate, Diagnostic> {
    capture_inputs(explicit, include_proofs, |_| {})
}

#[cfg(test)]
fn capture_with_hook(
    explicit: Option<&Path>,
    after_validation: impl FnOnce(&Path),
) -> Result<CapturedQrate, Diagnostic> {
    capture_inputs(explicit, false, after_validation)
}

fn capture_inputs(
    explicit: Option<&Path>,
    include_proofs: bool,
    after_validation: impl FnOnce(&Path),
) -> Result<CapturedQrate, Diagnostic> {
    with_selected_manifest(explicit, |directory, held_directory, selected| {
        let SelectedManifest {
            manifest,
            name: manifest_name,
            files: manifests,
            roots,
        } = selected;
        let proof_root = include_proofs
            .then(|| held_directory.child(OsStr::new("proofs")))
            .transpose()?;
        let held_roots = open_roots(&roots, held_directory, proof_root.as_ref())?;
        after_validation(directory);
        let mut files = manifests;
        let mut budget = snapshot::QrateInputBudget::with_manifests(&files)?;
        for (index, (root, held)) in [
            &manifest.source.root,
            &manifest.tests.root,
            &manifest.docs.root,
        ]
        .into_iter()
        .zip(&held_roots)
        .enumerate()
        {
            let captured = held.collect_qrate_inputs(index == 0, &mut budget)?;
            for (path, bytes) in captured {
                files.insert(format!("{root}/{path}"), bytes);
            }
        }
        // Reject nested pair conflicts before selecting a checker or publishing any effects.
        let nested: Files = files
            .iter()
            .filter_map(|(label, bytes)| {
                let relative = label.strip_prefix(&format!("{}/", manifest.source.root))?;
                crate::support::manifest::is_manifest(Path::new(relative))
                    .then(|| (relative.to_owned(), bytes.clone()))
            })
            .collect();
        // Graph binding also reads nested manifests in the test and docs roots.
        // Preflight their full labels before calling the pinned frontend.
        for (label, bytes) in &files {
            if label.contains('/') && crate::support::manifest::is_manifest(Path::new(label)) {
                crate::support::manifest::text(label, bytes)?;
            }
        }
        crate::support::manifest::normalize(&nested)?;
        let prefix = format!("{}/", manifest.source.root);
        let sources = files
            .iter()
            .filter_map(|(path, bytes)| {
                path.strip_prefix(&prefix)
                    .filter(|path| Path::new(path).extension().is_some_and(|ext| ext == "qli"))
                    .map(|path| (path.to_string(), bytes.clone()))
            })
            .collect();
        let sources = FrozenSources::from_files(sources)?;
        let input_id = snapshot::digest_files("qlirgo.qrate.v1", &files);
        let proofs = proof_root
            .map(|root| root.collect(Some("lean")))
            .transpose()?;
        Ok(CapturedQrate {
            directory: directory.to_owned(),
            manifest,
            manifest_name,
            files,
            input_id,
            sources,
            held_directory: held_directory.clone(),
            held_source: held_roots[0].clone(),
            input_identities: held_roots
                .iter()
                .map(InputDirectory::identity)
                .collect::<Result<_, _>>()?,
            proofs,
        })
    })
}

pub(super) struct SelectedManifest {
    pub(super) manifest: Manifest,
    pub(super) name: String,
    pub(super) files: Files,
    roots: Vec<PathBuf>,
}

/// Select and validate a manifest without traversing its source, test or documentation roots.
pub(super) fn with_selected_manifest<T>(
    explicit: Option<&Path>,
    use_manifest: impl FnOnce(&Path, &InputDirectory, SelectedManifest) -> Result<T, Diagnostic>,
) -> Result<T, Diagnostic> {
    let path = discover(explicit)?;
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let directory = fs::canonicalize(directory).map_err(|error| {
        Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            format!("Cannot resolve qrate directory: {error}"),
        )
    })?;
    let held_directory = InputDirectory::open(&directory)?;
    held_directory.with_manifest_identities(|mut manifests, identities| {
        let requested = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                Diagnostic::error(
                    "invalid_manifest",
                    "qlirgo",
                    "Manifest must name an ordinary UTF-8 file.",
                )
            })?;
        // Keep an alias of an existing conventional file in the same pair. A distinct
        // case-sensitive file with identical contents remains a custom manifest.
        let custom = if crate::support::manifest::NAMES.contains(&requested) {
            if explicit.is_some() && !manifests.contains_key(requested) {
                return Err(Diagnostic::error(
                    "invalid_manifest",
                    "qlirgo",
                    "Explicit manifest path does not exist.",
                ));
            }
            None
        } else {
            let (bytes, identity) =
                held_directory.read_regular_with_identity(OsStr::new(requested))?;
            (!identities.contains(&identity)).then_some(bytes)
        };
        let manifest_name = if let Some(bytes) = custom {
            manifests.insert(requested.to_owned(), bytes);
            requested.to_owned()
        } else {
            crate::support::manifest::selected_name(&manifests)?
                .ok_or_else(|| {
                    Diagnostic::error(
                        "manifest_missing",
                        "qlirgo",
                        "Manifest disappeared during capture.",
                    )
                })?
                .to_owned()
        };
        let (manifest, roots) = parse_manifest(&manifest_name, &manifests[&manifest_name])?;
        use_manifest(
            &directory,
            &held_directory,
            SelectedManifest {
                manifest,
                name: manifest_name,
                files: manifests,
                roots,
            },
        )
    })
}

fn dependency_identifier(alias: &str) -> bool {
    use qleisli::frontend::lexer::{Token, TokenKind, lex};
    matches!(
        lex(alias).as_deref(),
        Ok([Token { kind: TokenKind::Ident(id), .. }, Token { kind: TokenKind::Eof, .. }])
            if id == alias && id != "_"
    )
}

fn dependency_path_error(s: &str) -> Option<&'static str> {
    if s.is_empty() {
        return Some("empty path");
    }
    let bytes = s.as_bytes();
    if bytes[0] == b'/' || bytes[0] == b'\\' {
        return Some("absolute path");
    }
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some("absolute path");
    }
    if bytes.iter().any(|&b| b == b'\\' || b == b':' || b == 0) {
        return Some("invalid path character");
    }
    if bytes[bytes.len() - 1] == b'/' {
        return Some("remove the trailing slash");
    }
    if s.contains("//") {
        return Some("empty component");
    }
    None
}

pub(super) const WORKSPACE_HINT: &str = "Workspaces are not supported. Each root qrate has its own Qlirgo.lock. Select a member with --manifest-path=app/Qlirgo.toml.";

// On a typed decoding failure, attribute the error only if decoding
// just the dependency entries reproduces it at the same source location.
#[derive(Deserialize)]
struct DependencyFields {
    #[serde(rename = "dependencies")]
    _entries: BTreeMap<String, Dependency>,
}

pub(super) fn parse_manifest(
    name: &str,
    bytes: &[u8],
) -> Result<(Manifest, Vec<PathBuf>), Diagnostic> {
    let text = crate::support::manifest::text(name, bytes)?;
    let invalid_toml = |error: toml::de::Error, dependency: bool| {
        let mut reason = error.message().lines().collect::<Vec<_>>().join(" ");
        if reason.trim().is_empty() {
            reason = match error
                .span()
                .and_then(|span| text.get(span.start..))
                .and_then(|tail| tail.chars().next())
                .filter(|c| c.is_control())
            {
                Some(c) => format!(
                    "Invalid TOML syntax at control character U+{:04X}.",
                    u32::from(c)
                ),
                None => "Invalid TOML syntax.".into(),
            };
        }
        let diagnostic = if dependency {
            invalid_dependency(reason)
        } else {
            Diagnostic::error("invalid_manifest", "qlirgo", reason)
        };
        crate::support::manifest::locate(diagnostic, name, text, error.span().unwrap_or(0..0))
    };
    let parsed: toml::Value = toml::from_str(text).map_err(|e| invalid_toml(e, false))?;
    if parsed
        .get("schema-version")
        .and_then(toml::Value::as_integer)
        .is_some_and(|version| version != i64::from(MANIFEST_SCHEMA_VERSION))
    {
        let mut diagnostic = Diagnostic::error(
            "unsupported_manifest_version",
            "qlirgo",
            "Only manifest schema-version 2 is supported.",
        );
        diagnostic.suggestion = Some(
            "Migrate Qlirgo.toml to schema-version = 2 and add edition = \"2026\" under [qrate]."
                .into(),
        );
        return Err(diagnostic);
    }
    if parsed.get("workspace").is_some() {
        let mut d = Diagnostic::error(
            "invalid_manifest",
            "qlirgo",
            "A [workspace] table cannot select a qrate.",
        );
        d.suggestion = Some(WORKSPACE_HINT.into());
        return Err(d);
    }
    if parsed.get("dev-dependencies").is_some() {
        return Err(invalid_dependency(
            "Development dependency tables are unsupported.",
        ));
    }
    let roots: Vec<_> = [("source", "src"), ("tests", "tests"), ("docs", "docs")]
        .into_iter()
        .filter(|(name, _)| parsed.get(*name).is_none())
        .collect();
    if !roots.is_empty() {
        let edition_only = parsed.as_table().is_some_and(|tables| tables.len() == 2)
            && parsed
                .get("schema-version")
                .and_then(toml::Value::as_integer)
                == Some(i64::from(MANIFEST_SCHEMA_VERSION))
            && parsed
                .get("qrate")
                .and_then(toml::Value::as_table)
                .is_some_and(|qrate| {
                    qrate.len() == 1
                        && qrate.get("edition").and_then(toml::Value::as_str)
                            == Some(QLEISLI_EDITION)
                });
        let missing = roots
            .iter()
            .map(|(name, _)| format!("[{name}]"))
            .collect::<Vec<_>>()
            .join(", ");
        let message = if edition_only {
            format!(
                "{name} holds standalone Qleisli edition configuration. A qrate also requires [qrate].name, [qrate].version and the {missing} tables."
            )
        } else {
            format!("{name} is missing required qrate tables: {missing}.")
        };
        let mut diagnostic = Diagnostic::error(
            if edition_only {
                "edition_only_manifest"
            } else {
                "invalid_manifest"
            },
            "qlirgo",
            message,
        );
        let tables = roots
            .iter()
            .map(|(name, root)| format!("[{name}]\nroot = \"{root}\""))
            .collect::<Vec<_>>()
            .join("\n\n");
        let name_and_version = if edition_only {
            "Set name and version under [qrate]. "
        } else {
            ""
        };
        diagnostic.suggestion = Some(
            format!("{name_and_version}Add these tables with paths to existing directories inside the qrate:\n{tables}").into(),
        );
        return Err(diagnostic);
    }
    // Decode the original text to preserve TOML field types; Value converts datetimes to strings.
    let manifest: Manifest = toml::from_str(text).map_err(|e: toml::de::Error| {
        let dependency = parsed.get("dependencies").is_some()
            && e.span().is_some()
            && toml::from_str::<DependencyFields>(text)
                .is_err_and(|d| d.span() == e.span() && d.message() == e.message());
        invalid_toml(e, dependency)
    })?;
    let roots = validate_manifest_fields(&manifest)?;
    for (alias, dep) in &manifest.dependencies {
        let fail = |message: String| invalid_dependency(format!("Dependency {alias:?}: {message}"));
        if alias == "std" || dep.target(alias) == "std" {
            return Err(fail(
                "std is reserved for the bundled standard library.".into(),
            ));
        }
        if !dependency_identifier(alias) {
            let replacement = alias.replace('-', "_");
            let hint = if valid_qrate_name(alias) && dependency_identifier(&replacement) {
                format!(
                    " Use {replacement} = {{ package = {:?}, path = {:?} }}.",
                    dep.target(alias),
                    dep.path
                )
            } else {
                String::new()
            };
            return Err(fail(format!(
                "the alias must be a Qleisli identifier.{hint}"
            )));
        }
        if !valid_qrate_name(dep.target(alias)) {
            return Err(fail(format!(
                "invalid package name {:?}. {QRATE_NAME_RULE}",
                dep.target(alias)
            )));
        }
        if let Some(reason) = dependency_path_error(&dep.path) {
            return Err(fail(format!(
                "path {:?}: {reason}. Use a relative path with / separators.",
                dep.path
            )));
        }
        if let Some(version) = dep.version.as_deref().filter(|v| !valid_qrate_version(v)) {
            return Err(fail(format!(
                "version {version:?} must be an exact version such as \"0.1.0\"."
            )));
        }
    }
    Ok((manifest, roots))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn paired_manifest_mutations_cannot_be_accepted_after_validation() {
        for name in ["Qlirgo.toml", "Qargo.toml"] {
            let home = tempfile::tempdir().unwrap();
            for path in ["src", "tests", "docs"] {
                fs::create_dir(home.path().join(path)).unwrap();
            }
            let raw = "schema-version=2\n[qrate]\nname=\"bound\"\nversion=\"0.2.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n";
            fs::write(home.path().join("Qlirgo.toml"), raw).unwrap();
            fs::write(home.path().join("Qargo.toml"), raw).unwrap();
            let selected = home.path().join("Qlirgo.toml");
            let result = capture_with_hook(Some(&selected), |_| {
                fs::remove_file(home.path().join(name)).unwrap();
            });
            assert!(result.is_err());
        }
        let home = tempfile::tempdir().unwrap();
        for path in ["src", "tests", "docs"] {
            fs::create_dir(home.path().join(path)).unwrap();
        }
        let raw = "schema-version=2\n[qrate]\nname=\"bound\"\nversion=\"0.2.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n";
        fs::write(home.path().join("Qlirgo.toml"), raw).unwrap();
        let result = capture_with_hook(Some(&home.path().join("Qlirgo.toml")), |_| {
            fs::write(home.path().join("Qargo.toml"), raw).unwrap();
        });
        assert!(result.is_err());
    }

    #[test]
    fn qrate_configuration_uses_only_captured_owning_and_source_root_manifests() {
        let home = tempfile::tempdir().unwrap();
        for path in ["inputs/src/nested", "tests", "docs"] {
            fs::create_dir_all(home.path().join(path)).unwrap();
        }
        let owning = "schema-version=2\n[qrate]\nname=\"configuration\"\nversion=\"0.1.0\"\nedition=\"2026\"\n[source]\nroot=\"inputs/src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n";
        fs::write(home.path().join("Qlirgo.toml"), owning).unwrap();
        // This intermediate ancestor is outside the explicit source boundary.
        fs::write(
            home.path().join("inputs/Qlirgo.toml"),
            "invalid intermediate manifest",
        )
        .unwrap();
        let captured = capture(Some(&home.path().join("Qlirgo.toml"))).unwrap();
        assert_eq!(
            captured.source_configuration(),
            Files::from([("Qlirgo.toml".to_owned(), owning.as_bytes().to_vec())])
        );
        assert!(!captured.files().contains_key("inputs/Qlirgo.toml"));
        let root = "schema-version=2\n[qrate]\nedition='2026'\n# exact source-root configuration\n";
        let nested = "schema-version=2\n[qrate]\nedition='2027'\n";
        fs::write(home.path().join("inputs/src/Qlirgo.toml"), root).unwrap();
        fs::write(home.path().join("inputs/src/nested/Qlirgo.toml"), nested).unwrap();
        let changed = capture(Some(&home.path().join("Qlirgo.toml"))).unwrap();
        assert_eq!(
            changed.source_configuration(),
            Files::from([
                ("Qlirgo.toml".to_owned(), root.as_bytes().to_vec()),
                ("nested/Qlirgo.toml".to_owned(), nested.as_bytes().to_vec()),
            ])
        );
        assert_eq!(
            captured.sources().source_id(),
            changed.sources().source_id()
        );
        assert_ne!(captured.input_id(), changed.input_id());
        assert_ne!(
            crate::adapter::configuration_id(&captured.source_configuration()),
            crate::adapter::configuration_id(&changed.source_configuration())
        );
        fs::write(home.path().join("inputs/src/nested/Qlirgo.toml"), root).unwrap();
        assert_eq!(
            changed.source_configuration()["nested/Qlirgo.toml"],
            nested.as_bytes()
        );
    }

    #[test]
    fn invalid_manifest_directories_cannot_disappear_from_qrate_configuration() {
        for invalid in ["src/Qlirgo.toml", "src/nested/Qlirgo.toml"] {
            let root = tempfile::tempdir().unwrap();
            for path in [invalid, "tests", "docs"] {
                fs::create_dir_all(root.path().join(path)).unwrap();
            }
            fs::write(root.path().join("Qlirgo.toml"), "schema-version=2\n[qrate]\nname=\"bound\"\nversion=\"1.0.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n").unwrap();
            let diagnostic = capture(Some(&root.path().join("Qlirgo.toml")))
                .err()
                .unwrap();
            assert_eq!(diagnostic.category, "compiler");
            assert!(diagnostic.message.contains("regular"));
        }
    }

    #[test]
    fn validated_root_and_its_ancestor_cannot_be_redirected_before_capture() {
        for replaced in ["inputs/src", "inputs", "tests", "docs"] {
            let home = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            fs::create_dir_all(home.path().join("inputs/src")).unwrap();
            fs::create_dir(home.path().join("tests")).unwrap();
            fs::create_dir(home.path().join("docs")).unwrap();
            fs::write(home.path().join("inputs/src/inside.qli"), "inside").unwrap();
            fs::create_dir(outside.path().join("src")).unwrap();
            fs::write(outside.path().join("outside.qli"), "outside").unwrap();
            fs::write(outside.path().join("src/outside.qli"), "outside").unwrap();
            fs::write(home.path().join("Qlirgo.toml"), "schema-version = 2\n[qrate]\nname = \"race\"\nversion = \"0.1.0\"\nedition = \"2026\"\n[source]\nroot = \"inputs/src\"\n[tests]\nroot = \"tests\"\n[docs]\nroot = \"docs\"\n").unwrap();
            let result = capture_with_hook(Some(&home.path().join("Qlirgo.toml")), |directory| {
                fs::rename(directory.join(replaced), directory.join("old")).unwrap();
                symlink(outside.path(), directory.join(replaced)).unwrap();
            });
            assert!(
                result.is_err(),
                "captured a replaced declared root: {replaced}"
            );
        }
    }
}
