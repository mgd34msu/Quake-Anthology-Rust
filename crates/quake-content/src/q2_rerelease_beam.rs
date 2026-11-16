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

// ---------------------------------------------------------------------------
// `updateMonsterBeam` loop completion: the multi-step driver.
//
// The host runs the world traces one step at a time and hands them
// back in order; this driver threads the exclude list, endpoint,
// damage/heal events, sparks and the final beam emit exactly as the
// TS `for(;;)` loop does. It never invents a trace.
// ---------------------------------------------------------------------------

/// One `updateMonsterBeam` trace step (host-supplied world outcome).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamTraceStep {
    /// `trace.hit.kind === "actor"`.
    pub hit_actor: bool,
    /// `trace.hit.actor` when `hit_actor`.
    pub target: Option<u32>,
    /// `trace.end`.
    pub end: Vec3,
    /// Plane normal, or zero when the contact is not a plane.
    pub normal: Vec3,
    /// `combat?.canTakeDamage === true` (damage branch).
    pub can_take_damage: bool,
    /// `entity?.laserImmune === true`.
    pub laser_immune: bool,
    /// `beam.owner?.equals(target) === true`.
    pub owner_eq_target: bool,
    /// `combat` presence for the heal branch (null combat skips heals).
    pub has_combat: bool,
    /// `entity` presence for the heal branch.
    pub has_entity: bool,
    /// `combat.health` (heal branch).
    pub health: f64,
    /// `entity.maxHealth` (heal branch).
    pub max_health: f64,
    /// `game.host.isMonster(target)` / `isPlayer(target)`.
    pub is_monster: bool,
    pub is_player: bool,
}

/// One damage event (host calls `game.damage(..., 30, 4)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamDamageEvent {
    pub target: u32,
    pub end: Vec3,
}

/// One heal event (host calls `setHealth` with [`beam_healed_health`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamHealEvent {
    pub target: u32,
    pub healed_health: f64,
}

/// Beam emit spec (`{ kind: "beam", actor, start, end, width, color,
/// visible }`); sparks follow the same shape host-side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamEmit {
    pub start: Vec3,
    pub end: Vec3,
    pub width: f64,
    pub color: u32,
    pub visible: bool,
}

/// `updateMonsterBeam` loop result: final endpoint (`beam.pos2`),
/// damage/heal events in trace order, whether sparks fired, and the
/// excluded actors after the loop.
#[derive(Clone, Debug, PartialEq)]
pub struct BeamLoopResult {
    pub endpoint: Vec3,
    pub damaged: Vec<BeamDamageEvent>,
    pub healed: Vec<BeamHealEvent>,
    pub sparked: bool,
    pub exclude: Vec<u32>,
}

/// `updateMonsterBeam` driver: iterates `steps` like the TS
/// `for(;;)` loop (`start`, `movedir`, `beam_damage`, `damage_pass`
/// and the beam skin/width for the emit spec). Each step updates the
/// endpoint first (`end + normal`), then applies the actor breaks.
/// An empty step list leaves `endpoint = start + movedir * 2048`.
pub fn update_monster_beam_loop(
    start: Vec3,
    movedir: Vec3,
    beam_damage: i32,
    damage_pass: bool,
    steps: &[BeamTraceStep],
) -> BeamLoopResult {
    let mut endpoint = beam_end(start, movedir);
    let mut damaged = Vec::new();
    let mut healed = Vec::new();
    let mut sparked = false;
    let mut exclude: Vec<u32> = Vec::new();
    for step in steps {
        endpoint = beam_endpoint(step.end, step.normal);
        if !step.hit_actor {
            break;
        }
        let Some(target) = step.target else {
            break;
        };
        if exclude.contains(&target) {
            break;
        }
        if beam_damage_gate(
            damage_pass,
            beam_damage,
            step.can_take_damage,
            step.laser_immune,
            step.owner_eq_target,
        ) {
            damaged.push(BeamDamageEvent {
                target,
                end: step.end,
            });
        } else if step.has_combat
            && step.has_entity
            && beam_heal_gate(damage_pass, beam_damage, step.health, step.max_health)
        {
            healed.push(BeamHealEvent {
                target,
                healed_health: beam_healed_health(beam_damage, step.health, step.max_health),
            });
        }
        if beam_breaks_on_world(step.is_monster, step.is_player) {
            if damage_pass {
                sparked = true;
            }
            break;
        }
        if beam_exclude_full(exclude.len()) {
            break;
        }
        exclude.push(target);
    }
    BeamLoopResult {
        endpoint,
        damaged,
        healed,
        sparked,
        exclude,
    }
}

/// Final beam emit (`pos2 = endpoint`, `width = frame`, `visible`).
pub fn beam_emit(start: Vec3, endpoint: Vec3, width: f64, skin: u32, visible: bool) -> BeamEmit {
    BeamEmit {
        start,
        end: endpoint,
        width,
        color: skin,
        visible,
    }
}

/// `freeMonsterBeam` outcome: the owner slot cleared (`beam2` when
/// secondary), the hidden beam emit, and the removal. The host
/// performs the clear/emit/remove.
pub fn free_monster_beam_spec(secondary: bool, start: Vec3, end: Vec3, width: f64, skin: u32) -> (BeamEmit, &'static str) {
    (
        beam_emit(start, end, width, skin, false),
        beam_free_slot(secondary),
    )
}

/// `fireMonsterBeam` full sequence spec (host order: register
/// `beam_think`, reuse or create `dabeam`, stamp fields, stationary,
/// no solid, loop sound, schedule 0.2, `update`, then the damage
/// pass). `reused` reports whether the owner slot already held a beam
/// (then no creation fields apply).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamFireSequence {
    pub reused: bool,
    pub spec: BeamFireSpec,
    pub motion: &'static str,
    pub solid: &'static str,
    pub schedule: f64,
    pub damage_pass: bool,
}

/// `fireMonsterBeam` sequence for a (possibly reused) beam.
pub fn fire_monster_beam_sequence(medic: bool, secondary: bool, reused: bool) -> BeamFireSequence {
    BeamFireSequence {
        reused,
        spec: fire_monster_beam_spec(medic, secondary),
        motion: "stationary",
        solid: "none",
        schedule: BEAM_FREE,
        damage_pass: true,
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
