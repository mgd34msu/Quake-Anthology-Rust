// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified triggers, `target_*` entities, breakables, gibbable corpse queue, and hub persistence.
//!
//! Zero game-family enums or branches: every trigger (`trigger_multiple`, `trigger_once`,
//! `trigger_relay`, `trigger_counter`, `trigger_always`, `trigger_hurt`,
//! `trigger_monsterjump`, `trigger_teleport`, `trigger_push`, `func_episodegate`,
//! `func_bossgate`), breakable (`misc_explobox`, `func_explosive`, `func_breakable`),
//! and `target_*` entity (`target_goal`, `target_secret`, `target_help`,
//! `target_spawner`, `target_blaster`, `target_splash`, `target_temp_entity`,
//! `target_speaker`, `target_explosion`, `target_earthquake`, `target_lightramp`,
//! `target_changelevel`, `target_crosslevel_trigger`, `target_crosslevel_target`,
//! `target_poi`, `target_healthbar`, MG1/MG3 realm-rings/sacrifice/upgrade shrines,
//! Q3 `target_give`/`target_remove_powerups`/`target_score`/`target_location`) is
//! parameterized via pure capability structs and executes inside one unified world.

use std::collections::BTreeMap;

use quake_content::q2_targets::{changelevel_map, changelevel_split, speaker_setup};
use quake_core::math::{add3, angle_vectors, dot3, length3, normalize3_or_zero, scale3, sub3};

use crate::contracts::{vec3, Bounds, DamageFlags, EntityId, TriggerSpec, Vec3};

/// Exact Q2 `SFL_CROSS_TRIGGER_MASK` (`quake-2/game/g_local.h:176`, `g_target.c:297, 471`).
pub const CROSSLEVEL_MASK: u32 = 0x0000_00ff;

/// Exact Q3 corpse queue size (`quake-iii-arena/code/game/g_local.h:34`).
pub const BODY_QUEUE_SIZE: usize = 8;

/// Exact Q3 gib threshold (`quake-iii-arena/code/game/g_combat.c:525`, `health <= GIB_HEALTH`).
pub const Q3_GIB_HEALTH: i32 = -40;

/// Exact Q3 gib bounce impact sounds (`quake-iii-arena/code/cgame/cg_main.c:623-625`).
pub const Q3_GIB_IMP_SOUNDS: [&str; 3] = [
    "sound/player/gibimp1.wav",
    "sound/player/gibimp2.wav",
    "sound/player/gibimp3.wav",
];

// ---------------------------------------------------------------------------
// Unified Trigger Entities (Pure Capability Parameterization)
// ---------------------------------------------------------------------------

/// Teleport exit velocity & pad configuration (zero `GameFamily` branch!).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TeleportExitMode {
    /// Q1 `trigger_teleport`: `300 * forward_xy` exit velocity (`triggers.qc:430`), `0.2s` pulse if targeted.
    ForwardSpeed {
        speed: f32,
        dest_z_offset: f32,
        targeted_pulse_secs: Option<f32>,
    },
    /// Q2 `misc_teleporter` / Rogue `trigger_teleport`: clears velocity to `[0, 0, 0]` (`g_misc.c:1805`) + `dmspot`.
    ZeroVelocity {
        dest_z_offset: f32,
        spawn_dmspot: bool,
        pm_time_ms: u32,
    },
    /// Q3 `trigger_teleport`: `400 * forward_3d` (`g_misc.c:79-124`), `160ms` knockback lock, `OriginToBBox` telefrag.
    Forward3DTelefrag {
        speed: f32,
        dest_z_offset: f32,
        knockback_ms: u32,
    },
}

/// Push / jumppad launch rule (zero `GameFamily` branch!).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PushMode {
    /// Q1/Q2 continuous or `PUSH_ONCE` wind tunnel: `movedir * speed * multiplier` (`multiplier = 10.0`),
    /// plus `5.0x` grenade push (`g_trigger.c:399`) and optional sound (`"misc/windfly.wav"`).
    Directional {
        movedir: Vec3,
        speed: f32,
        multiplier: f32,
        push_once: bool,
        sound: Option<&'static str>,
    },
    /// Q3 `trigger_push` parabolic jumppad computed from brush midpoint `(mins + maxs) * 0.5`
    /// to `target_origin` with NO `max(64.0)` height clamp (`g_trigger.c:166-192`), blocked by Flight!
    ParabolicJumpPad {
        target_origin: Vec3,
        gravity: f32,
        blocked_by_flight: bool,
    },
}

/// Counter message formatting rule (`triggers.qc:235-243` vs `g_trigger.c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterMessageStyle {
    /// Q1: `>= 4` -> `"There are more to go..."`, `1..=3` -> `"Only N more to go..."`, `0` -> `"Sequence completed!"`.
    ClassicQ1,
    /// Q2: `"N more to go..."` / `"Sequence completed!"`.
    ClassicQ2,
    Silent,
}

/// Trigger entity behavioral kind.
#[derive(Clone, Debug, PartialEq)]
pub enum TriggerKind {
    Multiple {
        cooldown: f32,
    },
    Once {
        fired: bool,
    },
    Relay,
    Counter {
        remaining: u32,
        style: CounterMessageStyle,
    },
    Always {
        fired: bool,
    },
    Hurt {
        damage: f32,
        slow: bool,
        silent: bool,
        no_protection: bool,
        tick_cooldown: f32,
        hurt_monsters: bool,
    },
    /// `trigger_monsterjump` (`triggers.qc:609-641`, `g_trigger.c:566-598`):
    /// applies XY `movedir * speed` + Z `height` ONLY to walking monsters, NEVER players!
    MonsterJump {
        movedir: Vec3,
        speed: f32,
        height: f32,
    },
    Teleport {
        dest_origin: Vec3,
        dest_angles: Vec3,
        player_only: bool,
        exit_mode: TeleportExitMode,
        pulse_until: Option<f32>,
    },
    Push(PushMode),
    /// Q1 `func_episodegate` / `func_bossgate` (`misc.qc:516-560`): solid/removed based on sigil mask.
    SigilGate {
        required_sigil_mask: u32,
        /// `false` for `func_episodegate` (present when ALL required sigils owned),
        /// `true` for `func_bossgate` (removed when ALL 4 sigils owned).
        remove_when_matched: bool,
    },
}

/// A live world trigger entity.
#[derive(Clone, Debug)]
pub struct TriggerEntity {
    pub id: EntityId,
    pub targetname: Option<String>,
    pub target: Option<String>,
    pub killtarget: Option<String>,
    pub message: Option<String>,
    pub bounds: Bounds,
    pub spec: TriggerSpec,
    pub enabled: bool,
    pub kind: TriggerKind,
}

/// Candidate entity overlapping triggers during a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerOccupant {
    pub id: EntityId,
    pub origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub is_player: bool,
    pub is_monster: bool,
    pub is_flying_or_swimming: bool,
    pub is_grenade: bool,
    pub has_flight_powerup: bool,
    pub immune_to_laser: bool,
    pub alive: bool,
}

impl TriggerOccupant {
    pub fn world_bounds(&self) -> Bounds {
        Bounds {
            min: add3(self.origin, self.mins),
            max: add3(self.origin, self.maxs),
        }
    }
}

// ---------------------------------------------------------------------------
// Breakables (`misc_explobox`, `func_explosive`, `func_breakable`)
// ---------------------------------------------------------------------------

/// Unified breakable / barrel entity.
#[derive(Clone, Debug, PartialEq)]
pub struct BreakableEntity {
    pub id: EntityId,
    pub classname: &'static str,
    pub targetname: Option<String>,
    pub target: Option<String>,
    pub origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub health: i32,
    pub max_health: i32,
    pub mass: f32,
    /// Explosion damage on destruction (`0.0` default for `func_explosive` per `g_misc.c:760`!).
    pub explosion_damage: f32,
    pub explosion_radius: f32,
    /// Chain explosion delay (`0.2s` Classic Q2, `0.3s` Q1 Rerelease, `0.75s` Q2 Rerelease).
    pub explode_delay_secs: f32,
    /// Optional single-hit damage threshold that bypasses `explode_delay_secs` for instant detonation
    /// (`Some(90.0)` in Q2 Rerelease `g_misc.cpp:1154`).
    pub instant_explode_damage_threshold: Option<f32>,
    pub pending_explode_at: Option<f32>,
    pub shootable: bool,
    pub pushable: bool,
    pub visible: bool,
    pub solid: bool,
    pub trigger_spawn: bool,
    pub destroyed: bool,
    /// Optional Hipnotic `trigger_damagethreshold` minimum single-hit damage.
    pub damage_threshold: i32,
}

