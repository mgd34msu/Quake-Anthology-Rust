// SPDX-License-Identifier: GPL-2.0-or-later
//! Pure-data 1:1 title, expansion, and rerelease preset bundles for all 18 audited
//! titles + dedicated Rerelease/Classic N64 variants + hybrid composition (`TitlePreset::merge_overlay`).
//!
//! Zero `GameFamily` enums or branches: every Classic edition, expansion, rerelease,
//! and custom hybrid game is pure capability data consumed uniformly by `physics`,
//! `actors`, `movers`, `triggers`, and `modes`.

use crate::actors::PerceptionSpec;
use crate::contracts::{BallisticProfile, MoveProfile, PusherProfile};
use crate::triggers::{BODY_QUEUE_SIZE, Q3_GIB_HEALTH};

/// Pure-data monster, combat, and ruleset toggles for a title preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleRuleset {
    /// Strict Classic isolation gate: `false` on ALL Classic editions!
    pub rerelease_features: bool,
    /// Xatrix monster/weapon rules (e.g., Xatrix Brain eye lasers & tongue pull).
    pub xatrix_rules: bool,
    /// `monster_jorg` spawn HP (`3000` Classic `m_boss31.c:728`, `8000` Rerelease `m_boss31.cpp:616`).
    pub jorg_health: i32,
    /// `monster_berserk` jump-slam (`false` Classic `m_berserk.c:446`, `true` Rerelease).
    pub berserk_jump_slam: bool,
    /// `monster_brain` eye lasers & tongue pull (`false` Classic `baseq2`, `true` Xatrix/Rerelease).
    pub brain_ranged_lasers: bool,
    /// Q1 Rerelease Nightmare 50 HP cap (`None` on Classic Q1, `Some(50)` on Q1 Rerelease).
    pub nightmare_hp_cap: Option<i32>,
    /// Classic Q1 Nightmare turret-fire (`true` Classic Q1 `progs106/subs.qc:242`, `false` Q1 Rerelease `quakec/subs.qc:315`).
    pub nightmare_turret_fire: bool,
    /// Classic Q1 Shambler 4th Nightmare lightning bolt (`true` Classic Q1, `false` Q1 Rerelease `quakec/monsters/shambler.qc:310`).
    pub shambler_nightmare_extra_bolt: bool,
    /// Classic Q1 Vore 350 u/s Nightmare pod speed (`true` Classic Q1 `350.0`, `false` Q1 Rerelease `250.0`).
    pub vore_nightmare_fast_pod: bool,
    /// Classic Q1 `monster_fish` double `total_monsters` increment (`true` Classic `id1`/`rogue`/`dopa`, `false` Rerelease/Hipnotic).
    pub fish_double_monster_count: bool,
    /// Optional `monster_fish` gib health threshold (`Some(-20)` Hipnotic `rotfish.qc:161`, `None` `id1`/`rogue`/`dopa`/`mg1`/`mg3`).
    pub fish_gib_health: Option<i32>,
    /// Q1 Rerelease DM/coop monster kills grant frag (`true` Q1 Rerelease, `false` Classic Q1).
    pub monster_kills_grant_frag: bool,
    /// Classic `id1` `SUB_UseTargets` early return after `killtarget` (`true` Classic `id1`, `false` Rerelease/Hipnotic/Rogue/Q2/Q3).
    pub killtarget_skips_target: bool,
    /// Classic Q1 `teamplay == 1` self-damage immunity (`true` Classic Q1 `progs106/combat.qc:164`, `false` Q1 Rerelease).
    pub teamplay1_blocks_self_damage: bool,
    /// `misc_explobox` detonation delay (`0.0` Classic Q1/Hipnotic/Rogue, `0.3` Q1 Rerelease `id1`/`dopa`/`mg1`, `0.2` Classic Q2, `0.75` Q2 Rerelease).
    pub explobox_delay_secs: f32,
    /// Q2 Rerelease fast weapon switching (`false` Classic Q1/Q2, `true` Q2 Rerelease).
    pub fast_weapon_switch: bool,
    /// Q2 Rerelease same-tick `surprise_time` (`false` Classic Q2, `true` Q2 Rerelease `g_combat.cpp:609-614`).
    pub same_tick_surprise_bonus: bool,
    /// Q2 Power Screen/Shield `DAMAGE_ENERGY` `0.5x` capacity / `2x` cell drain penalty (`true` Q2 presets, `false` Q1/Q3).
    pub power_armor_energy_penalty: bool,
    /// Q2 Rerelease Power Screen/Shield minimum cell floor `max(damage_per_cell, power_used)` (`false` Classic Q2, `true` Q2 Rerelease).
    pub power_armor_min_cell_floor: bool,
    /// Classic Q2 SP Machinegun progressive upward recoil climb (`-1.5° * shots`, `false` in Rerelease).
    pub sp_machinegun_recoil_climb: bool,
    /// Classic Rogue weapon tuning (`Chainfist 64u/15dmg`, `ETF 750`, `Disruptor 45`) vs Rerelease.
    pub classic_rogue_weapon_balance: bool,
    /// Q2 64 (`q64/*`) instant powerup activation on pickup & crouch disabled.
    pub n64_instant_items: bool,
    /// Quad Damage multiplier (`4.0` Q1/Q2, `3.0` Q3).
    pub quad_damage_factor: f32,
    /// Grapple hook enabled in loadout.
    pub grapple_enabled: bool,
    /// CTF / TA runes or techs enabled.
    pub runes_enabled: bool,
    /// Supported worldspawn lightstyle count (`12` Classic Q1/Q2 `0..11`, `15` Q2 Rerelease `0..14`).
    pub supported_lightstyles: usize,
    /// Maximum QuakeC builtin number (`Some(78)` Classic WinQuake, `Some(92)` Q1 Rerelease, `None` non-QC).
    pub qc_max_builtin: Option<u16>,
    /// Q2 `misc_explobox` default HP (`20` Q1, `10` Q2 `g_misc.c:997`).
    pub explobox_health: i32,
    /// `misc_explobox` default explosion damage (`160` Q1, `150` Q2 `g_misc.c:999`).
    pub explobox_damage: f32,
    /// `func_explosive` default explosion damage when unset (`0.0` per `g_misc.c:760`!).
    pub func_explosive_default_dmg: f32,
    /// Teleporter exit speed (`300.0` Q1, `0.0` Q2, `400.0` Q3).
    pub teleport_exit_speed: f32,
    /// Corpse gib threshold (`-40` Q3 inclusive, strict `<` per species in Q1/Q2).
    pub corpse_gib_health: i32,
    pub corpse_gib_inclusive: bool,
    pub body_queue_size: usize,
}

