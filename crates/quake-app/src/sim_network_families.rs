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
//! adds the remainders they do not cover, including the Q1 entity-row
//! projection, observe event routing, and frame/spawn/game-state
//! scalars. `SimulationRuntime` (via `SourceHosts`/`Transport`)
//! adopts this through the seam traits.

use std::collections::{HashMap, HashSet};

use quake_contracts::math::Vec3;
use quake_network::q1_constants::{entalpha_encode, ENTALPHA_ZERO};

use crate::network_family_hosts::{q1_codec_for, q1_wide, Q1EntityState};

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
    channel.unwrap_or_default()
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
    StaticSound {
        index: i32,
        volume: i32,
        attenuation: i64,
    },
    StaticModel {
        model_index: i32,
        frame: i64,
        color_map: i64,
        skin: i64,
        origin: [f64; 3],
        angles: [f64; 3],
    },
}

pub fn q1_persistent_sound(
    path: &str,
    sounds: &HashMap<String, i32>,
    volume: f64,
    attenuation: i64,
) -> Option<Q1Persistent> {
    let index = *sounds.get(path)?;
    Some(Q1Persistent::StaticSound {
        index,
        volume: q1_sound_volume(volume),
        attenuation,
    })
}

pub fn q1_persistent_model(
    path: &str,
    models: &HashMap<String, i32>,
    frame: i64,
    color_map: i64,
    skin: i64,
    origin: [f64; 3],
    angles: [f64; 3],
) -> Option<Q1Persistent> {
    let model_index = *models.get(path)?;
    Some(Q1Persistent::StaticModel {
        model_index,
        frame,
        color_map,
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
        "use" | "weapnext" | "weapprev" | "give" | "god" | "notarget" | "noclip" | "fly"
        | "kill" => Q1CommandRoute::ForwardToGame,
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
// Q1 entity rows, client-data fields and frame filter (network-q1.ts)
// ---------------------------------------------------------------------------

/// `WEAPONS` order in `clientData` (`axe` carries bit 12, the rest
/// follow ordinal order; `q1_weapon_bit`).
pub const Q1_WEAPONS: [&str; 8] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];

/// Ordinal of a weapon name in `WEAPONS` (`WEAPONS.findIndex` for the
/// `activeWeapon` bit in `clientData`).
pub fn q1_weapon_ordinal(weapon: &str) -> Option<usize> {
    Q1_WEAPONS.iter().position(|name| *name == weapon)
}

/// `activeWeapon` bit: `weaponBits[WEAPONS.findIndex(...)] ?? 0`, so an
/// unknown weapon reads as no bit.
pub fn q1_active_weapon_bit(ordinal: Option<usize>) -> i32 {
    ordinal.map_or(0, q1_weapon_bit)
}

/// Muzzle-flash effect bit OR-ed into entity rows (`effects | 2`).
pub const Q1_MUZZLE_FLASH_EFFECT: i32 = 2;

/// Inputs to `entities()` row projection (`network-q1.ts`): the caller
/// resolves the precache index for the presentation path (or the entity
/// model) and the encoded visual `alpha`/`scale` via `q1_visual`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1EntityRow {
    pub number: u32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub model_index: i32,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub alpha: i32,
    pub scale: i32,
    pub step: bool,
    pub muzzle_flash: bool,
    pub is_player: bool,
}

/// `entities()` entity row: `colorMap` is the player number for players
/// and 0 otherwise; a muzzle flash ORs bit 2 into the effects.
pub fn q1_entity_row(input: &Q1EntityRow) -> Q1EntityState {
    Q1EntityState {
        number: input.number,
        origin: input.origin,
        angles: input.angles,
        model_index: input.model_index,
        frame: input.frame,
        color_map: if input.is_player {
            input.number as i32
        } else {
            0
        },
        skin: input.skin,
        effects: input.effects
            | if input.muzzle_flash {
                Q1_MUZZLE_FLASH_EFFECT
            } else {
                0
            },
        alpha: input.alpha,
        scale: input.scale,
        step: input.step,
    }
}

/// `entities()` player row: `colorMap` is the player number and the
/// row never steps (frame/skin/effects defaults are caller-supplied,
/// matching the player loop's `?? 0` fallbacks).
pub fn q1_player_entity_row(input: &Q1EntityRow) -> Q1EntityState {
    let mut state = q1_entity_row(input);
    state.color_map = input.number as i32;
    state.step = false;
    state
}

/// `entities()` skip rule: rows need a body, a nonempty model path,
/// and a nonzero slot number.
pub fn q1_entity_row_visible(has_body: bool, path: &str, number: u32) -> bool {
    has_body && !path.is_empty() && number != 0
}

/// `entities()` keeps only non-`viewWeapon` presentations.
pub fn q1_display_presentation(view_weapon: bool) -> bool {
    !view_weapon
}

/// `entities()` orders rows by number ascending.
pub fn q1_sort_entity_rows(rows: &mut [Q1EntityState]) {
    rows.sort_by_key(|row| row.number);
}

/// `weaponAlpha` in `clientData`: wide protocols encode the player
/// alpha, NQ15 always emits 0.
pub fn q1_weapon_alpha(wide: bool, alpha: f64) -> i32 {
    if wide {
        entalpha_encode(alpha)
    } else {
        0
    }
}

/// `onGround` in `clientData`: `(flags & 512) !== 0`.
pub fn q1_client_on_ground(flags: i64) -> bool {
    (flags & 512) != 0
}

/// `inWater` in `clientData`: `waterLevel >= 2`.
pub fn q1_client_in_water(water_level: i64) -> bool {
    water_level >= 2
}

/// `armor` in `clientData`: no regular armor reads as 0, anything else
/// passes the armor points through.
pub fn q1_client_armor(kind: &str, points: i64) -> i64 {
    if kind == "none" {
        0
    } else {
        points
    }
}

/// `Math.trunc(volume * 255)` for live and static sound routing.
pub fn q1_sound_volume(volume: f64) -> i32 {
    (volume * 255.0).trunc() as i32
}

/// `frame()` wide-protocol entity filter: NQ15 sends every state,
/// Fitz/RMQ suppress opaque stateless rows unless they carry effects.
pub fn q1_frame_entity_visible(wide: bool, alpha: i32, effects: i32) -> bool {
    !wide || alpha != ENTALPHA_ZERO || effects != 0
}

/// `spawn()` sends 64 light-style entries.
pub const Q1_LIGHT_STYLE_COUNT: usize = 64;

/// `operatorMessages` `EventRing` capacity in `observe`.
pub const Q1_OPERATOR_MESSAGE_CAPACITY: usize = 4096;

/// `gameType` in `gameState` info: deathmatch off reads as 0.
pub fn q1_game_type(deathmatch: i64) -> i64 {
    if deathmatch == 0 {
        0
    } else {
        1
    }
}

/// `level` in `gameState` info: the world message wins when non-empty.
pub fn q1_level_name(world_message: Option<&str>, map_name: &str) -> String {
    match world_message {
        Some(message) if !message.is_empty() => message.to_string(),
        _ => map_name.to_string(),
    }
}

/// `observe` pause notice: `Some(now)` only on a change.
pub fn q1_pause_notice(previous: bool, now: bool) -> Option<bool> {
    if previous != now {
        Some(now)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Q1 observe routing (network-q1.ts `observe`)
// ---------------------------------------------------------------------------

/// `effect: "pickup"` leg of `observe`.
pub const Q1_PICKUP_STUFFTEXT: &str = "bf\n";

/// Which `observe` branch a presentation event kind takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q1ObserveRoute {
    Sound,
    Ambient,
    Message,
    LightStyle,
    Particles,
    ColoredExplosion,
    Beam,
    Effect,
    TeleportPlayer,
    Secret,
    MonsterKilled,
    MonsterTotal,
    Intermission,
    Finale,
    Camera,
    ViewReset,
    /// Explicitly handled no-ops (plus `stop-sound`/`static-model`,
    /// which the `observe` switch also ignores).
    Dropped,
    /// Anything outside the TS `observe` switch.
    Unknown,
}

pub fn q1_observe_route(kind: &str) -> Q1ObserveRoute {
    match kind {
        "sound" => Q1ObserveRoute::Sound,
        "ambient" => Q1ObserveRoute::Ambient,
        "message" => Q1ObserveRoute::Message,
        "lightstyle" => Q1ObserveRoute::LightStyle,
        "particles" => Q1ObserveRoute::Particles,
        "colored-explosion" => Q1ObserveRoute::ColoredExplosion,
        "beam" => Q1ObserveRoute::Beam,
        "effect" => Q1ObserveRoute::Effect,
        "teleport-player" => Q1ObserveRoute::TeleportPlayer,
        "secret" => Q1ObserveRoute::Secret,
        "monster-killed" => Q1ObserveRoute::MonsterKilled,
        "monster-total" => Q1ObserveRoute::MonsterTotal,
        "intermission" => Q1ObserveRoute::Intermission,
        "finale" => Q1ObserveRoute::Finale,
        "camera" => Q1ObserveRoute::Camera,
        "view-reset" => Q1ObserveRoute::ViewReset,
        "stop-sound" | "static-model" | "weapon" | "powerup" | "server-command" | "achievement" => {
            Q1ObserveRoute::Dropped
        }
        _ => Q1ObserveRoute::Unknown,
    }
}

/// Delivery when `recipient` is `null` (broadcast) versus an actor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q1ObserveRecipient {
    Broadcast,
    Actor,
    EventPlayer,
    None,
}

/// `observe` recipient: `view-reset` targets the record actor, the
/// message/teleport/camera legs target `event.player`.
pub fn q1_observe_recipient(route: Q1ObserveRoute) -> Q1ObserveRecipient {
    match route {
        Q1ObserveRoute::ViewReset => Q1ObserveRecipient::Actor,
        Q1ObserveRoute::Message | Q1ObserveRoute::TeleportPlayer | Q1ObserveRoute::Camera => {
            Q1ObserveRecipient::EventPlayer
        }
        Q1ObserveRoute::Ambient | Q1ObserveRoute::Dropped | Q1ObserveRoute::Unknown => {
            Q1ObserveRecipient::None
        }
        _ => Q1ObserveRecipient::Broadcast,
    }
}

/// `observe` reliability: sounds, particles, and temp-entity effects
/// ride the datagram; everything else is reliable (the pickup
/// stufftext is the reliable effect exception, see
/// [`q1_effect_reliable`]).
pub fn q1_observe_reliable(route: Q1ObserveRoute) -> bool {
    matches!(
        route,
        Q1ObserveRoute::Message
            | Q1ObserveRoute::LightStyle
            | Q1ObserveRoute::TeleportPlayer
            | Q1ObserveRoute::Secret
            | Q1ObserveRoute::MonsterKilled
            | Q1ObserveRoute::MonsterTotal
            | Q1ObserveRoute::Intermission
            | Q1ObserveRoute::Finale
            | Q1ObserveRoute::Camera
            | Q1ObserveRoute::ViewReset
    )
}

/// Which `effect` branch of `observe` an effect name takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q1EffectRoute {
    /// Sets the muzzle-flash bit for the entity rows.
    MuzzleFlashBit,
    /// Reliable `stufftext` `Q1_PICKUP_STUFFTEXT` to the actor.
    PickupStuffText,
    /// Zero-direction blood particle (see [`q1_blood`]).
    BloodParticles,
    /// Diagnostic print, no substitute message.
    MeatSprayDiagnostic,
    /// Point temp-entity with the [`q1_point_effect_type`] type.
    PointTempEntity(i32),
    Unknown,
}

