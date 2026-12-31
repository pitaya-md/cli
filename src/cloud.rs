//! Commands against a vault that lives on the sync server.

mod cache;
mod notes;
mod session;

use std::{collections::BTreeMap, env, fs, io::ErrorKind, path::Path};

use anyhow::{Context as _, bail};
use memory::{
    AgentId, Grant, Mode, Reach,
    store::{connect, set_memory_folder, turn_on},
};
use sync::{SyncPath, wire::RemoteFile};
use sync_client::{AgentFolders, AgentLine, Error};
use vault::{Vault, VaultPath};

use self::{
    cache::Cache,
    session::{Copy, Session, is_note},
};
use crate::args::Call;

pub use self::notes::Change;

const LINE: &str = "PITAYA_AGENT";
const COMMANDS: &[&str] = &["list", "write", "edit", "move", "delete"];

pub fn is_command(name: &str) -> bool {
    COMMANDS.contains(&name)
}

pub fn line() -> anyhow::Result<Option<AgentLine>> {
    let Ok(line) = env::var(LINE) else {
        return Ok(None);
    };
    let line = line
        .parse()
        .with_context(|| format!("{LINE} does not hold the whole line from Create Access"))?;
    Ok(Some(line))
}

/// `in_vault` runs a memory command in a copy of what the access reaches.
pub fn run(
    line: &AgentLine,
    command: &str,
    agent: &AgentId,
    call: &Call,
    in_vault: impl FnOnce(&Vault) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    remove_old_copy(line.id());
    let answer = Session::open(line).and_then(|session| match command {
        "suggest" | "suggest-note" => bail!(
            "a cloud agent does not suggest. With an access that edits, use `pitaya edit` and \
             `pitaya write`"
        ),
        "read" if call.flags.heading.is_none() => notes::read(
            &session,
            call.word("read needs the path of a note")?,
            call.flags.max_tokens,
        ),
        command if is_command(command) => change_notes(&session, command, call),
        command => with_memory(&session, command, agent, in_vault),
    });
    let answer = answer.map_err(|error| match error.downcast_ref::<Error>() {
        Some(Error::SignedOut) => {
            Cache::forget(line.id());
            anyhow::anyhow!(
                "this access has ended. The person can create another one in Pitaya and replace \
                 {LINE}"
            )
        }
        Some(Error::NoAgentAccess) => {
            anyhow::anyhow!("this sync server does not offer access for agents")
        }
        _ => error,
    })?;
    println!("{answer}");
    Ok(())
}

fn change_notes(session: &Session, command: &str, call: &Call) -> anyhow::Result<String> {
    if command == "list" {
        return match call.words.as_slice() {
            [] => notes::list(session, None),
            [folder] => notes::list(session, Some(folder)),
            _ => bail!("list takes one folder"),
        };
    }
    session.may_edit()?;
    let version = call.flags.version;
    match command {
        "write" => {
            let note = call.word("write needs the path of a note")?;
            notes::write(session, note, &call.text()?, version)
        }
        "edit" => {
            let note = call.word("edit needs the path of a note")?;
            notes::edit(session, note, &call.change()?)
        }
        "delete" => {
            let note = call.word("delete needs the path of a note")?;
            notes::delete(session, note, version)
        }
        _ => match call.words.as_slice() {
            [from, to] => notes::move_note(session, from, to, call.flags.links),
            _ => bail!("move needs the path of a note and its new path"),
        },
    }
}

fn with_memory(
    session: &Session,
    command: &str,
    agent: &AgentId,
    in_vault: impl FnOnce(&Vault) -> anyhow::Result<String>,
) -> anyhow::Result<String> {
    let listed = session.list()?;
    if command == "recall" {
        if !listed.iter().any(|file| is_note(&file.path)) {
            return Ok(nothing_shared(
                &session.reach.folders,
                session.memory_folder(),
            ));
        }
        warn_of_empty_folders(session, &listed);
    }
    let copy = session.copy(&listed)?;
    let vault = connected(session, &copy, agent)?;
    let answer = if matches!(command, "remember" | "revise" | "retire") {
        let before = memory_files(copy.root.path(), session.memory_folder())?;
        let answer = in_vault(&vault)?;
        publish(session, &copy, &before)?;
        answer
    } else {
        in_vault(&vault)?
    };
    drop(vault);
    copy.close();
    Ok(answer)
}

