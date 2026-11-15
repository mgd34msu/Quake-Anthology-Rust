// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease world types. Port of `bots/behavior/rerelease/world.ts`
//! (consts/usercmd + the BotWorld host trait).

pub const ENTITY_KIND_PLAYER: i32 = 0;
pub const ENTITY_KIND_MONSTER: i32 = 1;
pub const ENTITY_KIND_ITEM: i32 = 2;
pub const ENTITY_KIND_INTERACTABLE: i32 = 3;

pub const CONTENTS_EMPTY: i32 = 0;
pub const CONTENTS_SOLID: i32 = 1;
pub const CONTENTS_WATER: i32 = 2;
pub const CONTENTS_SLIME: i32 = 3;
pub const CONTENTS_LAVA: i32 = 4;
pub const CONTENTS_SKY: i32 = 5;

pub const BOT_BUTTON_ATTACK: i32 = 1;
pub const BOT_BUTTON_JUMP: i32 = 2;
pub const BOT_BUTTON_USE: i32 = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct BotUsercmd {
    pub forwardmove: i32,
    pub sidemove: i32,
    pub upmove: i32,
    pub buttons: i32,
    pub impulse: i32,
    pub view_angles: (f64, f64, f64),
}

impl BotUsercmd {
    pub fn empty() -> Self {
        BotUsercmd {
            forwardmove: 0,
            sidemove: 0,
            upmove: 0,
            buttons: 0,
            impulse: 0,
            view_angles: (0.0, 0.0, 0.0),
        }
    }
}

#[cfg(test)]
mod tests;

pub type BotVec3 = (f64, f64, f64);

/// The world snapshot the rerelease brain sees (`BotWorldT`).
pub trait BotWorld {
    fn time(&self) -> f64;
    fn frame_time(&self) -> f64;
    fn self_state(&self) -> BotSelfState;
    fn trace_line(&self, start: BotVec3, end: BotVec3) -> BotTrace;
    fn trace_box(&self, start: BotVec3, mins: BotVec3, maxs: BotVec3, end: BotVec3) -> BotTrace;
    fn point_contents(&self, point: BotVec3) -> i32;
    fn entities(&self) -> Vec<BotEntity>;
    fn hearing(&self) -> Vec<BotSound>;
    fn nav(&self) -> Option<Box<dyn crate::behavior::rerelease::nav::BotNavigation>>;
}

#[derive(Clone, Debug)]
pub struct BotEntity {
    pub id: i32,
    pub kind: i32,
    pub classname: String,
    pub origin: BotVec3,
    pub center: BotVec3,
    pub head: BotVec3,
    pub feet: BotVec3,
    pub velocity: BotVec3,
    pub health: i32,
    pub team: i32,
    pub carrying_objective: Option<bool>,
    pub dead: bool,
    pub invisible: bool,
    pub water_level: i32,
    pub is_bot: bool,
    pub spawnflags: i32,
    pub has_health: bool,
    pub has_targetname: bool,
}

#[derive(Clone, Debug)]
pub struct BotSound {
    pub origin: BotVec3,
    pub source_id: i32,
    pub time: f64,
    pub loudness: f64,
}

#[derive(Clone, Debug)]
pub struct BotSelfState {
    pub id: i32,
    pub origin: BotVec3,
    pub velocity: BotVec3,
    pub view_angles: BotVec3,
    pub eye: BotVec3,
    pub health: i32,
    pub armor: i32,
    pub items: i32,
    pub ammo: Vec<(String, i32)>,
    pub current_weapon: i32,
    pub on_ground: bool,
    pub water_level: i32,
    pub air_seconds: Option<f64>,
    pub on_lift: Option<bool>,
    pub team: i32,
    pub dead: bool,
    pub has_protection: bool,
    pub max_armor: Option<i32>,
    pub carrying_objective: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct BotTrace {
    pub fraction: f64,
    pub endpos: BotVec3,
    pub startsolid: bool,
    pub hit_id: i32,
}

/// Entity kind: movement players win, then monster classnames,
/// then known items, else interactable.
pub fn entity_kind(is_player: bool, classname: &str, is_item: bool) -> i32 {
    if is_player {
        ENTITY_KIND_PLAYER
    } else if classname.starts_with("monster_") {
        ENTITY_KIND_MONSTER
    } else if is_item {
        ENTITY_KIND_ITEM
    } else {
        ENTITY_KIND_INTERACTABLE
    }
}

/// Entity center from origin and bounds.
pub fn entity_center(origin: BotVec3, mins: BotVec3, maxs: BotVec3) -> BotVec3 {
    (
        origin.0 + (mins.0 + maxs.0) / 2.0,
        origin.1 + (mins.1 + maxs.1) / 2.0,
        origin.2 + (mins.2 + maxs.2) / 2.0,
    )
}

/// Entity head position.
pub fn entity_head(origin: BotVec3, maxs: BotVec3) -> BotVec3 {
    (origin.0, origin.1, origin.2 + maxs.2)
}

/// Entity feet position.
pub fn entity_feet(origin: BotVec3, mins: BotVec3) -> BotVec3 {
    (origin.0, origin.1, origin.2 + mins.2)
}
