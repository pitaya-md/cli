//! The Pitaya command. Memory commands open the vault, call the engine, print the answer and end.
//! `pitaya mcp` stays open for an agent that speaks the Model Context Protocol.
//! Plugin, theme, and template commands live in the same binary and do not open the engine.

mod args;
mod cloud;
mod config;
mod dev;
mod manifest;
mod marketplace;
mod memory;
mod pack;
mod plugin;
mod project;
mod publish;
mod report;
mod rules;
mod scaffold;
mod template;
mod theme;
mod tools;
mod ux;
mod vault;

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if tools_error(&error) {
                ux::print_error(&error);
            } else {
                eprintln!("{error:#}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let mut arguments = env::args_os().skip(1);
    let Some(first) = arguments.next() else {
        anyhow::bail!("{}", args::HELP);
    };
    match first.to_str() {
        Some("-h" | "--help") => {
            println!("{}", args::HELP);
            Ok(())
        }
        Some("-V" | "--version") => {
            println!("pitaya {}", env!("PITAYA_CLI_VERSION"));
            Ok(())
        }
        Some("mcp") => memory::mcp(arguments),
        Some(command) if memory::is_command(command) => memory::run(command, arguments),
        Some(command) if tools::is_command(command) => tools::run(command, arguments),
        Some(other) => anyhow::bail!("unknown command {other}, see pitaya --help"),
        None => anyhow::bail!("the command is not text, see pitaya --help"),
    }
}

fn tools_error(error: &anyhow::Error) -> bool {
    error.downcast_ref::<ux::Problem>().is_some() || error.downcast_ref::<ux::Reported>().is_some()
}
