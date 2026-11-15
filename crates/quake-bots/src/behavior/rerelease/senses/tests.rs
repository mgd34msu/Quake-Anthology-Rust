// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease senses.
use super::*;
#[test]
fn senses_fill_and_forget() {
    let senses = BotSensesSettings {
        sight_time: 0.5,
        sight_decay_time: 0.5,
        invis_enemy_sight_scalar: 1.0,
        max_invis_enemy_sight_dist: 0.0,
        fov_angle: 90.0,
        forget_non_vis_enemy_time: 10.0,
        sound_range: 100.0,
        sound_time: 0.5,
        sound_decay_time: 0.5,
        sound_persist_time: 2.0,
    };
    let weapons = BotWeaponSenseSettings {
        fov_scalar: 1.0,
        decay_time: 0.5,
        fov_angle: 20.0,
        sight_time: 0.5,
    };
    let mut aw = BotAwareness::new(1, 0.0, (0.0, 0.0, 0.0));
    let contact = BotContact {
        line_of_sight: true,
        in_sight_fov: true,
        in_weapon_fov: true,
        audible: false,
        invisible: false,
        distance: 10.0,
        origin: (10.0, 0.0, 0.0),
    };
    sense_step(&mut aw, &contact, &senses, &weapons, 0.5, 1.0);
    assert!(is_aware(&aw));
    assert!(can_fire(&aw));
    let gone = BotContact {
        line_of_sight: false,
        in_sight_fov: false,
        in_weapon_fov: false,
        audible: false,
        invisible: false,
        distance: 10.0,
        origin: (10.0, 0.0, 0.0),
    };
    sense_step(&mut aw, &gone, &senses, &weapons, 0.5, 2.0);
    assert!(!is_aware(&aw));
    assert!(should_forget(&aw, &senses, 20.0));
    assert!(!should_forget(&aw, &senses, 5.0));
    assert!(sound_audible(
        (10.0, 0.0, 0.0),
        19.0,
        1.0,
        (0.0, 0.0, 0.0),
        &senses,
        20.0
    ));
    assert!(!sound_audible(
        (1000.0, 0.0, 0.0),
        19.0,
        1.0,
        (0.0, 0.0, 0.0),
        &senses,
        20.0
    ));
    let geom = evaluate_sight_geometry(
        (0.0, 0.0, 0.0),
        0.0,
        0.0,
        (10.0, 0.0, 0.0),
        false,
        &senses,
        &weapons,
    );
    assert!(geom.in_sight_fov);
    assert!(geom.within_invis_range);
}