/// Complete, pure-data 1:1 title preset bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct TitlePreset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub hybrid_composed: bool,
    pub movement: MoveProfile,
    pub grenade_ballistics: BallisticProfile,
    pub missile_ballistics: BallisticProfile,
    pub pusher: PusherProfile,
    pub perception: PerceptionSpec,
    pub rules: TitleRuleset,
    pub weapon_roster: Vec<&'static str>,
    pub default_modes: Vec<&'static str>,
}

const Q1_ID1_WEAPONS: [&str; 8] = [
    "axe",
    "shotgun",
    "super_shotgun",
    "nailgun",
    "super_nailgun",
    "grenade_launcher",
    "rocket_launcher",
    "lightning_gun",
];

const Q2_BASE_WEAPONS: [&str; 11] = [
    "blaster",
    "shotgun",
    "super_shotgun",
    "machinegun",
    "chaingun",
    "hand_grenade",
    "grenade_launcher",
    "rocket_launcher",
    "hyperblaster",
    "railgun",
    "bfg10k",
];

const Q2_XATRIX_EXTRA_WEAPONS: [&str; 3] = ["ion_ripper", "phalanx", "trap"];

const Q2_ROGUE_EXTRA_WEAPONS: [&str; 6] = [
    "chainfist",
    "etf_rifle",
    "prox_launcher",
    "plasma_beam",
    "disruptor",
    "tesla",
];

const Q3_BASE_WEAPONS: [&str; 10] = [
    "gauntlet",
    "machinegun",
    "shotgun",
    "grenade_launcher",
    "rocket_launcher",
    "lightning_gun",
    "railgun",
    "plasma_gun",
    "bfg10k",
    "grappling_hook",
];

const Q3_TA_EXTRA_WEAPONS: [&str; 3] = ["nailgun", "prox_launcher", "chaingun"];

