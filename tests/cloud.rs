#![allow(clippy::unwrap_used, clippy::panic)]

mod server;

use std::{fs, thread};

use pretty_assertions::assert_eq;
use server::Cloud;
use sync_client::{AgentFolders, AgentMode, Method};

fn editor() -> Cloud {
    Cloud::new(AgentMode::Edit, AgentFolders::All)
}

fn entries(folder: &std::path::Path) -> usize {
    fs::read_dir(folder).map_or(0, Iterator::count)
}

#[test]
fn commands_at_the_same_time_leave_no_readable_note_behind() {
    let cloud = editor();
    cloud.write("Work/Plan.md", "# Plan\n\nShip the zebra.\n");
    cloud.write("Loose.md", "# Loose\n\nA giraffe.\n");
    let old = cloud
        .temporary()
        .join(format!("pitaya-agent-{}/Work", cloud.id));
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("Deleted.md"), "# Deleted\n\nAn old zebra.\n").unwrap();
    thread::scope(|scope| {
        let runs: Vec<_> = (0..6)
            .map(|_| scope.spawn(|| cloud.good(&["recall", "zebra"])))
            .collect();
        for run in runs {
            let text = run.join().unwrap();
            assert!(text.contains("Ship the zebra"), "{text}");
            assert!(!text.contains("old zebra"), "{text}");
        }
    });
    assert!(cloud.good(&["recall", "giraffe"]).contains("Loose.md"));
    let zebra = [
        "remember",
        "--kind",
        "fact",
        "--title",
        "The zebra",
        "--text",
        "It ships.",
    ];
    cloud.good(&zebra);
    assert!(cloud.good(&["recall", "ships"]).contains("The zebra"));
    assert_eq!(entries(&cloud.temporary()), 0);
    assert_eq!(entries(&cloud.cache()), 3);
    for file in fs::read_dir(cloud.cache()).unwrap() {
        let bytes = fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(5).any(|part| part == b"zebra"));
    }
}

#[test]
fn a_note_is_downloaded_once_and_forgotten_with_the_access() {
    let cloud = editor();
    cloud.write("Work/Plan.md", "# Plan\n\nShip the zebra.\n");
    cloud.write("Work/photo.png", "a photo");
    let downloads = || {
        let requests = cloud.server.requests();
        let is_download = |target: &str| target.contains("/batch") || target.contains("/files?");
        requests
            .iter()
            .filter(|asked| is_download(&asked.target))
            .count()
    };
    cloud.good(&["recall", "zebra"]);
    let first = downloads();
    assert!(cloud.good(&["recall", "zebra"]).contains("Ship the zebra"));
    assert_eq!(downloads(), first);
    cloud.write("Work/Plan.md", "# Plan\n\nShip the zebra on Friday.\n");
    assert!(cloud.good(&["recall", "zebra"]).contains("Friday"));

    cloud
        .owner
        .delete_agent_access(cloud.files.vault(), &cloud.id)
        .unwrap();
    assert!(
        cloud
            .bad(&["recall", "zebra"])
            .contains("this access has ended")
    );
    assert!(!cloud.cache().exists());
}

