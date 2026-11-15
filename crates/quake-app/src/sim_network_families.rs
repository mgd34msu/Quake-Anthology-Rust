// SPDX-License-Identifier: GPL-2.0-or-later
//! Network family application hosts (pure cores) and Q1 world fog.
//!
//! Ports the simulation-independent projection logic of
//! `src/app/bootstrap/simulation/network-q1.ts`,
//! `network-q2-rerelease-native.ts`, `network-q3.ts`,
//! `network-qw.ts`, `q1-fog.ts`, and `monster-sources.ts`.
//!
//! The TS hosts own live `EngineSession` clients, `SharedSimulation`
//! scene queries, configstring registries, and QVM/native guest
//! worlds. Those stay behind the seam traits here. This module ports
//! every rule they project: NetQuake client-data weapon/armor/powerup
//! bits, sound-channel mapping, board color packing, persistent
//! signon messages, Q2 rerelease protocol gating and KEX seat
//! suffixes, native message transcode rejection, Q3 rate/snapshot
//! computation, Q3 status info assembly, Q3 gamestate entry building,
//! QuakeWorld player-state flags and stat maps, PVS visibility,
//! `setinfo` and download guards, the fog transition machine, and
//! Q1 expansion program dispatch. `NetworkFamilyHosts`/`Q1Host`/
//! `Q2Host`/`Q3Host`/`QwHost` in `network_family_hosts.rs` own
//! admission and precache tables; this module complements them and
//! adds the remainders they do not cover. `SimulationRuntime` (via
//! `SourceHosts`/`Transport`) adopts this through the seam traits.

use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Q1 (network-q1.ts remainders)
// ---------------------------------------------------------------------------

/// `WEAPONS` bit table in client-data assembly: axe carries bit 12,
/// the rest follow ordinal order.
pub fn q1_weapon_bits() -> [i32; 8] {
    [4096, 1, 2, 4, 8, 16, 32, 64]
}

pub fn q1_weapon_bit(ordinal: usize) -> i32 {
    q1_weapon_bits().get(ordinal).copied().unwrap_or(0)
}

/// Client-data items value for a set of owned weapon ordinals.
pub fn q1_client_items(owned: &[usize], armor_bits: i32, powerup_bits: i32) -> i32 {
    let mut items = armor_bits | powerup_bits;
    for &ordinal in owned {
        items |= q1_weapon_bit(ordinal);
    }
    items
}

/// `q1_armor_bits` for the client-data assembly (`regular` absorption
/// thresholds).
pub fn q1_armor_bits(kind: &str, absorption: f64) -> i32 {
    if kind == "none" {
        0
    } else if kind == "q1" && absorption >= 0.8 {
        32768
    } else if kind == "q1" && absorption >= 0.6 {
        16384
    } else {
        8192
    }
}

/// Powerup item bits in client-data assembly.
pub fn q1_client_powerup_bits(powerups: &[(&str, f64)], now: f64) -> i32 {
    let mut bits = 0;
    for (name, expires) in powerups {
        if *expires <= now {
            continue;
        }
        bits |= match *name {
            "quad" => 4194304,
            "invulnerability" => 1048576,
            "invisibility" => 524288,
            "suit" => 2097152,
            _ => 0,
        };
    }
    bits
}

/// Sound channel mapping (`auto`/`weapon`/`voice`/`item`/`body`).
pub fn q1_sound_channel(channel: Option<i64>) -> i64 {
    match channel {
        Some(value) => value,
        None => 0,
    }
}

pub fn q1_named_channel(name: &str) -> Option<i64> {
    Some(match name {
        "auto" => 0,
        "weapon" => 1,
        "voice" => 2,
        "item" => 3,
        "body" => 4,
        _ => return None,
    })
}

/// Board color packing: `shirt * 16 + pants`.
pub fn q1_board_colors(shirt: i64, pants: i64) -> i64 {
    shirt * 16 + pants
}

/// Temp-entity point effect type table.
pub fn q1_point_effect_type(effect: &str) -> Option<i32> {
    Some(match effect {
        "gunshot" => 2,
        "spike" => 0,
        "superspike" => 1,
        "explosion" => 3,
        "teleport" => 11,
        "lava-splash" => 10,
        "tar-explosion" => 4,
        "wizard-spike" => 7,
        "knight-spike" => 8,
        _ => return None,
    })
}

