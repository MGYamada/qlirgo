//! Validate capture, reachability, direct declarations and identities independently.
// Copyright 2026 Qleisli Project Contributors. SPDX-License-Identifier: Apache-2.0.

use super::*;
use std::collections::BTreeSet;

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}

fn digest(domain: &str, files: &BTreeMap<String, impl AsRef<[u8]>>) -> String {
    let mut hash = Sha256::new();
    field(&mut hash, domain.as_bytes());
    hash.update(&(files.len() as u64).to_be_bytes());
    for (name, bytes) in files {
        field(&mut hash, name.as_bytes());
        field(&mut hash, bytes.as_ref());
    }
    format!("sha256:{}", hash.finish())
}

/// Independently derive the same content ID used by the toolchain selector.
pub fn linked_std_id() -> Result<String, Failure> {
    let bundle = bundled_std().map_err(|d| Failure::graph(d.message))?;
    let mut files = BTreeMap::from([(String::from("manifest:std"), bundle.manifest())]);
    for (name, text) in bundle.modules() {
        if files.insert(format!("module:{name}"), text).is_some() {
            return Err(Failure::graph("Duplicate bundled module"));
        }
    }
    Ok(digest("qlirgo.bundled-std.v1", &files))
}

fn identifier(s: &str) -> bool {
    matches!(lex(s).as_deref(), Ok([Token{kind: TokenKind::Ident(name),..}, Token{kind: TokenKind::Eof,..}]) if name == s && s != "_")
}

fn sha_label(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn exact_version(version: &str) -> bool {
    let numeric = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_digit())
            && (s.len() == 1 || !s.starts_with('0'))
    };
    let (core, suffix) = version
        .split_once('-')
        .map_or((version, None), |(s, p)| (s, Some(p)));
    let mut parts = core.split('.');
    (0..3).all(|_| parts.next().is_some_and(numeric))
        && parts.next().is_none()
        && suffix.is_none_or(|s| {
            s.split('.').all(|id| {
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && (!id.bytes().all(|b| b.is_ascii_digit()) || numeric(id))
            })
        })
}

