use std::{env, ffi::OsString, io};

use anyhow::bail;

use crate::{
    manifest::Kind,
    pack, plugin,
    project::Project,
    registry,
    report::Report,
    scaffold::{self, Options},
    template, theme, ux,
};

const COMMANDS: &[&str] = &["create", "check", "pack", "dev", "status", "version"];

pub fn is_command(name: &str) -> bool {
    COMMANDS.contains(&name)
}

pub fn run(command: &str, arguments: impl Iterator<Item = OsString>) -> anyhow::Result<()> {
    let args = collect(arguments)?;
    match command {
        "create" => create(&args),
        "check" => check(&args),
        "pack" => pack_command(&args),
        "dev" => dev(&args),
        "status" => status(&args),
        "version" => {
            println!("pitaya {}", env!("PITAYA_CLI_VERSION"));
            Ok(())
        }
        other => bail!("unknown command {other}, see pitaya --help"),
    }
}

fn create(args: &[String]) -> anyhow::Result<()> {
    if wants_help(args) {
        println!(
            "pitaya create [name] --plugin|--theme|--template [--id <id>] [--description <text>] [--author <name>] [--dir <folder>] [--no-install] [--no-git]"
        );
        return Ok(());
    }
    let mut opts = Options::default();
    let mut plugin = false;
    let mut theme = false;
    let mut template = false;
    let mut words = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--plugin" => plugin = true,
            "--theme" => theme = true,
            "--template" => template = true,
            "--id" => opts.id = take(args, &mut index, "--id")?,
            "--description" => opts.description = take(args, &mut index, "--description")?,
            "--author" => opts.author = take(args, &mut index, "--author")?,
            "--dir" => opts.directory = take(args, &mut index, "--dir")?,
            "--no-install" => opts.no_install = true,
            "--no-git" => opts.no_git = true,
            other if other.starts_with('-') => bail!("unknown option {other}, see pitaya --help"),
            other => words.push(other.to_owned()),
        }
        index += 1;
    }
    if words.len() > 1 {
        bail!("create takes at most one name");
    }
    if let Some(name) = words.first() {
        opts.name = name.clone();
    }
    let kinds = [plugin, theme, template]
        .into_iter()
        .filter(|flag| *flag)
        .count();
    if kinds > 1 {
        bail!("pass only one of --plugin, --theme, or --template");
    }
    opts.kind = if plugin {
        Kind::Plugin
    } else if theme {
        Kind::Theme
    } else if template {
        Kind::Template
    } else {
        Kind::Plugin
    };
    if kinds == 0 || opts.name.is_empty() {
        if !ux::interactive() {
            return Err(ux::problem(
                "create needs a kind and a name",
                "pass --plugin, --theme, or --template and a name",
            ));
        }
        if kinds == 0 {
            let kind = ux::ask("Kind (plugin, theme, template)", "plugin")?;
            opts.kind = Kind::parse(&kind).ok_or_else(|| {
                ux::problem(
                    "kind must be plugin, theme, or template",
                    "pass --plugin, --theme, or --template",
                )
            })?;
        }
        if opts.name.is_empty() {
            opts.name = ux::ask("Name", "")?;
        }
    }
    if opts.author.is_empty() {
        opts.author = ux::ask("Author", "Your Name").unwrap_or_else(|_| "Your Name".to_owned());
    }
    let dir = scaffold::create(opts.clone())?;
    ux::success(format!("Created {} in {}", opts.kind, dir.display()));
    ux::next(&format!("cd {}", dir.display()), "");
    ux::next("pitaya check", "run the Marketplace checks");
    ux::next("pitaya pack", "write the release assets");
    Ok(())
}

fn check(args: &[String]) -> anyhow::Result<()> {
    if wants_help(args) {
        println!("pitaya check [directory] [--strict] [--json] [--skip-build]");
        return Ok(());
    }
    let mut strict = false;
    let mut as_json = false;
    let mut skip_build = false;
    let dir = directory_and_flags(args, |flag| match flag {
        "--strict" => {
            strict = true;
            true
        }
        "--json" => {
            as_json = true;
            true
        }
        "--skip-build" => {
            skip_build = true;
            true
        }
        _ => false,
    })?;
    let project = Project::load(&dir)?;
    let result = run_check(&project, skip_build)?;
    if as_json {
        println!("{}", serde_json::to_string(&result)?);
        if !result.passed(strict) {
            return Err(ux::reported());
        }
        return Ok(());
    }
    result.write(&mut io::stdout(), ux::paint_level)?;
    println!();
    if !result.passed(strict) {
        ux::warn(format!(
            "{} errors, {} warnings",
            result.count(crate::report::Level::Fail),
            result.count(crate::report::Level::Warn)
        ));
        return Err(ux::reported());
    }
    ux::success(format!("{} passed", project.label()));
    Ok(())
}

fn pack_command(args: &[String]) -> anyhow::Result<()> {
    if wants_help(args) {
        println!("pitaya pack [directory]");
        return Ok(());
    }
    let dir = directory_and_flags(args, |_| false)?;
    let project = Project::load(&dir)?;
    if project.kind == Kind::Plugin {
        plugin::build(&project.dir)?;
    }
    let result = run_check(&project, true)?;
    if !result.passed(false) {
        result.write(&mut io::stdout(), ux::paint_level)?;
        return Err(ux::reported());
    }
    let built = pack::prepare(&project)?;
    ux::success(format!("Packed {}", built.output_dir.display()));
    for asset in &built.manifest.assets {
        ux::info(format!("  {}", asset.name));
    }
    ux::next(
        "publish the files in dist/pitaya-build/assets",
        "attach them to a GitHub release",
    );
    Ok(())
}