impl TitlePreset {
    /// 1. Quake (1996, Classic `id1`).
    pub fn id1() -> Self {
        Self {
            id: "id1",
            display_name: "Quake (Classic id1)",
            hybrid_composed: false,
            movement: MoveProfile::netquake(),
            grenade_ballistics: BallisticProfile::grenade_bounce_1_5(),
            missile_ballistics: BallisticProfile::missile(),
            pusher: PusherProfile::default(),
            perception: PerceptionSpec::q1_standard(false),
            rules: TitleRuleset {
                rerelease_features: false,
                xatrix_rules: false,
                jorg_health: 3000,
                berserk_jump_slam: false,
                brain_ranged_lasers: false,
                nightmare_hp_cap: None,
                nightmare_turret_fire: true,
                shambler_nightmare_extra_bolt: true,
                vore_nightmare_fast_pod: true,
                fish_double_monster_count: true,
                fish_gib_health: None,
                monster_kills_grant_frag: false,
                killtarget_skips_target: true,
                teamplay1_blocks_self_damage: true,
                explobox_delay_secs: 0.0,
                fast_weapon_switch: false,
                same_tick_surprise_bonus: false,
                power_armor_energy_penalty: false,
                power_armor_min_cell_floor: false,
                sp_machinegun_recoil_climb: false,
                classic_rogue_weapon_balance: false,
                n64_instant_items: false,
                quad_damage_factor: 4.0,
                grapple_enabled: false,
                runes_enabled: false,
                supported_lightstyles: 12,
                qc_max_builtin: Some(78),
                explobox_health: 20,
                explobox_damage: 160.0,
                func_explosive_default_dmg: 0.0,
                teleport_exit_speed: 300.0,
                corpse_gib_health: -40,
                corpse_gib_inclusive: false,
                body_queue_size: 4,
            },
            weapon_roster: Q1_ID1_WEAPONS.to_vec(),
            default_modes: vec!["campaign"],
        }
    }

    /// 2. QuakeWorld (Classic `qw`).
    pub fn qw() -> Self {
        let mut p = Self::id1();
        p.id = "qw";
        p.display_name = "QuakeWorld";
        p.movement = MoveProfile::quakeworld();
        p.default_modes = vec!["deathmatch_ffa"];
        p
    }

    /// 3. Quake Mission Pack 1: Scourge of Armagon (`hipnotic`).
    pub fn hipnotic() -> Self {
        let mut p = Self::id1();
        p.id = "hipnotic";
        p.display_name = "Scourge of Armagon (Hipnotic)";
        p.rules.fish_double_monster_count = false;
        p.rules.fish_gib_health = Some(-20);
        p.rules.killtarget_skips_target = false;
        p.weapon_roster
            .extend(["proximity_gun", "laser_cannon", "mjolnir"]);
        p
    }

    /// 4. Quake Mission Pack 2: Dissolution of Eternity (`rogue`).
    pub fn rogue() -> Self {
        let mut p = Self::id1();
        p.id = "rogue";
        p.display_name = "Dissolution of Eternity (Rogue)";
        p.rules.killtarget_skips_target = false;
        p.weapon_roster.extend([
            "lava_nailgun",
            "lava_super_nailgun",
            "multi_grenade",
            "multi_rocket",
            "plasma_gun",
        ]);
        p
    }

    /// 5. Dimension of the Past (`dopa`): strictly pure 8-weapon `id1` arsenal!
    pub fn dopa() -> Self {
        let mut p = Self::id1();
        p.id = "dopa";
        p.display_name = "Dimension of the Past (DOPA)";
        p
    }

    /// Quake KEX Rerelease (`q1_rerelease`, 8 `id1` weapons + Rerelease QuakeC rules).
    pub fn q1_rerelease() -> Self {
        let mut p = Self::id1();
        p.id = "q1_rerelease";
        p.display_name = "Quake Rerelease (id1)";
        p.rules.rerelease_features = true;
        p.rules.nightmare_hp_cap = Some(50);
        p.rules.qc_max_builtin = Some(92);
        p.rules.explobox_delay_secs = 0.3;
        p.rules.monster_kills_grant_frag = true;
        p.rules.nightmare_turret_fire = false;
        p.rules.shambler_nightmare_extra_bolt = false;
        p.rules.vore_nightmare_fast_pod = false;
        p.rules.fish_double_monster_count = false;
        p.rules.killtarget_skips_target = false;
        p.rules.teamplay1_blocks_self_damage = false;
        p
    }

    /// Scourge of Armagon Rerelease (`hipnotic_rerelease`, 11 weapons + `quakec_hipnotic` rules).
    pub fn hipnotic_rerelease() -> Self {
        let mut p = Self::q1_rerelease();
        p.id = "hipnotic_rerelease";
        p.display_name = "Scourge of Armagon (Rerelease)";
        p.rules.fish_gib_health = Some(-20);
        p.rules.explobox_delay_secs = 0.0;
        p.weapon_roster
            .extend(["proximity_gun", "laser_cannon", "mjolnir"]);
        p
    }

    /// Dissolution of Eternity Rerelease (`rogue_rerelease`, 13 weapons + `quakec_rogue` rules).
    pub fn rogue_rerelease() -> Self {
        let mut p = Self::q1_rerelease();
        p.id = "rogue_rerelease";
        p.display_name = "Dissolution of Eternity (Rerelease)";
        p.rules.explobox_delay_secs = 0.0;
        p.weapon_roster.extend([
            "lava_nailgun",
            "lava_super_nailgun",
            "multi_grenade",
            "multi_rocket",
            "plasma_gun",
        ]);
        p
    }

