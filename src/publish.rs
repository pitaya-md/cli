//! Turns the state of a project into a release on GitHub, and asks the Marketplace to list it.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use serde::Deserialize;
use url::Url;

use crate::{manifest, marketplace, plugin, project::Project, rules, ux};

const WORKFLOW: &str = ".github/workflows/release.yml";
const VERSIONED: [&str; 2] = [manifest::FILE_NAME, "package.json"];
const PATIENCE: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_secs(5);

/// The repository of a project on GitHub, ready for a release.
pub struct Origin {
    /// `owner/name`.
    pub repository: String,
    branch: String,
}

impl Origin {
    pub fn read(dir: &Path) -> anyhow::Result<Self> {
        if !git(dir, &["rev-parse", "--show-prefix"]).is_ok_and(|prefix| prefix.is_empty()) {
            return Err(ux::problem(
                "This folder is not the root of a git repository",
                "run git init, and commit the project",
            ));
        }
        let address = git(dir, &["config", "--get", "remote.origin.url"]).unwrap_or_default();
        let Some(repository) = repository_of(&address) else {
            return Err(ux::problem(
                "The project is not on GitHub yet",
                "run gh repo create --public --source . --push, or add the remote origin",
            ));
        };
        let branch = git(dir, &["symbolic-ref", "--short", "HEAD"])
            .map_err(|_| ux::problem("No branch is checked out", "run git switch main"))?;
        if !dir.join(WORKFLOW).is_file() {
            return Err(ux::problem(
                format!("{WORKFLOW} is missing, so nothing would make the release"),
                "copy it from a new project of pitaya create",
            ));
        }
        if !git(dir, &["status", "--porcelain"])?.is_empty() {
            return Err(ux::problem(
                "There are changes that are not committed",
                "commit them, and publish again",
            ));
        }
        Ok(Self { repository, branch })
    }

    pub fn has_tag(&self, dir: &Path, version: &str) -> anyhow::Result<bool> {
        let tag = format!("refs/tags/v{version}");
        Ok(!git(dir, &["ls-remote", "--tags", "origin", &tag])?.is_empty())
    }

    /// Commits the version if it is new, and pushes it with its tag, both or none.
    pub fn push(&self, dir: &Path, version: &str) -> anyhow::Result<()> {
        if !git(dir, &["status", "--porcelain"])?.is_empty() {
            let message = format!("chore: release {version}");
            git(dir, &["commit", "--all", "--quiet", "--message", &message])?;
        }
        let tag = format!("v{version}");
        git(dir, &["tag", "--force", &tag])?;
        let branch = format!("HEAD:refs/heads/{}", self.branch);
        let tag = format!("refs/tags/{tag}");
        git(
            dir,
            &["push", "--quiet", "--atomic", "origin", &branch, &tag],
        )
        .context("git could not push the version. Fix it, and run pitaya publish again")?;
        Ok(())
    }

    /// Waits until the workflow of the author has made the release.
    pub fn wait_for_release(&self, version: &str) -> anyhow::Result<()> {
        let host = marketplace::host("github.com");
        let file = manifest::FILE_NAME;
        let address = format!(
            "{host}/{}/releases/download/v{version}/{file}",
            self.repository
        );
        let agent = marketplace::agent();
        let start = Instant::now();
        while agent.head(&address).call().is_err() {
            if start.elapsed() > PATIENCE {
                return Err(ux::problem(
                    "The release is not there yet",
                    format!(
                        "look at https://github.com/{}/actions, and publish again when it is",
                        self.repository
                    ),
                ));
            }
            thread::sleep(PAUSE);
        }
        Ok(())
    }

    /// Asks for a listing with the GitHub CLI, or gives the address of a form that is filled in.
    /// The Marketplace looks at an open request again when its title changes.
    pub fn ask_for_listing(&self, id: &str, version: &str) -> Request {
        let home = marketplace::home();
        let title = format!("Publish {id} {version}");
        let open = gh(&[
            "issue",
            "list",
            "--repo",
            &home,
            "--author",
            "@me",
            "--state",
            "open",
            "--limit",
            "100",
            "--json",
            "title,url",
        ]);
        if let Some(known) = open.and_then(|open| request_of(id, &open)) {
            let is_changed = known.title != title
                && gh(&["issue", "edit", &known.url, "--title", &title]).is_some();
            return match is_changed {
                true => Request::Made(known.url),
                false => Request::Open(known.url),
            };
        }
        let body = format!("### Repository\n\n{}\n", self.repository);
        let made = gh(&[
            "issue", "create", "--repo", &home, "--title", &title, "--body", &body,
        ]);
        match made {
            Some(address) => Request::Made(address),
            None => Request::Form(form_address(&home, &title, &self.repository)),
        }
    }
}

pub enum Request {
    Made(String),
    /// It was there already, and nothing makes the Marketplace look again.
    Open(String),
    Form(String),
}

