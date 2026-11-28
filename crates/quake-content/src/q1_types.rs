// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation type kernels. Pure core of
//! `src/content/q1/foundation/types.ts`: weapon bits, powerup ids,
//! warnings, cues, and vector helpers.
//!
//! Full foundation surface port (`Q1_TRACE`, `Q1Basis`, `Q1TraceRequest`,
//! `Q1CharacterAttack`, `Q1MessagePart`, `Q1Event`, `Q1PrecacheTables`,
//! `Q1FoundationOptions`, `Q1Presentation`, `Q1PlayerState`,
//! `Q1_PROVIDER`) over existing crate types. Where a crate twin already
//! exists (`Q1Trace` in `q1_entity_services`, `PrecacheTables` in
//! `q1_precache`, `Q1Basis` in `q1_live`, `PackPlayerState` in
//! `q1_hipnotic_live`), this module aliases or extends it rather than
//! redefining the kernel.

use std::collections::HashMap;

/// Weapon bit flags (IT_*).
pub const WEAPON_BITS: [(&str, i32); 8] = [
    ("axe", 4096),
    ("shotgun", 1),
    ("supershotgun", 2),
    ("nailgun", 4),
    ("supernailgun", 8),
    ("grenadelauncher", 16),
    ("rocketlauncher", 32),
    ("lightning", 64),
];

/// Weapon bit lookup.
pub fn weapon_bit(weapon: &str) -> Option<i32> {
    WEAPON_BITS
        .iter()
        .find(|(base, _)| *base == weapon)
        .map(|(_, bit)| *bit)
}

/// All weapon ids (base + modules).
pub const ALL_WEAPON_IDS: [&str; 20] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:mjolnir",
    "hipnotic:proximity",
    "rogue:lava-nailgun",
    "rogue:lava-supernailgun",
    "rogue:multi-grenade",
    "rogue:multi-rocket",
    "rogue:plasma",
    "rogue:grapple",
    "mg3:laser",
    "mg3:mjolnir",
    "ctf:grapple",
];

/// Base weapons alias (`WEAPONS` in TS).
pub const WEAPONS: [&str; 8] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];

/// Full weapon id list alias (`Q1_WEAPON_IDS` in TS).
pub const Q1_WEAPON_IDS: [&str; 20] = ALL_WEAPON_IDS;

/// Powerup ids.
pub const POWERUP_IDS: [&str; 12] = [
    "quad",
    "invulnerability",
    "invisibility",
    "suit",
    "hipnotic:wetsuit",
    "hipnotic:empathy",
    "rogue:shield",
    "rogue:antigrav",
    "mg3:lavasuit",
    "q3:haste",
    "q3:regen",
    "q3:flight",
];

/// `Q1_POWERUP_IDS` alias.
pub const Q1_POWERUP_IDS: [&str; 12] = POWERUP_IDS;

/// Warned powerup ids.
pub const WARNED_POWERUPS: [&str; 4] = ["invisibility", "invulnerability", "quad", "suit"];

/// Powerup warning (message, sound).
pub fn powerup_warning(powerup: &str) -> Option<(&'static str, &'static str)> {
    match powerup {
        "invisibility" => Some(("$qc_ring_fade", "items/inv2.wav")),
        "invulnerability" => Some(("$qc_protection_fade", "items/protect2.wav")),
        "quad" => Some(("$qc_quad_fade", "items/damage2.wav")),
        "suit" => Some(("$qc_biosuit_fade", "items/suit2.wav")),
        _ => None,
    }
}

/// Player cue state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerupCue {
    pub warned: bool,
    pub flash_at: f64,
    pub hum: f64,
}

/// `Q1PowerupCue` alias.
pub type Q1PowerupCue = PowerupCue;

impl Default for PowerupCue {
    fn default() -> PowerupCue {
        PowerupCue::new()
    }
}

impl PowerupCue {
    pub fn new() -> PowerupCue {
        PowerupCue {
            warned: false,
            flash_at: 0.0,
            hum: 0.0,
        }
    }
}

