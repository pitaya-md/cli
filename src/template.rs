use std::{collections::BTreeMap, fs, path::Path, time::SystemTime};

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{
    manifest::{self, Template},
    plugin::File,
    report::Report,
    rules,
};

#[derive(Serialize)]
struct Bundle {
    format: i32,
    kind: String,
    files: Vec<BundleFile>,
}

#[derive(Serialize)]
struct BundleFile {
    path: String,
    content: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteFields {
    name: String,
    description: String,
    target_folder_pattern: String,
    file_name_pattern: String,
    ask_name: bool,
    custom_placeholders: BTreeMap<String, String>,
}

pub fn check(dir: &Path, item: &Template) -> Report {
    let mut report = Report::new();
    report.section("Manifest");
    let before = report.count(crate::report::Level::Fail);
    if item.id.is_empty() || !rules::is_valid_id(&item.id) {
        report.fail(
            "id must be a lowercase slug",
            "use letters, numbers, and hyphens",
        );
    }
    if item.name.trim().is_empty() {
        report.fail("name is missing", "add name to manifest.json");
    }
    if !item.version.is_empty() && !rules::is_plain_semver(&item.version) {
        report.fail("version must be MAJOR.MINOR.PATCH", "use a plain version");
    }
    if item.kind != "note" && item.kind != "database" {
        report.fail("kind must be note or database", "set kind in manifest.json");
    }
    if report.count(crate::report::Level::Fail) == before {
        report.pass(format!("{} ({})", item.name, item.kind));
    }
    report.section("Content");
    match pack_bytes(dir, item) {
        Err(error) => report.fail(
            error.to_string(),
            "fix the template files named in manifest.json",
        ),
        Ok(_) => report.pass("template packs into the share format"),
    }
    report
}

pub fn pack_bytes(dir: &Path, item: &Template) -> anyhow::Result<Vec<u8>> {
    let packed = build_bundle(dir, item)?;
    let mut content = manifest::pretty_json(&packed)?;
    content.push('\n');
    Ok(content.into_bytes())
}

pub fn release_assets(dir: &Path, item: &Template) -> anyhow::Result<Vec<File>> {
    let content = pack_bytes(dir, item)?;
    let manifest_bytes = fs::read(manifest::path(dir))?;
    Ok(vec![
        File {
            path: "manifest.json".to_owned(),
            source: None,
            content: Some(manifest_bytes),
        },
        File {
            path: "template.json".to_owned(),
            source: None,
            content: Some(content),
        },
    ])
}

pub fn vault_files(
    dir: &Path,
    item: &Template,
) -> anyhow::Result<(Map<String, Value>, String, String)> {
    if item.kind == "database" {
        anyhow::bail!(
            "database templates are shared as a bundle; add them from the Marketplace or a file"
        );
    }
    let Some(body_path) = rules::safe_relative_path(&item.body) else {
        anyhow::bail!("body is not a safe relative path");
    };
    let body = fs::read_to_string(dir.join(&body_path))
        .map_err(|_| anyhow::anyhow!("template body {body_path} was not found"))?;
    let now = rfc3339_now();
    let file_name = if item.file_name_pattern.is_empty() {
        "{{ note.title | slug }}".to_owned()
    } else {
        item.file_name_pattern.clone()
    };
    let mut entry = json!({
        "id": item.id,
        "name": item.name,
        "bodyPath": format!("{}.md", item.id),
        "targetFolderPattern": item.target_folder_pattern,
        "fileNamePattern": file_name,
        "createdAt": now,
        "updatedAt": now,
        "source": "vault",
    });
    if !item.description.is_empty() {
        entry["description"] = json!(item.description);
    }
    if let Some(ask_name) = item.ask_name {
        entry["askName"] = json!(ask_name);
    }
    if !item.custom_placeholders.is_empty() {
        entry["customPlaceholders"] = json!(item.custom_placeholders);
    }
    let object = entry.as_object().cloned().unwrap_or_default();
    Ok((object, format!("{}.md", item.id), body))
}

fn build_bundle(dir: &Path, item: &Template) -> anyhow::Result<Bundle> {
    if item.kind == "database" {
        let Some(path) = rules::safe_relative_path(&item.database) else {
            anyhow::bail!("database is not a safe relative path");
        };
        let content = fs::read(dir.join(&path))
            .map_err(|_| anyhow::anyhow!("database file {path} was not found"))?;
        if serde_json::from_slice::<Value>(&content).is_err() {
            anyhow::bail!("database file {path} is not valid JSON");
        }
        return Ok(Bundle {
            format: 1,
            kind: "database".to_owned(),
            files: vec![BundleFile {
                path: "database.json".to_owned(),
                content: String::from_utf8_lossy(&content).into_owned(),
            }],
        });
    }
    let Some(path) = rules::safe_relative_path(&item.body) else {
        anyhow::bail!("body is not a safe relative path");
    };
    let body = fs::read_to_string(dir.join(&path))
        .map_err(|_| anyhow::anyhow!("template body {path} was not found"))?;
    let ask = item.ask_name.unwrap_or(true);
    let file_name = if item.file_name_pattern.is_empty() {
        "{{ note.title | slug }}".to_owned()
    } else {
        item.file_name_pattern.clone()
    };
    let fields = NoteFields {
        name: item.name.clone(),
        description: item.description.clone(),
        target_folder_pattern: item.target_folder_pattern.clone(),
        file_name_pattern: file_name,
        ask_name: ask,
        custom_placeholders: item.custom_placeholders.clone(),
    };
    Ok(Bundle {
        format: 1,
        kind: "note".to_owned(),
        files: vec![
            BundleFile {
                path: "template.json".to_owned(),
                content: manifest::pretty_json(&fields)?,
            },
            BundleFile {
                path: "template.md".to_owned(),
                content: body,
            },
        ],
    })
}

fn rfc3339_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    // UTC timestamp without extra crates: YYYY-MM-DDTHH:MM:SSZ
    let days = seconds / 86_400;
    let tod = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u32, d as u32)
}
