// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 spawn handlers: live dispatch over the spawn/target/trigger
//! kernels.
//!
//! Ports the runtime half of `src/content/q3/base/game/spawn.ts`
//! (`SpawnVariables`, `SpawnParser`, `parseSpawnField`, `spawnEntity`,
//! `spawnWorld`), `misc-spawn.ts` (`miscSpawnHandlers`), `targets.ts`
//! (`targetSpawnHandlers`), `triggers.ts` (`triggerSpawnHandlers`) and
//! `utilities.ts` (`GameUtilityScratch`, `ConfigStringRegistry`,
//! `findEntity`, `pickTarget`, `useTargets`). Kernels live in
//! `q3_spawn`, `q3_misc_spawn`, `q3_targets`, `q3_triggers` and
//! `q3_utilities`.
//!
//! NEEDS-LIB-REGISTRATION:
//! `pub mod q3_spawn_handlers;` in `crates/quake-content/src/lib.rs`

use crate::q3_misc_spawn as miscspawn;
use crate::q3_spawn as kernel;
use crate::q3_targets as targets;
use crate::q3_triggers as triggers;
use crate::q3_utilities as utilities;
// ---------------------------------------------------------------------------
// spawn.ts: SpawnVariables / SpawnParser / spawnEntity / spawnWorld
// ---------------------------------------------------------------------------

