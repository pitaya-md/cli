#![allow(clippy::unwrap_used)]

use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    thread,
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
    for name in ["pitaya.json", "light.css", "dark.css"] {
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
    assert!(installed.join("pitaya.json").is_file());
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

#[cfg(unix)]
/// Answers as GitHub does: the lists of the Marketplace, and a release that is ready.
fn github(items: &'static str, blocks: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
            let body = if request.contains("catalog.json") {
                format!(r#"{{"format":1,"items":[{items}]}}"#)
            } else {
                format!(r#"{{"format":1,"blocks":[{blocks}]}}"#)
            };
            let length = body.len();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close");
            let body = if request.starts_with("HEAD") {
                ""
            } else {
                &body
            };
            write!(stream, "{head}\r\n\r\n{body}").unwrap();
        }
    });
    address
}

#[cfg(unix)]
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[cfg(unix)]
#[test]
fn publish_pushes_the_version_with_its_tag_or_changes_nothing() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let words = "create Warm --theme --id warm --author Ada --dir warm --no-git";
    ok(dir.path(), &words.split(' ').collect::<Vec<_>>());
    let project = dir.path().join("warm");
    let remote = dir.path().join("remote.git");
    git(dir.path(), &["init", "--quiet", "--bare", "remote.git"]);
    git(&project, &["init", "--quiet", "--initial-branch", "main"]);
    let home = "https://github.com/ada/warm";
    let instead = format!("url.{}.insteadOf", remote.display());
    git(&project, &["config", &instead, home]);
    git(&project, &["config", "user.name", "Ada"]);
    git(&project, &["config", "user.email", "ada@example.com"]);
    git(&project, &["remote", "add", "origin", home]);
    git(&project, &["add", "."]);
    git(&project, &["commit", "--quiet", "--message", "Start"]);

    let tools = tempfile::tempdir().unwrap();
    let empty = github("", "");
    let publish_at = |host: &str, args: &[&str]| {
        let path = std::env::var_os("PATH").unwrap();
        let program = std::env::split_paths(&path)
            .map(|folder| folder.join("git"))
            .find(|file| file.is_file())
            .unwrap();
        let link = tools.path().join("git");
        if !link.exists() {
            std::os::unix::fs::symlink(program, &link).unwrap();
        }
        let output = Command::new(pitaya())
            .current_dir(&project)
            .env("CI", "1")
            .env("PITAYA_NO_COLOR", "1")
            .env("PITAYA_TEST_HOST", host)
            .env("PATH", tools.path())
            .arg("publish")
            .args(args)
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    };

    let publish = |args: &[&str]| publish_at(&empty, args);

    let (is_done, text) = publish(&["minor"]);
    assert!(!is_done && text.contains("--yes"), "{text}");
    assert_eq!(git(&project, &["status", "--porcelain"]), "");
    assert_eq!(git(&remote, &["tag"]), "");

    let (is_done, text) = publish(&["--yes"]);
    assert!(is_done, "{text}");
    assert!(
        text.contains("title=Publish+warm+0.1.0&repository=ada%2Fwarm"),
        "{text}"
    );

    let other = github(
        r#"{"id":"warm","name":"Warm","repository":"eve/warm","version":"1.0.0","downloads":0,"available":true}"#,
        "",
    );
    let (is_done, text) = publish_at(&other, &["minor", "--yes"]);
    assert!(
        !is_done && text.contains("eve/warm") && text.contains("ada/warm"),
        "{text}"
    );
    assert_eq!(git(&remote, &["tag"]), "v0.1.0");

    let gh = tools.path().join("gh");
    let log = tools.path().join("asked");
    let open = r#"[{"title":"Publish warm-notes 1.0.0","url":"notes"},{"title":"Publish warm 0.1.0","url":"mine"}]"#;
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\n[ \"$2\" = list ] && echo '{open}'\nexit 0\n",
        log.display()
    );
    fs::write(&gh, script).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let (is_done, text) = publish(&["minor", "--yes"]);
    assert!(is_done && text.contains("Asked"), "{text}");
    let asked = fs::read_to_string(log).unwrap();
    assert!(
        asked.contains("issue edit mine --title Publish warm 0.2.0"),
        "{asked}"
    );
    assert!(!asked.contains("create"), "{asked}");
    assert_eq!(git(&remote, &["tag"]), "v0.1.0\nv0.2.0");
    let released = git(&remote, &["show", "main:pitaya.json"]);
    assert!(released.contains(r#""version": "0.2.0""#), "{released}");
    assert_eq!(
        git(&remote, &["rev-parse", "main"]),
        git(&remote, &["rev-parse", "v0.2.0"])
    );

    let blocked = github(
        "",
        r#"{"id":"warm","reason":"It hides text.","versions":["0.2.1"]}"#,
    );
    let (_, text) = publish_at(&blocked, &["patch"]);
    assert!(text.contains("It hides text."), "{text}");

    fs::write(project.join("light.css"), "").unwrap();
    let (is_done, text) = publish(&["patch", "--yes"]);
    assert!(!is_done && text.contains("not committed"), "{text}");
}
