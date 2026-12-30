//! Bounded formatter configuration independent of the Qleisli language edition.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;

use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{Files, InputDirectory, digest_files, read_regular};

use super::FormatStyle;

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum NewlineStyle {
    #[default]
    Preserve,
    Lf,
    Crlf,
}

impl NewlineStyle {
    pub fn select(self, original: &'static str) -> &'static str {
        match self {
            Self::Preserve => original,
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum ParamsLayout {
    #[default]
    #[serde(alias = "compressed")]
    Auto,
    Tall,
    Vertical,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Settings {
    pub style: FormatStyle,
    pub max_width: usize,
    pub tab_spaces: usize,
    pub hard_tabs: bool,
    pub newline_style: NewlineStyle,
    pub use_small_heuristics: bool,
    pub fn_call_width: usize,
    pub fn_params_layout: ParamsLayout,
    pub struct_lit_width: usize,
    pub chain_width: usize,
    pub single_line_if_else_max_width: usize,
    pub single_line_fn_max_width: usize,
    pub disable_all_formatting: bool,
    pub reorder_imports: bool,
    pub remove_nested_parens: bool,
    pub match_block_trailing_comma: bool,
    pub print_misformatted_file_names: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            style: FormatStyle::default(),
            max_width: 100,
            tab_spaces: 4,
            hard_tabs: false,
            newline_style: NewlineStyle::Preserve,
            use_small_heuristics: true,
            fn_call_width: 0,
            fn_params_layout: ParamsLayout::Tall,
            struct_lit_width: 0,
            chain_width: 0,
            single_line_if_else_max_width: 0,
            single_line_fn_max_width: 0,
            disable_all_formatting: false,
            reorder_imports: false,
            remove_nested_parens: false,
            match_block_trailing_comma: false,
            print_misformatted_file_names: false,
        }
    }
}

impl Settings {
    pub fn transforms_tokens(self) -> bool {
        self.reorder_imports || self.remove_nested_parens || self.match_block_trailing_comma
    }
}

pub struct Resolved {
    pub(super) layout: Settings,
    provenance: BTreeMap<String, &'static str>,
    config_id: Option<String>,
    file_bytes: Option<Vec<u8>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FormatMetadata {
    settings: Settings,
    #[serde(deserialize_with = "unique_origins")]
    origins: BTreeMap<String, String>,
    config_id: Option<String>,
}

fn unique_origins<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct Origins;

    impl<'de> Visitor<'de> for Origins {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a table of unique formatter setting origins")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut origins = BTreeMap::new();
            while let Some((name, origin)) = map.next_entry()? {
                if origins.insert(name, origin).is_some() {
                    return Err(M::Error::custom("duplicate setting origin"));
                }
            }
            Ok(origins)
        }
    }

    deserializer.deserialize_map(Origins)
}

fn parse_settings(source: &str) -> Result<toml::Table, Diagnostic> {
    if crate::support::manifest::excessive_nesting(source).is_some() {
        return Err(config_error(
            "Formatter configuration exceeds the TOML nesting limit of 64.",
        ));
    }
    source
        .parse::<toml::Table>()
        .map_err(|failure| config_error(failure.to_string()))
}

pub(super) fn config_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("invalid_format_config", "qlifmt", message)
}

impl Resolved {
    pub fn capture(
        path: Option<&Path>,
        root: Option<&InputDirectory>,
        overrides: &[String],
        style: Option<FormatStyle>,
    ) -> Result<Self, Diagnostic> {
        if let Some(path) = path {
            // As for --lint-config, resolve external parent aliases only.
            // The anchored reader must still refuse a symlink at the leaf.
            let name = path
                .file_name()
                .ok_or_else(|| config_error(format!("--config {path:?} must name a file")))?;
            let parent = path
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let directory = std::fs::canonicalize(parent).map_err(|error| {
                config_error(format!("Cannot resolve --config {path:?}: {error}"))
            })?;
            let bytes = read_regular(&directory.join(name)).map_err(|failure| {
                config_error(format!(
                    "Cannot read --config {path:?}: {}",
                    failure.message
                ))
            })?;
            return Self::resolve(Some(bytes), overrides, style);
        }
        Self::discover(
            |label| {
                root.map(|directory| directory.read_regular_if_exists(OsStr::new(label)))
                    .transpose()
                    .map(Option::flatten)
                    .map_err(|failure| config_error(failure.message))
            },
            overrides,
            style,
        )
    }

    /// Resolve an explicitly selected file already included in a larger capture.
    pub fn from_bytes(
        bytes: &[u8],
        overrides: &[String],
        style: Option<FormatStyle>,
    ) -> Result<Self, Diagnostic> {
        Self::resolve(Some(bytes.to_vec()), overrides, style)
    }