    /// Dimension of the Past Rerelease (`dopa_rerelease`, 8 `id1` weapons + `q1_rerelease` rules).
    pub fn dopa_rerelease() -> Self {
        let mut p = Self::q1_rerelease();
        p.id = "dopa_rerelease";
        p.display_name = "Dimension of the Past (Rerelease)";
        p
    }

    /// Quake 64 Classic (`q1_quake64_classic`, Classic `id1` rules).
    pub fn q1_quake64_classic() -> Self {
        let mut p = Self::id1();
        p.id = "q1_quake64_classic";
        p.display_name = "Quake 64 (Classic)";
        p
    }

    /// Quake 64 Rerelease (`q1_quake64_rerelease`, `q1_rerelease` rules).
    pub fn q1_quake64_rerelease() -> Self {
        let mut p = Self::q1_rerelease();
        p.id = "q1_quake64_rerelease";
        p.display_name = "Quake 64 (Rerelease)";
        p
    }

    /// 6. Dimension of the Machine (`mg1`): pure 8-weapon `id1` + Q1 Rerelease features & 6-rune hub.
    pub fn mg1() -> Self {
        let mut p = Self::q1_rerelease();
        p.id = "mg1";
        p.display_name = "Dimension of the Machine (MG1)";
        p
    }

    /// 7. Quake Rerelease Horde / MG3 (`mg3`): `id1` + `laser_cannon` + `mjolnir` (NO `proximity_gun`!).
    pub fn mg3() -> Self {
        let mut p = Self::mg1();
        p.id = "mg3";
        p.display_name = "Quake Rerelease Horde (MG3)";
        p.weapon_roster.extend(["laser_cannon", "mjolnir"]);
        p.default_modes = vec!["campaign", "horde"];
        p
    }

    /// 8. Quake 1 Threewave CTF (`q1_ctf`).
    pub fn q1_ctf() -> Self {
        let mut p = Self::qw();
        p.id = "q1_ctf";
        p.display_name = "Quake 1 Threewave CTF";
        p.rules.grapple_enabled = true;
        p.rules.runes_enabled = true;
        p.weapon_roster.push("grapple");
        p.default_modes = vec!["threewave_ctf"];
        p
    }

    /// Quake 1 Threewave CTF Rerelease (`q1_ctf_rerelease`).
    pub fn q1_ctf_rerelease() -> Self {
        let mut p = Self::q1_rerelease();
        p.id = "q1_ctf_rerelease";
        p.display_name = "Quake 1 Threewave CTF (Rerelease)";
        p.movement = MoveProfile::quakeworld();
        p.rules.grapple_enabled = true;
        p.rules.runes_enabled = true;
        p.weapon_roster.push("grapple");
        p.default_modes = vec!["threewave_ctf"];
        p
    }

    /// 9. Quake II (1997, Classic `baseq2`).
    pub fn baseq2() -> Self {
        Self {
            id: "baseq2",
            display_name: "Quake II (Classic baseq2)",
            hybrid_composed: false,
            movement: MoveProfile::q2_classic(),
            grenade_ballistics: BallisticProfile::grenade_bounce_1_5(),
            missile_ballistics: BallisticProfile::missile(),
            pusher: PusherProfile::default(),
            perception: PerceptionSpec::q2_standard(25.0),
            rules: TitleRuleset {
                rerelease_features: false,
                xatrix_rules: false,
                jorg_health: 3000,
                berserk_jump_slam: false,
                brain_ranged_lasers: false,
                nightmare_hp_cap: None,
                nightmare_turret_fire: false,
                shambler_nightmare_extra_bolt: false,
                vore_nightmare_fast_pod: false,
                fish_double_monster_count: false,
                fish_gib_health: None,
                monster_kills_grant_frag: false,
                killtarget_skips_target: false,
                teamplay1_blocks_self_damage: false,
                explobox_delay_secs: 0.2,
                fast_weapon_switch: false,
                same_tick_surprise_bonus: false,
                power_armor_energy_penalty: true,
                power_armor_min_cell_floor: false,
                sp_machinegun_recoil_climb: true,
                classic_rogue_weapon_balance: false,
                n64_instant_items: false,
                quad_damage_factor: 4.0,
                grapple_enabled: false,
                runes_enabled: false,
                supported_lightstyles: 12, // Classic `0..11` only!
                qc_max_builtin: None,
                explobox_health: 10,
                explobox_damage: 150.0,
                func_explosive_default_dmg: 0.0,
                teleport_exit_speed: 0.0,
                corpse_gib_health: -40,
                corpse_gib_inclusive: false,
                body_queue_size: 8,
            },
            weapon_roster: Q2_BASE_WEAPONS.to_vec(),
            default_modes: vec!["campaign"],
        }
    }

