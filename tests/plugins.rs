#![allow(clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use tempfile::TempDir;

fn pitaya() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_pitaya"))
}

fn run(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(pitaya())
        .current_dir(dir)
        .env("CI", "1")
        .env("PITAYA_NO_COLOR", "1")
        .args(args)
        .output()
        .unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let output = run(dir, args);
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn vault() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join(".pitaya")).unwrap();
    fs::write(
        folder.path().join(".pitaya/vault.json"),
        r#"{"id":"notes","name":"Notes"}"#,
    )
    .unwrap();
    folder
}

#[test]
fn help_lists_memory_and_plugin_commands() {
    let output = Command::new(pitaya()).arg("--help").output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("pitaya recall"), "{text}");
    assert!(text.contains("pitaya create"), "{text}");
    assert!(text.contains("pitaya pack"), "{text}");
}

#[test]
fn version_and_flag_print_the_same_version() {
    let command = ok(Path::new("."), &["version"]);
    let flag = ok(Path::new("."), &["--version"]);
    assert_eq!(command, flag);
    assert!(command.contains(env!("PITAYA_CLI_VERSION")), "{command}");
}

#[test]
fn create_check_and_pack_a_theme() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "create",
            "Warm Notes",
            "--theme",
            "--id",
            "warm-notes",
            "--author",
            "Ada",
            "--dir",
            "warm-notes",
            "--no-git",
        ],
    );
    let project = dir.path().join("warm-notes");
    let checked = ok(&project, &["check"]);
    assert!(checked.contains("passed"), "{checked}");
    ok(&project, &["pack"]);
    for name in ["manifest.json", "light.css", "dark.css"] {
        assert!(
            project
                .join("dist/pitaya-build/assets")
                .join(name)
                .is_file(),
            "missing {name}"
        );
    }
}

#[test]
fn create_check_and_pack_a_template() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "create",
            "Daily",
            "--template",
            "--id",
            "daily",
            "--author",
            "Ada",
            "--dir",
            "daily",
            "--no-git",
        ],
    );
    let project = dir.path().join("daily");
    ok(&project, &["check"]);
    ok(&project, &["pack"]);
    assert!(
        project
            .join("dist/pitaya-build/assets/template.json")
            .is_file()
    );
}

#[test]
fn check_loads_a_plugin_bundle() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "create",
            "Hello",
            "--plugin",
            "--id",
            "hello",
            "--author",
            "Ada",
            "--dir",
            "hello",
            "--no-install",
            "--no-git",
        ],
    );
    let project = dir.path().join("hello");
    fs::create_dir_all(project.join("dist")).unwrap();
    fs::write(
        project.join("dist/index.js"),
        r#"
const manifest = { id: "hello", name: "Hello", version: "0.1.0", permissions: ["editor:write"] };
module.exports = { default: { manifest, contributes: { commands: [] } } };
"#,
    )
    .unwrap();
    let checked = ok(&project, &["check", "--skip-build"]);
    assert!(checked.contains("passed"), "{checked}");
}

#[test]
fn dev_installs_and_cleans_a_theme_in_a_vault() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "create",
            "Warm Notes",
            "--theme",
            "--id",
            "warm-notes",
            "--author",
            "Ada",
            "--dir",
            "warm-notes",
            "--no-git",
        ],
    );
    let project = dir.path().join("warm-notes");
    let vault = vault();
    let config = tempfile::tempdir().unwrap();
    let install = Command::new(pitaya())
        .current_dir(&project)
        .env("CI", "1")
        .env("PITAYA_NO_COLOR", "1")
        .env("PITAYA_CONFIG_DIR", config.path())
        .args(["dev", "--once", "--vault"])
        .arg(vault.path())
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    let installed = vault.path().join(".pitaya/themes/warm-notes");
    assert!(installed.join("manifest.json").is_file());
    assert!(installed.join(".pitaya-dev").is_file());
    let clean = Command::new(pitaya())
        .current_dir(&project)
        .env("CI", "1")
        .env("PITAYA_NO_COLOR", "1")
        .env("PITAYA_CONFIG_DIR", config.path())
        .args(["dev", "--clean", "--vault"])
        .arg(vault.path())
        .output()
        .unwrap();
    assert!(
        clean.status.success(),
        "{}",
        String::from_utf8_lossy(&clean.stderr)
    );
    assert!(!installed.exists());
}

#[test]
fn create_without_a_kind_fails_when_there_is_no_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), &["create", "Hello"]);
    assert!(!output.status.success());
    let error = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(error.contains("kind and a name"), "{error}");
}