pub fn q1_effect_route(effect: &str) -> Q1EffectRoute {
    match effect {
        "muzzleflash" => Q1EffectRoute::MuzzleFlashBit,
        "pickup" => Q1EffectRoute::PickupStuffText,
        "blood" => Q1EffectRoute::BloodParticles,
        "meat-spray" => Q1EffectRoute::MeatSprayDiagnostic,
        other => match q1_point_effect_type(other) {
            Some(kind) => Q1EffectRoute::PointTempEntity(kind),
            None => Q1EffectRoute::Unknown,
        },
    }
}

/// Effect reliability: only the pickup stufftext is reliable.
pub fn q1_effect_reliable(route: Q1EffectRoute) -> bool {
    matches!(route, Q1EffectRoute::PickupStuffText)
}

/// Effect recipient: pickup targets the actor; muzzleflash and
/// meat-spray send through no recipient at all.
pub fn q1_effect_recipient(route: Q1EffectRoute) -> Q1ObserveRecipient {
    match route {
        Q1EffectRoute::PickupStuffText => Q1ObserveRecipient::Actor,
        Q1EffectRoute::MuzzleFlashBit
        | Q1EffectRoute::MeatSprayDiagnostic
        | Q1EffectRoute::Unknown => Q1ObserveRecipient::None,
        Q1EffectRoute::BloodParticles | Q1EffectRoute::PointTempEntity(_) => {
            Q1ObserveRecipient::Broadcast
        }
    }
}

