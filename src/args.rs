use std::{ffi::OsString, fs, str::FromStr};

use anyhow::{Context as _, bail};
use memory::store::TextEdit;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cloud::Change;

pub const HELP: &str = "\
Pitaya, the command for vault memory and for plugins, themes, and templates

Memory:
  pitaya recall [query] [--project <name>] [--kind <kind>]... [--include-superseded] [--max-tokens <n>]
  pitaya read <path> [--heading <heading>] [--max-tokens <n>]
  pitaya remember --kind <kind> --title <title> (--text <text> | --text-file <file>) [--project <name>]
                  [--replaces <path>]... [--different-from <path>]... [--disagrees-with <path>]...
  pitaya revise <path> (--old <text> --new <text>)... | --edits <json> | --edits-file <file>
  pitaya retire <path>
  pitaya suggest <path> (--old <text> --new <text>)... | --edits <json> | --edits-file <file> [--reason <text>]
  pitaya suggest-note <path> (--text <text> | --text-file <file>) [--reason <text>]
  pitaya mcp --agent <id> --vault <folder> [--data-dir <folder>]

With PITAYA_AGENT, the line from Create Access, the commands above work on the vault on the sync
server, and so do these, when the access may edit:
  pitaya list [folder]
  pitaya write <note> [--version <n>] (--text <text> | --text-file <file>)
  pitaya edit <note> (--old <text> --new <text>)... | --append <text> | --edits-file <file>
  pitaya move <note> <new path> [--links <n>]
  pitaya delete <note> --version <n>

Every one of these commands needs --agent <id>. --vault <folder> is the vault; without it the command
looks in this folder and above, then in PITAYA_VAULT. --run <id> keeps the writes of one
conversation together. --data-dir <folder> is where Pitaya keeps state.json.

Plugins, themes, and templates:
  pitaya create [name] --plugin|--theme|--template [--id <id>] [--author <name>] [--dir <folder>]
  pitaya check [directory] [--strict] [--json] [--skip-build]
  pitaya pack [directory]
  pitaya dev [directory] [--vault <folder>] [--once] [--clean]
  pitaya publish [patch|minor|major|<version>] [--dir <folder>] [--yes]
  pitaya status [directory] [--json]
  pitaya version

  -h, --help       shows this help
  -V, --version    shows the version";

/// Options that every memory command takes, and the rest of the words.
pub struct Call {
    pub agent: String,
    pub vault: Option<String>,
    pub run: Option<String>,
    pub data_dir: Option<String>,
    pub words: Vec<String>,
    pub flags: Flags,
}

#[derive(Default)]
pub struct Flags {
    pub project: Option<String>,
    pub kinds: Vec<String>,
    pub include_superseded: bool,
    pub max_tokens: Option<usize>,
    pub heading: Option<String>,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub text_file: Option<String>,
    pub replaces: Vec<String>,
    pub different_from: Vec<String>,
    pub disagrees_with: Vec<String>,
    pub old: Vec<String>,
    pub new: Vec<String>,
    pub edits: Option<String>,
    pub edits_file: Option<String>,
    pub reason: Option<String>,
    pub version: Option<u64>,
    pub append: Option<String>,
    pub links: Option<usize>,
}

