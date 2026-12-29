//! Resolve each declared path relative to its owner. The filesystem is used
//! only in this capture phase. No lockfile or ancestor can redirect an edge.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use super::super::{
    error,
    manifest::{self, CapturedQrate, Dependency},
};
use crate::report::Diagnostic;
use crate::snapshot::InputDirectory;
use qleisli::qrate_graph::{Edge, Instance};

pub(super) struct Node {
    pub(super) qrate: CapturedQrate,
    pub(super) chain: Vec<String>,
    pub(super) edges: BTreeMap<String, Edge>,
    route: String,
}

pub(super) struct Graph {
    pub(super) root: String,
    pub(super) nodes: BTreeMap<String, Node>,
    directories: BTreeMap<(u64, u64), String>,
    root_path: PathBuf,
    pub(super) lock_overlap: Option<String>,
    root_ancestors: BTreeSet<(u64, u64)>,
    source_id: (u64, u64),
    pub(super) nested_dependency: bool,
    total: usize,
}

fn invalid(detail: impl Into<String>) -> Diagnostic {
    error("dependency_resolution", "qlirgo", detail)
}

fn directory(base: &Path, path: &str) -> Result<PathBuf, Diagnostic> {
    let mut result = base.to_owned();
    // Cache only within this one declared path, including prefixes later
    // cancelled by `..`. A different edge or capture gets a fresh check.
    let mut verified = BTreeSet::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => {
                result.push(name);
                if verified.contains(result.as_os_str()) {
                    continue;
                }
                if !std::fs::symlink_metadata(&result).is_ok_and(|m| m.is_dir()) {
                    return Err(invalid(format!(
                        "Missing or indirect dependency directory {path:?}"
                    )));
                }
                if std::fs::canonicalize(&result).ok().as_deref() != Some(result.as_path()) {
                    return Err(invalid(format!(
                        "Use the on-disk spelling of dependency directory {path:?}."
                    )));
                }
                verified.insert(result.as_os_str().to_owned());
            }
            Component::ParentDir if result.pop() => {}
            Component::CurDir => {}
            _ => return Err(invalid("A dependency needs a local relative path.")),
        }
    }
    Ok(result)
}

// Firmlinks and bind mounts can give an ancestor multiple canonical names.
fn ancestor_identities(path: &Path) -> Result<BTreeSet<(u64, u64)>, Diagnostic> {
    path.ancestors()
        .map(|ancestor| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let m = std::fs::metadata(ancestor)
                    .map_err(|e| invalid(format!("Cannot inspect ancestor {ancestor:?}: {e}")))?;
                Ok((m.dev(), m.ino()))
            }
            #[cfg(not(unix))]
            InputDirectory::open(ancestor)?.identity()
        })
        .collect()
}

fn require_target(
    dep: &Dependency,
    alias: &str,
    name: &str,
    version: &str,
    route: &str,
) -> Result<(), Diagnostic> {
    if dep.target(alias) != name {
        return Err(invalid(format!(
            "{route} selects {name}, expected {}. To use this qrate, set package = \"{name}\" on dependency {alias}.",
            dep.target(alias)
        )));
    }
    if let Some(exact) = &dep.version {
        if exact != version {
            return Err(error(
                "dependency_version",
                "qlirgo",
                format!("{route} requires exactly {exact}, found {version}."),
            ));
        }
    }
    Ok(())
}

impl Graph {
    pub(super) fn capture(root: CapturedQrate) -> Result<Self, Diagnostic> {
        let name = root.manifest().qrate.name.clone();
        let mut graph = Self {
            root: name.clone(),
            nodes: BTreeMap::new(),
            directories: BTreeMap::new(),
            root_path: root.directory().to_owned(),
            root_ancestors: ancestor_identities(root.directory())?,
            source_id: root.held_source().identity()?,
            nested_dependency: false,
            lock_overlap: None,
            total: 0,
        };
        graph.visit(root, &mut Vec::new(), name)?;
        Ok(graph)
    }