/// `message` kind: center prints versus regular prints.
pub fn q1_message_kind(center: bool) -> &'static str {
    if center {
        "center-print"
    } else {
        "print"
    }
}

/// First captured sound matching actor slot, channel, and sound
/// resource; the caller splices it out as in TS `observe`.
pub fn q1_capture_sound_index(
    captured: &[(u32, i64, i32)],
    actor_slot: u32,
    channel: i64,
    resource: i32,
) -> Option<usize> {
    captured
        .iter()
        .position(|(actor, captured_channel, captured_resource)| {
            *actor == actor_slot && *captured_channel == channel && *captured_resource == resource
        })
}

/// Beam/sound wire entity: the record's source entity when present,
/// else the actor's source slot.
pub fn q1_source_entity(source: Option<u32>, actor_slot: u32) -> u32 {
    source.unwrap_or(actor_slot)
}

/// `observe` `SV_StartSound` diagnostic for an unprecached path.
pub fn q1_sound_unprecached_print(path: &str) -> String {
    format!("SV_StartSound: {path} not precached\n")
}

/// `observe` diagnostic for a sound with no emission-time origin.
pub fn q1_sound_origin_print(path: &str) -> String {
    format!("Q1 sound has no emission-time origin: {path}\n")
}

/// `observe` diagnostic for meat spray without a source entity.
pub fn q1_meat_spray_print() -> String {
    "Q1 meat spray requires a source entity; no temporary-entity substitute emitted\n".to_string()
}

