//! What an agent does to notes. Every write names the version that it changes, so that the server
//! refuses it when someone else wrote meanwhile.

use std::{collections::BTreeMap, fmt::Write as _, time::Duration};

use anyhow::{Context as _, bail};
use memory::store::{TextEdit, replace_passages};
use merge::{Merge, merge_file};
use notes_index::{Index, Moves};
use sync::SyncPath;
use sync_client::Error;
use vault::{Vault, VaultPath};

use super::session::{Session, is_note};

const ATTEMPTS: usize = 4;
const LINES_IN_A_LIST: usize = 200;
const LINKED_NOTES: usize = 50;
const USUAL_TOKENS: usize = 4_000;
const BYTES_IN_A_TOKEN: usize = 4;

pub enum Change {
    Passages(Vec<TextEdit>),
    Append(String),
}

pub fn list(session: &Session, folder: Option<&str>) -> anyhow::Result<String> {
    let prefix = match folder.map(|folder| folder.trim_matches('/')) {
        None | Some("" | ".") => String::new(),
        Some(folder) => format!("{}/", VaultPath::parse(folder)?.as_str()),
    };
    let mut folders: BTreeMap<String, usize> = BTreeMap::new();
    let mut notes = BTreeMap::new();
    for file in session.list()? {
        if !is_note(&file.path) {
            continue;
        }
        let Some(rest) = file.path.as_str().strip_prefix(&prefix) else {
            continue;
        };
        match rest.split_once('/') {
            Some((name, _)) => *folders.entry(name.to_owned()).or_default() += 1,
            None => {
                notes.insert(rest.to_owned(), file.version);
            }
        }
    }
    if folders.is_empty() && notes.is_empty() {
        return Ok(match prefix.as_str() {
            "" => "This access reaches no note yet.".to_owned(),
            folder => format!("{folder} has no note that this access reaches."),
        });
    }
    let folders = folders.iter().map(|(name, count)| match count {
        1 => format!("{prefix}{name}/ 1 note"),
        count => format!("{prefix}{name}/ {count} notes"),
    });
    let notes = notes
        .iter()
        .map(|(name, version)| format!("{prefix}{name} version {version}"));
    let lines: Vec<_> = folders.chain(notes).collect();
    let mut answer = lines[..lines.len().min(LINES_IN_A_LIST)].join("\n");
    if lines.len() > LINES_IN_A_LIST {
        let more = lines.len() - LINES_IN_A_LIST;
        write!(
            answer,
            "\n{more} more. Use recall with words to find a note here"
        )?;
    }
    Ok(answer)
}

/// The whole text, exact, because an agent needs it to change the note.
pub fn read(session: &Session, note: &str, max_tokens: Option<usize>) -> anyhow::Result<String> {
    let path = parse(note)?;
    let content = session
        .current(&path)
        .map_err(|error| explain(error, &path))?
        .with_context(|| missing(&path))?;
    let text = String::from_utf8(content.bytes).context("the note is not text")?;
    let tokens = text.len() / BYTES_IN_A_TOKEN;
    if tokens > max_tokens.unwrap_or(USUAL_TOKENS) {
        bail!(
            "{path} takes about {tokens} tokens. Name a part with --heading, or raise --max-tokens"
        );
    }
    Ok(format!("{path} version {}\n\n{text}", content.version))
}

pub fn write(
    session: &Session,
    note: &str,
    text: &str,
    version: Option<u64>,
) -> anyhow::Result<String> {
    let path = parse(note)?;
    let Some(version) = version.filter(|version| *version > 0) else {
        return match session.upload(&path, text.as_bytes(), 0) {
            Ok(version) => Ok(format!("Created {path}, version {version}")),
            Err(Error::VersionConflict) => bail!(
                "{path} exists already. Read it, and pass its --version to replace the whole text"
            ),
            Err(error) => Err(explain(error.into(), &path)),
        };
    };
    let read = session.version(&path, version);
    let version = save(session, &path, read.as_deref(), text.as_bytes(), version)?;
    Ok(format!("Saved {path}, version {version}"))
}

