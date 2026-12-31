use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use notify::{EventKind, RecursiveMode, Watcher};
use serde_json::{Value, json};

use crate::{
    config::{self, File as ConfigFile},
    manifest::{self, Kind},
    pack, plugin,
    plugin::File,
    project::Project,
    template, ux,
};

const MARKER: &str = ".pitaya-dev";

pub fn resolve_vault(start: &Path, explicit: Option<&str>) -> anyhow::Result<PathBuf> {
    let mut candidate = explicit.unwrap_or("").trim().to_owned();
    if candidate.is_empty() {
        candidate = env::var("PITAYA_VAULT")
            .unwrap_or_default()
            .trim()
            .to_owned();
    }
    if candidate.is_empty() {
        candidate = find_ancestor(start)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    if candidate.is_empty() {
        candidate = config::load().last_vault;
    }
    if candidate.is_empty() {
        return Err(ux::problem(
            "No Pitaya vault selected",
            "pass --vault /path/to/vault or set PITAYA_VAULT",
        ));
    }
    let abs = std::path::absolute(&candidate)?;
    if !is_vault(&abs) {
        return Err(ux::problem(
            format!("{} is not a Pitaya vault", abs.display()),
            "open the folder in Pitaya once so it creates .pitaya/vault.json",
        ));
    }
    let _ = config::save(&ConfigFile {
        last_vault: abs.to_string_lossy().into_owned(),
    });
    Ok(abs)
}

pub fn install(project: &Project, vault: &Path) -> anyhow::Result<PathBuf> {
    if project.kind == Kind::Plugin {
        plugin::build(&project.dir)?;
    }
    if project.kind == Kind::Template {
        return install_template(project, vault);
    }
    let files = pack::install_files(project)?;
    let folder = if project.kind == Kind::Theme {
        "themes"
    } else {
        "plugins"
    };
    let target = vault.join(".pitaya").join(folder).join(project.id());
    if foreign(&target) {
        return Err(ux::problem(
            format!("{} was not installed by pitaya dev", target.display()),
            "remove it or choose another id",
        ));
    }
    fs::create_dir_all(&target)?;
    for file in files {
        write_atomic(&target.join(&file.path), &file)?;
    }
    fs::write(target.join(MARKER), "installed by pitaya dev\n")?;
    Ok(target)
}

pub fn clean(project: &Project, vault: &Path) -> anyhow::Result<()> {
    if project.kind == Kind::Template {
        return clean_template(project, vault);
    }
    let folder = if project.kind == Kind::Theme {
        "themes"
    } else {
        "plugins"
    };
    let target = vault.join(".pitaya").join(folder).join(project.id());
    if !target.exists() {
        return Ok(());
    }
    if foreign(&target) {
        return Err(ux::problem(
            format!("{} was not installed by pitaya dev", target.display()),
            "pitaya dev --clean only removes its own copy",
        ));
    }
    fs::remove_dir_all(target)?;
    Ok(())
}

pub fn watch(
    project: &Project,
    vault: &Path,
    mut on_change: impl FnMut(&Path, Option<anyhow::Error>),
) -> anyhow::Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx)?;
    watch_tree(&mut watcher, &project.dir)?;
    loop {
        match rx.recv() {
            Ok(Ok(event)) => {
                if !matches!(
                    event.kind,
                    EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                ) {
                    continue;
                }
                while rx.recv_timeout(Duration::from_millis(150)).is_ok() {}
                match install(project, vault) {
                    Ok(target) => on_change(&target, None),
                    Err(error) => on_change(Path::new(""), Some(error)),
                }
            }
            Ok(Err(error)) => on_change(Path::new(""), Some(error.into())),
            Err(_) => return Ok(()),
        }
    }
}

fn watch_tree(watcher: &mut impl Watcher, dir: &Path) -> anyhow::Result<()> {
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "node_modules" || name == "dist" || name == ".git" {
            continue;
        }
        watch_tree(watcher, &path)?;
    }
    Ok(())
}

fn install_template(project: &Project, vault: &Path) -> anyhow::Result<PathBuf> {
    let (mut entry, body_name, body) = template::vault_files(&project.dir, project.template())?;
    let dir = vault.join(".pitaya").join("templates");
    fs::create_dir_all(&dir)?;
    let manifest_path = dir.join("manifest.json");
    let mut document = json!({"version": 1, "templates": []});
    if let Ok(data) = fs::read(&manifest_path)
        && let Ok(parsed) = serde_json::from_slice(&data)
    {
        document = parsed;
    }
    let list = document
        .get("templates")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut next = Vec::new();
    for item in list {
        if item.get("id").and_then(Value::as_str) == Some(project.id()) {
            if let Some(created) = item.get("createdAt").and_then(Value::as_str) {
                entry.insert("createdAt".to_owned(), json!(created));
            }
            continue;
        }
        next.push(item);
    }
    next.push(Value::Object(entry));
    document["version"] = json!(1);
    document["templates"] = Value::Array(next);
    let mut content = manifest::pretty_json(&document)?;
    content.push('\n');
    fs::write(dir.join(&body_name), body)?;
    fs::write(&manifest_path, content)?;
    fs::write(
        dir.join(format!(".pitaya-dev-{}", project.id())),
        "installed by pitaya dev\n",
    )?;
    Ok(dir.join(body_name))
}

fn clean_template(project: &Project, vault: &Path) -> anyhow::Result<()> {
    let dir = vault.join(".pitaya").join("templates");
    let marker_path = dir.join(format!(".pitaya-dev-{}", project.id()));
    if !marker_path.exists() {
        return Ok(());
    }
    let manifest_path = dir.join("manifest.json");
    let data = fs::read(&manifest_path)?;
    let mut document: Value = serde_json::from_slice(&data)?;
    let list = document
        .get("templates")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let next: Vec<Value> = list
        .into_iter()
        .filter(|item| item.get("id").and_then(Value::as_str) != Some(project.id()))
        .collect();
    document["templates"] = Value::Array(next);
    let mut content = manifest::pretty_json(&document)?;
    content.push('\n');
    let _ = fs::remove_file(dir.join(format!("{}.md", project.id())));
    let _ = fs::remove_file(marker_path);
    fs::write(manifest_path, content)?;
    Ok(())
}

fn is_vault(path: &Path) -> bool {
    path.join(".pitaya").join("vault.json").is_file()
}

fn find_ancestor(start: &Path) -> Option<PathBuf> {
    let mut dir = std::path::absolute(start).ok()?;
    loop {
        if is_vault(&dir) {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn foreign(dir: &Path) -> bool {
    let Ok(info) = fs::symlink_metadata(dir) else {
        return false;
    };
    if info.file_type().is_symlink() {
        return false;
    }
    !dir.join(MARKER).exists()
}

fn write_atomic(target: &Path, file: &File) -> anyhow::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = target.with_file_name(format!(
        ".{}.tmp",
        target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file")
    ));
    if let Some(content) = &file.content {
        fs::write(&temp, content)?;
    } else if let Some(source) = &file.source {
        fs::copy(source, &temp)?;
    }
    fs::rename(&temp, target)?;
    Ok(())
}