    /// 10. Quake II: The Reckoning (Classic `xatrix`).
    pub fn xatrix() -> Self {
        let mut p = Self::baseq2();
        p.id = "xatrix";
        p.display_name = "Quake II: The Reckoning (Xatrix)";
        p.rules.xatrix_rules = true;
        p.rules.brain_ranged_lasers = true;
        p.weapon_roster.extend(Q2_XATRIX_EXTRA_WEAPONS);
        p
    }

    /// 11. Quake II: Ground Zero (Classic `q2_rogue`): `baseq2` + Rogue ONLY (ZERO Xatrix weapon bleed!).
    pub fn q2_rogue() -> Self {
        let mut p = Self::baseq2();
        p.id = "q2_rogue";
        p.display_name = "Quake II: Ground Zero (Rogue)";
        p.rules.classic_rogue_weapon_balance = true;
        p.weapon_roster.extend(Q2_ROGUE_EXTRA_WEAPONS);
        p
    }

    /// 12. Quake II Rerelease: Call of the Machine (`mg2`).
    pub fn mg2() -> Self {
        let mut p = Self::q2_rerelease();
        p.id = "mg2";
        p.display_name = "Call of the Machine (MG2)";
        p
    }

    /// 13. Quake II 64 (`q64`): N64 physics (no crouch) + `instantitems` on Rerelease rules.
    pub fn q64() -> Self {
        let mut p = Self::q2_rerelease();
        p.id = "q64";
        p.display_name = "Quake II 64 (Q64)";
        p.movement = MoveProfile::q2_n64();
        p.rules.n64_instant_items = true;
        p
    }

    /// Quake II 64 Classic (`q64_classic`): Classic `baseq2` rules (`rerelease_features: false`) + N64 movement & `instantitems`.
    pub fn q64_classic() -> Self {
        let mut p = Self::baseq2();
        p.id = "q64_classic";
        p.display_name = "Quake II 64 (Classic)";
        p.movement = MoveProfile::q2_n64();
        p.rules.n64_instant_items = true;
        p
    }

    /// 14. Quake II KEX Rerelease (`q2_rerelease`): all 19 weapons, `8000` Jorg, Berserk jump-slam, Brain lasers.
    pub fn q2_rerelease() -> Self {
        let mut weapons = Q2_BASE_WEAPONS.to_vec();
        weapons.extend(Q2_XATRIX_EXTRA_WEAPONS);
        weapons.extend(Q2_ROGUE_EXTRA_WEAPONS);
        Self {
            id: "q2_rerelease",
            display_name: "Quake II KEX Rerelease",
            hybrid_composed: false,
            movement: MoveProfile::q2_rerelease(),
            grenade_ballistics: BallisticProfile::grenade_bounce_1_5(),
            missile_ballistics: BallisticProfile::missile(),
            pusher: PusherProfile::default(),
            perception: PerceptionSpec::q2_rerelease(),
            rules: TitleRuleset {
                rerelease_features: true,
                xatrix_rules: true,
                jorg_health: 8000,
                berserk_jump_slam: true,
                brain_ranged_lasers: true,
                nightmare_hp_cap: None,
                nightmare_turret_fire: false,
                shambler_nightmare_extra_bolt: false,
                vore_nightmare_fast_pod: false,
                fish_double_monster_count: false,
                fish_gib_health: None,
                monster_kills_grant_frag: false,
                killtarget_skips_target: false,
                teamplay1_blocks_self_damage: false,
                explobox_delay_secs: 0.75,
                fast_weapon_switch: true,
                same_tick_surprise_bonus: true,
                power_armor_energy_penalty: true,
                power_armor_min_cell_floor: true,
                sp_machinegun_recoil_climb: false,
                classic_rogue_weapon_balance: false,
                n64_instant_items: false,
                quad_damage_factor: 4.0,
                grapple_enabled: false,
                runes_enabled: false,
                supported_lightstyles: 15, // Rerelease `0..14`
                qc_max_builtin: None,
                explobox_health: 10,
                explobox_damage: 150.0,
                func_explosive_default_dmg: 0.0,
                teleport_exit_speed: 0.0,
                corpse_gib_health: -40,
                corpse_gib_inclusive: false,
                body_queue_size: 8,
            },
            weapon_roster: weapons,
            default_modes: vec!["campaign"],
        }
    }

