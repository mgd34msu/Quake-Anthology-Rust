// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease spawn-placement + beam. Pure core of
//! `src/content/q2/rerelease/monsters/spawn-placement.ts` and
//! `src/content/q2/rerelease/monsters/beam.ts`
//! (`updateMonsterBeam` / `freeMonsterBeam` / `fireMonsterBeam`).
//!
//! HOST REMAINDER (documented, not faked): world trace,
//! `game.create` / `game.move` / `game.schedule` / `game.remove`,
//! combat `damage` / `setHealth`, and `emit` stay host-bound.
//! Every function below is a pure think decision/spec kernel the
//! host calls; it never invents a trace result.
//!
//! The beam has no `touch`: `fireMonsterBeam` stamps
//! `beam.postthink = update` and drives the damage pass inline, so
//! the touch table stays empty (see [`BEAM_TOUCH`]).

use crate::q2_missionpack_state::{vec_add, vec_scale};

/// Spawn drop length (256); startsolid nudges up 1 first.
pub const SPAWN_DROP: f64 = 256.0;
pub const SPAWN_START_LIFT: f64 = 1.0;
/// Ground spawn probe depth (36) and corner z tolerance (18).
pub const GROUND_PROBE: f64 = 36.0;
pub const GROUND_TOLERANCE: f64 = 18.0;
/// Ground corner depth below bottom (1).
pub const GROUND_CORNER: f64 = 1.0;

/// Beam length (2048) and trace mask.
pub const BEAM_LENGTH: f64 = 2048.0;
pub const BEAM_MASK: i32 = 3 | 0x2000000 | 0x4000000 | 0x40000000;
/// Beam exclude cap (16 actors).
pub const BEAM_EXCLUDE_MAX: usize = 16;
/// Beam spark particle count (10).
pub const BEAM_SPARKS: i32 = 10;
/// Beam damage means/mod: 30 / 4.
pub const BEAM_MOD: i32 = 30;
pub const BEAM_MEANS: i32 = 4;
/// Beam width (frame = 2) and render flag (128).
pub const BEAM_WIDTH: f64 = 2.0;
pub const BEAM_FLAGS: i32 = 128;
/// Beam skins: medic 0xf3f3f1f1, normal 0xf2f2f0f0.
pub const BEAM_SKIN_MEDIC: u32 = 0xf3f3f1f1;
pub const BEAM_SKIN: u32 = 0xf2f2f0f0;
/// Beam free schedule (0.2s).
pub const BEAM_FREE: f64 = 0.2;