    /// Discover both conventional files (including their absence) from one
    /// immutable source inventory supplied by the qrate owner.
    pub fn from_snapshot(
        files: &Files,
        source_root: &str,
        overrides: &[String],
        style: Option<FormatStyle>,
    ) -> Result<Self, Diagnostic> {
        Self::discover(
            |label| Ok(files.get(&format!("{source_root}/{label}")).cloned()),
            overrides,
            style,
        )
    }

    fn discover(
        mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, Diagnostic>,
        overrides: &[String],
        style: Option<FormatStyle>,
    ) -> Result<Self, Diagnostic> {
        let mut bytes = None;
        for label in ["qlifmt.toml", ".qlifmt.toml"] {
            if let Some(content) = read(label)? {
                if bytes.replace(content).is_some() {
                    return Err(config_error(
                        "Both qlifmt.toml and .qlifmt.toml exist in the selected configuration directory.",
                    ));
                }
            }
        }
        Self::resolve(bytes, overrides, style)
    }

    fn resolve(
        bytes: Option<Vec<u8>>,
        overrides: &[String],
        style: Option<FormatStyle>,
    ) -> Result<Self, Diagnostic> {
        let mut values = toml::Table::new();
        let mut provenance = BTreeMap::new();
        if let Some(bytes) = &bytes {
            if bytes.len() > 64 * 1024 {
                return Err(config_error("Formatter configuration exceeds 64 KiB."));
            }
            let source = std::str::from_utf8(bytes)
                .map_err(|_| config_error("Formatter configuration must be UTF-8."))?;
            values = parse_settings(source)?;
            // Validate the file independently of any command-line override.
            validate(&values)?;
            provenance.extend(values.keys().map(|key| (key.clone(), "file")));
        }
        for assignment in overrides {
            let table = parse_settings(assignment)?;
            if table.len() != 1 || assignment.contains(['\r', '\n']) {
                return Err(config_error(
                    "Each --config-option requires one TOML key=value.",
                ));
            }
            let (key, value) = table.into_iter().next().expect("one override");
            if provenance.insert(key.clone(), "command_line") == Some("command_line") {
                return Err(config_error(format!(
                    "Formatter option {key:?} was specified twice."
                )));
            }
            values.insert(key, value);
        }
        if let Some(style) = style {
            if provenance.insert("style".into(), "command_line") == Some("command_line") {
                return Err(config_error("Formatter style was specified twice."));
            }
            values.insert("style".into(), toml::Value::String(style.name().into()));
        }
        let layout = validate(&values)?;
        for key in toml::Value::try_from(Settings::default())
            .expect("serializable settings")
            .as_table()
            .expect("settings table")
            .keys()
        {
            provenance.entry(key.clone()).or_insert("default");
        }
        Ok(Self {
            layout,
            provenance,
            config_id: bytes.as_ref().map(|bytes| {
                digest_files(
                    "qlifmt.configuration.v1",
                    &Files::from([("qlifmt.toml".into(), bytes.clone())]),
                )
            }),
            file_bytes: bytes,
        })
    }

    pub fn file_bytes(&self) -> Option<&[u8]> {
        self.file_bytes.as_deref()
    }

    pub fn metadata(&self) -> serde_json::Value {
        json!({"settings": self.layout, "origins": self.provenance, "config_id": self.config_id})
    }

    pub fn changed(&self) -> bool {
        self.config_id.is_some()
            || self
                .provenance
                .iter()
                .any(|(key, origin)| key != "style" && *origin != "default")
    }
}

fn validate(values: &toml::Table) -> Result<Settings, Diagnostic> {
    let settings: Settings = toml::Value::Table(values.clone())
        .try_into()
        .map_err(|failure: toml::de::Error| config_error(failure.to_string()))?;
    if !(20..=400).contains(&settings.max_width) || !(1..=16).contains(&settings.tab_spaces) {
        return Err(config_error(
            "Use max_width in 20..=400 and tab_spaces in 1..=16.",
        ));
    }
    for (key, width) in [
        ("fn_call_width", settings.fn_call_width),
        ("struct_lit_width", settings.struct_lit_width),
        ("chain_width", settings.chain_width),
        (
            "single_line_fn_max_width",
            settings.single_line_fn_max_width,
        ),
        (
            "single_line_if_else_max_width",
            settings.single_line_if_else_max_width,
        ),
    ] {
        if width > settings.max_width {
            return Err(config_error(format!("{key} must not exceed max_width.")));
        }
    }
    Ok(settings)
}
