// SPDX-License-Identifier: GPL-2.0-or-later
//! Authored monster records.
//! Port of `src/content/monsters/authored.ts`:
//! target/monster fields.

/// `AuthoredTarget` in `src/content/monsters/authored.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredTarget {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub classname: String,
    pub target_name: String,
    pub target: String,
    pub kill_target: String,
    pub message: String,
    pub delay: f64,
}

/// `AuthoredMonster` placement.
#[derive(Clone, Debug, PartialEq)]
pub enum MonsterPlacement {
    Ready,
    Teleport { origin: [f64; 3] },
    Waiting { activator: Option<(u32, u32)> },
}

/// `AuthoredMonster` activation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MonsterActivation {
    Active,
    Dormant,
    Scheduled,
}

/// `AuthoredMonster` fields.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredMonster {
    pub target: AuthoredTarget,
    pub source_ordinal: i32,
    pub spawn_flags: i32,
    pub death_target: String,
    pub drop_item: String,
    pub route: String,
    pub counted_death: bool,
    pub combat_target: String,
    pub stand_ground: bool,
    pub placement: MonsterPlacement,
    pub activation: MonsterActivation,
}

impl AuthoredMonster {
    pub fn is_active(&self) -> bool {
        self.activation == MonsterActivation::Active
    }
}
