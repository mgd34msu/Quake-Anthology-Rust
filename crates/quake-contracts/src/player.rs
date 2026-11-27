// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player presentation contracts.
//! Port of the view/score types in
//! `src/content/q2/base/player/types.ts`.

use crate::math::{Vec3, Vec4};

/// `Q2PlayerView` in `src/content/q2/base/player/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerView {
    pub angles: Vec3,
    pub offset: Vec3,
    pub kick_angles: Vec3,
    pub gun_angles: Vec3,
    pub gun_offset: Vec3,
    pub blend: Vec4,
    pub fov: f64,
    pub underwater: bool,
    pub flashes: f64,
    pub health: f64,
    pub armor: f64,
    pub ammo: f64,
    pub score: f64,
    pub selected_item: Option<String>,
    pub timer: Option<Q2ViewTimer>,
    pub spectator: bool,
    pub layouts: f64,
    pub help_icon: Option<bool>,
}

/// `Q2ViewTimer` — inline timer in `Q2PlayerView`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ViewTimer {
    pub item: String,
    pub seconds: f64,
}

/// `Q2ScoreRow` in `src/content/q2/base/player/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ScoreRow {
    pub slot: i64,
    pub name: String,
    pub score: f64,
    pub ping: f64,
    pub minutes: f64,
    pub spectator: bool,
}
