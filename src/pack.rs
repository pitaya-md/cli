use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::{
    manifest::{self, Kind},
    plugin::{self, File},
    project::Project,
    template, theme,
};

#[derive(Clone, Debug, Serialize)]
pub struct Asset {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildManifest {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub version: String,
    pub assets: Vec<Asset>,
}

pub struct Result {
    pub output_dir: PathBuf,
    #[cfg_attr(not(test), allow(dead_code))]
    pub assets_dir: PathBuf,
    pub manifest: BuildManifest,
}

pub fn prepare(project: &Project) -> anyhow::Result<Result> {
    let files = release_files(project)?;
    let output = project.dir.join("dist").join("pitaya-build");
    let assets_dir = output.join("assets");
    if output.exists() {
        fs::remove_dir_all(&output)?;
    }
    fs::create_dir_all(&assets_dir)?;
    let mut assets = Vec::new();
    let mut seen = BTreeSet::new();
    for file in files {
        let name = Path::new(&file.path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&file.path)
            .to_owned();
        if !seen.insert(name.clone()) {
            anyhow::bail!("duplicate release asset {name}");
        }
        let target = assets_dir.join(&name);
        write_file(&target, &file)?;
        assets.push(Asset {
            name: name.clone(),
            path: format!("assets/{name}"),
        });
    }
    let manifest = BuildManifest {
        kind: project.kind,
        id: project.id().to_owned(),
        name: project.name().to_owned(),
        version: project.version().to_owned(),
        assets,
    };
    let mut content = manifest::pretty_json(&manifest)?;
    content.push('\n');
    fs::write(output.join("build.json"), content)?;
    Ok(Result {
        output_dir: output,
        assets_dir,
        manifest,
    })
}

pub fn install_files(project: &Project) -> anyhow::Result<Vec<File>> {
    match project.kind {
        Kind::Theme => theme::install_files(&project.dir, project.theme()),
        Kind::Template => {
            anyhow::bail!("templates install into the vault library, not a plugin folder")
        }
        Kind::Plugin => plugin::install_files(&project.dir, project.plugin()),
    }
}

fn release_files(project: &Project) -> anyhow::Result<Vec<File>> {
    match project.kind {
        Kind::Theme => theme::release_assets(&project.dir, project.theme()),
        Kind::Template => template::release_assets(&project.dir, project.template()),
        Kind::Plugin => {
            let files = plugin::install_files(&project.dir, project.plugin())?;
            Ok(files
                .into_iter()
                .map(|mut file| {
                    file.path = Path::new(&file.path)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or(&file.path)
                        .to_owned();
                    file
                })
                .collect())
        }
    }
}

fn write_file(target: &Path, file: &File) -> anyhow::Result<()> {
    if let Some(content) = &file.content {
        fs::write(target, content)?;
        return Ok(());
    }
    let source = file
        .source
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("release file {} has no content", file.path))?;
    fs::copy(source, target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        manifest::Kind,
        project::Project,
        scaffold::{self, Options},
    };

    #[test]
    fn pack_theme_writes_manifest_and_stylesheets() {
        let dir = tempfile::tempdir().unwrap();
        let created = scaffold::create(Options {
            kind: Kind::Theme,
            name: "Warm Notes".to_owned(),
            id: "warm-notes".to_owned(),
            author: "Ada".to_owned(),
            directory: dir.path().join("warm-notes").to_string_lossy().into_owned(),
            no_git: true,
            ..Options::default()
        })
        .unwrap();
        let project = Project::load(&created).unwrap();
        let result = prepare(&project).unwrap();
        for name in ["pitaya.json", "light.css", "dark.css"] {
            assert!(result.assets_dir.join(name).is_file(), "missing {name}");
        }
    }

    #[test]
    fn pack_plugin_keeps_what_the_app_reads() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let source = r#"{"id": "hello", "main": "dist/index.js", "styles": "css/look.css",
            "permissions": ["editor:write"]}"#;
        write("pitaya.json", source);
        write("dist/index.js", "");
        write("css/look.css", "");
        let result = prepare(&Project::load(dir.path()).unwrap()).unwrap();
        let read = |name: &str| fs::read_to_string(result.assets_dir.join(name)).unwrap();
        assert_eq!(read("pitaya.json"), source);
        assert_eq!(read("look.css"), "");
    }

    #[test]
    fn pack_template_writes_the_share_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let created = scaffold::create(Options {
            kind: Kind::Template,
            name: "Daily".to_owned(),
            id: "daily".to_owned(),
            author: "Ada".to_owned(),
            directory: dir.path().join("daily").to_string_lossy().into_owned(),
            no_git: true,
            ..Options::default()
        })
        .unwrap();
        let project = Project::load(&created).unwrap();
        let result = prepare(&project).unwrap();
        assert!(result.assets_dir.join("template.json").is_file());
    }
}
