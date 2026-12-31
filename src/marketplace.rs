use std::{env, time::Duration};

use serde::{Deserialize, Serialize};

const HOME: &str = "pitaya-md/marketplace";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub repository: String,
    pub version: String,
    pub downloads: u64,
    pub available: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Block {
    pub id: String,
    pub reason: String,
    /// Without them, the whole item is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub listed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Block>,
}

impl Block {
    pub fn covers(&self, version: &str) -> bool {
        let is_named = |versions: &Vec<String>| versions.iter().any(|each| each == version);
        self.versions.as_ref().is_none_or(is_named)
    }
}

/// The repository that has the list and takes the requests.
pub fn home() -> String {
    let home = env::var("PITAYA_MARKETPLACE").unwrap_or_default();
    match home.trim() {
        "" => HOME.to_owned(),
        home => home.to_owned(),
    }
}

pub fn lookup(id: &str) -> anyhow::Result<Status> {
    #[derive(Deserialize)]
    struct Catalog {
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Blocks {
        blocks: Vec<Block>,
    }
    let catalog: Catalog = read("catalog.json")?;
    let blocks: Blocks = read("blocks.json")?;
    let item = catalog.items.into_iter().find(|item| item.id == id);
    Ok(Status {
        listed: item.is_some(),
        item,
        blocked: blocks.blocks.into_iter().find(|block| block.id == id),
    })
}

/// `PITAYA_TEST_HOST` takes the place of both hosts of GitHub in tests.
pub fn host(name: &str) -> String {
    env::var("PITAYA_TEST_HOST").unwrap_or_else(|_| format!("https://{name}"))
}

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent("pitaya-cli")
        .build()
}

fn read<T: for<'de> Deserialize<'de>>(file: &str) -> anyhow::Result<T> {
    let host = host("raw.githubusercontent.com");
    let url = format!("{host}/{}/catalog/{file}", home());
    match agent().get(&url).call() {
        Ok(response) => Ok(response.into_json()?),
        Err(ureq::Error::Status(404, _)) => anyhow::bail!("{url} was not found"),
        Err(error) => Err(error.into()),
    }
}