impl BreakableEntity {
    /// Exact Q1 `misc_explobox` (`progs106/misc.qc:220-280`): `health = 20`, `dmg = 160`, `[0,0,0]..[32,32,64]`.
    pub fn q1_explobox(id: EntityId, origin: Vec3) -> Self {
        Self {
            id,
            classname: "misc_explobox",
            targetname: None,
            target: None,
            origin,
            mins: vec3(0.0, 0.0, 0.0),
            maxs: vec3(32.0, 32.0, 64.0),
            health: 20,
            max_health: 20,
            mass: 400.0,
            explosion_damage: 160.0,
            explosion_radius: 200.0,
            explode_delay_secs: 0.0,
            instant_explode_damage_threshold: None,
            pending_explode_at: None,
            shootable: true,
            pushable: false,
            visible: true,
            solid: true,
            trigger_spawn: false,
            destroyed: false,
            damage_threshold: 0,
        }
    }

    /// Exact Q1 Rerelease `misc_explobox` (`quake-rerelease-qc/quakec/misc.qc:252-294`):
    /// `0.3s` chain detonation delay (`barrel_detonate`) and `MOVETYPE_PUSH` (`pushable: true`).
    pub fn q1_explobox_rerelease(id: EntityId, origin: Vec3) -> Self {
        Self {
            explode_delay_secs: 0.3,
            pushable: true,
            ..Self::q1_explobox(id, origin)
        }
    }

    /// Exact Q2 `misc_explobox` (`quake-2/game/g_misc.c:974-1005`):
    /// `health = 10`, `dmg = 150`, `mass = 400`, `0.2s` delay, pushable, removed in DM!
    pub fn q2_explobox(
        id: EntityId,
        origin: Vec3,
        health_override: Option<i32>,
        dmg_override: Option<f32>,
    ) -> Self {
        let hp = health_override.unwrap_or(10);
        let dmg = dmg_override.unwrap_or(150.0);
        Self {
            id,
            classname: "misc_explobox",
            targetname: None,
            target: None,
            origin,
            mins: vec3(-16.0, -16.0, 0.0),
            maxs: vec3(16.0, 16.0, 40.0),
            health: hp,
            max_health: hp,
            mass: 400.0,
            explosion_damage: dmg,
            explosion_radius: dmg + 40.0,
            explode_delay_secs: 0.2,
            instant_explode_damage_threshold: None,
            pending_explode_at: None,
            shootable: true,
            pushable: true,
            visible: true,
            solid: true,
            trigger_spawn: false,
            destroyed: false,
            damage_threshold: 0,
        }
    }

    /// Exact Q2 Rerelease `misc_explobox` (`quake2-rerelease-dll/rerelease/g_misc.cpp:1147-1223`):
    /// `0.75s` `barrel_burn` delay unless `damage >= 90` (rockets/rail/explosions detonate immediately!).
    pub fn q2_explobox_rerelease(
        id: EntityId,
        origin: Vec3,
        health_override: Option<i32>,
        dmg_override: Option<f32>,
    ) -> Self {
        Self {
            explode_delay_secs: 0.75,
            instant_explode_damage_threshold: Some(90.0),
            ..Self::q2_explobox(id, origin, health_override, dmg_override)
        }
    }

    /// Exact Q2 `func_explosive` (`quake-2/game/g_misc.c:756-865`):
    /// `health = 100` default, **`dmg = 0.0` default when unset** so glass panes are NOT bombs!
    pub fn q2_func_explosive(
        id: EntityId,
        origin: Vec3,
        local_bounds: Bounds,
        targetname: Option<String>,
        spawnflags: u32,
        health_override: Option<i32>,
        dmg_override: Option<f32>,
    ) -> Self {
        let trigger_spawn = (spawnflags & 1) != 0;
        let hp = health_override.unwrap_or(100);
        let dmg = dmg_override.unwrap_or(0.0);
        let shootable = !trigger_spawn && targetname.is_none();
        Self {
            id,
            classname: "func_explosive",
            targetname,
            target: None,
            origin,
            mins: local_bounds.min,
            maxs: local_bounds.max,
            health: hp,
            max_health: hp,
            mass: 75.0,
            explosion_damage: dmg,
            explosion_radius: if dmg > 0.0 { dmg + 40.0 } else { 0.0 },
            explode_delay_secs: 0.0,
            instant_explode_damage_threshold: None,
            pending_explode_at: None,
            shootable,
            pushable: false,
            visible: !trigger_spawn,
            solid: !trigger_spawn,
            trigger_spawn,
            destroyed: false,
            damage_threshold: 0,
        }
    }

    /// Generic `func_breakable` / Hipnotic `func_breakawaywall` (`hip_brk.qc`).
    pub fn func_breakable(
        id: EntityId,
        origin: Vec3,
        mins: Vec3,
        maxs: Vec3,
        health: i32,
        damage_threshold: i32,
    ) -> Self {
        Self {
            id,
            classname: "func_breakable",
            targetname: None,
            target: None,
            origin,
            mins,
            maxs,
            health,
            max_health: health,
            mass: 100.0,
            explosion_damage: 0.0,
            explosion_radius: 0.0,
            explode_delay_secs: 0.0,
            instant_explode_damage_threshold: None,
            pending_explode_at: None,
            shootable: true,
            pushable: false,
            visible: true,
            solid: true,
            trigger_spawn: false,
            destroyed: false,
            damage_threshold,
        }
    }

    /// Center point used for radius-damage distance (`combat.qc:226` `origin + (mins + maxs)*0.5`).
    pub fn center(&self) -> Vec3 {
        add3(self.origin, scale3(add3(self.mins, self.maxs), 0.5))
    }
}

// ---------------------------------------------------------------------------
// All Audited `target_*` Entities & MG1/MG3/Q2R/Q3 Targets
// ---------------------------------------------------------------------------

/// Parsed `target_changelevel` specification (`g_target.c:270-315`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedChangelevel {
    pub map: String,
    pub spawnpoint: String,
    pub clear_crosslevel_unit: bool,
}

/// Parses `map$spawnpoint`, `*` new-unit wipe, and `fact1 -> fact3$secret1` (`g_target.c`).
pub fn parse_changelevel_target(current_map: &str, raw_map_field: &str) -> ParsedChangelevel {
    let mapped = changelevel_map(current_map, raw_map_field);
    let (map_part, spawnpoint, clear_flags) = changelevel_split(&mapped);
    let clean_map = map_part.trim_start_matches('*').to_string();
    ParsedChangelevel {
        map: clean_map,
        spawnpoint: spawnpoint.to_string(),
        clear_crosslevel_unit: clear_flags,
    }
}