#[derive(Deserialize)]
struct Issue {
    title: String,
    url: String,
}

/// The request for `id` in what `gh issue list` prints, whatever its version.
fn request_of(id: &str, open: &str) -> Option<Issue> {
    let issues: Vec<Issue> = serde_json::from_str(open).ok()?;
    issues.into_iter().find(|issue| {
        let mut words = issue.title.split_whitespace();
        words.next() == Some("Publish") && words.next() == Some(id)
    })
}

fn form_address(home: &str, title: &str, repository: &str) -> String {
    let fields = [
        ("template", "publish.yml"),
        ("title", title),
        ("repository", repository),
    ];
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    format!("https://github.com/{home}/issues/new?{query}")
}

/// `owner/name` from an address that git knows, over HTTPS or SSH.
fn repository_of(address: &str) -> Option<String> {
    let path = match address.strip_prefix("git@github.com:") {
        Some(path) => path.to_owned(),
        None => {
            let url = Url::parse(address).ok()?;
            (url.host_str() == Some("github.com")).then(|| url.path().to_owned())?
        }
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let is_name = |text: &str| !text.is_empty() && !text.contains('/');
    (is_name(owner) && is_name(name)).then(|| format!("{owner}/{name}"))
}

/// The version that `wish` asks for: `patch`, `minor`, `major`, or a version above `current`.
pub fn next_version(current: &str, wish: &str) -> anyhow::Result<String> {
    let parts = |version: &str| -> Option<[u64; 3]> {
        let parts: Result<Vec<u64>, _> = version.split('.').map(str::parse).collect();
        parts.ok()?.try_into().ok()
    };
    let refused = || {
        ux::problem(
            format!("{wish} is not a version above {current}"),
            "pass patch, minor, major, or a version such as 1.2.0",
        )
    };
    let now = parts(current).filter(|_| rules::is_plain_semver(current));
    let now @ [major, minor, patch] = now.ok_or_else(refused)?;
    let next = match wish {
        "patch" => [major, minor, patch + 1],
        "minor" => [major, minor + 1, 0],
        "major" => [major + 1, 0, 0],
        version if rules::is_plain_semver(version) => parts(version).ok_or_else(refused)?,
        _ => return Err(refused()),
    };
    if next <= now {
        return Err(refused());
    }
    let [major, minor, patch] = next;
    Ok(format!("{major}.{minor}.{patch}"))
}

/// The files with the version as they were, to put them back when nothing is published.
pub struct Versioned(Vec<(std::path::PathBuf, String)>);

impl Versioned {
    pub fn write(project: &Project, version: &str) -> anyhow::Result<Self> {
        let mut before = Vec::new();
        for name in VERSIONED {
            let path = project.dir.join(name);
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let old = format!(r#""version": "{}""#, project.version());
            let new = format!(r#""version": "{version}""#);
            if name == manifest::FILE_NAME && !text.contains(&old) {
                return Err(ux::problem(
                    format!("{name} does not have the line {old}"),
                    "write the version in that form",
                ));
            }
            fs::write(&path, text.replacen(&old, &new, 1))?;
            before.push((path, text));
        }
        Ok(Self(before))
    }

    pub fn undo(self) -> anyhow::Result<()> {
        for (path, text) in self.0 {
            fs::write(path, text)?;
        }
        Ok(())
    }
}

fn git(dir: &Path, words: &[&str]) -> anyhow::Result<String> {
    let output = Command::new("git")
        .args(words)
        .current_dir(dir)
        .stdin(Stdio::inherit())
        .output()
        .context("git could not start")?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("git {}: {}", words[0], reason.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// `None` when the GitHub CLI is not there, not signed in, or refuses.
fn gh(words: &[&str]) -> Option<String> {
    if !plugin::look("gh") {
        return None;
    }
    let output = Command::new("gh").args(words).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    output.status.success().then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_read_from_the_address_of_git() {
        for address in [
            "https://github.com/lia/calendar.git",
            "https://github.com/lia/calendar",
            "git@github.com:lia/calendar.git",
            "ssh://git@github.com/lia/calendar.git",
        ] {
            assert_eq!(repository_of(address).as_deref(), Some("lia/calendar"));
        }
        for address in ["", "https://gitlab.com/lia/calendar", "/srv/calendar.git"] {
            assert_eq!(repository_of(address), None, "{address}");
        }
    }

    #[test]
    fn a_version_only_goes_up() {
        let next = |wish| next_version("1.9.3", wish).ok();
        assert_eq!(next("patch").as_deref(), Some("1.9.4"));
        assert_eq!(next("minor").as_deref(), Some("1.10.0"));
        assert_eq!(next("major").as_deref(), Some("2.0.0"));
        assert_eq!(next("1.10.0").as_deref(), Some("1.10.0"));
        for wish in ["1.9.3", "1.9.0", "2.0", "2.0.0-beta", "later"] {
            assert_eq!(next(wish), None, "{wish}");
        }
    }
}
