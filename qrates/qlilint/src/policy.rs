//! Captured advisory lint settings and deterministic scope precedence.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::marker::PhantomData;
use std::path::Path;

use crate::support::syntax::parse_module;
use qleisli::frontend::ast::{Module, Span};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

use super::rules::{self, Group, Rule};
use crate::report::Diagnostic;
use crate::snapshot::{Files, FrozenSources, digest_files, portable_relative, read_regular};

pub const POLICY_FILE: &str = "lint-policy.json";

// Serde-derived structs also accept positional sequences. Require a map before
// delegating so named fields and duplicate-field validation are preserved.
#[derive(Serialize, PartialEq, Eq)]
#[serde(transparent)]
pub(super) struct JsonObject<T>(pub(super) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for JsonObject<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = JsonObject<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(JsonObject)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

// Increasing policy priority for overlapping findings.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Allow,
    Warn,
    Deny,
    Forbid,
}

impl Level {
    pub fn severity(self) -> Option<&'static str> {
        match self {
            Self::Allow => None,
            Self::Warn => Some("warning"),
            Self::Deny | Self::Forbid => Some("error"),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Setting {
    Rule { id: String, level: Level },
    Group { id: Group, level: Level },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    module: String,
    #[serde(default, deserialize_with = "function_name")]
    function: Option<String>,
    reason: String,
    settings: Vec<JsonObject<Setting>>,
}

fn function_name<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyFile {
    version: u32,
    #[serde(default)]
    settings: Vec<JsonObject<Setting>>,
    #[serde(default)]
    scopes: Vec<JsonObject<Scope>>,
}

#[derive(Clone, Default)]
struct Settings {
    reason: Option<String>,
    rules: BTreeMap<String, Level>,
    groups: BTreeMap<Group, Level>,
}

fn invalid(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("invalid_lint_config", "lint_config", message)
}

impl Settings {
    fn parse(settings: Vec<JsonObject<Setting>>) -> Result<Self, Diagnostic> {
        let mut parsed = Self::default();
        for JsonObject(setting) in settings {
            match setting {
                Setting::Rule { id, level } => {
                    if rules::find(&id).is_none() {
                        return Err(invalid(format!("Unknown lint rule {id:?}.")));
                    }
                    if parsed.rules.insert(id.clone(), level).is_some() {
                        return Err(invalid(format!("Repeated lint rule {id:?}.")));
                    }
                }
                Setting::Group { id, level } => {
                    if parsed.groups.insert(id, level).is_some() {
                        return Err(invalid(format!("Repeated lint group {id:?}.")));
                    }
                }
            }
        }
        Ok(parsed)
    }

    fn level(&self, rule: &Rule) -> Option<Level> {
        self.rules
            .get(rule.id)
            .or_else(|| self.groups.get(&rule.group))
            .copied()
    }
}

#[derive(Default)]
struct ModuleSettings {
    module: Option<Settings>,
    functions: BTreeMap<String, Settings>,
}

#[derive(Default)]
pub struct Policy {
    global: Settings,
    modules: BTreeMap<String, ModuleSettings>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ScopeReporting {
    #[default]
    Ignore,
    Report,
    Deny,
}

impl ScopeReporting {
    pub(crate) fn flag(self) -> &'static str {
        match self {
            Self::Ignore => "",
            Self::Report => "--report-unmatched-scopes",
            Self::Deny => "--deny-unmatched-scopes",
        }
    }

    pub(crate) fn record(
        self,
        policy: &Policy,
        sources: &FrozenSources,
        result: &mut serde_json::Value,
    ) -> Result<Option<Diagnostic>, Diagnostic> {
        if self == Self::Ignore {
            return Ok(None);
        }
        let scopes = policy.unmatched_scopes(sources)?;
        let denied = self == Self::Deny && !scopes.is_empty();
        result["unmatched_scopes"] = serde_json::json!(scopes);
        Ok(denied.then(|| {
            Diagnostic::error(
                "unmatched_lint_scopes",
                "qlirgo",
                format!(
                    "{} lint policy scope(s) did not match a source module or function.",
                    scopes.len()
                ),
            )
        }))
    }
}

#[derive(Serialize)]
pub(crate) struct UnmatchedScope<'a> {
    module: &'a str,
    function: Option<&'a str>,
    reason: &'static str,
}

/// The same resolution drives diagnostics, explanations and CI.
#[derive(Serialize)]
pub(super) struct Decision<'a> {
    pub level: Level,
    pub source: &'static str,
    rule: Option<&'static str>,
    group: Option<Group>,
    module: Option<&'a str>,
    function: Option<&'a str>,
    reason: Option<&'a str>,
}

