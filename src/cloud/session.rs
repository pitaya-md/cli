use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::Arc,
};

use anyhow::{Context as _, bail};
use sync::{ContentHash, SyncPath, wire::RemoteFile};
use sync_client::{
    AgentFolders, AgentLine, AgentMode, AgentReach, Content, Error, HttpTransport, SystemClock,
    VaultFiles,
};
use tempfile::TempDir;
use vault::VaultPath;

use super::cache::Cache;

const FILES_IN_A_REQUEST: usize = 200;

pub struct Session {
    pub files: VaultFiles,
    pub reach: AgentReach,
    cache: Cache,
}

/// The notes of one command, readable until it ends. Only this person can open the folder.
pub struct Copy {
    pub root: TempDir,
    pub notes: BTreeMap<VaultPath, Content>,
}

impl Session {
    pub fn open(line: &AgentLine) -> anyhow::Result<Self> {
        let transport = HttpTransport::new(concat!("pitaya/", env!("PITAYA_CLI_VERSION")));
        let session = line.open(Arc::new(transport), Arc::new(SystemClock))?;
        Ok(Self {
            files: session.files,
            reach: session.reach,
            cache: Cache::open(line.id()),
        })
    }

    /// Everything that the access reaches, attachments too.
    pub fn list(&self) -> anyhow::Result<Vec<RemoteFile>> {
        let files = self.files.list()?.files;
        for file in &files.rejected {
            eprintln!("a file of the server is left out: {file:?}");
        }
        let files: Vec<_> = files
            .items
            .into_iter()
            .filter(|file| !file.deleted)
            .collect();
        self.cache.keep_only(files.iter().map(|file| &file.path));
        Ok(files)
    }

    pub fn copy(&self, listed: &[RemoteFile]) -> anyhow::Result<Copy> {
        let root = tempfile::Builder::new().prefix("pitaya-agent-").tempdir()?;
        let mut notes = BTreeMap::new();
        for (path, content) in self.contents(listed)? {
            let Ok(place) = VaultPath::parse(path.as_str()) else {
                eprintln!("{path} is left out, because this computer cannot name it");
                continue;
            };
            write(root.path(), &place, &content.bytes)?;
            notes.insert(place, content);
        }
        Ok(Copy { root, notes })
    }

    fn contents(&self, listed: &[RemoteFile]) -> anyhow::Result<Vec<(SyncPath, Content)>> {
        let mut found = Vec::with_capacity(listed.len());
        let mut missing = BTreeSet::new();
        for file in listed.iter().filter(|file| is_note(&file.path)) {
            match self.cached(file) {
                Some(content) => found.push((file.path.clone(), content)),
                None => {
                    missing.insert(file.path.clone());
                }
            }
        }
        while !missing.is_empty() {
            let asked: Vec<_> = missing.iter().take(FILES_IN_A_REQUEST).cloned().collect();
            let before = missing.len();
            let mut failure = None;
            self.files.download_many(&asked, |path, content| {
                match content {
                    Ok(content) => {
                        missing.remove(&path);
                        self.cache.keep(&self.files, &path, &content);
                        found.push((path, content));
                    }
                    Err(Error::NotFound) => {
                        missing.remove(&path);
                    }
                    Err(error) => failure = Some(error),
                };
            })?;
            if missing.len() == before {
                return match failure {
                    Some(error) => Err(error).context("a note could not be downloaded"),
                    None => bail!("the sync server left out notes that it listed"),
                };
            }
        }
        Ok(found)
    }

    fn cached(&self, file: &RemoteFile) -> Option<Content> {
        let bytes = self.cache.read(&self.files, &file.path, file.version)?;
        let hash = ContentHash::of(&bytes);
        file.checksum
            .is_none_or(|listed| listed == hash)
            .then_some(Content {
                bytes,
                hash,
                version: file.version,
            })
    }

    /// A version that this agent read earlier.
    pub fn version(&self, path: &SyncPath, version: u64) -> Option<Vec<u8>> {
        self.cache.read(&self.files, path, version)
    }

    /// The note as the server has it now, or nothing when it has none.
    pub fn current(&self, path: &SyncPath) -> anyhow::Result<Option<Content>> {
        let Some(file) = self.files.info(path)?.filter(|file| !file.deleted) else {
            return Ok(None);
        };
        if let Some(content) = self.cached(&file) {
            return Ok(Some(content));
        }
        let content = match self.files.download(path, None) {
            Err(Error::NotFound) => return Ok(None),
            content => content?,
        };
        let is_same_version = content.version == file.version;
        if is_same_version && file.checksum.is_some_and(|listed| listed != content.hash) {
            bail!(
                "the server has another text for {path} than the one it lists. Nothing was changed"
            );
        }
        self.cache.keep(&self.files, path, &content);
        Ok(Some(content))
    }

    pub fn upload(&self, path: &SyncPath, text: &[u8], base: u64) -> Result<u64, Error> {
        let version = self.files.upload(path, text, Some(base))?.version;
        let content = Content {
            bytes: text.to_vec(),
            hash: ContentHash::of(text),
            version,
        };
        self.cache.keep(&self.files, path, &content);
        Ok(version)
    }

    pub fn may_edit(&self) -> anyhow::Result<()> {
        if self.reach.mode == AgentMode::Edit {
            return Ok(());
        }
        bail!(
            "this access only reads notes and writes memories. The person can let it edit in Pitaya, \
             on the page of cloud agents, and the line stays the same"
        )
    }

    pub fn folders(&self) -> Vec<&str> {
        match &self.reach.folders {
            AgentFolders::All => Vec::new(),
            AgentFolders::These(folders) => folders.iter().map(|folder| trimmed(folder)).collect(),
        }
    }

    pub fn memory_folder(&self) -> &str {
        trimmed(&self.reach.memory_folder)
    }
}

impl Copy {
    /// The files that are not notes, without their content, so that links to them are known.
    pub fn add_names(&self, listed: &[RemoteFile]) -> anyhow::Result<()> {
        for file in listed.iter().filter(|file| !is_note(&file.path)) {
            if let Ok(place) = VaultPath::parse(file.path.as_str()) {
                write(self.root.path(), &place, b"")?;
            }
        }
        Ok(())
    }

    pub fn close(self) {
        let folder = self.root.path().to_owned();
        if let Err(error) = self.root.close() {
            super::warn_copy_stays(&folder, &error);
        }
    }
}

pub fn is_note(path: &SyncPath) -> bool {
    path.as_str().ends_with(".md")
}

fn trimmed(folder: &str) -> &str {
    folder.trim_matches('/')
}

fn write(root: &Path, place: &VaultPath, bytes: &[u8]) -> anyhow::Result<()> {
    let file = root.join(place.as_str());
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, bytes)?;
    Ok(())
}