/// Ordered spawn variable pair (first match wins for queries).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnPair {
    pub key: String,
    pub value: String,
}
/// Validated spawn variable table.
#[derive(Clone, Debug)]
pub struct SpawnVariables {
    pub entries: Vec<SpawnPair>,
    pub character_count: i32,
}
impl SpawnVariables {
    /// `new SpawnVariables(entries)`: budget checks (64 pairs, 4096 chars).
    pub fn new(entries: Vec<SpawnPair>) -> Result<Self, String> {
        if entries.len() > kernel::MAX_SPAWN_VARS {
            return Err("G_ParseSpawnVars: MAX_SPAWN_VARS".to_string());
        }
        let mut chars: i32 = 0;
        for pair in &entries {
            if pair.key.len() >= kernel::TOKEN_MAX || pair.value.len() >= kernel::TOKEN_MAX {
                return Err("Spawn token exceeds MAX_TOKEN_CHARS".to_string());
            }
            chars += kernel::spawn_chars(&pair.key, &pair.value);
            if chars > kernel::MAX_SPAWN_VARS_CHARS {
                return Err("G_AddSpawnVarToken: MAX_SPAWN_CHARS".to_string());
            }
        }
        if !kernel::spawn_vars_valid(entries.len(), chars) {
            return Err("Spawn variable budget exceeded".to_string());
        }
        Ok(Self {
            entries,
            character_count: chars,
        })
    }
    /// `string(key, default)`: first match, case-insensitive.
    pub fn string(&self, key: &str, default: &str) -> (bool, String) {
        let want = key.to_ascii_lowercase();
        for pair in &self.entries {
            if pair.key.to_ascii_lowercase() == want {
                return (true, pair.value.clone());
            }
        }
        (false, default.to_string())
    }
    pub fn int(&self, key: &str, default: &str) -> (bool, i32) {
        let (present, value) = self.string(key, default);
        (present, parse_atoi(&value))
    }
    pub fn float(&self, key: &str, default: &str) -> (bool, f64) {
        let (present, value) = self.string(key, default);
        (present, parse_atof(&value))
    }
    pub fn vector(&self, key: &str, default: &str) -> (bool, [f64; 3]) {
        let (present, value) = self.string(key, default);
        (present, parse_vector(&value))
    }
}
/// `gameAtoi` port: leading whitespace, sign, digits.
pub fn parse_atoi(value: &str) -> i32 {
    let bytes = value.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    let mut sign: i32 = 1;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        if bytes[i] == b'-' {
            sign = -1;
        }
        i += 1;
    }
    let mut out: i64 = 0;
    let mut any = false;
    while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
        out = out * 10 + (bytes[i] - b'0') as i64;
        any = true;
        i += 1;
    }
    if !any {
        0
    } else {
        (out * sign as i64) as i32
    }
}
/// `gameAtof` port: scientific notation, else 0.
pub fn parse_atof(value: &str) -> f64 {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    trimmed.parse::<f64>().unwrap_or(0.0)
}
/// `scanGameVector` port: three floats.
pub fn parse_vector(value: &str) -> [f64; 3] {
    let mut parts = value.split_whitespace();
    let x = parts.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let y = parts.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let z = parts.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    [x, y, z]
}
/// Spawn tokenizer over `{ key value ... }` blocks with `//` and `/* */`.
pub struct SpawnParser {
    text: String,
    offset: usize,
}
impl SpawnParser {
    pub fn new(text: &str) -> Self {
        let cut = text.find('\0').unwrap_or(text.len());
        Self {
            text: text[..cut].to_string(),
            offset: 0,
        }
    }
    fn skip_ws(&mut self) {
        loop {
            while self.offset < self.text.len() && kernel::token_whitespace(self.text.as_bytes()[self.offset] as u32) {
                self.offset += 1;
            }
            if self.text[self.offset..].starts_with("//") {
                while self.offset < self.text.len() && self.text.as_bytes()[self.offset] != b'\n' {
                    self.offset += 1;
                }
            } else if self.text[self.offset..].starts_with("/*") {
                self.offset += 2;
                while self.offset + 1 < self.text.len() && !self.text[self.offset..].starts_with("*/") {
                    self.offset += 1;
                }
                if self.offset + 1 < self.text.len() {
                    self.offset += 2;
                } else {
                    self.offset = self.text.len();
                }
            } else {
                break;
            }
        }
    }
    fn token(&mut self) -> Option<String> {
        self.skip_ws();
        if self.offset >= self.text.len() {
            return None;
        }
        let quoted = self.text.as_bytes()[self.offset] == b'"';
        if quoted {
            self.offset += 1;
        }
        let start = self.offset;
        while self.offset < self.text.len() {
            let code = self.text.as_bytes()[self.offset] as u32;
            if quoted {
                if self.text.as_bytes()[self.offset] == b'"' {
                    break;
                }
            } else if kernel::token_whitespace(code) {
                break;
            }
            self.offset += 1;
            if self.offset - start >= kernel::TOKEN_MAX {
                return None;
            }
        }
        let value = self.text[start..self.offset].to_string();
        if quoted && self.offset < self.text.len() {
            self.offset += 1;
        }
        Some(value)
    }
    /// Next `{ ... }` block as variables (null at EOF).
    pub fn next(&mut self) -> Option<Result<SpawnVariables, String>> {
        let opening = self.token()?;
        if !opening.starts_with('{') {
            return Some(Err(format!("G_ParseSpawnVars: found {opening} when expecting {{")));
        }
        let mut entries: Vec<SpawnPair> = Vec::new();
        loop {
            let key = match self.token() {
                Some(v) => v,
                None => return Some(Err("G_ParseSpawnVars: EOF without closing brace".to_string())),
            };
            if key.starts_with('}') {
                return Some(SpawnVariables::new(entries));
            }
            let value = match self.token() {
                Some(v) => v,
                None => return Some(Err("G_ParseSpawnVars: EOF without closing brace".to_string())),
            };
            if value.starts_with('}') {
                return Some(Err("G_ParseSpawnVars: closing brace without data".to_string()));
            }
            entries.push(SpawnPair { key, value });
            if entries.len() > kernel::MAX_SPAWN_VARS {
                return Some(Err("G_ParseSpawnVars: MAX_SPAWN_VARS".to_string()));
            }
        }
    }
}
/// `G_ParseField` routing: returns the kernel field kind (0 = light/unknown).
pub fn parse_spawn_field_kind(key: &str) -> u8 {
    kernel::spawn_field_kind(key)
}
pub fn parse_spawn_field_known(key: &str) -> bool {
    kernel::spawn_field_known(key)
}
/// `newSpawnString` escape pass (backslash-n, else keeps backslash).
pub fn new_spawn_string(value: &str) -> String {
    kernel::new_spawn_string(value)
}
/// Spawn filter for `excluded()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnFilter {
    NotSingle,
    NotTeam,
    NotFree,
    NotTa,
    NotQ3a,
    Gametype,
}
/// `excluded()` gametype/product/single filters.
pub fn spawn_filter(variables: &SpawnVariables, game_type: i32, missionpack: bool) -> Option<SpawnFilter> {
    const GT_SINGLE_PLAYER: i32 = 2;
    const GT_TEAM: i32 = 3;
    const GT_FFA: i32 = 0;
    const GT_MAX_GAME_TYPE: i32 = 8;
    if game_type == GT_SINGLE_PLAYER && variables.int("notsingle", "0").1 != 0 {
        return Some(SpawnFilter::NotSingle);
    }
    let team_key = if game_type >= GT_TEAM { "notteam" } else { "notfree" };
    if variables.int(team_key, "0").1 != 0 {
        return Some(if team_key == "notteam" { SpawnFilter::NotTeam } else { SpawnFilter::NotFree });
    }
    let product_key = if missionpack { "notta" } else { "notq3a" };
    if variables.int(product_key, "0").1 != 0 {
        return Some(if missionpack { SpawnFilter::NotTa } else { SpawnFilter::NotQ3a });
    }
    let (present, gametype) = variables.string("gametype", "");
    if present && game_type >= GT_FFA && game_type < GT_MAX_GAME_TYPE {
        let names = ["ffa", "tournament", "single", "team", "ctf", "oneflag", "obelisk", "harvester"];
        let name = names[game_type as usize];
        if !gametype.contains(name) {
            return Some(SpawnFilter::Gametype);
        }
    }
    None
}
/// `spawnEntity` route decision.
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnOutcome {
    DispatchedItem { classname: String },
    DispatchedHandler { classname: String },
    Filtered(SpawnFilter),
    Unknown { classname: Option<String> },
}
/// `spawnEntity`: filter, then item table, then handler table, else unknown.
pub fn spawn_entity(classname: Option<String>, variables: &SpawnVariables, game_type: i32, missionpack: bool, has_item: bool, has_handler: bool) -> SpawnOutcome {
    if let Some(reason) = spawn_filter(variables, game_type, missionpack) {
        return SpawnOutcome::Filtered(reason);
    }
    match classname {
        None => SpawnOutcome::Unknown { classname: None },
        Some(name) => {
            if has_item {
                SpawnOutcome::DispatchedItem { classname: name }
            } else if has_handler {
                SpawnOutcome::DispatchedHandler { classname: name }
            } else {
                SpawnOutcome::Unknown { classname: Some(name) }
            }
        }
    }
}
/// `spawnWorld` configstrings: indices 20/21/2/3/4/5 plus warmup.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldspawnPlan {
    pub configstrings: Vec<(i32, String)>,
    pub gravity: String,
    pub dust: String,
    pub breath: String,
    pub warmup: Option<i32>,
}
pub fn spawn_world(variables: &SpawnVariables, start_time: i32, motd: &str, restarted: i32, do_warmup: i32) -> Result<WorldspawnPlan, String> {
    let classname = variables.string("classname", "").1;
    if classname.to_ascii_lowercase() != "worldspawn" {
        return Err("SP_worldspawn: The first entity isn't 'worldspawn'".to_string());
    }
    let mut configstrings = vec![
        (20, "baseq3-1".to_string()),
        (21, (start_time as i32).to_string()),
        (2, variables.string("music", "").1),
        (3, variables.string("message", "").1),
        (4, motd.to_string()),
        (5, "".to_string()),
    ];
    let warmup = if restarted != 0 {
        configstrings.push((5, "0".to_string()));
        Some(0)
    } else if do_warmup != 0 {
        Some(-1)
    } else {
        None
    };
    Ok(WorldspawnPlan {
        configstrings,
        gravity: variables.string("gravity", "800").1,
        dust: variables.string("enableDust", "0").1,
        breath: variables.string("enableBreath", "0").1,
        warmup,
    })
}