impl Call {
    pub fn parse(mut arguments: impl Iterator<Item = OsString>) -> anyhow::Result<Self> {
        let mut call = Self {
            agent: String::new(),
            vault: None,
            run: None,
            data_dir: None,
            words: Vec::new(),
            flags: Flags::default(),
        };
        while let Some(argument) = arguments.next() {
            let text = argument
                .to_str()
                .context("an argument is not text")?
                .to_owned();
            if text == "--" {
                for rest in arguments {
                    call.words
                        .push(rest.to_str().context("an argument is not text")?.to_owned());
                }
                break;
            }
            if !text.starts_with('-') {
                call.words.push(text);
                continue;
            }
            match text.as_str() {
                "--agent" => call.agent = value(&mut arguments, "--agent")?,
                "--vault" => call.vault = Some(value(&mut arguments, "--vault")?),
                "--run" => call.run = Some(value(&mut arguments, "--run")?),
                "--data-dir" => call.data_dir = Some(value(&mut arguments, "--data-dir")?),
                "--project" => call.flags.project = Some(value(&mut arguments, "--project")?),
                "--kind" => {
                    let kind = value(&mut arguments, "--kind")?;
                    call.flags.kind = Some(kind.clone());
                    call.flags.kinds.push(kind);
                }
                "--include-superseded" => call.flags.include_superseded = true,
                "--max-tokens" => {
                    call.flags.max_tokens = Some(number(&mut arguments, "--max-tokens")?);
                }
                "--heading" => call.flags.heading = Some(value(&mut arguments, "--heading")?),
                "--title" => call.flags.title = Some(value(&mut arguments, "--title")?),
                "--text" => call.flags.text = Some(value(&mut arguments, "--text")?),
                "--text-file" => call.flags.text_file = Some(value(&mut arguments, "--text-file")?),
                "--replaces" => call
                    .flags
                    .replaces
                    .push(value(&mut arguments, "--replaces")?),
                "--different-from" => call
                    .flags
                    .different_from
                    .push(value(&mut arguments, "--different-from")?),
                "--disagrees-with" => call
                    .flags
                    .disagrees_with
                    .push(value(&mut arguments, "--disagrees-with")?),
                "--old" => call.flags.old.push(value(&mut arguments, "--old")?),
                "--new" => call.flags.new.push(value(&mut arguments, "--new")?),
                "--edits" => call.flags.edits = Some(value(&mut arguments, "--edits")?),
                "--edits-file" => {
                    call.flags.edits_file = Some(value(&mut arguments, "--edits-file")?)
                }
                "--version" => call.flags.version = Some(number(&mut arguments, "--version")?),
                "--links" => call.flags.links = Some(number(&mut arguments, "--links")?),
                "--append" => call.flags.append = Some(value(&mut arguments, "--append")?),
                "--reason" => call.flags.reason = Some(value(&mut arguments, "--reason")?),
                other => bail!("unknown option {other}, see pitaya --help"),
            }
        }
        if call.agent.is_empty() {
            bail!("this command needs --agent and the id that Pitaya gave the agent");
        }
        Ok(call)
    }

    pub fn word(&self, missing: &str) -> anyhow::Result<&str> {
        match self.words.as_slice() {
            [path] => Ok(path),
            [] => bail!("{missing}"),
            _ => bail!("{missing}, and nothing after it"),
        }
    }

    pub fn text(&self) -> anyhow::Result<String> {
        match (&self.flags.text, &self.flags.text_file) {
            (Some(text), None) => Ok(text.clone()),
            (None, Some(path)) => {
                fs::read_to_string(path).with_context(|| format!("cannot read {path}"))
            }
            (Some(_), Some(_)) => bail!("pass --text or --text-file, not both"),
            (None, None) => bail!("this command needs --text or --text-file"),
        }
    }

    pub fn edits(&self) -> anyhow::Result<Value> {
        match (
            self.flags.old.is_empty() && self.flags.new.is_empty(),
            &self.flags.edits,
            &self.flags.edits_file,
        ) {
            (false, None, None) => {
                if self.flags.old.len() != self.flags.new.len() {
                    bail!("each --old needs a --new");
                }
                let edits: Vec<_> = self
                    .flags
                    .old
                    .iter()
                    .zip(&self.flags.new)
                    .map(|(old, new)| json!({ "old": old, "new": new }))
                    .collect();
                Ok(Value::Array(edits))
            }
            (true, Some(edits), None) => {
                Ok(serde_json::from_str(edits).context("--edits needs JSON")?)
            }
            (true, None, Some(path)) => {
                let text =
                    fs::read_to_string(path).with_context(|| format!("cannot read {path}"))?;
                Ok(serde_json::from_str(&text).context("--edits-file needs JSON")?)
            }
            _ => bail!("pass --old/--new, --edits or --edits-file"),
        }
    }

    pub fn change(&self) -> anyhow::Result<Change> {
        if let Some(text) = &self.flags.append {
            let flags = &self.flags;
            let has_edits = !flags.old.is_empty()
                || !flags.new.is_empty()
                || flags.edits.is_some()
                || flags.edits_file.is_some();
            if has_edits {
                bail!("pass --append or edits, not both. Nothing was changed");
            }
            return Ok(Change::Append(text.clone()));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Edit {
            old: String,
            new: String,
        }
        let edits: Vec<Edit> = serde_json::from_value(self.edits()?)
            .context("each edit needs an old and a new text")?;
        if edits.is_empty() {
            bail!("there is no edit to make");
        }
        let edits = edits.into_iter().map(|edit| TextEdit {
            old: edit.old,
            new: edit.new,
        });
        Ok(Change::Passages(edits.collect()))
    }
}

fn number<T: FromStr>(
    arguments: &mut impl Iterator<Item = OsString>,
    option: &str,
) -> anyhow::Result<T> {
    let text = value(arguments, option)?;
    text.parse()
        .map_err(|_| anyhow::anyhow!("{option} needs a number, not {text}"))
}

fn value(arguments: &mut impl Iterator<Item = OsString>, option: &str) -> anyhow::Result<String> {
    arguments
        .next()
        .with_context(|| format!("{option} needs a value"))?
        .into_string()
        .map_err(|_| anyhow::anyhow!("{option} needs a text value"))
}
