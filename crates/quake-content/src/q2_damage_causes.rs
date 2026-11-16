// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 canonical damage causes.
//! Pure core of `src/content/q2/missionpacks/damage.ts` plus the
//! armor-flag bits from `src/compat/q2/native-damage.ts`:
//! source modules have different ordinal spaces; unknown guest
//! causes remain unclassified.
//! The live layer below runs the same translations over the
//! contracts `Q2NativeCause` (f64 classic values, owned game
//! strings) with the TS safe-integer guards intact.

use quake_contracts::gameplay::{ArmorDamageFlags, Q2NativeCause};

/// Canonical grapple cause.
pub const CANONICAL_GRAPPLE: i64 = 56;
/// Canonical telefrag-spawn cause.
pub const CANONICAL_TELEFRAG_SPAWN: i64 = 57;
/// Canonical blue-blaster cause.
pub const CANONICAL_BLUE_BLASTER: i64 = 58;
/// Friendly-fire bit (0x8000000).
pub const FRIENDLY_FIRE: i64 = 0x8000000;

/// Native cause: classic (game + value) or rerelease (id + flags).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NativeCause {
    Classic { game: &'static str, value: i64 },
    Rerelease { id: i64, friendly_fire: bool, no_point_loss: bool },
}

/// Native cause profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CauseProfile {
    Classic { game: &'static str },
    Rerelease { no_point_loss: bool },
}

fn valid_classic(game: &str, id: i64) -> bool {
    id <= 33 || (game == "xatrix" && id <= 39) || (game == "rogue" && (40..=55).contains(&id)) || (game == "ctf" && id == 34)
}

/// `canonicalCauseFromNative`.
pub fn canonical_cause_from_native(native: &NativeCause) -> Option<i64> {
    match *native {
        NativeCause::Classic { game, value } => {
            if value < 0 || value > FRIENDLY_FIRE + 55 {
                return None;
            }
            let friendly = (value & FRIENDLY_FIRE) != 0;
            let id = value & !FRIENDLY_FIRE;
            if !valid_classic(game, id) {
                return None;
            }
            let base = if game == "ctf" && id == 34 {
                CANONICAL_GRAPPLE
            } else {
                id
            };
            Some(base + if friendly { FRIENDLY_FIRE } else { 0 })
        }
        NativeCause::Rerelease { id, friendly_fire, .. } => {
            if id < 0 || id > 58 {
                return None;
            }
            let base = if id < 22 {
                id
            } else if id == 22 {
                CANONICAL_TELEFRAG_SPAWN
            } else if id <= 56 {
                id - 1
            } else if id == 57 {
                CANONICAL_GRAPPLE
            } else {
                CANONICAL_BLUE_BLASTER
            };
            Some(base + if friendly_fire { FRIENDLY_FIRE } else { 0 })
        }
    }
}

/// `nativeCauseFromCanonical`.
pub fn native_cause_from_canonical(profile: &CauseProfile, canonical: i64) -> Option<NativeCause> {
    if canonical < 0 || canonical > FRIENDLY_FIRE + 58 {
        return None;
    }
    let friendly = (canonical & FRIENDLY_FIRE) != 0;
    let id = canonical & !FRIENDLY_FIRE;
    match *profile {
        CauseProfile::Classic { game } => {
            let raw = if game == "ctf" && id == CANONICAL_GRAPPLE {
                34
            } else {
                id
            };
            if (game == "ctf" && id == 34) || !valid_classic(game, raw) {
                return None;
            }
            Some(NativeCause::Classic {
                game,
                value: raw + if friendly { FRIENDLY_FIRE } else { 0 },
            })
        }
        CauseProfile::Rerelease { no_point_loss } => {
            if id > 58 {
                return None;
            }
            let raw = if id < 22 {
                id
            } else if id <= 55 {
                id + 1
            } else if id == CANONICAL_GRAPPLE {
                57
            } else if id == CANONICAL_TELEFRAG_SPAWN {
                22
            } else {
                58
            };
            Some(NativeCause::Rerelease {
                id: raw,
                friendly_fire: friendly,
                no_point_loss,
            })
        }
    }
}