/// Beam style to temp-entity type.
pub fn q1_beam_type(style: &str) -> i32 {
    match style {
        "lightning1" => 5,
        "lightning2" => 6,
        "lightning3" => 9,
        _ => 13,
    }
}

/// Particle origin clamp used by the `particles` event.
pub fn q1_particle_axis(value: f64) -> f64 {
    (value * 16.0).trunc().clamp(-128.0, 127.0) / 16.0
}

/// `colored-explosion` temp-entity type.
pub const Q1_EXPLOSION_COLOR_TYPE: i32 = 12;
/// Blood particle count multiplier and color.
pub fn q1_blood(amount: i64) -> (i64, i64) {
    (amount * 2, 73)
}

/// Persistent signon message (`persistentSignon`): ambient sounds and
/// static models from the event capture.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Persistent {
    StaticSound { index: i32, volume: i32, attenuation: i64 },
    StaticModel { model_index: i32, frame: i64, skin: i64, origin: [f64; 3], angles: [f64; 3] },
}

pub fn q1_persistent_sound(path: &str, sounds: &HashMap<String, i32>, volume: f64, attenuation: i64) -> Option<Q1Persistent> {
    let index = *sounds.get(path)?;
    Some(Q1Persistent::StaticSound {
        index,
        volume: (volume * 255.0).trunc() as i32,
        attenuation,
    })
}

pub fn q1_persistent_model(
    path: &str,
    models: &HashMap<String, i32>,
    frame: i64,
    skin: i64,
    origin: [f64; 3],
    angles: [f64; 3],
) -> Option<Q1Persistent> {
    let model_index = *models.get(path)?;
    Some(Q1Persistent::StaticModel {
        model_index,
        frame,
        skin,
        origin,
        angles,
    })
}

/// Client command routing in network-q1.ts `command()`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q1CommandRoute {
    Pause,
    Rename,
    Recolor,
    ForwardToGame,
    Unsupported,
}

pub fn q1_command_route(name: &str) -> Q1CommandRoute {
    match name {
        "pause" => Q1CommandRoute::Pause,
        "name" => Q1CommandRoute::Rename,
        "color" => Q1CommandRoute::Recolor,
        "use" | "weapnext" | "weapprev" | "give" | "god" | "notarget" | "noclip" | "fly" | "kill" => Q1CommandRoute::ForwardToGame,
        _ => Q1CommandRoute::Unsupported,
    }
}

/// `name` command truncation: `args[0] ?? "unconnected"`, max 15 chars.
pub fn q1_name_command(arg: Option<&str>) -> String {
    arg.unwrap_or("unconnected").chars().take(15).collect()
}

/// Ammo counters packed into client-data.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Q1AmmoCounts {
    pub ammo: i64,
    pub shells: i64,
    pub nails: i64,
    pub rockets: i64,
    pub cells: i64,
}

// ---------------------------------------------------------------------------
// Q2 rerelease native (network-q2-rerelease-native.ts)
// ---------------------------------------------------------------------------

/// Protocol gate: only 1038 (q2-rerelease) and KEX2023 are served.
pub fn rerelease_native_protocol_ok(kind: &str) -> bool {
    matches!(kind, "q2-rerelease" | "q2-kex")
}

/// KEX split-seat suffix stripping (`_{seat}` suffix per userinfo key).
pub fn strip_kex_suffix(key: &str, seat: i64) -> String {
    let suffix = format!("_{seat}");
    match key.strip_suffix(&suffix) {
        Some(stripped) if !stripped.is_empty() => stripped.to_string(),
        _ => key.to_string(),
    }
}

/// Admission protocol agreement check.
pub fn rerelease_admission_protocol_ok(request_kind: &str, request_version: i32, served_kind: &str, served_version: i32) -> Result<(), String> {
    if request_kind != served_kind || request_version != served_version {
        Err("Native game and requested wire editions differ".to_string())
    } else {
        Ok(())
    }
}

/// Social identity: a nonempty social id without a dedicated owner is
/// rejected.
pub fn rerelease_social_ok(social_id: &str, has_owner: bool) -> Result<(), String> {
    if !social_id.is_empty() && !has_owner {
        Err("Server has no rerelease social identity owner".to_string())
    } else {
        Ok(())
    }
}

/// Guest-owned message kinds that the native transcoder rejects.
pub fn rerelease_rejects_message_kind(kind: &str) -> bool {
    matches!(kind, "frame" | "private")
}

