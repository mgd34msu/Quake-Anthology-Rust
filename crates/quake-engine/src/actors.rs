// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified monster, charmed ally, KEX `.nav` bot, and Q3 AAS/fuzzy-weight bot actor runtime.
//!
//! Zero game-family enums or branches: every monster, charmed ally, KEX `.nav`
//! bot, and Q3 AAS/fuzzy bot is parameterized via pure per-instance capability
//! structs (`MonsterSpeciesSpec`, `PerceptionSpec`, `PainRule`, `GibRule`,
//! `InfightRule`, `AttackSpec`, `PowerArmorSpec`, `DeathSequenceSpec`,
//! `BossSpecialSpec`) and shares one unified perception, faction, and world
//! simulation tick (`ActorWorld::step`).

use std::collections::HashMap;

use quake_bots::behavior::rerelease::brain::BotBrainMemory;
use quake_bots::navigation::nav::KexNavigationAsset;
use quake_bots::{
    activation_order, bot_feeling_bad, bot_rocketjump_ok, bot_wants_chase, bot_wants_retreat,
    chat_chance_refused, pickup_utility,
};
use quake_content::q1_charmed::{charmed_band, hipnotic_fov_reject, target_too_far, CharmedBand};
use quake_core::math::{add3, angle_vectors, dot3, length3, normalize3_or_zero, scale3, sub3};
pub use quake_network::unified_snapshot_codec::EntityEra;

use crate::contracts::{vec3, ContentMask, DamageFlags, EntityId, TraceProfile, Vec3};
use crate::inventory::extra_damage_flags;
use crate::spatial::UnifiedWorld;

/// Exact Q2 Rogue / Rerelease `MOD_CHAINFIST` (`g_local.h:1059`) — bypasses Nightmare pain immunity!
pub const MOD_CHAINFIST: u32 = 40;

/// Exact Q2 Rogue / Rerelease `MOD_TESLA` (`g_local.h:1064`, `m_shambler.cpp:314`).
pub const MOD_TESLA: u32 = 45;

// ---------------------------------------------------------------------------
// Unified Factions & Perception
// ---------------------------------------------------------------------------

/// Stable faction identifier shared by players, monsters, charmed allies, and bots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FactionId(pub u16);

impl FactionId {
    pub const NEUTRAL: Self = Self(0);
    pub const PLAYER: Self = Self(1);
    pub const MONSTER: Self = Self(2);
    pub const GOOD_GUY: Self = Self(3);
    pub const CHARMED: Self = Self(4);
    pub const TEAM_RED: Self = Self(5);
    pub const TEAM_BLUE: Self = Self(6);
    pub const FFA_BOT_BASE: Self = Self(100);
}

/// Relationship between two actors / factions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactionRelation {
    Friendly,
    Neutral,
    Hostile,
}

/// Unified faction relation evaluator shared across monsters, charmed allies, and bots.
#[derive(Clone, Debug, Default)]
pub struct FactionMatrix {
    overrides: HashMap<(FactionId, FactionId), FactionRelation>,
}

impl FactionMatrix {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_relation(&mut self, a: FactionId, b: FactionId, rel: FactionRelation) {
        self.overrides.insert((a, b), rel);
        self.overrides.insert((b, a), rel);
    }

    pub fn relation(
        &self,
        a_faction: FactionId,
        a_owner: Option<EntityId>,
        a_id: EntityId,
        b_faction: FactionId,
        b_owner: Option<EntityId>,
        b_id: EntityId,
    ) -> FactionRelation {
        if a_id == b_id {
            return FactionRelation::Friendly;
        }
        if a_owner == Some(b_id) || b_owner == Some(a_id) {
            return FactionRelation::Friendly;
        }
        if let (Some(oa), Some(ob)) = (a_owner, b_owner) {
            if oa == ob {
                return FactionRelation::Friendly;
            }
        }
        if let Some(&rel) = self.overrides.get(&(a_faction, b_faction)) {
            return rel;
        }
        if a_faction == FactionId::NEUTRAL || b_faction == FactionId::NEUTRAL {
            return FactionRelation::Neutral;
        }
        if a_faction == FactionId::GOOD_GUY || b_faction == FactionId::GOOD_GUY {
            if a_faction == FactionId::PLAYER || b_faction == FactionId::PLAYER {
                return FactionRelation::Friendly;
            }
            return FactionRelation::Neutral;
        }
        if a_faction == b_faction {
            if a_faction.0 >= FactionId::FFA_BOT_BASE.0 {
                return FactionRelation::Hostile;
            }
            return FactionRelation::Friendly;
        }
        if (a_faction == FactionId::PLAYER && b_faction == FactionId::CHARMED)
            || (a_faction == FactionId::CHARMED && b_faction == FactionId::PLAYER)
        {
            return FactionRelation::Friendly;
        }
        FactionRelation::Hostile
    }
}

/// Per-actor perception parameters (LOS, melee threshold, FOV, sound wake, trails).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerceptionSpec {
    /// Melee range threshold (`120.0` Q1 `RANGE_MELEE`, `80.0` Classic Q2 `MELEE_DISTANCE`, `20.0` Q2 Rerelease `RANGE_MELEE`).
    pub melee_distance: f32,
    pub near_distance: f32,
    pub mid_distance: f32,
    pub sight_range: f32,
    /// Forward dot threshold for `infront` checks (`0.3` in Q1/Classic Q2, `-0.30` in Q2 Rerelease).
    pub fov_cos: f32,
    /// Narrowed forward dot threshold for unalerted `AMBUSH` monsters (`0.15` in Q2 Rerelease `g_ai.cpp:461`).
    pub ambush_fov_cos: f32,
    /// Optional Classic Q2 `client->light_level <= 5` darkness stealth threshold (`Some(5)` Classic Q2, `None` Q2 Rerelease).
    pub light_stealth_max: Option<u8>,
    /// Eye offset from entity origin (`+25` walk/fly Q1, `+10` swim Q1, species viewheight Q2/bots).
    pub view_ofs_z: f32,
    pub sound_wake_radius: f32,
    pub sound_requires_los: bool,
    pub ambush_hears_in_los: bool,
    pub defer_sight_sound_until_los: bool,
    pub use_player_trail: bool,
    pub use_point_combat: bool,
    pub invis_revealed_by_flag_or_fire: bool,
}

impl PerceptionSpec {
    /// Q1 walking/flying monster perception (`progs106/ai.qc`, `monsters.qc`).
    pub const fn q1_standard(swimming: bool) -> Self {
        Self {
            melee_distance: 120.0,
            near_distance: 500.0,
            mid_distance: 1000.0,
            sight_range: 2048.0,
            fov_cos: 0.3,
            ambush_fov_cos: 0.3,
            light_stealth_max: None,
            view_ofs_z: if swimming { 10.0 } else { 25.0 },
            sound_wake_radius: 1000.0,
            sound_requires_los: false,
            ambush_hears_in_los: false,
            defer_sight_sound_until_los: false,
            use_player_trail: false,
            use_point_combat: false,
            invis_revealed_by_flag_or_fire: false,
        }
    }

    /// Classic Q2 monster perception (`quake-2/game/g_local.h:80`, `g_ai.c:553`).
    pub const fn q2_standard(view_ofs_z: f32) -> Self {
        Self {
            melee_distance: 80.0,
            near_distance: 500.0,
            mid_distance: 1000.0,
            sight_range: 2048.0,
            fov_cos: 0.3,
            ambush_fov_cos: 0.3,
            light_stealth_max: Some(5),
            view_ofs_z,
            sound_wake_radius: 1000.0,
            sound_requires_los: false,
            ambush_hears_in_los: true,
            defer_sight_sound_until_los: true,
            use_player_trail: true,
            use_point_combat: true,
            invis_revealed_by_flag_or_fire: false,
        }
    }

    /// Q2 Rerelease monster perception (`quake2-rerelease-dll/rerelease/g_local.h:2296-2298`, `g_ai.cpp:458-464`):
    /// `20.0 / 440.0 / 940.0` range bands, `fov_cos = -0.30` (`0.15` when unalerted ambush), and NO `light_level <= 5` stealth!
    pub const fn q2_rerelease() -> Self {
        Self {
            melee_distance: 20.0,
            near_distance: 440.0,
            mid_distance: 940.0,
            sight_range: 2048.0,
            fov_cos: -0.30,
            ambush_fov_cos: 0.15,
            light_stealth_max: None,
            view_ofs_z: 25.0,
            sound_wake_radius: 1000.0,
            sound_requires_los: false,
            ambush_hears_in_los: true,
            defer_sight_sound_until_los: true,
            use_player_trail: true,
            use_point_combat: true,
            invis_revealed_by_flag_or_fire: false,
        }
    }

    /// Arena bot perception (`quake-iii-arena/code/game/ai_dmq3.c`).
    pub const fn arena_bot() -> Self {
        Self {
            melee_distance: 64.0,
            near_distance: 512.0,
            mid_distance: 1024.0,
            sight_range: 4096.0,
            fov_cos: 0.2,
            ambush_fov_cos: 0.2,
            light_stealth_max: None,
            view_ofs_z: 26.0,
            sound_wake_radius: 1024.0,
            sound_requires_los: false,
            ambush_hears_in_los: true,
            defer_sight_sound_until_los: false,
            use_player_trail: false,
            use_point_combat: false,
            invis_revealed_by_flag_or_fire: true,
        }
    }

    #[inline]
    pub const fn with_view_ofs_z(mut self, view_ofs_z: f32) -> Self {
        self.view_ofs_z = view_ofs_z;
        self
    }

    /// Evaluates `infront` cone (`dot > ambush_fov_cos` when unalerted ambush, else `dot > fov_cos`).
    #[inline]
    pub fn in_front(&self, forward: Vec3, to_target_dir: Vec3, unalerted_ambush: bool) -> bool {
        let threshold = if unalerted_ambush {
            self.ambush_fov_cos
        } else {
            self.fov_cos
        };
        dot3(forward, to_target_dir) > threshold
    }

    /// Returns `true` when `light_level` conceals a quiet player in darkness (`Classic Q2 <= 5`, `false` in Q2 Rerelease).
    #[inline]
    pub const fn concealed_by_darkness(&self, light_level: u8) -> bool {
        match self.light_stealth_max {
            Some(max_l) => light_level <= max_l,
            None => false,
        }
    }
}

/// Range classification computed uniformly from `PerceptionSpec`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeBand {
    Melee,
    Near,
    Mid,
    Far,
}

impl PerceptionSpec {
    #[inline]
    pub fn classify_range(&self, dist: f32) -> RangeBand {
        if dist < self.melee_distance {
            RangeBand::Melee
        } else if dist < self.near_distance {
            RangeBand::Near
        } else if dist < self.mid_distance {
            RangeBand::Mid
        } else {
            RangeBand::Far
        }
    }
}

// ---------------------------------------------------------------------------
// Monster Capability Specifications (Pure Data)
// ---------------------------------------------------------------------------

/// Locomotion medium for monster collision and infighting parity checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocomotionKind {
    Walk,
    Fly,
    Swim,
    Stationary,
}

/// Per-species pain flinch and knockdown rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PainRule {
    /// Immune to pain flinching (`monster_tarbaby`, `monster_kamikaze`, `monster_boss3_stand`).
    None,
    /// Flinches unconditionally whenever `time >= pain_finished` (0 damage threshold).
    CooldownOnly {
        cooldown: f32,
        anim_secs: f32,
        play_sound: bool,
    },
    /// Always flinches and never checks `pain_finished` (`monster_dog`, even on Nightmare).
    Always { anim_secs: f32, play_sound: bool },
    /// Flinches if `roll01 * scale <= damage`.
    RandomDamageScale {
        scale: f32,
        cooldown: f32,
        anim_secs: f32,
        check_pain_finished: bool,
        always_flinch_after_secs: Option<f32>,
        immune_while_leaping: bool,
        always_play_sound: bool,
    },
    /// Flinches with fixed probability when `time >= pain_finished` (`monster_wrath`).
    Chance {
        probability: f32,
        cooldown: f32,
        anim_secs: f32,
    },
    /// Exact `progs106/zombie.qc:339-385` `inpain` 2-knockdown state machine.
    ZombieKnockdown {
        ignore_below: i32,
        instant_down_at: i32,
        gib_single_hit_at: i32,
        down_duration_secs: f32,
        fast_pain_window_secs: f32,
    },
    /// Threshold-based pain with optional `< 50%` HP bloody skin swap (`Q2` monsters).
    ThresholdWithBloodySkin {
        threshold: i32,
        cooldown: f32,
        anim_secs: f32,
        damaged_skin: u8,
    },
}

/// Gib threshold & model specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GibRule {
    /// Threshold compared via strict `<` (`health < gib_health`), unless `inclusive_check` is true.
    pub gib_health: i32,
    /// Q1/Q2 use strict `<`; Q3 corpses use `<= -40`.
    pub inclusive_check: bool,
    /// Always gibs on lethal kill (`monster_zombie`, `monster_szombie`, `monster_mummy`).
    pub always_gib: bool,
    /// Never spawns head/meat gibs (`monster_tarbaby`, bosses, morph, sword, decoy, ghost).
    pub never_meat_gib: bool,
    /// Non-human species head model (NEVER `progs/h_player.mdl` for non-human monsters).
    pub head_model: Option<&'static str>,
    /// Three chunk gib models thrown on gib.
    pub gib_models: [&'static str; 3],
}

impl GibRule {
    #[inline]
    pub fn should_gib(&self, health: i32) -> bool {
        if self.never_meat_gib {
            return false;
        }
        if self.always_gib {
            return health <= 0;
        }
        if self.inclusive_check {
            health <= self.gib_health
        } else {
            health < self.gib_health
        }
    }
}

/// Infighting eligibility rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfightRule {
    /// True for Q1 `monster_army` Grunt-vs-Grunt exception (`combat.qc:180-194`).
    pub allow_same_class: bool,
    /// True for Q2 bosses/tanks/turrets/medics (`AI_IGNORE_SHOTS`).
    pub ignore_shots: bool,
    /// True for Q2 `(FL_FLY | FL_SWIM)` locomotion matching.
    pub require_locomotion_match: bool,
    /// True for `misc_insane`, `monster_decoy`, and charmed allies.
    pub never_mad_at_player: bool,
}

/// Ranged attack decision policy (`CheckAttack` / `OgreCheckAttack` / `ShamCheckAttack` / `M_CheckAttack`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AttackCheckMode {
    /// Melee-only or non-ranged species (`monster_knight`, Classic `berserk`, Classic `baseq2` `brain`).
    MeleeOnly,
    /// Unconditional 100% missile fire within `max_range` when LOS is clear (`OgreCheckAttack`, `ShamCheckAttack`).
    UnconditionalInRange {
        max_range: f32,
        cooldown_base: f32,
        cooldown_rand: f32,
    },
    /// Range-banded firing probability table (Q1 `CheckAttack`/`WizardCheckAttack` & Q2 `M_CheckAttack`).
    RangeChances {
        melee: f32,
        near: f32,
        mid: f32,
        far: f32,
        stand_ground: f32,
        easy_scale: f32,
        hard_scale: f32,
        easy_melee_skip_prob: f32,
        cooldown_base: f32,
        cooldown_rand: f32,
    },
    /// Non-combat prop / friendly (`monster_boss3_stand`, `misc_insane`, `monster_decoy`, `monster_ghost`).
    Passive,
}

/// Reusable range-banded firing probability table (`M_CheckAttack` Classic vs `M_CheckAttack_Base` Rerelease).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeChanceTable {
    pub melee: f32,
    pub near: f32,
    pub mid: f32,
    pub far: f32,
    pub stand_ground: f32,
    pub easy_scale: f32,
    pub hard_scale: f32,
    pub easy_melee_skip_prob: f32,
}

impl RangeChanceTable {
    /// Classic Q2 `M_CheckAttack` (`quake-2/game/g_ai.c:965-1005`).
    pub const fn q2_classic() -> Self {
        Self {
            melee: 0.20,
            near: 0.10,
            mid: 0.02,
            far: 0.0,
            stand_ground: 0.40,
            easy_scale: 0.5,
            hard_scale: 2.0,
            easy_melee_skip_prob: 0.75,
        }
    }

    /// Q2 Rerelease `M_CheckAttack` (`quake2-rerelease-dll/rerelease/g_ai.cpp:1017-1044, 1100`):
    /// `0.40 / 0.25 / 0.06 / 0.0` (`stand_ground: 0.70`), uniform across all skills (`1.0 / 1.0 / 0.0`).
    pub const fn q2_rerelease() -> Self {
        Self {
            melee: 0.40,
            near: 0.25,
            mid: 0.06,
            far: 0.0,
            stand_ground: 0.70,
            easy_scale: 1.0,
            hard_scale: 1.0,
            easy_melee_skip_prob: 0.0,
        }
    }

    #[inline]
    pub const fn into_attack_check(
        self,
        cooldown_base: f32,
        cooldown_rand: f32,
    ) -> AttackCheckMode {
        AttackCheckMode::RangeChances {
            melee: self.melee,
            near: self.near,
            mid: self.mid,
            far: self.far,
            stand_ground: self.stand_ground,
            easy_scale: self.easy_scale,
            hard_scale: self.hard_scale,
            easy_melee_skip_prob: self.easy_melee_skip_prob,
            cooldown_base,
            cooldown_rand,
        }
    }
}

/// Sequential multi-shot volley timing (`enforcer`, `wizard`, `hknight`, `shalrath`, `gunner`, `scourge`, etc.).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolleySpec {
    pub shot_count: u8,
    pub windup_secs: f32,
    pub shot_interval_secs: f32,
    pub reaim_each_shot: bool,
    pub yaw_step_deg: f32,
    pub yaw_start_deg: f32,
    pub projectile_speed: f32,
    pub damage_per_shot: f32,
    pub splash_radius: f32,
    /// Optional extra shot on Nightmare (`skill >= 3`), e.g. Shambler 4th lightning bolt.
    pub nightmare_extra_shots: u8,
}

/// Pre-locked railgun aim specification (`gladiator`, `makron`, `arachnid`, `carrier`, `widow`).
/// Locks `pos1 = enemy.origin + view_ofs` 1–3 frames prior to firing so players can dodge!
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreLockAimSpec {
    pub lock_delay_secs: f32,
    pub min_range: f32,
    pub damage: f32,
    pub sound: &'static str,
}

/// Nightmare `SUB_AttackFinished`, `SUB_CheckRefire`, and Q2 Nightmare pain-immunity gating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NightmareRefireSpec {
    /// When `true` and `skill >= 3`, `SUB_AttackFinished` does not set a post-attack cooldown
    /// (`true` Classic Q1 `progs106/subs.qc:242`, `false` Q1 Rerelease `quakec/subs.qc:315`).
    pub skip_attack_finished: bool,
    /// When `true` and `skill >= 3 && visible(enemy)`, loops immediately (`soldier`, `enforcer`).
    pub check_refire: bool,
    /// When `true` and `skill >= 3`, sets `pain_finished = now + 5.0` after pain (`combat.qc:201`).
    pub nightmare_pain_cooldown_5s: bool,
    /// When `true` and `skill >= 3`, suppresses pain flinch animations unless `means_of_death == MOD_CHAINFIST`
    /// (`quake-2/game/m_*.c`, `rerelease/g_monster.cpp:232` `M_ShouldReactToPain`).
    pub suppress_pain_on_skill3: bool,
}

impl NightmareRefireSpec {
    pub const Q1_NO_SKIP: Self = Self {
        skip_attack_finished: false,
        check_refire: false,
        nightmare_pain_cooldown_5s: true,
        suppress_pain_on_skill3: false,
    };

    pub const Q2: Self = Self {
        skip_attack_finished: false,
        check_refire: false,
        nightmare_pain_cooldown_5s: false,
        suppress_pain_on_skill3: true,
    };
}

/// Power armor capability (`POWER_ARMOR_SCREEN` / `POWER_ARMOR_SHIELD`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PowerArmorKind {
    None,
    /// Frontal cone (`dot > 0.3`), saves `damage / 3`, `1` cell/dmg.
    Screen,
    /// 360-degree, saves `(2 * damage) / 3`, `2` dmg/cell (integer truncation).
    Shield,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerArmorSpec {
    pub kind: PowerArmorKind,
    pub cells: i32,
    pub frontal_cone_dot: f32,
    pub disabled_during_attack2: bool,
    pub skill3_bonus_cells: i32,
}

impl PowerArmorSpec {
    pub const NONE: Self = Self {
        kind: PowerArmorKind::None,
        cells: 0,
        frontal_cone_dot: 0.3,
        disabled_during_attack2: false,
        skill3_bonus_cells: 0,
    };