    /// 15. Quake II Threewave CTF (`q2_ctf`).
    pub fn q2_ctf() -> Self {
        let mut p = Self::baseq2();
        p.id = "q2_ctf";
        p.display_name = "Quake II Threewave CTF";
        p.rules.grapple_enabled = true;
        p.rules.runes_enabled = true;
        p.weapon_roster.push("grapple");
        p.default_modes = vec!["threewave_ctf"];
        p
    }

    /// Quake II Threewave CTF Rerelease (`q2_ctf_rerelease`).
    pub fn q2_ctf_rerelease() -> Self {
        let mut p = Self::q2_rerelease();
        p.id = "q2_ctf_rerelease";
        p.display_name = "Quake II Threewave CTF (Rerelease)";
        p.rules.grapple_enabled = true;
        p.rules.runes_enabled = true;
        p.weapon_roster.push("grapple");
        p.default_modes = vec!["threewave_ctf"];
        p
    }

    /// 16. Loki's Minions CTF 6.0 (`lmctf60`).
    pub fn lmctf60() -> Self {
        let mut p = Self::q2_ctf();
        p.id = "lmctf60";
        p.display_name = "Loki's Minions CTF 6.0";
        p.default_modes = vec!["lmctf"];
        p
    }

    /// Loki's Minions CTF Rerelease (`lmctf_rerelease`).
    pub fn lmctf_rerelease() -> Self {
        let mut p = Self::q2_ctf_rerelease();
        p.id = "lmctf_rerelease";
        p.display_name = "Loki's Minions CTF (Rerelease)";
        p.default_modes = vec!["lmctf"];
        p
    }

    /// 17. Quake III Arena (Classic `baseq3`).
    pub fn baseq3() -> Self {
        Self {
            id: "baseq3",
            display_name: "Quake III Arena (baseq3)",
            hybrid_composed: false,
            movement: MoveProfile::q3_arena(),
            grenade_ballistics: BallisticProfile::grenade_bounce_half(),
            missile_ballistics: BallisticProfile::missile(),
            pusher: PusherProfile::default(),
            perception: PerceptionSpec::arena_bot(),
            rules: TitleRuleset {
                rerelease_features: false,
                xatrix_rules: false,
                jorg_health: 3000,
                berserk_jump_slam: false,
                brain_ranged_lasers: false,
                nightmare_hp_cap: None,
                nightmare_turret_fire: false,
                shambler_nightmare_extra_bolt: false,
                vore_nightmare_fast_pod: false,
                fish_double_monster_count: false,
                fish_gib_health: None,
                monster_kills_grant_frag: false,
                killtarget_skips_target: false,
                teamplay1_blocks_self_damage: false,
                explobox_delay_secs: 0.0,
                fast_weapon_switch: false,
                same_tick_surprise_bonus: false,
                power_armor_energy_penalty: false,
                power_armor_min_cell_floor: false,
                sp_machinegun_recoil_climb: false,
                classic_rogue_weapon_balance: false,
                n64_instant_items: false,
                quad_damage_factor: 3.0,
                grapple_enabled: true,
                runes_enabled: false,
                supported_lightstyles: 12,
                qc_max_builtin: None,
                explobox_health: 10,
                explobox_damage: 150.0,
                func_explosive_default_dmg: 0.0,
                teleport_exit_speed: 400.0,
                corpse_gib_health: Q3_GIB_HEALTH,
                corpse_gib_inclusive: true,
                body_queue_size: BODY_QUEUE_SIZE,
            },
            weapon_roster: Q3_BASE_WEAPONS.to_vec(),
            default_modes: vec!["deathmatch_ffa"],
        }
    }

    /// 18. Quake III: Team Arena (`missionpack`).
    pub fn missionpack() -> Self {
        let mut p = Self::baseq3();
        p.id = "missionpack";
        p.display_name = "Quake III: Team Arena (missionpack)";
        p.rules.runes_enabled = true;
        p.weapon_roster.extend(Q3_TA_EXTRA_WEAPONS);
        p.default_modes = vec!["one_flag_ctf", "obelisk", "harvester"];
        p
    }

    /// Returns all 18 audited 1:1 title/expansion/rerelease presets.
    pub fn all_18() -> [Self; 18] {
        [
            Self::id1(),
            Self::qw(),
            Self::hipnotic(),
            Self::rogue(),
            Self::dopa(),
            Self::mg1(),
            Self::mg3(),
            Self::q1_ctf(),
            Self::baseq2(),
            Self::xatrix(),
            Self::q2_rogue(),
            Self::mg2(),
            Self::q64(),
            Self::q2_rerelease(),
            Self::q2_ctf(),
            Self::lmctf60(),
            Self::baseq3(),
            Self::missionpack(),
        ]
    }

