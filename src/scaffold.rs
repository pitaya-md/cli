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
        "manifest.json",
        pretty(&json!({
            "id": opts.id,
            "name": opts.name,
            "version": "0.1.0",
            "minAppVersion": "0.1.0",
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
    files.insert(
        "vendor/pitaya-api/package.json",
        pretty(&json!({
            "name": "@pitaya.md/api",
            "version": "0.2.0",
            "type": "module",
            "main": "./index.js",
            "types": "./index.d.ts",
            "exports": { ".": { "types": "./index.d.ts", "import": "./index.js" } },
        }))?,
    );
    files.insert(
        "vendor/pitaya-api/index.js",
        "export function definePlugin(definition) {\n\treturn definition\n}\nexport const PLUGIN_PERMISSIONS = []\n".to_owned(),
    );
    files.insert(
        "vendor/pitaya-api/index.d.ts",
        r#"export type PluginManifest = {
	id: string
	name: string
	version: string
	minAppVersion: string
	author: string
	description: string
	icon: string
	main?: string
	permissions?: readonly string[]
}

export type PluginContext = {
	editor: {
		insertAtCursor(text: string): void
	}
}

export declare function definePlugin(definition: {
	manifest: PluginManifest
	contributes?: {
		commands?: Array<{
			id: string
			label: string
			icon?: string
			defaultHotkey?: string
			run: (ctx: PluginContext) => void
		}>
	}
}): unknown
"#
        .to_owned(),
    );
    files.insert(
        "src/index.ts",
        format!(
            r#"import {{ definePlugin, type PluginManifest }} from "@pitaya.md/api"
import manifest from "../manifest.json"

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
            "# {}\n\n{description}\n\n```sh\npitaya dev --vault ~/Notes\npitaya check\npitaya pack\n```\n",
            opts.name
        ),
    );
    files.insert(".gitignore", "node_modules\ndist\n".to_owned());
    files.insert(
        ".github/workflows/check.yml",
        r#"name: Check
on:
  push:
  pull_request:
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
      - uses: oven-sh/setup-bun@v2
      - run: bun install
      - run: pitaya check --strict
"#
        .to_owned(),
    );
    files.insert(".github/workflows/release.yml", release_workflow("plugin"));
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
        "manifest.json",
        pretty(&json!({
            "id": opts.id,
            "name": opts.id,
            "displayName": opts.name,
            "author": opts.author,
            "description": description,
            "version": "0.1.0",
            "minAppVersion": "0.1.0",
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
            "# {}\n\n{description}\n\n```sh\npitaya dev --vault ~/Notes\npitaya check\npitaya pack\n```\n",
            opts.name
        ),
    );
    files.insert(".gitignore", "dist\n".to_owned());
    files.insert(
        ".github/workflows/check.yml",
        r#"name: Check
on:
  push:
  pull_request:
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
      - run: pitaya check --strict
"#
        .to_owned(),
    );
    files.insert(".github/workflows/release.yml", release_workflow("theme"));
    write_files(dir, files)
}

fn write_template(dir: &Path, opts: &Options) -> anyhow::Result<()> {
    let description = fallback(&opts.description, "A note template for Pitaya.");
    let mut files = BTreeMap::new();
    files.insert(
        "manifest.json",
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
            "# {}\n\n{description}\n\n```sh\npitaya check\npitaya pack\npitaya dev --vault ~/Notes\n```\n",
            opts.name
        ),
    );
    files.insert(".gitignore", "dist\n".to_owned());
    write_files(dir, files)
}

fn release_workflow(kind: &str) -> String {
    let install = if kind == "plugin" {
        "      - uses: oven-sh/setup-bun@v2\n      - run: bun install\n"
    } else {
        ""
    };
    format!(
        r#"name: Release
on:
  push:
    tags:
      - "v*"
permissions:
  contents: write
jobs:
  release:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
{install}      - run: pitaya check --strict
      - run: pitaya pack
      - uses: softprops/action-gh-release@v2
        with:
          files: dist/pitaya-build/assets/*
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
