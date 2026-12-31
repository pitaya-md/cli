use std::path::{Path, PathBuf};

use crate::{
    manifest::{self, Kind, Plugin, Template, Theme},
    ux,
};

pub struct Project {
    pub dir: PathBuf,
    pub kind: Kind,
    pub plugin: Option<Plugin>,
    pub theme: Option<Theme>,
    pub template: Option<Template>,
}

impl Project {
    pub fn load(dir: impl AsRef<Path>) -> anyhow::Result<Self> {
        let abs = std::path::absolute(dir.as_ref())?;
        let kind = match manifest::detect_kind(&abs) {
            Ok(kind) => kind,
            Err(error) if manifest::missing(&error) => {
                return Err(ux::problem(
                    format!("No Pitaya plugin, theme, or template in {}", abs.display()),
                    "run this inside a project, pass its path, or start one with pitaya create",
                ));
            }
            Err(error) => {
                return Err(ux::problem_with(
                    "Could not read manifest.json",
                    "fix the JSON syntax",
                    error,
                ));
            }
        };
        let mut project = Self {
            dir: abs.clone(),
            kind,
            plugin: None,
            theme: None,
            template: None,
        };
        let loaded = match kind {
            Kind::Theme => manifest::read_theme(&abs).map(|theme| project.theme = Some(theme)),
            Kind::Template => {
                manifest::read_template(&abs).map(|template| project.template = Some(template))
            }
            Kind::Plugin => manifest::read_plugin(&abs).map(|plugin| project.plugin = Some(plugin)),
        };
        if let Err(error) = loaded {
            return Err(ux::problem_with(
                "Could not read manifest.json",
                "run pitaya check",
                error,
            ));
        }
        Ok(project)
    }

    pub fn id(&self) -> &str {
        match self.kind {
            Kind::Theme => self
                .theme
                .as_ref()
                .map(|theme| theme.id.as_str())
                .unwrap_or(""),
            Kind::Template => self
                .template
                .as_ref()
                .map(|template| template.id.as_str())
                .unwrap_or(""),
            Kind::Plugin => self
                .plugin
                .as_ref()
                .map(|plugin| plugin.id.as_str())
                .unwrap_or(""),
        }
    }

    pub fn name(&self) -> &str {
        match self.kind {
            Kind::Theme => {
                let theme = self.theme.as_ref();
                match theme {
                    Some(theme) if !theme.display_name.is_empty() => theme.display_name.as_str(),
                    Some(theme) => theme.name.as_str(),
                    None => "",
                }
            }
            Kind::Template => self
                .template
                .as_ref()
                .map(|template| template.name.as_str())
                .unwrap_or(""),
            Kind::Plugin => self
                .plugin
                .as_ref()
                .map(|plugin| plugin.name.as_str())
                .unwrap_or(""),
        }
    }

    pub fn version(&self) -> &str {
        match self.kind {
            Kind::Theme => self
                .theme
                .as_ref()
                .map(|theme| theme.version.as_str())
                .unwrap_or(""),
            Kind::Template => self
                .template
                .as_ref()
                .map(|template| template.version.as_str())
                .unwrap_or(""),
            Kind::Plugin => self
                .plugin
                .as_ref()
                .map(|plugin| plugin.version.as_str())
                .unwrap_or(""),
        }
    }

    pub fn label(&self) -> String {
        format!("{} {}", self.kind, self.id())
    }

    pub fn plugin(&self) -> &Plugin {
        self.plugin.as_ref().expect("plugin project")
    }

    pub fn theme(&self) -> &Theme {
        self.theme.as_ref().expect("theme project")
    }

    pub fn template(&self) -> &Template {
        self.template.as_ref().expect("template project")
    }
}