/// Player cues.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerCues {
    pub protect_sound_at: f64,
    pub wind_fly_sound_at: f64,
    pub quad_sound_at: f64,
    pub invisibility: PowerupCue,
    pub invulnerability: PowerupCue,
    pub quad: PowerupCue,
    pub suit: PowerupCue,
}

/// `Q1PlayerCues` alias.
pub type Q1PlayerCues = PlayerCues;

impl Default for PlayerCues {
    fn default() -> PlayerCues {
        PlayerCues {
            protect_sound_at: 0.0,
            wind_fly_sound_at: 0.0,
            quad_sound_at: 0.0,
            invisibility: PowerupCue::new(),
            invulnerability: PowerupCue::new(),
            quad: PowerupCue::new(),
            suit: PowerupCue::new(),
        }
    }
}

/// `createPlayerCues` in TS.
pub fn create_player_cues() -> Q1PlayerCues {
    Q1PlayerCues::default()
}

/// `powerupCue` in TS: the cue for the four warned powerups.
pub fn powerup_cue(cues: &Q1PlayerCues, powerup: &str) -> Option<PowerupCue> {
    match powerup {
        "invisibility" => Some(cues.invisibility),
        "invulnerability" => Some(cues.invulnerability),
        "quad" => Some(cues.quad),
        "suit" => Some(cues.suit),
        _ => None,
    }
}

/// `resetPowerupCue` in TS: zero the cue for the four warned powerups.
pub fn reset_powerup_cue(cues: &mut Q1PlayerCues, powerup: &str) {
    match powerup {
        "invisibility" => cues.invisibility = PowerupCue::new(),
        "invulnerability" => cues.invulnerability = PowerupCue::new(),
        "quad" => cues.quad = PowerupCue::new(),
        "suit" => cues.suit = PowerupCue::new(),
        _ => {}
    }
}

/// Is a base weapon.
pub fn is_base_weapon(weapon: &str) -> bool {
    WEAPON_BITS.iter().any(|(base, _)| *base == weapon)
}

/// Weapon item id.
pub fn weapon_item(weapon: &str) -> String {
    format!("q1:weapon/{weapon}")
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Normalize a vector (zero stays zero).
pub fn normalize(vector: [f64; 3]) -> [f64; 3] {
    let magnitude = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [
            f(vector[0] / magnitude),
            f(vector[1] / magnitude),
            f(vector[2] / magnitude),
        ]
    }
}

/// Path-end time: fround(time) + 999999, fround-chained.
pub fn path_end_time(time: f64) -> f64 {
    f(f(f(time)) + 999999.0)
}

/// Yaw for a direction: atan2 * 180/pi, +360 when negative.
pub fn yaw_for(direction: [f64; 3]) -> f64 {
    let yaw = f(f(direction[1].atan2(direction[0])) * 180.0 / std::f64::consts::PI);
    if yaw < 0.0 {
        yaw + 360.0
    } else {
        yaw
    }
}

/// Provider id.
pub const PROVIDER: &str = "q1:official";
/// `Q1_PROVIDER` alias.
pub const Q1_PROVIDER: &str = PROVIDER;
/// Player bounds.
pub const PLAYER_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const PLAYER_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Zero vector (`ZERO` in TS).
pub const ZERO: [f64; 3] = [0.0, 0.0, 0.0];
/// Point bounds (`POINT` in TS: min/max both zero).
pub const POINT_MIN: [f64; 3] = [0.0, 0.0, 0.0];
pub const POINT_MAX: [f64; 3] = [0.0, 0.0, 0.0];
/// Player bounds (`PLAYER_BOUNDS` in TS).
pub const PLAYER_BOUNDS: ([f64; 3], [f64; 3]) = (PLAYER_BOUNDS_MIN, PLAYER_BOUNDS_MAX);

// --- Full foundation surface (`src/content/q1/foundation/types.ts`) ---

/// Sound channel (`Q1SoundChannel` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1SoundChannel {
    Auto,
    Weapon,
    Voice,
    Item,
    Body,
    MinusOne,
    Five,
    Six,
    Seven,
}

