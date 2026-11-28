// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation fields + masks. Pure core of
//! `src/content/q2/foundation/fields.ts`,
//! `monsters/ai.ts`.

/// Entity token limit: classic 128, rerelease 512.
pub fn entity_limit(rerelease: bool) -> usize {
    if rerelease {
        512
    } else {
        128
    }
}
/// Inhibit spawn rule.
pub fn inhibit_spawn(mode: &str, edition: &str, skill: i32, spawnflags: i32) -> bool {
    if mode == "deathmatch" {
        return (spawnflags & 2048) != 0;
    }
    if edition == "rerelease" {
        if mode == "coop" && (spawnflags & 4096) != 0 {
            return true;
        }
        if mode != "coop" && (spawnflags & 16384) != 0 {
            return true;
        }
    }
    let mask = match skill {
        0 => 256,
        1 => 512,
        _ => 1024,
    };
    (spawnflags & mask) != 0
}
/// Movedir sentinels: y -1 -> +z, y -2 -> -z.
pub fn movedir_sentinel(angles: [f64; 3]) -> Option<[f64; 3]> {
    if angles[0] == 0.0 && angles[1] == -1.0 && angles[2] == 0.0 {
        Some([0.0, 0.0, 1.0])
    } else if angles[0] == 0.0 && angles[1] == -2.0 && angles[2] == 0.0 {
        Some([0.0, 0.0, -1.0])
    } else {
        None
    }
}
/// Solid mask: 1|2|0x20000|0x2000000.
pub const MASK_MONSTER_SOLID: i32 = 1 | 2 | 0x20000 | 0x2000000;
/// Shot mask: 1|2|8|16|0x2000000.
pub const MASK_SHOT: i32 = 1 | 2 | 8 | 16 | 0x2000000;
/// Opaque mask: 1|8|16.
pub const MASK_OPAQUE: i32 = 1 | 8 | 16;
/// Water mask: 8|16|32.
pub const MASK_WATER: i32 = 8 | 16 | 32;
/// Notarget flag.
pub const FL_NOTARGET: i32 = 32;
/// Rerelease mask bit.
pub const RERELEASE_MASK: i32 = 0x40000000;
/// `monsterSolidMask`: rerelease adds `RERELEASE_MASK`.
pub fn monster_solid_mask(rerelease: bool) -> i32 {
    MASK_MONSTER_SOLID | if rerelease { RERELEASE_MASK } else { 0 }
}
/// `attackTraceMask`: rerelease adds `RERELEASE_MASK`.
pub fn attack_trace_mask(rerelease: bool) -> i32 {
    MASK_SHOT | if rerelease { RERELEASE_MASK } else { 0 }
}
/// `waterAboveWaistAt`: waterlevel above waist at `point`, probed from
/// the feet (`z + mins_z + 1`) up at rises 0, 26, 48; every probe must
/// carry `MASK_WATER` bits, so an unwatered first probe means none.
pub fn water_above_waist_at(
    point_contents: &dyn Fn([f64; 3]) -> i32,
    point: [f64; 3],
    mins_z: f64,
) -> bool {
    let feet = [point[0], point[1], point[2] + mins_z + 1.0];
    [0.0, 26.0, 48.0]
        .iter()
        .all(|rise| (point_contents([feet[0], feet[1], feet[2] + rise]) & MASK_WATER) != 0)
}

// Rerelease-y.
