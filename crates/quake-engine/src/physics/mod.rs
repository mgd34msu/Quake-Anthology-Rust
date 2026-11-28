// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric physics kernels: character movement, ballistics, and pushers.

pub mod ballistic;
pub mod character;
pub mod profiles;
pub mod pusher;

pub use ballistic::{step_ballistic, BallisticState, BallisticStepResult};
pub use character::{
    clip_velocity, step_character, CharacterInput, CharacterState, CharacterStepResult,
    CrashLandEvent,
};
pub use pusher::{step_pusher, BlockedResponse, PusherMotion, PusherRider, PusherStepResult};