    /// Evaluates exact `g_combat.cpp:194-252` integer-truncated power armor absorption, including
    /// `DAMAGE_ENERGY` `0.5x` max-save / `2x` cell drain and `max(damage_per_cell, used)` cell floor.
    /// Returns `(absorbed_damage, cells_spent)`.
    pub fn absorb(
        &self,
        current_cells: i32,
        damage: i32,
        dflags: DamageFlags,
        monster_forward: Vec3,
        to_hit_dir: Vec3,
        in_attack2: bool,
    ) -> (i32, i32) {
        if current_cells <= 0
            || damage <= 0
            || self.kind == PowerArmorKind::None
            || dflags.contains(DamageFlags::NO_ARMOR)
            || dflags.contains(DamageFlags::NO_PROTECTION)
            || dflags.contains(extra_damage_flags::NO_POWER_ARMOR)
            || (self.disabled_during_attack2 && in_attack2)
        {
            return (0, 0);
        }
        let is_energy = dflags.contains(DamageFlags::ENERGY);
        let (damage_per_cell, desired_save) = match self.kind {
            PowerArmorKind::None => return (0, 0),
            PowerArmorKind::Screen => {
                if dot3(monster_forward, to_hit_dir) <= self.frontal_cone_dot {
                    return (0, 0);
                }
                (1, (damage / 3).max(1))
            }
            PowerArmorKind::Shield => (2, ((2 * damage) / 3).max(1)),
        };

        let mut max_save = current_cells.saturating_mul(damage_per_cell);
        if max_save <= 0 {
            return (0, 0);
        }
        if is_energy {
            max_save = (max_save / 2).max(1);
        }

        let save = desired_save.min(max_save).min(damage);
        if save <= 0 {
            return (0, 0);
        }

        let raw_used = if is_energy {
            (save / damage_per_cell) * 2
        } else {
            save / damage_per_cell
        };
        let cells_used = raw_used.max(1).max(damage_per_cell).min(current_cells);
        (save, cells_used)
    }
}

/// Death animation, visual-only boss explosion, and drop rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathSequenceSpec {
    pub death_anim_secs: f32,
    /// True for Q2 bosses/mechs (`BossExplode` / `BecomeExplosion1`): 0-damage visual burst AFTER death anim!
    pub visual_boss_explode_after_anim: bool,
    /// Non-zero only for genuine explosive deaths (Tarbaby `120`, Wrath `80`, Kamikaze `50`, SpikeMine `110`).
    pub explosion_damage: f32,
    pub explosion_radius: f32,
    pub remove_on_finish: bool,
    /// Explicit class drop ONLY for authentic Q1 backpack droppers (`soldier`, `enforcer`, `ogre`).
    /// Always `None` for Q2 monsters (Q2 only drops explicit map `item` keyvalues).
    pub builtin_drop_item: Option<&'static str>,
    /// True for Q1 `soldier`/`enforcer`/`ogre`: gibbed death skips `DropBackpack`.
    pub suppress_drop_when_gibbed: bool,
    /// MG3 `*_infected` resurrection into `monster_zombie`.
    pub transform_into_class: Option<&'static str>,
}

/// Special boss or expansion species mechanics (pure data).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BossSpecialSpec {
    None,
    Armagon {
        body_model: &'static str,
        repulsor_range: f32,
        repulsor_damage: f32,
        repulsor_push: f32,
    },
    Gremlin {
        steal_chance: f32,
        gorge_heal: i32,
        can_split: bool,
    },
    Scourge {
        strafe_dodge: bool,
        tail_max_damage: f32,
    },
    Decoy {
        follow_speed: f32,
    },
    SpikeMine {
        speed_front: f32,
        speed_behind: f32,
    },
    Chthon {
        electrode_window_secs: f32,
        boss_killable: bool,
        hits_easy: u8,
        hits_normal: u8,
    },
    ShubNiggurath {
        telefrag_threshold: i32,
        gib_burst_count: usize,
    },
    BerserkSlam {
        enabled: bool,
        cooldown_secs: f32,
        slam_radius: f32,
        slam_damage: f32,
    },
    BrainRanged {
        eye_lasers_enabled: bool,
        tongue_pull_enabled: bool,
    },
    ShalrathPod {
        homing_speed: f32,
        nightmare_homing_speed: f32,
    },
    Q2Shambler {
        lightning_damage_min: i32,
        lightning_damage_max: i32,
        lightning_mod: u32,
        smash_damage: f32,
        claw_damage: f32,
    },
    MutantLeap {
        enabled: bool,
        leap_damage: f32,
    },
    Supertank {
        homing_rockets: bool,
    },
    Turret {
        combat_armor: i32,
    },
    Boss3Stand,
    InsaneMarine,
}

/// Complete, pure-data monster species specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterSpeciesSpec {
    pub classname: &'static str,
    pub model: &'static str,
    pub default_skin: u8,
    pub model_scale: f32,
    pub max_health: i32,
    pub skill_health_bonus: i32,
    pub mass: f32,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub walk_speed: f32,
    pub run_speed: f32,
    pub yaw_speed: f32,
    pub locomotion: LocomotionKind,
    pub counts_in_total_monsters: bool,
    pub immune_to_laser: bool,
    pub half_explosion_damage: bool,
    pub perception: PerceptionSpec,
    pub pain: PainRule,
    pub gib: GibRule,
    pub infight: InfightRule,
    pub attack_check: AttackCheckMode,
    pub melee_reach: f32,
    pub melee_damage: f32,
    pub volley: Option<VolleySpec>,
    pub pre_lock_rail: Option<PreLockAimSpec>,
    pub nightmare: NightmareRefireSpec,
    pub power_armor: PowerArmorSpec,
    pub death: DeathSequenceSpec,
    pub special: BossSpecialSpec,
}

impl MonsterSpeciesSpec {
    /// Computes effective spawn health for `skill` (`0..=3`).
    pub fn spawn_health(&self, skill: u8) -> i32 {
        match self.classname {
            "monster_armagon" => match skill {
                0 => 2000,
                1 => 2500,
                _ => 3500,
            },
            "trap_spike_mine" => {
                if skill >= 2 {
                    400
                } else {
                    200
                }
            }
            "monster_carrier" => {
                let s = (skill as i32 - 1).max(0);
                (self.max_health + 1000 * s).max(2000)
            }
            _ => self.max_health + self.skill_health_bonus * skill as i32,
        }
    }

    /// Regular Combat Armor points carried by this species (e.g. `50` on Q2 Rerelease `monster_turret`).
    #[inline]
    pub const fn combat_armor(&self) -> i32 {
        match self.special {
            BossSpecialSpec::Turret { combat_armor } => combat_armor,
            _ => 0,
        }
    }

    /// Effective homing pod speed for `monster_shalrath` (`250.0` Rerelease vs `350.0` Classic Nightmare).
    #[inline]
    pub const fn pod_homing_speed(&self, skill: u8) -> Option<f32> {
        match self.special {
            BossSpecialSpec::ShalrathPod {
                homing_speed,
                nightmare_homing_speed,
            } => Some(if skill >= 3 {
                nightmare_homing_speed
            } else {
                homing_speed
            }),
            _ => None,
        }
    }

    /// Exact Q2 Rerelease / Call of the Machine `monster_shambler` (`rerelease/m_shambler.cpp:287-598`):
    /// `"models/monsters/shambler/tris.md2"`, `600` HP, `mass: 500`, `half_explosion_damage: false`,
    /// unlimited hitscan `8..11` `MOD_TESLA` lightning (3 bolts on all skills), `115` smash / `75` claw!
    pub fn q2_shambler(spawnflags: u32) -> Self {
        Self {
            classname: "monster_shambler",
            model: "models/monsters/shambler/tris.md2",
            default_skin: 0,
            model_scale: 1.0,
            max_health: 600,
            skill_health_bonus: 0,
            mass: 500.0,
            mins: vec3(-32.0, -32.0, -24.0),
            maxs: vec3(32.0, 32.0, 64.0),
            walk_speed: 76.67,
            run_speed: 213.33,
            yaw_speed: 20.0,
            locomotion: LocomotionKind::Walk,
            counts_in_total_monsters: true,
            immune_to_laser: false,
            half_explosion_damage: false,
            perception: PerceptionSpec::q2_rerelease().with_view_ofs_z(48.0),
            pain: PainRule::ThresholdWithBloodySkin {
                threshold: 31,
                cooldown: 2.0,
                anim_secs: 0.6,
                damaged_skin: 0,
            },
            gib: GibRule {
                gib_health: -60,
                inclusive_check: false,
                always_gib: false,
                never_meat_gib: false,
                head_model: Some("models/objects/gibs/head2/tris.md2"),
                gib_models: [
                    "models/objects/gibs/sm_meat/tris.md2",
                    "models/objects/gibs/bone/tris.md2",
                    "models/objects/gibs/chest/tris.md2",
                ],
            },
            infight: InfightRule {
                allow_same_class: false,
                ignore_shots: (spawnflags & 1) != 0, // `SPAWNFLAG_SHAMBLER_PRECISE` sets `AI_IGNORE_SHOTS`
                require_locomotion_match: true,
                never_mad_at_player: false,
            },
            attack_check: AttackCheckMode::UnconditionalInRange {
                max_range: 8192.0, // Unlimited 8192u hitscan lightning (`m_shambler.cpp:303`)
                cooldown_base: 0.8,
                cooldown_rand: 0.6,
            },
            melee_reach: 80.0,
            melee_damage: 115.0,
            volley: Some(VolleySpec {
                shot_count: 3,
                windup_secs: 0.8,
                shot_interval_secs: 0.1,
                reaim_each_shot: true,
                yaw_step_deg: 0.0,
                yaw_start_deg: 0.0,
                projectile_speed: 0.0, // Hitscan!
                damage_per_shot: 9.5,
                splash_radius: 0.0,
                nightmare_extra_shots: 0, // 3 bolts on ALL skills (`m_shambler.cpp:326-328`)!
            }),
            pre_lock_rail: None,
            nightmare: NightmareRefireSpec::Q2,
            power_armor: PowerArmorSpec::NONE,
            death: DeathSequenceSpec {
                death_anim_secs: 1.1,
                visual_boss_explode_after_anim: false,
                explosion_damage: 0.0,
                explosion_radius: 0.0,
                remove_on_finish: false,
                builtin_drop_item: None,
                suppress_drop_when_gibbed: false,
                transform_into_class: None,
            },
            special: BossSpecialSpec::Q2Shambler {
                lightning_damage_min: 8,
                lightning_damage_max: 11,
                lightning_mod: MOD_TESLA,
                smash_damage: 115.0,
                claw_damage: 75.0,
            },
        }
    }

    /// Era-aware lookup resolving shared classnames such as `monster_shambler` (`EntityEra::Q2` -> [`Self::q2_shambler`]).
    pub fn lookup_with_era(
        classname: &str,
        era: EntityEra,
        rerelease: bool,
        xatrix_or_rogue: bool,
        spawnflags: u32,
    ) -> Option<Self> {
        if classname == "monster_shambler" && era == EntityEra::Q2 {
            return Some(Self::q2_shambler(spawnflags));
        }
        Self::lookup(classname, rerelease, xatrix_or_rogue, spawnflags)
    }

    /// Looks up an exact `qsrc`-verified monster specification.
    /// `rerelease` and `xatrix_or_rogue` flags parameterize Classic vs Rerelease/Expansion
    /// behavior purely as data (zero `GameFamily` enum!).
    pub fn lookup(
        classname: &str,
        rerelease: bool,
        xatrix_or_rogue: bool,
        spawnflags: u32,
    ) -> Option<Self> {
        let q1_std_gib = |head: Option<&'static str>, gib_health: i32| GibRule {
            gib_health,
            inclusive_check: false,
            always_gib: false,
            never_meat_gib: false,
            head_model: head,
            gib_models: ["progs/gib1.mdl", "progs/gib2.mdl", "progs/gib3.mdl"],
        };
        let q1_infight = |allow_same_class: bool| InfightRule {
            allow_same_class,
            ignore_shots: false,
            require_locomotion_match: false,
            never_mad_at_player: false,
        };
        let q1_nightmare = |check_refire: bool| NightmareRefireSpec {
            skip_attack_finished: !rerelease, // `quakec/subs.qc:315`: Rerelease keeps normal cooldown on Nightmare!
            check_refire,
            nightmare_pain_cooldown_5s: true,
            suppress_pain_on_skill3: false,
        };
        let q2_perception = |view_ofs_z: f32| {
            if rerelease {
                PerceptionSpec::q2_rerelease().with_view_ofs_z(view_ofs_z)
            } else {
                PerceptionSpec::q2_standard(view_ofs_z)
            }
        };
        let q2_infight = |ignore_shots: bool| InfightRule {
            allow_same_class: false,
            ignore_shots,
            require_locomotion_match: true,
            never_mad_at_player: false,
        };
        let q2_gib = |gib_health: i32| GibRule {
            gib_health,
            inclusive_check: false,
            always_gib: false,
            never_meat_gib: false,
            head_model: Some("models/objects/gibs/head2/tris.md2"),
            gib_models: [
                "models/objects/gibs/sm_meat/tris.md2",
                "models/objects/gibs/bone/tris.md2",
                "models/objects/gibs/chest/tris.md2",
            ],
        };
        let q2_range_default = (if rerelease {
            RangeChanceTable::q2_rerelease()
        } else {
            RangeChanceTable::q2_classic()
        })
        .into_attack_check(0.8, 0.6);
        let no_death_explode = DeathSequenceSpec {
            death_anim_secs: 1.0,
            visual_boss_explode_after_anim: false,
            explosion_damage: 0.0,
            explosion_radius: 0.0,
            remove_on_finish: false,
            builtin_drop_item: None,
            suppress_drop_when_gibbed: false,
            transform_into_class: None,
        };

