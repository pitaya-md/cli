use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use regex::Regex;

use crate::{
    manifest::{self, Theme},
    plugin::File,
    report::Report,
    rules,
};

const REQUIRED_VARS: &[&str] = &["--bg-primary", "--text-primary", "--accent", "--border"];

pub fn check(dir: &Path, theme: &Theme) -> Report {
    let mut report = Report::new();
    report.section("Manifest");
    check_manifest(&mut report, theme);
    report.section("Stylesheets");
    check_css(&mut report, dir, theme);
    report
}

pub fn install_files(dir: &Path, theme: &Theme) -> anyhow::Result<Vec<File>> {
    let mut files = vec![File {
        path: manifest::FILE_NAME.to_owned(),
        source: Some(manifest::path(dir)),
        content: None,
    }];
    let mut seen = BTreeSet::from([manifest::FILE_NAME.to_owned()]);
    for scheme in schemes(theme) {
        let Some(relative) = rules::safe_relative_path(&theme.colorschemes[&scheme]) else {
            anyhow::bail!("colorschemes.{scheme} is not a safe relative path");
        };
        if !seen.insert(relative.clone()) {
            continue;
        }
        let source = dir.join(&relative);
        if !source.exists() {
            anyhow::bail!("{scheme} stylesheet {relative} not found");
        }
        files.push(File {
            path: relative,
            source: Some(source),
            content: None,
        });
    }
    let assets = referenced_assets(dir, &files)?;
    files.extend(assets);
    Ok(files)
}

pub fn release_assets(dir: &Path, theme: &Theme) -> anyhow::Result<Vec<File>> {
    let files = install_files(dir, theme)?;
    let mut used = BTreeSet::new();
    let mut out = Vec::new();
    for mut file in files {
        let mut name = Path::new(&file.path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&file.path)
            .to_owned();
        if !used.insert(name.clone()) {
            let extension = Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| format!(".{extension}"))
                .unwrap_or_default();
            name = format!("{}{extension}", scheme_of(theme, &file.path));
            used.insert(name.clone());
        }
        file.path = name;
        out.push(file);
    }
    Ok(out)
}

fn check_manifest(report: &mut Report, theme: &Theme) {
    let before = report.count(crate::report::Level::Fail);
    if theme.id.is_empty() || !rules::is_valid_id(&theme.id) {
        report.fail(
            "id must be a lowercase slug",
            "use letters, numbers, and hyphens",
        );
    }
    if theme.name != theme.id {
        report.fail("name must equal id", "Pitaya uses name as the theme family");
    }
    if theme.display_name.trim().is_empty() || theme.author.trim().is_empty() {
        report.fail(
            "displayName and author are required",
            "add them to manifest.json",
        );
    }
    if !rules::is_plain_semver(&theme.version) {
        report.fail(
            "version must be MAJOR.MINOR.PATCH",
            "pre-release suffixes break update checks",
        );
    }
    if !theme.min_app_version.is_empty() && !rules::is_plain_semver(&theme.min_app_version) {
        report.fail(
            "minAppVersion must be MAJOR.MINOR.PATCH",
            "use a plain version",
        );
    }
    if theme.description.len() < 10 {
        report.warn(
            "description is missing or very short",
            "the Marketplace shows it on the card",
        );
    }
    for scheme in ["light", "dark"] {
        match theme.colorschemes.get(scheme) {
            None => report.fail(
                format!("colorschemes.{scheme} is missing"),
                "ship both light and dark stylesheets",
            ),
            Some(path) if rules::safe_relative_path(path).is_none() => report.fail(
                format!("colorschemes.{scheme} is not a safe relative path"),
                "use a path such as light.css",
            ),
            Some(_) => {}
        }
    }
    if report.count(crate::report::Level::Fail) == before {
        report.pass(format!("{} v{}", theme.display_name, theme.version));
    }
}

fn check_css(report: &mut Report, dir: &Path, theme: &Theme) {
    for scheme in schemes(theme) {
        let Some(relative) = rules::safe_relative_path(&theme.colorschemes[&scheme]) else {
            continue;
        };
        let Ok(content) = fs::read(dir.join(&relative)) else {
            report.fail(
                format!("{scheme} stylesheet {relative} was not found"),
                "create the file or fix colorschemes",
            );
            continue;
        };
        let text = String::from_utf8_lossy(&content);
        let missing: Vec<&str> = REQUIRED_VARS
            .iter()
            .copied()
            .filter(|name| !text.contains(&format!("{name}:")))
            .collect();
        if !missing.is_empty() {
            report.warn(
                format!(
                    "{relative} leaves variables to the Pitaya defaults: {}",
                    missing.join(", ")
                ),
                format!("set them in body.theme-{}-{scheme}", theme.name),
            );
        }
        if !text.contains(&format!("body.theme-{}-{scheme}", theme.name)) {
            report.warn(
                format!(
                    "{relative} has no body.theme-{}-{scheme} selector",
                    theme.name
                ),
                "scope the theme so it applies only when active",
            );
        }
        if text.contains("@import") {
            report.warn(
                format!("{relative} uses @import"),
                "inline the imported CSS",
            );
        }
        if remote_url().is_match(&text) {
            report.warn(
                format!("{relative} loads remote URLs"),
                "remote assets do not work offline",
            );
        }
        if content.len() > 200 * 1024 {
            report.fail(format!("{relative} is over 200 KB"), "remove unused rules");
        } else if content.len() > 50 * 1024 {
            report.warn(
                format!("{relative} is over 50 KB"),
                "keep stylesheets small",
            );
        } else if missing.is_empty() {
            report.pass(format!("{relative} ({scheme})"));
        }
    }
}

fn referenced_assets(dir: &Path, files: &[File]) -> anyhow::Result<Vec<File>> {
    let mut extra = Vec::new();
    let mut seen = BTreeSet::new();
    for file in files {
        if !file.path.ends_with(".css") {
            continue;
        }
        let source = file
            .source
            .as_ref()
            .cloned()
            .unwrap_or_else(|| PathBuf::from(&file.path));
        let content = fs::read(&source)?;
        for capture in url_pattern().captures_iter(&String::from_utf8_lossy(&content)) {
            let raw = capture.get(1).map(|item| item.as_str()).unwrap_or("");
            let Some(relative) = rules::safe_relative_path(raw) else {
                continue;
            };
            if raw.starts_with("data:") || !seen.insert(relative.clone()) {
                continue;
            }
            let asset = dir.join(&relative);
            if !asset.exists() {
                anyhow::bail!("stylesheet references missing file {relative}");
            }
            extra.push(File {
                path: relative,
                source: Some(asset),
                content: None,
            });
        }
    }
    Ok(extra)
}

fn schemes(theme: &Theme) -> Vec<String> {
    theme.colorschemes.keys().cloned().collect()
}

fn scheme_of(theme: &Theme, relative: &str) -> String {
    for (scheme, candidate) in &theme.colorschemes {
        if rules::safe_relative_path(candidate).as_deref() == Some(relative) {
            return scheme.clone();
        }
    }
    relative.to_owned()
}

fn remote_url() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r#"url\s*\(\s*['"]?https?://"#).expect("remote url"))
}

fn url_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r#"url\(\s*['"]?([^'")]+)['"]?\s*\)"#).expect("css url"))
}