/// Lets the agent read the copy as its access says.
fn connected(session: &Session, copy: &Copy, agent: &AgentId) -> anyhow::Result<Vault> {
    let (vault, _) = Vault::open(copy.root.path())?;
    turn_on(&vault)?;
    let memory =
        VaultPath::parse(session.memory_folder()).context("the memory folder is not valid")?;
    set_memory_folder(&vault, &memory)?;
    let reach = match &session.reach.folders {
        AgentFolders::All => Reach::All,
        AgentFolders::These(_) => {
            let folders = session.folders().into_iter().map(VaultPath::parse);
            let mut folders = folders.collect::<Result<Vec<_>, _>>()?;
            folders.retain(|folder| *folder != memory);
            Reach::These(folders)
        }
    };
    connect(&vault, agent, &Grant::new(Mode::Read, reach))?;
    Ok(vault)
}

fn publish(
    session: &Session,
    copy: &Copy,
    before: &BTreeMap<String, Vec<u8>>,
) -> anyhow::Result<()> {
    for (path, bytes) in memory_files(copy.root.path(), session.memory_folder())? {
        if before.get(&path) == Some(&bytes) {
            continue;
        }
        let known = copy.notes.get(&VaultPath::parse(&path)?);
        let base = known.map_or(0, |note| note.version);
        let path: SyncPath = path.parse()?;
        match session.upload(&path, &bytes, base) {
            Ok(_) => {}
            Err(Error::VersionConflict) => {
                bail!("the memory changed on the server, so it was not saved. Try again")
            }
            Err(error) => return Err(error).context("the memory was not saved"),
        }
    }
    Ok(())
}

fn warn_of_empty_folders(session: &Session, listed: &[RemoteFile]) {
    for folder in session.folders() {
        let start = format!("{folder}/");
        if !listed
            .iter()
            .any(|file| file.path.as_str().starts_with(&start))
        {
            eprintln!(
                "The folder {folder} of this access has no file. If it was renamed, the person \
                 chooses it again in Pitaya."
            );
        }
    }
}

/// Up to 0.1.0-test.2 the notes stayed in one folder with a known name.
fn remove_old_copy(access: &str) {
    let folder = std::env::temp_dir().join(format!("pitaya-agent-{access}"));
    match fs::remove_dir_all(&folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => warn_copy_stays(&folder, &error),
        _ => {}
    }
}

fn warn_copy_stays(folder: &Path, error: &std::io::Error) {
    eprintln!(
        "the copy of the notes in {} was not removed: {error}",
        folder.display()
    );
}

fn nothing_shared(folders: &AgentFolders, memory: &str) -> String {
    match folders {
        AgentFolders::These(folders) if folders.is_empty() => format!(
            "This access reads no folder of notes, only the memory folder \"{memory}\", which has no \
             memory on the server yet. The person chooses folders for it in Pitaya, on the page of \
             cloud agents."
        ),
        AgentFolders::These(folders) => format!(
            "The server has no note yet in the folders of this access: {} {memory}/. Check in Pitaya \
             that they have notes and that the sync has finished.",
            folders.join(" ")
        ),
        AgentFolders::All => "The server has no note yet in this vault. Check in Pitaya that the \
             sync has finished."
            .to_owned(),
    }
}

fn memory_files(root: &Path, memory: &str) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    let folder = root.join(memory);
    if !folder.is_dir() {
        return Ok(files);
    }
    let mut stack = vec![folder];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
                continue;
            }
            let relative = path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/");
            files.insert(relative, fs::read(path)?);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use sync_client::AgentFolders;

    use super::nothing_shared;

    #[test]
    fn an_access_without_files_says_which_folders_it_reads() {
        let none = AgentFolders::These(Vec::new());
        assert!(nothing_shared(&none, "Memory").contains("no folder of notes"));
        let folders = AgentFolders::These(vec!["Projects/".to_owned(), "Work/Plans/".to_owned()]);
        assert!(nothing_shared(&folders, "Memory").contains("Projects/ Work/Plans/ Memory/"));
    }
}
