use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const FILE_NAME: &str = "manifest.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Plugin,
    Theme,
    Template,
}

impl Kind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plugin" => Some(Self::Plugin),
            "theme" => Some(Self::Theme),
            "template" => Some(Self::Template),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Theme => "theme",
            Self::Template => "template",
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub min_app_version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub author_url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub main: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub screenshots: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub min_app_version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub colorschemes: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub target_folder_pattern: String,
    #[serde(default)]
    pub file_name_pattern: String,
    pub ask_name: Option<bool>,
    #[serde(default)]
    pub custom_placeholders: BTreeMap<String, String>,
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

pub fn detect_kind(dir: &Path) -> anyhow::Result<Kind> {
    let raw = read_raw(dir)?;
    if raw.contains_key("colorschemes") {
        return Ok(Kind::Theme);
    }
    if let Some(kind) = raw.get("kind").and_then(Value::as_str)
        && (kind == "note" || kind == "database" || kind == "template")
    {
        return Ok(Kind::Template);
    }
    if raw.contains_key("body") {
        return Ok(Kind::Template);
    }
    Ok(Kind::Plugin)
}

pub fn read_plugin(dir: &Path) -> anyhow::Result<Plugin> {
    read_into(dir)
}

pub fn read_theme(dir: &Path) -> anyhow::Result<Theme> {
    read_into(dir)
}

pub fn read_template(dir: &Path) -> anyhow::Result<Template> {
    let mut value: Template = read_into(dir)?;
    if value.kind.is_empty() || value.kind == "template" {
        value.kind = "note".to_owned();
    }
    if value.body.is_empty() && value.kind == "note" {
        value.body = "template.md".to_owned();
    }
    if value.database.is_empty() && value.kind == "database" {
        value.database = "database.json".to_owned();
    }
    Ok(value)
}

pub fn release_plugin_manifest(dir: &Path) -> anyhow::Result<Vec<u8>> {
    let mut raw = read_raw(dir)?;
    let capabilities = raw
        .remove("permissions")
        .unwrap_or_else(|| Value::Array(Vec::new()));
    raw.insert("capabilities".to_owned(), capabilities);
    let mut content = pretty_map(&raw)?;
    content.push('\n');
    Ok(content.into_bytes())
}

pub fn pretty_json(value: &impl Serialize) -> anyhow::Result<String> {
    let mut buffer = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, formatter);
    value.serialize(&mut serializer)?;
    Ok(String::from_utf8(buffer)?)
}

fn pretty_map(raw: &Map<String, Value>) -> anyhow::Result<String> {
    pretty_json(raw)
}

fn read_raw(dir: &Path) -> anyhow::Result<Map<String, Value>> {
    read_into(dir)
}

fn read_into<T: for<'de> Deserialize<'de>>(dir: &Path) -> anyhow::Result<T> {
    let data = match fs::read(path(dir)) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bail!("manifest.json not found");
        }
        Err(error) => return Err(error.into()),
    };
    serde_json::from_slice(&data).context("invalid manifest.json")
}

pub fn missing(error: &anyhow::Error) -> bool {
    error.to_string() == "manifest.json not found"
}
