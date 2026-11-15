// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state to entity-state conversion.
//! Port of `src/content/q3/base/shared/snapshot-state.ts`
//! (`BG_PlayerStateToEntityState` + `ExtraPolate`).

use quake_contracts::math::Vec3;
use quake_contracts::protocol::{Q3EntityState, Q3Trajectory};

use crate::{PlayerStateRecord, GIB_HEALTH};

pub const PM_INTERMISSION: i32 = 7;
pub const PM_SPECTATOR: i32 = 8;

/// q_shared.h `SnapVector` truncation (x86 indefinite-int for out-of-range).
pub fn source_snap_component(value: f64) -> f64 {
    let value = value as f32;
    if value >= -2147483648.0 && value < 2147483648.0 {
        value.trunc() as f64
    } else {
        -2147483648.0
    }
}

fn copy_position(value: Vec3, snap: bool) -> Vec3 {
    if snap {
        Vec3 {
            x: source_snap_component(value.x as f64) as f32,
            y: source_snap_component(value.y as f64) as f32,
            z: source_snap_component(value.z as f64) as f32,
        }
    } else {
        value
    }
}

fn convert(
    ps: &mut PlayerStateRecord,
    destination: &mut Q3EntityState,
    snap: bool,
    extrapolate_time: Option<i32>,
) {
    destination.state_type = if ps.pm_type == PM_INTERMISSION
        || ps.pm_type == PM_SPECTATOR
        || ps.health() as f64 <= GIB_HEALTH
    {
        10
    } else {
        1
    };
    destination.number = ps.client_num;
    destination.position = Q3Trajectory {
        kind: if extrapolate_time.is_some() {
            "linear-stop".to_string()
        } else {
            "interpolate".to_string()
        },
        base: copy_position(ps.origin, snap),
        delta: ps.velocity,
        time_milliseconds: extrapolate_time.unwrap_or(destination.position.time_milliseconds),
        duration_milliseconds: extrapolate_time.map_or(destination.position.duration_milliseconds, |_| 50),
    };
    destination.angular_position.kind = "interpolate".to_string();
    destination.angular_position.base = copy_position(ps.viewangles, snap);
    destination.angles2 = Vec3 {
        x: destination.angles2.x,
        y: (ps.movement_dir as f32),
        z: destination.angles2.z,
    };
    destination.legs_animation = ps.legs_anim;
    destination.torso_animation = ps.torso_anim;
    destination.client_number = ps.client_num;
    destination.flags = if ps.health() <= 0 {
        ps.e_flags | 1
    } else {
        ps.e_flags & !1
    };

    if ps.external_event != 0 {
        destination.event = ps.external_event;
        destination.event_parameter = ps.external_event_parm;
    } else if ps.entity_event_sequence < ps.event_sequence {
        let oldest = ps.event_sequence - 2;
        if ps.entity_event_sequence < oldest {
            ps.entity_event_sequence = oldest;
        }
        let slot = (ps.entity_event_sequence & 1) as usize;
        destination.event = ps.events.get(slot) | ((ps.entity_event_sequence & 3) << 8);
        destination.event_parameter = ps.event_parms.get(slot);
        ps.entity_event_sequence += 1;
    }

    destination.weapon = ps.weapon;
    destination.ground_entity_number = ps.ground_entity_num;
    destination.powerups = 0;
    for index in 0..ps.powerups.len() {
        if ps.powerups.get(index) != 0 {
            destination.powerups |= 1 << index;
        }
    }
    destination.loop_sound = ps.loop_sound;
    destination.generic1 = ps.generic1;
}

/// `BG_PlayerStateToEntityState` (consumes one pending predictable event).
pub fn player_state_to_entity_state(
    ps: &mut PlayerStateRecord,
    destination: &mut Q3EntityState,
    snap: bool,
) {
    convert(ps, destination, snap, None);
}

/// `BG_PlayerStateToEntityStateExtraPolate` (50ms linear extrapolation).
pub fn player_state_to_entity_state_extrapolate(
    ps: &mut PlayerStateRecord,
    destination: &mut Q3EntityState,
    time: i32,
    snap: bool,
) {
    convert(ps, destination, snap, Some(time));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_destination() -> Q3EntityState {
        Q3EntityState {
            number: 0,
            state_type: 0,
            flags: 0,
            position: Q3Trajectory {
                kind: "interpolate".to_string(),
                time_milliseconds: 100,
                duration_milliseconds: 40,
                base: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                delta: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            },
            angular_position: Q3Trajectory {
                kind: "stationary".to_string(),
                time_milliseconds: 0,
                duration_milliseconds: 0,
                base: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                delta: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            },
            time_milliseconds: 0,
            time2_milliseconds: 0,
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            origin2: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            angles2: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            other_entity_number: 0,
            other_entity_number2: 0,
            ground_entity_number: 0,
            constant_light: 0,
            loop_sound: 0,
            model_index: 0,
            model_index2: 0,
            client_number: 0,
            frame: 0,
            solid: 0,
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
    fn full_conversion() {
        let mut ps = PlayerStateRecord::new("baseq3", 0, 3, 1);
        ps.client_num = 2;
        ps.origin = Vec3 { x: 1.5, y: 2.5, z: 3.5 };
        ps.velocity = Vec3 { x: 10.0, y: 0.0, z: 0.0 };
        ps.viewangles = Vec3 { x: 5.0, y: 90.0, z: 0.0 };
        ps.movement_dir = 42;
        ps.set_health(100);
        let mut dest = default_destination();
        player_state_to_entity_state(&mut ps, &mut dest, true);
        assert_eq!(dest.state_type, 1);
        assert_eq!(dest.number, 2);
        assert_eq!(dest.position.base.x, 1.0);
        assert_eq!(dest.position.base.z, 3.0);
        assert_eq!(dest.angular_position.base.y, 90.0);
        assert_eq!(dest.angles2.y, 42.0);
    }

    #[test]
    fn extrapolate_uses_linear_stop() {
        let mut ps = PlayerStateRecord::new("baseq3", 0, 0, 0);
        let mut dest = default_destination();
        player_state_to_entity_state_extrapolate(&mut ps, &mut dest, 777, false);
        assert_eq!(dest.position.kind, "linear-stop");
        assert_eq!(dest.position.time_milliseconds, 777);
        assert_eq!(dest.position.duration_milliseconds, 50);
    }

    #[test]
    fn external_event_wins() {
        let mut ps = PlayerStateRecord::new("baseq3", 0, 0, 0);
        ps.external_event = 9;
        ps.external_event_parm = 4;
        let mut dest = default_destination();
        player_state_to_entity_state(&mut ps, &mut dest, false);
        assert_eq!(dest.event, 9);
        assert_eq!(dest.event_parameter, 4);
    }
}