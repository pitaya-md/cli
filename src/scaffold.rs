use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::json;

use crate::{
    manifest::{self, Kind},
    plugin, rules, ux,
};

macro_rules! plugin_api {
    ($($name:literal),+ $(,)?) => {
        [$((
            concat!("vendor/pitaya-api/", $name),
            include_str!(concat!("../vendor/pitaya-api/", $name)),
        )),+]
    };
}

const PLUGIN_API: [(&str, &str); 10] = plugin_api![
    "LICENSE",
    "README.md",
    "package.json",
    "dist/definePlugin.d.ts",
    "dist/definePlugin.js",
    "dist/globals.d.ts",
    "dist/index.d.ts",
    "dist/index.js",
    "dist/types.d.ts",
    "dist/types.js",
];

#[derive(Clone, Debug)]
pub struct Options {
    pub kind: Kind,
    pub name: String,
    pub id: String,
    pub description: String,
    pub author: String,
    pub directory: String,
    pub no_install: bool,
    pub no_git: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            kind: Kind::Plugin,
            name: String::new(),
            id: String::new(),
            description: String::new(),
            author: String::new(),
            directory: String::new(),
            no_install: false,
            no_git: false,
        }
    }
}

pub fn create(mut opts: Options) -> anyhow::Result<PathBuf> {
    if opts.id.is_empty() {
        opts.id = rules::normalize_id(&opts.name);
    }
    if !rules::is_valid_id(&opts.id) {
        return Err(ux::problem(
            format!("id {} is not a valid slug", opts.id),
            "use lowercase letters, numbers, and hyphens",
        ));
    }
    let dir = if opts.directory.is_empty() {
        PathBuf::from(&opts.id)
    } else {
        PathBuf::from(&opts.directory)
    };
    if dir.exists() {
        return Err(ux::problem(
            format!("{} already exists", dir.display()),
            "choose another --dir",
        ));
    }
    fs::create_dir_all(&dir)?;
    match opts.kind {
        Kind::Theme => write_theme(&dir, &opts)?,
        Kind::Template => write_template(&dir, &opts)?,
        Kind::Plugin => write_plugin(&dir, &opts)?,
    }
    if !opts.no_git {
        init_git(&dir);
    }
    if opts.kind == Kind::Plugin
        && !opts.no_install
        && let Err(error) = plugin::install_deps(&dir)
    {
        ux::warn(format!("Dependencies were not installed: {error}"));
        ux::next(
            &format!("{} install", plugin::manager(&dir)),
            "run this before pitaya dev",
        );
    }
    Ok(dir)
}

fn write_plugin(dir: &Path, opts: &Options) -> anyhow::Result<()> {
    let description = fallback(&opts.description, "Adds a sample command.");
    let mut files = BTreeMap::new();
    files.insert(
        "pitaya.json",
        pretty(&json!({
            "id": opts.id,
            "name": opts.name,
            "version": "0.1.0",
            "requires": "0.1.0",
            "author": opts.author,
            "description": description,
            "icon": "sparkles",
            "main": "dist/index.js",
            "permissions": ["editor:write"],
        }))?,
    );
    files.insert(
        "package.json",
        pretty(&json!({
            "name": opts.id,
            "private": true,
            "version": "0.1.0",
            "type": "module",
            "scripts": {
                "build": "bun build ./src/index.ts --outfile ./dist/index.js --target browser --format cjs --external @pitaya.md/api --external @codemirror/state --external @codemirror/view",
                "typecheck": "tsc --noEmit",
            },
            "dependencies": { "@pitaya.md/api": "file:./vendor/pitaya-api" },
            "devDependencies": { "typescript": "~5.8.3" },
        }))?,
    );
    files.insert(
        "tsconfig.json",
        pretty(&json!({
            "compilerOptions": {
                "target": "ES2022",
                "module": "ESNext",
                "moduleResolution": "bundler",
                "strict": true,
                "resolveJsonModule": true,
                "skipLibCheck": true,
            },
            "include": ["src"],
        }))?,
    );
    files.extend(PLUGIN_API.map(|(name, content)| (name, content.to_owned())));
    files.insert(
        "src/index.ts",
        format!(
            r#"import {{ definePlugin, type PluginManifest }} from "@pitaya.md/api"
import manifest from "../pitaya.json"

export default definePlugin({{
	manifest: manifest as PluginManifest,
	contributes: {{
		commands: [
			{{
				id: "insert-hello",
				label: "Insert Hello",
				icon: "sparkles",
				defaultHotkey: "mod+shift+h",
				run: (ctx) => ctx.editor.insertAtCursor("Hello from {}"),
			}},
		],
	}},
}})
"#,
            opts.name
        ),
    );
    files.insert(
        "README.md",
        format!(
            "# {}\n\n{description}\n\n```sh\npitaya dev --vault ~/Notes\npitaya check\npitaya publish\n```\n",
            opts.name
        ),
    );
    files.insert(".gitignore", "node_modules\ndist\n".to_owned());
    files.insert(".github/workflows/check.yml", check_workflow(Kind::Plugin));
    files.insert(
        ".github/workflows/release.yml",
        release_workflow(Kind::Plugin),
    );
    write_files(dir, files)
}