#[test]
fn an_agent_writes_and_edits_without_losing_what_others_wrote() {
    let cloud = editor();
    let answer = cloud.good(&["write", "Work/Plan.md", "--text", "one\n\ntwo\n\nthree\n"]);
    assert_eq!(answer, "Created Work/Plan.md, version 1\n");
    assert!(
        cloud
            .bad(&["write", "Work/Plan.md", "--text", "x"])
            .contains("exists already")
    );
    let read = cloud.good(&["read", "Work/Plan.md"]);
    assert_eq!(read, "Work/Plan.md version 1\n\none\n\ntwo\n\nthree\n\n");

    cloud.write("Work/Plan.md", "ONE\n\ntwo\n\nthree\n");
    let text = "one\n\ntwo\n\nthree\n\nfour\n";
    cloud.good(&["write", "Work/Plan.md", "--version", "1", "--text", text]);
    let both = "ONE\n\ntwo\n\nthree\n\nfour\n";
    assert_eq!(cloud.text("Work/Plan.md").unwrap(), both);

    let contested = cloud.bad(&["write", "Work/Plan.md", "--version", "1", "--text", "uno\n"]);
    assert!(contested.contains("nothing was written"), "{contested}");
    assert_eq!(cloud.text("Work/Plan.md").unwrap(), both);

    cloud.good(&["edit", "Work/Plan.md", "--old", "two", "--new", "2"]);
    let mixed = [
        "edit",
        "Work/Plan.md",
        "--append",
        "five",
        "--old",
        "four",
        "--new",
        "4",
    ];
    assert!(cloud.bad(&mixed).contains("not both"));
    cloud.good(&["edit", "Work/Plan.md", "--append", "five"]);
    cloud.bad(&["edit", "Work/Plan.md", "--old", "r", "--new", "R"]);
    let edited = "ONE\n\n2\n\nthree\n\nfour\nfive\n";
    assert_eq!(cloud.text("Work/Plan.md").unwrap(), edited);

    thread::scope(|scope| {
        for line in ["a", "b", "c"] {
            let cloud = &cloud;
            scope.spawn(move || cloud.good(&["edit", "Work/Plan.md", "--append", line]));
        }
    });
    let text = cloud.text("Work/Plan.md").unwrap();
    assert!(
        text.starts_with(edited) && text.len() == edited.len() + 6,
        "{text}"
    );

    cloud.bad(&["delete", "Work/Plan.md"]);
    cloud.bad(&["delete", "Work/Plan.md", "--version", "1"]);
    assert!(cloud.text("Work/Plan.md").is_some());
    let version = cloud.files.info(&"Work/Plan.md".parse().unwrap());
    let version = version.unwrap().unwrap().version.to_string();
    cloud.good(&["delete", "Work/Plan.md", "--version", &version]);
    assert_eq!(cloud.text("Work/Plan.md"), None);
}

#[test]
fn a_moved_note_keeps_its_links() {
    let cloud = editor();
    cloud.write("Work/Plan.md", "![](photo.png)\n");
    cloud.write("Work/photo.png", "a photo");
    cloud.write("Diary.md", "See [the plan](Work/Plan.md) and [[Plan]].\n");
    cloud.write("Other.md", "Nothing here.\n");

    let refused = cloud.bad(&["move", "Work/Plan.md", "Old/Goal.md", "--links", "0"]);
    assert!(refused.contains("Nothing was moved"), "{refused}");
    let answer = cloud.good(&["move", "Work/Plan.md", "Old/Goal.md"]);
    assert!(answer.contains("Corrected the links in 1 note"), "{answer}");
    assert_eq!(cloud.text("Work/Plan.md"), None);
    assert_eq!(
        cloud.text("Old/Goal.md").unwrap(),
        "![](../Work/photo.png)\n"
    );
    let diary = "See [the plan](Old/Goal.md) and [[Goal]].\n";
    assert_eq!(cloud.text("Diary.md").unwrap(), diary);
    cloud.bad(&["move", "Old/Goal.md", "Other.md"]);
    assert_eq!(cloud.text("Other.md").unwrap(), "Nothing here.\n");
    assert_eq!(entries(&cloud.temporary()), 0);
}

#[test]
fn an_access_that_reads_writes_only_memories() {
    let folders = AgentFolders::These(vec!["Work/".to_owned()]);
    let cloud = Cloud::new(AgentMode::Read, folders);
    cloud.write("Work/Plan.md", "# Plan\n\nShip the zebra.\n");
    let changes = [
        &["write", "Work/New.md", "--text", "x"][..],
        &["edit", "Work/Plan.md", "--append", "x"],
        &["delete", "Work/Plan.md", "--version", "1"],
        &["move", "Work/Plan.md", "Work/Goal.md"],
    ];
    for change in changes {
        assert!(cloud.bad(change).contains("only reads notes"));
    }
    let list = cloud.good(&["list"]);
    assert_eq!(list, "Work/ 1 note\n");
    assert_eq!(cloud.good(&["list", "Work"]), "Work/Plan.md version 1\n");

    let before = cloud.server.requests().len();
    cloud.good(&[
        "remember",
        "--kind",
        "fact",
        "--title",
        "The zebra",
        "--text",
        "It ships.",
    ]);
    let requests = cloud.server.requests();
    let writes = requests[before..]
        .iter()
        .filter(|asked| asked.method == Method::Post && asked.target.ends_with("/files"));
    assert_eq!(writes.count(), 1);
    assert!(cloud.good(&["recall", "ships"]).contains("The zebra"));
}