impl Q1SoundChannel {
    pub fn from_str_or(channel: i32, is_text: Option<&str>) -> Q1SoundChannel {
        match (channel, is_text) {
            (_, Some("auto")) => Q1SoundChannel::Auto,
            (_, Some("weapon")) => Q1SoundChannel::Weapon,
            (_, Some("voice")) => Q1SoundChannel::Voice,
            (_, Some("item")) => Q1SoundChannel::Item,
            (_, Some("body")) => Q1SoundChannel::Body,
            (-1, _) => Q1SoundChannel::MinusOne,
            (5, _) => Q1SoundChannel::Five,
            (6, _) => Q1SoundChannel::Six,
            (7, _) => Q1SoundChannel::Seven,
            _ => Q1SoundChannel::Auto,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Q1SoundChannel::Auto => "auto",
            Q1SoundChannel::Weapon => "weapon",
            Q1SoundChannel::Voice => "voice",
            Q1SoundChannel::Item => "item",
            Q1SoundChannel::Body => "body",
            Q1SoundChannel::MinusOne => "-1",
            Q1SoundChannel::Five => "5",
            Q1SoundChannel::Six => "6",
            Q1SoundChannel::Seven => "7",
        }
    }
}

/// Beam style (`Q1BeamStyle` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1BeamStyle {
    Lightning1,
    Lightning2,
    Lightning3,
    Grapple,
}

/// Solid kinds (`Q1Solid` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1Solid {
    None,
    Trigger,
    Bbox,
    Slidebox,
    Bsp,
    Corpse,
}

impl Q1Solid {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q1Solid::None => "none",
            Q1Solid::Trigger => "trigger",
            Q1Solid::Bbox => "bbox",
            Q1Solid::Slidebox => "slidebox",
            Q1Solid::Bsp => "bsp",
            Q1Solid::Corpse => "corpse",
        }
    }
    pub fn from_str(s: &str) -> Option<Q1Solid> {
        match s {
            "none" => Some(Q1Solid::None),
            "trigger" => Some(Q1Solid::Trigger),
            "bbox" => Some(Q1Solid::Bbox),
            "slidebox" => Some(Q1Solid::Slidebox),
            "bsp" => Some(Q1Solid::Bsp),
            "corpse" => Some(Q1Solid::Corpse),
            _ => None,
        }
    }
}

/// Move types (`Q1MoveType` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1MoveType {
    None,
    Push,
    Step,
    Toss,
    Bounce,
    Fly,
    FlyMissile,
    Noclip,
    Gib,
}

impl Q1MoveType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q1MoveType::None => "none",
            Q1MoveType::Push => "push",
            Q1MoveType::Step => "step",
            Q1MoveType::Toss => "toss",
            Q1MoveType::Bounce => "bounce",
            Q1MoveType::Fly => "fly",
            Q1MoveType::FlyMissile => "flymissile",
            Q1MoveType::Noclip => "noclip",
            Q1MoveType::Gib => "gib",
        }
    }
    pub fn from_str(s: &str) -> Option<Q1MoveType> {
        match s {
            "none" => Some(Q1MoveType::None),
            "push" => Some(Q1MoveType::Push),
            "step" => Some(Q1MoveType::Step),
            "toss" => Some(Q1MoveType::Toss),
            "bounce" => Some(Q1MoveType::Bounce),
            "fly" => Some(Q1MoveType::Fly),
            "flymissile" => Some(Q1MoveType::FlyMissile),
            "noclip" => Some(Q1MoveType::Noclip),
            "gib" => Some(Q1MoveType::Gib),
            _ => None,
        }
    }
}

/// Trace result (`Q1Trace` in TS). Extends the crate hull trace
/// (`q1_entity_services::Q1Trace`) with the world-contents fields
/// (`allSolid`, `sky`, `inOpen`, `inWater`) that need map geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Trace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub normal: [f64; 3],
    pub actor: Option<u64>,
    pub start_solid: bool,
    pub all_solid: bool,
    pub sky: bool,
    pub in_open: bool,
    pub in_water: bool,
}