    /// Resolves any preset ID (all 18 canonical IDs + dedicated Rerelease/Classic N64 IDs).
    pub fn by_id(id: &str) -> Option<Self> {
        match id {
            "q1_rerelease" => Some(Self::q1_rerelease()),
            "hipnotic_rerelease" => Some(Self::hipnotic_rerelease()),
            "rogue_rerelease" => Some(Self::rogue_rerelease()),
            "dopa_rerelease" => Some(Self::dopa_rerelease()),
            "q1_quake64_classic" => Some(Self::q1_quake64_classic()),
            "q1_quake64_rerelease" => Some(Self::q1_quake64_rerelease()),
            "q1_ctf_rerelease" => Some(Self::q1_ctf_rerelease()),
            "q64_classic" => Some(Self::q64_classic()),
            "q2_ctf_rerelease" => Some(Self::q2_ctf_rerelease()),
            "lmctf_rerelease" => Some(Self::lmctf_rerelease()),
            _ => Self::all_18().into_iter().find(|p| p.id == id),
        }
    }

    /// Cleanly resolves any catalog `product_id` (plus short IDs via [`Self::by_id`]) and optional
    /// match `mode`, enforcing strict Classic-vs-Rerelease isolation across every edition.
    pub fn for_product(product_id: &str, mode: &str) -> Option<Self> {
        let p = product_id.trim().to_ascii_lowercase();
        let m = mode.trim().to_ascii_lowercase();

        let mut preset = match p.as_str() {
            "q1-classic-id1" => Self::id1(),
            "q1-rerelease-id1" => Self::q1_rerelease(),
            "q1-classic-hipnotic" => Self::hipnotic(),
            "q1-rerelease-hipnotic" => Self::hipnotic_rerelease(),
            "q1-classic-rogue" => Self::rogue(),
            "q1-rerelease-rogue" => Self::rogue_rerelease(),
            "q1-classic-dopa" => Self::dopa(),
            "q1-rerelease-dopa" => Self::dopa_rerelease(),
            "q1-classic-mg1" => {
                let mut pr = Self::id1();
                pr.display_name = "Dimension of the Machine (Classic)";
                pr
            }
            "q1-rerelease-mg1" => Self::mg1(),
            "q1-classic-mg3" => {
                let mut pr = Self::id1();
                pr.display_name = "Dawn of the Machine (Classic)";
                pr.weapon_roster.extend(["laser_cannon", "mjolnir"]);
                pr.default_modes = vec!["campaign", "horde"];
                pr
            }
            "q1-rerelease-mg3" => Self::mg3(),
            "q1-classic-quake64" => Self::q1_quake64_classic(),
            "q1-rerelease-quake64" => Self::q1_quake64_rerelease(),
            "q1-classic-ctf" => Self::q1_ctf(),
            "q1-rerelease-ctf" => Self::q1_ctf_rerelease(),
            "q1-quakeworld" => Self::qw(),
            "q1-quakeworld-hipnotic" => {
                let mut pr = Self::hipnotic();
                pr.movement = MoveProfile::quakeworld();
                pr
            }
            "q1-quakeworld-rogue" => {
                let mut pr = Self::rogue();
                pr.movement = MoveProfile::quakeworld();
                pr
            }
            "q1-quakeworld-dopa" => {
                let mut pr = Self::dopa();
                pr.movement = MoveProfile::quakeworld();
                pr
            }
            "q1-quakeworld-mg1" => {
                let mut pr = Self::id1();
                pr.movement = MoveProfile::quakeworld();
                pr
            }
            "q1-quakeworld-mg3" => {
                let mut pr = Self::id1();
                pr.movement = MoveProfile::quakeworld();
                pr.weapon_roster.extend(["laser_cannon", "mjolnir"]);
                pr.default_modes = vec!["campaign", "horde"];
                pr
            }
            "q1-quakeworld-quake64" => {
                let mut pr = Self::q1_quake64_classic();
                pr.movement = MoveProfile::quakeworld();
                pr
            }
            "q2-classic-baseq2" => Self::baseq2(),
            "q2-rerelease-baseq2" => Self::q2_rerelease(),
            "q2-classic-xatrix" => Self::xatrix(),
            "q2-rerelease-xatrix" => Self::q2_rerelease(),
            "q2-classic-rogue" => Self::q2_rogue(),
            "q2-rerelease-rogue" => Self::q2_rerelease(),
            "q2-classic-mg2" => {
                let mut pr = Self::baseq2();
                pr.display_name = "Call of the Machine (Classic)";
                pr.weapon_roster.extend(Q2_XATRIX_EXTRA_WEAPONS);
                pr.weapon_roster.extend(Q2_ROGUE_EXTRA_WEAPONS);
                pr
            }
            "q2-rerelease-mg2" => Self::mg2(),
            "q2-classic-n64" => Self::q64_classic(),
            "q2-rerelease-n64" => Self::q64(),
            "q2-classic-ctf" => Self::q2_ctf(),
            "q2-rerelease-ctf" => Self::q2_ctf_rerelease(),
            "q2-classic-lmctf" => Self::lmctf60(),
            "q2-rerelease-lmctf" => Self::lmctf_rerelease(),
            "q3-baseq3" | "q3-demota" => Self::baseq3(),
            "q3-missionpack" => Self::missionpack(),
            other if other.starts_with("q1-quakeworld") => Self::qw(),
            other => Self::by_id(other)?,
        };

        if m == "ctf" || m == "threewave_ctf" {
            preset.rules.grapple_enabled = true;
            preset.rules.runes_enabled = true;
            if !preset.weapon_roster.contains(&"grapple")
                && !preset.weapon_roster.contains(&"grappling_hook")
            {
                preset.weapon_roster.push("grapple");
            }
        } else if m == "lmctf" {
            preset.rules.grapple_enabled = true;
            preset.rules.runes_enabled = true;
            if !preset.weapon_roster.contains(&"grapple")
                && !preset.weapon_roster.contains(&"grappling_hook")
            {
                preset.weapon_roster.push("grapple");
            }
            if !preset.default_modes.contains(&"lmctf") {
                preset.default_modes.push("lmctf");
            }
        } else if m == "horde" && !preset.default_modes.contains(&"horde") {
            preset.default_modes.push("horde");
        }

        Some(preset)
    }