fn relative(path: &str) -> bool {
    !path.contains(['\\', ':', '\0']) && path.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

fn parse(bytes: &[u8]) -> Result<toml::Table, Failure> {
    if bytes.len() > 65536 {
        return Err(Failure::graph("Manifest exceeds 65536 bytes"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| Failure::graph("Invalid manifest encoding"))?;
    let value: toml::Table = text
        .parse()
        .map_err(|_| Failure::graph("Invalid manifest"))?;
    if value
        .get("schema-version")
        .and_then(toml::Value::as_integer)
        != Some(2)
        || value
            .get("qrate")
            .and_then(|v| v.get("edition"))
            .and_then(toml::Value::as_str)
            != Some("2026")
    {
        return Err(Failure::graph("Expected schema 2 and edition 2026"));
    }
    Ok(value)
}

fn selected<'a>(files: &'a BTreeMap<String, Vec<u8>>, prefix: &str) -> Result<&'a [u8], Failure> {
    match (
        files.get(&format!("{prefix}Qlirgo.toml")),
        files.get(&format!("{prefix}Qargo.toml")),
    ) {
        (Some(a), Some(b)) if a != b => Err(Failure::graph("Conflicting manifest labels")),
        (Some(v), _) | (_, Some(v)) => Ok(v),
        _ => Err(Failure::graph("Missing manifest")),
    }
}

impl Instance<'_> {
    fn validate(&self, name: &str) -> Result<BTreeMap<String, String>, Failure> {
        let bad = || Failure::graph(format!("Manifest or edge mismatch for {name}"));
        let label = self.manifest_label;
        if !relative(label) || label.contains('/') || label.eq_ignore_ascii_case("Qlirgo.lock") {
            return Err(bad());
        }
        // Conventional labels must agree even when the caller selected
        // a different file. Only the selected bytes declare this node.
        if self.files.contains_key("Qlirgo.toml") || self.files.contains_key("Qargo.toml") {
            selected(self.files, "")?;
        }
        let t = parse(self.files.get(label).ok_or_else(bad)?)?;
        if name == "std"
            || !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !exact_version(self.version)
            || t["qrate"].as_table().is_none_or(|q| q.len() != 3)
            || ["source", "tests", "docs"].iter().any(|k| {
                t.get(*k)
                    .and_then(toml::Value::as_table)
                    .is_none_or(|r| r.len() != 1)
            })
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || t.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "schema-version" | "qrate" | "source" | "tests" | "docs" | "dependencies"
                )
            })
            || t["qrate"].get("name").and_then(toml::Value::as_str) != Some(name)
            || t["qrate"].get("version").and_then(toml::Value::as_str) != Some(self.version)
        {
            return Err(bad());
        }
        let roots = ["source", "tests", "docs"].map(|k| {
            t.get(k)
                .and_then(|v| v.get("root"))
                .and_then(toml::Value::as_str)
                .unwrap_or("")
        });
        if roots[0] != self.source_root
            || roots.iter().enumerate().any(|(i, p)| {
                !relative(p)
                    || Path::new(p).starts_with("target")
                    || roots
                        .iter()
                        .enumerate()
                        .any(|(j, q)| i != j && Path::new(p).starts_with(q))
            })
        {
            return Err(bad());
        }
        let mut direct = BTreeMap::new();
        if let Some(deps) = t.get("dependencies") {
            for (alias, value) in deps.as_table().ok_or_else(bad)? {
                let spec = value.as_table().ok_or_else(bad)?;
                let optional = |key: &str| {
                    spec.get(key)
                        .map(|v| v.as_str().map(str::to_owned).ok_or_else(bad))
                        .transpose()
                };
                let path = optional("path")?.ok_or_else(bad)?;
                let target = optional("package")?.unwrap_or_else(|| alias.clone());
                if !identifier(alias)
                    || alias == "std"
                    || target == "std"
                    || path.is_empty()
                    || path.split('/').any(str::is_empty)
                    || path.contains(['\\', ':', '\0'])
                    || spec
                        .keys()
                        .any(|k| !matches!(k.as_str(), "path" | "version" | "package"))
                {
                    return Err(bad());
                }
                direct.insert(
                    alias.clone(),
                    Edge {
                        target,
                        path,
                        version: optional("version")?,
                    },
                );
            }
        }
        if direct != self.direct {
            return Err(bad());
        }
        let prefix = format!("{}/", self.source_root);
        let mut modules = BTreeMap::new();
        for (label, bytes) in self.files {
            if label == self.manifest_label
                || matches!(label.as_str(), "Qlirgo.toml" | "Qargo.toml")
            {
                continue;
            }
            if !relative(label) || !roots.iter().any(|r| Path::new(label).starts_with(r)) {
                return Err(bad());
            }
            let Some(local) = label.strip_prefix(&prefix) else {
                continue;
            };
            if let Some(dir) = label
                .strip_suffix("Qlirgo.toml")
                .or_else(|| label.strip_suffix("Qargo.toml"))
                .filter(|dir| dir.ends_with('/'))
            {
                let nested = parse(selected(self.files, dir)?)?;
                if nested.contains_key("dependencies") || nested.contains_key("dev-dependencies") {
                    return Err(Failure::graph(
                        "Nested source manifests cannot select dependencies",
                    ));
                }
            }
            let Some(stem) = local.strip_suffix(".qli") else {
                continue;
            };
            if bytes.len() > 1 << 20
                || std::str::from_utf8(bytes).is_err()
                || stem.split('/').next() == Some("std")
                || !stem.split('/').all(identifier)
                || modules
                    .insert(stem.replace('/', "::"), label.clone())
                    .is_some()
            {
                return Err(Failure::graph(format!(
                    "Invalid module or source {name}/{label}"
                )));
            }
        }
        Ok(modules)
    }
}