/// Complete `target_*` behavioral catalog.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetKind {
    Goal {
        sound: String,
        completed: bool,
    },
    Secret {
        sound: String,
        found: bool,
    },
    Help {
        is_primary: bool,
        message: String,
    },
    Spawner {
        spawn_classname: String,
        angles: Vec3,
        speed: f32,
    },
    Blaster {
        dir: Vec3,
        speed: f32,
        damage: f32,
        hyper: bool,
        no_trail: bool,
    },
    Splash {
        style: u8,
        count: u32,
        dir: Vec3,
        damage: f32,
    },
    TempEntity {
        style: u8,
    },
    Speaker {
        noise: String,
        volume: f32,
        attenuation: f32,
        looped: bool,
        playing: bool,
    },
    Explosion {
        damage: f32,
        delay_secs: f32,
        pending_at: Option<f32>,
    },
    Earthquake {
        duration_secs: f32,
        intensity: f32,
        active_until: Option<f32>,
        next_rumble_at: f32,
    },
    LightRamp {
        lightstyle_index: usize,
        start_letter: u8,
        end_letter: u8,
        duration_secs: f32,
        toggle: bool,
        active_start: Option<f32>,
        reversed: bool,
    },
    ChangeLevel {
        raw_map: String,
    },
    CrosslevelTrigger {
        /// Masked with `& 0xff` (`CROSSLEVEL_MASK`, `g_target.c:451`).
        bits: u32,
        consumed: bool,
    },
    CrosslevelTarget {
        /// Masked with `& 0xff` (`CROSSLEVEL_MASK`, `g_target.c:471`).
        required_bits: u32,
        delay_secs: f32,
        fired: bool,
    },
    /// Q2 Rerelease `target_poi` (`rerelease/g_target.cpp:1558`).
    PointOfInterest {
        stage: u32,
        active: bool,
    },
    /// Q2 Rerelease `target_healthbar` (`rerelease/g_target.cpp:1803`).
    HealthBar {
        boss_name: String,
        target_entity: Option<EntityId>,
        active: bool,
    },
    /// MG1/DOPA & MG3 Realm Ring (`item_draught_*` `±2048Z` plane shift).
    RealmRing {
        z_shift: f32,
    },
    /// MG3 Sacrifice Altar (`trigger_sacrifice_counter`).
    SacrificeAltar {
        required_sacrifices: u32,
        current_sacrifices: u32,
    },
    /// MG3 Weapon Upgrade Shrine (`item_upgrade_*` `parm10..15`).
    WeaponUpgradeShrine {
        parm_slot: u8,
        upgrade_name: String,
        claimed: bool,
    },
    /// Q3 `target_give`.
    GiveItems {
        items: Vec<String>,
    },
    /// Q3 `target_remove_powerups`.
    RemovePowerups,
    /// Q3 `target_score`.
    AwardScore {
        points: i32,
    },
    /// Q2 `target_laser` (`quake-2/game/g_target.c:495-660`):
    /// `0.1s` tick, default `dmg = 1`, `DamageFlags::ENERGY`, piercing creatures,
    /// `0x8000_0000` zap bit (8 vs 4 sparks) on activation/re-aim, toggle via bit `1`,
    /// diameter `16`/`4` via bit `64`, color skin via bits `2..=32`.
    Laser {
        movedir: Vec3,
        damage: f32,
        spawnflags: u32,
        diameter: u8,
        color_skin: u32,
        next_think: f32,
        aim_target: Option<Vec3>,
    },
    /// Q3 `target_location`.
    Location {
        label: String,
    },
}

/// Live `target_*` entity instance.
#[derive(Clone, Debug)]
pub struct TargetEntity {
    pub id: EntityId,
    pub targetname: String,
    pub target: Option<String>,
    pub killtarget: Option<String>,
    pub message: Option<String>,
    pub origin: Vec3,
    pub kind: TargetKind,
}

/// Configuration for constructing a `target_speaker` entity (`g_target.c:66-127`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeakerConfig<'a> {
    pub raw_noise: &'a str,
    pub volume: f32,
    pub attenuation: f32,
    pub rerelease: bool,
    pub spawnflags: i32,
}

