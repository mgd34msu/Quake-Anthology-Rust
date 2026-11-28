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
    if enabled {
        4.0
    } else {
        0.0
    }
}