impl Q1Trace {
    pub fn clear() -> Q1Trace {
        Q1Trace {
            fraction: 1.0,
            end: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 0.0],
            actor: None,
            start_solid: false,
            all_solid: false,
            sky: false,
            in_open: false,
            in_water: false,
        }
    }
}

impl From<crate::q1_entity_services::Q1Trace> for Q1Trace {
    fn from(source: crate::q1_entity_services::Q1Trace) -> Q1Trace {
        Q1Trace {
            fraction: source.fraction,
            end: source.end,
            normal: source.normal,
            actor: source.actor,
            start_solid: source.start_solid,
            all_solid: false,
            sky: false,
            in_open: false,
            in_water: false,
        }
    }
}

impl From<&crate::q1_entity_services::Q1Trace> for Q1Trace {
    fn from(source: &crate::q1_entity_services::Q1Trace) -> Q1Trace {
        Q1Trace {
            fraction: source.fraction,
            end: source.end,
            normal: source.normal,
            actor: source.actor,
            start_solid: source.start_solid,
            all_solid: false,
            sky: false,
            in_open: false,
            in_water: false,
        }
    }
}

/// Trace request (`Q1TraceRequest` in TS). `bounds` is the hull
/// `[min, max]` pair; `missile` is false when omitted.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TraceRequest {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub ignore: Option<u64>,
    pub monsters: bool,
    pub missile: bool,
}

impl Q1TraceRequest {
    pub fn new(
        start: [f64; 3],
        end: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
    ) -> Q1TraceRequest {
        Q1TraceRequest {
            start,
            end,
            bounds_min,
            bounds_max,
            ignore: None,
            monsters: true,
            missile: false,
        }
    }
}

/// Basis vectors (`Q1Basis` in TS). Same shape as `q1_live::Q1Basis`;
/// this copy keeps the foundation surface in one module.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1Basis {
    pub forward: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
}

impl From<crate::q1_live::Q1Basis> for Q1Basis {
    fn from(source: crate::q1_live::Q1Basis) -> Q1Basis {
        Q1Basis {
            forward: source.forward,
            right: source.right,
            up: source.up,
        }
    }
}

/// Degree angles to basis (`vectors` in TS, `angleVectorsRule` with "q1").
pub fn vectors(angles: [f64; 3]) -> Q1Basis {
    let to_rad = |d: f64| f(d) * std::f64::consts::PI / 180.0;
    let (pitch, yaw, roll) = (to_rad(angles[0]), to_rad(angles[1]), to_rad(angles[2]));
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    Q1Basis {
        forward: [f(cp * cy), f(cp * sy), f(-sp)],
        right: [
            f(-sr * sp * cy + cr * sy),
            f(-sr * sp * sy - cr * cy),
            f(-sr * cp),
        ],
        up: [
            f(cr * sp * cy + sr * sy),
            f(cr * sp * sy - sr * cy),
            f(cr * cp),
        ],
    }
}

/// Vector helpers (`vadd`/`vsub`/`vscale`/`dot`/`length`/`overlaps` in TS).
pub fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}
pub fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}
pub fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}
pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(f(a[0] * b[0]) + f(a[1] * b[1]) + f(a[2] * b[2]))
}
pub fn length(a: [f64; 3]) -> f64 {
    f((f(a[0] * a[0]) + f(a[1] * a[1]) + f(a[2] * a[2])).sqrt())
}

/// Bounds overlap (`boundsOverlap` in TS): true when the `[min, max]`
/// pairs intersect on every axis.
pub fn overlaps(a_min: [f64; 3], a_max: [f64; 3], b_min: [f64; 3], b_max: [f64; 3]) -> bool {
    a_min[0] <= b_max[0]
        && a_max[0] >= b_min[0]
        && a_min[1] <= b_max[1]
        && a_max[1] >= b_min[1]
        && a_min[2] <= b_max[2]
        && a_max[2] >= b_min[2]
}

/// Character attack (`Q1CharacterAttack` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1CharacterAttack {
    Axe(u8),
    Shotgun,
    Rocket,
    Nail,
    Lightning,
}