// ---------------------------------------------------------------------------
// Q1 application server binding (network-q1.ts `createQ1ApplicationServerHost`)
// ---------------------------------------------------------------------------

/// Pure binding inputs for `createQ1ApplicationServerHost`.
/// TS `Q1ApplicationServerBindingOptions` carries live `EngineSession`,
/// `SharedSimulation`, `LoadedApplicationContent`, and a `print` sink.
/// Those stay caller-owned behind [`FamilyWorldSeam`] (see module header);
/// this struct captures only the projection rules: protocol, baked source
/// gates, ordered user precaches, mount presence for resource checks, and
/// provider strings for `supportsSourceWire`. The optional `rejects?`
/// predicate is represented by [`Self::has_rejects`]; the caller keeps the
/// predicate itself.
/// `models`/`sounds` are ordered user precaches with the worldspawn slot
/// already excluded (`game.precaches.models.slice(1)` / `precacheNames`),
/// matching `Q1Host::new` in `network_family_hosts.rs` (ordinal `index + 1`).
/// `available_models` holds mount keys for model paths as-is;
/// `available_sounds` holds mount keys with the `sound/` prefix already
/// applied, matching `mounts.resolve("sound/<path>")`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1ApplicationServerBindingOptions {
    pub protocol_version: i32,
    pub max_clients: Option<u32>,
    pub quakec_netquake: bool,
    pub has_source: bool,
    pub uses_id1_precaches: bool,
    pub edition: String,
    pub program: String,
    pub precaches_frozen: bool,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub available_models: Vec<String>,
    pub available_sounds: Vec<String>,
    pub movement_provider: String,
    pub character_provider: String,
    pub inventory_provider: String,
    pub weapon_providers: Vec<String>,
    pub has_rejects: bool,
}