/// Armor flags (`q2NativeArmorFlags`): (no armor, no power armor,
/// no regular armor, energy).
pub fn q2_native_armor_flags(flags: i32) -> (bool, bool, bool, bool) {
    ((flags & 2) != 0, (flags & 0x100) != 0, (flags & 0x80) != 0, (flags & 4) != 0)
}

// ---------------------------------------------------------------------------
// Live contracts layer (`Q2NativeCause` in `src/contracts/gameplay.ts`,
// consumed by the compat combat bindings): the same `damage.ts`
// translations over the live number-typed causes. The i64 forms above
// cannot express the TS `Number.isSafeInteger` rejections (fractional,
// NaN, or unsafe classic values and canonical causes), so those guards
// run here exactly as in TS before any ordinal mapping.

/// `Number.isSafeInteger`: finite, integral, |value| <= 2^53 - 1.
fn safe_integer(value: f64) -> Option<i64> {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        Some(value as i64)
    } else {
        None
    }
}

/// Live native cause profile (`Q2NativeCauseProfile`): owned classic
/// game string; the rerelease `noPointLoss` stays optional and
/// defaults to false when a native cause is rebuilt.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveCauseProfile {
    Classic { game: String },
    Rerelease { no_point_loss: Option<bool> },
}

/// `canonicalCauseFromNative` over the live contracts cause.
pub fn canonical_cause_from_live_native(native: &Q2NativeCause) -> Option<i64> {
    match native {
        Q2NativeCause::Classic { game, value } => {
            let value = safe_integer(*value)?;
            if value < 0 || value > FRIENDLY_FIRE + 55 {
                return None;
            }
            let friendly = (value & FRIENDLY_FIRE) != 0;
            let id = value & !FRIENDLY_FIRE;
            if !valid_classic(game, id) {
                return None;
            }
            let base = if game == "ctf" && id == 34 {
                CANONICAL_GRAPPLE
            } else {
                id
            };
            Some(base + if friendly { FRIENDLY_FIRE } else { 0 })
        }
        Q2NativeCause::Rerelease { id, friendly_fire, .. } => {
            // Contracts narrows the TS `id: number` to i64, so the
            // TS `Number.isInteger` guard is already satisfied.
            if *id < 0 || *id > 58 {
                return None;
            }
            let base = if *id < 22 {
                *id
            } else if *id == 22 {
                CANONICAL_TELEFRAG_SPAWN
            } else if *id <= 56 {
                *id - 1
            } else if *id == 57 {
                CANONICAL_GRAPPLE
            } else {
                CANONICAL_BLUE_BLASTER
            };
            Some(base + if *friendly_fire { FRIENDLY_FIRE } else { 0 })
        }
    }
}

/// `nativeCauseFromCanonical` over the live contracts cause; the
/// canonical cause keeps its TS `number` shape, so non-safe-integer
/// causes remain unclassified.
pub fn live_native_cause_from_canonical(
    profile: &LiveCauseProfile,
    canonical: f64,
) -> Option<Q2NativeCause> {
    let canonical = safe_integer(canonical)?;
    if canonical < 0 || canonical > FRIENDLY_FIRE + 58 {
        return None;
    }
    let friendly = (canonical & FRIENDLY_FIRE) != 0;
    let id = canonical & !FRIENDLY_FIRE;
    match profile {
        LiveCauseProfile::Classic { game } => {
            let raw = if game == "ctf" && id == CANONICAL_GRAPPLE {
                34
            } else {
                id
            };
            if (game == "ctf" && id == 34) || !valid_classic(game, raw) {
                return None;
            }
            Some(Q2NativeCause::Classic {
                game: game.clone(),
                value: (raw + if friendly { FRIENDLY_FIRE } else { 0 }) as f64,
            })
        }
        LiveCauseProfile::Rerelease { no_point_loss } => {
            if id > 58 {
                return None;
            }
            let raw = if id < 22 {
                id
            } else if id <= 55 {
                id + 1
            } else if id == CANONICAL_GRAPPLE {
                57
            } else if id == CANONICAL_TELEFRAG_SPAWN {
                22
            } else {
                58
            };
            Some(Q2NativeCause::Rerelease {
                id: raw,
                friendly_fire: friendly,
                no_point_loss: no_point_loss.unwrap_or(false),
            })
        }
    }
}

