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
/// `checkByteString` in `spawn.ts`: spawn strings hold non-NUL byte
/// characters (code 0 or above 255 fails).
fn check_spawn_bytes(value: &str) -> Result<(), String> {
    for character in value.chars() {
        let code = character as u32;
        if code == 0 || code > 255 {
            return Err("Spawn strings must contain non-NUL byte characters".to_string());
        }
    }
    Ok(())
}

/// Validated spawn variable table.
#[derive(Clone, Debug)]
pub struct SpawnVariables {
    pub entries: Vec<SpawnPair>,
    pub character_count: i32,
}
impl SpawnVariables {
    /// `new SpawnVariables(entries)`: budget checks (64 pairs, 4096 chars),
    /// byte-string validation, and per-string token/char budgets in source
    /// order (key depth-first, then value).
    pub fn new(entries: Vec<SpawnPair>) -> Result<Self, String> {
        if entries.len() > kernel::MAX_SPAWN_VARS {
            return Err("G_ParseSpawnVars: MAX_SPAWN_VARS".to_string());
        }
        let mut chars: i32 = 0;
        for pair in &entries {
            for text in [&pair.key[..], &pair.value[..]] {
                check_spawn_bytes(text)?;
                let length = text.chars().count();
                if length >= kernel::TOKEN_MAX {
                    return Err("Spawn token exceeds MAX_TOKEN_CHARS".to_string());
                }
                chars += (length + 1) as i32;
                if chars > kernel::MAX_SPAWN_VARS_CHARS {
                    return Err("G_AddSpawnVarToken: MAX_SPAWN_CHARS".to_string());
                }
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
/// `gameAtoi` port (`game-numeric.ts`): signed-byte whitespace, sign, digits
/// with per-digit i32 wrapping. Delegates to the `quake_core` kernel.
pub fn parse_atoi(value: &str) -> i32 {
    quake_core::game_numeric::game_atoi(value)
}
/// `gameAtof` port (`game-numeric.ts`): decimal prefix only, binary32 steps.
pub fn parse_atof(value: &str) -> f64 {
    quake_core::game_numeric::game_atof(value)
}
/// `scanGameVector` port: three sscanf-style floats.
pub fn parse_vector(value: &str) -> [f64; 3] {
    let vector = quake_core::game_numeric::scan_game_vector(value);
    [vector.x as f64, vector.y as f64, vector.z as f64]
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
            while self.offset < self.text.len()
                && kernel::token_whitespace(self.text.as_bytes()[self.offset] as u32)
            {
                self.offset += 1;
            }
            if self.text[self.offset..].starts_with("//") {
                while self.offset < self.text.len() && self.text.as_bytes()[self.offset] != b'\n' {
                    self.offset += 1;
                }
            } else if self.text[self.offset..].starts_with("/*") {
                self.offset += 2;
                while self.offset + 1 < self.text.len()
                    && !self.text[self.offset..].starts_with("*/")
                {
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
    fn token(&mut self) -> Result<Option<String>, String> {
        self.skip_ws();
        if self.offset >= self.text.len() {
            return Ok(None);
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
            if self.text[start..self.offset].chars().count() >= kernel::TOKEN_MAX {
                return Err("Spawn token exceeds MAX_TOKEN_CHARS".to_string());
            }
        }
        let value = self.text[start..self.offset].to_string();
        if quoted && self.offset < self.text.len() {
            self.offset += 1;
        }
        Ok(Some(value))
    }
    /// Next `{ ... }` block as variables (null at EOF).
    pub fn next(&mut self) -> Option<Result<SpawnVariables, String>> {
        let opening = match self.token() {
            Ok(Some(value)) => value,
            Ok(None) => return None,
            Err(error) => return Some(Err(error)),
        };
        if !opening.starts_with('{') {
            return Some(Err(format!(
                "G_ParseSpawnVars: found {opening} when expecting {{"
            )));
        }
        let mut entries: Vec<SpawnPair> = Vec::new();
        let mut characters: i32 = 0;
        loop {
            let key = match self.token() {
                Ok(Some(value)) => value,
                Ok(None) => {
                    return Some(Err(
                        "G_ParseSpawnVars: EOF without closing brace".to_string()
                    ))
                }
                Err(error) => return Some(Err(error)),
            };
            if key.starts_with('}') {
                return Some(SpawnVariables::new(entries));
            }
            let value = match self.token() {
                Ok(Some(value)) => value,
                Ok(None) => {
                    return Some(Err(
                        "G_ParseSpawnVars: EOF without closing brace".to_string()
                    ))
                }
                Err(error) => return Some(Err(error)),
            };
            if value.starts_with('}') {
                return Some(Err(
                    "G_ParseSpawnVars: closing brace without data".to_string()
                ));
            }
            if entries.len() == kernel::MAX_SPAWN_VARS {
                return Some(Err("G_ParseSpawnVars: MAX_SPAWN_VARS".to_string()));
            }
            characters += (key.chars().count() + value.chars().count() + 2) as i32;
            if characters > kernel::MAX_SPAWN_VARS_CHARS {
                return Some(Err("G_AddSpawnVarToken: MAX_SPAWN_CHARS".to_string()));
            }
            entries.push(SpawnPair { key, value });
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
pub fn spawn_filter(
    variables: &SpawnVariables,
    game_type: i32,
    missionpack: bool,
) -> Option<SpawnFilter> {
    const GT_SINGLE_PLAYER: i32 = 2;
    const GT_TEAM: i32 = 3;
    const GT_FFA: i32 = 0;
    const GT_MAX_GAME_TYPE: i32 = 8;
    if game_type == GT_SINGLE_PLAYER && variables.int("notsingle", "0").1 != 0 {
        return Some(SpawnFilter::NotSingle);
    }
    let team_key = if game_type >= GT_TEAM {
        "notteam"
    } else {
        "notfree"
    };
    if variables.int(team_key, "0").1 != 0 {
        return Some(if team_key == "notteam" {
            SpawnFilter::NotTeam
        } else {
            SpawnFilter::NotFree
        });
    }
    let product_key = if missionpack { "notta" } else { "notq3a" };
    if variables.int(product_key, "0").1 != 0 {
        return Some(if missionpack {
            SpawnFilter::NotTa
        } else {
            SpawnFilter::NotQ3a
        });
    }
    let (present, gametype) = variables.string("gametype", "");
    if present && (GT_FFA..GT_MAX_GAME_TYPE).contains(&game_type) {
        let names = [
            "ffa",
            "tournament",
            "single",
            "team",
            "ctf",
            "oneflag",
            "obelisk",
            "harvester",
        ];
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
pub fn spawn_entity(
    classname: Option<String>,
    variables: &SpawnVariables,
    game_type: i32,
    missionpack: bool,
    has_item: bool,
    has_handler: bool,
) -> SpawnOutcome {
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
                SpawnOutcome::Unknown {
                    classname: Some(name),
                }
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
pub fn spawn_world(
    variables: &SpawnVariables,
    start_time: i32,
    motd: &str,
    restarted: i32,
    do_warmup: i32,
) -> Result<WorldspawnPlan, String> {
    let classname = variables.string("classname", "").1;
    if !classname.eq_ignore_ascii_case("worldspawn") {
        return Err("SP_worldspawn: The first entity isn't 'worldspawn'".to_string());
    }
    let mut configstrings = vec![
        (20, "baseq3-1".to_string()),
        (21, start_time.to_string()),
        (2, variables.string("music", "").1),
        (3, variables.string("message", "").1),
        (4, motd.to_string()),
        (5, "".to_string()),
    ];
    let warmup = if restarted != 0 {
        Some(0)
    } else if do_warmup != 0 {
        configstrings.push((5, "-1".to_string()));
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
pub fn find_configstring(
    stored: &[String],
    start: i32,
    maximum: i32,
    wanted: &str,
) -> Option<usize> {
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
/// `moveDirection` wrapper (returns direction + zeroed angles). Uses the
/// `game_state` kernel, which carries the general `qvm_angle_vectors`
/// forward arm (`q3_utilities::move_direction` drops it to zero).
pub fn move_direction(angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let source = Vec3 {
        x: angles[0] as f32,
        y: angles[1] as f32,
        z: angles[2] as f32,
    };
    let (direction, zeroed) = crate::game_state::move_direction(source);
    (
        [direction.x as f64, direction.y as f64, direction.z as f64],
        [zeroed.x as f64, zeroed.y as f64, zeroed.z as f64],
    )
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
    // `MiscSpawns::shooter` keeps the sine in binary32.
    (miscspawn::shooter_radiation(random) as f32) as f64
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
        [
            horizontal[0] * scale,
            horizontal[1] * scale,
            horizontal[2] * scale,
        ]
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
pub fn configstring_find(
    stored: &[String],
    start: i32,
    maximum: i32,
    wanted: &str,
) -> Option<usize> {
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
    (
        aim_time(height, gravity),
        aim_rise(aim_time(height, gravity), gravity),
    )
}

// ---------------------------------------------------------------------------
// Live layer: spawn.ts (`SpawnValue`, `parseSpawnField`, `SpawnHandler`,
// `SpawnContext`, `spawnEntity`/`spawnEntities` dispatch) and misc-spawn.ts
// (`MiscSpawnHost`, `miscSpawnHandlers`). Trait host seams plus returned
// plans mirror the `q3_triggers` live layer (`TriggerHost`,
// `TriggerSpawnHandler`, `TriggerSpawnEffect`); the pool-local halves run
// over `EntityPool` and missile/item/world effects flow through
// [`MiscSpawnHost`]. Host remainder (never faked here): the live portal
// spawns (`misc.ts` `spawnPortalSurface`/`spawnPortalCamera` and their
// save callbacks), the `s.pos.base` / `r.currentOrigin` spawn copies (no
// `GameEntity` carrier; `entity.origin` already carries `s.origin`), and
// the `s.angles` / `s.weapon` / `think` / `use` entity state (no pool
// fields; editor angles ride the dispatch param, the shooter weapon rides
// the callback dispatch, and the `think` arm is `nextthink`). GameMemory
// has no observable effect here: `newSpawnString` only escapes, so the
// pure escape kernel is reused.
// ---------------------------------------------------------------------------

use crate::game_state::{EntityPool, GameEntity};
use quake_contracts::math::Vec3;

/// `SpawnValue<T>` in `spawn.ts`: whether the key was present plus the
/// converted (or defaulted) value.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnValue<T> {
    pub present: bool,
    pub value: T,
}

impl<T> SpawnValue<T> {
    pub fn new(present: bool, value: T) -> Self {
        Self { present, value }
    }

    pub fn absent(value: T) -> Self {
        Self {
            present: false,
            value,
        }
    }
}

impl SpawnVariables {
    /// `string(key, default)` as `SpawnValue<String>`.
    pub fn string_value(&self, key: &str, default: &str) -> SpawnValue<String> {
        let (present, value) = self.string(key, default);
        SpawnValue::new(present, value)
    }

    /// `int(key, default)` as `SpawnValue<i32>`.
    pub fn int_value(&self, key: &str, default: &str) -> SpawnValue<i32> {
        let (present, value) = self.int(key, default);
        SpawnValue::new(present, value)
    }

    /// `float(key, default)` as `SpawnValue<f64>`.
    pub fn float_value(&self, key: &str, default: &str) -> SpawnValue<f64> {
        let (present, value) = self.float(key, default);
        SpawnValue::new(present, value)
    }

    /// `vector(key, default)` as `SpawnValue<[f64; 3]>`.
    pub fn vector_value(&self, key: &str, default: &str) -> SpawnValue<[f64; 3]> {
        let (present, value) = self.vector(key, default);
        SpawnValue::new(present, value)
    }
}

/// `parseSpawnField` in `spawn.ts` (`G_ParseField`; `false` means no
/// source field matched, while `light` is recognized and ignored).
/// String fields go through the `newSpawnString` escape pass, ints
/// through `gameAtoi`, floats through `gameAtof` (truncated into the
/// pool's integer fields, like the trigger spawn handlers), and
/// `origin` onto `GameEntity::origin`. Editor angles have no pool
/// carrier (`s.angles` in TS), so `angles` is the caller-owned out
/// param the dispatch passes to handlers, per the
/// `TriggerSpawnHandler` convention.
pub fn parse_spawn_field(
    entity: &mut GameEntity,
    key: &str,
    value: &str,
    angles: &mut [f64; 3],
) -> bool {
    let field = key.to_ascii_lowercase();
    match field.as_str() {
        "classname" => entity.classname = Some(new_spawn_string(value)),
        "model" => entity.model = Some(new_spawn_string(value)),
        "model2" => entity.model2 = Some(new_spawn_string(value)),
        "target" => entity.target = Some(new_spawn_string(value)),
        "targetname" => entity.targetname = Some(new_spawn_string(value)),
        "message" => entity.message = Some(new_spawn_string(value)),
        "team" => entity.team = Some(new_spawn_string(value)),
        "targetshadername" => entity.target_shader_name = Some(new_spawn_string(value)),
        "targetshadernewname" => entity.target_shader_new_name = Some(new_spawn_string(value)),
        "spawnflags" => entity.spawnflags = parse_atoi(value),
        "count" => entity.count = parse_atoi(value),
        "health" => entity.health = parse_atoi(value),
        "dmg" => entity.damage = parse_atoi(value),
        "speed" => entity.speed = triggers::source_float_to_int(parse_atof(value)),
        "wait" => entity.wait = triggers::source_float_to_int(parse_atof(value)),
        "random" => entity.random = triggers::source_float_to_int(parse_atof(value)),
        "origin" => {
            let parsed = parse_vector(value);
            entity.origin = Vec3 {
                x: parsed[0] as f32,
                y: parsed[1] as f32,
                z: parsed[2] as f32,
            };
        }
        "angles" => *angles = parse_vector(value),
        "angle" => {
            let yaw = parse_atof(value);
            *angles = [0.0, yaw, 0.0];
        }
        "light" => {}
        _ => return false,
    }
    true
}

/// TS `MiscSpawnHost` (`missiles`, `itemRegistry`, `rand`/`crandom`,
/// `warn`). The concrete `MissileRuntime` / `ItemRegistry` and the game
/// random live behind this seam; the pool and time are passed separately
/// (crate firewall pattern, e.g. `TriggerHost`). Missile fire and item
/// spawn/register are the `missiles` / `itemRegistry` remainders the
/// host implements.
pub trait MiscSpawnHost {
    fn rand(&mut self) -> i32;
    fn crandom(&mut self) -> f64;
    fn warn(&mut self, message: &str);
    /// `combat.product` (`baseq3` / `missionpack`).
    fn product(&self) -> &str;
    /// `SpawnContext.spawnItem` over one spawned item slot.
    fn spawn_item(
        &mut self,
        pool: &mut EntityPool,
        slot: usize,
        classname: &str,
        variables: &SpawnVariables,
        time: i32,
    ) -> Result<(), String>;
    /// `MissileRuntime.fire<Weapon>(entity, s.origin, direction)`;
    /// returns the missile slot.
    fn fire_shooter_missile(
        &mut self,
        weapon: i32,
        owner: usize,
        origin: Vec3,
        direction: [f64; 3],
    ) -> Result<usize, String>;
    /// `itemRegistry.register(findItemForWeapon(product, weapon))`.
    fn register_shooter_item(&mut self, weapon: i32);
}

/// `MiscSpawns` constructor product gate: the item registry and the
/// missile runtime must agree on the product.
pub fn check_misc_spawn_products(item_product: &str, missile_product: &str) -> Result<(), String> {
    if item_product != missile_product {
        Err("Misc spawn item registry does not match its missile product".to_string())
    } else {
        Ok(())
    }
}

/// Shooter use callback identity (`entity.use` in the source).
pub const SHOOTER_USE_ID: &str = "q3.base.game.misc-spawn.shooter.use";
/// Shooter think callback identity (`entity.think` in the source).
pub const SHOOTER_THINK_ID: &str = "q3.base.game.misc-spawn.shooter.think";

/// `MiscSpawns::bindSaveCallbacks`: the interned shooter use/think
/// identities, in source intern order. Bodies run through
/// [`dispatch_misc_callback`]. (The portal save callbacks in `misc.ts`
/// have no Rust live kernels and stay host remainder.)
pub fn bind_misc_save_callbacks() -> &'static [&'static str] {
    &[SHOOTER_USE_ID, SHOOTER_THINK_ID]
}

/// `MiscSpawns::owned`.
pub fn require_misc_owned(pool: &EntityPool, slot: usize) -> Result<(), String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => Ok(()),
        _ => {
            Err("Misc spawn entity does not belong to its entity pool or was replaced".to_string())
        }
    }
}

/// `MiscSpawns::crandom`: finite in [-1, 1], fround-staged.
pub fn misc_crandom(host: &mut dyn MiscSpawnHost) -> Result<f32, String> {
    let value = host.crandom();
    if !value.is_finite() || !(-1.0..=1.0).contains(&value) {
        return Err("Shooter crandom() must return a value within [-1, 1]".to_string());
    }
    Ok(value as f32)
}

/// `pickTarget` over slots; draws `rand` only once choices exist.
pub fn pick_misc_target(
    pool: &EntityPool,
    target_name: Option<&str>,
    host: &mut dyn MiscSpawnHost,
) -> Result<Option<usize>, String> {
    let Some(target_name) = target_name else {
        host.warn("G_PickTarget called with NULL targetname\n");
        return Ok(None);
    };
    let mut choices = Vec::new();
    let mut found: Option<usize> = None;
    while choices.len() < 32 {
        match crate::game_state::find_entity(
            pool,
            found,
            |e| e.targetname.as_deref(),
            Some(target_name),
        ) {
            Some(slot) => {
                found = Some(slot);
                choices.push(slot);
            }
            None => break,
        }
    }
    if choices.is_empty() {
        host.warn(&format!("G_PickTarget: target {target_name} not found\n"));
        return Ok(None);
    }
    let random = host.rand();
    if random < 0 {
        return Err("Game rand must return a nonnegative integer".to_string());
    }
    Ok(Some(choices[(random as usize) % choices.len()]))
}

/// Result of one misc spawn handler.
#[derive(Clone, Debug, PartialEq)]
pub enum MiscSpawnEffect {
    /// `info_camp` / `info_notnull` / `misc_teleporter_dest`: origin
    /// refreshed, entity retained.
    Keep,
    /// `info_null` / `light` / `misc_model`: entity freed.
    Freed,
    /// `misc_portal_surface`: kernel facts in the plan; the live
    /// surface spawn (`misc.ts`) stays host remainder.
    PortalSurface {
        frame: i32,
        powerups: i32,
        nextthink: i32,
    },
    /// `misc_portal_camera`: packed roll; the live camera spawn
    /// (`misc.ts`) stays host remainder.
    PortalCamera { roll: i32 },
    /// `shooter_*`: movedir/radiation/schedule in the pool, use/think
    /// ids for the save callbacks.
    Shooter {
        weapon: i32,
        nextthink: i32,
        linked: bool,
        use_id: &'static str,
        think_id: Option<&'static str>,
    },
}

/// One `miscSpawnHandlers` value (`SpawnHandler` in `spawn.ts`):
/// pool, slot, spawn variables, game time, editor angles, misc host.
pub type MiscSpawnHandler = fn(
    &mut EntityPool,
    usize,
    &SpawnVariables,
    i32,
    [f64; 3],
    &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String>;

/// `SpawnHandler` in `spawn.ts`.
pub type SpawnHandler = MiscSpawnHandler;

/// `info_camp`/`info_notnull`/`misc_teleporter_dest` bodies: refresh
/// the origin and retain the entity.
pub fn spawn_misc_keep(
    pool: &mut EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    _time: i32,
    _angles: [f64; 3],
    _host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    require_misc_owned(pool, slot)?;
    let origin = pool.entities[slot].origin;
    crate::game_state::set_origin(&mut pool.entities[slot], origin);
    Ok(MiscSpawnEffect::Keep)
}

/// `info_null`/`light`/`misc_model` bodies: free the entity.
pub fn spawn_misc_free(
    pool: &mut EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    time: i32,
    _angles: [f64; 3],
    _host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    require_misc_owned(pool, slot)?;
    pool.free(slot, time as i64);
    Ok(MiscSpawnEffect::Freed)
}

/// `misc_portal_surface`.
pub fn spawn_misc_portal_surface(
    pool: &mut EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    time: i32,
    _angles: [f64; 3],
    _host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    require_misc_owned(pool, slot)?;
    let spawnflags = pool.entities[slot].spawnflags;
    Ok(MiscSpawnEffect::PortalSurface {
        frame: crate::q3_misc::portal_frame(spawnflags),
        powerups: crate::q3_misc::portal_powerups(spawnflags),
        nextthink: crate::q3_misc::portal_think_time(time),
    })
}

/// `misc_portal_camera`.
pub fn spawn_misc_portal_camera(
    pool: &mut EntityPool,
    slot: usize,
    variables: &SpawnVariables,
    _time: i32,
    _angles: [f64; 3],
    _host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    require_misc_owned(pool, slot)?;
    let roll = variables.float("roll", "0").1;
    Ok(MiscSpawnEffect::PortalCamera {
        roll: crate::q3_misc::packed_roll(roll),
    })
}

/// `MiscSpawns::shooter` spawn over the pool.
pub fn spawn_shooter(
    pool: &mut EntityPool,
    slot: usize,
    weapon: i32,
    _variables: &SpawnVariables,
    time: i32,
    angles: [f64; 3],
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    require_misc_owned(pool, slot)?;
    host.register_shooter_item(weapon);
    let (direction, _) = move_direction(angles);
    pool.entities[slot].movedir = Vec3 {
        x: direction[0] as f32,
        y: direction[1] as f32,
        z: direction[2] as f32,
    };
    if pool.entities[slot].random == 0 {
        pool.entities[slot].random = 1;
    }
    let random = pool.entities[slot].random as f64;
    let radiation = miscspawn::shooter_radiation(random);
    pool.entities[slot].random = triggers::source_float_to_int(radiation);
    let think_id = if pool.entities[slot].target.is_some() {
        Some(SHOOTER_THINK_ID)
    } else {
        None
    };
    let nextthink = if think_id.is_some() {
        let nextthink = miscspawn::shooter_think_time(time);
        pool.entities[slot].nextthink = nextthink;
        nextthink
    } else {
        pool.entities[slot].nextthink
    };
    pool.link(slot)?;
    Ok(MiscSpawnEffect::Shooter {
        weapon,
        nextthink,
        linked: true,
        use_id: SHOOTER_USE_ID,
        think_id,
    })
}

/// `shooter_rocket`.
pub fn spawn_shooter_rocket(
    pool: &mut EntityPool,
    slot: usize,
    variables: &SpawnVariables,
    time: i32,
    angles: [f64; 3],
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    spawn_shooter(
        pool,
        slot,
        miscspawn::WP_ROCKET_LAUNCHER,
        variables,
        time,
        angles,
        host,
    )
}

/// `shooter_plasma`.
pub fn spawn_shooter_plasma(
    pool: &mut EntityPool,
    slot: usize,
    variables: &SpawnVariables,
    time: i32,
    angles: [f64; 3],
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    spawn_shooter(
        pool,
        slot,
        miscspawn::WP_PLASMAGUN,
        variables,
        time,
        angles,
        host,
    )
}

/// `shooter_grenade`.
pub fn spawn_shooter_grenade(
    pool: &mut EntityPool,
    slot: usize,
    variables: &SpawnVariables,
    time: i32,
    angles: [f64; 3],
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    spawn_shooter(
        pool,
        slot,
        miscspawn::WP_GRENADE_LAUNCHER,
        variables,
        time,
        angles,
        host,
    )
}

/// Result of one `bindMiscSaveCallbacks` dispatch.
#[derive(Clone, Debug, PartialEq)]
pub enum MiscCallbackEffect {
    /// `useShooter`: fired missile slot plus the shot direction.
    ShooterUse {
        missile_slot: usize,
        direction: [f64; 3],
    },
    /// `finishShooter`: picked enemy.
    ShooterFinish { enemy: Option<usize> },
}

/// `MiscSpawns::useShooter`: spread from movedir (or the enemy
/// origin), fire the class weapon, add the fire event.
pub fn misc_shooter_use(
    pool: &mut EntityPool,
    slot: usize,
    weapon: i32,
    time: i32,
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscCallbackEffect, String> {
    require_misc_owned(pool, slot)?;
    let shooter = pool.entities[slot].clone();
    let origin = shooter.origin;
    let initial = match shooter.enemy {
        None => shooter.movedir,
        Some(enemy) => {
            let enemy_origin = pool.entities[enemy].origin;
            quake_core::math::normalize3(quake_core::math::sub3(enemy_origin, origin))
        }
    };
    let up = quake_core::math::perpendicular_vector(initial);
    let right = quake_core::math::cross3(up, initial);
    let random = shooter.random as f32;
    let vertical = misc_crandom(host)? * random;
    let with_vertical = quake_core::math::add3(initial, quake_core::math::scale3(up, vertical));
    let horizontal = misc_crandom(host)? * random;
    let direction = quake_core::math::normalize3(quake_core::math::add3(
        with_vertical,
        quake_core::math::scale3(right, horizontal),
    ));
    let shot = [direction.x as f64, direction.y as f64, direction.z as f64];
    let missile_slot = host.fire_shooter_missile(weapon, slot, origin, shot)?;
    pool.add_event(slot, crate::q3_arsenal::EV_FIRE_WEAPON, 0, time as i64);
    Ok(MiscCallbackEffect::ShooterUse {
        missile_slot,
        direction: shot,
    })
}

/// `MiscSpawns::finishShooter`: pick the enemy from the target, clear
/// the think arm.
pub fn misc_shooter_finish(
    pool: &mut EntityPool,
    slot: usize,
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscCallbackEffect, String> {
    require_misc_owned(pool, slot)?;
    let target = pool.entities[slot].target.clone();
    let enemy = pick_misc_target(pool, target.as_deref(), host)?;
    pool.entities[slot].enemy = enemy;
    pool.entities[slot].nextthink = 0;
    Ok(MiscCallbackEffect::ShooterFinish { enemy })
}

/// Dispatch one `bindSaveCallbacks` identity by id. The shooter
/// weapon has no pool carrier (`s.weapon` in TS), so the dispatch
/// takes it explicitly; unknown ids fail with the save-callback
/// resolve error.
pub fn dispatch_misc_callback(
    pool: &mut EntityPool,
    id: &str,
    slot: usize,
    weapon: i32,
    time: i32,
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscCallbackEffect, String> {
    match id {
        SHOOTER_USE_ID => misc_shooter_use(pool, slot, weapon, time, host),
        SHOOTER_THINK_ID => misc_shooter_finish(pool, slot, host),
        _ => Err(format!("Unknown native Q3 callback {id}")),
    }
}

/// `miscSpawnHandlers(host)` map: binds the save callbacks, then
/// returns the classname handlers in source order.
pub fn misc_spawn_handler_table() -> Vec<(&'static str, MiscSpawnHandler)> {
    let _ = bind_misc_save_callbacks();
    vec![
        ("info_camp", spawn_misc_keep as MiscSpawnHandler),
        ("info_null", spawn_misc_free as MiscSpawnHandler),
        ("info_notnull", spawn_misc_keep as MiscSpawnHandler),
        ("light", spawn_misc_free as MiscSpawnHandler),
        ("misc_teleporter_dest", spawn_misc_keep as MiscSpawnHandler),
        ("misc_model", spawn_misc_free as MiscSpawnHandler),
        (
            "misc_portal_surface",
            spawn_misc_portal_surface as MiscSpawnHandler,
        ),
        (
            "misc_portal_camera",
            spawn_misc_portal_camera as MiscSpawnHandler,
        ),
        ("shooter_rocket", spawn_shooter_rocket as MiscSpawnHandler),
        ("shooter_plasma", spawn_shooter_plasma as MiscSpawnHandler),
        ("shooter_grenade", spawn_shooter_grenade as MiscSpawnHandler),
    ]
}

/// Dispatch one classname through the `miscSpawnHandlers` map.
pub fn spawn_misc(
    pool: &mut EntityPool,
    classname: &str,
    slot: usize,
    variables: &SpawnVariables,
    time: i32,
    angles: [f64; 3],
    host: &mut dyn MiscSpawnHost,
) -> Result<MiscSpawnEffect, String> {
    for (name, handler) in misc_spawn_handler_table() {
        if name == classname {
            return handler(pool, slot, variables, time, angles, host);
        }
    }
    Err(format!("Unknown misc spawn handler: {classname}"))
}

/// `SpawnContext` in `spawn.ts`: the product, game type, and handler
/// table the dispatch loop runs against.
#[derive(Clone, Debug)]
pub struct SpawnContext {
    pub product: String,
    pub game_type: i32,
    pub handlers: Vec<(&'static str, SpawnHandler)>,
}

impl SpawnContext {
    pub fn new(product: &str, game_type: i32) -> Self {
        Self {
            product: product.to_string(),
            game_type,
            handlers: misc_spawn_handler_table(),
        }
    }

    /// TS `product === "missionpack"`.
    pub fn missionpack(&self) -> bool {
        self.product == "missionpack"
    }
}

/// `spawnEntity` route across the live pool.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveSpawnRoute {
    Item,
    Handler,
    Filtered(SpawnFilter),
    Unknown,
}

/// Live outcome of one `spawnEntity` call.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSpawn {
    pub slot: usize,
    pub classname: Option<String>,
    pub route: LiveSpawnRoute,
}

/// `spawnEntity` (`G_SpawnGEntityFromSpawnVars`/`G_CallSpawn`):
/// spawn, apply fields, filter, then item route, handler route, or
/// warn + free.
pub fn spawn_entity_live(
    pool: &mut EntityPool,
    variables: &SpawnVariables,
    context: &SpawnContext,
    time: i32,
    now: i64,
    host: &mut dyn MiscSpawnHost,
) -> Result<LiveSpawn, String> {
    let slot = pool.spawn(time, now);
    let mut angles = [0.0, 0.0, 0.0];
    for pair in &variables.entries {
        parse_spawn_field(
            &mut pool.entities[slot],
            &pair.key,
            &pair.value,
            &mut angles,
        );
    }
    if let Some(filter) = spawn_filter(variables, context.game_type, context.missionpack()) {
        pool.free(slot, now);
        return Ok(LiveSpawn {
            slot,
            classname: None,
            route: LiveSpawnRoute::Filtered(filter),
        });
    }
    // TS copies s.origin into s.pos.base / r.currentOrigin; origin
    // has no second carrier in Rust (see the module remainder note).
    let classname = pool.entities[slot].classname.clone();
    let Some(classname) = classname else {
        host.warn("G_CallSpawn: NULL classname\n");
        pool.free(slot, now);
        return Ok(LiveSpawn {
            slot,
            classname: None,
            route: LiveSpawnRoute::Unknown,
        });
    };
    if crate::item_list(&context.product)
        .iter()
        .any(|item| item.class_name == Some(classname.as_str()))
    {
        host.spawn_item(pool, slot, &classname, variables, time)?;
        return Ok(LiveSpawn {
            slot,
            classname: Some(classname),
            route: LiveSpawnRoute::Item,
        });
    }
    let handler = context
        .handlers
        .iter()
        .find(|(name, _)| *name == classname.as_str())
        .map(|(_, handler)| *handler);
    match handler {
        Some(handler) => {
            handler(pool, slot, variables, time, angles, host)?;
            Ok(LiveSpawn {
                slot,
                classname: Some(classname),
                route: LiveSpawnRoute::Handler,
            })
        }
        None => {
            host.warn(&format!("{classname} doesn't have a spawn function\n"));
            pool.free(slot, now);
            Ok(LiveSpawn {
                slot,
                classname: Some(classname),
                route: LiveSpawnRoute::Unknown,
            })
        }
    }
}

/// `SpawnReport` in `spawn.ts`, plus the worldspawn plan (TS spawns
/// the world record inline; the Rust kernel returns the plan).
#[derive(Clone, Debug)]
pub struct SpawnMapReport {
    pub world_variables: SpawnVariables,
    pub world: WorldspawnPlan,
    pub outcomes: Vec<LiveSpawn>,
}

/// `spawnEntities`: parse and dispatch the entity blocks. The
/// worldspawn configstrings/cvars ride the [`WorldspawnPlan`]; the
/// world record name/number are written to the reserved slot, as in
/// TS `spawnWorld`.
pub fn spawn_entities(
    text: &str,
    pool: &mut EntityPool,
    context: &SpawnContext,
    start_time: i32,
    motd: &str,
    restarted: i32,
    do_warmup: i32,
    time: i32,
    now: i64,
    host: &mut dyn MiscSpawnHost,
) -> Result<SpawnMapReport, String> {
    let mut parser = SpawnParser::new(text);
    let world_variables = parser
        .next()
        .ok_or_else(|| "SpawnEntities: no entities".to_string())??;
    let world = spawn_world(&world_variables, start_time, motd, restarted, do_warmup)?;
    let world_slot = crate::game_state::ENTITYNUM_WORLD as usize;
    pool.entities[world_slot].number = crate::game_state::ENTITYNUM_WORLD;
    pool.entities[world_slot].classname = Some("worldspawn".to_string());
    let mut outcomes = Vec::new();
    while let Some(next) = parser.next() {
        let variables = next?;
        outcomes.push(spawn_entity_live(
            pool, &variables, context, time, now, host,
        )?);
    }
    Ok(SpawnMapReport {
        world_variables,
        world,
        outcomes,
    })
}