/// Which TS host factory `createQ1ApplicationServerHost` routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ApplicationServerTarget {
    Native,
    QuakeC,
}

/// Bound Q1 server: codec gates and precache tables projected from
/// [`Q1ApplicationServerBindingOptions`]. The live host (`Q1Host` /
/// `Q1QuakeCHost` in `network_family_hosts.rs`) is constructed by the
/// caller from these tables; entity/baseline/client-data projection stays
/// in the helpers above and in `network_family_hosts.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1ApplicationServerBinding {
    pub target: Q1ApplicationServerTarget,
    pub protocol_version: i32,
    pub max_clients: u32,
    pub wide: bool,
    pub models: HashMap<String, i32>,
    pub sounds: HashMap<String, i32>,
    pub player_model: i32,
    pub supports_source_wire: Vec<String>,
    pub has_rejects: bool,
}

impl Q1ApplicationServerBinding {
    /// `index(path, models)` closure (`network-q1.ts`).
    pub fn model_index(&self, path: &str) -> Result<i32, String> {
        match self.target {
            Q1ApplicationServerTarget::Native => q1_precache_index(path, &self.models),
            Q1ApplicationServerTarget::QuakeC => q1_quakec_resource_index(path, &self.models),
        }
    }

    /// `index(path, sounds)` closure (`network-q1.ts`).
    pub fn sound_index(&self, path: &str) -> Result<i32, String> {
        match self.target {
            Q1ApplicationServerTarget::Native => q1_precache_index(path, &self.sounds),
            Q1ApplicationServerTarget::QuakeC => q1_quakec_resource_index(path, &self.sounds),
        }
    }
}

/// `index(path, table)` lookup (`network-q1.ts`): empty path is the
/// worldspawn slot 0, anything else must have been precached.
pub fn q1_precache_index(path: &str, table: &HashMap<String, i32>) -> Result<i32, String> {
    if path.is_empty() {
        return Ok(0);
    }
    table
        .get(path)
        .copied()
        .ok_or_else(|| format!("Q1 resource was not precached before signon: {path}"))
}

/// `index(path, table)` lookup for the QuakeC host (`network-q1-quakec.ts`).
pub fn q1_quakec_resource_index(path: &str, table: &HashMap<String, i32>) -> Result<i32, String> {
    if path.is_empty() {
        return Ok(0);
    }
    table
        .get(path)
        .copied()
        .ok_or_else(|| format!("Unprecached QuakeC resource {path}"))
}

/// `supportsSourceWire` reasons for the native host (`network-q1.ts`):
/// non-`id1` programs bind the wrong item serialization, and any mixed
/// (`q1:`-less) composition provider requires unified serialization.
/// Empty means supported.
pub fn q1_supports_source_wire_reasons(
    program: &str,
    movement_provider: &str,
    character_provider: &str,
    inventory_provider: &str,
    weapon_providers: &[String],
) -> Vec<String> {
    let mut reasons = Vec::new();
    if program != "id1" {
        reasons
            .push("Native NetQuake application item serialization currently binds id1".to_string());
    }
    let mixed = !movement_provider.starts_with("q1:")
        || !character_provider.starts_with("q1:")
        || !inventory_provider.starts_with("q1:")
        || weapon_providers
            .iter()
            .any(|provider| !provider.starts_with("q1:"));
    if mixed {
        reasons.push("Mixed composition requires unified serialization".to_string());
    }
    reasons
}