impl TargetEntity {
    pub fn speaker(
        id: EntityId,
        targetname: impl Into<String>,
        origin: Vec3,
        cfg: SpeakerConfig<'_>,
    ) -> Self {
        let (noise, vol, attn, initial_play) = speaker_setup(
            cfg.raw_noise,
            cfg.volume as f64,
            cfg.attenuation as f64,
            cfg.rerelease,
            cfg.spawnflags,
        );
        Self {
            id,
            targetname: targetname.into(),
            target: None,
            killtarget: None,
            message: None,
            origin,
            kind: TargetKind::Speaker {
                noise,
                volume: vol as f32,
                attenuation: attn as f32,
                looped: (cfg.spawnflags & 3) != 0,
                playing: initial_play,
            },
        }
    }
    pub fn laser(
        id: EntityId,
        targetname: impl Into<String>,
        origin: Vec3,
        movedir: Vec3,
        damage: Option<f32>,
        spawnflags: u32,
    ) -> Self {
        let diameter = if (spawnflags & 64) != 0 { 16 } else { 4 };
        let color_skin = if (spawnflags & 2) != 0 {
            0xf2f2_f0f0
        } else if (spawnflags & 4) != 0 {
            0xd0d1_d2d3
        } else if (spawnflags & 8) != 0 {
            0xf3f3_f1f1
        } else if (spawnflags & 16) != 0 {
            0xdcdd_dedf
        } else if (spawnflags & 32) != 0 {
            0xe0e1_e2e3
        } else {
            0
        };
        let initial_flags = if (spawnflags & 1) != 0 {
            spawnflags | 0x8000_0000
        } else {
            spawnflags
        };
        Self {
            id,
            targetname: targetname.into(),
            target: None,
            killtarget: None,
            message: None,
            origin,
            kind: TargetKind::Laser {
                movedir: normalize3_or_zero(movedir),
                damage: damage.unwrap_or(1.0),
                spawnflags: initial_flags,
                diameter,
                color_skin,
                next_think: 0.0,
                aim_target: None,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Hub Persistence (`map$spawnpoint`, `crosslevel_flags & 0xff`, per-map state)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedMapHubState {
    pub map_name: String,
    pub opened_doors: Vec<EntityId>,
    pub killed_entities: Vec<EntityId>,
    pub found_secrets: u32,
    pub found_goals: u32,
}

/// Unified hub/unit persistence state carried across `target_changelevel` transitions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HubPersistenceState {
    pub current_map: String,
    pub pending_map: Option<String>,
    pub pending_spawnpoint: Option<String>,
    pub pending_new_unit: bool,
    /// Strictly masked with `CROSSLEVEL_MASK` (`0xff`) per `g_target.c:297, 471`!
    pub crosslevel_flags: u32,
    /// 6-bit Q1/MG1 sigil mask (`E1..E6`).
    pub sigil_flags: u32,
    pub keys_mask: u32,
    pub power_cube_count: u8,
    pub max_health_bonus: i32,
    pub helpmessage1: String,
    pub helpmessage2: String,
    pub helpchanged: u32,
    pub total_goals: u32,
    pub found_goals: u32,
    pub total_secrets: u32,
    pub found_secrets: u32,
    pub saved_maps: BTreeMap<String, SavedMapHubState>,
}

impl HubPersistenceState {
    pub fn new(current_map: impl Into<String>) -> Self {
        Self {
            current_map: current_map.into(),
            ..Self::default()
        }
    }

    pub fn set_crosslevel_bits(&mut self, spawnflags: u32) {
        self.crosslevel_flags =
            (self.crosslevel_flags | (spawnflags & CROSSLEVEL_MASK)) & CROSSLEVEL_MASK;
    }

    pub fn matches_crosslevel_bits(&self, spawnflags: u32) -> bool {
        let masked = spawnflags & CROSSLEVEL_MASK;
        masked != 0 && (self.crosslevel_flags & masked) == masked
    }

    pub fn apply_changelevel(&mut self, raw_map: &str) -> ParsedChangelevel {
        let parsed = parse_changelevel_target(&self.current_map, raw_map);
        if parsed.clear_crosslevel_unit {
            self.crosslevel_flags = 0;
            self.keys_mask = 0;
            self.power_cube_count = 0;
            self.saved_maps.clear();
        }
        self.pending_map = Some(parsed.map.clone());
        self.pending_spawnpoint = if parsed.spawnpoint.is_empty() {
            None
        } else {
            Some(parsed.spawnpoint.clone())
        };
        self.pending_new_unit = parsed.clear_crosslevel_unit;
        parsed
    }
}

// ---------------------------------------------------------------------------
// Gibbable Corpse Queue (`BODY_QUEUE_SIZE = 8`, `GIB_HEALTH = -40`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct CorpseSlot {
    pub id: EntityId,
    pub origin: Vec3,
    pub health: i32,
    pub gibbed: bool,
}

/// Fixed-size ring-buffer corpse queue matching `quake-iii-arena/code/game/g_client.c`.
#[derive(Clone, Debug)]
pub struct CorpseQueue {
    slots: Vec<CorpseSlot>,
    next_index: usize,
    max_slots: usize,
    gib_health: i32,
    inclusive_gib: bool,
}

impl Default for CorpseQueue {
    fn default() -> Self {
        Self::new(BODY_QUEUE_SIZE, Q3_GIB_HEALTH, true)
    }
}

impl CorpseQueue {
    pub fn new(max_slots: usize, gib_health: i32, inclusive_gib: bool) -> Self {
        Self {
            slots: Vec::with_capacity(max_slots),
            next_index: 0,
            max_slots: max_slots.max(1),
            gib_health,
            inclusive_gib,
        }
    }

    pub fn push_corpse(&mut self, id: EntityId, origin: Vec3, initial_health: i32) -> usize {
        let slot = CorpseSlot {
            id,
            origin,
            health: initial_health,
            gibbed: false,
        };
        if self.slots.len() < self.max_slots {
            let idx = self.slots.len();
            self.slots.push(slot);
            self.next_index = (idx + 1) % self.max_slots;
            idx
        } else {
            let idx = self.next_index;
            self.slots[idx] = slot;
            self.next_index = (idx + 1) % self.max_slots;
            idx
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Applies damage to a dead corpse in the queue; returns `Some(gib_sound)` if it gibs!
    pub fn damage_corpse(
        &mut self,
        id: EntityId,
        damage: i32,
        bounce_variant: usize,
    ) -> Option<&'static str> {
        let slot = self.slots.iter_mut().find(|s| s.id == id && !s.gibbed)?;
        slot.health -= damage.max(0);
        let should_gib = if self.inclusive_gib {
            slot.health <= self.gib_health
        } else {
            slot.health < self.gib_health
        };
        if should_gib {
            slot.gibbed = true;
            Some(Q3_GIB_IMP_SOUNDS[bounce_variant % Q3_GIB_IMP_SOUNDS.len()])
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Unified Trigger, Target & Breakable Simulation Events & System
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum WorldTriggerEvent {
    FireTarget {
        source: EntityId,
        target: String,
    },
    KillTarget {
        source: EntityId,
        killtarget: String,
    },
    Message {
        source: EntityId,
        text: String,
        sound: Option<&'static str>,
    },
    Hurt {
        trigger: EntityId,
        victim: EntityId,
        damage: f32,
        flags: DamageFlags,
        sound: Option<&'static str>,
    },
    MonsterJump {
        trigger: EntityId,
        monster: EntityId,
        new_velocity: Vec3,
    },
    Teleported {
        trigger: EntityId,
        occupant: EntityId,
        dest_origin: Vec3,
        dest_angles: Vec3,
        exit_velocity: Vec3,
        telefrag_victims: Vec<EntityId>,
        knockback_ms: u32,
    },
    Pushed {
        trigger: EntityId,
        occupant: EntityId,
        new_velocity: Vec3,
        sound: Option<&'static str>,
    },
    BreakableExploded {
        breakable: EntityId,
        center: Vec3,
        damage: f32,
        radius: f32,
    },
    GoalCompleted {
        target_id: EntityId,
        found_goals: u32,
        total_goals: u32,
        sound: String,
    },
    SecretFound {
        target_id: EntityId,
        found_secrets: u32,
        sound: String,
    },
    HelpUpdated {
        is_primary: bool,
        message: String,
        sound: &'static str,
    },
    SpawnEntity {
        classname: String,
        origin: Vec3,
        angles: Vec3,
        velocity: Vec3,
    },
    FireBlaster {
        origin: Vec3,
        dir: Vec3,
        speed: f32,
        damage: f32,
        hyper: bool,
        no_trail: bool,
        sound: &'static str,
    },
    SplashEffect {
        style: u8,
        count: u32,
        origin: Vec3,
        dir: Vec3,
        damage: f32,
        radius: f32,
    },
    TempEntity {
        style: u8,
        origin: Vec3,
    },
    SpeakerChanged {
        target_id: EntityId,
        noise: String,
        volume: f32,
        attenuation: f32,
        playing: bool,
        looped: bool,
    },
    EarthquakeRumble {
        target_id: EntityId,
        intensity: f32,
        sound: &'static str,
    },
    LightRampSample {
        lightstyle_index: usize,
        letter: char,
    },
    ChangeLevel(ParsedChangelevel),
    PoiActivated {
        origin: Vec3,
        stage: u32,
    },
    HealthBarActivated {
        boss_name: String,
        target_entity: Option<EntityId>,
    },
    RealmShifted {
        occupant: EntityId,
        z_shift: f32,
    },
    UpgradeGranted {
        parm_slot: u8,
        upgrade_name: String,
    },
    GiveItems {
        activator: Option<EntityId>,
        items: Vec<String>,
    },
    RemovePowerups {
        activator: Option<EntityId>,
    },
    AwardScore {
        activator: Option<EntityId>,
        points: i32,
    },
    LaserBeamTick {
        target_id: EntityId,
        start: Vec3,
        end: Vec3,
        damage: f32,
        flags: DamageFlags,
        victims: Vec<EntityId>,
        spark_count: u8,
        diameter: u8,
        color_skin: u32,
    },
}

/// Computes exact Q3 parabolic jumppad launch velocity (`g_trigger.c:166-192`).
/// Uses brush midpoint `(mins + maxs) * 0.5` with NO `max(64.0)` height clamp!
pub fn compute_jumppad_velocity(trigger_bounds: Bounds, target_origin: Vec3, gravity: f32) -> Vec3 {
    let origin = scale3(add3(trigger_bounds.min, trigger_bounds.max), 0.5);
    let height = target_origin.z - origin.z;
    let time = if height > 0.0 && gravity > 0.0 {
        (height / (0.5 * gravity)).sqrt()
    } else {
        0.1
    };
    let mut velocity = sub3(target_origin, origin);
    velocity.z = 0.0;
    let dist_xy = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
    let forward_speed = dist_xy / time.max(0.001);
    if dist_xy > 1e-5 {
        velocity.x = (velocity.x / dist_xy) * forward_speed;
        velocity.y = (velocity.y / dist_xy) * forward_speed;
    }
    velocity.z = time * gravity;
    velocity
}

/// Unified container driving triggers, `target_*`, breakables, hub persistence, and corpses.
pub struct TriggerWorld {
    pub triggers: Vec<TriggerEntity>,
    pub targets: Vec<TargetEntity>,
    pub breakables: Vec<BreakableEntity>,
    pub hub: HubPersistenceState,
    pub corpses: CorpseQueue,
    pub lightstyles: Vec<String>,
    pub sim_time: f32,
    /// Classic `id1` `SUB_UseTargets` early `return` after `killtarget` (`progs106/subs.qc:245-255`):
    /// when `true`, an entity with a non-empty `killtarget` removes matching entities and skips firing `target`.
    pub killtarget_skips_target: bool,
}

impl Default for TriggerWorld {
    fn default() -> Self {
        Self::new("start")
    }
}

impl TriggerWorld {
    pub fn new(current_map: impl Into<String>) -> Self {
        Self {
            triggers: Vec::new(),
            targets: Vec::new(),
            breakables: Vec::new(),
            hub: HubPersistenceState::new(current_map),
            corpses: CorpseQueue::default(),
            lightstyles: vec!["m".to_string(); 64],
            sim_time: 0.0,
            killtarget_skips_target: false,
        }
    }

    pub fn with_killtarget_skips_target(mut self, enabled: bool) -> Self {
        self.killtarget_skips_target = enabled;
        self
    }

    /// Removes all triggers, targets, and breakables whose `targetname` matches `killtarget`.
    pub fn remove_by_targetname(&mut self, killtarget: &str) {
        if killtarget.is_empty() {
            return;
        }
        self.triggers
            .retain(|tr| tr.targetname.as_deref() != Some(killtarget));
        self.targets.retain(|tgt| tgt.targetname != killtarget);
        self.breakables
            .retain(|br| br.targetname.as_deref() != Some(killtarget));
    }

    pub fn add_trigger(&mut self, tr: TriggerEntity) {
        self.triggers.push(tr);
    }

    pub fn add_target(&mut self, tgt: TargetEntity) {
        if matches!(tgt.kind, TargetKind::Goal { .. }) {
            self.hub.total_goals += 1;
        }
        if matches!(tgt.kind, TargetKind::Secret { .. }) {
            self.hub.total_secrets += 1;
        }
        self.targets.push(tgt);
    }

    pub fn add_breakable(&mut self, br: BreakableEntity) {
        self.breakables.push(br);
    }

    /// Evaluates Q1 `func_episodegate` / `func_bossgate` presence against `hub.sigil_flags`.
    pub fn evaluate_sigil_gates(&mut self) {
        let sigils = self.hub.sigil_flags;
        for tr in &mut self.triggers {
            if let TriggerKind::SigilGate {
                required_sigil_mask,
                remove_when_matched,
            } = tr.kind
            {
                let matched = (sigils & required_sigil_mask) == required_sigil_mask;
                tr.enabled = if remove_when_matched {
                    !matched
                } else {
                    matched
                };
            }
        }
    }

    /// Applies damage to a breakable (`misc_explobox`, `func_explosive`, `func_breakable`).
    pub fn damage_breakable(
        &mut self,
        breakable_id: EntityId,
        damage: i32,
        events: &mut Vec<WorldTriggerEvent>,
    ) -> bool {
        let now = self.sim_time;
        let Some(br) = self.breakables.iter_mut().find(|b| b.id == breakable_id) else {
            return false;
        };
        if br.destroyed
            || !br.shootable
            || br.pending_explode_at.is_some()
            || damage < br.damage_threshold
        {
            return false;
        }
        br.health -= damage;
        if br.health <= 0 {
            let instant_detonate = br
                .instant_explode_damage_threshold
                .is_some_and(|thr| (damage as f32) >= thr);
            if br.explode_delay_secs > 0.0 && !instant_detonate {
                br.pending_explode_at = Some(now + br.explode_delay_secs);
            } else {
                let center = br.center();
                let dmg = br.explosion_damage;
                let rad = br.explosion_radius;
                let tgt = br.target.clone();
                br.destroyed = true;
                br.visible = false;
                br.solid = false;
                events.push(WorldTriggerEvent::BreakableExploded {
                    breakable: breakable_id,
                    center,
                    damage: dmg,
                    radius: rad,
                });
                if let Some(t) = tgt {
                    events.push(WorldTriggerEvent::FireTarget {
                        source: breakable_id,
                        target: t,
                    });
                }
            }
            return true;
        }
        false
    }

    /// Activates all triggers, breakables, and `target_*` entities matching `targetname`.
    pub fn activate_targetname(
        &mut self,
        targetname: &str,
        activator: Option<EntityId>,
        events: &mut Vec<WorldTriggerEvent>,
    ) {
        let now = self.sim_time;
        let mut chained_targets: Vec<(EntityId, String)> = Vec::new();
        let mut chained_kills: Vec<(EntityId, String)> = Vec::new();

        let skip_target_on_kill = self.killtarget_skips_target;

        // 1. Triggers matching targetname (`trigger_relay`, `trigger_counter`, `trigger_hurt`, targeted `trigger_teleport`)
        for tr in &mut self.triggers {
            if tr.targetname.as_deref() != Some(targetname) {
                continue;
            }
            match &mut tr.kind {
                TriggerKind::Relay => {
                    if let Some(ref msg) = tr.message {
                        events.push(WorldTriggerEvent::Message {
                            source: tr.id,
                            text: msg.clone(),
                            sound: Some("misc/talk.wav"),
                        });
                    }
                    let has_kt = tr.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                    if let Some(ref kt) = tr.killtarget {
                        if !kt.is_empty() {
                            chained_kills.push((tr.id, kt.clone()));
                        }
                    }
                    if !(skip_target_on_kill && has_kt) {
                        if let Some(ref t) = tr.target {
                            chained_targets.push((tr.id, t.clone()));
                        }
                    }
                }
                TriggerKind::Counter { remaining, style } => {
                    if *remaining == 0 {
                        continue;
                    }
                    *remaining -= 1;
                    let text = match (*style, *remaining) {
                        (CounterMessageStyle::Silent, _) => None,
                        (CounterMessageStyle::ClassicQ1, 0)
                        | (CounterMessageStyle::ClassicQ2, 0) => {
                            Some("Sequence completed!".to_string())
                        }
                        (CounterMessageStyle::ClassicQ1, n) if n >= 4 => {
                            Some("There are more to go...".to_string())
                        }
                        (CounterMessageStyle::ClassicQ1, n) => {
                            Some(format!("Only {n} more to go..."))
                        }
                        (CounterMessageStyle::ClassicQ2, n) => Some(format!("{n} more to go...")),
                    };
                    if let Some(msg) = text {
                        events.push(WorldTriggerEvent::Message {
                            source: tr.id,
                            text: msg,
                            sound: Some("misc/talk.wav"),
                        });
                    }
                    if *remaining == 0 {
                        let has_kt = tr.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                        if let Some(ref kt) = tr.killtarget {
                            if !kt.is_empty() {
                                chained_kills.push((tr.id, kt.clone()));
                            }
                        }
                        if !(skip_target_on_kill && has_kt) {
                            if let Some(ref t) = tr.target {
                                chained_targets.push((tr.id, t.clone()));
                            }
                        }
                    }
                }
                TriggerKind::Hurt { .. } => {
                    if tr.spec.toggleable {
                        tr.enabled = !tr.enabled;
                    } else {
                        tr.enabled = true;
                    }
                }
                TriggerKind::Teleport {
                    exit_mode,
                    pulse_until,
                    ..
                } => {
                    tr.enabled = true;
                    if let TeleportExitMode::ForwardSpeed {
                        targeted_pulse_secs: Some(pulse),
                        ..
                    } = *exit_mode
                    {
                        *pulse_until = Some(now + pulse);
                    }
                }
                _ => {
                    tr.enabled = true;
                }
            }
        }

        // 2. Breakables matching targetname (`TRIGGER_SPAWN` reveals, else explodes!)
        for br in &mut self.breakables {
            if br.targetname.as_deref() != Some(targetname) || br.destroyed {
                continue;
            }
            if br.trigger_spawn && !br.visible {
                br.visible = true;
                br.solid = true;
                br.shootable = true;
            } else {
                let center = br.center();
                let dmg = br.explosion_damage;
                let rad = br.explosion_radius;
                br.destroyed = true;
                br.visible = false;
                br.solid = false;
                events.push(WorldTriggerEvent::BreakableExploded {
                    breakable: br.id,
                    center,
                    damage: dmg,
                    radius: rad,
                });
                if let Some(ref t) = br.target {
                    chained_targets.push((br.id, t.clone()));
                }
            }
        }

        // 3. `target_*` entities
        for tgt in &mut self.targets {
            if tgt.targetname != targetname {
                continue;
            }
            let mut fire_children = true;
            match &mut tgt.kind {
                TargetKind::Goal { sound, completed } => {
                    if !*completed {
                        *completed = true;
                        self.hub.found_goals += 1;
                        events.push(WorldTriggerEvent::GoalCompleted {
                            target_id: tgt.id,
                            found_goals: self.hub.found_goals,
                            total_goals: self.hub.total_goals,
                            sound: sound.clone(),
                        });
                    }
                }
                TargetKind::Secret { sound, found } => {
                    if !*found {
                        *found = true;
                        self.hub.found_secrets += 1;
                        events.push(WorldTriggerEvent::SecretFound {
                            target_id: tgt.id,
                            found_secrets: self.hub.found_secrets,
                            sound: sound.clone(),
                        });
                    }
                }
                TargetKind::Help {
                    is_primary,
                    message,
                } => {
                    if *is_primary {
                        self.hub.helpmessage1 = message.clone();
                    } else {
                        self.hub.helpmessage2 = message.clone();
                    }
                    self.hub.helpchanged += 1;
                    events.push(WorldTriggerEvent::HelpUpdated {
                        is_primary: *is_primary,
                        message: message.clone(),
                        sound: "misc/pc_up.wav",
                    });
                }
                TargetKind::Spawner {
                    spawn_classname,
                    angles,
                    speed,
                } => {
                    let fwd = angle_vectors(*angles).forward;
                    events.push(WorldTriggerEvent::SpawnEntity {
                        classname: spawn_classname.clone(),
                        origin: tgt.origin,
                        angles: *angles,
                        velocity: scale3(fwd, *speed),
                    });
                }
                TargetKind::Blaster {
                    dir,
                    speed,
                    damage,
                    hyper,
                    no_trail,
                } => {
                    events.push(WorldTriggerEvent::FireBlaster {
                        origin: tgt.origin,
                        dir: *dir,
                        speed: *speed,
                        damage: *damage,
                        hyper: *hyper,
                        no_trail: *no_trail,
                        sound: "weapons/laser2.wav",
                    });
                }
                TargetKind::Splash {
                    style,
                    count,
                    dir,
                    damage,
                } => {
                    events.push(WorldTriggerEvent::SplashEffect {
                        style: *style,
                        count: *count,
                        origin: tgt.origin,
                        dir: *dir,
                        damage: *damage,
                        radius: if *damage > 0.0 { *damage + 40.0 } else { 0.0 },
                    });
                }
                TargetKind::TempEntity { style } => {
                    events.push(WorldTriggerEvent::TempEntity {
                        style: *style,
                        origin: tgt.origin,
                    });
                }
                TargetKind::Speaker {
                    noise,
                    volume,
                    attenuation,
                    looped,
                    playing,
                } => {
                    if *looped {
                        *playing = !*playing;
                    } else {
                        *playing = true;
                    }
                    events.push(WorldTriggerEvent::SpeakerChanged {
                        target_id: tgt.id,
                        noise: noise.clone(),
                        volume: *volume,
                        attenuation: *attenuation,
                        playing: *playing,
                        looped: *looped,
                    });
                }
                TargetKind::Explosion {
                    damage,
                    delay_secs,
                    pending_at,
                } => {
                    if *delay_secs > 0.0 {
                        *pending_at = Some(now + *delay_secs);
                        fire_children = false; // Children fire AFTER explosion delay (`g_target.c:152-186`)!
                    } else {
                        events.push(WorldTriggerEvent::BreakableExploded {
                            breakable: tgt.id,
                            center: tgt.origin,
                            damage: *damage,
                            radius: if *damage > 0.0 { *damage + 40.0 } else { 0.0 },
                        });
                    }
                }
                TargetKind::Earthquake {
                    duration_secs,
                    intensity,
                    active_until,
                    next_rumble_at,
                } => {
                    *active_until = Some(now + *duration_secs);
                    *next_rumble_at = now;
                    events.push(WorldTriggerEvent::EarthquakeRumble {
                        target_id: tgt.id,
                        intensity: *intensity,
                        sound: "world/quake.wav",
                    });
                }
                TargetKind::LightRamp {
                    active_start,
                    toggle,
                    reversed,
                    ..
                } => {
                    if *toggle && active_start.is_some() {
                        *reversed = !*reversed;
                    }
                    *active_start = Some(now);
                }
                TargetKind::ChangeLevel { raw_map } => {
                    let parsed = self.hub.apply_changelevel(raw_map);
                    events.push(WorldTriggerEvent::ChangeLevel(parsed));
                }
                TargetKind::CrosslevelTrigger { bits, consumed } => {
                    if !*consumed {
                        *consumed = true;
                        self.hub.set_crosslevel_bits(*bits);
                    } else {
                        fire_children = false;
                    }
                }
                TargetKind::CrosslevelTarget { .. } => {
                    fire_children = false;
                }
                TargetKind::PointOfInterest { stage, active } => {
                    *active = true;
                    events.push(WorldTriggerEvent::PoiActivated {
                        origin: tgt.origin,
                        stage: *stage,
                    });
                }
                TargetKind::HealthBar {
                    boss_name,
                    target_entity,
                    active,
                } => {
                    *active = true;
                    events.push(WorldTriggerEvent::HealthBarActivated {
                        boss_name: boss_name.clone(),
                        target_entity: *target_entity,
                    });
                }
                TargetKind::RealmRing { z_shift } => {
                    if let Some(act) = activator {
                        events.push(WorldTriggerEvent::RealmShifted {
                            occupant: act,
                            z_shift: *z_shift,
                        });
                    }
                }
                TargetKind::SacrificeAltar {
                    required_sacrifices,
                    current_sacrifices,
                } => {
                    *current_sacrifices += 1;
                    fire_children = *current_sacrifices >= *required_sacrifices;
                }
                TargetKind::WeaponUpgradeShrine {
                    parm_slot,
                    upgrade_name,
                    claimed,
                } => {
                    if !*claimed {
                        *claimed = true;
                        events.push(WorldTriggerEvent::UpgradeGranted {
                            parm_slot: *parm_slot,
                            upgrade_name: upgrade_name.clone(),
                        });
                    }
                }
                TargetKind::GiveItems { items } => {
                    events.push(WorldTriggerEvent::GiveItems {
                        activator,
                        items: items.clone(),
                    });
                }
                TargetKind::RemovePowerups => {
                    events.push(WorldTriggerEvent::RemovePowerups { activator });
                }
                TargetKind::AwardScore { points } => {
                    events.push(WorldTriggerEvent::AwardScore {
                        activator,
                        points: *points,
                    });
                }
                TargetKind::Laser {
                    spawnflags,
                    next_think,
                    ..
                } => {
                    // Exact `g_target.c:561-583`: `target_laser_use` toggles bit 1; ON sets `0x80000001`.
                    if (*spawnflags & 1) != 0 {
                        *spawnflags &= !1;
                        *next_think = 0.0;
                    } else {
                        *spawnflags |= 0x8000_0001;
                        *next_think = now;
                    }
                }
                TargetKind::Location { .. } => {}
            }

            if fire_children {
                if let Some(ref msg) = tgt.message {
                    events.push(WorldTriggerEvent::Message {
                        source: tgt.id,
                        text: msg.clone(),
                        sound: Some("misc/talk.wav"),
                    });
                }
                let has_kt = tgt.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                if let Some(ref kt) = tgt.killtarget {
                    if !kt.is_empty() {
                        chained_kills.push((tgt.id, kt.clone()));
                    }
                }
                if !(skip_target_on_kill && has_kt) {
                    if let Some(ref t) = tgt.target {
                        chained_targets.push((tgt.id, t.clone()));
                    }
                }
            }
        }

        for (src, kt) in chained_kills {
            self.remove_by_targetname(&kt);
            events.push(WorldTriggerEvent::KillTarget {
                source: src,
                killtarget: kt,
            });
        }
        for (src, t) in chained_targets {
            events.push(WorldTriggerEvent::FireTarget {
                source: src,
                target: t,
            });
        }
    }

    /// Steps all triggers, delayed explosions, earthquakes, lightramps, `crosslevel_target`s,
    /// `trigger_always`, breakable chain delays, and occupant overlaps in ONE unified pass.
    pub fn step(&mut self, occupants: &mut [TriggerOccupant], dt: f32) -> Vec<WorldTriggerEvent> {
        self.sim_time += dt;
        let now = self.sim_time;
        let mut events = Vec::new();
        let mut auto_fire_names: Vec<(EntityId, String)> = Vec::new();

        let skip_target_on_kill = self.killtarget_skips_target;
        let mut step_kills: Vec<(EntityId, String)> = Vec::new();

        // 1. Evaluate `trigger_always` and `target_crosslevel_target`
        for tr in &mut self.triggers {
            if let TriggerKind::Always { fired } = &mut tr.kind {
                if !*fired {
                    *fired = true;
                    let has_kt = tr.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                    if let Some(ref kt) = tr.killtarget {
                        if !kt.is_empty() {
                            step_kills.push((tr.id, kt.clone()));
                        }
                    }
                    if !(skip_target_on_kill && has_kt) {
                        if let Some(ref t) = tr.target {
                            auto_fire_names.push((tr.id, t.clone()));
                        }
                    }
                }
            }
        }
        for tgt in &mut self.targets {
            if let TargetKind::CrosslevelTarget {
                required_bits,
                delay_secs,
                fired,
            } = &mut tgt.kind
            {
                if !*fired && now >= *delay_secs && self.hub.matches_crosslevel_bits(*required_bits)
                {
                    *fired = true;
                    if let Some(ref msg) = tgt.message {
                        events.push(WorldTriggerEvent::Message {
                            source: tgt.id,
                            text: msg.clone(),
                            sound: Some("misc/talk.wav"),
                        });
                    }
                    let has_kt = tgt.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                    if let Some(ref kt) = tgt.killtarget {
                        if !kt.is_empty() {
                            step_kills.push((tgt.id, kt.clone()));
                        }
                    }
                    if !(skip_target_on_kill && has_kt) {
                        if let Some(ref t) = tgt.target {
                            auto_fire_names.push((tgt.id, t.clone()));
                        }
                    }
                }
            }
        }

        // 2. Step pending breakable chain explosions (`0.2s` Q2 `misc_explobox` delay!)
        for br in &mut self.breakables {
            if let Some(at) = br.pending_explode_at {
                if !br.destroyed && now >= at {
                    br.pending_explode_at = None;
                    br.destroyed = true;
                    br.visible = false;
                    br.solid = false;
                    events.push(WorldTriggerEvent::BreakableExploded {
                        breakable: br.id,
                        center: br.center(),
                        damage: br.explosion_damage,
                        radius: br.explosion_radius,
                    });
                    if let Some(ref t) = br.target {
                        auto_fire_names.push((br.id, t.clone()));
                    }
                }
            }
        }

        // 3. Step delayed `target_explosion`, active `target_earthquake`, and `target_lightramp`
        for tgt in &mut self.targets {
            match &mut tgt.kind {
                TargetKind::Explosion {
                    damage, pending_at, ..
                } => {
                    if let Some(at) = *pending_at {
                        if now >= at {
                            *pending_at = None;
                            events.push(WorldTriggerEvent::BreakableExploded {
                                breakable: tgt.id,
                                center: tgt.origin,
                                damage: *damage,
                                radius: if *damage > 0.0 { *damage + 40.0 } else { 0.0 },
                            });
                            let has_kt = tgt.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                            if let Some(ref kt) = tgt.killtarget {
                                if !kt.is_empty() {
                                    step_kills.push((tgt.id, kt.clone()));
                                }
                            }
                            if !(skip_target_on_kill && has_kt) {
                                if let Some(ref t) = tgt.target {
                                    auto_fire_names.push((tgt.id, t.clone()));
                                }
                            }
                        }
                    }
                }
                TargetKind::Earthquake {
                    intensity,
                    active_until,
                    next_rumble_at,
                    ..
                } => {
                    if let Some(until) = *active_until {
                        if now >= until {
                            *active_until = None;
                        } else if now >= *next_rumble_at {
                            *next_rumble_at = now + 0.1;
                            for occ in occupants.iter_mut() {
                                if occ.on_ground && occ.is_player {
                                    occ.velocity.z += (*intensity * 0.15).min(80.0);
                                }
                            }
                            events.push(WorldTriggerEvent::EarthquakeRumble {
                                target_id: tgt.id,
                                intensity: *intensity,
                                sound: "world/quake.wav",
                            });
                        }
                    }
                }
                TargetKind::LightRamp {
                    lightstyle_index,
                    start_letter,
                    end_letter,
                    duration_secs,
                    active_start,
                    reversed,
                    ..
                } => {
                    if let Some(start_t) = *active_start {
                        let frac = ((now - start_t) / (*duration_secs).max(0.01)).clamp(0.0, 1.0);
                        let (a, b) = if *reversed {
                            (*end_letter, *start_letter)
                        } else {
                            (*start_letter, *end_letter)
                        };
                        let code = (a as f32 + (b as f32 - a as f32) * frac)
                            .round()
                            .clamp(b'a' as f32, b'z' as f32)
                            as u8;
                        let ch = code as char;
                        if let Some(slot) = self.lightstyles.get_mut(*lightstyle_index) {
                            *slot = ch.to_string();
                        }
                        events.push(WorldTriggerEvent::LightRampSample {
                            lightstyle_index: *lightstyle_index,
                            letter: ch,
                        });
                        if frac >= 1.0 {
                            *active_start = None;
                        }
                    }
                }
                TargetKind::Laser {
                    movedir,
                    damage,
                    spawnflags,
                    diameter,
                    color_skin,
                    next_think,
                    aim_target,
                } if (*spawnflags & 1) != 0 && now >= *next_think => {
                    // Exact `quake-2/game/g_target.c:495-560` (`target_laser_think`):
                    if let Some(target_pt) = *aim_target {
                        let new_dir = normalize3_or_zero(sub3(target_pt, tgt.origin));
                        if length3(sub3(new_dir, *movedir)) > 1e-4 {
                            *movedir = new_dir;
                            *spawnflags |= 0x8000_0000;
                        }
                    }
                    let spark_count: u8 = if (*spawnflags & 0x8000_0000) != 0 {
                        *spawnflags &= !0x8000_0000;
                        8
                    } else {
                        4
                    };
                    let start = tgt.origin;
                    let end = add3(start, scale3(*movedir, 2048.0));
                    // Pierce all living creatures along the 2048u ray, respecting `immune_to_laser`!
                    let mut hits: Vec<(f32, EntityId)> = Vec::new();
                    for occ in occupants.iter() {
                        if !occ.alive || (!occ.is_player && !occ.is_monster) || occ.immune_to_laser
                        {
                            continue;
                        }
                        if let Some(t_hit) =
                            ray_intersects_aabb(start, *movedir, 2048.0, &occ.world_bounds())
                        {
                            hits.push((t_hit, occ.id));
                        }
                    }
                    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let victims: Vec<EntityId> = hits.into_iter().map(|(_, id)| id).collect();
                    *next_think = now + 0.1; // FRAMETIME = 0.1s
                    events.push(WorldTriggerEvent::LaserBeamTick {
                        target_id: tgt.id,
                        start,
                        end,
                        damage: *damage,
                        flags: DamageFlags::ENERGY,
                        victims,
                        spark_count,
                        diameter: *diameter,
                        color_skin: *color_skin,
                    });
                }
                _ => {}
            }
        }

        // 4. Step trigger brush overlaps across all occupants
        let occ_snapshot: Vec<TriggerOccupant> = occupants.to_vec();
        for tr in &mut self.triggers {
            if !tr.enabled {
                continue;
            }
            // Expire targeted Q1 teleport 0.2s pulse window
            if let TriggerKind::Teleport {
                pulse_until: Some(until),
                ..
            } = tr.kind
            {
                if now > until {
                    tr.enabled = false;
                    continue;
                }
            }
            if let TriggerKind::Multiple { cooldown } = &mut tr.kind {
                if *cooldown > 0.0 {
                    *cooldown = (*cooldown - dt).max(0.0);
                    continue;
                }
            }
            if let TriggerKind::Hurt { tick_cooldown, .. } = &mut tr.kind {
                if *tick_cooldown > 0.0 {
                    *tick_cooldown = (*tick_cooldown - dt).max(0.0);
                    continue;
                }
            }

            let mut fired_once_or_multi = false;
            let mut hurt_triggered = false;

            for occ in occupants.iter_mut() {
                if !occ.alive && !occ.is_grenade {
                    continue;
                }
                if !bounds_overlap(&tr.bounds, &occ.world_bounds()) {
                    continue;
                }

                match tr.kind {
                    TriggerKind::Multiple { .. } => {
                        if occ.is_player {
                            fired_once_or_multi = true;
                        }
                    }
                    TriggerKind::Once { fired } => {
                        if occ.is_player && !fired {
                            fired_once_or_multi = true;
                        }
                    }
                    TriggerKind::Hurt {
                        damage,
                        silent,
                        no_protection,
                        hurt_monsters,
                        ..
                    } => {
                        if occ.is_player || (hurt_monsters && occ.is_monster) {
                            let mut flags = DamageFlags::NONE;
                            if no_protection {
                                flags = flags | DamageFlags::NO_PROTECTION;
                            }
                            events.push(WorldTriggerEvent::Hurt {
                                trigger: tr.id,
                                victim: occ.id,
                                damage,
                                flags,
                                sound: if silent {
                                    None
                                } else {
                                    Some("world/electro.wav")
                                },
                            });
                            hurt_triggered = true;
                        }
                    }
                    TriggerKind::MonsterJump {
                        movedir,
                        speed,
                        height,
                    } => {
                        // Exact `triggers.qc:609-641`: ONLY grounded walking monsters, NEVER players!
                        if occ.is_monster && !occ.is_player && !occ.is_flying_or_swimming {
                            occ.velocity.x = movedir.x * speed;
                            occ.velocity.y = movedir.y * speed;
                            if occ.on_ground {
                                occ.on_ground = false;
                                occ.velocity.z = height;
                            }
                            events.push(WorldTriggerEvent::MonsterJump {
                                trigger: tr.id,
                                monster: occ.id,
                                new_velocity: occ.velocity,
                            });
                        }
                    }
                    TriggerKind::Teleport {
                        dest_origin,
                        dest_angles,
                        player_only,
                        exit_mode,
                        ..
                    } => {
                        if player_only && !occ.is_player {
                            continue;
                        }
                        if !occ.is_player && !occ.is_monster {
                            continue;
                        }
                        let (exit_vel, z_ofs, kb_ms) = match exit_mode {
                            TeleportExitMode::ForwardSpeed {
                                speed,
                                dest_z_offset,
                                ..
                            } => {
                                let fwd = angle_vectors(vec3(0.0, dest_angles.y, 0.0)).forward;
                                (scale3(fwd, speed), dest_z_offset, 0)
                            }
                            TeleportExitMode::ZeroVelocity {
                                dest_z_offset,
                                pm_time_ms,
                                ..
                            } => (vec3(0.0, 0.0, 0.0), dest_z_offset, pm_time_ms),
                            TeleportExitMode::Forward3DTelefrag {
                                speed,
                                dest_z_offset,
                                knockback_ms,
                            } => {
                                let fwd = angle_vectors(dest_angles).forward;
                                (scale3(fwd, speed), dest_z_offset, knockback_ms)
                            }
                        };
                        let final_pos = vec3(dest_origin.x, dest_origin.y, dest_origin.z + z_ofs);
                        let dest_box = Bounds {
                            min: add3(final_pos, occ.mins),
                            max: add3(final_pos, occ.maxs),
                        };
                        let mut telefragged = Vec::new();
                        let mut arriving_monster_telefragged = false;
                        for other in &occ_snapshot {
                            if other.id != occ.id
                                && other.alive
                                && bounds_overlap(&dest_box, &other.world_bounds())
                            {
                                // Exact `quake/progs106/triggers.qc:318-340` (`tdeath_touch`):
                                // If a non-player monster teleports onto a player, the MONSTER explodes
                                // (`50000` dmg) and the player is NOT telefragged!
                                if !occ.is_player && other.is_player {
                                    arriving_monster_telefragged = true;
                                } else {
                                    telefragged.push(other.id);
                                }
                            }
                        }
                        if arriving_monster_telefragged {
                            telefragged.push(occ.id);
                            occ.alive = false;
                        }
                        occ.origin = final_pos;
                        occ.velocity = exit_vel;
                        occ.on_ground = false;
                        events.push(WorldTriggerEvent::Teleported {
                            trigger: tr.id,
                            occupant: occ.id,
                            dest_origin: final_pos,
                            dest_angles,
                            exit_velocity: exit_vel,
                            telefrag_victims: telefragged,
                            knockback_ms: kb_ms,
                        });
                    }
                    TriggerKind::Push(push_mode) => match push_mode {
                        PushMode::Directional {
                            movedir,
                            speed,
                            multiplier,
                            push_once,
                            sound,
                        } => {
                            let effective = if occ.is_grenade {
                                speed * (multiplier * 0.5)
                            } else {
                                speed * multiplier
                            };
                            occ.velocity = scale3(movedir, effective);
                            occ.on_ground = false;
                            events.push(WorldTriggerEvent::Pushed {
                                trigger: tr.id,
                                occupant: occ.id,
                                new_velocity: occ.velocity,
                                sound,
                            });
                            if push_once {
                                tr.enabled = false;
                                break;
                            }
                        }
                        PushMode::ParabolicJumpPad {
                            target_origin,
                            gravity,
                            blocked_by_flight,
                        } => {
                            if blocked_by_flight && occ.has_flight_powerup {
                                continue;
                            }
                            let vel = compute_jumppad_velocity(tr.bounds, target_origin, gravity);
                            occ.velocity = vel;
                            occ.on_ground = false;
                            events.push(WorldTriggerEvent::Pushed {
                                trigger: tr.id,
                                occupant: occ.id,
                                new_velocity: vel,
                                sound: Some("sound/world/jumppad.wav"),
                            });
                        }
                    },
                    _ => {}
                }
            }

            if fired_once_or_multi {
                match &mut tr.kind {
                    TriggerKind::Multiple { cooldown } => {
                        *cooldown = tr.spec.wait_secs.max(0.2);
                    }
                    TriggerKind::Once { fired } => {
                        *fired = true;
                        tr.enabled = false;
                    }
                    _ => {}
                }
                if let Some(ref msg) = tr.message {
                    events.push(WorldTriggerEvent::Message {
                        source: tr.id,
                        text: msg.clone(),
                        sound: Some("misc/talk.wav"),
                    });
                }
                let has_kt = tr.killtarget.as_deref().is_some_and(|s| !s.is_empty());
                if let Some(ref kt) = tr.killtarget {
                    if !kt.is_empty() {
                        step_kills.push((tr.id, kt.clone()));
                    }
                }
                if !(skip_target_on_kill && has_kt) {
                    if let Some(ref t) = tr.target {
                        auto_fire_names.push((tr.id, t.clone()));
                    }
                }
            }

            if hurt_triggered {
                if let TriggerKind::Hurt {
                    slow,
                    tick_cooldown,
                    ..
                } = &mut tr.kind
                {
                    *tick_cooldown = if *slow { 1.0 } else { 0.1 };
                }
            }
        }

        for (src, kt) in step_kills {
            self.remove_by_targetname(&kt);
            events.push(WorldTriggerEvent::KillTarget {
                source: src,
                killtarget: kt,
            });
        }
        for (src, target_name) in auto_fire_names {
            events.push(WorldTriggerEvent::FireTarget {
                source: src,
                target: target_name.clone(),
            });
            self.activate_targetname(&target_name, Some(src), &mut events);
        }

        events
    }
}

fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x
        && a.max.x >= b.min.x
        && a.min.y <= b.max.y
        && a.max.y >= b.min.y
        && a.min.z <= b.max.z
        && a.max.z >= b.min.z
}

fn ray_intersects_aabb(origin: Vec3, dir: Vec3, max_dist: f32, bounds: &Bounds) -> Option<f32> {
    if dot3(dir, dir) < 1e-8 {
        return None;
    }
    let mut tmin = 0.0_f32;
    let mut tmax = max_dist;
    for (o, d, bmin, bmax) in [
        (origin.x, dir.x, bounds.min.x, bounds.max.x),
        (origin.y, dir.y, bounds.min.y, bounds.max.y),
        (origin.z, dir.z, bounds.min.z, bounds.max.z),
    ] {
        if d.abs() < 1e-6 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (bmin - o) * inv;
            let mut t2 = (bmax - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}