impl Policy {
    fn parse(bytes: &[u8]) -> Result<Self, Diagnostic> {
        let JsonObject(file): JsonObject<PolicyFile> = serde_json::from_slice(bytes)
            .map_err(|error| invalid(format!("Invalid lint settings JSON: {error}.")))?;
        if file.version != 1 {
            return Err(invalid("Unsupported lint settings version."));
        }
        let mut policy = Self {
            global: Settings::parse(file.settings)?,
            modules: BTreeMap::new(),
        };
        for JsonObject(scope) in file.scopes {
            if !scope.module.ends_with(".qli")
                || portable_relative(Path::new(&scope.module)).as_deref().ok()
                    != Some(scope.module.as_str())
            {
                return Err(invalid(
                    "Lint scopes require a portable source-relative .qli path.",
                ));
            }
            if scope.reason.trim().is_empty() || scope.settings.is_empty() {
                return Err(invalid(
                    "Every lint scope requires a reason and at least one setting.",
                ));
            }
            let mut parsed = Settings::parse(scope.settings)?;
            parsed.reason = Some(scope.reason);
            let module = policy.modules.entry(scope.module).or_default();
            let duplicate = match scope.function {
                Some(name) => {
                    let mut bytes = name.bytes();
                    if !bytes
                        .next()
                        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                        || name == "_"
                        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    {
                        return Err(invalid(
                            "Lint function scopes require one declaration name.",
                        ));
                    }
                    module.functions.insert(name, parsed).is_some()
                }
                None => module.module.replace(parsed).is_some(),
            };
            if duplicate {
                return Err(invalid("Repeated lint scope."));
            }
        }
        policy.validate_prohibitions()?;
        Ok(policy)
    }

