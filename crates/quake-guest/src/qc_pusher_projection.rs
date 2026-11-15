// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC pusher projection.
//! Port of the projection kernels in
//! `src/compat/qc/pusher-host.ts` (`createQcPusherServices`):
//! solid-kind mapping and ground resolution. Raw entity word
//! I/O stays host-bound.

/// `SV_Physics_Pusher` solid kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PusherSolid {
    Not,
    Trigger,
    Bsp,
    Slidebox,
    Box,
}

/// `solid` word mapping.
pub fn pusher_solid(word: f64) -> PusherSolid {
    let word = word.trunc() as i32;
    match word {
        0 => PusherSolid::Not,
        1 => PusherSolid::Trigger,
        4 => PusherSolid::Bsp,
        3 => PusherSolid::Slidebox,
        _ => PusherSolid::Box,
    }
}

/// Ground resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PusherGround {
    None,
    World { model: i32 },
    Actor { actor: String },
}

/// `ground` from flags (`FL_ONGROUND = 512`) and the raw
/// ground entity word.
pub fn pusher_ground(flags: i32, ground_word: i32, ground_actor: Option<&str>) -> PusherGround {
    if (flags & 512) == 0 {
        return PusherGround::None;
    }
    if ground_word == 0 {
        return PusherGround::World { model: 0 };
    }
    match ground_actor {
        Some(actor) => PusherGround::Actor {
            actor: actor.to_string(),
        },
        None => PusherGround::None,
    }
}

/// BSP solid word for enabling collision.
pub fn pusher_collision_solid(enabled: bool) -> f64 {
    if enabled { 4.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pusher_projection() {
        assert_eq!(pusher_solid(0.0), PusherSolid::Not);
        assert_eq!(pusher_solid(1.0), PusherSolid::Trigger);
        assert_eq!(pusher_solid(4.0), PusherSolid::Bsp);
        assert_eq!(pusher_solid(3.0), PusherSolid::Slidebox);
        assert_eq!(pusher_solid(2.0), PusherSolid::Box);
        assert_eq!(pusher_ground(0, 0, None), PusherGround::None);
        assert_eq!(pusher_ground(512, 0, None), PusherGround::World { model: 0 });
        assert_eq!(
            pusher_ground(512, 5, Some("a")),
            PusherGround::Actor { actor: "a".to_string() }
        );
        assert_eq!(pusher_collision_solid(true), 4.0);
        assert_eq!(pusher_collision_solid(false), 0.0);
    }
}
