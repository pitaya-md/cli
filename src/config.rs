use std::{
    env, fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct File {
    #[serde(
        default,
        rename = "lastVault",
        skip_serializing_if = "String::is_empty"
    )]
    pub last_vault: String,
}

pub fn load() -> File {
    let Ok(data) = fs::read(path()) else {
        return File::default();
    };
    serde_json::from_slice(&data).unwrap_or_default()
}

pub fn save(file: &File) -> anyhow::Result<()> {
    let path = path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut content = crate::manifest::pretty_json(file)?;
    content.push('\n');
    fs::write(path, content)?;
    Ok(())
}

fn path() -> PathBuf {
    if let Some(dir) = env::var_os("PITAYA_CONFIG_DIR") {
        return PathBuf::from(dir).join("config.json");
    }
    user_config_dir()
        .map(|home| home.join("pitaya").join("config.json"))
        .unwrap_or_else(|| Path::new(".").join(".pitaya-cli.json"))
}

fn user_config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return env::var_os("APPDATA").map(PathBuf::from);
    }
    if cfg!(target_os = "macos") {
        return env::home_dir().map(|home| home.join("Library/Application Support"));
    }
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".config")))
}