        let spec = match classname {
            // ---------------- Base Quake 1 (`progs106`) ----------------
            "monster_army" => Self {
                classname: "monster_army",
                model: "progs/soldier.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 30,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 16.25,
                run_speed: 108.75,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.1,
                    anim_secs: 0.6,
                    play_sound: true,
                },
                gib: q1_std_gib(Some("progs/h_guard.mdl"), -35),
                infight: q1_infight(true), // Grunt-vs-Grunt same-class infighting allowed!
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.4,
                    mid: 0.05,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 1.0,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.4,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 0.0,
                    damage_per_shot: 16.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(true),
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    builtin_drop_item: Some("item_backpack_shells_5"),
                    suppress_drop_when_gibbed: true,
                    ..no_death_explode
                },
                special: BossSpecialSpec::None,
            },
            "monster_dog" => Self {
                classname: "monster_dog",
                model: "progs/dog.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 25,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 40.0),
                walk_speed: 80.0,
                run_speed: 326.67,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::Always {
                    anim_secs: 0.6,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: -35,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: false,
                    head_model: Some("progs/h_dog.mdl"),
                    gib_models: ["progs/gib3.mdl", "progs/gib3.mdl", "progs/gib3.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 100.0,
                melee_damage: 12.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_enforcer" => Self {
                classname: "monster_enforcer",
                model: "progs/enforcer.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 80,
                skill_health_bonus: 0,
                mass: 120.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 25.63,
                run_speed: 121.25,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: q1_std_gib(Some("progs/h_mega.mdl"), -35),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.4,
                    mid: 0.05,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 2.0,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.5,
                    shot_interval_secs: 0.4,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 15.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(true),
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    builtin_drop_item: Some("item_backpack_cells_5"),
                    suppress_drop_when_gibbed: true,
                    ..no_death_explode
                },
                special: BossSpecialSpec::None,
            },
            "monster_knight" => Self {
                classname: "monster_knight",
                model: "progs/knight.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 75,
                skill_health_bonus: 0,
                mass: 120.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 30.71,
                run_speed: 140.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.0,
                    anim_secs: 0.3,
                    play_sound: true,
                },
                gib: q1_std_gib(Some("progs/h_knight.mdl"), -40),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 60.0,
                melee_damage: 4.5,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_hell_knight" => Self {
                classname: "monster_hell_knight",
                model: "progs/hknight.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 250,
                skill_health_bonus: 0,
                mass: 200.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 33.0,
                run_speed: 190.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::RandomDamageScale {
                    scale: 30.0,
                    cooldown: 1.0,
                    anim_secs: 0.5,
                    check_pain_finished: true,
                    always_flinch_after_secs: Some(5.0),
                    immune_while_leaping: false,
                    always_play_sound: false,
                },
                gib: q1_std_gib(Some("progs/h_hellkn.mdl"), -40),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.4,
                    mid: 0.05,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 2.0,
                },
                melee_reach: 60.0,
                melee_damage: 4.5,
                volley: Some(VolleySpec {
                    shot_count: 6,
                    windup_secs: 0.5,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 6.0,
                    yaw_start_deg: -12.0,
                    projectile_speed: 300.0,
                    damage_per_shot: 9.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_ogre" | "monster_ogre_marksman" | "monster_ogre_rocket" => Self {
                classname: if classname == "monster_ogre_rocket" {
                    "monster_ogre_rocket"
                } else {
                    "monster_ogre"
                },
                model: if classname == "monster_ogre_rocket" {
                    "progs/ogre_rocket.mdl"
                } else {
                    "progs/ogre.mdl"
                },
                default_skin: 0,
                model_scale: 1.0,
                max_health: 200,
                skill_health_bonus: 0,
                mass: 250.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 64.0),
                walk_speed: 26.88,
                run_speed: 135.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: -80,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: false,
                    head_model: Some("progs/h_ogre.mdl"),
                    gib_models: ["progs/gib3.mdl", "progs/gib3.mdl", "progs/gib3.mdl"],
                },
                infight: q1_infight(false),
                // Exact `fight.qc:398-407`: 100% missile fire whenever `< RANGE_FAR (1000u)` & LOS!
                attack_check: AttackCheckMode::UnconditionalInRange {
                    max_range: 1000.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 2.0,
                },
                melee_reach: 100.0,
                melee_damage: 39.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.3,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 40.0,
                    splash_radius: 80.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    builtin_drop_item: Some("item_backpack_rockets_2"),
                    suppress_drop_when_gibbed: true,
                    ..no_death_explode
                },
                special: BossSpecialSpec::None,
            },
            "monster_demon1" => Self {
                classname: "monster_demon1",
                model: "progs/demon.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 300,
                skill_health_bonus: 0,
                mass: 300.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 64.0),
                walk_speed: 71.25,
                run_speed: 236.67,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::RandomDamageScale {
                    scale: 200.0,
                    cooldown: 1.0,
                    anim_secs: 0.6,
                    check_pain_finished: true,
                    always_flinch_after_secs: None,
                    immune_while_leaping: true,
                    always_play_sound: false,
                },
                gib: GibRule {
                    gib_health: -80,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: false,
                    head_model: Some("progs/h_demon.mdl"),
                    gib_models: ["progs/gib1.mdl", "progs/gib1.mdl", "progs/gib1.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 100.0,
                melee_damage: 12.5,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_wizard" => Self {
                classname: "monster_wizard",
                model: "progs/wizard.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 80,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 80.0,
                run_speed: 160.0,
                yaw_speed: 10.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::RandomDamageScale {
                    scale: 70.0,
                    cooldown: 0.0,
                    anim_secs: 0.4,
                    check_pain_finished: false,
                    always_flinch_after_secs: None,
                    immune_while_leaping: false,
                    always_play_sound: false,
                },
                gib: GibRule {
                    gib_health: -40,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: false,
                    head_model: Some("progs/h_wizard.mdl"),
                    gib_models: ["progs/gib2.mdl", "progs/gib2.mdl", "progs/gib2.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.6,
                    mid: 0.2,
                    far: 0.0,
                    stand_ground: 0.6,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 2.0,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.3,
                    shot_interval_secs: 0.5, // 0.3s and 0.8s staggered spikes (`wizard.qc:190-243`)
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 9.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_shalrath" => Self {
                classname: "monster_shalrath",
                model: "progs/shalrath.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 400,
                skill_health_bonus: 0,
                mass: 300.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 64.0),
                // Exact `progs106/shalrath.qc:28-58`: 35u / 1.2s = 29.1667 u/s walk & run.
                walk_speed: 35.0 / 1.2,
                run_speed: 35.0 / 1.2,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: q1_std_gib(Some("progs/h_shal.mdl"), -90),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.4,
                    mid: 0.05,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 2.0,
                    cooldown_rand: 2.0,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.8,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 250.0, // Pod homing speed (`250.0` Rerelease vs `350.0` Classic Nightmare)
                    damage_per_shot: 40.0,
                    splash_radius: 80.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::ShalrathPod {
                    homing_speed: 250.0,
                    nightmare_homing_speed: if rerelease { 250.0 } else { 350.0 },
                },
            },
            "monster_shambler" | "monster_super_shambler" => {
                let super_s = classname == "monster_super_shambler";
                Self {
                    classname: if super_s {
                        "monster_super_shambler"
                    } else {
                        "monster_shambler"
                    },
                    model: if super_s {
                        "progs/shambler_blood.mdl"
                    } else {
                        "progs/shambler.mdl"
                    },
                    default_skin: 0,
                    model_scale: 1.0,
                    max_health: if super_s { 2000 } else { 600 },
                    skill_health_bonus: 0,
                    mass: 400.0,
                    mins: vec3(-32.0, -32.0, -24.0),
                    maxs: vec3(32.0, 32.0, 64.0),
                    walk_speed: 76.67,
                    run_speed: 213.33,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: true,
                    perception: PerceptionSpec::q1_standard(false),
                    pain: PainRule::RandomDamageScale {
                        scale: 400.0,
                        cooldown: 2.0,
                        anim_secs: 0.6,
                        check_pain_finished: true,
                        always_flinch_after_secs: None,
                        immune_while_leaping: false,
                        always_play_sound: true,
                    },
                    gib: q1_std_gib(Some("progs/h_shams.mdl"), -60),
                    infight: q1_infight(false),
                    // Exact `fight.qc:322-341`: 100% lightning cast when `<= 600u` & LOS!
                    attack_check: AttackCheckMode::UnconditionalInRange {
                        max_range: 600.0,
                        cooldown_base: 2.0,
                        cooldown_rand: 2.0,
                    },
                    melee_reach: 100.0,
                    melee_damage: 60.0,
                    volley: Some(VolleySpec {
                        shot_count: 3,
                        windup_secs: 0.7,
                        shot_interval_secs: 0.1,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: 0.0,
                        damage_per_shot: 10.0,
                        splash_radius: 0.0,
                        // Classic `progs106/shambler.qc:259` = 4th bolt on Nightmare; Rerelease `quakec/monsters/shambler.qc:310` = 3 bolts!
                        nightmare_extra_shots: if rerelease { 0 } else { 1 },
                    }),
                    pre_lock_rail: None,
                    nightmare: q1_nightmare(false),
                    power_armor: PowerArmorSpec::NONE,
                    death: no_death_explode,
                    special: BossSpecialSpec::None,
                }
            }
            "monster_zombie" | "monster_szombie" => Self {
                classname: if classname == "monster_szombie" {
                    "monster_szombie"
                } else {
                    "monster_zombie"
                },
                model: "progs/zombie.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 60,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                // Exact `progs106/zombie.qc:84-130`: walk = 13/1.9, run = 48/1.8 = 26.6667.
                walk_speed: 13.0 / 1.9,
                run_speed: 48.0 / 1.8,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: (spawnflags & 1) == 0, // crucified zombies excluded
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::ZombieKnockdown {
                    ignore_below: 9,
                    instant_down_at: 25,
                    gib_single_hit_at: 60,
                    down_duration_secs: 5.0,
                    fast_pain_window_secs: 3.0,
                },
                gib: GibRule {
                    gib_health: 1,
                    inclusive_check: false,
                    always_gib: true,
                    never_meat_gib: false,
                    head_model: Some("progs/h_zombie.mdl"),
                    gib_models: ["progs/gib1.mdl", "progs/gib2.mdl", "progs/gib3.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.4,
                    mid: 0.05,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 1.0,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 1.2,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 10.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_tarbaby" => Self {
                classname: "monster_tarbaby",
                model: "progs/tarbaby.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 80,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                // Exact `progs106/tarbaby.qc:33-83`: 30u / 2.5s = 12.0 u/s.
                walk_speed: 12.0,
                run_speed: 12.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true, // NEVER spawns h_player.mdl or meat gibs!
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 120.0,
                melee_damage: 15.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: false,
                    explosion_damage: 120.0,
                    explosion_radius: 160.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_fish" => Self {
                classname: "monster_fish",
                model: "progs/fish.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 25,
                skill_health_bonus: 0,
                mass: 60.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 24.0),
                walk_speed: 80.0,
                run_speed: 120.0, // Exact `progs106/fish.qc:61-72`
                yaw_speed: 10.0,
                locomotion: LocomotionKind::Swim,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(true), // view_ofs = +10z!
                pain: PainRule::Always {
                    anim_secs: 0.9,
                    play_sound: false,
                },
                gib: GibRule {
                    // Only Hipnotic (`rotfish.qc:161`) gibs fish at `-20`; `id1`/`mg1`/`mg3`/`rogue` never gib fish!
                    gib_health: if xatrix_or_rogue { -20 } else { i32::MIN },
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: !xatrix_or_rogue,
                    head_model: None, // Never h_player.mdl
                    gib_models: ["progs/gib1.mdl", "progs/gib2.mdl", "progs/gib3.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 60.0,
                melee_damage: 3.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_boss" => Self {
                classname: "monster_boss",
                model: "progs/boss.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: if (spawnflags & 2) != 0 { 4000 } else { 3 },
                skill_health_bonus: 0,
                mass: 5000.0,
                mins: vec3(-128.0, -128.0, -24.0),
                maxs: vec3(128.0, 128.0, 256.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::UnconditionalInRange {
                    max_range: 2048.0,
                    cooldown_base: 1.5,
                    cooldown_rand: 0.5,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.8,
                    shot_interval_secs: 1.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 300.0,
                    damage_per_shot: 100.0,
                    splash_radius: 120.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Chthon {
                    electrode_window_secs: 1.0, // `boss.qc:353` `lightning_end = time + 1`
                    boss_killable: (spawnflags & 2) != 0, // MG1/MG3 `BOSS_KILLABLE`
                    hits_easy: 1,
                    hits_normal: 3,
                },
            },
            "monster_oldone" => Self {
                classname: "monster_oldone",
                model: "progs/oldone.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 40_000,
                skill_health_bonus: 0,
                mass: 10_000.0,
                mins: vec3(-160.0, -128.0, -24.0),
                maxs: vec3(160.0, 128.0, 256.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 0.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["progs/gib1.mdl", "progs/gib2.mdl", "progs/gib3.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q1_NO_SKIP,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::ShubNiggurath {
                    telefrag_threshold: 40_000,
                    gib_burst_count: 27,
                },
            },

            // ---------------- Hipnotic (Scourge of Armagon) ----------------
            "monster_armagon" => Self {
                classname: "monster_armagon",
                model: "progs/armalegs.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 2000,
                skill_health_bonus: 0,
                mass: 1000.0,
                mins: vec3(-48.0, -48.0, -24.0),
                maxs: vec3(48.0, 48.0, 84.0),
                walk_speed: 140.0,
                run_speed: 140.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 2.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::UnconditionalInRange {
                    max_range: 1000.0,
                    cooldown_base: 0.6,
                    cooldown_rand: 0.4,
                },
                melee_reach: 200.0,
                melee_damage: 60.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.2,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 1000.0,
                    damage_per_shot: 25.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Armagon {
                    body_model: "progs/armabody.mdl",
                    repulsor_range: 200.0,
                    repulsor_damage: 60.0,
                    repulsor_push: 1500.0,
                },
            },
            "monster_gremlin" => Self {
                classname: "monster_gremlin",
                model: "progs/grem.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 100,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 80.0,
                run_speed: 90.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.0,
                    anim_secs: 0.4,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: -35,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: false,
                    head_model: Some("progs/h_grem.mdl"),
                    gib_models: ["progs/gib1.mdl", "progs/gib1.mdl", "progs/gib1.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 100.0,
                melee_damage: 12.5,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Gremlin {
                    steal_chance: 0.20, // 50% * 40% (`hipgrem.qc:97-250`)
                    gorge_heal: 50,
                    can_split: true,
                },
            },
            "monster_scourge" => Self {
                classname: "monster_scourge",
                model: "progs/scor.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 300,
                skill_health_bonus: 0,
                mass: 250.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 64.0),
                walk_speed: 80.0,
                run_speed: 146.67,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::RandomDamageScale {
                    scale: 50.0,
                    cooldown: 2.0,
                    anim_secs: 0.5,
                    check_pain_finished: true,
                    always_flinch_after_secs: None,
                    immune_while_leaping: false,
                    always_play_sound: false,
                },
                gib: q1_std_gib(Some("progs/h_scourg.mdl"), -35),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.5,
                    mid: 0.15,
                    far: 0.0,
                    stand_ground: 0.5,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 0.8,
                    cooldown_rand: 0.6,
                },
                melee_reach: 100.0,
                melee_damage: 60.0,
                volley: Some(VolleySpec {
                    shot_count: 8,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 500.0,
                    damage_per_shot: 9.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q1_NO_SKIP,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Scourge {
                    strafe_dodge: true,
                    tail_max_damage: 120.0,
                },
            },
            "monster_decoy" => Self {
                classname: "monster_decoy",
                model: "progs/player.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 100,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 32.0),
                walk_speed: 120.0,
                run_speed: 120.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: false, // `hipdecoy.qc:131`
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: true,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q1_NO_SKIP,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Decoy {
                    follow_speed: 120.0,
                },
            },
            "trap_spike_mine" => Self {
                classname: "trap_spike_mine",
                model: "progs/spikmine.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 200,
                skill_health_bonus: 0,
                mass: 50.0,
                mins: vec3(-16.0, -16.0, -16.0),
                maxs: vec3(16.0, 16.0, 16.0),
                walk_speed: 50.0,
                run_speed: 150.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 48.0,
                melee_damage: 110.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q1_NO_SKIP,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: false,
                    explosion_damage: 110.0,
                    explosion_radius: 150.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::SpikeMine {
                    speed_front: 50.0,
                    speed_behind: 150.0,
                },
            },

            // ---------------- Rogue (Dissolution of Eternity) ----------------
            "monster_wrath" | "monster_super_wrath" => {
                let overlord = classname == "monster_super_wrath";
                Self {
                    classname: if overlord {
                        "monster_super_wrath"
                    } else {
                        "monster_wrath"
                    },
                    model: if overlord {
                        "progs/s_wrath.mdl"
                    } else {
                        "progs/wrath.mdl"
                    },
                    default_skin: 0,
                    model_scale: 1.0,
                    max_health: if overlord { 1000 } else { 400 },
                    skill_health_bonus: 0,
                    mass: 200.0,
                    mins: vec3(-16.0, -16.0, -24.0),
                    maxs: vec3(16.0, 16.0, 40.0),
                    walk_speed: 80.0,
                    run_speed: 120.0,
                    yaw_speed: 35.0,
                    locomotion: LocomotionKind::Fly,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: PerceptionSpec::q1_standard(false),
                    pain: PainRule::Chance {
                        probability: 0.10,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                    },
                    gib: GibRule {
                        gib_health: i32::MIN,
                        inclusive_check: false,
                        always_gib: false,
                        never_meat_gib: true,
                        head_model: None,
                        gib_models: [
                            "progs/wrthgib1.mdl",
                            "progs/wrthgib2.mdl",
                            "progs/wrthgib3.mdl",
                        ],
                    },
                    infight: q1_infight(false),
                    attack_check: AttackCheckMode::RangeChances {
                        melee: 0.9,
                        near: 0.5,
                        mid: 0.15,
                        far: 0.0,
                        stand_ground: 0.5,
                        easy_scale: 1.0,
                        hard_scale: 1.0,
                        easy_melee_skip_prob: 0.0,
                        cooldown_base: 1.5,
                        cooldown_rand: 1.0,
                    },
                    melee_reach: if overlord { 100.0 } else { 0.0 },
                    melee_damage: if overlord { 25.0 } else { 0.0 },
                    volley: Some(VolleySpec {
                        shot_count: 1,
                        windup_secs: 0.5,
                        shot_interval_secs: 0.0,
                        reaim_each_shot: false,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: 400.0,
                        damage_per_shot: 20.0,
                        splash_radius: 60.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q1_NO_SKIP,
                    power_armor: PowerArmorSpec::NONE,
                    death: DeathSequenceSpec {
                        death_anim_secs: 1.5,
                        visual_boss_explode_after_anim: false,
                        explosion_damage: 80.0,
                        explosion_radius: 120.0,
                        remove_on_finish: true,
                        builtin_drop_item: None,
                        suppress_drop_when_gibbed: false,
                        transform_into_class: None,
                    },
                    special: BossSpecialSpec::None,
                }
            }
            "monster_morph" => {
                let model = if (spawnflags & 2) != 0 {
                    "progs/morph_az.mdl"
                } else if (spawnflags & 8) != 0 {
                    "progs/morph_gr.mdl"
                } else {
                    "progs/morph_eg.mdl"
                };
                Self {
                    classname: "monster_morph",
                    model,
                    default_skin: 0,
                    model_scale: 1.0,
                    max_health: 2000,
                    skill_health_bonus: 0,
                    mass: 300.0,
                    mins: vec3(-16.0, -16.0, -24.0),
                    maxs: vec3(16.0, 16.0, 40.0),
                    walk_speed: 60.0,
                    run_speed: 120.9,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: PerceptionSpec::q1_standard(false),
                    pain: PainRule::CooldownOnly {
                        cooldown: 2.0,
                        anim_secs: 0.4,
                        play_sound: true,
                    },
                    gib: GibRule {
                        gib_health: i32::MIN,
                        inclusive_check: false,
                        always_gib: false,
                        never_meat_gib: true,
                        head_model: None,
                        gib_models: ["", "", ""],
                    },
                    infight: q1_infight(false),
                    attack_check: AttackCheckMode::RangeChances {
                        melee: 0.9,
                        near: 0.5,
                        mid: 0.2,
                        far: 0.0,
                        stand_ground: 0.5,
                        easy_scale: 1.0,
                        hard_scale: 1.0,
                        easy_melee_skip_prob: 0.0,
                        cooldown_base: 1.0,
                        cooldown_rand: 1.0,
                    },
                    melee_reach: 100.0,
                    melee_damage: 25.0,
                    volley: Some(VolleySpec {
                        shot_count: 3,
                        windup_secs: 0.3,
                        shot_interval_secs: 0.05,
                        reaim_each_shot: false,
                        yaw_step_deg: 4.0,
                        yaw_start_deg: -4.0,
                        projectile_speed: 600.0,
                        damage_per_shot: 15.0,
                        splash_radius: 0.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: q1_nightmare(false),
                    power_armor: PowerArmorSpec::NONE,
                    death: DeathSequenceSpec {
                        death_anim_secs: 2.1,
                        remove_on_finish: true,
                        ..no_death_explode
                    },
                    special: BossSpecialSpec::None,
                }
            }
            "monster_mummy" => Self {
                classname: "monster_mummy",
                model: "progs/mummy.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: if (spawnflags & 4) != 0 { 1000 } else { 500 },
                skill_health_bonus: 0,
                mass: 150.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 24.0,
                run_speed: 48.89,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.5,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: 1,
                    inclusive_check: false,
                    always_gib: true, // Always gibs (`mummy.qc:412-420`)
                    never_meat_gib: false,
                    head_model: Some("progs/h_zombie.mdl"),
                    gib_models: ["progs/gib1.mdl", "progs/gib2.mdl", "progs/gib3.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.4,
                    mid: 0.1,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 1.0,
                },
                melee_reach: 80.0,
                melee_damage: 20.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.8,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 22.5,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_eel" => Self {
                classname: "monster_eel",
                model: "progs/eel2.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 60,
                skill_health_bonus: 0,
                mass: 60.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 60.0,
                run_speed: 100.0,
                yaw_speed: 10.0,
                locomotion: LocomotionKind::Swim,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(true),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.0,
                    anim_secs: 0.4,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: -12,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: false,
                    head_model: Some("progs/eelgib.mdl"),
                    gib_models: ["progs/gib1.mdl", "progs/gib1.mdl", "progs/gib1.mdl"],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly, // Melee-only zap (`eel.qc:236`)
                melee_reach: 120.0,
                melee_damage: 15.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_lava_man" => Self {
                classname: "monster_lava_man",
                model: "progs/lavaman.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 1250,
                skill_health_bonus: 250,
                mass: 800.0,
                mins: vec3(-48.0, -48.0, -24.0),
                maxs: vec3(48.0, 48.0, 96.0),
                walk_speed: 20.0,
                run_speed: 20.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk, // Non-flying walker (`lavaman.qc:424`)
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 2.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::UnconditionalInRange {
                    max_range: 1200.0,
                    cooldown_base: 1.5,
                    cooldown_rand: 0.5,
                },
                melee_reach: 120.0,
                melee_damage: 40.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.6,
                    shot_interval_secs: 0.4,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 500.0,
                    damage_per_shot: 40.0,
                    splash_radius: 80.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q1_NO_SKIP,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    remove_on_finish: true,
                    ..no_death_explode
                },
                special: BossSpecialSpec::None,
            },
            "monster_dragon" => Self {
                classname: "monster_dragon",
                model: "progs/dragon.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 3000,
                skill_health_bonus: 1000,
                mass: 2000.0,
                mins: vec3(-64.0, -64.0, -24.0),
                maxs: vec3(64.0, 64.0, 64.0),
                walk_speed: 100.0,
                run_speed: 140.0,
                yaw_speed: 10.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: q1_infight(false),
                attack_check: AttackCheckMode::UnconditionalInRange {
                    max_range: 1500.0,
                    cooldown_base: 1.5,
                    cooldown_rand: 1.0,
                },
                melee_reach: 120.0,
                melee_damage: 45.0,
                volley: Some(VolleySpec {
                    shot_count: 3,
                    windup_secs: 0.4,
                    shot_interval_secs: 0.2,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 35.0,
                    splash_radius: 80.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    remove_on_finish: true,
                    ..no_death_explode
                },
                special: BossSpecialSpec::None,
            },

            // ---------------- MG3 (Dimension of the Machine / Horde) ----------------
            "monster_demodog" => Self {
                classname: "monster_demodog",
                model: "progs/dog_explosive.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 25,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 40.0),
                walk_speed: 80.0,
                run_speed: 326.7,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::Always {
                    anim_secs: 0.6,
                    play_sound: true,
                },
                gib: q1_std_gib(Some("progs/h_dog.mdl"), -35),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 100.0,
                melee_damage: 200.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    explosion_damage: 200.0,
                    explosion_radius: 200.0,
                    ..no_death_explode
                },
                special: BossSpecialSpec::None,
            },
            "monster_ranged_knight" => Self {
                classname: "monster_ranged_knight",
                model: "progs/rknight.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 250,
                skill_health_bonus: 0,
                mass: 200.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 40.0),
                walk_speed: 33.0,
                run_speed: if (spawnflags & 2) != 0 { 36.5 } else { 190.0 },
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.0,
                    anim_secs: 0.5,
                    play_sound: true,
                },
                gib: q1_std_gib(Some("progs/h_hellkn.mdl"), -40),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.5,
                    mid: 0.15,
                    far: 0.0,
                    stand_ground: 0.5,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 1.5,
                },
                melee_reach: 60.0,
                melee_damage: 9.0,
                volley: Some(VolleySpec {
                    shot_count: 6,
                    windup_secs: 0.5,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 6.0,
                    yaw_start_deg: -12.0,
                    projectile_speed: 300.0,
                    damage_per_shot: 9.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_orb" => Self {
                classname: "monster_orb",
                model: "progs/teleporter_eye_blink.mdl",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 300,
                skill_health_bonus: 0,
                mass: 150.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 64.0),
                walk_speed: 80.0,
                run_speed: 120.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: PerceptionSpec::q1_standard(false),
                pain: PainRule::CooldownOnly {
                    cooldown: 1.5,
                    anim_secs: 0.4,
                    play_sound: true,
                },
                gib: q1_std_gib(None, -40),
                infight: q1_infight(false),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.9,
                    near: 0.5,
                    mid: 0.2,
                    far: 0.0,
                    stand_ground: 0.5,
                    easy_scale: 1.0,
                    hard_scale: 1.0,
                    easy_melee_skip_prob: 0.0,
                    cooldown_base: 1.0,
                    cooldown_rand: 1.0,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.4,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 25.0,
                    splash_radius: 60.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: q1_nightmare(false),
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_army_infected" | "monster_enforcer_infected" => {
                let mut base = Self::lookup(
                    if classname == "monster_enforcer_infected" {
                        "monster_enforcer"
                    } else {
                        "monster_army"
                    },
                    rerelease,
                    xatrix_or_rogue,
                    spawnflags,
                )?;
                base.classname = if classname == "monster_enforcer_infected" {
                    "monster_enforcer_infected"
                } else {
                    "monster_army_infected"
                };
                base.death.transform_into_class = Some("monster_zombie");
                base
            }

            // ---------------- Quake 2 Base + Xatrix + Rogue + Rerelease ----------------
            "monster_soldier_light" | "monster_soldier" | "monster_soldier_ss" => Self {
                classname: match classname {
                    "monster_soldier_light" => "monster_soldier_light",
                    "monster_soldier_ss" => "monster_soldier_ss",
                    _ => "monster_soldier",
                },
                model: "models/monsters/soldier/tris.md2",
                default_skin: match classname {
                    "monster_soldier_light" => 0,
                    "monster_soldier_ss" => 4,
                    _ => 2,
                },
                model_scale: 1.0,
                max_health: match classname {
                    "monster_soldier_light" => 20,
                    "monster_soldier_ss" => 40,
                    _ => 30,
                },
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 32.0),
                walk_speed: 54.0,
                run_speed: 121.7,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(25.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 0,
                    cooldown: 3.0,
                    anim_secs: 0.6,
                    damaged_skin: match classname {
                        "monster_soldier_light" => 1,
                        "monster_soldier_ss" => 5,
                        _ => 3,
                    },
                },
                gib: q2_gib(-30),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: if classname == "monster_soldier_ss" {
                        6
                    } else {
                        1
                    },
                    windup_secs: 0.3,
                    shot_interval_secs: if classname == "monster_soldier_ss" {
                        0.1
                    } else {
                        0.0
                    },
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: if classname == "monster_soldier_light" {
                        600.0
                    } else {
                        0.0
                    },
                    damage_per_shot: match classname {
                        "monster_soldier_light" => 5.0,
                        "monster_soldier_ss" => 2.0,
                        _ => 24.0,
                    },
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode, // ZERO fake Q2 ammo drops!
                special: BossSpecialSpec::None,
            },
            "monster_soldier_ripper" | "monster_soldier_hypergun" | "monster_soldier_lasergun" => {
                let (canon, skin, hp, dmg) = match classname {
                    "monster_soldier_ripper" => ("monster_soldier_ripper", 0, 50, 5.0),
                    "monster_soldier_hypergun" => ("monster_soldier_hypergun", 2, 60, 1.0),
                    _ => ("monster_soldier_lasergun", 4, 70, 1.0),
                };
                Self {
                    classname: canon,
                    model: "models/monsters/soldierh/tris.md2",
                    default_skin: skin,
                    model_scale: 1.0,
                    max_health: hp,
                    skill_health_bonus: 0,
                    mass: 100.0,
                    mins: vec3(-16.0, -16.0, -24.0),
                    maxs: vec3(16.0, 16.0, 32.0),
                    walk_speed: 54.0,
                    run_speed: 121.7,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(25.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 0,
                        cooldown: 3.0,
                        anim_secs: 0.6,
                        damaged_skin: skin | 1,
                    },
                    gib: q2_gib(-30),
                    infight: q2_infight(false),
                    attack_check: q2_range_default,
                    melee_reach: 0.0,
                    melee_damage: 0.0,
                    volley: Some(VolleySpec {
                        shot_count: 3,
                        windup_secs: 0.3,
                        shot_interval_secs: 0.1,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: 600.0,
                        damage_per_shot: dmg,
                        splash_radius: 0.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec::NONE,
                    death: no_death_explode,
                    special: BossSpecialSpec::None,
                }
            }
            "monster_berserk" => Self {
                classname: "monster_berserk",
                model: "models/monsters/berserk/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 240,
                skill_health_bonus: 0,
                mass: 250.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 32.0),
                walk_speed: 55.0,
                run_speed: 160.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(25.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 50,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-60),
                infight: q2_infight(false),
                // Classic Q2 `m_berserk.c:446` has `attack = NULL` (strictly melee-only)!
                // Jump-slam (`T_SlamRadiusDamage` `8` dmg, `165` radius) ONLY exists when `rerelease && (spawnflags & 8) == 0`.
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 80.0,
                melee_damage: 17.5,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::BerserkSlam {
                    enabled: rerelease && (spawnflags & 8) == 0,
                    cooldown_secs: 5.0,
                    slam_radius: 165.0,
                    slam_damage: 8.0,
                },
            },
            "monster_brain" => {
                // Classic baseq2 `m_brain.c:661` comments out `brain_attack` (`NULL`).
                // Lasers & tongue pull enabled ONLY in Xatrix or Rerelease (unless `SPAWNFLAG_BRAIN_NO_LASERS = 8`).
                let ranged_enabled = (xatrix_or_rogue || rerelease) && (spawnflags & 8) == 0;
                Self {
                    classname: "monster_brain",
                    model: "models/monsters/brain/tris.md2",
                    default_skin: 0,
                    model_scale: 1.0,
                    max_health: 300,
                    skill_health_bonus: 0,
                    mass: 400.0,
                    mins: vec3(-16.0, -16.0, -24.0),
                    maxs: vec3(16.0, 16.0, 32.0),
                    walk_speed: 22.7,
                    run_speed: 22.7,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(25.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 25,
                        cooldown: 3.0,
                        anim_secs: 0.6,
                        damaged_skin: 1,
                    },
                    gib: q2_gib(-150),
                    infight: q2_infight(false),
                    attack_check: if ranged_enabled {
                        q2_range_default
                    } else {
                        AttackCheckMode::MeleeOnly
                    },
                    melee_reach: 80.0,
                    melee_damage: 17.0,
                    volley: if ranged_enabled {
                        Some(VolleySpec {
                            shot_count: 11,
                            windup_secs: 0.3,
                            shot_interval_secs: 0.1,
                            reaim_each_shot: true,
                            yaw_step_deg: 0.0,
                            yaw_start_deg: 0.0,
                            projectile_speed: 0.0,
                            damage_per_shot: 2.0,
                            splash_radius: 0.0,
                            nightmare_extra_shots: 0,
                        })
                    } else {
                        None
                    },
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec {
                        kind: PowerArmorKind::Screen,
                        cells: 100,
                        frontal_cone_dot: 0.3,
                        disabled_during_attack2: true,
                        skill3_bonus_cells: 0,
                    },
                    death: no_death_explode,
                    special: BossSpecialSpec::BrainRanged {
                        eye_lasers_enabled: ranged_enabled,
                        tongue_pull_enabled: ranged_enabled,
                    },
                }
            }
            "monster_gladiator" => Self {
                classname: "monster_gladiator",
                model: "models/monsters/gladiatr/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 400,
                skill_health_bonus: 0,
                mass: 400.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, if rerelease { 42.0 } else { 64.0 }),
                walk_speed: 65.0,
                run_speed: 161.7,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(40.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.6,
                    damaged_skin: 1,
                },
                gib: q2_gib(-175),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 22.0,
                volley: None,
                // Exact `m_gladiator.c:168-214`: locks `pos1` on frame 1, fires 3 frames (`0.3s`) later!
                pre_lock_rail: Some(PreLockAimSpec {
                    lock_delay_secs: 0.3,
                    min_range: 112.0, // `MELEE_DISTANCE + 32`
                    damage: 50.0,
                    sound: "gladiator/railgun.wav",
                }),
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_gladb" => Self {
                classname: "monster_gladb",
                model: if rerelease {
                    "models/monsters/gladiatr/tris.md2"
                } else {
                    "models/monsters/gladb/tris.md2"
                },
                default_skin: if rerelease { 2 } else { 0 },
                model_scale: 1.0,
                max_health: if rerelease { 250 } else { 800 },
                skill_health_bonus: 0,
                mass: if rerelease { 350.0 } else { 400.0 },
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, if rerelease { 42.0 } else { 64.0 }),
                walk_speed: 65.0,
                run_speed: 161.7,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(40.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.6,
                    damaged_skin: if rerelease { 3 } else { 1 },
                },
                gib: q2_gib(-175),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 22.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.3,
                    shot_interval_secs: 0.3,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 725.0,
                    damage_per_shot: if rerelease { 35.0 } else { 100.0 },
                    splash_radius: if rerelease { 45.0 } else { 60.0 },
                    nightmare_extra_shots: 1,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec {
                    kind: PowerArmorKind::Shield,
                    cells: if rerelease { 250 } else { 400 },
                    frontal_cone_dot: 0.3,
                    disabled_during_attack2: false,
                    skill3_bonus_cells: 0,
                },
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_jorg" => Self {
                classname: "monster_jorg",
                model: "models/monsters/boss3/jorg/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                // Classic `quake-2/game/m_boss31.c:728` = 3000 HP; Rerelease `m_boss31.cpp:616` = 8000 HP.
                max_health: if rerelease { 8000 } else { 3000 },
                skill_health_bonus: 0,
                mass: 1000.0,
                mins: vec3(-80.0, -80.0, 0.0),
                maxs: vec3(90.0, 90.0, 140.0),
                walk_speed: 80.0,
                run_speed: 100.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(80.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 50,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-2000),
                infight: q2_infight(true),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.8,
                    near: 0.4,
                    mid: 0.2,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: if rerelease { 1.0 } else { 0.5 },
                    hard_scale: if rerelease { 1.0 } else { 2.0 },
                    easy_melee_skip_prob: if rerelease { 0.0 } else { 0.75 },
                    cooldown_base: 0.6,
                    cooldown_rand: 0.4,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 6,
                    windup_secs: 0.6,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 400.0,
                    damage_per_shot: 50.0,
                    splash_radius: 200.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                // 0-damage visual `BossExplode` AFTER full 5.0s death animation!
                death: DeathSequenceSpec {
                    death_anim_secs: 5.0,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_makron" => Self {
                classname: "monster_makron",
                model: "models/monsters/boss3/rider/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 3000,
                skill_health_bonus: 0,
                mass: 500.0,
                mins: vec3(-30.0, -30.0, 0.0),
                maxs: vec3(30.0, 30.0, 90.0),
                walk_speed: 80.0,
                run_speed: 120.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(60.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 50,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-2000),
                infight: q2_infight(true),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.8,
                    near: 0.4,
                    mid: 0.2,
                    far: 0.0,
                    stand_ground: 0.4,
                    easy_scale: if rerelease { 1.0 } else { 0.5 },
                    hard_scale: if rerelease { 1.0 } else { 2.0 },
                    easy_melee_skip_prob: if rerelease { 0.0 } else { 0.75 },
                    cooldown_base: 0.6,
                    cooldown_rand: 0.4,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 17,
                    windup_secs: 0.3,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: false,
                    yaw_step_deg: -6.0,
                    yaw_start_deg: 60.0,
                    projectile_speed: 1000.0,
                    damage_per_shot: 15.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                // Exact `m_boss32.c:473-515`: locks `pos1` on frame 8, fires 1 frame (`0.1s`) later!
                pre_lock_rail: Some(PreLockAimSpec {
                    lock_delay_secs: 0.1,
                    min_range: 0.0,
                    damage: 50.0,
                    sound: "makron/rail_up.wav",
                }),
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_boss3_stand" => Self {
                classname: "monster_boss3_stand",
                model: "models/monsters/boss3/rider/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 1,
                skill_health_bonus: 0,
                mass: 500.0,
                mins: vec3(-32.0, -32.0, 0.0),
                maxs: vec3(32.0, 32.0, 90.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 0.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: false, // Non-combat prop (`m_boss3.c`)
                immune_to_laser: true,
                half_explosion_damage: false,
                perception: q2_perception(60.0),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: true,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Boss3Stand,
            },
            "misc_insane" => Self {
                classname: "misc_insane",
                model: "models/monsters/insane/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 100,
                skill_health_bonus: 0,
                mass: 300.0,
                mins: if (spawnflags & 8) != 0 {
                    vec3(-16.0, 0.0, 0.0)
                } else {
                    vec3(-16.0, -16.0, -24.0)
                },
                maxs: if (spawnflags & 8) != 0 {
                    vec3(16.0, 8.0, 32.0)
                } else {
                    vec3(16.0, 16.0, 32.0)
                },
                walk_speed: 40.0,
                run_speed: 40.0,
                yaw_speed: 20.0,
                locomotion: if (spawnflags & 8) != 0 {
                    LocomotionKind::Fly
                } else {
                    LocomotionKind::Walk
                },
                counts_in_total_monsters: false, // `AI_GOOD_GUY` excluded from `total_monsters`
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(25.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 0,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 0,
                },
                gib: q2_gib(-50),
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: true,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::InsaneMarine,
            },
            "monster_boss5" | "monster_supertank" => {
                let boss5 = classname == "monster_boss5";
                let has_shield = boss5 || (spawnflags & 8) != 0;
                let rr_homing = rerelease && has_shield;
                Self {
                    classname: if boss5 {
                        "monster_boss5"
                    } else {
                        "monster_supertank"
                    },
                    model: if boss5 && !rerelease {
                        "models/monsters/boss5/tris.md2"
                    } else {
                        "models/monsters/boss1/tris.md2"
                    },
                    default_skin: if boss5 && rerelease { 2 } else { 0 },
                    model_scale: 1.0,
                    max_health: 1500,
                    skill_health_bonus: 0,
                    mass: 800.0,
                    mins: vec3(-64.0, -64.0, 0.0),
                    maxs: vec3(64.0, 64.0, 112.0),
                    walk_speed: 40.0,
                    run_speed: 120.0,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(72.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 25,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin: if boss5 && rerelease { 3 } else { 1 },
                    },
                    gib: q2_gib(-500),
                    infight: q2_infight(true),
                    attack_check: q2_range_default,
                    melee_reach: 0.0,
                    melee_damage: 0.0,
                    volley: Some(VolleySpec {
                        shot_count: 3,
                        windup_secs: 0.7,
                        shot_interval_secs: 0.3,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: if rerelease && !has_shield {
                            750.0
                        } else {
                            500.0
                        },
                        damage_per_shot: if rr_homing { 40.0 } else { 50.0 },
                        splash_radius: 70.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: if has_shield {
                        PowerArmorSpec {
                            kind: PowerArmorKind::Shield,
                            cells: 400,
                            frontal_cone_dot: 0.3,
                            disabled_during_attack2: false,
                            skill3_bonus_cells: 0,
                        }
                    } else {
                        PowerArmorSpec::NONE
                    },
                    death: DeathSequenceSpec {
                        death_anim_secs: 2.4,
                        visual_boss_explode_after_anim: true,
                        explosion_damage: 0.0,
                        explosion_radius: 0.0,
                        remove_on_finish: true,
                        builtin_drop_item: None,
                        suppress_drop_when_gibbed: false,
                        transform_into_class: None,
                    },
                    special: BossSpecialSpec::Supertank {
                        homing_rockets: rr_homing,
                    },
                }
            }
            "monster_gekk" => Self {
                classname: "monster_gekk",
                model: "models/monsters/gekk/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 125,
                skill_health_bonus: 0,
                mass: 300.0,
                mins: if rerelease {
                    vec3(-18.0, -18.0, -24.0)
                } else {
                    vec3(-24.0, -24.0, -24.0)
                },
                maxs: if rerelease {
                    vec3(18.0, 18.0, 24.0)
                } else {
                    vec3(24.0, 24.0, 24.0)
                },
                walk_speed: 80.0,
                run_speed: 232.5,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(20.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 10,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-30),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: if rerelease { 7.0 } else { 17.0 },
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.3,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 550.0,
                    damage_per_shot: 5.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_fixbot" => Self {
                classname: "monster_fixbot",
                model: "models/monsters/fixbot/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 150,
                skill_health_bonus: 0,
                mass: 150.0,
                mins: vec3(-32.0, -32.0, -24.0),
                maxs: vec3(32.0, 32.0, 24.0),
                walk_speed: 50.0,
                run_speed: 100.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(16.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 10,
                    cooldown: 3.0,
                    anim_secs: 0.4,
                    damaged_skin: 1,
                },
                gib: q2_gib(-40),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.4,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 1000.0,
                    damage_per_shot: 15.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_carrier" => Self {
                classname: "monster_carrier",
                model: "models/monsters/carrier/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 2000,
                skill_health_bonus: 0,
                mass: 1000.0,
                mins: vec3(-56.0, -56.0, -44.0),
                maxs: vec3(56.0, 56.0, 44.0),
                walk_speed: 80.0,
                run_speed: 120.0,
                yaw_speed: 15.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: true,
                half_explosion_damage: false,
                perception: q2_perception(24.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 50,
                    cooldown: 3.0,
                    anim_secs: 0.4,
                    damaged_skin: 1,
                },
                gib: q2_gib(-200),
                infight: q2_infight(true),
                attack_check: AttackCheckMode::RangeChances {
                    melee: 0.8,
                    near: 0.8,
                    mid: 0.8,
                    far: 0.5,
                    stand_ground: 0.8,
                    easy_scale: if rerelease { 1.0 } else { 0.5 },
                    hard_scale: if rerelease { 1.0 } else { 2.0 },
                    easy_melee_skip_prob: if rerelease { 0.0 } else { 0.75 },
                    cooldown_base: 0.8,
                    cooldown_rand: 0.5,
                },
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 4,
                    windup_secs: 0.4,
                    shot_interval_secs: 0.4,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 50.0,
                    splash_radius: 70.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: Some(PreLockAimSpec {
                    lock_delay_secs: 0.2,
                    min_range: 0.0,
                    damage: 50.0,
                    sound: "gladiator/railgun.wav",
                }),
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 1.6,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_widow" | "monster_widow2" => {
                let phase2 = classname == "monster_widow2";
                Self {
                    classname: if phase2 {
                        "monster_widow2"
                    } else {
                        "monster_widow"
                    },
                    model: if phase2 {
                        "models/monsters/blackwidow2/tris.md2"
                    } else {
                        "models/monsters/blackwidow/tris.md2"
                    },
                    default_skin: 0,
                    model_scale: 1.0,
                    max_health: if phase2 { 2800 } else { 2000 },
                    skill_health_bonus: 1000,
                    mass: 2500.0,
                    mins: if phase2 {
                        vec3(-70.0, -70.0, 0.0)
                    } else {
                        vec3(-40.0, -40.0, 0.0)
                    },
                    maxs: if phase2 {
                        vec3(70.0, 70.0, 144.0)
                    } else {
                        vec3(40.0, 40.0, 144.0)
                    },
                    walk_speed: 80.0,
                    run_speed: 141.8,
                    yaw_speed: if phase2 { 30.0 } else { 20.0 },
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: true,
                    half_explosion_damage: false,
                    perception: q2_perception(80.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 75,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin: 1,
                    },
                    gib: q2_gib(if phase2 { -900 } else { -5000 }),
                    infight: q2_infight(true),
                    attack_check: AttackCheckMode::RangeChances {
                        melee: 0.8,
                        near: if phase2 { 0.8 } else { 0.7 },
                        mid: if phase2 { 0.5 } else { 0.6 },
                        far: 0.5,
                        stand_ground: 0.8,
                        easy_scale: if rerelease { 1.0 } else { 0.5 },
                        hard_scale: if rerelease { 1.0 } else { 2.0 },
                        easy_melee_skip_prob: if rerelease { 0.0 } else { 0.75 },
                        cooldown_base: 0.8,
                        cooldown_rand: 0.4,
                    },
                    melee_reach: 100.0,
                    melee_damage: 52.0,
                    volley: Some(VolleySpec {
                        shot_count: 6,
                        windup_secs: 0.3,
                        shot_interval_secs: 0.1,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: 1000.0,
                        damage_per_shot: 10.0,
                        splash_radius: 0.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: if phase2 {
                        None
                    } else {
                        Some(PreLockAimSpec {
                            lock_delay_secs: 0.1,
                            min_range: 0.0,
                            damage: 50.0,
                            sound: "gladiator/railgun.wav",
                        })
                    },
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec {
                        kind: PowerArmorKind::Shield,
                        cells: 0,
                        frontal_cone_dot: 0.3,
                        disabled_during_attack2: false,
                        // Granted strictly on `skill == 3` (`500` Widow, `750` Widow2)!
                        skill3_bonus_cells: if phase2 { 750 } else { 500 },
                    },
                    death: DeathSequenceSpec {
                        death_anim_secs: if phase2 { 4.4 } else { 3.1 },
                        visual_boss_explode_after_anim: true,
                        explosion_damage: 0.0,
                        explosion_radius: 0.0,
                        remove_on_finish: true,
                        builtin_drop_item: None,
                        suppress_drop_when_gibbed: false,
                        transform_into_class: None,
                    },
                    special: BossSpecialSpec::None,
                }
            }
            "monster_turret" => Self {
                classname: "monster_turret",
                model: "models/monsters/turret/tris.md2",
                default_skin: if (spawnflags & 32) != 0 {
                    2
                } else if (spawnflags & 16) != 0 {
                    1
                } else {
                    0
                },
                model_scale: 1.0,
                max_health: if rerelease { 50 } else { 240 },
                skill_health_bonus: 0,
                mass: if rerelease { 250.0 } else { 200.0 },
                mins: vec3(-12.0, -12.0, -12.0),
                maxs: vec3(12.0, 12.0, 12.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(0.0),
                pain: PainRule::None,
                gib: q2_gib(-100),
                infight: q2_infight(true),
                attack_check: q2_range_default,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: false,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: if (spawnflags & 32) != 0 {
                        650.0
                    } else if (spawnflags & 16) != 0 {
                        0.0
                    } else {
                        800.0
                    },
                    damage_per_shot: if (spawnflags & 32) != 0 {
                        if rerelease {
                            40.0
                        } else {
                            50.0
                        }
                    } else if (spawnflags & 16) != 0 {
                        if rerelease {
                            2.0
                        } else {
                            4.0
                        }
                    } else if rerelease {
                        8.0
                    } else {
                        20.0
                    },
                    splash_radius: if (spawnflags & 32) != 0 { 70.0 } else { 0.0 },
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE, // No fabricated Power Screen!
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::Turret {
                    combat_armor: if rerelease { 50 } else { 0 },
                },
            },
            "turret_invisible_brain" => Self {
                classname: "turret_invisible_brain",
                model: "",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 1,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, -16.0),
                maxs: vec3(16.0, 16.0, 16.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: false,
                immune_to_laser: true,
                half_explosion_damage: false,
                perception: q2_perception(0.0),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: true,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Boss3Stand,
            },
            "monster_kamikaze" => Self {
                classname: "monster_kamikaze",
                model: "models/monsters/flyer/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 50,
                skill_health_bonus: 0,
                mass: 50.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 16.0),
                walk_speed: 120.0,
                run_speed: 400.0,
                yaw_speed: 25.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(8.0),
                pain: PainRule::None,
                gib: q2_gib(-40),
                infight: q2_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 90.0,
                melee_damage: 50.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: false,
                    explosion_damage: 50.0,
                    explosion_radius: 100.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_stalker" => Self {
                classname: "monster_stalker",
                model: "models/monsters/stalker/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 250,
                skill_health_bonus: 0,
                mass: 250.0,
                mins: vec3(-28.0, -28.0, -18.0),
                maxs: vec3(28.0, 28.0, 18.0),
                walk_speed: 80.0,
                run_speed: 172.5,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(12.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-50),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 7.0,
                volley: Some(VolleySpec {
                    shot_count: 2,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.2,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 800.0,
                    damage_per_shot: 5.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_guardian" => Self {
                classname: "monster_guardian",
                model: "models/monsters/guardian/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 2500,
                skill_health_bonus: 0,
                mass: 850.0,
                mins: vec3(-96.0, -96.0, -66.0),
                maxs: vec3(96.0, 96.0, 62.0),
                walk_speed: 60.0,
                run_speed: 110.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(48.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 75,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-200),
                infight: q2_infight(true),
                attack_check: q2_range_default,
                melee_reach: 120.0,
                melee_damage: 85.0,
                volley: Some(VolleySpec {
                    shot_count: 8,
                    windup_secs: 0.4,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 1000.0,
                    damage_per_shot: 25.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 2.5,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_arachnid" => Self {
                classname: "monster_arachnid",
                model: "models/monsters/arachnid/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 1000,
                skill_health_bonus: 0,
                mass: 450.0,
                mins: vec3(-48.0, -48.0, -20.0),
                maxs: vec3(48.0, 48.0, 48.0),
                walk_speed: 65.0,
                run_speed: 140.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(32.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 35,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-200),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 68.0,
                melee_damage: 15.0,
                volley: None,
                // Exact `rerelease/m_arachnid.cpp:153-205`: locks `pos1` in `arachnid_charge_rail`, fires 2 frames later!
                pre_lock_rail: Some(PreLockAimSpec {
                    lock_delay_secs: 0.2,
                    min_range: 68.0,
                    damage: 35.0,
                    sound: "gladiator/railgun.wav",
                }),
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_guncmdr" => Self {
                classname: "monster_guncmdr",
                model: "models/monsters/gunner/tris.md2",
                default_skin: 2,
                model_scale: 1.25, // Exact `rerelease/m_guncmdr.cpp:1428`
                max_health: 325,
                skill_health_bonus: 0,
                mass: 255.0,
                mins: vec3(-20.0, -20.0, -30.0),
                maxs: vec3(20.0, 20.0, 45.0),
                walk_speed: 60.0,
                run_speed: 130.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(36.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 35,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 3,
                },
                gib: q2_gib(-175),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 3,
                    windup_secs: 0.3,
                    shot_interval_secs: 0.25,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 800.0,
                    damage_per_shot: 4.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec {
                    kind: PowerArmorKind::Shield,
                    cells: 200,
                    frontal_cone_dot: 0.3,
                    disabled_during_attack2: false,
                    skill3_bonus_cells: 0,
                },
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_gunner" => Self {
                classname: "monster_gunner",
                model: "models/monsters/gunner/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 175,
                skill_health_bonus: 0,
                mass: 200.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, if rerelease { 36.0 } else { 32.0 }),
                walk_speed: 60.0,
                run_speed: 121.25,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(25.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-70),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 4,
                    windup_secs: 0.5,
                    shot_interval_secs: 0.3,
                    reaim_each_shot: true,
                    yaw_step_deg: 6.0,
                    yaw_start_deg: -9.0,
                    projectile_speed: 600.0,
                    damage_per_shot: 50.0,
                    splash_radius: 90.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_infantry" | "monster_infantry_handler" => Self {
                classname: if classname == "monster_infantry_handler" {
                    "monster_infantry_handler"
                } else {
                    "monster_infantry"
                },
                model: "models/monsters/infantry/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 100,
                skill_health_bonus: 0,
                mass: 200.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 32.0),
                walk_speed: 55.0,
                run_speed: 143.75,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(25.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.6,
                    damaged_skin: 1,
                },
                gib: q2_gib(if rerelease { -65 } else { -40 }),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 12.0,
                volley: Some(VolleySpec {
                    shot_count: 8,
                    windup_secs: 1.0,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 0.0,
                    damage_per_shot: 3.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_parasite" => Self {
                classname: "monster_parasite",
                model: "models/monsters/parasite/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 175,
                skill_health_bonus: 0,
                mass: 250.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 24.0),
                walk_speed: 80.0,
                run_speed: 254.3,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(18.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 10,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-50),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 5.0,
                volley: Some(VolleySpec {
                    shot_count: 11,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 0.0,
                    damage_per_shot: 2.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_flyer" => Self {
                classname: "monster_flyer",
                model: "models/monsters/flyer/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 50,
                skill_health_bonus: 0,
                mass: 50.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, if rerelease { 16.0 } else { 32.0 }),
                walk_speed: 80.0,
                run_speed: 140.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(if rerelease { 12.0 } else { 8.0 }),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 0,
                    cooldown: 3.0,
                    anim_secs: 0.4,
                    damaged_skin: 1,
                },
                gib: q2_gib(-40),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 5.0,
                volley: Some(VolleySpec {
                    shot_count: 8,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 1000.0,
                    damage_per_shot: 1.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_hover" | "monster_daedalus" => {
                let daedalus = classname == "monster_daedalus";
                Self {
                    classname: if daedalus {
                        "monster_daedalus"
                    } else {
                        "monster_hover"
                    },
                    model: "models/monsters/hover/tris.md2",
                    default_skin: if daedalus { 2 } else { 0 },
                    model_scale: 1.0,
                    max_health: if daedalus { 450 } else { 240 },
                    skill_health_bonus: 0,
                    mass: if daedalus { 225.0 } else { 150.0 },
                    mins: vec3(-24.0, -24.0, -24.0),
                    maxs: vec3(24.0, 24.0, 32.0),
                    walk_speed: 60.0,
                    run_speed: 120.0,
                    yaw_speed: if daedalus { 25.0 } else { 20.0 },
                    locomotion: LocomotionKind::Fly,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(16.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 25,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin: if daedalus { 3 } else { 1 },
                    },
                    gib: q2_gib(-100),
                    infight: q2_infight(false),
                    attack_check: q2_range_default,
                    melee_reach: 0.0,
                    melee_damage: 0.0,
                    volley: Some(VolleySpec {
                        shot_count: 2,
                        windup_secs: 0.2,
                        shot_interval_secs: 0.2,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: 1000.0,
                        damage_per_shot: 1.0,
                        splash_radius: 0.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    // Exact `original/rogue/m_hover.c:751-752`: Daedalus has `POWER_ARMOR_SCREEN = 100`.
                    power_armor: if daedalus {
                        PowerArmorSpec {
                            kind: PowerArmorKind::Screen,
                            cells: 100,
                            frontal_cone_dot: 0.3,
                            disabled_during_attack2: false,
                            skill3_bonus_cells: 0,
                        }
                    } else {
                        PowerArmorSpec::NONE
                    },
                    death: DeathSequenceSpec {
                        death_anim_secs: 1.1,
                        visual_boss_explode_after_anim: true,
                        explosion_damage: 0.0,
                        explosion_radius: 0.0,
                        remove_on_finish: true,
                        builtin_drop_item: None,
                        suppress_drop_when_gibbed: false,
                        transform_into_class: None,
                    },
                    special: BossSpecialSpec::None,
                }
            }
            "monster_medic" | "monster_medic_commander" => {
                let cmdr = classname == "monster_medic_commander";
                Self {
                    classname: if cmdr {
                        "monster_medic_commander"
                    } else {
                        "monster_medic"
                    },
                    model: "models/monsters/medic/tris.md2",
                    default_skin: if cmdr { 2 } else { 0 },
                    model_scale: 1.0,
                    max_health: if cmdr { 600 } else { 300 },
                    skill_health_bonus: 0,
                    mass: if cmdr { 600.0 } else { 400.0 },
                    mins: vec3(-24.0, -24.0, -24.0),
                    maxs: vec3(24.0, 24.0, 32.0),
                    walk_speed: 60.0,
                    run_speed: 248.2,
                    yaw_speed: if cmdr { 40.0 } else { 20.0 },
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(25.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 25,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin: if cmdr { 3 } else { 1 },
                    },
                    gib: q2_gib(-130),
                    infight: q2_infight(true),
                    attack_check: q2_range_default,
                    melee_reach: 0.0,
                    melee_damage: 0.0,
                    volley: Some(VolleySpec {
                        shot_count: 12,
                        windup_secs: 0.3,
                        shot_interval_secs: 0.1,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: 1000.0,
                        damage_per_shot: 2.0,
                        splash_radius: 0.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec::NONE,
                    death: no_death_explode,
                    special: BossSpecialSpec::None,
                }
            }
            "monster_mutant" => Self {
                classname: "monster_mutant",
                model: "models/monsters/mutant/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 300,
                skill_health_bonus: 0,
                mass: 300.0,
                mins: if rerelease {
                    vec3(-18.0, -18.0, -24.0)
                } else {
                    vec3(-32.0, -32.0, -24.0)
                },
                maxs: if rerelease {
                    vec3(18.0, 18.0, 30.0)
                } else {
                    vec3(32.0, 32.0, 48.0)
                },
                walk_speed: 65.0,
                run_speed: 226.7,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(32.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-120),
                infight: q2_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 80.0,
                melee_damage: if rerelease { 9.5 } else { 12.0 },
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::MutantLeap {
                    enabled: !rerelease || (spawnflags & 8) == 0,
                    leap_damage: 45.0,
                },
            },
            "monster_chick" | "monster_chick_heat" => {
                let heat = classname == "monster_chick_heat";
                let (default_skin, damaged_skin) = if heat {
                    if rerelease {
                        // Rerelease `m_chick.cpp:281`: `skinnum = 2` -> `skinnum |= 1` = `3`!
                        (2, 3)
                    } else {
                        // Classic `xatrix/m_chick.c:270-275, 671`: full HP `skin 3` -> damaged `skin 2`!
                        (3, 2)
                    }
                } else {
                    (0, 1)
                };
                Self {
                    classname: if heat {
                        "monster_chick_heat"
                    } else {
                        "monster_chick"
                    },
                    model: "models/monsters/bitch/tris.md2",
                    default_skin,
                    model_scale: 1.0,
                    max_health: 175,
                    skill_health_bonus: 0,
                    mass: 200.0,
                    mins: vec3(-16.0, -16.0, 0.0),
                    maxs: vec3(16.0, 16.0, 56.0),
                    walk_speed: 55.0,
                    run_speed: 75.0,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(40.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 25,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin,
                    },
                    gib: q2_gib(-70),
                    infight: q2_infight(false),
                    attack_check: q2_range_default,
                    melee_reach: 80.0,
                    melee_damage: 12.5,
                    volley: Some(VolleySpec {
                        shot_count: 1,
                        windup_secs: 1.3,
                        shot_interval_secs: 0.0,
                        reaim_each_shot: false,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: if rerelease && !heat { 650.0 } else { 500.0 },
                        damage_per_shot: 50.0,
                        splash_radius: 70.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec::NONE,
                    death: no_death_explode,
                    special: BossSpecialSpec::None,
                }
            }
            "monster_tank" | "monster_tank_commander" => {
                let cmdr = classname == "monster_tank_commander";
                let n64_guardian = rerelease && (spawnflags & 8) != 0;
                let n64_heat = rerelease && (spawnflags & 16) != 0;
                Self {
                    classname: if cmdr {
                        "monster_tank_commander"
                    } else {
                        "monster_tank"
                    },
                    model: "models/monsters/tank/tris.md2",
                    default_skin: if cmdr { 2 } else { 0 },
                    model_scale: if n64_guardian { 1.5 } else { 1.0 },
                    max_health: if n64_guardian {
                        1500
                    } else if cmdr {
                        1000
                    } else {
                        750
                    },
                    skill_health_bonus: 0,
                    mass: 500.0,
                    mins: vec3(-32.0, -32.0, -16.0),
                    maxs: vec3(32.0, 32.0, if rerelease { 64.0 } else { 72.0 }),
                    walk_speed: 46.9,
                    run_speed: 46.9,
                    yaw_speed: 20.0,
                    locomotion: LocomotionKind::Walk,
                    counts_in_total_monsters: true,
                    immune_to_laser: false,
                    half_explosion_damage: false,
                    perception: q2_perception(48.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 30,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin: if cmdr { 3 } else { 1 },
                    },
                    gib: q2_gib(if cmdr { -225 } else { -200 }),
                    infight: q2_infight(true),
                    attack_check: q2_range_default,
                    melee_reach: 0.0,
                    melee_damage: 0.0,
                    volley: Some(VolleySpec {
                        shot_count: 3,
                        windup_secs: 2.1,
                        shot_interval_secs: 0.3,
                        reaim_each_shot: true,
                        yaw_step_deg: 0.0,
                        yaw_start_deg: 0.0,
                        projectile_speed: if n64_heat {
                            500.0
                        } else if rerelease {
                            650.0
                        } else {
                            550.0
                        },
                        damage_per_shot: 50.0,
                        splash_radius: 70.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec::NONE,
                    death: no_death_explode,
                    special: BossSpecialSpec::Supertank {
                        homing_rockets: n64_heat,
                    },
                }
            }
            "monster_tank_stand" => Self {
                classname: "monster_tank_stand",
                model: "models/monsters/tank/tris.md2",
                default_skin: 2,
                model_scale: 1.5,
                max_health: 1,
                skill_health_bonus: 0,
                mass: 500.0,
                mins: vec3(-48.0, -48.0, -24.0),
                maxs: vec3(48.0, 48.0, 96.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 0.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: false,
                immune_to_laser: true,
                half_explosion_damage: false,
                perception: q2_perception(48.0),
                pain: PainRule::None,
                gib: GibRule {
                    gib_health: i32::MIN,
                    inclusive_check: false,
                    always_gib: false,
                    never_meat_gib: true,
                    head_model: None,
                    gib_models: ["", "", ""],
                },
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: true,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::Boss3Stand,
            },
            "monster_floater" => Self {
                classname: "monster_floater",
                model: "models/monsters/float/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 200,
                skill_health_bonus: 0,
                mass: 300.0,
                mins: vec3(-24.0, -24.0, -24.0),
                maxs: vec3(24.0, 24.0, if rerelease { 48.0 } else { 32.0 }),
                walk_speed: 60.0,
                run_speed: 130.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Fly,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(16.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 25,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-80),
                infight: q2_infight(false),
                attack_check: q2_range_default,
                melee_reach: 80.0,
                melee_damage: 7.5,
                volley: Some(VolleySpec {
                    shot_count: 7,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.1,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 1000.0,
                    damage_per_shot: 1.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: DeathSequenceSpec {
                    death_anim_secs: 0.0,
                    visual_boss_explode_after_anim: true,
                    explosion_damage: 0.0,
                    explosion_radius: 0.0,
                    remove_on_finish: true,
                    builtin_drop_item: None,
                    suppress_drop_when_gibbed: false,
                    transform_into_class: None,
                },
                special: BossSpecialSpec::None,
            },
            "monster_flipper" => Self {
                classname: "monster_flipper",
                model: "models/monsters/flipper/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 50,
                skill_health_bonus: 0,
                mass: 100.0,
                mins: vec3(-16.0, -16.0, if rerelease { -8.0 } else { 0.0 }),
                maxs: vec3(16.0, 16.0, if rerelease { 20.0 } else { 32.0 }),
                walk_speed: 40.0,
                run_speed: 240.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Swim,
                counts_in_total_monsters: true,
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(16.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 0,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-30),
                infight: q2_infight(false),
                attack_check: AttackCheckMode::MeleeOnly,
                melee_reach: 80.0,
                melee_damage: 5.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::None,
            },
            "monster_boss2" => {
                let n64_variant = rerelease && (spawnflags & 8) != 0;
                Self {
                    classname: "monster_boss2",
                    model: "models/monsters/boss2/tris.md2",
                    default_skin: 0,
                    model_scale: 1.0,
                    max_health: 2000,
                    skill_health_bonus: 0,
                    mass: 1000.0,
                    mins: vec3(-56.0, -56.0, 0.0),
                    maxs: vec3(56.0, 56.0, 80.0),
                    walk_speed: 80.0,
                    run_speed: 100.0,
                    yaw_speed: 50.0,
                    locomotion: LocomotionKind::Fly,
                    counts_in_total_monsters: true,
                    immune_to_laser: true,
                    half_explosion_damage: false,
                    perception: q2_perception(48.0),
                    pain: PainRule::ThresholdWithBloodySkin {
                        threshold: 50,
                        cooldown: 3.0,
                        anim_secs: 0.5,
                        damaged_skin: 1,
                    },
                    gib: q2_gib(-200),
                    infight: q2_infight(true),
                    attack_check: AttackCheckMode::RangeChances {
                        melee: 0.8,
                        near: 0.8,
                        mid: 0.8,
                        far: 0.0,
                        stand_ground: if rerelease { 0.4 } else { 0.8 },
                        easy_scale: if rerelease { 1.0 } else { 0.5 },
                        hard_scale: if rerelease { 1.0 } else { 2.0 },
                        easy_melee_skip_prob: if rerelease { 0.0 } else { 0.75 },
                        cooldown_base: 0.6,
                        cooldown_rand: 0.4,
                    },
                    melee_reach: 0.0,
                    melee_damage: 0.0,
                    volley: Some(VolleySpec {
                        shot_count: 4,
                        windup_secs: 1.2,
                        shot_interval_secs: 0.0,
                        reaim_each_shot: false,
                        yaw_step_deg: 6.0,
                        yaw_start_deg: -9.0,
                        projectile_speed: if rerelease { 750.0 } else { 500.0 },
                        damage_per_shot: if n64_variant { 35.0 } else { 50.0 },
                        splash_radius: 70.0,
                        nightmare_extra_shots: 0,
                    }),
                    pre_lock_rail: None,
                    nightmare: NightmareRefireSpec::Q2,
                    power_armor: PowerArmorSpec::NONE,
                    death: DeathSequenceSpec {
                        death_anim_secs: 4.9,
                        visual_boss_explode_after_anim: true,
                        explosion_damage: 0.0,
                        explosion_radius: 0.0,
                        remove_on_finish: true,
                        builtin_drop_item: None,
                        suppress_drop_when_gibbed: false,
                        transform_into_class: None,
                    },
                    special: BossSpecialSpec::None,
                }
            }
            "misc_actor" => Self {
                classname: "misc_actor",
                model: "players/male/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 100,
                skill_health_bonus: 0,
                mass: 200.0,
                mins: vec3(-16.0, -16.0, -24.0),
                maxs: vec3(16.0, 16.0, 32.0),
                walk_speed: 55.0,
                run_speed: 140.0,
                yaw_speed: 20.0,
                locomotion: LocomotionKind::Walk,
                counts_in_total_monsters: false, // `AI_GOOD_GUY` (`m_actor.cpp:418`)
                immune_to_laser: false,
                half_explosion_damage: false,
                perception: q2_perception(25.0),
                pain: PainRule::ThresholdWithBloodySkin {
                    threshold: 10,
                    cooldown: 3.0,
                    anim_secs: 0.5,
                    damaged_skin: 1,
                },
                gib: q2_gib(-40),
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: false,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: q2_range_default,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: Some(VolleySpec {
                    shot_count: 1,
                    windup_secs: 0.2,
                    shot_interval_secs: 0.0,
                    reaim_each_shot: true,
                    yaw_step_deg: 0.0,
                    yaw_start_deg: 0.0,
                    projectile_speed: 0.0,
                    damage_per_shot: 15.0,
                    splash_radius: 0.0,
                    nightmare_extra_shots: 0,
                }),
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                special: BossSpecialSpec::InsaneMarine,
            },
            "monster_commander_body" => Self {
                classname: "monster_commander_body",
                model: "models/monsters/commandr/tris.md2",
                default_skin: 0,
                model_scale: 1.0,
                max_health: 100,
                skill_health_bonus: 0,
                mass: 400.0,
                mins: vec3(-32.0, -32.0, 0.0),
                maxs: vec3(32.0, 32.0, 48.0),
                walk_speed: 0.0,
                run_speed: 0.0,
                yaw_speed: 0.0,
                locomotion: LocomotionKind::Stationary,
                counts_in_total_monsters: false,
                immune_to_laser: rerelease,
                half_explosion_damage: false,
                perception: q2_perception(24.0),
                pain: PainRule::None,
                gib: q2_gib(-40),
                infight: InfightRule {
                    allow_same_class: false,
                    ignore_shots: true,
                    require_locomotion_match: false,
                    never_mad_at_player: true,
                },
                attack_check: AttackCheckMode::Passive,
                melee_reach: 0.0,
                melee_damage: 0.0,
                volley: None,
                pre_lock_rail: None,
                nightmare: NightmareRefireSpec::Q2,
                power_armor: PowerArmorSpec::NONE,
                death: no_death_explode,
                // `g_misc.cpp:1414`: `self->flags = FL_GODMODE` in Rerelease!
                special: if rerelease {
                    BossSpecialSpec::Boss3Stand
                } else {
                    BossSpecialSpec::None
                },
            },
            _ => return None,
        };
        Some(spec)
    }
}

// ---------------------------------------------------------------------------
// Live Runtime States: Monster, Charmed Ally, KEX .nav Bot, Q3 AAS/Fuzzy Bot
// ---------------------------------------------------------------------------

/// Active sequential volley firing cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveVolley {
    pub remaining_shots: u8,
    pub total_shots: u8,
    pub next_shot_time: f32,
    pub shot_interval: f32,
    pub locked_dir: Vec3,
    pub spec: VolleySpec,
}

/// Active pre-locked railgun aim (`self->pos1`) waiting for its fire frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingPreLockRail {
    pub locked_pos1: Vec3,
    pub fire_at: f32,
    pub spec: PreLockAimSpec,
}

/// Active Shub-Niggurath finale thrash state (`oldone.qc:82-225`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShubFinaleState {
    pub stage: u8,
    pub next_stage_time: f32,
    pub snapped_intermission: bool,
    pub exploded: bool,
}

/// Live per-instance monster simulation state.
#[derive(Clone, Debug)]
pub struct MonsterRuntimeState {
    pub spec: MonsterSpeciesSpec,
    pub skill: u8,
    pub spawnflags: u32,
    pub alerted: bool,
    pub ambush: bool,
    pub sound_woken: bool,
    pub sight_sound_played: bool,
    pub is_leaping: bool,
    pub in_attack2: bool,
    pub attack_finished: f32,
    pub pain_finished: f32,
    pub pain_anim_until: f32,
    /// Exact Zombie `inpain` (`0` = normal, `1` = fast pain, `2` = downed `SOLID_NOT`).
    pub zombie_inpain: u8,
    pub zombie_standup_at: f32,
    pub active_volley: Option<ActiveVolley>,
    pub pending_rail: Option<PendingPreLockRail>,
    pub death_explode_at: Option<f32>,
    pub death_exploded: bool,
    /// Chthon electrode tracking (`boss.qc:290-353`).
    pub chthon_lightning_end: f32,
    pub chthon_shocks_taken: u8,
    /// Shub-Niggurath finale progression (`oldone.qc`).
    pub shub_finale: Option<ShubFinaleState>,
    /// Q2 `point_combat` target waypoint & `player_trail` cursor.
    pub point_combat_goal: Option<Vec3>,
    pub last_sighting: Option<Vec3>,
    /// Explicit map-authored item drop (`self->item`).
    pub map_item_drop: Option<String>,
    /// Gremlin stolen weapon name (`hipgrem.qc`).
    pub stolen_weapon: Option<String>,
    /// Armagon upper torso independent yaw (`armabody.mdl`).
    pub armagon_body_yaw: f32,
    /// Power armor cells remaining.
    pub power_armor_cells: i32,
}

impl MonsterRuntimeState {
    pub fn new(spec: MonsterSpeciesSpec, skill: u8, spawnflags: u32) -> Self {
        let mut cells = spec.power_armor.cells;
        if skill == 3 {
            cells += spec.power_armor.skill3_bonus_cells;
        }
        Self {
            spec,
            skill,
            spawnflags,
            alerted: false,
            ambush: (spawnflags & 1) != 0,
            sound_woken: false,
            sight_sound_played: false,
            is_leaping: false,
            in_attack2: false,
            attack_finished: 0.0,
            pain_finished: 0.0,
            pain_anim_until: 0.0,
            zombie_inpain: 0,
            zombie_standup_at: 0.0,
            active_volley: None,
            pending_rail: None,
            death_explode_at: None,
            death_exploded: false,
            chthon_lightning_end: 0.0,
            chthon_shocks_taken: 0,
            shub_finale: None,
            point_combat_goal: None,
            last_sighting: None,
            map_item_drop: None,
            stolen_weapon: None,
            armagon_body_yaw: 0.0,
            power_armor_cells: cells,
        }
    }
}

/// Charmed ally state (Hipnotic Horn of Conjuring & Q2 Doppelganger/Monster Summon).
#[derive(Clone, Debug)]
pub struct CharmedAllyState {
    pub charmer: EntityId,
    pub monster: MonsterRuntimeState,
    pub lifetime_remaining: Option<f32>,
    pub last_band: CharmedBand,
}

/// Unified KEX `.nav` Bot bridge wrapping `quake_bots::behavior::rerelease::brain::BotBrainMemory`.
pub struct KexNavBotBridge {
    pub memory: BotBrainMemory,
    pub nav: Option<KexNavigationAsset>,
    pub active_goal_node: Option<usize>,
    pub move_speed: f32,
}

impl std::fmt::Debug for KexNavBotBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KexNavBotBridge")
            .field("target_id", &self.memory.target_id)
            .field("active_goal_node", &self.active_goal_node)
            .field("move_speed", &self.move_speed)
            .finish()
    }
}

impl KexNavBotBridge {
    pub fn new(nav: Option<KexNavigationAsset>, move_speed: f32) -> Self {
        Self {
            memory: BotBrainMemory::new(),
            nav,
            active_goal_node: None,
            move_speed,
        }
    }
}

/// Unified Q3 AAS / fuzzy-weight / chat bot bridge wrapping `quake_bots` tactical kernels.
#[derive(Clone, Debug)]
pub struct Q3AasBotBridge {
    pub name: String,
    pub skill: f32,
    pub aggression: f64,
    pub weapon_jumping: f64,
    pub chat_chance: f64,
    pub missionpack: bool,
    pub current_aas_area: i32,
    pub move_speed: f32,
    pub owned_weapons: Vec<i64>,
    pub rockets: i64,
    pub has_quad: bool,
    pub last_chat_time: f32,
    pub last_tactic: BotTactic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotTactic {
    Roam,
    Chase,
    Retreat,
    RocketJump,
}

impl Q3AasBotBridge {
    pub fn new(name: impl Into<String>, skill: f32, missionpack: bool) -> Self {
        Self {
            name: name.into(),
            skill,
            aggression: 65.0,
            weapon_jumping: 0.75,
            chat_chance: 0.25,
            missionpack,
            current_aas_area: 1,
            move_speed: 320.0,
            owned_weapons: vec![2, 5],
            rockets: 10,
            has_quad: false,
            last_chat_time: -30.0,
            last_tactic: BotTactic::Roam,
        }
    }

    pub fn best_weapon_priority(&self) -> i64 {
        let order = activation_order(self.missionpack);
        for &w in order.iter().rev() {
            if self.owned_weapons.contains(&w) {
                return w;
            }
        }
        1
    }

    pub fn evaluate_pickup_utility(
        &self,
        new_weapons: usize,
        ammo_given: &[(i64, i64)],
        ammo_costs: &[(i64, i64)],
    ) -> f64 {
        pickup_utility(new_weapons, ammo_given, ammo_costs)
    }
}

/// Unified brain enum over all actor controllers sharing one perception/faction query.
#[derive(Debug)]
pub enum ActorBrain {
    Monster(Box<MonsterRuntimeState>),
    CharmedAlly(Box<CharmedAllyState>),
    KexNavBot(Box<KexNavBotBridge>),
    Q3AasBot(Box<Q3AasBotBridge>),
}

/// A live actor instance inside the unified world.
#[derive(Debug)]
pub struct UnifiedActor {
    pub id: EntityId,
    pub faction: FactionId,
    pub owner: Option<EntityId>,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub health: i32,
    pub max_health: i32,
    pub armor: i32,
    pub skin: u8,
    pub solid: bool,
    pub alive: bool,
    pub gibbed: bool,
    pub invisible: bool,
    pub carrying_flag: bool,
    pub recently_fired: bool,
    pub target: Option<EntityId>,
    pub perception: PerceptionSpec,
    pub brain: ActorBrain,
}

impl UnifiedActor {
    pub fn eye_pos(&self) -> Vec3 {
        vec3(
            self.origin.x,
            self.origin.y,
            self.origin.z + self.perception.view_ofs_z,
        )
    }

    pub fn forward(&self) -> Vec3 {
        angle_vectors(self.angles).forward
    }

    pub fn spawn_monster(
        id: EntityId,
        spec: MonsterSpeciesSpec,
        origin: Vec3,
        angles: Vec3,
        skill: u8,
        spawnflags: u32,
    ) -> Self {
        let hp = spec.spawn_health(skill);
        let faction = match spec.special {
            BossSpecialSpec::Decoy { .. } | BossSpecialSpec::InsaneMarine => FactionId::GOOD_GUY,
            BossSpecialSpec::Boss3Stand => FactionId::NEUTRAL,
            _ => FactionId::MONSTER,
        };
        let state = MonsterRuntimeState::new(spec, skill, spawnflags);
        Self {
            id,
            faction,
            owner: None,
            origin,
            velocity: vec3(0.0, 0.0, 0.0),
            angles,
            mins: spec.mins,
            maxs: spec.maxs,
            health: hp,
            max_health: hp,
            armor: spec.combat_armor(),
            skin: spec.default_skin,
            solid: true,
            alive: true,
            gibbed: false,
            invisible: false,
            carrying_flag: false,
            recently_fired: false,
            target: None,
            perception: spec.perception,
            brain: ActorBrain::Monster(Box::new(state)),
        }
    }

    pub fn spawn_charmed_ally(
        id: EntityId,
        charmer: EntityId,
        spec: MonsterSpeciesSpec,
        origin: Vec3,
        angles: Vec3,
        skill: u8,
        lifetime_secs: Option<f32>,
    ) -> Self {
        let hp = spec.spawn_health(skill);
        let mut monster = MonsterRuntimeState::new(spec, skill, 0);
        monster.alerted = true;
        Self {
            id,
            faction: FactionId::CHARMED,
            owner: Some(charmer),
            origin,
            velocity: vec3(0.0, 0.0, 0.0),
            angles,
            mins: spec.mins,
            maxs: spec.maxs,
            health: hp,
            max_health: hp,
            armor: spec.combat_armor(),
            skin: spec.default_skin,
            solid: true,
            alive: true,
            gibbed: false,
            invisible: false,
            carrying_flag: false,
            recently_fired: false,
            target: None,
            perception: spec.perception,
            brain: ActorBrain::CharmedAlly(Box::new(CharmedAllyState {
                charmer,
                monster,
                lifetime_remaining: lifetime_secs,
                last_band: CharmedBand::Search,
            })),
        }
    }

    pub fn spawn_kex_bot(
        id: EntityId,
        faction: FactionId,
        origin: Vec3,
        angles: Vec3,
        nav: Option<KexNavigationAsset>,
    ) -> Self {
        Self {
            id,
            faction,
            owner: None,
            origin,
            velocity: vec3(0.0, 0.0, 0.0),
            angles,
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            health: 100,
            max_health: 100,
            armor: 0,
            skin: 0,
            solid: true,
            alive: true,
            gibbed: false,
            invisible: false,
            carrying_flag: false,
            recently_fired: false,
            target: None,
            perception: PerceptionSpec::q2_standard(22.0),
            brain: ActorBrain::KexNavBot(Box::new(KexNavBotBridge::new(nav, 300.0))),
        }
    }

    pub fn spawn_q3_bot(
        id: EntityId,
        faction: FactionId,
        name: impl Into<String>,
        origin: Vec3,
        angles: Vec3,
        skill: f32,
        missionpack: bool,
    ) -> Self {
        Self {
            id,
            faction,
            owner: None,
            origin,
            velocity: vec3(0.0, 0.0, 0.0),
            angles,
            mins: vec3(-15.0, -15.0, -24.0),
            maxs: vec3(15.0, 15.0, 32.0),
            health: 125,
            max_health: 100,
            armor: 0,
            skin: 0,
            solid: true,
            alive: true,
            gibbed: false,
            invisible: false,
            carrying_flag: false,
            recently_fired: false,
            target: None,
            perception: PerceptionSpec::arena_bot(),
            brain: ActorBrain::Q3AasBot(Box::new(Q3AasBotBridge::new(name, skill, missionpack))),
        }
    }
}

/// External non-AI participant (e.g., human player) visible to the unified actor perception layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticipantSnapshot {
    pub id: EntityId,
    pub faction: FactionId,
    pub owner: Option<EntityId>,
    pub origin: Vec3,
    pub view_ofs_z: f32,
    pub alive: bool,
    pub invisible: bool,
    pub carrying_flag: bool,
    pub recently_fired: bool,
}

/// Output events emitted during actor damage and simulation ticks.
#[derive(Clone, Debug, PartialEq)]
pub enum ActorEvent {
    Alerted {
        actor: EntityId,
        target: EntityId,
        play_sight_sound: bool,
    },
    InfightRetarget {
        actor: EntityId,
        new_target: EntityId,
    },
    PainFlinch {
        actor: EntityId,
        anim_secs: f32,
        play_sound: bool,
    },
    ZombieKnockedDown {
        actor: EntityId,
    },
    ZombieStoodUp {
        actor: EntityId,
    },
    BloodySkinSwap {
        actor: EntityId,
        new_skin: u8,
    },
    VolleyShotFired {
        actor: EntityId,
        target: Option<EntityId>,
        origin: Vec3,
        dir: Vec3,
        speed: f32,
        damage: f32,
        splash_radius: f32,
        shot_index: u8,
    },
    PreLockRailLocked {
        actor: EntityId,
        locked_pos1: Vec3,
        sound: &'static str,
    },
    PreLockRailFired {
        actor: EntityId,
        origin: Vec3,
        locked_pos1: Vec3,
        dir: Vec3,
        damage: f32,
    },
    MeleeStrike {
        actor: EntityId,
        target: EntityId,
        damage: f32,
    },
    ArmagonRepulsor {
        actor: EntityId,
        origin: Vec3,
        radius: f32,
        damage: f32,
        push_velocity: f32,
    },
    GremlinStoleWeapon {
        actor: EntityId,
        victim: EntityId,
        weapon: String,
    },
    GremlinSplit {
        parent: EntityId,
        spawn_origin: Vec3,
    },
    BerserkJumpSlam {
        actor: EntityId,
        origin: Vec3,
        radius: f32,
        damage: f32,
    },
    Died {
        actor: EntityId,
        gibbed: bool,
        head_model: Option<&'static str>,
        gib_models: [&'static str; 3],
        drop_item: Option<String>,
        transform_into: Option<&'static str>,
    },
    DeathExplosion {
        actor: EntityId,
        origin: Vec3,
        damage: f32,
        radius: f32,
        visual_only: bool,
    },
    ChthonElectrodeShock {
        actor: EntityId,
        shocks_taken: u8,
        killed: bool,
    },
    ShubIntermissionSnap {
        actor: EntityId,
    },
    ShubLightstyleUpdate {
        index: usize,
        pattern: &'static str,
    },
    ShubGibBurstAndFinale {
        actor: EntityId,
        gib_origins: Vec<Vec3>,
    },
    BotDecision {
        actor: EntityId,
        target: Option<EntityId>,
        move_dir: Vec3,
        tactic: BotTactic,
        fire: bool,
        chat_line: Option<String>,
    },
}

/// Parameters for applying damage to an actor via [`ActorWorld::apply_damage`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorDamageInput {
    pub target_id: EntityId,
    pub attacker_id: Option<EntityId>,
    pub raw_damage: i32,
    pub dflags: DamageFlags,
    pub hit_point: Vec3,
    pub is_lava_nail: bool,
    pub means_of_death: u32,
}

impl ActorDamageInput {
    pub fn new(target_id: EntityId, raw_damage: i32) -> Self {
        Self {
            target_id,
            attacker_id: None,
            raw_damage,
            dflags: DamageFlags::NONE,
            hit_point: vec3(0.0, 0.0, 0.0),
            is_lava_nail: false,
            means_of_death: 0,
        }
    }

    #[inline]
    pub const fn with_means_of_death(mut self, means_of_death: u32) -> Self {
        self.means_of_death = means_of_death;
        self
    }
}

/// Unified container driving monsters, charmed allies, KEX `.nav` bots, and Q3 AAS/fuzzy bots in one tick.
#[derive(Default)]
pub struct ActorWorld {
    pub actors: Vec<UnifiedActor>,
    pub factions: FactionMatrix,
    pub player_trail: Vec<Vec3>,
    pub lightstyle_patterns: Vec<String>,
    pub sim_time: f32,
    rng_state: u32,
}

impl ActorWorld {
    pub fn new() -> Self {
        let mut lightstyle_patterns = vec!["m".to_string(); 64];
        lightstyle_patterns[0] = "m".to_string();
        Self {
            actors: Vec::new(),
            factions: FactionMatrix::new(),
            player_trail: Vec::new(),
            lightstyle_patterns,
            sim_time: 0.0,
            rng_state: 0x5EED_1234,
        }
    }

    pub fn add_actor(&mut self, actor: UnifiedActor) {
        self.actors.push(actor);
    }

    pub fn actor(&self, id: EntityId) -> Option<&UnifiedActor> {
        self.actors.iter().find(|a| a.id == id)
    }

    pub fn actor_mut(&mut self, id: EntityId) -> Option<&mut UnifiedActor> {
        self.actors.iter_mut().find(|a| a.id == id)
    }

    pub fn record_player_trail(&mut self, pos: Vec3) {
        if self
            .player_trail
            .last()
            .is_none_or(|last| length3(sub3(pos, *last)) >= 48.0)
        {
            self.player_trail.push(pos);
            if self.player_trail.len() > 8 {
                self.player_trail.remove(0);
            }
        }
    }

    /// Count of living+dead actors that legitimately contribute to `total_monsters`.
    pub fn total_monsters_count(&self) -> usize {
        self.actors
            .iter()
            .filter(|a| match &a.brain {
                ActorBrain::Monster(m) => m.spec.counts_in_total_monsters,
                _ => false,
            })
            .count()
    }

    fn next_rand01(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32) / (u32::MAX as f32)
    }

    /// Triggers Chthon's electrode lever (`boss.qc:290-353`).
    /// Both electrodes must be triggered within `1.0s` (`lightning_end >= time + 1.0`) to shock Chthon.
    pub fn trigger_chthon_electrode(
        &mut self,
        chthon_id: EntityId,
        events: &mut Vec<ActorEvent>,
    ) -> bool {
        let now = self.sim_time;
        let Some(actor) = self.actor_mut(chthon_id) else {
            return false;
        };
        if !actor.alive {
            return false;
        }
        let ActorBrain::Monster(ref mut m) = actor.brain else {
            return false;
        };
        let BossSpecialSpec::Chthon {
            electrode_window_secs,
            hits_easy,
            hits_normal,
            ..
        } = m.spec.special
        else {
            return false;
        };

        if m.chthon_lightning_end > now {
            // Second electrode fired inside the 1.0s window -> deliver shock!
            m.chthon_lightning_end = 0.0;
            m.chthon_shocks_taken += 1;
            let needed = if m.skill == 0 { hits_easy } else { hits_normal };
            let killed = m.chthon_shocks_taken >= needed;
            if killed {
                actor.health = 0;
                actor.alive = false;
                actor.solid = false;
            }
            events.push(ActorEvent::ChthonElectrodeShock {
                actor: chthon_id,
                shocks_taken: m.chthon_shocks_taken,
                killed,
            });
            true
        } else {
            m.chthon_lightning_end = now + electrode_window_secs;
            false
        }
    }

    /// Gremlin weapon steal (`hipgrem.qc:97-250`) and corpse gorge split (`hipgrem.qc:480-560`).
    pub fn gremlin_gorge_corpse(
        &mut self,
        gremlin_id: EntityId,
        corpse_id: EntityId,
        events: &mut Vec<ActorEvent>,
    ) -> bool {
        let corpse_ok = self
            .actor(corpse_id)
            .is_some_and(|c| !c.alive && !c.gibbed && c.id != gremlin_id);
        if !corpse_ok {
            return false;
        }
        if let Some(c) = self.actor_mut(corpse_id) {
            c.gibbed = true;
        }
        let Some(g) = self.actor_mut(gremlin_id) else {
            return false;
        };
        let ActorBrain::Monster(ref m) = g.brain else {
            return false;
        };
        let BossSpecialSpec::Gremlin {
            gorge_heal,
            can_split,
            ..
        } = m.spec.special
        else {
            return false;
        };
        g.health = (g.health + gorge_heal).min(g.max_health);
        if can_split {
            let spawn_origin = add3(g.origin, vec3(36.0, 0.0, 0.0));
            events.push(ActorEvent::GremlinSplit {
                parent: gremlin_id,
                spawn_origin,
            });
        }
        true
    }

    /// Applies damage to an actor honoring Zombie `inpain`, strict `<` gib, Chthon `BOSS_KILLABLE`,
    /// Shub-Niggurath `40000` telefrag + finale trigger, Power Armor frontal cone, bloody skin swap,
    /// and Q1/Q2 infighting rules.
    pub fn apply_damage(&mut self, hit: ActorDamageInput, events: &mut Vec<ActorEvent>) -> i32 {
        let ActorDamageInput {
            target_id,
            attacker_id,
            raw_damage,
            dflags,
            hit_point,
            is_lava_nail,
            means_of_death,
        } = hit;
        let now = self.sim_time;
        let roll = self.next_rand01();
        let attacker_info = attacker_id.and_then(|aid| {
            self.actor(aid).map(|a| {
                let (cls, loco, ignore_shots) = match &a.brain {
                    ActorBrain::Monster(m) => (
                        Some(m.spec.classname),
                        m.spec.locomotion,
                        m.spec.infight.ignore_shots,
                    ),
                    ActorBrain::CharmedAlly(c) => (
                        Some(c.monster.spec.classname),
                        c.monster.spec.locomotion,
                        c.monster.spec.infight.ignore_shots,
                    ),
                    _ => (None, LocomotionKind::Walk, false),
                };
                (a.faction, cls, loco, ignore_shots)
            })
        });

        let Some(idx) = self.actors.iter().position(|a| a.id == target_id) else {
            return 0;
        };
        let actor = &mut self.actors[idx];
        if !actor.alive {
            return 0;
        }

        let actor_origin = actor.origin;
        let actor_forward = actor.forward();

        // Extract monster state mutably for damage, power armor, and special rules.
        let mut damage = raw_damage.max(0);
        let monster_mut = match &mut actor.brain {
            ActorBrain::Monster(m) => Some(m.as_mut()),
            ActorBrain::CharmedAlly(c) => Some(&mut c.monster),
            _ => None,
        };

        if let Some(m) = monster_mut {
            match m.spec.special {
                BossSpecialSpec::Boss3Stand => return 0,
                BossSpecialSpec::Chthon { boss_killable, .. } => {
                    // Classic Chthon is DAMAGE_NO; `BOSS_KILLABLE` takes damage from ALL weapons!
                    if !boss_killable {
                        return 0;
                    }
                }
                BossSpecialSpec::ShubNiggurath {
                    telefrag_threshold, ..
                } => {
                    if damage < telefrag_threshold {
                        actor.health = actor.max_health;
                        return 0;
                    }
                    // Telefrag kills Shub and starts `finale_1` immediately at t=0!
                    actor.health = 0;
                    actor.alive = false;
                    actor.solid = false;
                    m.shub_finale = Some(ShubFinaleState {
                        stage: 0,
                        next_stage_time: now,
                        snapped_intermission: true,
                        exploded: false,
                    });
                    events.push(ActorEvent::ShubIntermissionSnap { actor: target_id });
                    return damage;
                }
                _ => {}
            }

            if m.spec.immune_to_laser && dflags.contains(DamageFlags::ENERGY) {
                return 0;
            }
            if m.spec.half_explosion_damage && dflags.contains(DamageFlags::RADIUS) {
                damage /= 2;
            }

            // Power Armor absorption (3D frontal cone dot > 0.3 for Screen, integer truncation).
            let to_hit = normalize3_or_zero(sub3(hit_point, actor_origin));
            let (absorbed, cells_used) = m.spec.power_armor.absorb(
                m.power_armor_cells,
                damage,
                dflags,
                actor_forward,
                to_hit,
                m.in_attack2,
            );
            m.power_armor_cells = (m.power_armor_cells - cells_used).max(0);
            damage = (damage - absorbed).max(0);

            // Regular Combat Armor absorption (`g_combat.cpp:280-316`, e.g. Rerelease `monster_turret` `50` Combat Armor).
            if actor.armor > 0
                && damage > 0
                && !dflags.contains(DamageFlags::NO_ARMOR)
                && !dflags.contains(DamageFlags::NO_PROTECTION)
                && !dflags.contains(extra_damage_flags::NO_REG_ARMOR)
            {
                let ratio = if dflags.contains(DamageFlags::ENERGY) {
                    0.3_f32
                } else {
                    0.6_f32
                };
                let asave = ((damage as f32 * ratio).ceil() as i32)
                    .min(actor.armor)
                    .min(damage);
                actor.armor -= asave;
                damage -= asave;
            }

            // Zombie `inpain` 2-knockdown state machine (`zombie.qc:339-385`).
            if let PainRule::ZombieKnockdown {
                ignore_below,
                instant_down_at,
                gib_single_hit_at,
                down_duration_secs,
                fast_pain_window_secs,
            } = m.spec.pain
            {
                if m.zombie_inpain == 2 && !is_lava_nail && damage < gib_single_hit_at {
                    // Downed Zombie is `SOLID_NOT` and ignores non-lethal damage.
                    return 0;
                }
                if damage >= gib_single_hit_at || is_lava_nail {
                    actor.health = -100;
                    actor.alive = false;
                    actor.solid = false;
                    actor.gibbed = true;
                    events.push(ActorEvent::Died {
                        actor: target_id,
                        gibbed: true,
                        head_model: m.spec.gib.head_model,
                        gib_models: m.spec.gib.gib_models,
                        drop_item: None,
                        transform_into: None,
                    });
                    return damage;
                }
                // Non-lethal hits keep Zombie alive (`health` restored on standup).
                if damage < ignore_below {
                    return 0;
                }
                if damage >= instant_down_at {
                    m.zombie_inpain = 2;
                    m.zombie_standup_at = now + down_duration_secs;
                    actor.solid = false; // `SOLID_NOT` while downed!
                    events.push(ActorEvent::ZombieKnockedDown { actor: target_id });
                } else if m.zombie_inpain == 1 {
                    m.pain_finished = now + fast_pain_window_secs;
                } else if now < m.pain_finished {
                    m.zombie_inpain = 2;
                    m.zombie_standup_at = now + down_duration_secs;
                    actor.solid = false;
                    events.push(ActorEvent::ZombieKnockedDown { actor: target_id });
                } else {
                    m.zombie_inpain = 1;
                    m.pain_anim_until = now + 1.2;
                    events.push(ActorEvent::PainFlinch {
                        actor: target_id,
                        anim_secs: 1.2,
                        play_sound: true,
                    });
                }
                return damage;
            }
        }

        // Standard health subtraction
        actor.health -= damage;
        let post_hp = actor.health;
        let max_hp = actor.max_health;

        // Infighting & Pain & Death
        let monster_mut = match &mut actor.brain {
            ActorBrain::Monster(m) => Some(m.as_mut()),
            ActorBrain::CharmedAlly(c) => Some(&mut c.monster),
            _ => None,
        };

        if let Some(m) = monster_mut {
            // Infighting evaluation
            if post_hp > 0 {
                if let Some(aid) = attacker_id {
                    if aid != target_id && actor.target != Some(aid) {
                        let mut can_retarget = true;
                        if let Some((afac, acls, aloco, aignore)) = attacker_info {
                            if aignore || m.spec.infight.ignore_shots {
                                can_retarget = false;
                            }
                            if afac == FactionId::PLAYER && m.spec.infight.never_mad_at_player {
                                can_retarget = false;
                            }
                            if let Some(ac) = acls {
                                if ac == m.spec.classname && !m.spec.infight.allow_same_class {
                                    can_retarget = false;
                                }
                            }
                            if m.spec.infight.require_locomotion_match
                                && afac == FactionId::MONSTER
                                && aloco != m.spec.locomotion
                            {
                                can_retarget = false;
                            }
                        } else if m.spec.infight.never_mad_at_player {
                            can_retarget = false;
                        }
                        if can_retarget {
                            actor.target = Some(aid);
                            m.alerted = true;
                            events.push(ActorEvent::InfightRetarget {
                                actor: target_id,
                                new_target: aid,
                            });
                        }
                    }
                }
            }

            // Bloody skin swap (`health < max_health / 2` per `m_soldier.c:414`, `m_gladiator.c:243`)
            if let PainRule::ThresholdWithBloodySkin { damaged_skin, .. } = m.spec.pain {
                if post_hp > 0 && post_hp < max_hp / 2 && actor.skin != damaged_skin {
                    actor.skin = damaged_skin;
                    events.push(ActorEvent::BloodySkinSwap {
                        actor: target_id,
                        new_skin: damaged_skin,
                    });
                }
            }

            if post_hp <= 0 {
                actor.alive = false;
                actor.solid = false;
                let gibbed = m.spec.gib.should_gib(post_hp);
                actor.gibbed = gibbed;

                // Drop item: ONLY map-authored `item` OR Q1 builtin drop (suppressed if gibbed)
                let drop_item = if let Some(ref map_drop) = m.map_item_drop {
                    Some(map_drop.clone())
                } else if let Some(ref stolen) = m.stolen_weapon {
                    Some(stolen.clone())
                } else if !gibbed || !m.spec.death.suppress_drop_when_gibbed {
                    m.spec.death.builtin_drop_item.map(str::to_string)
                } else {
                    None
                };

                if m.spec.death.visual_boss_explode_after_anim {
                    // Schedule 0-damage visual BossExplode AFTER death animation finishes!
                    m.death_explode_at = Some(now + m.spec.death.death_anim_secs);
                } else if m.spec.death.explosion_damage > 0.0 {
                    // Genuine explosive death (Tarbaby, Wrath, Kamikaze, SpikeMine)
                    if m.spec.death.death_anim_secs <= 0.0 {
                        m.death_exploded = true;
                        events.push(ActorEvent::DeathExplosion {
                            actor: target_id,
                            origin: actor_origin,
                            damage: m.spec.death.explosion_damage,
                            radius: m.spec.death.explosion_radius,
                            visual_only: false,
                        });
                    } else {
                        m.death_explode_at = Some(now + m.spec.death.death_anim_secs);
                    }
                }

                events.push(ActorEvent::Died {
                    actor: target_id,
                    gibbed,
                    head_model: if gibbed { m.spec.gib.head_model } else { None },
                    gib_models: m.spec.gib.gib_models,
                    drop_item,
                    transform_into: m.spec.death.transform_into_class,
                });
            } else {
                // Pain flinch evaluation
                let (flinch, anim_secs, play_sound, new_cd) = match m.spec.pain {
                    PainRule::None | PainRule::ZombieKnockdown { .. } => (false, 0.0, false, None),
                    PainRule::Always {
                        anim_secs,
                        play_sound,
                    } => (true, anim_secs, play_sound, None),
                    PainRule::CooldownOnly {
                        cooldown,
                        anim_secs,
                        play_sound,
                    } => {
                        if now >= m.pain_finished {
                            (true, anim_secs, play_sound, Some(cooldown))
                        } else {
                            (false, 0.0, false, None)
                        }
                    }
                    PainRule::RandomDamageScale {
                        scale,
                        cooldown,
                        anim_secs,
                        check_pain_finished,
                        always_flinch_after_secs,
                        immune_while_leaping,
                        always_play_sound,
                    } => {
                        if immune_while_leaping && m.is_leaping {
                            (false, 0.0, false, None)
                        } else if check_pain_finished && now < m.pain_finished {
                            (false, 0.0, always_play_sound, None)
                        } else {
                            let forced =
                                always_flinch_after_secs.is_some_and(|w| now - m.pain_finished > w);
                            if forced || roll * scale <= damage as f32 {
                                (true, anim_secs, true, Some(cooldown))
                            } else {
                                (false, 0.0, always_play_sound, None)
                            }
                        }
                    }
                    PainRule::Chance {
                        probability,
                        cooldown,
                        anim_secs,
                    } => {
                        if now >= m.pain_finished && roll <= probability {
                            (true, anim_secs, true, Some(cooldown))
                        } else {
                            (false, 0.0, false, None)
                        }
                    }
                    PainRule::ThresholdWithBloodySkin {
                        threshold,
                        cooldown,
                        anim_secs,
                        ..
                    } => {
                        if now >= m.pain_finished && damage >= threshold {
                            (true, anim_secs, true, Some(cooldown))
                        } else {
                            (false, 0.0, false, None)
                        }
                    }
                };
                // Q2 Nightmare pain immunity (`M_ShouldReactToPain`, `g_monster.cpp:232`):
                // suppresses pain flinch on `skill >= 3` EXCEPT `MOD_CHAINFIST`!
                let suppress_nightmare_pain = m.skill >= 3
                    && m.spec.nightmare.suppress_pain_on_skill3
                    && means_of_death != MOD_CHAINFIST;
                if flinch && !suppress_nightmare_pain {
                    m.pain_anim_until = now + anim_secs;
                    if let Some(cd) = new_cd {
                        m.pain_finished = now + cd;
                    }
                    events.push(ActorEvent::PainFlinch {
                        actor: target_id,
                        anim_secs,
                        play_sound,
                    });
                } else if flinch {
                    if let Some(cd) = new_cd {
                        m.pain_finished = now + cd;
                    }
                }
                // Nightmare `combat.qc:200-201`: sets `pain_finished = time + 5` after `th_pain`
                if m.skill >= 3 && m.spec.nightmare.nightmare_pain_cooldown_5s {
                    m.pain_finished = now + 5.0;
                }
            }
        } else if post_hp <= 0 {
            actor.alive = false;
            actor.solid = false;
            let gibbed = post_hp <= -40;
            actor.gibbed = gibbed;
            events.push(ActorEvent::Died {
                actor: target_id,
                gibbed,
                head_model: None,
                gib_models: ["", "", ""],
                drop_item: None,
                transform_into: None,
            });
        }

        damage
    }

    /// Unified perception + decision + attack tick for ALL monsters, charmed allies, KEX bots, and Q3 bots.
    pub fn step(
        &mut self,
        world: &UnifiedWorld,
        participants: &[ParticipantSnapshot],
        dt: f32,
    ) -> Vec<ActorEvent> {
        self.sim_time += dt;
        let now = self.sim_time;
        let mut events = Vec::new();

        // Build unified candidate target list (external players + all living actors).
        let mut candidates: Vec<ParticipantSnapshot> = participants.to_vec();
        for a in &self.actors {
            candidates.push(ParticipantSnapshot {
                id: a.id,
                faction: a.faction,
                owner: a.owner,
                origin: a.origin,
                view_ofs_z: a.perception.view_ofs_z,
                alive: a.alive,
                invisible: a.invisible,
                carrying_flag: a.carrying_flag,
                recently_fired: a.recently_fired,
            });
        }

        let actor_count = self.actors.len();
        for idx in 0..actor_count {
            let roll = self.next_rand01();
            let roll2 = self.next_rand01();
            let trail_snapshot = self.player_trail.clone();
            let mut shub_lightstyle_set: Option<&'static str> = None;

            // Step dead actors' deferred BossExplode / Shub finale sequences.
            if !self.actors[idx].alive {
                let actor_id = self.actors[idx].id;
                let actor_origin = self.actors[idx].origin;
                if let ActorBrain::Monster(ref mut m) = self.actors[idx].brain {
                    // Deferred 0-damage BossExplode / timed death explosion AFTER death anim!
                    if let Some(explode_at) = m.death_explode_at {
                        if !m.death_exploded && now >= explode_at {
                            m.death_exploded = true;
                            m.death_explode_at = None;
                            events.push(ActorEvent::DeathExplosion {
                                actor: actor_id,
                                origin: actor_origin,
                                damage: m.spec.death.explosion_damage,
                                radius: m.spec.death.explosion_radius,
                                visual_only: m.spec.death.visual_boss_explode_after_anim,
                            });
                        }
                    }
                    // Shub-Niggurath `old_thrash1..15` loops 3x (`cnt != 3`), then `old_thrash16..19`
                    // (`g,c,b,a`), then `finale_4` restores `lightstyle(0, "m")` + 27 3D gib burst!
                    if let Some(ref mut finale) = m.shub_finale {
                        const SHUB_LOOP: [&str; 15] = [
                            "m", "k", "k", "i", "g", "e", "c", "a", "c", "e", "g", "i", "k", "m",
                            "m",
                        ];
                        const SHUB_TAIL: [&str; 4] = ["g", "c", "b", "a"];
                        const LOOP_TOTAL: usize = SHUB_LOOP.len() * 3;
                        const FULL_LEN: usize = LOOP_TOTAL + SHUB_TAIL.len();
                        if !finale.exploded && now >= finale.next_stage_time {
                            let s = finale.stage as usize;
                            if s < FULL_LEN {
                                let pat = if s < LOOP_TOTAL {
                                    SHUB_LOOP[s % SHUB_LOOP.len()]
                                } else {
                                    SHUB_TAIL[s - LOOP_TOTAL]
                                };
                                shub_lightstyle_set = Some(pat);
                                events.push(ActorEvent::ShubLightstyleUpdate {
                                    index: 0,
                                    pattern: pat,
                                });
                                finale.stage += 1;
                                finale.next_stage_time = now + 0.1;
                            } else {
                                finale.exploded = true;
                                // Exact `progs106/oldone.qc:237`: restore `lightstyle(0, "m")`!
                                shub_lightstyle_set = Some("m");
                                events.push(ActorEvent::ShubLightstyleUpdate {
                                    index: 0,
                                    pattern: "m",
                                });
                                let mut gibs = Vec::with_capacity(27);
                                for &z in &[16.0_f32, 80.0, 144.0] {
                                    for &x in &[-64.0_f32, 0.0, 64.0] {
                                        for &y in &[-64.0_f32, 0.0, 64.0] {
                                            gibs.push(add3(actor_origin, vec3(x, y, z)));
                                        }
                                    }
                                }
                                events.push(ActorEvent::ShubGibBurstAndFinale {
                                    actor: actor_id,
                                    gib_origins: gibs,
                                });
                            }
                        }
                    }
                }
                if let Some(pat) = shub_lightstyle_set {
                    if self.lightstyle_patterns.is_empty() {
                        self.lightstyle_patterns.push(pat.to_string());
                    } else {
                        // CRITICAL: overwrite index 0 in place, NEVER `.insert(0, ...)`!
                        self.lightstyle_patterns[0] = pat.to_string();
                    }
                }
                continue;
            }

            // Unified hostile target perception query (shared by monsters, charmed allies, KEX & Q3 bots!).
            let actor_id = self.actors[idx].id;
            let actor_faction = self.actors[idx].faction;
            let actor_owner = self.actors[idx].owner;
            let actor_eye = self.actors[idx].eye_pos();
            let actor_fwd = self.actors[idx].forward();
            let perception = self.actors[idx].perception;
            let cur_target = self.actors[idx].target;
            let unalerted_ambush = match &self.actors[idx].brain {
                ActorBrain::Monster(m) => m.ambush && !m.alerted && cur_target.is_none(),
                _ => false,
            };

            let best_visible = find_best_hostile_target(
                world,
                &self.factions,
                actor_id,
                actor_faction,
                actor_owner,
                actor_eye,
                actor_fwd,
                &perception,
                unalerted_ambush,
                &candidates,
                cur_target,
            );

            // Step brain by controller kind
            let actor = &mut self.actors[idx];
            match &mut actor.brain {
                ActorBrain::Monster(m) => {
                    step_monster_brain(
                        world,
                        actor_id,
                        &mut actor.origin,
                        &mut actor.angles,
                        &mut actor.health,
                        actor.max_health,
                        &mut actor.solid,
                        &mut actor.target,
                        m,
                        best_visible,
                        &candidates,
                        &trail_snapshot,
                        now,
                        dt,
                        roll,
                        roll2,
                        &mut events,
                    );
                }
                ActorBrain::CharmedAlly(c) => {
                    if let Some(ref mut life) = c.lifetime_remaining {
                        *life -= dt;
                        if *life <= 0.0 {
                            actor.alive = false;
                            actor.solid = false;
                            continue;
                        }
                    }
                    // Use `quake_content::q1_charmed` distance bands to follow/flee charmer when no hostile!
                    if let Some(charmer_snap) = candidates.iter().find(|p| p.id == c.charmer) {
                        let dist = length3(sub3(charmer_snap.origin, actor.origin));
                        c.last_band = charmed_band(dist as f64);
                        if best_visible.is_none() {
                            let dir = normalize3_or_zero(sub3(charmer_snap.origin, actor.origin));
                            match c.last_band {
                                CharmedBand::Hunt => {
                                    actor.origin = add3(
                                        actor.origin,
                                        scale3(dir, c.monster.spec.run_speed * dt),
                                    );
                                }
                                CharmedBand::HuntFlee => {
                                    actor.origin = add3(
                                        actor.origin,
                                        scale3(dir, -c.monster.spec.walk_speed * dt),
                                    );
                                }
                                CharmedBand::Search => {}
                            }
                        }
                    }
                    let origin_snap = actor.origin;
                    let filtered_target = best_visible.filter(|(t, dist)| {
                        if target_too_far(*dist as f64) {
                            return false;
                        }
                        let to_t = normalize3_or_zero(sub3(t.origin, origin_snap));
                        let dot = dot3(actor_fwd, to_t) as f64;
                        !hipnotic_fov_reject(*dist as f64, dot, true)
                    });
                    step_monster_brain(
                        world,
                        actor_id,
                        &mut actor.origin,
                        &mut actor.angles,
                        &mut actor.health,
                        actor.max_health,
                        &mut actor.solid,
                        &mut actor.target,
                        &mut c.monster,
                        filtered_target,
                        &candidates,
                        &trail_snapshot,
                        now,
                        dt,
                        roll,
                        roll2,
                        &mut events,
                    );
                }
                ActorBrain::KexNavBot(bot) => {
                    let (target_id, move_dir, fire) = if let Some((t, dist)) = best_visible {
                        bot.memory.target_id = t.id.0 as i32;
                        let dir = normalize3_or_zero(sub3(t.origin, actor.origin));
                        let step_scale = if dist > 128.0 {
                            bot.move_speed * dt
                        } else {
                            0.0
                        };
                        actor.origin = add3(actor.origin, scale3(dir, step_scale));
                        (Some(t.id), dir, true)
                    } else if let Some(ref nav) = bot.nav {
                        // Follow nearest KEX `.nav` node
                        if !nav.nodes.is_empty() {
                            let next_idx = bot
                                .active_goal_node
                                .map(|i| (i + 1) % nav.nodes.len())
                                .unwrap_or(0);
                            bot.active_goal_node = Some(next_idx);
                            let node_origin = nav.nodes[next_idx].origin;
                            let dir = normalize3_or_zero(sub3(node_origin, actor.origin));
                            actor.origin = add3(actor.origin, scale3(dir, bot.move_speed * dt));
                            (None, dir, false)
                        } else {
                            (None, vec3(0.0, 0.0, 0.0), false)
                        }
                    } else {
                        (None, vec3(0.0, 0.0, 0.0), false)
                    };
                    actor.target = target_id;
                    events.push(ActorEvent::BotDecision {
                        actor: actor_id,
                        target: target_id,
                        move_dir,
                        tactic: if target_id.is_some() {
                            BotTactic::Chase
                        } else {
                            BotTactic::Roam
                        },
                        fire,
                        chat_line: None,
                    });
                }
                ActorBrain::Q3AasBot(bot) => {
                    let hp = actor.health as i64;
                    let armor = actor.armor as i64;
                    let best_weapon = bot.best_weapon_priority();
                    let bad = bot_feeling_bad(best_weapon == 1, 0.0, hp);
                    let eff_aggression = (bot.aggression - bad * 0.5).max(0.0);
                    let can_rj = bot_rocketjump_ok(
                        true,
                        i64::from(bot.owned_weapons.contains(&5)),
                        bot.rockets,
                        i64::from(bot.has_quad),
                        hp,
                        armor,
                        bot.weapon_jumping,
                    );
                    let (target_id, move_dir, tactic, fire) = if let Some((t, _dist)) = best_visible
                    {
                        let to_t = normalize3_or_zero(sub3(t.origin, actor.origin));
                        let tactic = if bot_wants_retreat(eff_aggression) {
                            BotTactic::Retreat
                        } else if bot_wants_chase(eff_aggression) {
                            BotTactic::Chase
                        } else if can_rj {
                            BotTactic::RocketJump
                        } else {
                            BotTactic::Roam
                        };
                        let dir = match tactic {
                            BotTactic::Retreat => scale3(to_t, -1.0),
                            _ => to_t,
                        };
                        actor.origin = add3(actor.origin, scale3(dir, bot.move_speed * dt));
                        (Some(t.id), dir, tactic, true)
                    } else {
                        (None, vec3(0.0, 0.0, 0.0), BotTactic::Roam, false)
                    };
                    bot.last_tactic = tactic;
                    actor.target = target_id;
                    let chat_line = if target_id.is_some()
                        && now - bot.last_chat_time >= 25.0
                        && !chat_chance_refused(roll as f64, bot.chat_chance)
                    {
                        bot.last_chat_time = now;
                        Some(format!("{}: Locked on!", bot.name))
                    } else {
                        None
                    };
                    events.push(ActorEvent::BotDecision {
                        actor: actor_id,
                        target: target_id,
                        move_dir,
                        tactic,
                        fire,
                        chat_line,
                    });
                }
            }
        }

        events
    }
}

/// Shared unified target perception across all monsters, charmed allies, KEX bots, and Q3 bots.
#[allow(clippy::too_many_arguments)]
fn find_best_hostile_target(
    world: &UnifiedWorld,
    factions: &FactionMatrix,
    self_id: EntityId,
    self_faction: FactionId,
    self_owner: Option<EntityId>,
    self_eye: Vec3,
    self_forward: Vec3,
    perception: &PerceptionSpec,
    unalerted_ambush: bool,
    candidates: &[ParticipantSnapshot],
    current_target: Option<EntityId>,
) -> Option<(ParticipantSnapshot, f32)> {
    let mut best: Option<(ParticipantSnapshot, f32)> = None;
    for &cand in candidates {
        if !cand.alive || cand.id == self_id {
            continue;
        }
        let rel = factions.relation(
            self_faction,
            self_owner,
            self_id,
            cand.faction,
            cand.owner,
            cand.id,
        );
        if rel != FactionRelation::Hostile && current_target != Some(cand.id) {
            continue;
        }
        // Invisibility check (`ai_dmq3.c`: flag carriers & firing targets are never invisible)
        if cand.invisible {
            let revealed = perception.invis_revealed_by_flag_or_fire
                && (cand.carrying_flag || cand.recently_fired);
            if !revealed {
                continue;
            }
        }
        let target_eye = vec3(
            cand.origin.x,
            cand.origin.y,
            cand.origin.z + cand.view_ofs_z,
        );
        let delta = sub3(target_eye, self_eye);
        let dist = length3(delta);
        if dist > perception.sight_range {
            continue;
        }
        // Check FOV unless already targeted or within melee distance
        if current_target != Some(cand.id) && dist >= perception.melee_distance {
            let dir = normalize3_or_zero(delta);
            if !perception.in_front(self_forward, dir, unalerted_ambush) {
                continue;
            }
        }
        // LOS trace against world geometry
        let tp = TraceProfile::point(ContentMask::MASK_SOLID)
            .with_pass(Some(self_id), self_owner)
            .with_ignore_non_bsp(true);
        let tr = world.trace(self_eye, target_eye, &tp);
        if tr.fraction < 1.0 {
            continue;
        }
        if best.is_none_or(|(_, d)| dist < d) {
            best = Some((cand, dist));
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn step_monster_brain(
    world: &UnifiedWorld,
    actor_id: EntityId,
    origin: &mut Vec3,
    angles: &mut Vec3,
    health: &mut i32,
    max_health: i32,
    solid: &mut bool,
    target: &mut Option<EntityId>,
    m: &mut MonsterRuntimeState,
    best_visible: Option<(ParticipantSnapshot, f32)>,
    candidates: &[ParticipantSnapshot],
    player_trail: &[Vec3],
    now: f32,
    dt: f32,
    roll: f32,
    roll2: f32,
    events: &mut Vec<ActorEvent>,
) {
    // 1. Zombie downed standup check (`zombie.qc:353-385`)
    if m.zombie_inpain == 2 {
        if now >= m.zombie_standup_at {
            // `walkmove(0,0)` overlap check before standing up!
            let tp = TraceProfile::aabb(m.spec.mins, m.spec.maxs, ContentMask::MASK_PLAYERSOLID)
                .with_pass(Some(actor_id), None);
            let tr = world.trace(*origin, *origin, &tp);
            if tr.start_solid || tr.all_solid {
                // Obstructed by player/monster standing on top: stay downed another 5.0s!
                m.zombie_standup_at = now + 5.0;
            } else {
                m.zombie_inpain = 0;
                *solid = true;
                *health = max_health; // Full heal on standup!
                events.push(ActorEvent::ZombieStoodUp { actor: actor_id });
            }
        }
        return;
    }

    // Reset fast pain `inpain = 1 -> 0` when pain animation finishes (`zombie_run1`).
    if m.zombie_inpain == 1 && now >= m.pain_anim_until {
        m.zombie_inpain = 0;
    }

    // 2. Pain flinch stun
    if now < m.pain_anim_until {
        return;
    }

    // 3. Fire pending pre-locked railgun (`gladiator`, `makron`, `arachnid`, `carrier`, `widow`)
    // Traces along saved `pos1 - origin`, NOT live target position!
    if let Some(pending) = m.pending_rail {
        if now >= pending.fire_at {
            m.pending_rail = None;
            let eye = vec3(origin.x, origin.y, origin.z + m.spec.perception.view_ofs_z);
            let dir = normalize3_or_zero(sub3(pending.locked_pos1, eye));
            events.push(ActorEvent::PreLockRailFired {
                actor: actor_id,
                origin: eye,
                locked_pos1: pending.locked_pos1,
                dir,
                damage: pending.spec.damage,
            });
            return;
        }
        return;
    }

    // 4. Advance active sequential multi-shot volley (`enforcer`, `wizard`, `hknight`, `scourge`, `shambler`, etc.)
    if let Some(ref mut volley) = m.active_volley {
        if now >= volley.next_shot_time {
            let shot_idx = volley.total_shots - volley.remaining_shots;
            let eye = vec3(origin.x, origin.y, origin.z + m.spec.perception.view_ofs_z);
            let mut dir = volley.locked_dir;
            if volley.spec.reaim_each_shot {
                if let Some((t, _)) = best_visible {
                    let target_pt = vec3(t.origin.x, t.origin.y, t.origin.z + t.view_ofs_z * 0.5);
                    dir = normalize3_or_zero(sub3(target_pt, eye));
                }
            }
            if volley.spec.yaw_step_deg != 0.0 || volley.spec.yaw_start_deg != 0.0 {
                let offset_rad = (volley.spec.yaw_start_deg
                    + volley.spec.yaw_step_deg * shot_idx as f32)
                    .to_radians();
                let (s, c) = offset_rad.sin_cos();
                dir = normalize3_or_zero(vec3(dir.x * c - dir.y * s, dir.x * s + dir.y * c, dir.z));
            }
            let shot_speed = m
                .spec
                .pod_homing_speed(m.skill)
                .unwrap_or(volley.spec.projectile_speed);
            let shot_damage = match m.spec.special {
                BossSpecialSpec::Q2Shambler {
                    lightning_damage_min,
                    lightning_damage_max,
                    lightning_mod,
                    ..
                } => {
                    let _ = lightning_mod;
                    let span = (lightning_damage_max - lightning_damage_min + 1).max(1);
                    let rolled = (lightning_damage_min + (roll * span as f32) as i32)
                        .clamp(lightning_damage_min, lightning_damage_max);
                    rolled as f32
                }
                _ => volley.spec.damage_per_shot,
            };
            events.push(ActorEvent::VolleyShotFired {
                actor: actor_id,
                target: *target,
                origin: eye,
                dir,
                speed: shot_speed,
                damage: shot_damage,
                splash_radius: volley.spec.splash_radius,
                shot_index: shot_idx,
            });
            volley.remaining_shots -= 1;
            if volley.remaining_shots == 0 {
                let check_refire = m.skill >= 3 && m.spec.nightmare.check_refire;
                m.active_volley = None;
                if check_refire && best_visible.is_some() {
                    m.attack_finished = now; // `SUB_CheckRefire` immediate loop!
                }
            } else {
                volley.next_shot_time = now + volley.spec.shot_interval_secs;
            }
        }
        return;
    }

    // 5. Passive species (`monster_boss3_stand`, `misc_insane`, `monster_decoy`)
    if m.spec.attack_check == AttackCheckMode::Passive {
        return;
    }

    // 6. Acquisition & Lost-LOS `point_combat` / `player_trail` pursuit
    if let Some((vis_target, dist)) = best_visible {
        let newly_alerted = !m.alerted;
        if newly_alerted || *target != Some(vis_target.id) {
            *target = Some(vis_target.id);
            m.alerted = true;
            let play_sight = !m.sight_sound_played;
            m.sight_sound_played = true;
            events.push(ActorEvent::Alerted {
                actor: actor_id,
                target: vis_target.id,
                play_sight_sound: play_sight,
            });
        }
        m.last_sighting = Some(vis_target.origin);

        // Face target
        let to_t = sub3(vis_target.origin, *origin);
        angles.y = to_t.y.atan2(to_t.x).to_degrees();
        if matches!(m.spec.special, BossSpecialSpec::Armagon { .. }) {
            m.armagon_body_yaw = angles.y;
        }

        // Armagon close-range repulsor (< 200u)
        if let BossSpecialSpec::Armagon {
            repulsor_range,
            repulsor_damage,
            repulsor_push,
            ..
        } = m.spec.special
        {
            if dist < repulsor_range && now >= m.attack_finished {
                m.attack_finished = now + 1.2;
                events.push(ActorEvent::ArmagonRepulsor {
                    actor: actor_id,
                    origin: *origin,
                    radius: repulsor_range,
                    damage: repulsor_damage,
                    push_velocity: repulsor_push,
                });
                return;
            }
        }

        // Rerelease Berserk jump-slam (`enabled == true` ONLY in Rerelease!)
        if let BossSpecialSpec::BerserkSlam {
            enabled: true,
            cooldown_secs,
            slam_radius,
            slam_damage,
        } = m.spec.special
        {
            if dist > 150.0 && dist < 450.0 && now >= m.attack_finished {
                m.attack_finished = now + cooldown_secs;
                events.push(ActorEvent::BerserkJumpSlam {
                    actor: actor_id,
                    origin: vis_target.origin,
                    radius: slam_radius,
                    damage: slam_damage,
                });
                return;
            }
        }

        // Mutant leap attack (`m_mutant.cpp:299, 423`, suppressed by flag `8` `NOJUMPING` in Rerelease)
        if let BossSpecialSpec::MutantLeap {
            enabled: true,
            leap_damage,
        } = m.spec.special
        {
            let _ = matches!(m.spec.special, BossSpecialSpec::Supertank { homing_rockets } if homing_rockets);
            if dist > 100.0 && dist <= 250.0 && now >= m.attack_finished {
                m.attack_finished = now + 1.0;
                events.push(ActorEvent::MeleeStrike {
                    actor: actor_id,
                    target: vis_target.id,
                    damage: leap_damage,
                });
                return;
            }
        }

        // Melee attack check
        if m.spec.melee_reach > 0.0 && dist <= m.spec.melee_reach && now >= m.attack_finished {
            // Gremlin weapon steal attempt (`hipgrem.qc:97-250`)
            if let BossSpecialSpec::Gremlin { steal_chance, .. } = m.spec.special {
                if m.stolen_weapon.is_none() && roll < steal_chance {
                    let stolen = "weapon_shotgun".to_string();
                    m.stolen_weapon = Some(stolen.clone());
                    events.push(ActorEvent::GremlinStoleWeapon {
                        actor: actor_id,
                        victim: vis_target.id,
                        weapon: stolen,
                    });
                }
            }
            if !(m.skill >= 3 && m.spec.nightmare.skip_attack_finished) {
                m.attack_finished = now + 0.8;
            }
            let strike_damage = match m.spec.special {
                BossSpecialSpec::Q2Shambler {
                    smash_damage,
                    claw_damage,
                    ..
                } => {
                    // Exact `m_shambler.cpp:467`: `if (chance > 0.6 || self->health == 600)` smash, else claw!
                    if *health == max_health || roll > 0.6 {
                        smash_damage
                    } else {
                        claw_damage
                    }
                }
                _ => m.spec.melee_damage,
            };
            events.push(ActorEvent::MeleeStrike {
                actor: actor_id,
                target: vis_target.id,
                damage: strike_damage,
            });
            return;
        }

        // Ranged attack check (`OgreCheckAttack`, `ShamCheckAttack`, `M_CheckAttack`, etc.)
        if now >= m.attack_finished {
            let band = m.spec.perception.classify_range(dist);
            let (fire_now, cd_base, cd_rand) = match m.spec.attack_check {
                AttackCheckMode::MeleeOnly | AttackCheckMode::Passive => (false, 0.0, 0.0),
                AttackCheckMode::UnconditionalInRange {
                    max_range,
                    cooldown_base,
                    cooldown_rand,
                } => (dist <= max_range, cooldown_base, cooldown_rand),
                AttackCheckMode::RangeChances {
                    melee,
                    near,
                    mid,
                    far,
                    easy_scale,
                    hard_scale,
                    easy_melee_skip_prob,
                    cooldown_base,
                    cooldown_rand,
                    ..
                } => {
                    let mut chance = match band {
                        RangeBand::Melee => melee,
                        RangeBand::Near => near,
                        RangeBand::Mid => mid,
                        RangeBand::Far => far,
                    };
                    if m.skill == 0 {
                        if band == RangeBand::Melee && roll2 < easy_melee_skip_prob {
                            chance = 0.0;
                        } else {
                            chance *= easy_scale;
                        }
                    } else if m.skill >= 2 {
                        chance *= hard_scale;
                    }
                    (roll < chance, cooldown_base, cooldown_rand)
                }
            };

            if fire_now {
                // Pre-locked railgun (`gladiator`, `makron`, `arachnid`, `carrier`, `widow`)
                if let Some(rail) = m.spec.pre_lock_rail {
                    if dist > rail.min_range {
                        let locked_pos1 = vec3(
                            vis_target.origin.x,
                            vis_target.origin.y,
                            vis_target.origin.z + vis_target.view_ofs_z,
                        );
                        m.pending_rail = Some(PendingPreLockRail {
                            locked_pos1,
                            fire_at: now + rail.lock_delay_secs,
                            spec: rail,
                        });
                        if !(m.skill >= 3 && m.spec.nightmare.skip_attack_finished) {
                            m.attack_finished = now + cd_base + cd_rand * roll2;
                        }
                        events.push(ActorEvent::PreLockRailLocked {
                            actor: actor_id,
                            locked_pos1,
                            sound: rail.sound,
                        });
                        return;
                    }
                }

                // Sequential volley (`enforcer`, `wizard`, `hknight`, `shalrath`, `shambler`, etc.)
                if let Some(volley_spec) = m.spec.volley {
                    let extra = if m.skill >= 3 {
                        volley_spec.nightmare_extra_shots
                    } else {
                        0
                    };
                    let total = volley_spec.shot_count.saturating_add(extra);
                    let eye = vec3(origin.x, origin.y, origin.z + m.spec.perception.view_ofs_z);
                    let target_pt = vec3(
                        vis_target.origin.x,
                        vis_target.origin.y,
                        vis_target.origin.z + vis_target.view_ofs_z * 0.5,
                    );
                    m.active_volley = Some(ActiveVolley {
                        remaining_shots: total,
                        total_shots: total,
                        next_shot_time: now + volley_spec.windup_secs,
                        shot_interval: volley_spec.shot_interval_secs,
                        locked_dir: normalize3_or_zero(sub3(target_pt, eye)),
                        spec: volley_spec,
                    });
                    if !(m.skill >= 3 && m.spec.nightmare.skip_attack_finished) {
                        m.attack_finished = now + cd_base + cd_rand * roll2;
                    }
                    return;
                }
            }
        }

        // Chase target at exact `run_speed`
        let dir = normalize3_or_zero(sub3(vis_target.origin, *origin));
        let step_dist = m.spec.run_speed * dt;
        *origin = add3(*origin, scale3(dir, step_dist));
    } else if m.alerted {
        // Lost LOS: pursue `point_combat`, `last_sighting`, or Q2 `player_trail` breadcrumbs
        let goal = if m.spec.perception.use_point_combat && m.point_combat_goal.is_some() {
            m.point_combat_goal
        } else if m.spec.perception.use_player_trail && !player_trail.is_empty() {
            player_trail.last().copied()
        } else {
            m.last_sighting.or_else(|| {
                target.and_then(|tid| candidates.iter().find(|c| c.id == tid).map(|c| c.origin))
            })
        };
        if let Some(goal_pos) = goal {
            let delta = sub3(goal_pos, *origin);
            let dist = length3(delta);
            if dist > 8.0 {
                let dir = normalize3_or_zero(delta);
                *origin = add3(*origin, scale3(dir, m.spec.run_speed * dt));
            } else if m.point_combat_goal.is_some() {
                m.point_combat_goal = None;
            }
        }
    } else if m.spec.walk_speed > 0.0 && m.spec.locomotion != LocomotionKind::Stationary {
        // Unalerted patrol advances at exact `walk_speed` (never `run_speed * 0.5`)!
        let fwd = angle_vectors(*angles).forward;
        *origin = add3(*origin, scale3(fwd, m.spec.walk_speed * dt));
    }
}