impl Q1CharacterAttack {
    pub fn from_axe(variant: u8) -> Option<Q1CharacterAttack> {
        if variant <= 3 {
            Some(Q1CharacterAttack::Axe(variant))
        } else {
            None
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Q1CharacterAttack::Axe(_) => "axe",
            Q1CharacterAttack::Shotgun => "shotgun",
            Q1CharacterAttack::Rocket => "rocket",
            Q1CharacterAttack::Nail => "nail",
            Q1CharacterAttack::Lightning => "lightning",
        }
    }
}

/// One message-format argument (`string | number` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1MessageArg {
    Text(String),
    Number(f64),
}

/// Message part (`Q1MessagePart` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1MessagePart {
    pub text: String,
    pub args: Vec<Q1MessageArg>,
}

impl Q1MessagePart {
    pub fn new(text: &str) -> Q1MessagePart {
        Q1MessagePart {
            text: text.to_string(),
            args: Vec::new(),
        }
    }
    pub fn with_args(text: &str, args: Vec<Q1MessageArg>) -> Q1MessagePart {
        Q1MessagePart {
            text: text.to_string(),
            args,
        }
    }
}

/// Foundation host event (`Q1Event` in TS). The host-bound union is
/// kept as a typed enum over the crate actor token (`u64`); the
/// crate's `Q1HostEvent` remains the looser effect sink.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Event {
    StopSound {
        actor: u64,
        channel: i32,
    },
    Sound {
        origin: Option<[f64; 3]>,
        actor: u64,
        path: String,
        channel: Q1SoundChannel,
        attenuation: f64,
        volume: f64,
    },
    Ambient {
        origin: [f64; 3],
        path: String,
        volume: f64,
        attenuation: f64,
    },
    Message {
        player: u64,
        text: String,
        center: bool,
        args: Vec<Q1MessageArg>,
        parts: Vec<Q1MessagePart>,
    },
    Effect {
        effect: String,
        actor: Option<u64>,
        origin: [f64; 3],
        amount: i32,
        muzzle_origin: Option<[f64; 3]>,
        muzzle_angles: Option<[f64; 3]>,
    },
    ColoredExplosion {
        origin: [f64; 3],
        color_start: i32,
        color_length: i32,
    },
    StaticModel {
        path: String,
        frame: i32,
        color_map: i32,
        skin: i32,
        origin: [f64; 3],
        angles: [f64; 3],
    },
    Particles {
        origin: [f64; 3],
        direction: [f64; 3],
        color: i32,
        count: i32,
    },
    ServerCommand {
        text: String,
    },
    Camera {
        player: u64,
        origin: [f64; 3],
        angles: [f64; 3],
        view_offset: Option<[f64; 3]>,
    },
    Beam {
        style: Q1BeamStyle,
        actor: u64,
        start: [f64; 3],
        end: [f64; 3],
    },
    Lightstyle {
        style: i32,
        pattern: String,
    },
    MonsterTotal {
        total: i32,
    },
    Secret {
        actor: u64,
        total: i32,
        found: i32,
    },
    MonsterKilled {
        actor: u64,
        total: i32,
        found: i32,
    },
    Weapon {
        player: u64,
        weapon: String,
        view_model: String,
        frame: i32,
        punch: f64,
        attack: Option<Q1CharacterAttack>,
    },
    TeleportPlayer {
        player: u64,
        angles: [f64; 3],
        lock_until: f64,
    },
    Powerup {
        player: u64,
        powerup: String,
        expires: f64,
    },
    Intermission {
        origin: [f64; 3],
        angles: [f64; 3],
        map: String,
        exit_after: f64,
        track: i32,
    },
    Finale {
        text: String,
        stage: u8,
    },
    Achievement {
        player: Option<u64>,
        id: String,
    },
}