    /// Composes a base preset with an overlay preset into a unified hybrid world configuration.
    /// Weapons and modes are unioned without duplicates; enabled capability flags compose cleanly.
    pub fn merge_overlay(&self, overlay: &TitlePreset) -> TitlePreset {
        let mut merged = self.clone();
        merged.hybrid_composed = true;
        for &w in &overlay.weapon_roster {
            if !merged.weapon_roster.contains(&w) {
                merged.weapon_roster.push(w);
            }
        }
        for &m in &overlay.default_modes {
            if !merged.default_modes.contains(&m) {
                merged.default_modes.push(m);
            }
        }
        merged.rules.rerelease_features |= overlay.rules.rerelease_features;
        merged.rules.xatrix_rules |= overlay.rules.xatrix_rules;
        merged.rules.berserk_jump_slam |= overlay.rules.berserk_jump_slam;
        merged.rules.brain_ranged_lasers |= overlay.rules.brain_ranged_lasers;
        merged.rules.grapple_enabled |= overlay.rules.grapple_enabled;
        merged.rules.runes_enabled |= overlay.rules.runes_enabled;
        merged.rules.monster_kills_grant_frag |= overlay.rules.monster_kills_grant_frag;
        merged.rules.fast_weapon_switch |= overlay.rules.fast_weapon_switch;
        merged.rules.same_tick_surprise_bonus |= overlay.rules.same_tick_surprise_bonus;
        merged.rules.power_armor_energy_penalty |= overlay.rules.power_armor_energy_penalty;
        merged.rules.power_armor_min_cell_floor |= overlay.rules.power_armor_min_cell_floor;
        merged.rules.fish_gib_health = merged
            .rules
            .fish_gib_health
            .or(overlay.rules.fish_gib_health);
        merged.rules.explobox_delay_secs = merged
            .rules
            .explobox_delay_secs
            .max(overlay.rules.explobox_delay_secs);
        if overlay.rules.rerelease_features {
            merged.rules.nightmare_hp_cap = merged
                .rules
                .nightmare_hp_cap
                .or(overlay.rules.nightmare_hp_cap);
            merged.rules.qc_max_builtin =
                match (merged.rules.qc_max_builtin, overlay.rules.qc_max_builtin) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
            merged.rules.nightmare_turret_fire = false;
            merged.rules.shambler_nightmare_extra_bolt = false;
            merged.rules.vore_nightmare_fast_pod = false;
            merged.rules.fish_double_monster_count = false;
            merged.rules.killtarget_skips_target = false;
            merged.rules.teamplay1_blocks_self_damage = false;
        }
        merged.rules.supported_lightstyles = merged
            .rules
            .supported_lightstyles
            .max(overlay.rules.supported_lightstyles);
        merged.rules.body_queue_size = merged
            .rules
            .body_queue_size
            .max(overlay.rules.body_queue_size);
        merged
    }
}