pub fn edit(session: &Session, note: &str, change: &Change) -> anyhow::Result<String> {
    let path = parse(note)?;
    for _ in 0..ATTEMPTS {
        let content = session
            .current(&path)
            .map_err(|error| explain(error, &path))?
            .with_context(|| missing(&path))?;
        let text = String::from_utf8(content.bytes).context("the note is not text")?;
        let changed = match change {
            Change::Passages(edits) => {
                replace_passages(&text, edits).with_context(|| format!("{path} was not changed"))?
            }
            Change::Append(more) => appended(&text, more),
        };
        match session.upload(&path, changed.as_bytes(), content.version) {
            Ok(version) => return Ok(format!("Saved {path}, version {version}")),
            Err(Error::VersionConflict) => {}
            Err(error) => return Err(explain(error.into(), &path)),
        }
    }
    bail!("{path} keeps changing on the server, so it was not changed. Try again later")
}

pub fn delete(session: &Session, note: &str, version: Option<u64>) -> anyhow::Result<String> {
    let path = parse(note)?;
    let version = version
        .with_context(|| format!("delete needs --version, which `pitaya read` shows for {path}"))?;
    if session
        .current(&path)
        .map_err(|error| explain(error, &path))?
        .is_none()
    {
        bail!("{}", missing(&path));
    }
    match session.files.delete(&path, Some(version)) {
        Ok(()) => Ok(format!(
            "Deleted {path}. The person can bring it back from the deleted notes in Pitaya"
        )),
        Err(Error::VersionConflict) => bail!(
            "{path} changed after version {version}, so it was not deleted. Read it again first"
        ),
        Err(error) => Err(explain(error.into(), &path)),
    }
}

/// Moves the note first, because links can be corrected later but a note must not be in two places.
pub fn move_note(
    session: &Session,
    from: &str,
    to: &str,
    most_links: Option<usize>,
) -> anyhow::Result<String> {
    let (from, to) = (parse(from)?, parse(to)?);
    let (old, new) = (
        VaultPath::parse(from.as_str())?,
        VaultPath::parse(to.as_str())?,
    );
    let listed = session.list()?;
    if listed.iter().all(|file| file.path != from) {
        bail!("{}", missing(&from));
    }
    let copy = session.copy(&listed)?;
    copy.add_names(&listed)?;
    let (vault, _) = Vault::open(copy.root.path())?;
    let mut index = Index::open(vault.clone(), &vault.snapshot())?;
    while index.read_batch() {}
    let plan = index
        .snapshot()
        .plan_moves(&vault, Moves::one(old.clone(), new.clone()))?;
    let edits: Vec<_> = plan
        .edits()
        .iter()
        .map(|edit| {
            (
                edit.path().clone(),
                edit.text().to_owned(),
                edit.patch().apply(edit.text()),
            )
        })
        .collect();
    let unwritable = plan.unwritable().len();
    let linked = edits.iter().filter(|(path, ..)| *path != new).count();
    if linked > most_links.unwrap_or(LINKED_NOTES) {
        bail!(
            "{linked} notes link to {from}, and all of them would change. Nothing was moved. Pass \
             --links {linked} if the person wants this"
        );
    }
    let content = copy.notes.get(&old).with_context(|| missing(&from))?;
    let moved = session
        .files
        .rename(&from, &to, Some(content.version))
        .map_err(|error| match error {
            Error::VersionConflict => {
                anyhow::anyhow!("{from} changed meanwhile, so it was not moved. Try again")
            }
            error => explain(error.into(), &to),
        })?;

    let mut answer = format!("Moved {from} to {to}, version {}", moved.version);
    let (mut corrected, mut left) = (0, Vec::new());
    for (path, before, after) in &edits {
        let base = match *path == new {
            true => moved.version,
            false => copy.notes.get(path).map_or(0, |note| note.version),
        };
        let saved = parse(path.as_str()).and_then(|path| {
            save(
                session,
                &path,
                Some(before.as_bytes()),
                after.as_bytes(),
                base,
            )
        });
        match saved {
            Ok(version) if *path == new => {
                answer = format!("Moved {from} to {to}, version {version}");
            }
            Ok(_) => corrected += 1,
            Err(error) => left.push(format!("{}: {error:#}", path.as_str())),
        }
    }
    match corrected {
        0 => {}
        1 => answer.push_str(". Corrected the links in 1 note"),
        count => write!(answer, ". Corrected the links in {count} notes")?,
    }
    if unwritable > 0 {
        write!(
            answer,
            "\n{unwritable} links have no text that leads to the new place"
        )?;
    }
    if !left.is_empty() {
        write!(
            answer,
            "\nThese notes still have the old link:\n{}",
            left.join("\n")
        )?;
    }
    if !session.folders().is_empty() {
        answer.push_str("\nNotes outside the folders of this access may still have the old link");
    }
    drop(vault);
    copy.close();
    Ok(answer)
}

