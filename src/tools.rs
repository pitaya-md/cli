use std::{env, ffi::OsString, io};

use anyhow::bail;

use crate::{
    manifest::Kind,
    marketplace, pack, plugin,
    project::Project,
    publish::{self, Origin, Request, Versioned},
    report::Report,
    scaffold::{self, Options},
    template, theme, ux,
};

const COMMANDS: &[&str] = &[
    "create", "check", "pack", "dev", "publish", "status", "version",
];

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
        "publish" => publish_command(&args),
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
    ux::next(
        "pitaya publish",
        "release it and ask for a place in the Marketplace",
    );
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
    ux::next("pitaya publish", "make a release with these files");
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
    let status = marketplace::lookup(project.id()).map_err(|error| {
        ux::problem_with("Could not read the Marketplace", "check the network", error)
    })?;
    if as_json {
        println!("{}", serde_json::to_string(&status)?);
        return Ok(());
    }
    match &status.item {
        None => {
            ux::info(format!("{} is not listed yet", project.name()));
            ux::next("pitaya publish", "release it and ask for a listing");
        }
        Some(item) => {
            ux::success(format!(
                "{} {} is listed from {}, with {} downloads",
                item.name, item.version, item.repository, item.downloads
            ));
            if !item.available {
                ux::warn("Its release is gone or was changed, so nobody can install it");
            }
        }
    }
    if let Some(blocked) = &status.blocked {
        ux::warn(format!("Blocked: {}", blocked.reason));
    }
    Ok(())
}

fn publish_command(args: &[String]) -> anyhow::Result<()> {
    if wants_help(args) {
        println!("pitaya publish [patch|minor|major|<version>] [--dir <folder>] [--yes]");
        return Ok(());
    }
    let (mut dir, mut is_agreed, mut words) = (".".to_owned(), false, Vec::new());
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--dir" => dir = take(args, &mut index, "--dir")?,
            "--yes" => is_agreed = true,
            other if other.starts_with('-') => bail!("unknown option {other}, see pitaya --help"),
            other => words.push(other.to_owned()),
        }
        index += 1;
    }
    if words.len() > 1 {
        bail!("publish takes at most one version");
    }
    let project = Project::load(&dir)?;
    let origin = Origin::read(&project.dir)?;
    let listing = marketplace::lookup(project.id()).map_err(|error| {
        ux::problem_with("Could not read the Marketplace", "check the network", error)
    })?;
    if let Some(item) = &listing.item
        && !item.repository.eq_ignore_ascii_case(&origin.repository)
    {
        return Err(ux::problem(
            format!(
                "The id {} belongs to {} in the Marketplace, and this is {}",
                item.id, item.repository, origin.repository
            ),
            "choose another id in pitaya.json",
        ));
    }

    let version = match words.first() {
        Some(wish) => publish::next_version(project.version(), wish)?,
        None => project.version().to_owned(),
    };
    let blocked = listing
        .blocked
        .as_ref()
        .filter(|block| block.covers(&version));
    if let Some(blocked) = blocked {
        ux::warn(format!(
            "The Marketplace blocks {} {version}: {}",
            project.name(),
            blocked.reason
        ));
    }
    let is_released = origin.has_tag(&project.dir, &version)?;
    if is_released {
        let is_listed = listing
            .item
            .as_ref()
            .is_some_and(|item| item.version == version);
        if is_listed || !words.is_empty() {
            return Err(ux::problem(
                format!("Version {version} is already released"),
                "pass patch, minor, or major for the next one",
            ));
        }
    } else {
        release(&project, &origin, &version, is_agreed)?;
    }

    ux::info(ux::muted(
        "Waiting for the release. This can take a few minutes.",
    ));
    origin.wait_for_release(&version)?;
    ux::success(format!("Released {} {version}", project.name()));
    if blocked.is_some() {
        ux::info("It stays out of the Marketplace while the block is there.");
        return Ok(());
    }
    if listing.listed {
        ux::info("The Marketplace finds it by itself within the hour.");
        return Ok(());
    }
    match origin.ask_for_listing(project.id(), &version) {
        Request::Made(address) => {
            ux::success("Asked for a place in the Marketplace");
            ux::next(&address, "the answer comes here");
        }
        Request::Open(address) => {
            ux::info("The request is open. If you fixed something, edit it to have it looked at.");
            ux::next(&address, "");
        }
        Request::Form(address) => {
            ux::info("One step is left: open this page, and send the form.");
            ux::next(&address, "");
        }
    }
    Ok(())
}

/// Checks the project with its new version, asks, and pushes. Without a yes, nothing changes.
fn release(
    project: &Project,
    origin: &Origin,
    version: &str,
    is_agreed: bool,
) -> anyhow::Result<()> {
    let before = Versioned::write(project, version)?;
    let is_ready = is_ready(project, origin, version, is_agreed);
    if !matches!(is_ready, Ok(true)) {
        before.undo()?;
    }
    if !is_ready? {
        ux::info("Nothing was published.");
        return Err(ux::reported());
    }
    origin.push(&project.dir, version)
}

fn is_ready(
    project: &Project,
    origin: &Origin,
    version: &str,
    is_agreed: bool,
) -> anyhow::Result<bool> {
    let report = run_check(&Project::load(&project.dir)?, false)?;
    if !report.passed(true) {
        report.write(&mut io::stdout(), ux::paint_level)?;
        return Err(ux::problem(
            "The project does not pass the checks",
            "fix the lines above, commit, and publish again",
        ));
    }
    if is_agreed {
        return Ok(true);
    }
    if !ux::interactive() {
        return Err(ux::problem("publish asks before it pushes", "pass --yes"));
    }
    ux::info(format!(
        "This commits version {version} and pushes it with the tag v{version} to {}.",
        origin.repository
    ));
    let answer = ux::ask("Publish? (y/n)", "n")?;
    Ok(matches!(answer.to_lowercase().as_str(), "y" | "yes"))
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