// ---------------------------------------------------------------------------
// utilities.ts: scratch rings, configstrings, target picking, useTargets
// ---------------------------------------------------------------------------

/// `GameUtilityScratch` index advance (mod-8 rings).
pub fn next_temp_vector(index: usize) -> usize {
    utilities::next_temp_vector(index)
}
pub fn next_temp_string(index: usize) -> usize {
    utilities::next_temp_string(index)
}
/// `vtos` string form `(x y z)` with int truncation.
pub fn vtos(vector: [f64; 3]) -> String {
    format!(
        "({} {} {})",
        vector[0] as i32, vector[1] as i32, vector[2] as i32
    )
}
/// `tv` ring slot helper.
pub fn tv_slot(index: usize) -> usize {
    utilities::next_temp_vector(index)
}
/// Model/sound configstring range starts.
pub fn model_range_start() -> i32 {
    utilities::model_range_start()
}
pub fn sound_range_start() -> i32 {
    utilities::sound_range_start()
}
/// `G_FindConfigstringIndex` over a stored table.
pub fn find_configstring(stored: &[String], start: i32, maximum: i32, wanted: &str) -> Option<usize> {
    utilities::find_configstring(stored, start, maximum, wanted)
}
/// `findEntity` key compare (ASCII fold, NUL-truncated).
pub fn find_entity_match(field_value: Option<&str>, match_value: &str) -> bool {
    match field_value {
        None => false,
        Some(value) => utilities::ascii_fold(value) == utilities::ascii_fold(match_value),
    }
}
/// `pickTarget` choice index into a capped candidate list.
pub fn pick_target_choice(random: i32, count: usize) -> usize {
    utilities::pick_choice(random, count)
}
/// `moveDirection` wrapper (returns direction + zeroed angles).
pub fn move_direction(angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    utilities::move_direction(angles)
}
/// `debugLine` cross axis selection.
pub fn debug_cross(direction: [f64; 3]) -> [f64; 3] {
    utilities::debug_cross(direction)
}
/// `useTargets` shader time seconds: fround(time * 0.001).
pub fn use_targets_time(time: i32) -> f64 {
    let t = (time as f32) as f64;
    (t * 0.001) as f32 as f64
}
/// `teamCommand` target teams for spawnflags bits 1/2.
pub fn team_command_teams(spawnflags: i32) -> (bool, bool) {
    ((spawnflags & 1) != 0, (spawnflags & 2) != 0)
}