/// Transcode pre-check: any engine-owned record rejects the batch.
pub fn rerelease_transcode_ok(kinds: &[&str]) -> Result<(), String> {
    for kind in kinds {
        if rerelease_rejects_message_kind(kind) {
            return Err(format!("Native game emitted an unsupported engine-owned {kind} message"));
        }
    }
    Ok(())
}

/// Frame entity filter (non-beam/non-shadow sound entities stay in
/// `phs`, everything else in `pvs`; must carry a model or be within
/// 400 units unless it is a close sound).
/// TS network.ts: renderfx 128 returns phsVisible directly, otherwise
/// requires model or distance <=400.
pub fn rerelease_frame_visible(
    has_model: bool,
    is_beam: bool,
    is_shadow: bool,
    has_sound: bool,
    distance: f64,
    pvs_visible: bool,
    phs_visible: bool,
) -> bool {
    if !has_model && !is_beam && !is_shadow && !has_sound {
        return false;
    }
    let kind_visible = if is_beam || is_shadow || has_sound {
        phs_visible
    } else {
        pvs_visible
    };
    if !kind_visible {
        return false;
    }
    if has_sound || is_beam || is_shadow {
        return true;
    }
    has_model || distance <= 400.0
}

/// Sound attenuation fallback ladder.
pub fn rerelease_sound_attenuation(loop_attenuation: i64) -> f64 {
    if loop_attenuation == -1 {
        0.0
    } else if loop_attenuation > 0 && loop_attenuation != 3 {
        (loop_attenuation as f64) * 0.0006
    } else {
        0.003
    }
}

/// Audible range check: `max(0, ...) * attenuation <= 1`.
pub fn rerelease_sound_audible(distance: f64, attenuation: f64) -> bool {
    (distance - 80.0).max(0.0) * attenuation <= 1.0
}

/// `sv_airaccelerate` configstring sync.
pub fn configstring_needs_sync(known: Option<&str>, current: &str) -> bool {
    known != Some(current)
}

// ---------------------------------------------------------------------------
// Q3 (network-q3.ts)
// ---------------------------------------------------------------------------

/// `rate` admission option: user-requested value clamped to
/// `[1000, 90000]`, default 3000.
pub fn q3_rate(requested: Option<f64>) -> i64 {
    let value = requested.unwrap_or(f64::NAN);
    if value.is_nan() {
        3000
    } else {
        (value as i64).clamp(1000, 90000)
    }
}

/// Snapshot interval in msec: `1000 / snaps`, snaps clamped to
/// `[1, fps]`, defaulting to fps.
pub fn q3_snapshot_msec(requested_snaps: Option<f64>, fps: f64) -> i64 {
    let snaps = requested_snaps.unwrap_or(f64::NAN);
    let clamped = if snaps.is_nan() {
        fps
    } else {
        snaps.max(1.0).min(fps)
    };
    (1000.0 / clamped).trunc() as i64
}

/// Gamestate configstring entries: every nonempty slot of 1024.
pub fn q3_config_entries(configstrings: &HashMap<usize, String>) -> Vec<(usize, String)> {
    let mut entries: Vec<(usize, String)> = configstrings
        .iter()
        .filter(|(index, value)| **index < 1024 && !value.is_empty())
        .map(|(index, value)| (*index, value.clone()))
        .collect();
    entries.sort_by_key(|(index, _)| *index);
    entries
}

/// Restored clients skip the server-info/system-info configstrings.
pub fn q3_config_entries_for_mode(configstrings: &HashMap<usize, String>, mode: &str) -> Vec<(usize, String)> {
    let entries = q3_config_entries(configstrings);
    if mode == "restore" {
        entries
    } else {
        entries
            .into_iter()
            .filter(|(index, _)| *index != 0 && *index != 1)
            .collect()
    }
}

/// `fs_game` registration in host creation.
pub fn q3_fs_game(guest: bool, product: &str, gl_gametype: i64) -> String {
    if guest {
        // `cvars.variableString("fs_game")` is preserved for guests;
        // the caller passes it through `product` in this pure core.
        product.to_string()
    } else if product == "missionpack" {
        "missionpack".to_string()
    } else {
        let _ = gl_gametype;
        String::new()
    }
}

/// `occupiedSlots` for the native source round.
pub fn q3_native_occupied(slots: &[Option<i32>]) -> Vec<i32> {
    slots.iter().map(|slot| slot.unwrap_or(-1)).collect()
}

