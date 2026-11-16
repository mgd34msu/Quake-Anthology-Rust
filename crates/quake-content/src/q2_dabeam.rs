// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 dabeam beam. Port of
//! `src/content/q2/missionpacks/monsters/dabeam.ts`
//! (`beamHit` / `freeBeam` / `monsterDabeam` + `monsterDabeamCallbacks`).
//!
//! HOST REMAINDER (documented, not faked): world trace,
//! `game.create` / `game.move` / `game.schedule` / `game.remove`,
//! combat `damage` / `setHealth`, and `emit` stay host-bound.
//! Every function below is a pure decision/spec kernel the host
//! calls around one `beamHit` iteration or one `monsterDabeam`
//! spawn; it never invents a trace result or a spawned entity.

use crate::q2_missionpack_state::{vec_add, vec_scale, vec_subtract};
use crate::q2_rerelease_common::native_forward;

/// Dabeam trace reach.
pub const DABEAM_RANGE: f64 = 2048.0;

/// Beam render flags.
pub const DABEAM_RENDER_FLAGS: i32 = 160;

/// Beam think interval seconds.
pub const DABEAM_THINK: f64 = 0.1;

/// Trace mask for the beam.
pub const DABEAM_MASK: i32 = 1 | 0x2000000 | 0x4000000;

/// Damage flag.
pub const DABEAM_DAMAGE_FLAG: i32 = 4;

/// First-frame spark count.
pub const DABEAM_SPARK_COUNT: i32 = 10;

/// Dabeam classname.
pub const DABEAM_CLASS: &str = "dabeam";

/// Live beam width (`beam` emit + `frame`).
pub const DABEAM_WIDTH: f64 = 2.0;
/// `beamHit` free schedule (`game.schedule(entity, 0.1, freeBeam)`).
pub const DABEAM_FREE: f64 = 0.1;
/// First-frame spark bit (`spawnflags & 0x80000000`).
pub const DABEAM_SPARK_BIT: i32 = 0x80000000u32 as i32;
/// Active bit set at spawn (`spawnflags |= 0x80000001`).
pub const DABEAM_SPAWN_BITS: i32 = 0x80000001u32 as i32;
/// Medic jitter (`sin(now) * 8` on x).
pub const DABEAM_MEDIC_JITTER: f64 = 8.0;
/// Dabeam skins: medic `0xf3f3f1f1`, normal `0xf2f2f0f0`.
pub const DABEAM_SKIN_MEDIC: u32 = 0xf3f3f1f1;
pub const DABEAM_SKIN: u32 = 0xf2f2f0f0;
/// Dabeam bounds half-extent (8).
pub const DABEAM_HALF_EXTENT: f64 = 8.0;
/// `monsterDabeamCallbacks` think names.
pub const DABEAM_HIT: &str = "dabeam_hit";
pub const DABEAM_FREE_THINK: &str = "dabeam_free";
pub const DABEAM_CALLBACKS: &[&str] = &[DABEAM_HIT, DABEAM_FREE_THINK];

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

fn vec_length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn vec_normalize(a: Vec3) -> Vec3 {
    let len = vec_length(a);
    if len == 0.0 {
        a
    } else {
        [a[0] / len, a[1] / len, a[2] / len]
    }
}

/// `beamHit` trace end: `origin + movedir * 2048`.
pub fn dabeam_end(origin: Vec3, movedir: Vec3) -> Vec3 {
    vec_add(origin, vec_scale(movedir, DABEAM_RANGE))
}

/// `beamHit` damage gate: damageable, not laser-immune, no damage-flag
/// bit 4, and not the beam owner.
pub fn beam_hit_damage_gate(
    can_take_damage: bool,
    laser_immune: bool,
    flags: i32,
    actor_eq_owner: bool,
) -> bool {
    can_take_damage && !laser_immune && (flags & DABEAM_DAMAGE_FLAG) == 0 && !actor_eq_owner
}

/// `beamHit` heal gate: negative damage heals a player above 100.
pub fn beam_hit_heal_gate(damage: i32, is_player: bool, health: f64) -> bool {
    damage < 0 && is_player && health > 100.0
}

/// `beamHit` healed health (`setHealth(updated.health + damage)`).
pub fn beam_hit_healed_health(damage: i32, health: f64) -> f64 {
    health + damage as f64
}

/// `beamHit` first-frame spark gate (`spawnflags & 0x80000000`).
pub fn beam_hit_spark_needed(spawnflags: i32) -> bool {
    (spawnflags & DABEAM_SPARK_BIT) != 0
}

/// `beamHit` spark clears the bit (`spawnflags &= ~0x80000000`).
pub fn beam_hit_cleared_spawnflags(spawnflags: i32) -> i32 {
    spawnflags & !DABEAM_SPARK_BIT
}

/// `beamHit` loop continues only through monsters/players; anything else
/// sparks (once) and breaks.
pub fn beam_hit_continues(is_monster: bool, is_player: bool) -> bool {
    is_monster || is_player
}

/// Dabeam spawn skin: medic white vs normal.
pub fn dabeam_skin(medic: bool) -> u32 {
    if medic {
        DABEAM_SKIN_MEDIC
    } else {
        DABEAM_SKIN
    }
}

/// Dabeam target center (`origin + (min + max) * 0.5`).
pub fn dabeam_target_center(origin: Vec3, min: Vec3, max: Vec3) -> Vec3 {
    vec_add(origin, vec_scale(vec_add(min, max), 0.5))
}

/// Dabeam medic aim point (`x + sin(now) * 8`).
pub fn dabeam_medic_point(point: Vec3, now: f64) -> Vec3 {
    [point[0] + now.sin() * DABEAM_MEDIC_JITTER, point[1], point[2]]
}

/// Dabeam spawn fields (`monsterDabeam`): the host stamps these on
/// `game.create("dabeam")` before moving/scheduling `beamHit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamSpawn {
    pub damage: i32,
    pub render_flags: i32,
    pub frame: i32,
    pub skin: u32,
    pub movedir: Vec3,
    pub spawnflags: i32,
    pub half_extent: f64,
    pub schedule: f64,
}

/// Port of `monsterDabeam` field setup. `enemy_center` is the target
/// body center when a target body exists; `angles` are the spawn angles
/// (used via the native forward when there is no body).
pub fn monster_dabeam(
    damage: i32,
    medic: bool,
    origin: Vec3,
    enemy_center: Option<Vec3>,
    angles: Vec3,
    now: f64,
) -> DabeamSpawn {
    let movedir = match enemy_center {
        Some(center) => {
            let aim = if medic {
                dabeam_medic_point(center, now)
            } else {
                center
            };
            vec_normalize(vec_subtract(aim, origin))
        }
        None => native_forward(angles[0], angles[1]),
    };
    DabeamSpawn {
        damage,
        render_flags: DABEAM_RENDER_FLAGS,
        frame: 2,
        skin: dabeam_skin(medic),
        movedir,
        spawnflags: DABEAM_SPAWN_BITS,
        half_extent: DABEAM_HALF_EXTENT,
        schedule: DABEAM_THINK,
    }
}

/// `freeBeam` re-emit (`visible: false` over `origin -> pos2`).
pub fn free_beam_color(skin: u32) -> u32 {
    skin
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dabeam_constants() {
        assert_eq!(DABEAM_RANGE, 2048.0);
        assert_eq!(DABEAM_RENDER_FLAGS, 128 | 32);
        assert_eq!(DABEAM_THINK, 0.1);
        assert_eq!(DABEAM_MASK, 1 | 0x2000000 | 0x4000000);
        assert_eq!(DABEAM_CLASS, "dabeam");
    }
}