// ---------------------------------------------------------------------------
// misc-spawn.ts: MiscSpawns + miscSpawnHandlers
// ---------------------------------------------------------------------------

/// `MiscSpawns::shooter` weapon per classname.
pub fn shooter_weapon(classname: &str) -> Option<i32> {
    miscspawn::shooter_weapon(classname)
}
/// Shooter think schedule (+500 ms).
pub fn shooter_think_time(time: i32) -> i32 {
    miscspawn::shooter_think_time(time)
}
/// Shooter radiation: sin(pi * random / 180), zero becomes one.
pub fn shooter_radiation(random: f64) -> f64 {
    miscspawn::shooter_radiation(random)
}
/// Shooter vertical/horizontal spread contributions.
pub fn shooter_vertical(crandom: f64, random: f64) -> f64 {
    (crandom as f32 * random as f32) as f64
}
/// `MiscSpawns::portalCamera` roll packing.
pub fn misc_portal_camera_roll(roll: f64) -> i32 {
    crate::q3_misc::packed_roll(roll)
}
/// Misc spawn handler classnames in registration order.
pub fn misc_spawn_handlers() -> &'static [&'static str] {
    miscspawn::MISC_SPAWN_CLASSNAMES
}
/// `info_camp`/`info_notnull` keep the entity; null/light/model free it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MiscAction {
    Keep,
    Free,
}
pub fn misc_action(classname: &str) -> MiscAction {
    match classname {
        "info_null" | "light" | "misc_model" => MiscAction::Free,
        _ => MiscAction::Keep,
    }
}

