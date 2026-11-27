// SPDX-License-Identifier: GPL-2.0-or-later
//! Authored start maps.
//! Port of `src/content/catalog/start-maps.ts`
//! (`parseAuthoredStarts`): the donor `MapDB_ResolveBsp`
//! selects the final BSP while retaining the authored
//! cinematic chain.

use serde_json::Value;

use crate::paths::normalize_resource_path;

/// Authored episode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoredEpisode {
    pub id: String,
    pub command: String,
    pub name: String,
    pub activity: String,
    pub needs_skill_select: bool,
}

/// Authored start map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoredStartMap {
    pub episode: String,
    pub bsp: String,
    pub path: String,
    pub title: String,
    pub start_items: String,
    pub singleplayer: bool,
    pub cooperative: bool,
    pub capture_the_flag: bool,
}

/// Authored episode and starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoredStartCatalog {
    pub episode: Option<AuthoredEpisode>,
    pub starts: Vec<AuthoredStartMap>,
}

fn record(value: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    value
        .as_object()
        .ok_or("Invalid mapdb.json object".to_string())
}

fn string(value: Option<&Value>) -> Result<String, String> {
    match value {
        None | Some(Value::Null) => Ok(String::new()),
        Some(value) => value
            .as_str()
            .map(str::to_string)
            .ok_or("Invalid mapdb.json string".to_string()),
    }
}

fn flag(value: Option<&Value>) -> Result<bool, String> {
    match value {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value.as_bool().ok_or("Invalid mapdb.json flag".to_string()),
    }
}

fn entries(value: Option<&Value>) -> Result<Vec<&Value>, String> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(value) => value
            .as_array()
            .map(|items| items.iter().collect())
            .ok_or("Invalid mapdb.json array".to_string()),
    }
}

/// Port of `parseAuthoredStarts`.
pub fn parse_authored_starts(bytes: &[u8], campaign: &str) -> Result<AuthoredStartCatalog, String> {
    let text = String::from_utf8_lossy(bytes);
    let value: Value = serde_json::from_str(&text).map_err(|_| "Invalid mapdb.json".to_string())?;
    let database = record(&value)?;
    let episode_id = if campaign == "ctf" {
        "baseq2"
    } else {
        campaign
    };
    let mut episode = None;
    for row in entries(database.get("episodes"))? {
        let row = record(row)?;
        if string(row.get("id"))? != episode_id {
            continue;
        }
        episode = Some(AuthoredEpisode {
            id: string(row.get("id"))?,
            command: string(row.get("command"))?,
            name: string(row.get("name"))?,
            activity: string(row.get("activity"))?,
            needs_skill_select: flag(row.get("needsSkillSelect"))?,
        });
        break;
    }
    let mut starts = Vec::new();
    for row in entries(database.get("maps"))? {
        let row = record(row)?;
        let wanted = if campaign == "ctf" {
            flag(row.get("ctf"))?
        } else {
            flag(row.get("sp"))?
        };
        if string(row.get("episode"))? != episode_id || !wanted {
            continue;
        }
        let bsp = string(row.get("bsp"))?;
        let last = bsp.split('+').next_back().unwrap_or("");
        let name = last.strip_prefix('*').unwrap_or(last);
        if name.is_empty()
            || name.contains(['+', '*', '$', ';'])
            || name.contains(char::is_whitespace)
        {
            return Err(format!("Invalid mapdb.json start BSP: {bsp}"));
        }
        starts.push(AuthoredStartMap {
            episode: episode_id.to_string(),
            path: normalize_resource_path(&format!("maps/{name}.bsp"))?,
            bsp,
            title: string(row.get("title"))?,
            start_items: string(row.get("start_items"))?,
            singleplayer: flag(row.get("sp"))?,
            cooperative: flag(row.get("coop"))?,
            capture_the_flag: flag(row.get("ctf"))?,
        });
    }
    Ok(AuthoredStartCatalog { episode, starts })
}
