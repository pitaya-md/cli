use std::{collections::BTreeMap, env, time::Duration};

use serde::{Deserialize, Serialize};

const DEFAULT_REPO: &str = "pitaya-md/registry";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub repo: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Stats {
    #[serde(default)]
    pub downloads: i64,
    #[serde(default)]
    pub stars: i64,
    #[serde(default)]
    pub votes: i64,
    #[serde(default)]
    pub latest: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Block {
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub versions: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub listed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<Stats>,
    pub verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Block>,
}

pub fn repo() -> String {
    env::var("PITAYA_REGISTRY")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_REPO.to_owned())
}

pub fn lookup(kind: &str, id: &str) -> anyhow::Result<Status> {
    let file = if kind == "theme" {
        "themes.json"
    } else {
        "plugins.json"
    };
    let group = if kind == "theme" { "themes" } else { "plugins" };
    let entries: Vec<Entry> = get_json(&raw_url("main", file))?;
    let mut status = Status::default();
    if let Some(entry) = entries.into_iter().find(|entry| entry.id == id) {
        status.listed = true;
        status.entry = Some(entry);
    }
    #[derive(Deserialize)]
    struct StatsFile {
        #[serde(default)]
        plugins: BTreeMap<String, Stats>,
        #[serde(default)]
        themes: BTreeMap<String, Stats>,
    }
    if let Ok(stats) = get_json::<StatsFile>(&raw_url("data", "stats.json")) {
        let source = if group == "themes" {
            stats.themes
        } else {
            stats.plugins
        };
        status.stats = source.get(id).cloned();
    }
    #[derive(Deserialize)]
    struct Verified {
        kind: String,
        id: String,
    }
    if let Ok(verified) = get_json::<Vec<Verified>>(&raw_url("main", "verified.json")) {
        status.verified = verified
            .iter()
            .any(|item| item.kind == kind && item.id == id);
    }
    if let Ok(blocked) = get_json::<Vec<Block>>(&raw_url("main", "blocked.json")) {
        status.blocked = blocked
            .into_iter()
            .find(|item| item.kind == kind && item.id == id);
    }
    Ok(status)
}

fn raw_url(branch: &str, file: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/{}/{branch}/{file}",
        repo()
    )
}

fn get_json<T: for<'de> Deserialize<'de>>(url: &str) -> anyhow::Result<T> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build();
    let response = match agent.get(url).set("User-Agent", "pitaya-cli").call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => anyhow::bail!("{url} was not found"),
        Err(ureq::Error::Status(code, response)) => {
            anyhow::bail!("{url} returned {code} {}", response.status_text());
        }
        Err(error) => return Err(error.into()),
    };
    Ok(response.into_json()?)
}
