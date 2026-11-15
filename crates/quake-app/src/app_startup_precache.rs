// NEEDS-LIB-REGISTRATION: pub mod app_startup_precache; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application precache live layer.
//! Port of `src/app/bootstrap/precache.ts`: `characterResourceRequests`,
//! `nativeQ2MonsterResources`, and `applicationResourceRequests`
//! filtering/deduplication. Catalog loaders stay host-bound; this
//! module owns the request shapes, Q1 player-path selection,
//! model/sound regex keeps, Q2 transient appending, and the final
//! media-extension dedup.

use std::collections::{HashMap, HashSet};

/// `ResourceRequest` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRequest {
    pub content: String,
    pub path: String,
}

impl ResourceRequest {
    pub fn key(&self) -> String {
        format!("{}\0{}", self.content, self.path)
    }
}

/// Q1 player-like prefixes kept from the precache world walk.
pub const Q1_PLAYER_PREFIX: &str = "player/";

/// Q1 misc sounds kept from the precache world walk.
pub const Q1_MISC_SOUNDS: [&str; 7] = [
    "misc/h2ohit1.wav",
    "misc/outwater.wav",
    "misc/r_tele1.wav",
    "misc/r_tele2.wav",
    "misc/r_tele3.wav",
    "misc/r_tele4.wav",
    "misc/r_tele5.wav",
];

/// Keep a Q1 precache sound path.
pub fn keep_q1_precache_sound(path: &str) -> bool {
    path.starts_with(Q1_PLAYER_PREFIX) || Q1_MISC_SOUNDS.contains(&path)
}

/// Keep a Q1 precache model path.
pub fn keep_q1_precache_model(path: &str) -> bool {
    let stems = [
        "player", "eyes", "h_player", "gib1", "gib2", "gib3", "s_bubble",
    ];
    let Some(stripped) = path.strip_prefix("progs/") else {
        return false;
    };
    let Some((stem, ext)) = stripped.rsplit_once('.') else {
        return false;
    };
    (ext == "mdl" || ext == "spr") && stems.contains(&stem)
}

/// `characterResourceRequests` for the Q1 branch only (Q2/Q3 catalog
/// tables stay with their owners; the shape is shared).
pub fn character_resource_requests_q1(
    sounds: &[String],
    models: &[String],
    character: &str,
) -> Vec<ResourceRequest> {
    let mut paths: Vec<String> = Vec::new();
    for sound in sounds {
        if keep_q1_precache_sound(sound) {
            paths.push(format!("sound/{sound}"));
        }
    }
    for model in models {
        if keep_q1_precache_model(model) {
            paths.push(model.clone());
        }
    }
    paths
        .into_iter()
        .map(|path| ResourceRequest {
            content: character.to_string(),
            path,
        })
        .collect()
}

/// Reinforcements added for rerelease medic classnames.
pub fn rerelease_medic_classnames(entities: &[(String, Vec<String>)]) -> Vec<String> {
    let mut out = Vec::new();
    for (classname, spawn) in entities {
        if classname == "monster_medic" || classname == "monster_medic_commander" {
            for value in spawn {
                out.push(value.clone());
            }
        }
    }
    out
}

/// `nativeQ2MonsterResources`: classnames plus creature resources.
pub fn native_q2_monster_classnames(entities: &[String], edition_rerelease: bool) -> Vec<String> {
    let mut set: HashSet<String> = entities.iter().cloned().collect();
    if edition_rerelease {
        for entity in entities {
            if entity == "monster_medic" || entity == "monster_medic_commander" {
                set.insert("monster_medic_commander".to_string());
            }
        }
    }
    set.into_iter().collect()
}

/// `applicationResourceRequests` tail: media-extension filter + dedup.
pub fn dedupe_precache_requests(requests: Vec<ResourceRequest>) -> Vec<ResourceRequest> {
    let mut map: HashMap<String, ResourceRequest> = HashMap::new();
    for request in requests {
        let path = request.path.to_ascii_lowercase();
        if !(path.ends_with(".mdl")
            || path.ends_with(".md2")
            || path.ends_with(".md3")
            || path.ends_with(".spr")
            || path.ends_with(".sp2")
            || path.ends_with(".wav")
            || path.ends_with(".ogg"))
        {
            continue;
        }
        map.entry(request.key()).or_insert(request);
    }
    map.into_values().collect()
}

/// Append model/sound paths with the Q1/Q2 normalization used in TS.
pub fn append_normalized(
    requests: &mut Vec<ResourceRequest>,
    content: &str,
    models: &[String],
    sounds: &[String],
) {
    for model in models
        .iter()
        .filter(|path| !path.is_empty() && !path.starts_with('*'))
    {
        requests.push(ResourceRequest {
            content: content.to_string(),
            path: model.clone(),
        });
    }
    for sound in sounds.iter().filter(|path| !path.is_empty()) {
        let path = if sound.starts_with("sound/") || sound.starts_with('*') {
            sound.clone()
        } else {
            format!("sound/{sound}")
        };
        requests.push(ResourceRequest {
            content: content.to_string(),
            path,
        });
    }
}

/// Q2 skin-split prefix for dynamic player sounds.
pub fn q2_player_skin_prefix(skin: &str) -> String {
    skin.split('/')
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or("male")
        .to_string()
}

/// Progress message for request index.
pub fn precache_progress(index: usize, total: usize) -> String {
    format!("Preparing resources {}/{}...", index + 1, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_sound_keep_list() {
        assert!(keep_q1_precache_sound("player/plyrjmp.wav"));
        assert!(keep_q1_precache_sound("misc/r_tele2.wav"));
        assert!(!keep_q1_precache_sound("misc/other.wav"));
    }

    #[test]
    fn q1_model_keep_list() {
        assert!(keep_q1_precache_model("progs/player.mdl"));
        assert!(keep_q1_precache_model("progs/s_bubble.spr"));
        assert!(!keep_q1_precache_model("progs/monster.mdl"));
        assert!(!keep_q1_precache_model("progs/player.txt"));
    }

    #[test]
    fn dedupe_keeps_only_media_and_dedups() {
        let requests = vec![
            ResourceRequest {
                content: "c1".to_string(),
                path: "progs/a.mdl".to_string(),
            },
            ResourceRequest {
                content: "c1".to_string(),
                path: "progs/a.mdl".to_string(),
            },
            ResourceRequest {
                content: "c1".to_string(),
                path: "scripts/a.txt".to_string(),
            },
        ];
        let out = dedupe_precache_requests(requests);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, "progs/a.mdl");
    }

    #[test]
    fn progress_and_skin_prefix() {
        assert_eq!(precache_progress(0, 10), "Preparing resources 1/10...");
        assert_eq!(q2_player_skin_prefix("female/skin.q2.png"), "female");
        assert_eq!(q2_player_skin_prefix(""), "male");
        assert_eq!(q2_player_skin_prefix("/skin"), "male");
    }

    #[test]
    fn append_normalizes_sound_prefix() {
        let mut requests = Vec::new();
        append_normalized(
            &mut requests,
            "c1",
            &["".to_string(), "progs/a.mdl".to_string(), "*dyn".to_string()],
            &[
                "".to_string(),
                "foo.wav".to_string(),
                "sound/bar.wav".to_string(),
                "*dyn".to_string(),
            ],
        );
        assert_eq!(requests.len(), 4);
        assert!(requests.iter().any(|r| r.path == "sound/foo.wav"));
        assert!(requests.iter().any(|r| r.path == "sound/bar.wav"));
        assert!(requests.iter().any(|r| r.path == "*dyn"));
    }
}
