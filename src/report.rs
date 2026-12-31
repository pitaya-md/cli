use std::io::{self, Write};

use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Pass,
    Warn,
    Fail,
    #[allow(dead_code)]
    Info,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub level: Level,
    pub section: String,
    pub message: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fix: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    #[serde(skip)]
    section: String,
    pub items: Vec<Item>,
}

impl Report {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn section(&mut self, name: &str) {
        self.section = name.to_owned();
    }

    pub fn pass(&mut self, message: impl Into<String>) {
        self.add(Level::Pass, message.into(), String::new());
    }

    pub fn warn(&mut self, message: impl Into<String>, fix: impl Into<String>) {
        self.add(Level::Warn, message.into(), fix.into());
    }

    pub fn fail(&mut self, message: impl Into<String>, fix: impl Into<String>) {
        self.add(Level::Fail, message.into(), fix.into());
    }

    pub fn count(&self, level: Level) -> usize {
        self.items.iter().filter(|item| item.level == level).count()
    }

    pub fn passed(&self, strict: bool) -> bool {
        if self.count(Level::Fail) > 0 {
            return false;
        }
        !strict || self.count(Level::Warn) == 0
    }

    pub fn write(
        &self,
        writer: &mut impl Write,
        paint: fn(Level, &str) -> String,
    ) -> io::Result<()> {
        let mut section = "";
        for item in &self.items {
            if item.section != section {
                section = &item.section;
                writeln!(writer, "\n{section}")?;
            }
            let mark = match item.level {
                Level::Pass => "ok",
                Level::Warn => "warn",
                Level::Fail => "fail",
                Level::Info => "info",
            };
            writeln!(writer, "  {}  {}", paint(item.level, mark), item.message)?;
            if !item.fix.is_empty() && item.level != Level::Pass {
                writeln!(writer, "      {}", item.fix)?;
            }
        }
        Ok(())
    }

    fn add(&mut self, level: Level, message: String, fix: String) {
        self.items.push(Item {
            level,
            section: self.section.clone(),
            message,
            fix,
        });
    }
}