impl NativeCause {
    /// Live contracts form of this cause; exact, as every in-range
    /// i64 cause value is representable as f64.
    pub fn to_live(self) -> Q2NativeCause {
        match self {
            NativeCause::Classic { game, value } => Q2NativeCause::Classic {
                game: game.to_string(),
                value: value as f64,
            },
            NativeCause::Rerelease { id, friendly_fire, no_point_loss } => {
                Q2NativeCause::Rerelease { id, friendly_fire, no_point_loss }
            }
        }
    }

    /// Local form of a live cause; fails closed when the classic
    /// game is outside the TS union (`base`/`xatrix`/`rogue`/`ctf`)
    /// or the classic value is not a safe integer.
    pub fn from_live(native: &Q2NativeCause) -> Option<NativeCause> {
        match native {
            Q2NativeCause::Classic { game, value } => Some(NativeCause::Classic {
                game: match game.as_str() {
                    "base" => "base",
                    "xatrix" => "xatrix",
                    "rogue" => "rogue",
                    "ctf" => "ctf",
                    _ => return None,
                },
                value: safe_integer(*value)?,
            }),
            Q2NativeCause::Rerelease { id, friendly_fire, no_point_loss } => {
                Some(NativeCause::Rerelease {
                    id: *id,
                    friendly_fire: *friendly_fire,
                    no_point_loss: *no_point_loss,
                })
            }
        }
    }
}

impl CauseProfile {
    /// Live contracts form of this profile.
    pub fn to_live(self) -> LiveCauseProfile {
        match self {
            CauseProfile::Classic { game } => {
                LiveCauseProfile::Classic { game: game.to_string() }
            }
            CauseProfile::Rerelease { no_point_loss } => {
                LiveCauseProfile::Rerelease { no_point_loss: Some(no_point_loss) }
            }
        }
    }
}

/// `q2NativeArmorFlags` as the contracts `ArmorDamageFlags` it
/// returns in TS: no stage, no regular-protection scale.
pub fn q2_native_armor_damage_flags(flags: i64) -> ArmorDamageFlags {
    ArmorDamageFlags {
        stage: None,
        no_armor: (flags & 2) != 0,
        no_power_armor: (flags & 0x100) != 0,
        no_regular_armor: (flags & 0x80) != 0,
        energy: (flags & 4) != 0,
        regular_protection_scale: None,
    }
}

#[cfg(test)]
mod q2_damage_causes_tests {
    use super::*;

    #[test]
    fn classic_roundtrip() {
        assert_eq!(CANONICAL_GRAPPLE, 56);
        let classic = CauseProfile::Classic { game: "base" };
        assert_eq!(native_cause_from_canonical(&classic, 10), Some(NativeCause::Classic { game: "base", value: 10 }));
        assert_eq!(canonical_cause_from_native(&NativeCause::Classic { game: "base", value: 10 }), Some(10));
        assert_eq!(canonical_cause_from_native(&NativeCause::Classic { game: "ctf", value: 34 }), Some(56));
        assert_eq!(native_cause_from_canonical(&classic, 56), None);
    }

    #[test]
    fn rerelease_roundtrip() {
        let rerelease = CauseProfile::Rerelease { no_point_loss: false };
        assert_eq!(
            canonical_cause_from_native(&NativeCause::Rerelease { id: 22, friendly_fire: false, no_point_loss: false }),
            Some(57)
        );
        assert_eq!(
            native_cause_from_canonical(&rerelease, 57),
            Some(NativeCause::Rerelease { id: 22, friendly_fire: false, no_point_loss: false })
        );
        assert_eq!(
            canonical_cause_from_native(&NativeCause::Rerelease { id: 58, friendly_fire: false, no_point_loss: false }),
            Some(58)
        );
        assert_eq!(
            canonical_cause_from_native(&NativeCause::Rerelease { id: 20, friendly_fire: true, no_point_loss: false }),
            Some(20 + FRIENDLY_FIRE)
        );
        assert_eq!(canonical_cause_from_native(&NativeCause::Rerelease { id: 59, friendly_fire: false, no_point_loss: false }), None);
    }

    #[test]
    fn armor_bits() {
        assert_eq!(q2_native_armor_flags(2 | 0x100 | 0x80 | 4), (true, true, true, true));
        assert_eq!(q2_native_armor_flags(0), (false, false, false, false));
    }
}
