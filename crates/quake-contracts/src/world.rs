// SPDX-License-Identifier: GPL-2.0-or-later
//! World gameplay contracts.
//! Port of `src/contracts/world.ts` (touch surface subset).
//!
//! `TouchContact.sourceTrace` plumbing arrives with the
//! `contracts/scene-trace.ts` port; consumers that only need the
//! contact identity use the always-present fields below.

use crate::identity::{ActorId, OwnedActor};
use crate::math::Plane;

#[derive(Clone, Debug, PartialEq)]
pub struct TouchSurface {
    pub name: String,
    pub native_flags: i32,
    pub native_value: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TouchContact {
    pub self_actor: OwnedActor,
    pub other: ActorId,
    pub plane: Option<Plane>,
    pub surface: Option<TouchSurface>,
}