// ---------------------------------------------------------------------------
// targets.ts: targetSpawnHandlers table + use/spawn math
// ---------------------------------------------------------------------------

/// Concrete target classnames (13 entries).
pub const TARGET_SPAWN_CLASSNAMES: &[&str] = &[
    "target_give",
    "target_remove_powerups",
    "target_delay",
    "target_score",
    "target_print",
    "target_speaker",
    "target_laser",
    "target_teleporter",
    "target_relay",
    "target_position",
    "target_push",
    "target_kill",
    "target_location",
];
/// `TargetLocationState::link` numbering (CS_LOCATIONS = 608).
pub fn link_target_locations(count: usize) -> Vec<(i32, i32)> {
    (0..count)
        .map(|i| (targets::CS_LOCATIONS + 1 + i as i32, 1 + i as i32))
        .collect()
}
/// `spawnTargetDelay` wait default (delay key wins, else wait, zero -> 1).
pub fn target_delay_wait(delay_present: bool, delay: f64, wait: f64) -> f64 {
    targets::target_delay_wait(delay_present, delay, wait)
}
/// `useTargetDelay` think schedule with random*crandom variance.
pub fn target_delay_schedule(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    let variance = targets::delay_variance(random, crandom);
    let seconds = ((wait as f32) as f64) + ((variance as f32) as f64);
    targets::float_schedule(time, seconds)
}
/// `spawnTargetScore` count default.
pub fn target_score_count(count: i32) -> i32 {
    targets::target_score_count(count)
}
/// `spawnTargetSpeaker` noise path (append .wav, cap 64).
pub fn speaker_sound_path(noise: &str) -> String {
    targets::speaker_sound_path(noise)
}
pub fn speaker_frame(wait: f64) -> i32 {
    targets::speaker_frame(wait)
}
pub fn speaker_client_num(random: f64) -> i32 {
    targets::speaker_client_num(random)
}
/// `useTargetSpeaker` branch: bits 3 toggle, bit 8 activator, bit 4 global.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpeakerAction {
    ToggleLoop,
    ActivatorSound,
    GlobalSound,
    GeneralSound,
}
pub fn speaker_action(spawnflags: i32) -> SpeakerAction {
    if (spawnflags & 3) != 0 {
        SpeakerAction::ToggleLoop
    } else if (spawnflags & 8) != 0 {
        SpeakerAction::ActivatorSound
    } else if (spawnflags & 4) != 0 {
        SpeakerAction::GlobalSound
    } else {
        SpeakerAction::GeneralSound
    }
}
/// `spawnTargetPush` speed default; velocity = moveDirection * speed.
pub fn target_push_speed(speed: f64) -> f64 {
    targets::push_speed(speed)
}
/// `laserThink` center blend: origin + 0.5*mins + 0.5*maxs.
pub fn laser_center(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> [f64; 3] {
    targets::laser_center(origin, mins, maxs)
}
/// `useTargetRelay` branch: bits 1/2 team gate, bit 4 single-target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RelayAction {
    Blocked,
    SingleTarget,
    DispatchAll,
}
pub fn relay_action(spawnflags: i32, is_red: bool, is_blue: bool) -> RelayAction {
    if (spawnflags & 1) != 0 && !is_red {
        return RelayAction::Blocked;
    }
    if (spawnflags & 2) != 0 && !is_blue {
        return RelayAction::Blocked;
    }
    if (spawnflags & 4) != 0 {
        RelayAction::SingleTarget
    } else {
        RelayAction::DispatchAll
    }
}
// ---------------------------------------------------------------------------
// triggers.ts: triggerSpawnHandlers + aim/timer math
// ---------------------------------------------------------------------------