fn write_theme(dir: &Path, opts: &Options) -> anyhow::Result<()> {
    let description = fallback(&opts.description, "A light and dark theme for Pitaya.");
    let css = |scheme: &str,
               bg: &str,
               secondary: &str,
               text: &str,
               muted: &str,
               accent: &str,
               border: &str| {
        format!(
            "body.theme-{}-{scheme} {{\n\tcolor-scheme: {scheme};\n\t--bg-primary: {bg};\n\t--bg-secondary: {secondary};\n\t--text-primary: {text};\n\t--text-muted: {muted};\n\t--accent: {accent};\n\t--border: {border};\n}}\n",
            opts.id
        )
    };
    let mut files = BTreeMap::new();
    files.insert(
        "pitaya.json",
        pretty(&json!({
            "id": opts.id,
            "name": opts.id,
            "displayName": opts.name,
            "author": opts.author,
            "description": description,
            "version": "0.1.0",
            "requires": "0.1.0",
            "colorschemes": { "light": "light.css", "dark": "dark.css" },
        }))?,
    );
    files.insert(
        "light.css",
        css(
            "light", "#fbfaf6", "#f2efe8", "#2a2621", "#756d62", "#b84f35", "#ded7ca",
        ),
    );
    files.insert(
        "dark.css",
        css(
            "dark", "#201f1d", "#2a2825", "#f2ece2", "#aaa197", "#e0795d", "#403b35",
        ),
    );
    files.insert(
        "README.md",
        format!(
            "# {}\n\n{description}\n\n```sh\npitaya dev --vault ~/Notes\npitaya check\npitaya publish\n```\n",
            opts.name
        ),
    );
    files.insert(".gitignore", "dist\n".to_owned());
    files.insert(".github/workflows/check.yml", check_workflow(Kind::Theme));
    files.insert(
        ".github/workflows/release.yml",
        release_workflow(Kind::Theme),
    );
    write_files(dir, files)
}

fn write_template(dir: &Path, opts: &Options) -> anyhow::Result<()> {
    let description = fallback(&opts.description, "A note template for Pitaya.");
    let mut files = BTreeMap::new();
    files.insert(
        "pitaya.json",
        pretty(&json!({
            "id": opts.id,
            "name": opts.name,
            "description": description,
            "kind": "note",
            "version": "0.1.0",
            "author": opts.author,
            "body": "template.md",
            "fileNamePattern": "{{ note.title | slug }}",
            "askName": true,
        }))?,
    );
    files.insert("template.md", "# {{ note.title }}\n\n".to_owned());
    files.insert(
        "README.md",
        format!(
            "# {}\n\n{description}\n\n```sh\npitaya dev --vault ~/Notes --once\npitaya check\npitaya publish\n```\n",
            opts.name
        ),
    );
    files.insert(".gitignore", "dist\n".to_owned());
    files.insert(
        ".github/workflows/check.yml",
        check_workflow(Kind::Template),
    );
    files.insert(
        ".github/workflows/release.yml",
        release_workflow(Kind::Template),
    );
    write_files(dir, files)
}

fn setup_steps(kind: Kind) -> String {
    let dependencies = match kind {
        Kind::Plugin => {
            "      - uses: oven-sh/setup-bun@0c5077e51419868618aeaa5fe8019c62421857d6 # v2.2.0\n      - run: bun install\n"
        }
        Kind::Theme | Kind::Template => "",
    };
    format!(
        "      - uses: actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09 # v5.1.0\n{dependencies}      - run: npm install --global @pitaya.md/cli\n"
    )
}

fn check_workflow(kind: Kind) -> String {
    let setup = setup_steps(kind);
    format!(
        r#"name: Check
on:
  push:
    branches: [main]
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
{setup}      - run: pitaya check --strict
"#
    )
}

fn release_workflow(kind: Kind) -> String {
    let setup = setup_steps(kind);
    format!(
        r#"name: Release
on:
  push:
    tags: ["v*"]
permissions:
  contents: write
jobs:
  release:
    runs-on: ubuntu-latest
    steps:
{setup}      - run: pitaya check --strict
      - run: pitaya pack
      - run: gh release create "$GITHUB_REF_NAME" dist/pitaya-build/assets/* --verify-tag --generate-notes
        env:
          GH_TOKEN: ${{{{ github.token }}}}
"#
    )
}

fn write_files(dir: &Path, files: BTreeMap<&str, String>) -> anyhow::Result<()> {
    for (name, content) in files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
    Ok(())
}

fn init_git(dir: &Path) {
    if !plugin::look("git") {
        return;
    }
    let _ = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir)
        .status();
}

fn pretty(value: &serde_json::Value) -> anyhow::Result<String> {
    let mut content = manifest::pretty_json(value)?;
    content.push('\n');
    Ok(content)
}

fn fallback(value: &str, other: &str) -> String {
    if value.trim().is_empty() {
        other.to_owned()
    } else {
        value.to_owned()
    }
}