    fn visit(
        &mut self,
        qrate: CapturedQrate,
        stack: &mut Vec<String>,
        route: String,
    ) -> Result<(), Diagnostic> {
        let name = &qrate.manifest().qrate.name;
        if self.directories.len() >= 128 || stack.len() >= 64 {
            return Err(invalid(
                "Local graphs support at most 128 directories and 64 levels.",
            ));
        }
        self.total = self
            .total
            .saturating_add(qrate.files().values().map(Vec::len).sum::<usize>());
        if self.total > 256 << 20 {
            return Err(invalid("Local graph input exceeds 256 MiB."));
        }
        if let Some(other) = self.nodes.get(name) {
            if other.qrate.files() != qrate.files() {
                return Err(error(
                    "dependency_conflict",
                    "qlirgo",
                    format!(
                        "Conflicting {name} selections. {} selects {} ({}). {route} selects {} ({}).",
                        other.route,
                        other.qrate.manifest().qrate.version,
                        other.qrate.input_id(),
                        qrate.manifest().qrate.version,
                        qrate.input_id()
                    ),
                ));
            }
        }
        // Check every physical copy, even if equal logical nodes are coalesced.
        if !stack.is_empty() {
            self.nested_dependency |=
                ancestor_identities(qrate.directory())?.contains(&self.source_id);
            if qrate
                .input_identities
                .iter()
                .any(|id| self.root_ancestors.contains(id))
            {
                self.lock_overlap = Some(name.clone());
            }
        }
        super::nested::validate(&qrate, &self.root_path, &route)?;
        self.directories
            .insert(qrate.held_directory().identity()?, name.clone());
        stack.push(name.clone());
        let mut edges = BTreeMap::new();
        for (alias, dep) in &qrate.manifest().dependencies {
            let target = dep.target(alias);
            let next = format!("{route} -> {target} ({})", dep.path);
            let path = directory(qrate.directory(), &dep.path)
                .map_err(|e| invalid(format!("{next}. {}", e.message)))?;
            if stack.iter().any(|n| n == target) {
                return Err(error(
                    "dependency_cycle",
                    "qlirgo",
                    format!("Dependency cycle: {} -> {target}", stack.join(" -> ")),
                ));
            }
            let held = InputDirectory::open(&path)?;
            if let Some(known) = self.directories.get(&held.identity()?) {
                let existing = self
                    .nodes
                    .get(known)
                    .ok_or_else(|| invalid(format!("Cycle through {next} -> {known}")))?;
                require_target(
                    dep,
                    alias,
                    known,
                    &existing.qrate.manifest().qrate.version,
                    &next,
                )?;
            } else {
                let canonical = path.join("Qlirgo.toml");
                let label = match std::fs::symlink_metadata(&canonical) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => path.join("Qargo.toml"),
                    _ => canonical,
                };
                let child = manifest::capture_graph(Some(&label)).map_err(|mut d| {
                    if let Some(location) = &mut d.primary {
                        location.path =
                            super::relative_source(&self.root_path, &path.join(&location.path))
                                .to_string_lossy()
                                .into_owned();
                    }
                    d.message = format!("{next}. {}", d.message);
                    d
                })?;
                held.verify()?;
                if held.identity()? != child.held_directory().identity()? {
                    return Err(invalid(format!("Dependency directory changed at {next}")));
                }
                let selected = &child.manifest().qrate;
                require_target(dep, alias, &selected.name, &selected.version, &next)?;
                // Equal copies still resolve their own relative descendants.
                self.visit(child, stack, next)?;
            }
            edges.insert(
                alias.clone(),
                Edge {
                    target: target.into(),
                    path: dep.path.clone(),
                    version: dep.version.clone(),
                },
            );
        }
        qrate.held_directory().verify()?;
        self.nodes.entry(name.clone()).or_insert_with(|| Node {
            qrate,
            chain: stack.clone(),
            edges,
            route,
        });
        stack.pop();
        Ok(())
    }

    /// Capture the same selected graph again before and after an effect.
    pub(super) fn recapture(&self) -> Result<Self, Diagnostic> {
        let root = &self.nodes[&self.root].qrate;
        let path = root.directory().join(root.manifest_label());
        let current = Self::capture(manifest::capture_graph(Some(&path))?)?;
        let changed = || invalid("The captured qrate graph changed during repair.");
        if self.root != current.root
            || self.directories != current.directories
            || self.nodes.len() != current.nodes.len()
        {
            return Err(changed());
        }
        for (owner, node) in &self.nodes {
            let other = current.nodes.get(owner).ok_or_else(changed)?;
            let expected = &node.qrate;
            let actual = &other.qrate;
            expected.held_directory().verify()?;
            expected.held_source().verify()?;
            if expected.directory() != actual.directory()
                || expected.manifest_label() != actual.manifest_label()
                || expected.files() != actual.files()
                || node.edges != other.edges
                || expected.held_directory().identity()? != actual.held_directory().identity()?
                || expected.held_source().identity()? != actual.held_source().identity()?
            {
                return Err(changed());
            }
        }
        Ok(current)
    }

    pub(super) fn inputs(&self) -> BTreeMap<&str, Instance<'_>> {
        self.nodes
            .iter()
            .map(|(name, n)| {
                let m = n.qrate.manifest();
                (
                    name.as_str(),
                    Instance {
                        manifest_label: n.qrate.manifest_label(),
                        version: &m.qrate.version,
                        source_root: &m.source.root,
                        files: n.qrate.files(),
                        direct: n.edges.clone(),
                    },
                )
            })
            .collect()
    }
}
