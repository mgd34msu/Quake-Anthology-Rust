// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 effect wire encodings.
//! Port of `src/app/bootstrap/network/q2-effects.ts`:
//! the Q2 `CL_ParseTEnt`/`g_utils` effect table and beam trails.

/// Effect shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectShape {
    Position,
    Direction,
    Splash,
}

/// One effect encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectEncoding {
    pub name: &'static str,
    pub temp_type: i32,
    pub shape: EffectShape,
}

/// `effects` in `src/app/bootstrap/network/q2-effects.ts`.
pub const EFFECTS: &[EffectEncoding] = &[
    EffectEncoding { name: "gunshot", temp_type: 0, shape: EffectShape::Direction },
    EffectEncoding { name: "blood", temp_type: 1, shape: EffectShape::Direction },
    EffectEncoding { name: "blaster", temp_type: 2, shape: EffectShape::Direction },
    EffectEncoding { name: "shotgun", temp_type: 4, shape: EffectShape::Direction },
    EffectEncoding { name: "sparks", temp_type: 9, shape: EffectShape::Direction },
    EffectEncoding { name: "screen-sparks", temp_type: 12, shape: EffectShape::Direction },
    EffectEncoding { name: "shield-sparks", temp_type: 13, shape: EffectShape::Direction },
    EffectEncoding { name: "bullet-sparks", temp_type: 14, shape: EffectShape::Direction },
    EffectEncoding { name: "greenblood", temp_type: 26, shape: EffectShape::Direction },
    EffectEncoding { name: "blaster2", temp_type: 30, shape: EffectShape::Direction },
    EffectEncoding { name: "flechette", temp_type: 55, shape: EffectShape::Direction },
    EffectEncoding { name: "moreblood", temp_type: 42, shape: EffectShape::Direction },
    EffectEncoding { name: "electric-sparks", temp_type: 46, shape: EffectShape::Direction },
    EffectEncoding { name: "splash", temp_type: 10, shape: EffectShape::Splash },
    EffectEncoding { name: "laser-sparks", temp_type: 15, shape: EffectShape::Splash },
    EffectEncoding { name: "welding-sparks", temp_type: 25, shape: EffectShape::Splash },
    EffectEncoding { name: "tunnel-sparks", temp_type: 29, shape: EffectShape::Splash },
    EffectEncoding { name: "explosion1", temp_type: 5, shape: EffectShape::Position },
    EffectEncoding { name: "explosion2", temp_type: 6, shape: EffectShape::Position },
    EffectEncoding { name: "rocket-explosion", temp_type: 7, shape: EffectShape::Position },
    EffectEncoding { name: "grenade-explosion", temp_type: 8, shape: EffectShape::Position },
    EffectEncoding { name: "rocket-explosion-water", temp_type: 17, shape: EffectShape::Position },
    EffectEncoding { name: "grenade-explosion-water", temp_type: 18, shape: EffectShape::Position },
    EffectEncoding { name: "bfg-explosion", temp_type: 20, shape: EffectShape::Position },
    EffectEncoding { name: "bfg-bigexplosion", temp_type: 21, shape: EffectShape::Position },
    EffectEncoding { name: "boss-teleport", temp_type: 22, shape: EffectShape::Position },
    EffectEncoding { name: "other-teleport", temp_type: 48, shape: EffectShape::Position },
];

/// `q2EffectToWire`/`q2EffectFromWire` encoding lookup by name.
pub fn effect_by_name(name: &str) -> Option<&'static EffectEncoding> {
    EFFECTS.iter().find(|entry| entry.name == name)
}

/// `q2EffectToWire`/`q2EffectFromWire` encoding lookup by type.
pub fn effect_by_type(temp_type: i32) -> Option<&'static EffectEncoding> {
    EFFECTS.iter().find(|entry| entry.temp_type == temp_type)
}

/// Beam trails.
pub const BEAM_TRAILS: &[(i32, &str)] = &[
    (3, "rail"),
    (11, "bubble-trail"),
    (23, "bfg-laser"),
    (57, "bfg-zap"),
];

/// POI removal sentinel (`time === 65535`).
pub const POI_REMOVE_TIME: i32 = 65535;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_table() {
        assert_eq!(EFFECTS.len(), 27);
        assert_eq!(effect_by_name("gunshot").unwrap().temp_type, 0);
        assert_eq!(effect_by_name("splash").unwrap().shape, EffectShape::Splash);
        assert_eq!(effect_by_name("explosion1").unwrap().shape, EffectShape::Position);
        assert_eq!(effect_by_type(0).unwrap().name, "gunshot");
        assert_eq!(effect_by_type(9999), None);
        assert_eq!(BEAM_TRAILS.len(), 4);
        assert_eq!(POI_REMOVE_TIME, 65535);
    }
}