impl FrozenGraph<'_> {
    /// Reconstruct the closure before inspecting any body. Graph resolution
    /// and locking can succeed even if a well-formed source later fails typing.
    pub fn bind(&self) -> Result<Binding, Failure> {
        let bundle = bundled_std().map_err(|d| Failure::graph(d.message))?;
        if self.run.is_empty()
            || !self
                .host_image
                .strip_prefix("sha256:")
                .is_some_and(sha_label)
            || !matches!(
                self.route,
                "developer" | "candidate" | "crates_io" | "prebuilt"
            )
            || self.instances.len() > 128
            || self.frontend != bundle.product_version()
            || self.std_id != linked_std_id()?
            || bundle.edition() != "2026"
        {
            return Err(Failure::graph(
                "Invalid request, graph limit or linked frontend/std mismatch",
            ));
        }
        let mut instances = BTreeMap::new();
        let mut visiting = BTreeSet::new();
        self.visit(self.root, &mut visiting, &mut instances)?;
        if instances.len() != self.instances.len() {
            return Err(Failure::graph("Unreachable instance"));
        }
        let mut request = BTreeMap::new();
        let mut count = 0;
        let mut bytes = 0;
        for (key, id) in &instances {
            request.insert(format!("input:{key}"), id.input_id.as_str());
            request.insert(format!("manifest:{key}"), id.manifest_label.as_str());
            count += id.modules.len();
            for path in id.modules.values() {
                bytes += self.instances[key.as_str()].files[path].len();
            }
        }
        if count > 1024
            || bytes > 16 << 20
            || (count > 0) != self.checker.is_some()
            || self.checker.is_some_and(|s| !sha_label(s))
        {
            return Err(Failure::graph(
                "Source limits or checker selection mismatch",
            ));
        }
        let subject_id = instances[self.root].instance_id.clone();
        for (k, v) in [
            ("root", self.root),
            ("subject", &subject_id),
            ("run", self.run),
            ("host", self.host_image),
            ("route", self.route),
            ("checker", self.checker.unwrap_or("empty")),
            ("protocol", PROTOCOL),
        ] {
            request.insert(k.to_owned(), v);
        }
        let request_id = digest("qleisli.graph-request.v1", &request);
        Ok(Binding {
            run: self.run.into(),
            host_image: self.host_image.into(),
            route: self.route.into(),
            root: self.root.into(),
            instances,
            subject_id,
            request_id,
            frontend: self.frontend.into(),
            std_id: self.std_id.into(),
            checker: self.checker.map(str::to_owned),
        })
    }

    fn visit(
        &self,
        name: &str,
        visiting: &mut BTreeSet<String>,
        done: &mut BTreeMap<String, Identity>,
    ) -> Result<(), Failure> {
        if done.contains_key(name) {
            return Ok(());
        }
        if !visiting.insert(name.into()) {
            return Err(Failure::graph(format!("Dependency cycle at {name}")));
        }
        let node = self
            .instances
            .get(name)
            .ok_or_else(|| Failure::graph(format!("Missing instance {name}")))?;
        if name != self.root && !matches!(node.manifest_label, "Qlirgo.toml" | "Qargo.toml") {
            return Err(Failure::graph(
                "A directory dependency needs a conventional manifest",
            ));
        }
        let modules = node.validate(name)?;
        let mut semantic = BTreeMap::<String, String>::new();
        for (k, v) in [
            ("name", name),
            ("version", node.version),
            ("edition", "2026"),
            ("frontend", self.frontend),
            ("std", self.std_id),
            ("profile", PROFILE),
        ] {
            semantic.insert(k.into(), v.into());
        }
        for (alias, edge) in &node.direct {
            self.visit(&edge.target, visiting, done)?;
            if edge
                .version
                .as_ref()
                .is_some_and(|v| v != self.instances[edge.target.as_str()].version)
            {
                return Err(Failure::graph(format!(
                    "Version mismatch for {name} -> {alias}"
                )));
            }
            semantic.insert(
                format!("edge:{alias}"),
                done[&edge.target].instance_id.clone(),
            );
        }
        let configuration_id = digest("qleisli.graph-configuration.v1", &semantic);
        for (module, path) in &modules {
            semantic.insert(format!("module:{module}"), sha256(&node.files[path]));
        }
        let instance_id = digest("qleisli.graph-instance.v1", &semantic);
        let input_id = digest("qlirgo.qrate.v1", node.files);
        done.insert(
            name.into(),
            Identity {
                instance_id,
                input_id,
                manifest_label: node.manifest_label.to_owned(),
                configuration_id,
                modules,
            },
        );
        visiting.remove(name);
        Ok(())
    }
}