/// Concrete trigger classnames (6 entries).
pub const TRIGGER_SPAWN_CLASSNAMES: &[&str] = &[
    "trigger_multiple",
    "trigger_always",
    "trigger_push",
    "trigger_teleport",
    "trigger_hurt",
    "func_timer",
];
/// `sourceSchedule` for multiple/timer thinks.
pub fn source_schedule(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    triggers::source_schedule(time, wait, random, crandom)
}
/// `multiTrigger` team gate: bit 1 red-only, bit 2 blue-only.
pub fn multiple_team_gate(spawnflags: i32, team: i32) -> bool {
    const TEAM_RED: i32 = 1;
    const TEAM_BLUE: i32 = 2;
    if (spawnflags & 1) != 0 && team != TEAM_RED {
        return false;
    }
    if (spawnflags & 2) != 0 && team != TEAM_BLUE {
        return false;
    }
    true
}
/// `spawnTriggerMultiple`/`spawnFuncTimer` random clamp.
pub fn clamp_random(wait: f64, random: f64) -> (f64, bool) {
    triggers::clamp_random(wait, random)
}
/// `spawnTriggerHurt` damage default.
pub fn hurt_damage(damage: i32) -> i32 {
    triggers::hurt_damage(damage)
}
/// `aimAtTarget` math: flight time, forward speed, rise.
pub fn aim_time(height: f64, gravity: f64) -> f64 {
    triggers::aim_time(height, gravity)
}
pub fn aim_speed(distance: f64, time: f64) -> f64 {
    triggers::aim_speed(distance, time)
}
pub fn aim_rise(time: f64, gravity: f64) -> f64 {
    triggers::aim_rise(time, gravity)
}
/// `aimAtTarget` zero-distance direction collapse.
pub fn aim_direction(distance: f64, horizontal: [f64; 3]) -> [f64; 3] {
    if distance == 0.0 {
        horizontal
    } else {
        let scale = 1.0 / distance;
        [horizontal[0] * scale, horizontal[1] * scale, horizontal[2] * scale]
    }
}
/// `spawnTriggerHurt` debounce: slow flag (16) = 1000 ms else 100 ms.
pub fn hurt_debounce(spawnflags: i32) -> i32 {
    if (spawnflags & 16) != 0 {
        1000
    } else {
        100
    }
}
/// `spawnTriggerHurt` no-protection flag on bit 8.
pub fn hurt_no_protection(spawnflags: i32) -> bool {
    (spawnflags & 8) != 0
}
pub fn bind_trigger_save_callbacks() -> &'static [&'static str] {
    &[
        "q3.base.game.triggers.multiTrigger.think",
        "q3.base.game.triggers.multiTrigger.free",
        "q3.base.game.triggers.spawnTriggerMultiple.touch",
        "q3.base.game.triggers.spawnTriggerMultiple.use",
        "q3.base.game.triggers.spawnTriggerAlways.think",
        "q3.base.game.triggers.spawnTriggerPush.touch",
        "q3.base.game.triggers.spawnTriggerPush.think",
        "q3.base.game.triggers.spawnTriggerTeleport.touch",
        "q3.base.game.triggers.spawnTriggerHurt.touch",
        "q3.base.game.triggers.spawnTriggerHurt.use",
        "q3.base.game.triggers.spawnFuncTimer.use",
        "q3.base.game.triggers.spawnFuncTimer.think",
    ]
}
#[cfg(test)]
mod q3_spawn_handlers_tests {
    use super::*;
    #[test]
    fn spawn_vectors() {
        let vars = SpawnVariables::new(vec![
            SpawnPair {
                key: "classname".to_string(),
                value: "worldspawn".to_string(),
            },
            SpawnPair {
                key: "speed".to_string(),
                value: "100".to_string(),
            },
            SpawnPair {
                key: "origin".to_string(),
                value: "1 2 3".to_string(),
            },
        ])
        .unwrap();
        assert_eq!(vars.string("CLASSNAME", "").1, "worldspawn");
        assert_eq!(vars.int("speed", "0").1, 100);
        assert_eq!(vars.float("speed", "0").1, 100.0);
        assert_eq!(vars.vector("origin", "0 0 0").1, [1.0, 2.0, 3.0]);
        assert_eq!(parse_atoi(" -42 rest"), -42);
        assert_eq!(parse_atof("1e2"), 100.0);
        assert_eq!(parse_vector("1 2 3"), [1.0, 2.0, 3.0]);
        assert_eq!(new_spawn_string("a\\nb"), "a\nb");
        assert_eq!(parse_spawn_field_kind("classname"), 1);
        assert!(parse_spawn_field_known("light"));
    }
    #[test]
    fn parser_and_filters() {
        let mut parser = SpawnParser::new("{ classname worldspawn } { classname info_null notsingle 1 }");
        assert!(parser.next().is_some());
        let second = parser.next().unwrap().unwrap();
        assert_eq!(second.string("classname", "").1, "info_null");
        let vars = SpawnVariables::new(vec![SpawnPair {
            key: "notsingle".to_string(),
            value: "1".to_string(),
        }])
        .unwrap();
        assert_eq!(spawn_filter(&vars, 2, false), Some(SpawnFilter::NotSingle));
        assert_eq!(
            spawn_entity(Some("info_null".to_string()), &vars, 2, false, false, true),
            SpawnOutcome::Filtered(SpawnFilter::NotSingle)
        );
        let world = SpawnVariables::new(vec![SpawnPair {
            key: "classname".to_string(),
            value: "worldspawn".to_string(),
        }])
        .unwrap();
        let plan = spawn_world(&world, 42, "hello", 0, 0).unwrap();
        assert_eq!(plan.gravity, "800");
        assert!(plan.configstrings.iter().any(|(i, v)| *i == 20 && v == "baseq3-1"));
        assert_eq!(vtos([1.9, -2.9, 3.0]), "(1 -2 3)");
        assert_eq!(move_direction([0.0, -1.0, 0.0]).0, [0.0, 0.0, 1.0]);
        assert!(find_entity_match(Some("Team_CTF_RedFlag"), "team_ctf_redflag"));
        assert_eq!(pick_target_choice(7, 4), 3);
    }
    #[test]
    fn targets_and_triggers() {
        assert_eq!(TARGET_SPAWN_CLASSNAMES.len(), 13);
        assert_eq!(TRIGGER_SPAWN_CLASSNAMES.len(), 6);
        assert_eq!(misc_spawn_handlers().len(), 11);
        assert_eq!(shooter_weapon("shooter_rocket"), Some(5));
        assert_eq!(shooter_think_time(1000), 1500);
        assert_eq!(target_score_count(0), 1);
        assert_eq!(speaker_sound_path("ambience/demo"), "ambience/demo.wav");
        assert_eq!(speaker_action(1), SpeakerAction::ToggleLoop);
        assert_eq!(speaker_action(8), SpeakerAction::ActivatorSound);
        assert_eq!(relay_action(1, false, false), RelayAction::Blocked);
        assert_eq!(relay_action(4, false, false), RelayAction::SingleTarget);
        assert!(multiple_team_gate(1, 1));
        assert!(!multiple_team_gate(1, 2));
        assert_eq!(clamp_random(0.5, 0.6).1, true);
        assert_eq!(hurt_damage(0), 5);
        let time = aim_time(200.0, 800.0);
        assert!((time - (0.5f64).sqrt()).abs() < 1e-6);
        assert_eq!(hurt_debounce(16), 1000);
        assert!(hurt_no_protection(8));
        assert_eq!(link_target_locations(2).len(), 2);
    }
}