/// Uploads a text that was made from `read`, the note at version `base`. When someone else wrote
/// meanwhile, both changes are kept, or nothing is written.
fn save(
    session: &Session,
    path: &SyncPath,
    read: Option<&[u8]>,
    text: &[u8],
    base: u64,
) -> anyhow::Result<u64> {
    let (mut merged, mut base) = (text.to_vec(), base);
    for _ in 0..ATTEMPTS {
        match session.upload(path, &merged, base) {
            Err(Error::VersionConflict) => {}
            saved => return saved.map_err(|error| explain(error.into(), path)),
        }
        let current = session.current(path)?.with_context(|| missing(path))?;
        let both = read.map(|read| merge_file(path.as_str(), Some(read), text, &current.bytes));
        merged = match both {
            Some(Merge::Clean(both)) => both.into_owned(),
            Some(Merge::Conflict(_)) | None => bail!(
                "{path} is at version {} now, with other changes, so nothing was written. Read it \
                 again and make the change there",
                current.version
            ),
        };
        base = current.version;
    }
    bail!("{path} keeps changing on the server, so it was not changed. Try again later")
}

fn appended(text: &str, more: &str) -> String {
    let line = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let start = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        line
    };
    let end = if more.ends_with('\n') { "" } else { line };
    format!("{text}{start}{more}{end}")
}

fn parse(note: &str) -> anyhow::Result<SyncPath> {
    let path =
        VaultPath::parse(note).with_context(|| format!("{note} is not the path of a note"))?;
    let path: SyncPath = path.as_str().parse()?;
    if !is_note(&path) {
        bail!("{path} is not a note. The path of a note ends with .md");
    }
    Ok(path)
}

fn missing(path: &SyncPath) -> String {
    format!("there is no note {path}. Use `pitaya list` or `pitaya recall` to find it")
}

fn explain(error: anyhow::Error, path: &SyncPath) -> anyhow::Error {
    match error.downcast_ref::<Error>() {
        Some(Error::NoAccess(_)) => anyhow::anyhow!(
            "{path} is outside what this access may do. Nothing was changed. `pitaya list` shows \
             the folders, and the person changes them in Pitaya"
        ),
        Some(Error::Rejected(refused)) if refused.code.as_deref() == Some("path_exists") => {
            anyhow::anyhow!(
                "the place {path} is taken: by a note, by one that differs only in capital letters, \
                 or by a deleted note that can still come back. Choose another name"
            )
        }
        Some(Error::TooLarge) => anyhow::anyhow!("{path} is longer than an agent may write"),
        Some(Error::Busy { retry_after }) => anyhow::anyhow!(
            "this access wrote too much in a short time. Nothing was changed. Try again in {} \
             minutes",
            retry_after
                .as_secs()
                .div_ceil(Duration::from_secs(60).as_secs())
        ),
        Some(Error::Offline(_)) => error.context(format!(
            "the sync server did not answer. The change to {path} may have arrived, so read it \
             before you try again"
        )),
        _ => error,
    }
}