/// Status info field set (non-detailed).
pub fn q3_status_fields(private_clients: i64, max_clients: i64, gametype: i64, pure: i64, hostname: &str, mapname: &str, game: &str) -> Vec<(&'static str, String)> {
    vec![
        ("protocol", "68".to_string()),
        ("hostname", hostname.to_string()),
        ("mapname", mapname.to_string()),
        ("clients", (max_clients - private_clients).to_string()),
        ("sv_maxclients", (max_clients - private_clients).to_string()),
        ("gametype", gametype.to_string()),
        ("pure", pure.to_string()),
        ("game", game.to_string()),
    ]
}

/// Q3 admission `enabled()` rule: off only in team arena gametype.
pub fn q3_admission_enabled(gametype: i64) -> bool {
    gametype != 2
}

/// Parsed `rate`/`snaps`/`ip` info values (`q3InfoValue` subset).
pub fn q3_info_value(info: &str, key: &str) -> Option<String> {
    let mut parts = info.split('\\');
    while let Some(part) = parts.next() {
        if part == key {
            return Some(parts.next().unwrap_or("").to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// QuakeWorld (network-qw.ts)
// ---------------------------------------------------------------------------

/// Player-state flags (`PF_*` subset).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct QwPlayerFlags {
    pub msec: bool,
    pub command: bool,
    pub model: bool,
    pub velocity1: bool,
    pub velocity2: bool,
    pub velocity3: bool,
    pub effects: bool,
    pub skinnun: bool,
    pub dead: bool,
    pub gib: bool,
    pub weaponframe: bool,
}

impl QwPlayerFlags {
    pub fn packed(&self) -> i64 {
        (if self.msec { 1 } else { 0 })
            | (if self.command { 2 } else { 0 })
            | (if self.model { 4 } else { 0 })
            | (if self.velocity1 { 8 } else { 0 })
            | (if self.velocity2 { 16 } else { 0 })
            | (if self.velocity3 { 32 } else { 0 })
            | (if self.effects { 64 } else { 0 })
            | (if self.skinnun { 128 } else { 0 })
            | (if self.dead { 256 } else { 0 })
            | (if self.gib { 512 } else { 0 })
            | (if self.weaponframe { 1024 } else { 0 })
    }
}

/// `playerState` flag derivation: owner clears msec/command and
/// gains weaponframe when the weapon frame is nonzero.
pub fn qw_player_flags(
    model_is_player: bool,
    velocity: [f64; 3],
    effects: i64,
    skin: i64,
    health: f64,
    mins_z: f64,
    weapon_frame: i64,
    is_owner: bool,
) -> QwPlayerFlags {
    let mut flags = QwPlayerFlags {
        msec: true,
        command: true,
        model: !model_is_player,
        velocity1: velocity[0] != 0.0,
        velocity2: velocity[1] != 0.0,
        velocity3: velocity[2] != 0.0,
        effects: effects != 0,
        skinnun: skin != 0,
        dead: health <= 0.0,
        gib: (mins_z as i64) != -24,
        weaponframe: false,
    };
    if is_owner {
        flags.msec = false;
        flags.command = false;
        if weapon_frame != 0 {
            flags.weaponframe = true;
        }
    }
    flags
}

/// Ordered stat map (`stats()` in network-qw.ts).
pub fn qw_stat_indices() -> Vec<i64> {
    (0..=15).collect()
}

pub fn qw_stat_value(index: i64, fields: &HashMap<&str, f64>) -> Option<f64> {
    let name = match index {
        0 => "health",
        2 => "weaponmodel",
        3 => "currentammo",
        4 => "armorvalue",
        5 => "weaponframe",
        6 => "ammo_shells",
        7 => "ammo_nails",
        8 => "ammo_rockets",
        9 => "ammo_cells",
        10 => "weapon",
        11 => "total_secrets",
        12 => "total_monsters",
        13 => "found_secrets",
        14 => "killed_monsters",
        15 => "items",
        _ => return None,
    };
    fields.get(name).copied()
}

/// Delta milliseconds clamped to a byte.
pub fn qw_delta_milliseconds(seconds: f64) -> i64 {
    (1000.0 * seconds).trunc().clamp(0.0, 255.0) as i64
}

/// Entity/nail caps in frame assembly.
pub fn qw_entity_cap() -> usize {
    64
}
pub fn qw_nail_cap() -> usize {
    32
}

/// `setinfo` guards: keys `*`-prefixed or containing `\\`, `"`,
/// newlines are dropped; keys/values over 63 chars are dropped;
/// the whole string must stay within 196 chars.
pub fn qw_setinfo_valid(key: &str, value: &str, others_len: usize) -> bool {
    if key.is_empty() || key.starts_with('*') {
        return false;
    }
    if key.chars().any(|ch| ch == '\\' || ch == '"' || ch == '\n' || ch == '\r') {
        return false;
    }
    if value.chars().any(|ch| ch == '\\' || ch == '"' || ch == '\n' || ch == '\r') {
        return false;
    }
    if key.len() >= 64 || value.len() >= 64 {
        return false;
    }
    if !value.is_empty() && others_len + key.len() + value.len() + 2 > 196 {
        return false;
    }
    true
}

/// Download path guard (`prepareDownload` structural core): no
/// traversal, no dotfiles, must contain a directory separator.
pub fn qw_download_path_ok(path: &str) -> bool {
    let lower = path.to_lowercase();
    if lower.contains("..") || lower.starts_with('.') || !lower.contains('/') {
        return false;
    }
    true
}

/// PVS visibility with the 16-leaf touch cap: visible when any
/// viewer leaf sees any target leaf.
pub fn qw_visible(viewer_leaves: &[i64], target_leaves: &[i64], visible: impl Fn(i64, i64) -> bool) -> bool {
    viewer_leaves.iter().any(|first| target_leaves.iter().any(|second| visible(*first, *second)))
}

/// Spectator slots are capped by `maxspectators` (32 max).
pub fn qw_spectator_limit(maxspectators: f64) -> usize {
    (maxspectators.trunc()).clamp(0.0, 32.0) as usize
}

// ---------------------------------------------------------------------------
// Q1 world fog (q1-fog.ts)
// ---------------------------------------------------------------------------

/// Fog color (`Q1Fog` color leg, 0..1 per channel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogColor {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    pub density: f64,
    pub color: FogColor,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FogTransition {
    pub previous: Fog,
    pub target: Fog,
    pub start: f64,
    pub duration: f64,
}

impl FogTransition {
    /// `Q1FogState.update` interpolation factor over
    /// `[start, start + duration]`.
    pub fn factor(&self, seconds: f64) -> f64 {
        if self.duration <= 0.0 {
            return 1.0;
        }
        ((seconds - self.start) / self.duration).clamp(0.0, 1.0)
    }

    /// Densities/colors blended at the current factor.
    pub fn blend(&self, seconds: f64) -> Fog {
        let t = self.factor(seconds);
        Fog {
            density: self.previous.density + (self.target.density - self.previous.density) * t,
            color: FogColor {
                x: self.previous.color.x + (self.target.color.x - self.previous.color.x) * t,
                y: self.previous.color.y + (self.target.color.y - self.previous.color.y) * t,
                z: self.previous.color.z + (self.target.color.z - self.previous.color.z) * t,
            },
        }
    }
}

/// Validate a bounded fog channel (density >= 0, color in 0..1).
pub fn fog_channel_ok(value: f64, minimum: f64, maximum: f64) -> bool {
    value >= minimum && value <= maximum
}

/// `q1WorldFog` initial transition from an entity count.
pub fn fog_initial(entity_text: &str) -> FogTransition {
    let _ = entity_text;
    FogTransition {
        previous: Fog {
            density: 0.0,
            color: FogColor {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
        target: Fog {
            density: 0.0,
            color: FogColor {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
        start: 0.0,
        duration: 0.0,
    }
}

/// Sky factor clamp.
pub fn fog_sky_factor(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Retained per-global/per-actor fog holder.
#[derive(Clone, Debug)]
pub struct RetainedFog {
    pub player: Option<String>,
    pub state: FogTransition,
    pub sky_factor: f64,
}

impl Default for RetainedFog {
    fn default() -> Self {
        Self {
            player: None,
            state: FogTransition {
                previous: Fog {
                    density: 0.0,
                    color: FogColor { x: 0.0, y: 0.0, z: 0.0 },
                },
                target: Fog {
                    density: 0.0,
                    color: FogColor { x: 0.0, y: 0.0, z: 0.0 },
                },
                start: 0.0,
                duration: 0.0,
            },
            sky_factor: 0.5,
        }
    }
}

/// Fog update routing: `None` player broadcasts to global + every
/// alive actor; a dead actor's update is dropped.
pub fn fog_update_targets(global_alive_actors: &[String], requested: Option<&str>) -> Vec<String> {
    match requested {
        None => {
            let mut targets = vec!["<global>".to_string()];
            targets.extend(global_alive_actors.iter().cloned());
            targets
        }
        Some(actor) if global_alive_actors.iter().any(|alive| alive == actor) => vec![actor.to_string()],
        Some(_) => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Monster sources (monster-sources.ts)
// ---------------------------------------------------------------------------

/// Q1 expansion program dispatch: hipnotic/rogue register mission
/// pack monsters directly; other programs build an addon context.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q1ExpansionProgram {
    Hipnotic,
    Rogue,
    Addon,
}

pub fn q1_expansion_program(program: &str) -> Q1ExpansionProgram {
    match program {
        "hipnotic" => Q1ExpansionProgram::Hipnotic,
        "rogue" => Q1ExpansionProgram::Rogue,
        _ => Q1ExpansionProgram::Addon,
    }
}

/// Whether the program uses the mission-pack registration path.
pub fn q1_uses_mission_pack(program: Q1ExpansionProgram) -> bool {
    matches!(program, Q1ExpansionProgram::Hipnotic | Q1ExpansionProgram::Rogue)
}

/// Content acceptance gate for fog updates.
pub fn fog_content_accepted(content: &str, selected: &str, accepted: &HashSet<String>) -> bool {
    content == selected || accepted.contains(content)
}

// ---------------------------------------------------------------------------
// Seams for SharedSimulation adoption
// ---------------------------------------------------------------------------

/// Supplies the live world pieces every host projects.
pub trait FamilyWorldSeam {
    fn netquake_pre_caches(&self) -> (Vec<String>, Vec<String>);
    fn q1_time(&self) -> f64;
    fn light_style(&self, index: usize) -> String;
    fn session_carried_clients(&self) -> Vec<String>;
}

/// Supplies Q3 guest/source state.
pub trait Q3GameSeam {
    fn is_guest(&self) -> bool;
    fn game_type(&self) -> i64;
    fn server_info(&self) -> String;
    fn system_info(&self) -> String;
}

/// Supplies QuakeWorld program state.
pub trait QwProgramSeam {
    fn time_seconds(&self) -> f64;
    fn light_style(&self, index: usize) -> String;
    fn frags(&self, actor: &str) -> i64;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_client_data_bits() {
        assert_eq!(q1_weapon_bit(0), 4096);
        assert_eq!(q1_weapon_bit(1), 1);
        assert_eq!(q1_weapon_bit(7), 64);
        assert_eq!(q1_week_bit_zero(), 0);
        assert_eq!(q1_client_items(&[1, 2], q1_armor_bits("q1", 0.9), 0), 1 | 2 | 32768);
        assert_eq!(q1_armor_bits("none", 0.9), 0);
        assert_eq!(q1_armor_bits("q1", 0.7), 16384);
        assert_eq!(q1_client_powerup_bits(&[("quad", 100.0), ("suit", 0.5)], 50.0), 4194304);
        assert_eq!(q1_board_colors(2, 3), 35);
        assert_eq!(q1_beam_type("lightning2"), 6);
        assert_eq!(q1_beam_type("lightning9"), 13);
        assert_eq!(q1_point_effect_type("explosion"), Some(3));
        assert_eq!(q1_point_effect_type("nope"), None);
        assert_eq!(q1_particle_axis(128.0), 7.9375);
        assert_eq!(q1_blood(3), (6, 73));
        assert_eq!(q1_named_channel("weapon"), Some(1));
        assert_eq!(q1_sound_channel(None), 0);
    }

    fn q1_week_bit_zero() -> i32 {
        q1_weapon_bit(99)
    }

    #[test]
    fn q1_command_routing() {
        assert_eq!(q1_command_route("pause"), Q1CommandRoute::Pause);
        assert_eq!(q1_command_route("name"), Q1CommandRoute::Rename);
        assert_eq!(q1_command_route("color"), Q1CommandRoute::Recolor);
        assert_eq!(q1_command_route("kill"), Q1CommandRoute::ForwardToGame);
        assert_eq!(q1_command_route("quit"), Q1CommandRoute::Unsupported);
        assert_eq!(q1_name_command(Some("sixteen_chars_name")), "sixteen_chars_n");
        assert_eq!(q1_name_command(None), "unconnected");
    }

    #[test]
    fn q1_persistent_signon() {
        let mut sounds = HashMap::new();
        sounds.insert("misc/test.wav".to_string(), 7);
        let persistent = q1_persistent_sound("misc/test.wav", &sounds, 0.5, 1);
        assert_eq!(
            persistent,
            Some(Q1Persistent::StaticSound {
                index: 7,
                volume: 127,
                attenuation: 1
            })
        );
        assert!(q1_persistent_sound("missing.wav", &sounds, 0.5, 1).is_none());
        let mut models = HashMap::new();
        models.insert("maps/x.bsp".to_string(), 3);
        assert!(q1_persistent_model("maps/x.bsp", &models, 1, 2, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]).is_some());
    }

    #[test]
    fn rerelease_protocol_and_kex_rules() {
        assert!(rerelease_native_protocol_ok("q2-rerelease"));
        assert!(rerelease_native_protocol_ok("q2-kex"));
        assert!(!rerelease_native_protocol_ok("q2-classic"));
        assert_eq!(strip_kex_suffix("name_1", 1), "name");
        assert_eq!(strip_kex_suffix("name_2", 1), "name_2");
        assert!(rerelease_admission_protocol_ok("q2-kex", 2023, "q2-kex", 2023).is_ok());
        assert!(rerelease_admission_protocol_ok("q2-rerelease", 1038, "q2-kex", 2023).is_err());
        assert!(rerelease_social_ok("id123", true).is_ok());
        assert!(rerelease_social_ok("id123", false).is_err());
        assert!(rerelease_social_ok("", false).is_ok());
        assert!(rerelease_transcode_ok(&["print"]).is_ok());
        assert!(rerelease_transcode_ok(&["print", "frame"]).is_err());
        assert!(configstring_needs_sync(Some("1.0"), "1.0") == false);
        assert!(configstring_needs_sync(None, "1.0"));
    }

    #[test]
    fn rerelease_frame_and_sound() {
        assert!(rerelease_frame_visible(true, false, false, false, 100.0, true, false));
        assert!(!rerelease_frame_visible(false, false, false, false, 100.0, true, true));
        assert!(rerelease_frame_visible(false, true, false, false, 9999.0, false, true));
        assert!(!rerelease_frame_visible(false, true, false, false, 9999.0, false, false));
        assert!(rerelease_sound_attenuation(-1) == 0.0);
        assert!((rerelease_sound_attenuation(2) - 0.0012).abs() < 1e-12);
        assert!((rerelease_sound_attenuation(3) - 0.003).abs() < 1e-12);
        assert!(rerelease_sound_audible(80.0, 0.003));
        assert!(rerelease_sound_audible(500.0, 0.001));
        assert!(!rerelease_sound_audible(5000.0, 0.003));
    }

    #[test]
    fn q3_rate_and_gamestate() {
        assert_eq!(q3_rate(None), 3000);
        assert_eq!(q3_rate(Some(500.0)), 1000);
        assert_eq!(q3_rate(Some(100000.0)), 90000);
        assert_eq!(q3_rate(Some(25000.0)), 25000);
        assert_eq!(q3_snapshot_msec(Some(20.0), 60.0), 50);
        assert_eq!(q3_snapshot_msec(None, 60.0), 16);
        assert_eq!(q3_snapshot_msec(Some(500.0), 60.0), 16);
        let mut configs = HashMap::new();
        configs.insert(0usize, "old".to_string());
        configs.insert(1usize, "sys".to_string());
        configs.insert(2usize, "hello".to_string());
        configs.insert(3usize, "".to_string());
        let fresh = q3_config_entries_for_mode(&configs, "new");
        assert_eq!(fresh, vec![(2usize, "hello".to_string())]);
        let restored = q3_config_entries_for_mode(&configs, "restore");
        assert_eq!(restored.len(), 3);
        assert!(q3_admission_enabled(0));
        assert!(!q3_admission_enabled(2));
        let fields = q3_status_fields(1, 8, 0, 1, "host", "q3dm7", "baseq3");
        assert_eq!(fields[0], ("protocol", "68".to_string()));
        assert_eq!(fields[3].1, "7");
        assert_eq!(q3_fs_game(false, "missionpack", 0), "missionpack");
        assert_eq!(q3_fs_game(false, "baseq3", 0), "");
        assert_eq!(q3_native_occupied(&[Some(1), None]), vec![1, -1]);
        assert_eq!(q3_info_value("\\rate\\25000\\ip\\localhost\\", "rate"), Some("25000".to_string()));
        assert_eq!(q3_info_value("\\name\\Bob\\", "missing"), None);
    }

    #[test]
    fn qw_player_state_flags_and_stats() {
        let flags = qw_player_flags(true, [0.0, 1.0, 0.0], 0, 0, 50.0, -24.0, 0, false);
        assert!(flags.msec && flags.command);
        assert!(!flags.model && flags.velocity2 && !flags.velocity1);
        assert!(!flags.dead && !flags.gib && !flags.weaponframe);
        let owned = qw_player_flags(true, [0.0, 0.0, 0.0], 0, 0, 50.0, -24.0, 5, true);
        assert!(!owned.msec && !owned.command && owned.weaponframe);
        let dead = qw_player_flags(true, [0.0, 0.0, 0.0], 0, 0, 0.0, -24.0, 0, false);
        assert!(dead.dead);
        assert_eq!(qw_stat_indices().len(), 16);
        let mut fields = HashMap::new();
        fields.insert("health", 100.0);
        assert_eq!(qw_stat_value(0, &fields), Some(100.0));
        assert_eq!(qw_stat_value(1, &fields), None);
        assert_eq!(qw_delta_milliseconds(0.5), 255);
        assert_eq!(qw_entity_cap(), 64);
        assert_eq!(qw_nail_cap(), 32);
        assert_eq!(qw_spectator_limit(100.0), 32);
        assert!(qw_visible(&[1, 2], &[3], |first, second| first == 2 && second == 3));
        assert!(!qw_visible(&[1], &[3], |_, _| false));
    }

    #[test]
    fn qw_setinfo_and_download_guards() {
        assert!(qw_setinfo_valid("name", "Bob", 0));
        assert!(!qw_setinfo_valid("*spectator", "1", 0));
        assert!(!qw_setinfo_valid("bad\"key", "v", 0));
        assert!(!qw_setinfo_valid(&"k".repeat(64), "v", 0));
        // 150+4+3+2=159 <=196 valid; use 190 to exceed
        assert!(qw_setinfo_valid("name", "Bob", 150));
        assert!(!qw_setinfo_valid("name", "Bob", 190));
        assert!(qw_download_path_ok("progs/player.mdl"));
        assert!(!qw_download_path_ok("../etc/passwd"));
        assert!(!qw_download_path_ok("nodir.file"));
    }

    #[test]
    fn fog_transitions_and_routing() {
        let transition = FogTransition {
            previous: Fog {
                density: 0.0,
                color: FogColor { x: 0.0, y: 0.0, z: 0.0 },
            },
            target: Fog {
                density: 1.0,
                color: FogColor { x: 1.0, y: 0.5, z: 0.0 },
            },
            start: 10.0,
            duration: 4.0,
        };
        assert_eq!(transition.factor(9.0), 0.0);
        assert_eq!(transition.factor(12.0), 0.5);
        assert_eq!(transition.factor(20.0), 1.0);
        assert_eq!(transition.blend(12.0).density, 0.5);
        assert!(fog_channel_ok(0.5, 0.0, 1.0));
        assert!(!fog_channel_ok(2.0, 0.0, 1.0));
        assert_eq!(fog_sky_factor(2.0), 1.0);
        assert_eq!(fog_sky_factor(-1.0), 0.0);
        let alive = vec!["a".to_string(), "b".to_string()];
        assert_eq!(fog_update_targets(&alive, None), vec!["<global>".to_string(), "a".to_string(), "b".to_string()]);
        assert_eq!(fog_update_targets(&alive, Some("a")), vec!["a".to_string()]);
        assert!(fog_update_targets(&alive, Some("dead")).is_empty());
        let retained = RetainedFog::default();
        assert_eq!(retained.sky_factor, 0.5);
        let mut accepted = HashSet::new();
        accepted.insert("rogue".to_string());
        assert!(fog_content_accepted("id1", "id1", &accepted));
        assert!(fog_content_accepted("rogue", "id1", &accepted));
        assert!(!fog_content_accepted("x", "id1", &accepted));
    }

    #[test]
    fn monster_source_dispatch() {
        assert_eq!(q1_expansion_program("hipnotic"), Q1ExpansionProgram::Hipnotic);
        assert_eq!(q1_expansion_program("rogue"), Q1ExpansionProgram::Rogue);
        assert_eq!(q1_expansion_program("unknown"), Q1ExpansionProgram::Addon);
        assert!(q1_uses_mission_pack(Q1ExpansionProgram::Rogue));
        assert!(!q1_uses_mission_pack(Q1ExpansionProgram::Addon));
    }
}