fn dev(args: &[String]) -> anyhow::Result<()> {
    if wants_help(args) {
        println!("pitaya dev [directory] [--vault <folder>] [--once] [--clean]");
        return Ok(());
    }
    let mut vault = None;
    let mut once = false;
    let mut clean = false;
    let mut words = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--vault" => vault = Some(take(args, &mut index, "--vault")?),
            "--once" => once = true,
            "--clean" => clean = true,
            other if other.starts_with('-') => bail!("unknown option {other}, see pitaya --help"),
            other => words.push(other.to_owned()),
        }
        index += 1;
    }
    if words.len() > 1 {
        bail!("dev takes at most one directory");
    }
    let dir = words.first().cloned().unwrap_or_else(|| ".".to_owned());
    let project = Project::load(&dir)?;
    let vault_path = crate::dev::resolve_vault(&project.dir, vault.as_deref())?;
    if clean {
        crate::dev::clean(&project, &vault_path)?;
        ux::success(format!("Removed the development copy of {}", project.id()));
        return Ok(());
    }
    let target = crate::dev::install(&project, &vault_path)?;
    ux::success(format!(
        "Installed {} into {}",
        project.id(),
        target.display()
    ));
    if once {
        return Ok(());
    }
    ux::info(ux::muted("Watching for changes. Press Ctrl+C to stop."));
    crate::dev::watch(&project, &vault_path, |path, error| {
        if let Some(error) = error {
            ux::warn(error.to_string());
            return;
        }
        ux::success(format!("Updated {}", path.display()));
    })
}

fn status(args: &[String]) -> anyhow::Result<()> {
    if wants_help(args) {
        println!("pitaya status [directory] [--json]");
        return Ok(());
    }
    let mut as_json = false;
    let dir = directory_and_flags(args, |flag| {
        if flag == "--json" {
            as_json = true;
            true
        } else {
            false
        }
    })?;
    let project = Project::load(&dir)?;
    if project.kind == Kind::Template {
        ux::info(
            "Templates are listed by the sync server of the vault, not by the plugin and theme registry.",
        );
        ux::next("pitaya pack", "write the shareable template bundle");
        return Ok(());
    }
    let status = registry::lookup(project.kind.as_str(), project.id()).map_err(|error| {
        ux::problem_with(
            "Could not read the Marketplace registry",
            "check the network and PITAYA_REGISTRY",
            error,
        )
    })?;
    if as_json {
        println!("{}", serde_json::to_string(&status)?);
        return Ok(());
    }
    if !status.listed {
        ux::info(format!("{} is not listed yet", project.name()));
        ux::next(
            "pitaya pack",
            "then publish a GitHub release and open a registry pull request",
        );
        return Ok(());
    }
    if let Some(entry) = &status.entry {
        ux::success(format!("{} is listed from {}", entry.name, entry.repo));
    }
    if status.verified {
        ux::info("Verified by maintainers");
    }
    if let Some(stats) = &status.stats {
        ux::info(format!(
            "{} votes, {} downloads, {} stars",
            stats.votes, stats.downloads, stats.stars
        ));
        if !stats.latest.is_empty() {
            ux::info(format!("Latest release {}", stats.latest));
        }
    }
    if let Some(blocked) = &status.blocked {
        ux::warn(format!("Blocked: {}", blocked.reason));
    }
    Ok(())
}

fn run_check(project: &Project, skip_build: bool) -> anyhow::Result<Report> {
    match project.kind {
        Kind::Theme => Ok(theme::check(&project.dir, project.theme())),
        Kind::Template => Ok(template::check(&project.dir, project.template())),
        Kind::Plugin => {
            if !skip_build {
                plugin::build(&project.dir)?;
            }
            Ok(plugin::check(&project.dir, project.plugin()))
        }
    }
}

fn directory_and_flags(
    args: &[String],
    mut flag: impl FnMut(&str) -> bool,
) -> anyhow::Result<String> {
    let mut words = Vec::new();
    for argument in args {
        if argument.starts_with('-') {
            if flag(argument) {
                continue;
            }
            bail!("unknown option {argument}, see pitaya --help");
        }
        words.push(argument.clone());
    }
    if words.len() > 1 {
        bail!("this command takes at most one directory");
    }
    Ok(words.first().cloned().unwrap_or_else(|| ".".to_owned()))
}

fn take(args: &[String], index: &mut usize, option: &str) -> anyhow::Result<String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("{option} needs a value"))
}

fn wants_help(args: &[String]) -> bool {
    args.iter()
        .any(|argument| argument == "-h" || argument == "--help")
}

fn collect(arguments: impl Iterator<Item = OsString>) -> anyhow::Result<Vec<String>> {
    arguments
        .map(|argument| {
            argument
                .into_string()
                .map_err(|_| anyhow::anyhow!("an argument is not text"))
        })
        .collect()
}
