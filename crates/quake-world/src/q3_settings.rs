// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared map settings (`world/collision/q3/settings.ts`): the same
//! comment-lived cvars the world and topology read through
//! `CollisionMapSettings`.

use quake_core::cvars::{CvarFlag, CvarRegistry};

/// `collisionMapCvarDefinitions` in `q3/settings.ts`.
pub const COLLISION_MAP_CVAR_DEFINITIONS: &[(&str, &str, u32)] = &[
    ("cm_noAreas", "0", CvarFlag::Cheat as u32),
    ("cm_noCurves", "0", CvarFlag::Cheat as u32),
    (
        "cm_playerCurveClip",
        "1",
        CvarFlag::Archive as u32 | CvarFlag::Cheat as u32,
    ),
];

/// `CollisionMapSettings` in `q3/settings.ts`.
pub trait MapSettings {
    fn no_areas(&self) -> bool;
    fn no_curves(&self) -> bool;
    fn player_curve_clip(&self) -> bool;
}

/// Cvar-backed settings read.
pub struct CvarMapSettings<'a> {
    pub cvars: &'a CvarRegistry,
}

impl<'a> CvarMapSettings<'a> {
    pub fn register_map(cvars: &mut CvarRegistry) {
        for (name, value, flags) in COLLISION_MAP_CVAR_DEFINITIONS {
            cvars.register(name, value, *flags);
        }
    }

    fn enabled(&self, name: &str) -> bool {
        let Some(value) = self.cvars.get(name) else {
            panic!("Collision map cvar {name} is not registered");
        };
        value.integer_value != 0
    }
}

impl<'a> MapSettings for CvarMapSettings<'a> {
    fn no_areas(&self) -> bool {
        self.enabled("cm_noAreas")
    }

    fn no_curves(&self) -> bool {
        self.enabled("cm_noCurves")
    }

    fn player_curve_clip(&self) -> bool {
        self.enabled("cm_playerCurveClip")
    }
}