impl Q1Event {
    pub fn kind(&self) -> &'static str {
        match self {
            Q1Event::StopSound { .. } => "stop-sound",
            Q1Event::Sound { .. } => "sound",
            Q1Event::Ambient { .. } => "ambient",
            Q1Event::Message { .. } => "message",
            Q1Event::Effect { .. } => "effect",
            Q1Event::ColoredExplosion { .. } => "colored-explosion",
            Q1Event::StaticModel { .. } => "static-model",
            Q1Event::Particles { .. } => "particles",
            Q1Event::ServerCommand { .. } => "server-command",
            Q1Event::Camera { .. } => "camera",
            Q1Event::Beam { .. } => "beam",
            Q1Event::Lightstyle { .. } => "lightstyle",
            Q1Event::MonsterTotal { .. } => "monster-total",
            Q1Event::Secret { .. } => "secret",
            Q1Event::MonsterKilled { .. } => "monster-killed",
            Q1Event::Weapon { .. } => "weapon",
            Q1Event::TeleportPlayer { .. } => "teleport-player",
            Q1Event::Powerup { .. } => "powerup",
            Q1Event::Intermission { .. } => "intermission",
            Q1Event::Finale { .. } => "finale",
            Q1Event::Achievement { .. } => "achievement",
        }
    }
}

/// Precache tables (`Q1PrecacheTables` in TS) over the existing
/// `PrecacheTables` kernel (slot zero is the empty string).
pub type Q1PrecacheTables = crate::q1_precache::PrecacheTables;
/// Precache phase alias.
pub type Q1PrecachePhase = crate::q1_precache::Phase;

/// Foundation options (`Q1FoundationOptions` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FoundationOptions {
    pub provider: Option<String>,
    pub precache_program: Option<String>,
    pub edition: String,
    pub physics_edition: Option<String>,
    pub skill: i32,
    pub deathmatch: i32,
    pub coop: bool,
    pub campaign: String,
    pub combat_provider: String,
    pub movement_provider: String,
    pub inventory_provider: String,
    pub gravity: f64,
    pub max_clients: Option<i32>,
    pub foreign_world: bool,
    pub no_exit: Option<i32>,
    pub teamplay: Option<i32>,
    pub aim_threshold: Option<f64>,
}

impl Default for Q1FoundationOptions {
    fn default() -> Q1FoundationOptions {
        Q1FoundationOptions {
            provider: None,
            precache_program: None,
            edition: "classic".to_string(),
            physics_edition: None,
            skill: 0,
            deathmatch: 0,
            coop: false,
            campaign: PROVIDER.to_string(),
            combat_provider: PROVIDER.to_string(),
            movement_provider: PROVIDER.to_string(),
            inventory_provider: PROVIDER.to_string(),
            gravity: 800.0,
            max_clients: None,
            foreign_world: false,
            no_exit: None,
            teamplay: None,
            aim_threshold: None,
        }
    }
}

impl Q1FoundationOptions {
    pub fn new(edition: &str, skill: i32, deathmatch: i32, coop: bool) -> Q1FoundationOptions {
        Q1FoundationOptions {
            edition: edition.to_string(),
            skill,
            deathmatch,
            coop,
            ..Default::default()
        }
    }
}

/// Presentation row (`Q1Presentation` in TS): the renderable subset of
/// an actor.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Presentation {
    pub actor: u64,
    pub classname: String,
    pub model: String,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub solid: String,
    pub movement: String,
    pub targetname: String,
    pub source_ordinal: Option<u32>,
}

/// Player state (`Q1PlayerState` in TS) over the crate tokens. The
/// Hipnotic slice (`PackPlayerState`) is a subset; this is the full
/// foundation row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PlayerState {
    pub alpha: f64,
    pub scale: f64,
    pub actor: u64,
    pub weapon: String,
    pub primary_holstered: bool,
    pub attack_finished: f64,
    pub attack_held: bool,
    pub jump_held: bool,
    pub teleport_until: f64,
    pub weapon_frame: i32,
    pub weapon_animation_at: f64,
    pub weapon_animation_base: i32,
    pub continuous_firing: bool,
    pub next_weapon_frame: f64,
    pub lightning_sound_at: f64,
    pub punch_angles: [f64; 3],
    pub nail_side: f64,
    pub max_health: i32,
    pub mega_rot_at: f64,
    pub hostile_until: f64,
    pub view_angles: [f64; 3],
    pub water_level: i32,
    pub air_finished: f64,
    pub drown_damage: f64,
    pub drown_at: f64,
    pub hazard_at: f64,
    pub auto_switch: String,
    pub powerups: HashMap<String, f64>,
    pub cues: Q1PlayerCues,
}