/// Beam skin selection: medic white vs normal.
pub fn beam_skin(medic: bool) -> u32 {
    if medic {
        BEAM_SKIN_MEDIC
    } else {
        BEAM_SKIN
    }
}

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Beam think callbacks (`{ think: { beam_think: freeMonsterBeam } }`
/// plus the `postthink` update stamped at fire).
pub const BEAM_THINK: &str = "beam_think";
pub const BEAM_POSTTHINK: &str = "updateMonsterBeam";
pub const BEAM_THINK_CALLBACKS: &[&str] = &[BEAM_THINK, BEAM_POSTTHINK];
/// Beam touch callbacks: none (damage runs inline, not on touch).
pub const BEAM_TOUCH: &[&str] = &[];
/// Beam loop sound (`beam.sound = "misc/lasfly.wav"`).
pub const BEAM_SOUND: &str = "misc/lasfly.wav";
/// Beam spark effect (`q2:laser-sparks`, count 10).
pub const BEAM_SPARK_EFFECT: &str = "q2:laser-sparks";

/// `updateMonsterBeam` trace end: `start + movedir * 2048`.
pub fn beam_end(start: Vec3, movedir: Vec3) -> Vec3 {
    vec_add(start, vec_scale(movedir, BEAM_LENGTH))
}

/// `updateMonsterBeam` damage gate: damage pass on, positive beam
/// damage, damageable, not laser-immune, not the beam owner.
pub fn beam_damage_gate(
    damage: bool,
    beam_damage: i32,
    can_take_damage: bool,
    laser_immune: bool,
    owner_eq_target: bool,
) -> bool {
    damage && beam_damage > 0 && can_take_damage && !laser_immune && !owner_eq_target
}

/// `updateMonsterBeam` heal gate: negative beam damage heals below max.
pub fn beam_heal_gate(damage: bool, beam_damage: i32, health: f64, max_health: f64) -> bool {
    damage && beam_damage < 0 && health < max_health
}

/// `updateMonsterBeam` healed health:
/// `min(maxHealth, health - beam.damage)` (beam damage is negative).
pub fn beam_healed_health(beam_damage: i32, health: f64, max_health: f64) -> f64 {
    (health - beam_damage as f64).min(max_health)
}

/// `updateMonsterBeam` endpoint: `trace.end + plane normal` (zero when
/// the contact is not a plane).
pub fn beam_endpoint(trace_end: Vec3, normal: Vec3) -> Vec3 {
    vec_add(trace_end, normal)
}

/// `updateMonsterBeam` loop backing: the trace must have hit an actor
/// and the target must not already be excluded.
pub fn beam_continues(hit_actor: bool, already_excluded: bool) -> bool {
    hit_actor && !already_excluded
}

/// `updateMonsterBeam` non-creature break: anything that is neither a
/// monster nor a player sparks (when damaging) and ends the trace.
pub fn beam_breaks_on_world(is_monster: bool, is_player: bool) -> bool {
    !is_monster && !is_player
}

/// `updateMonsterBeam` exclude cap: once 16 actors are excluded the
/// beam stops extending (checked before pushing).
pub fn beam_exclude_full(exclude_len: usize) -> bool {
    exclude_len >= BEAM_EXCLUDE_MAX
}

/// `freeMonsterBeam` owner slot: secondary owns `beam2`, else `beam`.
pub fn beam_free_slot(secondary: bool) -> &'static str {
    if secondary {
        "beam2"
    } else {
        "beam"
    }
}

/// `freeMonsterBeam` secondary test (`spawnflags & 1`).
pub fn beam_is_secondary(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// `fireMonsterBeam` spawn fields: the host stamps these on
/// `game.create("dabeam")` when the owner slot is empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamFireSpec {
    pub secondary: bool,
    pub frame: i32,
    pub spawnflags: i32,
    pub skin: u32,
    pub render_flags: i32,
    pub sound: &'static str,
    pub schedule: f64,
    pub width: f64,
}

/// Port of `fireMonsterBeam` field setup (before `update` +
/// `updateMonsterBeam(beam, game, true)`).
pub fn fire_monster_beam_spec(medic: bool, secondary: bool) -> BeamFireSpec {
    BeamFireSpec {
        secondary,
        frame: 2,
        spawnflags: if secondary { 1 } else { 0 },
        skin: beam_skin(medic),
        render_flags: BEAM_FLAGS,
        sound: BEAM_SOUND,
        schedule: BEAM_FREE,
        width: BEAM_WIDTH,
    }
}

#[cfg(test)]
mod beam_tests {
    use super::*;

    #[test]
    fn spawn_and_beam() {
        assert_eq!(SPAWN_DROP, 256.0);
        assert_eq!(SPAWN_START_LIFT, 1.0);
        assert_eq!(GROUND_PROBE, 36.0);
        assert_eq!(GROUND_TOLERANCE, 18.0);
        assert_eq!(GROUND_CORNER, 1.0);
        assert_eq!(BEAM_LENGTH, 2048.0);
        assert_eq!(BEAM_MASK, 0x6000003 | 0x40000000);
        assert_eq!(BEAM_EXCLUDE_MAX, 16);
        assert_eq!(BEAM_SPARKS, 10);
        assert_eq!(BEAM_MOD, 30);
        assert_eq!(BEAM_MEANS, 4);
        assert_eq!(BEAM_WIDTH, 2.0);
        assert_eq!(BEAM_FLAGS, 128);
        assert_eq!(beam_skin(true), 0xf3f3f1f1);
        assert_eq!(beam_skin(false), 0xf2f2f0f0);
        assert_eq!(BEAM_FREE, 0.2);
    }
}