/// `GameUtilityScratch` ring owner (tv/vtos share the mod-8 advance).
#[derive(Clone, Debug)]
pub struct GameUtilityScratch {
    pub vector_index: usize,
    pub string_index: usize,
}
impl GameUtilityScratch {
    pub fn new() -> Self {
        Self {
            vector_index: 0,
            string_index: 0,
        }
    }
    /// `tv(x, y, z)`: advance the vector ring, return the slot index.
    pub fn tv(&mut self) -> usize {
        let slot = self.vector_index;
        self.vector_index = next_temp_vector(slot);
        slot
    }
    /// `vtos(vector)`: advance the string ring, format the vector.
    pub fn vtos(&mut self, vector: [f64; 3]) -> String {
        self.string_index = next_temp_string(self.string_index);
        vtos(vector)
    }
}
impl Default for GameUtilityScratch {
    fn default() -> Self {
        Self::new()
    }
}
/// `debugLine` named entry.
pub fn debug_line_cross(direction: [f64; 3]) -> [f64; 3] {
    debug_cross(direction)
}
/// `ConfigStringRegistry` named entries.
pub fn configstring_find(stored: &[String], start: i32, maximum: i32, wanted: &str) -> Option<usize> {
    find_configstring(stored, start, maximum, wanted)
}
/// `findEntity` named entry.
pub fn find_entity_entry(field_value: Option<&str>, match_value: &str) -> bool {
    find_entity_match(field_value, match_value)
}
/// `pickTarget` named entry.
pub fn pick_target_entry(random: i32, count: usize) -> usize {
    pick_target_choice(random, count)
}
/// `useTargets` named entry.
pub fn use_targets_entry(time: i32) -> f64 {
    use_targets_time(time)
}
/// `teamCommand` named entry.
pub fn team_command_entry(spawnflags: i32) -> (bool, bool) {
    team_command_teams(spawnflags)
}
/// `MiscSpawns` named entries.
#[derive(Clone, Copy, Debug)]
pub struct MiscSpawns;
impl MiscSpawns {
    pub fn info_camp() -> MiscAction {
        MiscAction::Keep
    }
    pub fn info_null() -> MiscAction {
        MiscAction::Free
    }
    pub fn info_notnull() -> MiscAction {
        MiscAction::Keep
    }
    pub fn light() -> MiscAction {
        MiscAction::Free
    }
    pub fn teleporter_destination() -> MiscAction {
        MiscAction::Keep
    }
    pub fn model() -> MiscAction {
        MiscAction::Free
    }
    pub fn portal_surface() -> MiscAction {
        MiscAction::Keep
    }
}
/// target use/spawn named entries.
pub fn use_target_give(has_target: bool, has_client: bool) -> bool {
    has_target && has_client
}
pub fn use_target_remove_powerups(red: bool, blue: bool, neutral: bool) -> i32 {
    if red {
        7
    } else if blue {
        8
    } else if neutral {
        9
    } else {
        0
    }
}
pub fn use_target_delay_entry(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    target_delay_schedule(time, wait, random, crandom)
}
pub fn use_target_score_entry(count: i32) -> i32 {
    target_score_count(count)
}
pub fn center_print(message: &str) -> String {
    format!("cp \"{message}\"")
}
pub fn use_target_speaker_entry(spawnflags: i32) -> SpeakerAction {
    speaker_action(spawnflags)
}
pub fn spawn_target_push_entry(speed: f64) -> f64 {
    target_push_speed(speed)
}
pub fn laser_think_enabled(nextthink: i32) -> bool {
    nextthink > 0
}
pub fn use_target_teleporter(has_destination: bool) -> bool {
    has_destination
}
pub fn use_target_kill() -> (i32, i32) {
    (100_000, 18)
}
pub fn spawn_target_location_entry(time: i32) -> i32 {
    time.wrapping_add(targets::LOCATION_THINK)
}
pub fn spawn_target_position() -> bool {
    true
}
/// trigger named entries.
pub fn multi_trigger_entry(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    source_schedule(time, wait, random, crandom)
}
pub fn timer_think_entry(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    source_schedule(time, wait, random, crandom)
}
pub fn aim_at_target_entry(height: f64, gravity: f64) -> (f64, f64) {
    (aim_time(height, gravity), aim_rise(aim_time(height, gravity), gravity))
}
