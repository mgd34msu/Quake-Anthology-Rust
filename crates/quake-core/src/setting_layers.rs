// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings layer pure kernels.
//! Pure core of `src/settings/layers.ts`: `effectiveSet`,
//! `sameValue`, `seedHigh`, `detectHandEdits`, `absorbChanges`.
//! `LayerStore`/`GameLayers` persistence lives in `settings_store`.

use crate::setting_declarations::LayerFormat;
use crate::setting_spellings::spelling_in;
use std::collections::HashMap;

/// A layer bind: key plus optional command (`None` = unbind).
#[derive(Clone, Debug, PartialEq)]
pub struct LayerBind {
    pub key: String,
    pub command: Option<String>,
}

/// High level: canonical settings plus binds.
#[derive(Clone, Default, Debug)]
pub struct HighLevel {
    pub settings: HashMap<String, String>,
    pub binds: HashMap<String, LayerBind>,
}

/// Game overrides: binds plus cvars.
#[derive(Clone, Default, Debug)]
pub struct GameOverrides {
    pub binds: HashMap<String, LayerBind>,
    pub cvars: HashMap<String, String>,
}

/// Effective set for one game.
#[derive(Clone, Debug, Default)]
pub struct EffectiveSet {
    pub binds: Vec<LayerBind>,
    pub unbound: Vec<LayerBind>,
    pub cvars: HashMap<String, String>,
}

/// `emptyHigh` in `settings/layers.ts`.
pub fn empty_high() -> HighLevel {
    HighLevel::default()
}

/// `emptyOverrides` in `settings/layers.ts`.
pub fn empty_overrides() -> GameOverrides {
    GameOverrides::default()
}

/// `effectiveSet`: high mapped through spellings, then overrides win.
pub fn effective_set(
    format: LayerFormat,
    high: &HighLevel,
    overrides: &GameOverrides,
) -> EffectiveSet {
    let mut binds: HashMap<String, LayerBind> = HashMap::new();
    for (key, bind) in &high.binds {
        binds.insert(key.clone(), bind.clone());
    }
    for (key, bind) in &overrides.binds {
        binds.insert(key.clone(), bind.clone());
    }
    let mut cvars: HashMap<String, String> = HashMap::new();
    for (name, value) in &high.settings {
        if spelling_in(format, name).is_some() {
            cvars.insert(name.clone(), value.clone());
        }
    }
    for (name, value) in &overrides.cvars {
        if spelling_in(format, name).is_some() {
            cvars.insert(name.clone(), value.clone());
        }
    }
    let mut bound = Vec::new();
    let mut unbound = Vec::new();
    for bind in binds.values() {
        if bind.command.is_some() {
            bound.push(bind.clone());
        } else {
            unbound.push(bind.clone());
        }
    }
    EffectiveSet {
        binds: bound,
        unbound,
        cvars,
    }
}

/// `sameValue`: string equal, or numerically within relative 1e-6.
pub fn same_value(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let x = crate::setting_declarations::finite_number(a);
    let y = crate::setting_declarations::finite_number(b);
    match (x, y) {
        (Some(x), Some(y)) => {
            (x - y).abs() <= 1e-6 * x.abs().max(y.abs()).max(1.0)
        }
        _ => false,
    }
}

/// `seedHigh`: non-default binds plus spelled cvars become the high level.
pub fn seed_high(
    format: LayerFormat,
    file_binds: &HashMap<String, LayerBind>,
    file_cvars: &HashMap<String, String>,
    default_binds: &HashMap<String, LayerBind>,
) -> HighLevel {
    let mut high = HighLevel::default();
    for (key, bind) in file_binds {
        if bind.command.is_none() {
            continue;
        }
        let is_default = default_binds
            .get(key)
            .map(|d| d.command == bind.command)
            .unwrap_or(false);
        if !is_default {
            high.binds.insert(key.clone(), bind.clone());
        }
    }
    for (name, value) in file_cvars {
        if spelling_in(format, name).is_some() {
            high.settings.insert(name.clone(), value.clone());
        }
    }
    high
}

/// Layer persistence version (`LAYER_VERSION`).
pub const LAYER_VERSION: i32 = 2;

/// V1 setting vocabulary migration (`V1_SETTINGS`): v1 key to canonical.
pub fn v1_setting(v1_key: &str) -> Option<&'static str> {
    match v1_key {
        "sensitivity" => Some("sensitivity"),
        "volume" => Some("volume"),
        "musicVolume" => Some("bgmvolume"),
        "gamma" => Some("r_gamma"),
        "fullscreen" => Some("r_fullscreen"),
        "width" => Some("r_customwidth"),
        "height" => Some("r_customheight"),
        "fov" => Some("fov"),
        _ => None,
    }
}

fn fold(key: &str) -> String {
    key.to_lowercase()
}