    fn validate_prohibitions(&self) -> Result<(), Diagnostic> {
        for (module, scoped) in &self.modules {
            for rule in &rules::RULES {
                let global = self.global.level(rule);
                let local = scoped
                    .module
                    .as_ref()
                    .and_then(|settings| settings.level(rule));
                let weakens = |level| matches!(level, Some(Level::Allow | Level::Warn));
                if global == Some(Level::Forbid) && weakens(local) {
                    return Err(invalid(format!(
                        "Module {module:?} cannot weaken forbidden lint {:?}.",
                        rule.id
                    )));
                }
                if [global, local].contains(&Some(Level::Forbid)) {
                    for (function, settings) in &scoped.functions {
                        if weakens(settings.level(rule)) {
                            return Err(invalid(format!(
                                "Function {function:?} in {module:?} cannot weaken forbidden lint {:?}.",
                                rule.id
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// List explicitly enabled check-only rules across configured scopes.
    /// An unmatched scope remains a configuration request, tracked separately.
    pub fn skipped_rules(&self) -> Vec<&'static str> {
        rules::RULES
            .iter()
            .filter(|rule| {
                rule.requires_check()
                    && std::iter::once(&self.global)
                        .chain(
                            self.modules
                                .values()
                                .flat_map(|m| m.module.iter().chain(m.functions.values())),
                        )
                        .any(|settings| {
                            settings
                                .level(rule)
                                .is_some_and(|level| level != Level::Allow)
                        })
            })
            .map(|rule| rule.id)
            .collect()
    }

    pub fn uses_function_scopes(&self, path: &str) -> bool {
        self.modules
            .get(path)
            .is_some_and(|module| !module.functions.is_empty())
    }

    /// Compare selectors with declarations in the same frozen sources used for linting.
    fn unmatched_scopes(
        &self,
        sources: &FrozenSources,
    ) -> Result<Vec<UnmatchedScope<'_>>, Diagnostic> {
        let mut unmatched = Vec::new();
        for (module, scoped) in &self.modules {
            let Some(bytes) = sources.files().get(module) else {
                for function in scoped
                    .module
                    .iter()
                    .map(|_| None)
                    .chain(scoped.functions.keys().map(|name| Some(name.as_str())))
                {
                    unmatched.push(UnmatchedScope {
                        module,
                        function,
                        reason: "missing_module",
                    });
                }
                continue;
            };
            if scoped.functions.is_empty() {
                continue;
            }
            let ast = std::str::from_utf8(bytes)
                .ok()
                .and_then(|source| parse_module(source).ok())
                .ok_or_else(|| {
                    Diagnostic::error(
                        "snapshot_mismatch",
                        "tool",
                        format!(
                            "Cannot inspect lint scope declarations in captured source {module:?}."
                        ),
                    )
                })?;
            let names: BTreeSet<_> = ast
                .decls
                .iter()
                .map(|decl| decl.name.text.as_str())
                .collect();
            for function in scoped
                .functions
                .keys()
                .filter(|name| !names.contains(name.as_str()))
            {
                unmatched.push(UnmatchedScope {
                    module,
                    function: Some(function),
                    reason: "missing_function",
                });
            }
        }
        Ok(unmatched)
    }

    pub fn level(&self, rule: &Rule, path: &str, span: Span, ast: Option<&Module>) -> Level {
        self.decision(rule, path, span, ast).level
    }

    pub(super) fn global_only(&self) -> Self {
        Self {
            global: self.global.clone(),
            modules: BTreeMap::new(),
        }
    }

    pub(super) fn decision<'a>(
        &'a self,
        rule: &Rule,
        path: &'a str,
        span: Span,
        ast: Option<&'a Module>,
    ) -> Decision<'a> {
        let module = self.modules.get(path);
        let function = module.filter(|m| !m.functions.is_empty()).and_then(|m| {
            let decl = ast?
                .decls
                .iter()
                .find(|decl| decl.span.start <= span.start && span.end <= decl.span.end)?;
            let name = decl.name.text.as_str();
            Some((name, m.functions.get(name)?))
        });
        let mut selected = Decision {
            level: if rule.default_severity == "warning" {
                Level::Warn
            } else {
                Level::Allow
            },
            source: "catalog",
            rule: Some(rule.id),
            group: None,
            module: None,
            function: None,
            reason: None,
        };
        for (source, settings, module_name, name) in [
            ("global", Some(&self.global), None, None),
            (
                "module",
                module.and_then(|m| m.module.as_ref()),
                Some(path),
                None,
            ),
            (
                "function",
                function.map(|(_, s)| s),
                Some(path),
                function.map(|(n, _)| n),
            ),
        ] {
            let Some(settings) = settings else { continue };
            let Some(level) = settings.level(rule) else {
                continue;
            };
            let exact = settings.rules.contains_key(rule.id);
            selected = Decision {
                level,
                source,
                rule: exact.then_some(rule.id),
                group: (!exact).then_some(rule.group),
                module: module_name,
                function: name,
                reason: settings.reason.as_deref(),
            };
            if level == Level::Forbid {
                break;
            }
        }
        selected
    }
}

pub struct CapturedPolicy {
    files: Files,
    id: String,
    policy: Policy,
}

impl CapturedPolicy {
    pub fn capture(path: &Path) -> Result<Self, Diagnostic> {
        let name = path
            .file_name()
            .ok_or_else(|| invalid("The lint configuration must name a file."))?;
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        // Resolve external directory aliases (for example /tmp on macOS).
        // The anchored file reader still refuses a symlink at the leaf.
        let directory = std::fs::canonicalize(parent).map_err(|error| {
            invalid(format!(
                "Cannot resolve lint configuration {path:?}: {error}"
            ))
        })?;
        let bytes = read_regular(&directory.join(name)).map_err(|error| {
            invalid(format!(
                "Cannot read lint configuration {path:?}: {}",
                error.message
            ))
        })?;
        let policy = Policy::parse(&bytes)?;
        let files = Files::from([(POLICY_FILE.to_owned(), bytes)]);
        let id = digest_files("qlirgo.lint-policy.v1", &files);
        Ok(Self { files, id, policy })
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn files(&self) -> &Files {
        &self.files
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qleisli::frontend::parser::parse_module;

    #[test]
    fn rule_and_scope_precedence_is_independent_of_list_order() {
        let source = "fn example(b: Bit) -> Bit { b }";
        let ast = parse_module(source).unwrap();
        let span = ast.decls[0].span;
        let rule = r#"{"kind":"rule","id":"double_inverse","level":"deny"}"#;
        let group = r#"{"kind":"group","id":"complexity","level":"allow"}"#;
        for settings in [format!("{rule},{group}"), format!("{group},{rule}")] {
            let json = format!(
                r#"{{
                "version": 1, "settings": [{settings}], "scopes": [
                    {{"module":"example.qli", "reason":"Module evaluation",
                      "settings":[{{"kind":"group","id":"complexity","level":"warn"}}]}},
                    {{"module":"example.qli", "function":"example", "reason":"Illustrate the spelling",
                      "settings":[{{"kind":"rule","id":"double_inverse","level":"allow"}}]}}
                ] }}"#
            );
            let policy = Policy::parse(json.as_bytes()).unwrap();
            let inverse = &rules::DOUBLE_INVERSE;
            assert_eq!(
                policy.level(inverse, "other.qli", span, Some(&ast)),
                Level::Deny
            );
            assert_eq!(
                policy.level(inverse, "example.qli", Span::new(0, 0), None),
                Level::Warn
            );
            assert_eq!(
                policy.level(inverse, "example.qli", span, Some(&ast)),
                Level::Allow
            );
            assert_eq!(
                policy.level(&rules::DOUBLE_NEGATION, "example.qli", span, Some(&ast)),
                Level::Warn
            );
        }
    }

    #[test]
    fn malformed_policy_is_rejected_as_configuration_error() {
        for json in [
            r#"[1, [], []]"#,
            r#"{"version":1,"settings":[["rule","unused_import","warn"]]}"#,
            r#"{"version":1,"scopes":[["test.qli","example","allow in example",
                [{"kind":"group","id":"idiom","level":"allow"}]]]}"#,
            r#"{"version":1,"scopes":[{"module":"test.qli","function":"example","reason":"test",
                "settings":[["rule","unused_import","warn"]]}]}"#,
            r#"{"version":2}"#,
            r#"{"version":1,"version":1}"#,
            r#"{"version":1,"other":[]}"#,
            r#"{"version":1,"settings":[{"kind":"rule","id":"typo","level":"warn"}]}"#,
            r#"{"version":1,"settings":[{"kind":"rule","id":"unused_import","level":"fatal"}]}"#,
            r#"{"version":1,"settings":[{"kind":"group","id":"complexity","id":"idiom","level":"allow"}]}"#,
            r#"{"version":1,"settings":[{"kind":"group","id":"idiom","level":"allow"},
                                        {"kind":"group","id":"idiom","level":"warn"}]}"#,
            r#"{"version":1,"scopes":[{"module":"../escape.qli","reason":"bad","settings":[]}]}"#,
            r#"{"version":1,"scopes":[{"module":"test.qli","reason":"  ","settings":[]}]}"#,
            r#"{"version":1,"scopes":[{"module":"test.qli","function":null,"reason":"bad","settings":[]}]}"#,
        ] {
            let error = Policy::parse(json.as_bytes()).err().expect(json);
            assert_eq!(error.id, "invalid_lint_config");
        }
    }

    #[test]
    fn policy_is_bound_to_captured_bytes_even_if_the_file_changes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let initial =
            br#"{"version":1,"settings":[{"kind":"rule","id":"unused_import","level":"deny"}]}"#;
        std::fs::write(&path, initial).unwrap();
        let old = CapturedPolicy::capture(&path).unwrap();
        std::fs::write(&path, br#"{"version":1}"#).unwrap();
        let new = CapturedPolicy::capture(&path).unwrap();
        assert_ne!(old.id(), new.id());
        assert_eq!(old.files()[POLICY_FILE], initial);
        let unused = &rules::UNUSED_IMPORT;
        assert_eq!(
            old.policy()
                .level(unused, "example.qli", Span::default(), None),
            Level::Deny
        );
        assert_eq!(
            new.policy()
                .level(unused, "example.qli", Span::default(), None),
            Level::Warn
        );
    }
}
