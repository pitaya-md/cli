use std::{
    env,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, bail};

/// The vault of this call: `--vault`, then a folder at or above here, then `PITAYA_VAULT`.
pub fn folder(explicit: Option<&str>) -> anyhow::Result<PathBuf> {
    if let Some(folder) = explicit {
        return Ok(PathBuf::from(folder));
    }
    if let Ok(here) = env::current_dir()
        && let Some(found) = ancestor(&here)
    {
        return Ok(found);
    }
    if let Some(folder) = env::var_os("PITAYA_VAULT") {
        return Ok(PathBuf::from(folder));
    }
    bail!("no Pitaya vault selected: pass --vault, or run this inside a vault")
}

pub fn data_dir(explicit: Option<&str>) -> anyhow::Result<PathBuf> {
    if let Some(folder) = explicit {
        return Ok(PathBuf::from(folder));
    }
    data_dir_of("Pitaya")
}

fn data_dir_of(name: &str) -> anyhow::Result<PathBuf> {
    if cfg!(windows) {
        let folder = env::var_os("LOCALAPPDATA").context("the user has no folder for app data")?;
        return Ok(PathBuf::from(folder).join(name));
    }
    let home = env::home_dir().context("the user has no home folder")?;
    if cfg!(target_os = "macos") {
        return Ok(home.join("Library/Application Support").join(name));
    }
    let data = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let data = data.unwrap_or_else(|| home.join(".local/share"));
    Ok(data.join(name.to_lowercase().replace(' ', "-")))
}

fn ancestor(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    loop {
        if is_vault(&dir) {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn is_vault(path: &Path) -> bool {
    path.join(".pitaya/vault.json").is_file()
}
