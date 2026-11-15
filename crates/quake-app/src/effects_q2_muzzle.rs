// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monster muzzle flash effects.
//! Port of `src/app/bootstrap/effects/q2-muzzle.ts`
//! (`q2MonsterMuzzle`, `q2MonsterMuzzles`): color/particle admissions from
//! `cl_fx.c` `CL_ParseMuzzleFlash2`, with the rerelease flash remap.

/// Muzzle effect admission for one flash id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterMuzzle {
    pub color: (f32, f32, f32),
    pub particles: bool,
    pub smoke: bool,
    pub radius: i32,
    pub mask: i32,
}

const fn muzzle(color: (f32, f32, f32), particles: bool, smoke: bool, radius: i32, mask: i32) -> MonsterMuzzle {
    MonsterMuzzle { color, particles, smoke, radius, mask }
}

/// Rerelease flash remapped to its classic effect id.
fn rerelease_remap(flash: i32) -> i32 {
    match flash {
        232..=239 | 260 => 26,
        251 => 39,
        252 => 41,
        253 => 43,
        256..=259 => 53,
        263 => 62,
        74 => 58,
        134 => 58,
        _ => flash,
    }
}

/// `q2MonsterMuzzle`.
pub fn q2_monster_muzzle(flash: i32, rerelease: bool) -> Option<MonsterMuzzle> {
    let flash = if rerelease { rerelease_remap(flash) } else { flash };
    Some(match flash {
        4..=22 | 26..=38 | 43..=52 | 63..=69 | 73..=77 | 85 | 88 | 91 | 94 | 97 | 100 | 120..=131
        | 133..=139 | 141 | 152 | 153 => muzzle((1.0, 1.0, 0.0), true, true, 200, 31),
        1..=3 | 39 | 40 | 58..=60 | 62 | 82 | 83 | 86 | 89 | 92 | 95 | 98 | 102..=118 | 143 => {
            muzzle((1.0, 1.0, 0.0), false, false, 200, 31)
        }
        41 | 42 | 84 | 87 | 90 | 93 | 96 | 99 => muzzle((1.0, 1.0, 0.0), false, true, 200, 31),
        23..=25 | 57 | 70..=72 | 78..=81 | 142 | 191 => muzzle((1.0, 0.5, 0.2), false, false, 200, 31),
        53..=56 => muzzle((1.0, 0.5, 0.0), false, false, 200, 31),
        61 | 147 | 150 => muzzle((0.5, 0.5, 1.0), false, false, 200, 31),
        101 | 132 => muzzle((0.5, 1.0, 0.5), false, false, 200, 31),
        144..=146 | 149 | 156..=190 => muzzle((0.0, 1.0, 0.0), false, false, 200, 31),
        151 | 195..=210 => muzzle((1.0, 1.0, 0.0), false, false, 300, 100),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_machinegun_and_blaster() {
        let gun = q2_monster_muzzle(26, false).unwrap();
        assert_eq!(gun.color, (1.0, 1.0, 0.0));
        assert!(gun.particles && gun.smoke);
        assert_eq!(gun.radius, 200);
        assert_eq!(gun.mask, 31);
        let blaster = q2_monster_muzzle(39, false).unwrap();
        assert!(!blaster.particles && !blaster.smoke);
        let shotgun = q2_monster_muzzle(41, false).unwrap();
        assert!(!shotgun.particles && shotgun.smoke);
    }

    #[test]
    fn colors_and_widow_block() {
        assert_eq!(q2_monster_muzzle(23, false).unwrap().color, (1.0, 0.5, 0.2));
        assert_eq!(q2_monster_muzzle(53, false).unwrap().color, (1.0, 0.5, 0.0));
        assert_eq!(q2_monster_muzzle(61, false).unwrap().color, (0.5, 0.5, 1.0));
        assert_eq!(q2_monster_muzzle(101, false).unwrap().color, (0.5, 1.0, 0.5));
        assert_eq!(q2_monster_muzzle(144, false).unwrap().color, (0.0, 1.0, 0.0));
        let widow = q2_monster_muzzle(200, false).unwrap();
        assert_eq!(widow.radius, 300);
        assert_eq!(widow.mask, 100);
        assert!(q2_monster_muzzle(0, false).is_none());
        assert!(q2_monster_muzzle(999, false).is_none());
    }

    #[test]
    fn rerelease_remap_groups() {
        // 232..259/260 group with classic 26; 74/134 group with classic 58.
        assert_eq!(q2_monster_muzzle(232, true), q2_monster_muzzle(26, false));
        assert_eq!(q2_monster_muzzle(251, true), q2_monster_muzzle(39, false));
        assert_eq!(q2_monster_muzzle(74, true), q2_monster_muzzle(58, false));
        assert_eq!(q2_monster_muzzle(134, true), q2_monster_muzzle(58, false));
        // Rerelease identity outside the remap.
        assert_eq!(q2_monster_muzzle(26, true), q2_monster_muzzle(26, false));
    }
}
