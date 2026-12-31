use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::Context as _;
use regex::Regex;
use serde::Deserialize;

use crate::{
    manifest::{self, Plugin},
    report::Report,
    rules, ux,
};

const INSPECT_SCRIPT: &str = include_str!("inspect.cjs");
const BUNDLE_WARN: u64 = 1 << 20;
const BUNDLE_FAIL: u64 = 5 << 20;

#[derive(Clone, Debug)]
pub struct File {
    pub path: String,
    pub source: Option<PathBuf>,
    pub content: Option<Vec<u8>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Inspection {
    #[serde(default)]
    manifest: InspectedManifest,
    #[serde(default)]
    has_markdown_contributions: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct InspectedManifest {
    #[serde(default)]
    id: String,
    #[serde(default)]
    version: String,
}

pub fn build(dir: &Path) -> anyhow::Result<()> {
    if !dir.join("package.json").exists() {
        return Err(ux::problem(
            "package.json not found",
            "plugins are built with the build script in package.json",
        ));
    }
    if !dir.join("node_modules").exists() {
        return Err(ux::problem(
            "Dependencies are not installed",
            format!("run {} install", manager(dir)),
        ));
    }
    let manager = manager(dir);
    if manager.is_empty() {
        return Err(ux::problem(
            "No package manager found",
            "install bun, npm, pnpm, or yarn",
        ));
    }
    run(dir, &manager, &["run", "build"])
}

pub fn install_deps(dir: &Path) -> anyhow::Result<()> {
    let manager = manager(dir);
    if manager.is_empty() {
        return Err(ux::problem(
            "No package manager found",
            "install bun, npm, pnpm, or yarn",
        ));
    }
    run(dir, &manager, &["install"])
}

pub fn manager(dir: &Path) -> String {
    let locks = [
        ("bun", "bun.lock"),
        ("bun", "bun.lockb"),
        ("pnpm", "pnpm-lock.yaml"),
        ("yarn", "yarn.lock"),
        ("npm", "package-lock.json"),
    ];
    for (manager, file) in locks {
        if dir.join(file).exists() && look(manager) {
            return manager.to_owned();
        }
    }
    for manager in ["bun", "npm", "pnpm", "yarn"] {
        if look(manager) {
            return manager.to_owned();
        }
    }
    String::new()
}

pub fn check(dir: &Path, plugin: &Plugin) -> Report {
    let mut report = Report::new();
    report.section("Manifest");
    check_manifest(&mut report, plugin);
    check_styles(&mut report, dir, plugin);
    report.section("Bundle");
    check_bundle(&mut report, dir, plugin);
    report
}

pub fn install_files(dir: &Path, plugin: &Plugin) -> anyhow::Result<Vec<File>> {
    let Some(main_path) = rules::safe_relative_path(&plugin.main) else {
        anyhow::bail!("main {:?} is not a safe relative path", plugin.main);
    };
    let bundle = dir.join(&main_path);
    if !bundle.exists() {
        anyhow::bail!("bundle {main_path} not found; run the build first");
    }
    let mut files = vec![
        File {
            path: manifest::FILE_NAME.to_owned(),
            source: Some(manifest::path(dir)),
            content: None,
        },
        File {
            path: main_path,
            source: Some(bundle),
            content: None,
        },
    ];
    if !plugin.styles.is_empty() {
        let Some(relative) = rules::safe_relative_path(&plugin.styles) else {
            anyhow::bail!("styles {:?} is not a safe relative path", plugin.styles);
        };
        let styles = dir.join(&relative);
        if !styles.exists() {
            anyhow::bail!("stylesheet {relative} not found");
        }
        files.push(File {
            path: relative,
            source: Some(styles),
            content: None,
        });
    }
    Ok(files)
}

fn check_manifest(report: &mut Report, plugin: &Plugin) {
    let before = report.count(crate::report::Level::Fail);
    if plugin.id.is_empty() || !rules::is_valid_id(&plugin.id) {
        report.fail(
            "id must be a lowercase slug",
            "use letters, numbers, and hyphens",
        );
    }
    require(report, "name", &plugin.name);
    require(report, "author", &plugin.author);
    require(report, "description", &plugin.description);
    require(report, "icon", &plugin.icon);
    version(report, "version", &plugin.version);
    version(report, "requires", &plugin.requires);
    if !plugin.website.is_empty() && !rules::is_https_url(&plugin.website) {
        report.fail(
            "website must be an https URL",
            "use https:// or remove website",
        );
    }
    for problem in rules::screenshot_problems(&plugin.screenshots) {
        report.warn(problem, "list up to 6 distinct https image URLs");
    }
    if rules::safe_relative_path(&plugin.main).is_none() {
        report.fail(
            "main is missing or unsafe",
            r#"set "main": "dist/index.js""#,
        );
    }
    if !plugin.publisher.is_empty() && !rules::is_github_user(&plugin.publisher) {
        report.fail(
            "publisher must be a GitHub user",
            "write the name without @, or remove publisher",
        );
    }
    let unknown: Vec<&str> = plugin
        .permissions
        .iter()
        .filter(|permission| !rules::is_plugin_permission(permission))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        report.fail(
            format!("unknown permissions: {}", unknown.join(", ")),
            format!("use {}", rules::PLUGIN_PERMISSIONS.join(", ")),
        );
    }
    if report.count(crate::report::Level::Fail) == before {
        report.pass(format!("{} v{}", plugin.name, plugin.version));
    }
}

fn check_styles(report: &mut Report, dir: &Path, plugin: &Plugin) {
    if plugin.styles.is_empty() {
        if dir.join("styles.css").exists() {
            report.warn(
                "styles.css is not used",
                r#"add "styles": "styles.css" to pitaya.json, or remove the file"#,
            );
        }
        return;
    }
    match rules::safe_relative_path(&plugin.styles) {
        None => report.fail("styles is not a safe relative path", "use styles.css"),
        Some(path) if !dir.join(&path).is_file() => report.fail(
            format!("stylesheet {path} was not found"),
            "create the file or remove styles",
        ),
        Some(_) => {}
    }
}

fn check_bundle(report: &mut Report, dir: &Path, plugin: &Plugin) {
    let Some(main_path) = rules::safe_relative_path(&plugin.main) else {
        return;
    };
    let path = dir.join(&main_path);
    let Ok(info) = fs::metadata(&path) else {
        report.fail(
            format!("bundle {main_path} was not found"),
            "run the build so it writes the file that main names",
        );
        return;
    };
    if info.len() > BUNDLE_FAIL {
        report.fail(
            format!(
                "bundle is {:.1} MB; the limit is 5 MB",
                info.len() as f64 / (1 << 20) as f64
            ),
            "remove heavy dependencies",
        );
    } else if info.len() > BUNDLE_WARN {
        report.warn(
            format!("bundle is {:.1} MB", info.len() as f64 / (1 << 20) as f64),
            "keep bundles under 1 MB",
        );
    }
    let Ok(content) = fs::read(&path) else {
        report.fail("bundle could not be read", path.display().to_string());
        return;
    };
    let text = String::from_utf8_lossy(&content);
    if eval_pattern().is_match(&text) {
        report.fail("bundle calls eval()", "remove dynamic code execution");
    }
    if function_pattern().is_match(&text) {
        report.fail(
            "bundle uses the Function constructor",
            "remove new Function()",
        );
    }
    let mut unsupported = BTreeSet::new();
    for capture in require_pattern().captures_iter(&text) {
        let module = capture.get(1).map(|item| item.as_str()).unwrap_or("");
        if !rules::is_runtime_external(module) {
            unsupported.insert(module.to_owned());
        }
    }
    if !unsupported.is_empty() {
        report.fail(
            format!(
                "bundle requires modules Pitaya does not provide: {}",
                unsupported.into_iter().collect::<Vec<_>>().join(", ")
            ),
            format!(
                "bundle them; only {} may stay external",
                rules::RUNTIME_EXTERNALS.join(", ")
            ),
        );
    }
    let loaded = match inspect(&path) {
        Ok(loaded) => loaded,
        Err(error) => {
            report.warn("bundle was not loaded", error.to_string());
            return;
        }
    };
    if let Some(error) = loaded.error.filter(|error| !error.is_empty()) {
        let fix = if esm_pattern().is_match(&text) {
            "build CommonJS for the browser"
        } else {
            "export default definePlugin({ ... })"
        };
        report.fail(format!("Pitaya cannot load the bundle: {error}"), fix);
        return;
    }
    let before = report.count(crate::report::Level::Fail);
    if loaded.manifest.id != plugin.id {
        report.fail(
            format!(
                "bundle id {:?} differs from manifest {:?}",
                loaded.manifest.id, plugin.id
            ),
            "import pitaya.json in the plugin entry",
        );
    }
    if loaded.manifest.version != plugin.version {
        report.fail(
            format!(
                "bundle version {:?} differs from manifest {:?}",
                loaded.manifest.version, plugin.version
            ),
            "rebuild after changing the version",
        );
    }
    if !plugin.styles.is_empty() && !loaded.has_markdown_contributions {
        report.fail(
            "styles needs contributes.markdown",
            "remove styles or add markdown contributions",
        );
    }
    if report.count(crate::report::Level::Fail) == before {
        report.pass("bundle loads and matches pitaya.json");
    }
}

fn inspect(bundle_path: &Path) -> anyhow::Result<Inspection> {
    let runtime = ["node", "bun"]
        .into_iter()
        .find(|candidate| look(candidate))
        .context("install node or bun so check can load the bundle")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let script = env::temp_dir().join(format!("pitaya-inspect-{stamp}.cjs"));
    fs::write(&script, INSPECT_SCRIPT)?;
    let permissions = serde_json::to_string(rules::PLUGIN_PERMISSIONS)?;
    let output = Command::new(runtime)
        .arg(&script)
        .arg(bundle_path)
        .arg(permissions)
        .output();
    let _ = fs::remove_file(&script);
    let output = output?;
    if !output.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn require(report: &mut Report, field: &str, value: &str) {
    if value.trim().is_empty() {
        report.fail(
            format!("{field} is missing"),
            format!("add {field} to pitaya.json"),
        );
    }
}

fn version(report: &mut Report, field: &str, value: &str) {
    if value.is_empty() || !rules::is_plain_semver(value) {
        report.fail(
            format!("{field} must be MAJOR.MINOR.PATCH"),
            "pre-release suffixes break update checks",
        );
    }
}

fn run(dir: &Path, name: &str, args: &[&str]) -> anyhow::Result<()> {
    let output = Command::new(name).args(args).current_dir(dir).output()?;
    if output.status.success() {
        return Ok(());
    }
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Err(ux::problem_with(
        format!("{name} {} failed", args.join(" ")),
        "fix the errors and try again",
        anyhow::anyhow!("{}", text.trim()),
    ))
}

pub fn look(name: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return true;
        }
        cfg!(windows) && dir.join(format!("{name}.exe")).is_file()
    })
}

fn require_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r#"require\(\s*["']([^"']+)["']\s*\)"#).expect("require"))
}

fn esm_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?m)^\s*(import\s.+from\s|export\s)").expect("esm"))
}

fn eval_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\beval\s*\(").expect("eval"))
}

fn function_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"new\s+Function\s*\(").expect("function"))
}