/// `detectHandEdits`: fold file/record differences into `overrides`.
/// Returns whether anything changed.
pub fn detect_hand_edits(
    format: LayerFormat,
    file_binds: &HashMap<String, LayerBind>,
    file_cvars: &HashMap<String, String>,
    record_binds: &HashMap<String, String>,
    record_cvars: &HashMap<String, String>,
    high: &HighLevel,
    overrides: &mut GameOverrides,
) -> bool {
    let mut changed = false;
    let base = effective_set(format, high, &GameOverrides::default());
    let base_binds: HashMap<String, LayerBind> = base
        .binds
        .iter()
        .map(|b| (fold(&b.key), b.clone()))
        .collect();
    let mut keys: Vec<String> = file_binds.keys().cloned().collect();
    for key in record_binds.keys() {
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    for key in &keys {
        let now = file_binds.get(key).and_then(|b| b.command.clone());
        if now == record_binds.get(key).cloned() {
            continue;
        }
        let below = base_binds.get(&fold(key)).and_then(|b| b.command.clone());
        if now == below {
            if overrides.binds.remove(key).is_some() {
                changed = true;
            }
        } else {
            let key_name = file_binds.get(key).map(|b| b.key.clone()).unwrap_or_else(|| key.clone());
            overrides.binds.insert(
                key.clone(),
                LayerBind { key: key_name, command: now },
            );
            changed = true;
        }
    }
    for (name, value) in file_cvars {
        if spelling_in(format, name).is_none() {
            continue;
        }
        if let Some(written) = record_cvars.get(name) {
            if same_value(written, value) {
                continue;
            }
        }
        let below = base.cvars.get(name);
        if below.map(|v| same_value(v, value)).unwrap_or(false) {
            if overrides.cvars.remove(name).is_some() {
                changed = true;
            }
        } else {
            overrides.cvars.insert(name.clone(), value.clone());
            changed = true;
        }
    }
    changed
}

/// Touched flags from `absorbChanges`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touched {
    pub high: bool,
    pub overrides: bool,
}

