//! The notes that an agent already downloaded, still encrypted, so that the next command asks the
//! server only for what changed. The names of the files say nothing about the notes.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use sync::{ContentHash, SyncPath};
use sync_client::{Content, VaultFiles};
use tempfile::NamedTempFile;

/// Older versions let `write` join a text with what changed since the agent read it.
const VERSIONS_KEPT: usize = 4;

pub struct Cache(Option<PathBuf>);

impl Cache {
    /// Without a folder for it, every command downloads the notes again.
    pub fn open(access: &str) -> Self {
        let folder = folder(access);
        Self(folder.filter(|folder| create_private(folder).is_ok()))
    }

    pub fn forget(access: &str) {
        let Some(folder) = folder(access) else {
            return;
        };
        match fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                super::warn_copy_stays(&folder, &error);
            }
            _ => {}
        }
    }

    pub fn read(&self, files: &VaultFiles, path: &SyncPath, version: u64) -> Option<Vec<u8>> {
        let sealed = fs::read(self.place(path, version)?).ok()?;
        files.open(&sealed).ok()
    }

    pub fn keep(&self, files: &VaultFiles, path: &SyncPath, content: &Content) {
        let Some(place) = self.place(path, content.version) else {
            return;
        };
        let kept = files
            .seal(&content.bytes)
            .map_err(anyhow::Error::from)
            .and_then(|sealed| replace(&place, &sealed));
        if let Err(error) = kept {
            eprintln!("a note is downloaded again next time: {error:#}");
        }
    }

    /// Removes what the access no longer reaches, and all but the last versions of the rest.
    pub fn keep_only<'a>(&self, paths: impl Iterator<Item = &'a SyncPath>) {
        let Some(folder) = &self.0 else {
            return;
        };
        let names: BTreeSet<_> = paths.map(name).collect();
        let mut versions: BTreeMap<String, Vec<(u64, PathBuf)>> = BTreeMap::new();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let file = entry.file_name();
            let Some((name, version)) = file.to_str().and_then(|file| file.split_once('.')) else {
                continue;
            };
            let Ok(version) = version.parse() else {
                continue;
            };
            let known = versions.entry(name.to_owned()).or_default();
            known.push((version, entry.path()));
        }
        for (name, mut known) in versions {
            known.sort_unstable_by(|a, b| b.cmp(a));
            let kept = if names.contains(&name) {
                VERSIONS_KEPT
            } else {
                0
            };
            for (_, file) in known.into_iter().skip(kept) {
                match fs::remove_file(&file) {
                    Err(error) if error.kind() != ErrorKind::NotFound => {
                        super::warn_copy_stays(&file, &error);
                    }
                    _ => {}
                }
            }
        }
    }

    fn place(&self, path: &SyncPath, version: u64) -> Option<PathBuf> {
        Some(self.0.as_ref()?.join(format!("{}.{version}", name(path))))
    }
}

fn name(path: &SyncPath) -> String {
    ContentHash::of(path.as_str().as_bytes()).to_string()
}

fn replace(place: &Path, sealed: &[u8]) -> anyhow::Result<()> {
    let mut file = NamedTempFile::new_in(place.parent().unwrap_or(Path::new(".")))?;
    file.write_all(sealed)?;
    file.persist(place)?;
    Ok(())
}

fn folder(access: &str) -> Option<PathBuf> {
    let from = |name| env::var_os(name).map(PathBuf::from);
    let caches = if cfg!(windows) {
        from("LOCALAPPDATA")
    } else {
        from("XDG_CACHE_HOME").or_else(|| Some(from("HOME")?.join(".cache")))
    };
    let caches = caches.filter(|caches| caches.is_absolute())?;
    Some(caches.join("pitaya").join(format!("agent-{access}")))
}

fn create_private(folder: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}