impl Default for Q1PlayerState {
    fn default() -> Q1PlayerState {
        Q1PlayerState {
            alpha: 1.0,
            scale: 1.0,
            actor: 0,
            weapon: "axe".to_string(),
            primary_holstered: false,
            attack_finished: 0.0,
            attack_held: false,
            jump_held: false,
            teleport_until: 0.0,
            weapon_frame: 0,
            weapon_animation_at: 0.0,
            weapon_animation_base: 0,
            continuous_firing: false,
            next_weapon_frame: 0.0,
            lightning_sound_at: 0.0,
            punch_angles: [0.0, 0.0, 0.0],
            nail_side: 1.0,
            max_health: 100,
            mega_rot_at: 0.0,
            hostile_until: 0.0,
            view_angles: [0.0, 0.0, 0.0],
            water_level: 0,
            air_finished: 0.0,
            drown_damage: 0.0,
            drown_at: 0.0,
            hazard_at: 0.0,
            auto_switch: "always".to_string(),
            powerups: HashMap::new(),
            cues: Q1PlayerCues::default(),
        }
    }
}

impl Q1PlayerState {
    pub fn new(actor: u64, weapon: &str) -> Q1PlayerState {
        Q1PlayerState {
            actor,
            weapon: weapon.to_string(),
            ..Default::default()
        }
    }
    pub fn powerup_expires(&self, powerup: &str) -> f64 {
        self.powerups.get(powerup).copied().unwrap_or(0.0)
    }
    pub fn set_powerup(&mut self, powerup: &str, expires: f64) {
        self.powerups.insert(powerup.to_string(), f(expires));
    }
}

// --- Addon services (`src/content/q1/addons/context.ts`) ---

/// Addon source program (`Q1AddonProgram` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1AddonProgram {
    Dopa,
    Mg1,
    Mg3,
    Ctf,
}

impl Q1AddonProgram {
    pub fn from_str(s: &str) -> Option<Q1AddonProgram> {
        match s {
            "dopa" => Some(Q1AddonProgram::Dopa),
            "mg1" => Some(Q1AddonProgram::Mg1),
            "mg3" => Some(Q1AddonProgram::Mg3),
            "ctf" => Some(Q1AddonProgram::Ctf),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Q1AddonProgram::Dopa => "dopa",
            Q1AddonProgram::Mg1 => "mg1",
            Q1AddonProgram::Mg3 => "mg3",
            Q1AddonProgram::Ctf => "ctf",
        }
    }
}

/// Addon event (`Q1AddonEvent` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1AddonEvent {
    Music {
        track: i32,
        loop_track: i32,
    },
    SellScreen,
    Alpha {
        actor: u64,
        alpha: f64,
    },
    RuneCollected {
        player: u64,
        bits: i32,
        program: Q1AddonProgram,
    },
    Cutscene {
        camera: [f64; 3],
        angles: [f64; 3],
    },
    Fog {
        player: Option<u64>,
        density: f64,
        color: [f64; 3],
        sky_factor: f64,
        duration: f64,
    },
    PunchAngle {
        player: u64,
        angles: [f64; 3],
    },
    ViewRoll {
        player: u64,
        roll: f64,
    },
    Lightning {
        actor: u64,
        style: i32,
        start: [f64; 3],
        end: [f64; 3],
    },
    ColoredExplosion {
        origin: [f64; 3],
        color_start: i32,
        color_length: i32,
    },
    MonsterCount {
        count: i32,
    },
    DeveloperMessage {
        text: String,
    },
    ActorEffects {
        actor: u64,
        effects: i32,
    },
    DebugBounds {
        min: [f64; 3],
        max: [f64; 3],
        color: i32,
        lifetime: f64,
        depth_test: bool,
    },
}

