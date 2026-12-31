use std::{
    ffi::OsString,
    io::{self, BufReader},
};

use agent_tools::{RunId, Toolbox, join};
use anyhow::{Context as _, bail};
use memory::AgentId;
use serde_json::{Value, json};

use crate::{
    args::Call,
    cloud,
    vault::{data_dir, folder},
};

const COMMANDS: &[&str] = &[
    "recall",
    "read",
    "remember",
    "revise",
    "retire",
    "suggest",
    "suggest-note",
];

pub fn is_command(name: &str) -> bool {
    COMMANDS.contains(&name) || cloud::is_command(name)
}

pub fn run(command: &str, arguments: impl Iterator<Item = OsString>) -> anyhow::Result<()> {
    let call = Call::parse(arguments)?;
    let agent = AgentId::parse(&call.agent)?;
    if let Some(line) = cloud::line()? {
        return cloud::run(&line, command, &agent, &call, |vault| {
            let mut tools = match call.run.as_deref() {
                Some(run) => {
                    let run = RunId::parse(run).context("--run needs the id of a conversation")?;
                    Toolbox::for_run(vault.clone(), agent.clone(), run)
                }
                None => Toolbox::new(vault.clone(), agent.clone()),
            };
            let (tool, arguments) = request(command, &call)?;
            Ok(tools.call(tool, arguments)?)
        });
    }
    if cloud::is_command(command) {
        bail!(
            "{command} is for an agent in the cloud. On this computer, use suggest or suggest-note"
        );
    }
    let vault_folder = folder(call.vault.as_deref())?;
    let vault = join(&vault_folder, &agent)?;
    sync_engine::follow_known_access(
        &vault,
        &data_dir(call.data_dir.as_deref())?.join("state.json"),
    )?;
    let mut tools = match call.run.as_deref() {
        Some(run) => {
            let run = RunId::parse(run).context("--run needs the id of a conversation")?;
            Toolbox::for_run(vault, agent, run)
        }
        None => Toolbox::new(vault, agent),
    };
    let (tool, arguments) = request(command, &call)?;
    let answer = tools.call(tool, arguments)?;
    println!("{answer}");
    Ok(())
}

pub fn mcp(mut arguments: impl Iterator<Item = OsString>) -> anyhow::Result<()> {
    let (mut agent, mut vault, mut data) = (None, None, None);
    while let Some(argument) = arguments.next() {
        let option = match argument.to_str() {
            Some("--agent") => &mut agent,
            Some("--vault") => &mut vault,
            Some("--data-dir") => &mut data,
            _ => bail!("unknown option {}, see pitaya --help", argument.display()),
        };
        *option = Some(arguments.next().context("an option needs a value")?);
    }
    let agent = agent.context("pitaya mcp needs --agent and the id that Pitaya gave the agent")?;
    let agent = AgentId::parse(&agent.to_string_lossy())?;
    let vault_folder = folder(vault.as_ref().map(|path| path.to_string_lossy()).as_deref())?;
    let data_dir = data_dir(data.as_ref().map(|path| path.to_string_lossy()).as_deref())?;
    let vault = join(&vault_folder, &agent)?;
    sync_engine::follow_known_access(&vault, &data_dir.join("state.json"))?;
    let input = BufReader::new(io::stdin());
    mcp_server::serve(input, io::stdout(), Toolbox::new(vault, agent))?;
    Ok(())
}

fn request(command: &str, call: &Call) -> anyhow::Result<(&'static str, Value)> {
    match command {
        "recall" => Ok(("recall", recall(call)?)),
        "read" => Ok(("read", read(call)?)),
        "remember" => Ok(("remember", remember(call)?)),
        "revise" => Ok(("revise", revise(call)?)),
        "retire" => Ok(("retire", retire(call)?)),
        "suggest" => Ok(("suggest", suggest(call)?)),
        "suggest-note" => Ok(("suggest_note", suggest_note(call)?)),
        other => bail!("unknown command {other}"),
    }
}

fn recall(call: &Call) -> anyhow::Result<Value> {
    let mut arguments = json!({ "query": call.words.join(" ") });
    if let Some(project) = &call.flags.project {
        arguments["project"] = json!(project);
    }
    if !call.flags.kinds.is_empty() {
        arguments["kinds"] = json!(call.flags.kinds);
    }
    if call.flags.include_superseded {
        arguments["include_superseded"] = json!(true);
    }
    if let Some(tokens) = call.flags.max_tokens {
        arguments["max_tokens"] = json!(tokens);
    }
    Ok(arguments)
}

fn read(call: &Call) -> anyhow::Result<Value> {
    let path = call.word("read needs the path of a note")?;
    let mut arguments = json!({ "path": path });
    if let Some(heading) = &call.flags.heading {
        arguments["heading"] = json!(heading);
    }
    if let Some(tokens) = call.flags.max_tokens {
        arguments["max_tokens"] = json!(tokens);
    }
    Ok(arguments)
}

fn remember(call: &Call) -> anyhow::Result<Value> {
    let kind = call
        .flags
        .kind
        .as_deref()
        .context("remember needs --kind")?;
    let title = call
        .flags
        .title
        .as_deref()
        .context("remember needs --title")?;
    let mut arguments = json!({
        "kind": kind,
        "title": title,
        "text": call.text()?,
    });
    if let Some(project) = &call.flags.project {
        arguments["project"] = json!(project);
    }
    if !call.flags.replaces.is_empty() {
        arguments["replaces"] = json!(call.flags.replaces);
    }
    if !call.flags.different_from.is_empty() {
        arguments["different_from"] = json!(call.flags.different_from);
    }
    if !call.flags.disagrees_with.is_empty() {
        arguments["disagrees_with"] = json!(call.flags.disagrees_with);
    }
    Ok(arguments)
}

fn revise(call: &Call) -> anyhow::Result<Value> {
    Ok(json!({
        "path": call.word("revise needs the path of a memory")?,
        "edits": call.edits()?,
    }))
}

fn retire(call: &Call) -> anyhow::Result<Value> {
    Ok(json!({ "path": call.word("retire needs the path of a memory")? }))
}

fn suggest(call: &Call) -> anyhow::Result<Value> {
    let mut arguments = json!({
        "path": call.word("suggest needs the path of a note")?,
        "edits": call.edits()?,
    });
    if let Some(reason) = &call.flags.reason {
        arguments["reason"] = json!(reason);
    }
    Ok(arguments)
}

fn suggest_note(call: &Call) -> anyhow::Result<Value> {
    let mut arguments = json!({
        "path": call.word("suggest-note needs the path of the new note")?,
        "text": call.text()?,
    });
    if let Some(reason) = &call.flags.reason {
        arguments["reason"] = json!(reason);
    }
    Ok(arguments)
}
