use std::sync::OnceLock;

use regex::Regex;
use url::Url;

pub const PLUGIN_PERMISSIONS: &[&str] = &[
    "vault:read",
    "vault:write",
    "vault:delete",
    "vault:watch",
    "editor:read",
    "editor:write",
    "workspace:tabs",
    "theme:read",
    "bookmarks:read",
    "bookmarks:write",
    "data",
    "notifications",
    "plugins:read",
    "workers",
];

pub const RUNTIME_EXTERNALS: &[&str] = &["@pitaya.md/api", "@codemirror/state", "@codemirror/view"];

pub const MAX_SCREENSHOTS: usize = 6;

const SCREENSHOT_EXTS: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".gif"];

pub fn is_valid_id(id: &str) -> bool {
    id_pattern().is_match(id)
}

pub fn is_plain_semver(version: &str) -> bool {
    semver_pattern().is_match(version)
}

pub fn is_plugin_permission(permission: &str) -> bool {
    PLUGIN_PERMISSIONS.contains(&permission)
}

pub fn is_runtime_external(module: &str) -> bool {
    RUNTIME_EXTERNALS.contains(&module)
}

pub fn is_https_url(value: &str) -> bool {
    Url::parse(value.trim())
        .ok()
        .is_some_and(|parsed| parsed.scheme() == "https" && parsed.host_str().is_some())
}

pub fn safe_relative_path(path: &str) -> Option<String> {
    let normalized = path.trim().replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return None;
    }
    if normalized.len() >= 2 && normalized.as_bytes()[1] == b':' {
        return None;
    }
    let mut segments = Vec::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return None;
        }
        segments.push(segment);
    }
    if segments.is_empty() {
        return None;
    }
    Some(segments.join("/"))
}

pub fn normalize_id(name: &str) -> String {
    let lowered = name.trim().to_lowercase();
    let replaced = non_id_characters().replace_all(&lowered, "-");
    let collapsed = repeated_hyphens().replace_all(&replaced, "-");
    collapsed.trim_matches('-').to_owned()
}

pub fn screenshot_problems(screenshots: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    if screenshots.len() > MAX_SCREENSHOTS {
        problems.push(format!(
            "screenshots has {} images; the Marketplace shows at most {MAX_SCREENSHOTS}",
            screenshots.len()
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for screenshot in screenshots {
        let value = screenshot.trim();
        if !is_https_url(value) {
            problems.push(format!("screenshot {screenshot:?} is not an https URL"));
        } else if !has_screenshot_extension(value) {
            problems.push(format!(
                "screenshot {screenshot:?} must end in {}",
                SCREENSHOT_EXTS.join(", ")
            ));
        } else if seen.contains(value) {
            problems.push(format!("screenshot {screenshot:?} is listed twice"));
        }
        seen.insert(value.to_owned());
    }
    problems
}

fn has_screenshot_extension(value: &str) -> bool {
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    let path = parsed.path().to_lowercase();
    SCREENSHOT_EXTS
        .iter()
        .any(|extension| path.ends_with(extension))
}

fn id_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$").expect("id pattern"))
}

pub fn is_github_user(value: &str) -> bool {
    let is_allowed = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
    value.len() <= 39 && value.chars().all(is_allowed) && !value.starts_with('-')
}

fn semver_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$").expect("semver pattern")
    })
}

fn non_id_characters() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"[^a-z0-9-]+").expect("id characters"))
}

fn repeated_hyphens() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"-{2,}").expect("hyphens"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_relative_path_accepts_bundle_paths_and_rejects_escapes() {
        assert_eq!(
            safe_relative_path("dist/index.js").as_deref(),
            Some("dist/index.js")
        );
        for bad in ["", "/abs", "../x", "a/../../b", r"C:\theme.css"] {
            assert!(safe_relative_path(bad).is_none(), "accepted {bad:?}");
        }
    }

    #[test]
    fn normalize_id_turns_a_name_into_a_slug() {
        assert_eq!(normalize_id("Hello Pitaya"), "hello-pitaya");
    }
}
