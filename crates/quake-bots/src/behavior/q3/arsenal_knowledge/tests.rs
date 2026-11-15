// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for arsenal-knowledge pure profiles.

use super::*;

fn knowledge(
    gravity: f64,
    speed: f64,
    damage_type: i32,
    projectile_count: i32,
    h_spread: f64,
    v_spread: f64,
    reload: f64,
    melee: bool,
    role: Option<i32>,
) -> BotWeaponKnowledge {
    BotWeaponKnowledge {
        info: WeaponInfoStub {
            damage: 0.0,
            gravity,
            damage_type,
            speed,
            projectile_count,
            horizontal_spread: h_spread,
            vertical_spread: v_spread,
            reload,
            weapon_inventory_index: 0,
            ammo_inventory_index: 0,
            ammo_amount: 1,
            valid: true,
            number: 1,
        },
        maximum_range: None,
        melee,
        personality_role: role,
        supply: None,
    }
}

#[test]
fn aggression_profiles_match_source() {
    assert_eq!(AGGRESSION_PROFILES.len(), 7);
    assert_eq!(AGGRESSION_PROFILES[0], (WP_BFG, 7, 100));
    assert_eq!(AGGRESSION_PROFILES[6], (WP_SHOTGUN, 10, 50));
}
#[test]
fn personality_role_matches_source() {
    assert_eq!(
        personality_role(&knowledge(0.0, 0.0, 0, 0, 0.0, 0.0, 0.0, true, None)),
        WP_GAUNTLET
    );
    assert_eq!(
        personality_role(&knowledge(1.0, 0.0, 0, 0, 0.0, 0.0, 0.0, false, None)),
        WP_GRENADE_LAUNCHER
    );
    assert_eq!(
        personality_role(&knowledge(
            0.0,
            1.0,
            DAMAGE_TYPE_RADIAL,
            0,
            0.0,
            0.0,
            0.0,
            false,
            None
        )),
        WP_ROCKET_LAUNCHER
    );
    assert_eq!(
        personality_role(&knowledge(0.0, 1.0, 0, 0, 0.0, 0.0, 0.0, false, None)),
        WP_PLASMAGUN
    );
    assert_eq!(
        personality_role(&knowledge(0.0, 0.0, 0, 6, 0.0, 0.0, 0.0, false, None)),
        WP_SHOTGUN
    );
    assert_eq!(
        personality_role(&knowledge(0.0, 0.0, 0, 1, 0.1, 0.0, 0.0, false, None)),
        WP_MACHINEGUN
    );
    assert_eq!(
        personality_role(&knowledge(0.0, 0.0, 0, 1, 0.0, 0.0, 0.1, false, None)),
        WP_LIGHTNING
    );
    assert_eq!(
        personality_role(&knowledge(0.0, 0.0, 0, 1, 0.0, 0.0, 1.0, false, None)),
        WP_RAILGUN
    );
    assert_eq!(
        personality_role(&knowledge(
            0.0,
            0.0,
            0,
            0,
            0.0,
            0.0,
            0.0,
            false,
            Some(WP_BFG)
        )),
        WP_BFG
    );
}

#[test]
fn tactics_match_source() {
    let t = weapon_tactics(None);
    assert!(!t.melee);
    assert_eq!(t.weakness, 0);
    assert!(!t.close_range_aim_penalty);
    assert!(!t.predict_occluded_splash);
    assert_eq!(t.aim_accuracy, None);

    let mg = knowledge(0.0, 0.0, 0, 1, 0.5, 0.0, 0.0, false, Some(WP_MACHINEGUN));
    let t2 = weapon_tactics(Some(&mg));
    assert_eq!(t2.weakness, 90);
    assert!(t2.close_range_aim_penalty);
    assert_eq!(
        t2.aim_accuracy,
        Some(BotCharacteristic::AIM_ACCURACY_MACHINEGUN as i32)
    );

    let rocket = knowledge(0.0, 1.0, DAMAGE_TYPE_RADIAL, 1, 0.0, 0.0, 0.0, false, None);
    let t3 = weapon_tactics(Some(&rocket));
    assert!(t3.predict_occluded_splash);
    assert_eq!(
        t3.aim_accuracy,
        Some(BotCharacteristic::AIM_ACCURACY_ROCKETLAUNCHER as i32)
    );
    assert_eq!(
        t3.aim_skill,
        Some(BotCharacteristic::AIM_SKILL_ROCKETLAUNCHER as i32)
    );
}

#[test]
fn profile_inventory_matches_source() {
    let p = profile_inventory(WP_GAUNTLET).unwrap();
    assert_eq!(p.weapon, BotInventory::GAUNTLET as i32);
    assert_eq!(p.ammo, None);
    let p2 = profile_inventory(WP_MACHINEGUN).unwrap();
    assert_eq!(p2.ammo, Some(BotInventory::BULLETS as i32));
    assert!(profile_inventory(WP_NONE).is_none());
}

#[test]
fn knowledge_aggression_and_pickup() {
    use crate::behavior::q3::ai_state::BotState;
    use crate::behavior::q3::library::BotLibrary;
    let mut library = BotLibrary::new_inert();
    let mut knowledge = super::create_bot_arsenal_knowledge(|_l, _h| vec![]);
    let mut state = BotState::new();
    // Empty candidate set: no quad, low health -> 0.
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize] = 50;
    assert_eq!(knowledge.aggression(&state), 0);
    // Quad long-range: 70.
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::QUAD as usize] = 1;
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize] = 100;
    assert_eq!(knowledge.aggression(&state), 70);
    // Empty candidate set: activation -1; pickup rejected without receipts.
    assert_eq!(knowledge.activation_weapon(&mut library, &state), -1);
    assert_eq!(
        knowledge.pickup_utility(&mut library, 0, false, &[], &[]),
        0.0
    );
}
