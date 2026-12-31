#![allow(clippy::unwrap_used)]

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use memory::{
    AgentId, Grant, Mode, Reach,
    store::{Store, connect, turn_on},
};
use tempfile::TempDir;
use vault::Vault;

struct Fixture {
    folder: TempDir,
    data: TempDir,
    app: Vault,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        write(
            folder.path(),
            "Work/Plan.md",
            "# Plan\n\nShip the zebra on Friday.\n",
        );
        write(folder.path(), "Diary.md", "# Diary\n\nA secret zebra.\n");
        let (app, _) = Vault::open(folder.path()).unwrap();
        turn_on(&app).unwrap();
        connect(
            &app,
            &agent(),
            &Grant::new(
                Mode::Suggest,
                Reach::These(vec![vault::VaultPath::parse("Work").unwrap()]),
            ),
        )
        .unwrap();
        Self { folder, data, app }
    }

    fn pitaya(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pitaya"));
        command
            .current_dir(self.folder.path())
            .env("PITAYA_VAULT", self.folder.path())
            .env_remove("PITAYA_AGENT");
        command
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        self.pitaya()
            .args(args)
            .arg("--agent")
            .arg("codex")
            .arg("--vault")
            .arg(self.folder.path())
            .arg("--data-dir")
            .arg(self.data.path())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let location = root.join(path);
    fs::create_dir_all(location.parent().unwrap()).unwrap();
    fs::write(location, text).unwrap();
}

fn agent() -> AgentId {
    AgentId::parse("codex").unwrap()
}

fn pitaya() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_pitaya"))
}

#[test]
fn recall_stays_inside_the_budget_and_the_grant() {
    let fixture = Fixture::new();
    let found = fixture.ok(&["recall", "zebra", "--max-tokens", "200"]);
    assert!(found.contains("Work/Plan.md"), "{found}");
    assert!(!found.contains("Diary.md"), "{found}");
    assert!(!found.to_lowercase().contains("secret"), "{found}");
}

#[test]
fn read_gives_one_section() {
    let fixture = Fixture::new();
    let text = fixture.ok(&["read", "Work/Plan.md", "--heading", "Plan"]);
    assert!(text.contains("Ship the zebra on Friday."), "{text}");
}

#[test]
fn remember_refuses_when_a_similar_memory_exists() {
    let fixture = Fixture::new();
    fixture.ok(&[
        "remember",
        "--kind",
        "decision",
        "--title",
        "The editor uses GPUI",
        "--text",
        "It felt right.",
    ]);
    let output = fixture.run(&[
        "remember",
        "--kind",
        "decision",
        "--title",
        "The editor uses GPUI",
        "--text",
        "Still true.",
    ]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("similar memories"), "{error}");
}

#[test]
fn a_missing_agent_and_a_vault_with_memory_off_are_refused() {
    let fixture = Fixture::new();
    let missing = Command::new(pitaya())
        .args(["recall", "zebra", "--vault"])
        .arg(fixture.folder.path())
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--agent"));

    let other = tempfile::tempdir().unwrap();
    drop(Vault::open(other.path()).unwrap());
    let off = Command::new(pitaya())
        .args(["--agent", "codex", "--vault"])
        .arg(other.path())
        .args(["--data-dir"])
        .arg(fixture.data.path())
        .args(["recall", "zebra"])
        .output()
        .unwrap();
    assert!(!off.status.success());
}

#[test]
fn text_file_keeps_an_apostrophe_and_several_lines() {
    let fixture = Fixture::new();
    let file = fixture.folder.path().join("note.txt");
    fs::write(&file, "It's fine.\nSecond line.").unwrap();
    fixture.ok(&[
        "remember",
        "--kind",
        "fact",
        "--title",
        "Apostrophes stay",
        "--text-file",
        file.to_str().unwrap(),
    ]);
    let stored =
        fs::read_to_string(fixture.folder.path().join("Memory/Apostrophes stay.md")).unwrap();
    assert!(stored.contains("It's fine."), "{stored}");
    assert!(stored.contains("Second line."), "{stored}");
}

#[test]
fn the_same_run_groups_two_writes() {
    let fixture = Fixture::new();
    let run = uuid_v7();
    fixture.ok(&[
        "remember",
        "--kind",
        "fact",
        "--title",
        "Zebras are striped",
        "--text",
        "All of them.",
        "--run",
        &run,
    ]);
    fixture.ok(&[
        "remember",
        "--kind",
        "fact",
        "--title",
        "Okapis live in forests",
        "--text",
        "In Congo.",
        "--run",
        &run,
    ]);
    let history = Store::new(fixture.app.clone()).history(10).unwrap();
    assert_eq!(history.len(), 2);
    let id = memory::store::RunId::parse(&run).unwrap();
    assert!(history.iter().all(|past| past.change.run == Some(id)));
}

fn uuid_v7() -> String {
    // A fixed UUID v7 is enough: parse only checks the version nibble.
    "0198f1c2-7d0a-7c3e-9b1d-3f4f5a6b7c8d".to_owned()
}

#[test]
fn mcp_answers_initialize_and_tools_list() {
    let fixture = Fixture::new();
    let mut child = Command::new(pitaya())
        .args(["mcp", "--agent", "codex", "--vault"])
        .arg(fixture.folder.path())
        .args(["--data-dir"])
        .arg(fixture.data.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-11-25","capabilities":{{}},"clientInfo":{{"name":"test","version":"1"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{}}}}"#
        )
        .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"tools\""), "{stdout}");
    assert!(stdout.contains("recall"), "{stdout}");
}

#[test]
fn a_linked_vault_without_known_access_is_refused() {
    let fixture = Fixture::new();
    fs::write(
        fixture.folder.path().join(".pitaya/sync.json"),
        r#"{ "config": { "remoteVaultId": "v1", "enabled": true } }"#,
    )
    .unwrap();
    let output = fixture.run(&["recall", "zebra"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("not known"), "{error}");
}