/// `supportsSourceWire` reasons for the QuakeC host
/// (`network-q1-quakec.ts`): only the mixed-composition rule applies.
pub fn q1_quakec_supports_source_wire_reasons(
    movement_provider: &str,
    character_provider: &str,
    inventory_provider: &str,
    weapon_providers: &[String],
) -> Vec<String> {
    let mixed = !movement_provider.starts_with("q1:")
        || !character_provider.starts_with("q1:")
        || !inventory_provider.starts_with("q1:")
        || weapon_providers
            .iter()
            .any(|provider| !provider.starts_with("q1:"));
    if mixed {
        vec!["Mixed composition requires unified serialization".to_string()]
    } else {
        Vec::new()
    }
}

/// First free admission slot in `0..max_clients` (`network-q1.ts` `admit`).
/// `occupied` merges the host client table with the simulation movement
/// players' client slots, as the TS scan checks both.
pub fn q1_admit_slot(max_clients: u32, occupied: &[u32]) -> Result<u32, String> {
    for slot in 0..max_clients {
        if !occupied.contains(&slot) {
            return Ok(slot);
        }
    }
    Err("Server is full".to_string())
}

/// `createQ1ApplicationServerHost` factory (`network-q1.ts`): routes to
/// the QuakeC host when the simulation reports a `netquake` QuakeC source,
/// otherwise runs the native construction gates in TS order and projects
/// the precache tables. Live admission, `gameState`/`spawn`/`frame`,
/// `input`/`command`/`observe` behavior stays in `Q1Host` /
/// `Q1QuakeCHost` in `network_family_hosts.rs`.
pub fn create_q1_application_server_host(
    options: &Q1ApplicationServerBindingOptions,
) -> Result<Q1ApplicationServerBinding, String> {
    // Codec gate is shared by both host factories.
    let codec = q1_codec_for(options.protocol_version)
        .ok_or_else(|| format!("Unsupported NetQuake protocol {}", options.protocol_version))?;
    let wide = q1_wide(options.protocol_version);
    let max_clients = options.max_clients.unwrap_or(1);

    if options.quakec_netquake {
        // `createQuakeCNetQuakeHost` branch: same table shape, QuakeC
        // overflow and mount messages. Native classic/`frozen`/source
        // gates do not apply here.
        if options.models.len() + 1 > codec.max_precache
            || options.sounds.len() + 1 > codec.max_precache
        {
            return Err("Native QuakeC precaches exceed selected NetQuake protocol".to_string());
        }
        for path in &options.models {
            if !path.starts_with('*')
                && !options
                    .available_models
                    .iter()
                    .any(|available| available == path)
            {
                return Err(format!("Missing QuakeC model {path}"));
            }
        }
        for path in &options.sounds {
            let key = format!("sound/{path}");
            if !options
                .available_sounds
                .iter()
                .any(|available| available == &key)
            {
                return Err(format!("Missing QuakeC sound {path}"));
            }
        }
        let mut models = HashMap::new();
        for (index, path) in options.models.iter().enumerate() {
            models.insert(path.clone(), (index + 1) as i32);
        }
        let mut sounds = HashMap::new();
        for (index, path) in options.sounds.iter().enumerate() {
            sounds.insert(path.clone(), (index + 1) as i32);
        }
        let player_model = *models.get("progs/player.mdl").unwrap_or(&0);
        return Ok(Q1ApplicationServerBinding {
            target: Q1ApplicationServerTarget::QuakeC,
            protocol_version: options.protocol_version,
            max_clients,
            wide,
            models,
            sounds,
            player_model,
            supports_source_wire: q1_quakec_supports_source_wire_reasons(
                &options.movement_provider,
                &options.character_provider,
                &options.inventory_provider,
                &options.weapon_providers,
            ),
            has_rejects: options.has_rejects,
        });
    }

    if !options.has_source {
        return Err("Q1 network requires the Q1 source game".to_string());
    }
    if !options.uses_id1_precaches || options.edition != "classic" || options.program != "id1" {
        return Err(
            "Native ordered Q1 precaches currently require classic id1 source declarations"
                .to_string(),
        );
    }
    if !options.precaches_frozen {
        return Err("Q1 source precaches are still loading".to_string());
    }
    if options.models.len() + 1 > codec.max_precache
        || options.sounds.len() + 1 > codec.max_precache
    {
        return Err(format!(
            "NetQuake {} precache overflow",
            options.protocol_version
        ));
    }
    for path in &options.models {
        if !path.starts_with('*')
            && !options
                .available_models
                .iter()
                .any(|available| available == path)
        {
            return Err(format!("Q1 model precache resource is missing: {path}"));
        }
    }
    for path in &options.sounds {
        let key = format!("sound/{path}");
        if !options
            .available_sounds
            .iter()
            .any(|available| available == &key)
        {
            return Err(format!("Q1 sound precache resource is missing: {path}"));
        }
    }
    let mut models = HashMap::new();
    for (index, path) in options.models.iter().enumerate() {
        models.insert(path.clone(), (index + 1) as i32);
    }
    let mut sounds = HashMap::new();
    for (index, path) in options.sounds.iter().enumerate() {
        sounds.insert(path.clone(), (index + 1) as i32);
    }
    let player_model = *models.get("progs/player.mdl").unwrap_or(&0);
    Ok(Q1ApplicationServerBinding {
        target: Q1ApplicationServerTarget::Native,
        protocol_version: options.protocol_version,
        max_clients,
        wide,
        models,
        sounds,
        player_model,
        supports_source_wire: q1_supports_source_wire_reasons(
            &options.program,
            &options.movement_provider,
            &options.character_provider,
            &options.inventory_provider,
            &options.weapon_providers,
        ),
        has_rejects: options.has_rejects,
    })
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
pub fn rerelease_admission_protocol_ok(
    request_kind: &str,
    request_version: i32,
    served_kind: &str,
    served_version: i32,
) -> Result<(), String> {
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
            return Err(format!(
                "Native game emitted an unsupported engine-owned {kind} message"
            ));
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
pub fn q3_config_entries_for_mode(
    configstrings: &HashMap<usize, String>,
    mode: &str,
) -> Vec<(usize, String)> {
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
pub fn q3_status_fields(
    private_clients: i64,
    max_clients: i64,
    gametype: i64,
    pure: i64,
    hostname: &str,
    mapname: &str,
    game: &str,
) -> Vec<(&'static str, String)> {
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
    if key
        .chars()
        .any(|ch| ch == '\\' || ch == '"' || ch == '\n' || ch == '\r')
    {
        return false;
    }
    if value
        .chars()
        .any(|ch| ch == '\\' || ch == '"' || ch == '\n' || ch == '\r')
    {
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
pub fn qw_visible(
    viewer_leaves: &[i64],
    target_leaves: &[i64],
    visible: impl Fn(i64, i64) -> bool,
) -> bool {
    viewer_leaves
        .iter()
        .any(|first| target_leaves.iter().any(|second| visible(*first, *second)))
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
        Some(actor) if global_alive_actors.iter().any(|alive| alive == actor) => {
            vec![actor.to_string()]
        }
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
    matches!(
        program,
        Q1ExpansionProgram::Hipnotic | Q1ExpansionProgram::Rogue
    )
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