/// Addon services host (`Q1AddonServices` in TS). The world host
/// implements this; the crate's `Q1AddonContext` state mirrors the
/// player-word/frame-tick tables that sit behind it.
pub trait Q1AddonServices {
    fn cheat_arsenal(&mut self, actor: u64, category: &str) -> bool;
    fn emit(&mut self, event: Q1AddonEvent);
    fn is_monster(&self, actor: u64) -> bool;
    fn cvar(&self, name: &str) -> f64;
    fn set_cvar(&mut self, name: &str, value: &str);
}

// --- Missionpack types (`src/content/q1/missionpacks/types.ts`) ---
//
// `MissionWeaponDefinition`/`missionWeapons` reuse the sibling table
// (`q1_mission_weapons::MISSION_WEAPONS`) rather than redefining it.
// Reference/number storage follows the crate fields seam (the actor
// `references` map is keyed by `ActorId`, which has no token conversion;
// see `q1_hipnotic_live` / `q1_boss_live`).

/// `Q1MissionPack` (`hipnotic | rogue`).
pub const Q1_MISSION_PACKS: [&str; 2] = ["hipnotic", "rogue"];
/// `MissionWeapon` ids in definition order.
pub const MISSION_WEAPON_IDS: [&str; 8] = [
    "hipnotic:laser",
    "hipnotic:mjolnir",
    "hipnotic:proximity",
    "rogue:lava-nailgun",
    "rogue:lava-supernailgun",
    "rogue:multi-grenade",
    "rogue:multi-rocket",
    "rogue:plasma",
];
/// `MissionPowerup` ids.
pub const MISSION_POWERUP_IDS: [&str; 4] = [
    "hipnotic:wetsuit",
    "hipnotic:empathy",
    "rogue:shield",
    "rogue:antigrav",
];
/// `MissionWeaponDefinition` alias (TS interface).
pub type MissionWeaponDefinition = crate::q1_mission_weapons::MissionWeaponDef;
/// `missionWeapons` table alias.
pub const MISSION_WEAPONS: &[MissionWeaponDefinition] = crate::q1_mission_weapons::MISSION_WEAPONS;

/// Definition for a mission weapon id (TS `missionWeapons` lookup).
pub fn mission_weapon(id: &str) -> Option<&'static MissionWeaponDefinition> {
    MISSION_WEAPONS.iter().find(|d| d.id == id)
}

/// `velocityAngles`: yaw/pitch degrees in [0, 360), z = 0.
pub fn velocity_angles(velocity: [f64; 3]) -> [f64; 3] {
    let (pitch, yaw, roll) =
        crate::q1_mission_weapons::velocity_angles((velocity[0], velocity[1], velocity[2]));
    [pitch, yaw, roll]
}

/// `grenadeVelocity`: flat (600 * aimed, z 200) else basis throw + spread.
pub fn grenade_velocity(
    game: &crate::q1_entity_services::Q1EntityServices,
    angles: [f64; 3],
    aimed: [f64; 3],
) -> [f64; 3] {
    crate::q1_hipnotic_live::grenade_velocity(game, angles, aimed)
}

/// `moveMissile`: velocity + velocity angles, no ground.
pub fn move_missile(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    velocity: [f64; 3],
) {
    crate::q1_hipnotic_live::move_missile(game, token, velocity)
}

/// `setMissionNumber`: binary32 field write.
pub fn set_mission_number(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    key: &str,
    value: f64,
) {
    crate::q1_hipnotic_live::set_mission_number(game, token, key, value)
}

/// `setMissionReference`: store the referenced token (`None` clears).
pub fn set_mission_reference(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    key: &str,
    actor: Option<u64>,
) {
    if let Some(entity) = game.entity_mut(token) {
        match actor {
            Some(target) => {
                entity.fields.insert(key.to_string(), target.to_string());
            }
            None => {
                entity.fields.remove(key);
            }
        }
    }
}

/// `missionReference`: stored token only when its actor is live.
pub fn mission_reference(
    game: &crate::q1_entity_services::Q1EntityServices,
    token: u64,
    key: &str,
) -> Option<u64> {
    let stored = game.entity(token)?.fields.get(key)?.parse::<u64>().ok()?;
    if game.is_live(stored) {
        Some(stored)
    } else {
        None
    }
}
