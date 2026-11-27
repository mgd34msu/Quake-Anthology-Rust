// SPDX-License-Identifier: GPL-2.0-or-later
//! Pure-data 1:1 title, expansion, and rerelease preset bundles for all 18 audited
//! titles + hybrid composition (`TitlePreset::merge_overlay`).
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
        p.weapon_roster
            .extend(["proximity_gun", "laser_cannon", "mjolnir"]);
        p
    }

    /// 4. Quake Mission Pack 2: Dissolution of Eternity (`rogue`).
    pub fn rogue() -> Self {
        let mut p = Self::id1();
        p.id = "rogue";
        p.display_name = "Dissolution of Eternity (Rogue)";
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

    /// 6. Dimension of the Machine (`mg1`): pure 8-weapon `id1` + Q1 Rerelease features & 6-rune hub.
    pub fn mg1() -> Self {
        let mut p = Self::id1();
        p.id = "mg1";
        p.display_name = "Dimension of the Machine (MG1)";
        p.rules.rerelease_features = true;
        p.rules.nightmare_hp_cap = Some(50);
        p.rules.qc_max_builtin = Some(92);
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

    /// 13. Quake II 64 (`q64`): N64 physics (no crouch) + `instantitems`.
    pub fn q64() -> Self {
        let mut p = Self::q2_rerelease();
        p.id = "q64";
        p.display_name = "Quake II 64 (Q64)";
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
            perception: PerceptionSpec::q2_standard(25.0),
            rules: TitleRuleset {
                rerelease_features: true,
                xatrix_rules: true,
                jorg_health: 8000,
                berserk_jump_slam: true,
                brain_ranged_lasers: true,
                nightmare_hp_cap: None,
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

    /// 16. Loki's Minions CTF 6.0 (`lmctf60`).
    pub fn lmctf60() -> Self {
        let mut p = Self::q2_ctf();
        p.id = "lmctf60";
        p.display_name = "Loki's Minions CTF 6.0";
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

    /// Resolves any of the 18 preset IDs.
    pub fn by_id(id: &str) -> Option<Self> {
        Self::all_18().into_iter().find(|p| p.id == id)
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
