// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for observations cell.
use super::*;
#[test]
fn empty_info_defaults() {
    let info = AasEntityInfo::empty(7);
    assert!(!info.valid);
    assert_eq!(info.number, 7);
    assert_eq!(info.flags, 0);
    assert_eq!(info.powerups, 0);
}

fn update_for(number: i32) -> BotEntityUpdate {
    let zero = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    BotEntityUpdate {
        generation: None,
        entity_type: 1,
        flags: 2,
        origin: Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        angles: zero,
        old_origin: zero,
        mins: zero,
        maxs: zero,
        ground_entity: 0,
        solid: 0,
        model_index: 0,
        model_index2: 0,
        frame: 0,
        event: 0,
        event_parameter: 0,
        powerups: 0,
        weapon: 0,
        legs_animation: 0,
        torso_animation: 0,
        generic1: 0,
    }
}

#[test]
fn observations_update_and_next() {
    let mut obs = BotEntityObservations::new(8);
    obs.update(3, Some(&update_for(3)), 10.0);
    let info = obs.info(3);
    assert!(info.valid);
    assert_eq!(info.number, 3);
    assert_eq!(info.origin.x, 1.0);
    assert_eq!(info.last_update_time, 10.0);
    assert_eq!(obs.next_entity(0), 3);
    assert_eq!(obs.next_entity(3), 0);
    obs.invalidate();
    assert!(!obs.info(3).valid);
    let mut gen = update_for(3);
    gen.generation = Some(2);
    obs.update(3, Some(&gen), 20.0);
    let info2 = obs.info(3);
    assert!(info2.valid);
    // generation differs from the empty record -> previous origin
    // was reset to zero, so update interval is the full time.
    assert_eq!(info2.update_interval, 20.0);
}
