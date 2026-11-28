// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon fire parameters. Port of the pure parameter math in
//! `src/content/q2/foundation/weapons/player.ts` fire implementations
//! (blaster through BFG). Host damage/emit wiring stays out.

/// Blaster: damage by edition/mode, base speed, classic frame advance.
pub fn blaster_damage(rerelease: bool, deathmatch: bool) -> i32 {
    if rerelease || deathmatch {
        15
    } else {
        10
    }
}
pub const BLASTER_SPEED: f64 = 1000.0;
pub const BLASTER_RERELEASE_SPEED: f64 = 1500.0;
/// Hyperblaster damage by mode.
pub fn hyperblaster_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        15
    } else {
        20
    }
}
/// Hyperblaster spin offset at a firing frame (`p_weapon.c`: Classic X/Z plane, Y=0).
pub fn hyperblaster_offset(frame: i32) -> [f64; 3] {
    let rotation = ((frame - 5) as f64 * 2.0 * std::f64::consts::PI) / 6.0;
    [-4.0 * rotation.sin(), 0.0, 4.0 * rotation.cos()]
}
/// Rerelease Hyperblaster spin offset (`rerelease/p_weapon.cpp:1415-1417`: X/Y plane, Z=0).
pub fn hyperblaster_rerelease_offset(frame: i32) -> [f64; 3] {
    let rotation = ((frame - 5) as f64 * 2.0 * std::f64::consts::PI) / 6.0;
    [-4.0 * rotation.sin(), 4.0 * rotation.cos(), 0.0]
}
/// Edition-aware Hyperblaster barrel offset (`rerelease` selects `[-4*sin, 4*cos, 0]`, Classic `[-4*sin, 0, 4*cos]`).
pub fn hyperblaster_offset_for_edition(frame: i32, rerelease: bool) -> [f64; 3] {
    if rerelease {
        hyperblaster_rerelease_offset(frame)
    } else {
        hyperblaster_offset(frame)
    }
}
/// Hyperblaster effects bit (`p_weapon.c`: `EF_HYPERBLASTER` on frames 6 and 9).
pub fn hyperblaster_effects(frame: i32) -> i32 {
    if frame == 6 || frame == 9 {
        64
    } else {
        0
    }
}
/// Chaingun shots per firing frame by phase (9/5/remaining).
pub fn chaingun_shots(frame: i32, continues: bool) -> i32 {
    if frame <= 9 {
        1
    } else if frame <= 14 {
        if continues {
            2
        } else {
            1
        }
    } else {
        3
    }
}
/// Chaingun bullet damage by mode.
pub fn chaingun_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        6
    } else {
        8
    }
}
/// Shotgun parameters: `(pellets, damage, knockback, hspread)`
/// (`DEFAULT_SHOTGUN_COUNT = 12` for Shotgun; `DEFAULT_SSHOTGUN_COUNT = 20`
/// total across both barrels for Super Shotgun, per Q2 `g_local.h`/`p_weapon.c`).
pub fn shotgun_params(super_shotgun: bool) -> (i32, i32, i32, i32) {
    if super_shotgun {
        (20, 6, 12, 1000)
    } else {
        (12, 4, 8, 500)
    }
}
/// Yaw offsets (degrees) for the two Super Shotgun barrels (`10` pellets each).
pub const SUPER_SHOTGUN_YAWS: [f64; 2] = [-5.0, 5.0];
/// Railgun damage by edition/mode: (damage, knockback).
pub fn railgun_damage(rerelease: bool, deathmatch: bool) -> (i32, i32) {
    if deathmatch {
        (100, 200)
    } else if rerelease {
        (125, 225)
    } else {
        (150, 250)
    }
}
/// Rocket damage: 100 + [0, 20).
pub fn rocket_damage(random: f64) -> i32 {
    100 + (random * 20.0).floor() as i32
}
/// BFG: minimum 50 cells, damage by mode.
pub const BFG_MIN_AMMO: i32 = 50;
pub fn bfg_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        200
    } else {
        500
    }
}
/// BFG kick pitch kick z jitter amplitude.
pub const BFG_KICK_JITTER: f64 = 8.0;
/// Grenade launcher: damage 120, speed 600, fuse 2.5, radius 160.
pub const GRENADE_LAUNCHER: (i32, f64, f64, i32) = (120, 600.0, 2.5, 160);
/// Rerelease grenade spread: right +-10, up 200 +-10.
pub fn grenade_spread(rx: f64, ry: f64) -> (f64, f64) {
    (
        (-0.9999999403953552 + rx * 1.9999999403953552) * 10.0,
        200.0 + (-0.9999999403953552 + ry * 1.9999999403953552) * 10.0,
    )
}
/// Machinegun/chaingun bullet falloff: damage 8/knockback 2, range 300/500.
pub const BULLET_NEAR: f64 = 300.0;
pub const BULLET_FAR: f64 = 500.0;
/// Blaster offset base (shared by hyperblaster).
pub const BLASTER_OFFSET: [f64; 3] = [24.0, 8.0, -8.0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q2_shotgun_params_match_12_sg_and_20_ssg_pellets() {
        assert_eq!(shotgun_params(false), (12, 4, 8, 500));
        assert_eq!(shotgun_params(true), (20, 6, 12, 1000));

        let sg = crate::q2_weapons::weapon_fire("shotgun", false, false, 0.0, 8, false)
            .expect("shotgun fire");
        assert_eq!(sg.pellets, 12);
        assert_eq!(sg.damage, 4);
        assert_eq!(sg.knockback, 8);
        assert_eq!(sg.direction_spread, [500.0, 500.0]);

        let ssg = crate::q2_weapons::weapon_fire("supershotgun", false, false, 0.0, 7, false)
            .expect("supershotgun fire");
        assert_eq!(ssg.pellets * SUPER_SHOTGUN_YAWS.len() as i32, 20);
        assert_eq!(ssg.damage, 6);
        assert_eq!(ssg.knockback, 12);
        assert_eq!(ssg.direction_spread, [1000.0, 500.0]);
    }

    #[test]
    fn classic_vs_rerelease_q1_and_q2_audit_fixes() {
        // 1. Q2 Hyperblaster offset: Classic X/Z vs Rerelease X/Y
        let classic_hb = hyperblaster_offset_for_edition(5, false);
        let rr_hb = hyperblaster_offset_for_edition(5, true);
        assert!((classic_hb[1]).abs() < 1e-9 && (classic_hb[2] - 4.0).abs() < 1e-9);
        assert!((rr_hb[1] - 4.0).abs() < 1e-9 && (rr_hb[2]).abs() < 1e-9);

        // 2. Q2 View Bob: Rerelease `bob_roll` (0.002) and grounded-only 6x crouch bob
        assert!(
            (crate::q2_rerelease_view::kick_roll(0.5, 100.0, 0.002, true, false) - 0.1).abs()
                < 1e-9
        );
        assert!(
            (crate::q2_rerelease_view::kick_roll(0.5, 100.0, 0.002, true, true) - 0.6).abs() < 1e-9
        );

        // 3. Q2 IF_NO_HASTE on Trap, Tesla, and Grapple
        let trap = crate::q2_missionpack_weapons::XATRIX_WEAPONS
            .iter()
            .find(|w| w.name == "trap")
            .unwrap();
        let tesla = crate::q2_missionpack_weapons::ROGUE_WEAPONS
            .iter()
            .find(|w| w.name == "tesla")
            .unwrap();
        assert!(trap.no_haste);
        assert!(tesla.no_haste);
        let ctf_grapple = std::hint::black_box(&crate::q2_grapple::Q2_CTF_GRAPPLE);
        let rr_ctf_grapple = std::hint::black_box(&crate::q2_grapple::Q2_RERELEASE_CTF_GRAPPLE);
        assert!(ctf_grapple.no_haste);
        assert!(rr_ctf_grapple.no_haste);

        // 4. Q2 Armor Shard & lower-tier salvage preserve worn item ID and energy protection
        let shard_on_body = crate::q2_base_items::armor_pickup(
            true,
            2,
            150,
            0.8,
            "q2:item_armor_body",
            0,
            0,
            0.0,
            0.0,
            "q2:item_armor_shard",
        )
        .unwrap();
        assert_eq!(shard_on_body.item, "q2:item_armor_body");
        assert_eq!(shard_on_body.points, 152);
        assert!((shard_on_body.energy - 0.6).abs() < 1e-9);

        let jacket_salvage_on_combat = crate::q2_base_items::armor_pickup(
            false,
            2,
            60,
            0.6,
            "q2:item_armor_combat",
            25,
            50,
            0.3,
            0.0,
            "q2:item_armor_jacket",
        )
        .unwrap();
        assert_eq!(jacket_salvage_on_combat.item, "q2:item_armor_combat");
        assert_eq!(jacket_salvage_on_combat.points, 72);
        assert!((jacket_salvage_on_combat.energy - 0.3).abs() < 1e-9);

        // 5. Q2 N64 `key_explosive_charges`, `item_legacy_head`, and Rerelease `Pickup_LegacyHead`
        assert_eq!(
            crate::q2_base_items::q2_item_pickup_name("key_explosive_charges"),
            Some("Explosive Charges")
        );
        let rr_items =
            crate::q2_base_items::Q2ItemModule::new(crate::q2_base_items::ItemEdition::Rerelease);
        assert!(rr_items.definition("item_legacy_head").is_some());
        assert!(rr_items.definition("key_explosive_charges").is_some());

        // 6. Q2 N64 lightstyles 12..14, switchable light `style_on`/`style_off`, triggers & misc_model
        assert_eq!(crate::q2_targets::world_lightstyles(false).len(), 12);
        assert_eq!(crate::q2_targets::world_lightstyles(true).len(), 15);
        let (on, off, init) =
            crate::q2_targets::switchable_light_patterns(1, Some("12"), None, true);
        assert_eq!(on, "zzazazzzzazzazazaaazazzza");
        assert_eq!(off, "a");
        assert_eq!(init, "a");
        assert!(crate::q2_targets::light_kept_rerelease(
            false, true, 2, false
        ));
        assert!(crate::q2_rerelease_triggers::trigger_spawn(
            "trigger_health_relay"
        ));
        assert!(crate::q2_rerelease_triggers::trigger_health_relay_fires(
            25.0, 100.0, 0.3
        ));
        assert!(!crate::q2_rerelease_triggers::trigger_health_relay_fires(
            50.0, 100.0, 0.3
        ));
        assert!(crate::q2_rerelease_entities::rerelease_entity_spawn(
            "misc_model",
            false
        ));

        // 7. Q2 Monster bounds, CHAINFIST_MEANS=40, chase_yaw 225, Classic vs Rerelease turret
        assert_eq!(crate::q2_rerelease_common::CHAINFIST_MEANS, 40);
        let cands = crate::q2_monster_ai::chase_yaw_candidates(0.0, [-20.0, -20.0], 0, false);
        assert_eq!(cands[0], 225);
        assert_eq!(
            crate::q2_rerelease_supertank::gladiator_definition().bounds_max[2],
            42.0
        );
        assert_eq!(
            crate::q2_rerelease_variant_defs::mutant_definition().bounds_min,
            [-18.0, -18.0, -24.0]
        );
        assert_eq!(
            crate::q2_rerelease_variant_defs::mutant_definition().bounds_max,
            [18.0, 18.0, 30.0]
        );
        assert_eq!(
            crate::q2_rerelease_gunner::gunner_definition().bounds_max[2],
            36.0
        );
        assert_eq!(
            crate::q2_rerelease_tank::tank_definition().bounds_max[2],
            64.0
        );
        let classic_turret = crate::q2_turrets::rogue_turret_definition_for_edition(false);
        let rr_turret = crate::q2_turrets::rogue_turret_definition_for_edition(true);
        assert_eq!(classic_turret.health, 240.0);
        assert_eq!(rr_turret.health, 50.0);
        assert_eq!(
            crate::q2_missionpack_support::turret_fire_params_for_edition(
                crate::q2_missionpack_support::TurretFireKind::Blaster,
                0.0,
                true,
                false
            )
            .damage,
            20.0
        );
    }
}
