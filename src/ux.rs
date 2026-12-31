use std::{
    env,
    error::Error,
    fmt, io,
    io::{BufRead, IsTerminal, Write},
};

use crate::report::Level;

#[derive(Debug)]
pub struct Problem {
    pub title: String,
    pub fix: String,
    pub source: Option<anyhow::Error>,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(source) = &self.source {
            write!(f, "{}: {source}", self.title)
        } else {
            f.write_str(&self.title)
        }
    }
}

impl Error for Problem {}

#[derive(Debug)]
pub struct Reported;

impl fmt::Display for Reported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("already reported")
    }
}

impl Error for Reported {}

pub fn problem(title: impl Into<String>, fix: impl Into<String>) -> anyhow::Error {
    Problem {
        title: title.into(),
        fix: fix.into(),
        source: None,
    }
    .into()
}

pub fn problem_with(
    title: impl Into<String>,
    fix: impl Into<String>,
    source: impl Into<anyhow::Error>,
) -> anyhow::Error {
    Problem {
        title: title.into(),
        fix: fix.into(),
        source: Some(source.into()),
    }
    .into()
}

pub fn reported() -> anyhow::Error {
    Reported.into()
}

pub fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && env::var_os("CI").is_none()
}

pub fn color_enabled() -> bool {
    if env::var_os("NO_COLOR").is_some() || env::var_os("PITAYA_NO_COLOR").is_some() {
        return false;
    }
    io::stdout().is_terminal()
}

pub fn print_error(error: &anyhow::Error) {
    if error.downcast_ref::<Reported>().is_some() {
        return;
    }
    if let Some(problem) = error.downcast_ref::<Problem>() {
        eprintln!("{}  {}", paint("31", "error"), problem.title);
        if let Some(source) = &problem.source {
            eprintln!("{}", muted(&format!("  {source}")));
        }
        if !problem.fix.is_empty() {
            eprintln!("  {}", problem.fix);
        }
        return;
    }
    eprintln!("{}  {error:#}", paint("31", "error"));
}

pub fn success(message: impl AsRef<str>) {
    println!("{}  {}", paint("32", "ok"), message.as_ref());
}

pub fn info(message: impl AsRef<str>) {
    println!("{}", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    println!("{}  {}", paint("33", "warn"), message.as_ref());
}

pub fn next(command: &str, hint: &str) {
    let mut line = format!("  {}", paint("33", command));
    if !hint.is_empty() {
        line.push_str("  ");
        line.push_str(&muted(hint));
    }
    println!("{line}");
}

pub fn muted(text: &str) -> String {
    paint("90", text)
}

pub fn paint_level(level: Level, mark: &str) -> String {
    match level {
        Level::Pass => paint("32", mark),
        Level::Warn => paint("33", mark),
        Level::Fail => paint("31", mark),
        Level::Info => paint("90", mark),
    }
}

pub fn ask(label: &str, fallback: &str) -> anyhow::Result<String> {
    if !interactive() {
        if !fallback.is_empty() {
            return Ok(fallback.to_owned());
        }
        return Err(problem(format!("{label} is required"), "pass it as a flag"));
    }
    let prompt = if fallback.is_empty() {
        format!("{label}: ")
    } else {
        format!("{label} [{fallback}]: ")
    };
    print!("{prompt}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let value = line.trim();
    if value.is_empty() {
        return Ok(fallback.to_owned());
    }
    Ok(value.to_owned())
}

fn paint(code: &str, text: &str) -> String {
    if !color_enabled() {
        return text.to_owned();
    }
    format!("\u{1b}[{code}m{text}\u{1b}[0m")
}