/// `absorbChanges`: session changes into the layers. Local forms become
/// overrides; everything else lands in the high level.
#[allow(clippy::too_many_arguments)]
pub fn absorb_changes(
    format: LayerFormat,
    loaded: &EffectiveSet,
    current_binds: &[(String, String)],
    current_cvars: &HashMap<String, String>,
    default_binds: &HashMap<String, LayerBind>,
    reset_value: &dyn Fn(&str) -> Option<String>,
    local_binds: &[String],
    local_cvars: &[String],
    high: &mut HighLevel,
    overrides: &mut GameOverrides,
) -> Touched {
    let mut touched = Touched::default();
    let mut spelled: HashMap<String, String> = default_binds
        .iter()
        .map(|(key, bind)| (key.clone(), bind.key.clone()))
        .collect();
    let mut start_binds: HashMap<String, String> = HashMap::new();
    for (key, bind) in default_binds {
        if let Some(command) = &bind.command {
            start_binds.insert(key.clone(), command.clone());
        }
    }
    for bind in &loaded.unbound {
        start_binds.remove(&fold(&bind.key));
        spelled.insert(fold(&bind.key), bind.key.clone());
    }
    for bind in &loaded.binds {
        if let Some(command) = &bind.command {
            start_binds.insert(fold(&bind.key), command.clone());
        }
        spelled.insert(fold(&bind.key), bind.key.clone());
    }
    let mut now_binds: HashMap<String, (String, String)> = HashMap::new();
    for (key, command) in current_binds {
        now_binds.insert(fold(key), (key.clone(), command.clone()));
    }
    let mut keys: Vec<String> = start_binds.keys().cloned().collect();
    for key in now_binds.keys() {
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    for key in &keys {
        let before = start_binds.get(key);
        let after = now_binds.get(key);
        if before == after.map(|a| &a.1) {
            continue;
        }
        let bind = match after {
            Some((after_key, after_command)) => LayerBind {
                key: after_key.clone(),
                command: Some(after_command.clone()),
            },
            None => LayerBind {
                key: spelled.get(key).cloned().unwrap_or_else(|| key.clone()),
                command: None,
            },
        };
        if local_binds.contains(key) {
            overrides.binds.insert(key.clone(), bind);
            touched.overrides = true;
        } else {
            high.binds.insert(key.clone(), bind);
            touched.high = true;
            if overrides.binds.remove(key).is_some() {
                touched.overrides = true;
            }
        }
    }
    for (name, value) in current_cvars {
        if spelling_in(format, name).is_none() {
            continue;
        }
        let before = loaded.cvars.get(name).cloned().or_else(|| reset_value(name));
        if before.map(|v| same_value(&v, value)).unwrap_or(false) {
            continue;
        }
        if local_cvars.contains(name) {
            overrides.cvars.insert(name.clone(), value.clone());
            touched.overrides = true;
            continue;
        }
        high.settings.insert(name.clone(), value.clone());
        touched.high = true;
        if overrides.cvars.remove(name).is_some() {
            touched.overrides = true;
        }
    }
    touched
}

#[cfg(test)]
mod setting_layers_tests {
    use super::*;

    #[test]
    fn effective_split() {
        let mut high = HighLevel::default();
        high.settings.insert("volume".to_string(), "0.7".to_string());
        high.settings.insert("unknown_cvar".to_string(), "1".to_string());
        high.binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("impulse 3".to_string()) },
        );
        let overrides = GameOverrides::default();
        let set = effective_set(LayerFormat::Quake3, &high, &overrides);
        assert_eq!(set.binds.len(), 1);
        assert!(set.unbound.is_empty());
        assert_eq!(set.cvars.get("volume").map(|v| v.as_str()), Some("0.7"));
        assert!(!set.cvars.contains_key("unknown_cvar"));
        // Unbind in overrides cancels the high bind.
        let mut overrides = GameOverrides::default();
        overrides.binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: None },
        );
        let set = effective_set(LayerFormat::Quake3, &high, &overrides);
        assert!(set.binds.is_empty());
        assert_eq!(set.unbound.len(), 1);
    }

    #[test]
    fn value_equality() {
        assert!(same_value("0.7", "0.7"));
        assert!(same_value("1.0", "1.0000001"));
        assert!(!same_value("1.0", "2.0"));
        assert!(!same_value("abc", "def"));
        assert!(same_value("abc", "abc"));
    }

    #[test]
    fn seeding_skips_defaults() {
        let mut file_binds = HashMap::new();
        file_binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("use Rocket Launcher".to_string()) },
        );
        file_binds.insert(
            "8".to_string(),
            LayerBind { key: "8".to_string(), command: Some("impulse 1".to_string()) },
        );
        let mut defaults = HashMap::new();
        defaults.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("use Rocket Launcher".to_string()) },
        );
        let mut file_cvars = HashMap::new();
        file_cvars.insert("volume".to_string(), "0.5".to_string());
        let high = seed_high(LayerFormat::Quake3, &file_binds, &file_cvars, &defaults);
        assert!(!high.binds.contains_key("7"));
        assert!(high.binds.contains_key("8"));
        assert_eq!(high.settings.get("volume").map(|v| v.as_str()), Some("0.5"));
    }

    #[test]
    fn hand_edits_fold() {
        assert_eq!(LAYER_VERSION, 2);
        assert_eq!(v1_setting("musicVolume"), Some("bgmvolume"));
        assert_eq!(v1_setting("nope"), None);
        let high = HighLevel::default();
        let mut file_binds = HashMap::new();
        file_binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("impulse 9".to_string()) },
        );
        let mut record_binds = HashMap::new();
        record_binds.insert("7".to_string(), "impulse 3".to_string());
        let mut overrides = GameOverrides::default();
        let changed = detect_hand_edits(
            LayerFormat::Quake3,
            &file_binds,
            &HashMap::new(),
            &record_binds,
            &HashMap::new(),
            &high,
            &mut overrides,
        );
        assert!(changed);
        assert_eq!(
            overrides.binds.get("7").and_then(|b| b.command.as_deref()),
            Some("impulse 9")
        );
        // No diff: unchanged.
        let mut overrides = GameOverrides::default();
        assert!(!detect_hand_edits(
            LayerFormat::Quake3,
            &file_binds,
            &HashMap::new(),
            &HashMap::from([("7".to_string(), "impulse 9".to_string())]),
            &HashMap::new(),
            &high,
            &mut overrides,
        ));
    }

    #[test]
    fn absorb_routes_local_and_high() {
        let loaded = EffectiveSet::default();
        let mut high = HighLevel::default();
        let mut overrides = GameOverrides::default();
        let mut cvars = HashMap::new();
        cvars.insert("volume".to_string(), "0.9".to_string());
        let touched = absorb_changes(
            LayerFormat::Quake3,
            &loaded,
            &[],
            &cvars,
            &HashMap::new(),
            &|_| None,
            &[],
            &[],
            &mut high,
            &mut overrides,
        );
        assert!(touched.high);
        assert_eq!(high.settings.get("volume").map(|v| v.as_str()), Some("0.9"));
        // Local cvar goes to overrides instead.
        let mut high = HighLevel::default();
        let mut overrides = GameOverrides::default();
        let touched = absorb_changes(
            LayerFormat::Quake3,
            &loaded,
            &[],
            &cvars,
            &HashMap::new(),
            &|_| None,
            &[],
            &["volume".to_string()],
            &mut high,
            &mut overrides,
        );
        assert!(touched.overrides);
        assert!(!touched.high);
        assert_eq!(overrides.cvars.get("volume").map(|v| v.as_str()), Some("0.9"));
    }

    #[test]
    fn empties_start_blank() {
        let high = empty_high();
        assert!(high.settings.is_empty());
        assert!(high.binds.is_empty());
        let overrides = empty_overrides();
        assert!(overrides.binds.is_empty());
        assert!(overrides.cvars.is_empty());
    }
}
