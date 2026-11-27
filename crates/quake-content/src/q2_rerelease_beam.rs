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
pub fn free_monster_beam_spec(
    secondary: bool,
    start: Vec3,
    end: Vec3,
    width: f64,
    skin: u32,
) -> (BeamEmit, &'static str) {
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

// ---------------------------------------------------------------------------
// Live layer (updateMonsterBeam / freeMonsterBeam / fireMonsterBeam over
// BeamLiveHost). Port of TS `beam.ts` live host mutations. Pure kernels
// above stay the decision core; this layer threads the host seams exactly
// as TS defines (`create`/`motion`/`solid`/`schedule`/`damage`/`emit`/
// `remove`, the trace loop with the exclude list, sparks and the loop
// sound). Host remainder (world trace, combat/entity tables, body tables)
// stays behind the trait seam, following the `q2_dabeam::DabeamLive`
// precedent; the host implements `BeamLiveHost` and owns execution.
//
// Semantics note on `deal_damage`: TS `game.damage` is
// `(target, inflictor, attacker, amount, knockback, direction, point,
// normal, meansOfDeath, flags?)` and the beam call passes
// `(..., trace.end, zero, 30, 4)`, i.e. meansOfDeath = 30, flags = 4.
// The kernel constants carry those values positionally (`BEAM_MOD` = 30,
// `BEAM_MEANS` = 4); the trait names the parameters after the TS
// signature.
// ---------------------------------------------------------------------------

/// Beam classname (`game.create("dabeam")` in `fireMonsterBeam`).
pub const BEAM_CLASS: &str = "dabeam";

/// Beam combat state (`combat?.canTakeDamage`, `combat.health`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamCombatState {
    pub can_take_damage: bool,
    pub health: f64,
}

/// Beam entity state (`entity?.laserImmune`, `entity.maxHealth`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamEntityState {
    pub laser_immune: bool,
    pub max_health: f64,
}

/// Raw host trace (`game.host.trace`): end, plane contact, actor hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamRawTrace {
    pub end: Vec3,
    /// Plane normal when `contact_is_plane`.
    pub normal: Vec3,
    pub contact_is_plane: bool,
    /// `trace.hit.actor` when `trace.hit.kind === "actor"`.
    pub hit_actor: Option<u32>,
}

pub trait BeamLiveHost {
    /// `game.options.skill` (damage knockback).
    fn skill(&self) -> i32 {
        1
    }
    /// `game.body(beam).origin`.
    fn body_origin(&self, _a: u32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    /// `beam.movedir`.
    fn movedir(&self, _a: u32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    /// `beam.damage`.
    fn damage_field(&self, _a: u32) -> i32 {
        0
    }
    /// `beam.skin`.
    fn skin(&self, _a: u32) -> u32 {
        0
    }
    /// `beam.frame` (beam emit width).
    fn frame(&self, _a: u32) -> i32 {
        0
    }
    /// `beam.pos2`.
    fn pos2(&self, _a: u32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    /// `beam.spawnflags`.
    fn spawnflags(&self, _a: u32) -> i32 {
        0
    }
    /// `beam.owner` (`game.entity(beam.owner)` nullable).
    fn owner_of(&self, _a: u32) -> Option<u32> {
        None
    }
    /// Whether the actor has a live entity (`game.entity(...) !== null`).
    fn has_entity(&self, _a: u32) -> bool {
        false
    }
    /// Owner slot (`entity.beam` or, when secondary, `entity.beam2`).
    fn beam_slot(&self, _entity: u32, _secondary: bool) -> Option<u32> {
        None
    }
    /// `game.host.combat.read(target)`.
    fn combat_read(&self, _a: u32) -> Option<BeamCombatState> {
        None
    }
    /// `game.entity(target)` combat facts.
    fn entity_read(&self, _a: u32) -> Option<BeamEntityState> {
        None
    }
    /// `game.host.isMonster(target)`.
    fn is_monster(&self, _a: u32) -> bool {
        false
    }
    /// `game.host.isPlayer(target)`.
    fn is_player(&self, _a: u32) -> bool {
        false
    }
    /// `game.host.trace` with the beam ignore and exclude list.
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        ignore: u32,
        exclude: &[u32],
        mask: i32,
    ) -> BeamRawTrace {
        let _ = (start, ignore, exclude, mask);
        BeamRawTrace {
            end,
            normal: [0.0, 0.0, 0.0],
            contact_is_plane: false,
            hit_actor: None,
        }
    }
    /// Stamp the owner slot (`entity.beam`/`entity.beam2`) at creation.
    fn set_beam_slot(&mut self, _entity: u32, _secondary: bool, _beam: u32) {}
    /// Clear the owner slot (`owner.beam`/`owner.beam2 = null`).
    fn clear_beam_slot(&mut self, _entity: u32, _secondary: bool) {}
    fn set_owner(&mut self, _a: u32, _o: Option<u32>) {}
    fn set_damage(&mut self, _a: u32, _d: i32) {}
    fn set_frame(&mut self, _a: u32, _f: i32) {}
    fn set_spawnflags(&mut self, _a: u32, _f: i32) {}
    fn set_skin(&mut self, _a: u32, _s: u32) {}
    /// `beam.renderFlags |= 128`.
    fn add_render_flags(&mut self, _a: u32, _f: i32) {}
    /// `beam.postthink = update` (registered think name).
    fn set_postthink(&mut self, _a: u32, _name: &str) {}
    fn set_sound(&mut self, _a: u32, _p: &str) {}
    fn set_pos2(&mut self, _a: u32, _p: Vec3) {}
    fn set_motion(&mut self, _a: u32, _k: &str) {}
    fn set_solid(&mut self, _a: u32, _s: &str) {}
    /// `game.damage(target, inflictor, attacker, amount, knockback,
    /// direction, point, normal, meansOfDeath, flags)`; the beam call
    /// passes meansOfDeath 30 and flags 4.
    fn deal_damage(
        &mut self,
        _t: u32,
        _inf: u32,
        _att: Option<u32>,
        _amt: i32,
        _kb: i32,
        _dir: Vec3,
        _pt: Vec3,
        _n: Vec3,
        _means_of_death: i32,
        _flags: i32,
    ) {
    }
    /// `game.host.combat.setHealth`.
    fn set_health(&mut self, _a: u32, _h: f64) {}
    /// `{ kind: "beam", actor, start, end, width, color, visible }`.
    fn emit_beam(&mut self, _a: u32, _s: Vec3, _e: Vec3, _w: f64, _c: u32, _v: bool) {}
    /// `{ kind: "effect", effect: "q2:laser-sparks", origin,
    /// direction, count, color }`.
    fn emit_spark(&mut self, _o: Vec3, _d: Vec3, _cnt: i32, _c: u32) {}
    /// The `misc/lasfly.wav` loop start (`channel 0, volume 1,
    /// attenuation 1, reliable false, loop "start"`).
    fn emit_loop_sound(&mut self, _a: u32, _o: Vec3, _p: &str) {}
    /// `game.create(classname)`.
    fn create(&mut self, _c: &str) -> Option<u32> {
        None
    }
    /// `game.remove(beam)`.
    fn remove(&mut self, _a: u32) {}
    /// `game.schedule(beam, delay, think)` (think by name).
    fn schedule(&mut self, _a: u32, _d: f64, _t: &str) {}
    /// `game.sourceCallbacks.register` for [`BEAM_THINK_CALLBACKS`].
    fn register_callbacks(&mut self) {}
}

pub struct BeamLive;

impl BeamLive {
    /// `updateMonsterBeam(beam, game, damage)`: the live trace loop
    /// with the exclude list, damage/heal application, sparks, and the
    /// final visible beam emit. Reads damage/skin/frame/owner live
    /// from the beam entity.
    pub fn update_monster_beam(beam: u32, host: &mut dyn BeamLiveHost, damage_pass: bool) {
        let start = host.body_origin(beam);
        let movedir = host.movedir(beam);
        let end = beam_end(start, movedir);
        let beam_damage = host.damage_field(beam);
        let skin = host.skin(beam);
        let width = host.frame(beam) as f64;
        let owner = host.owner_of(beam);
        let mut exclude: Vec<u32> = Vec::new();
        let mut endpoint;
        loop {
            let raw = host.trace(start, end, beam, &exclude, BEAM_MASK);
            let normal = if raw.contact_is_plane {
                raw.normal
            } else {
                [0.0, 0.0, 0.0]
            };
            endpoint = beam_endpoint(raw.end, normal);
            let Some(target) = raw.hit_actor else {
                break;
            };
            if exclude.contains(&target) {
                break;
            }
            let combat = host.combat_read(target);
            let entity = host.entity_read(target);
            let can_take = combat.map(|c| c.can_take_damage).unwrap_or(false);
            let laser_immune = entity.map(|e| e.laser_immune).unwrap_or(false);
            if beam_damage_gate(
                damage_pass,
                beam_damage,
                can_take,
                laser_immune,
                owner == Some(target),
            ) {
                host.deal_damage(
                    target,
                    beam,
                    owner,
                    beam_damage,
                    host.skill(),
                    movedir,
                    raw.end,
                    [0.0, 0.0, 0.0],
                    BEAM_MOD,
                    BEAM_MEANS,
                );
            } else if let (Some(combat), Some(entity)) = (combat, entity) {
                if beam_heal_gate(damage_pass, beam_damage, combat.health, entity.max_health) {
                    host.set_health(
                        target,
                        beam_healed_health(beam_damage, combat.health, entity.max_health),
                    );
                }
            }
            if beam_breaks_on_world(host.is_monster(target), host.is_player(target)) {
                if damage_pass {
                    host.emit_spark(raw.end, normal, BEAM_SPARKS, skin);
                }
                break;
            }
            if beam_exclude_full(exclude.len()) {
                break;
            }
            exclude.push(target);
        }
        host.set_pos2(beam, endpoint);
        host.emit_beam(beam, start, endpoint, width, skin, true);
    }

    /// `freeMonsterBeam(beam, game)`: clear the owner `beam`/`beam2`
    /// slot, emit the hidden beam, remove it.
    pub fn free_monster_beam(beam: u32, host: &mut dyn BeamLiveHost) {
        if let Some(owner_entity) = host.owner_of(beam) {
            if host.has_entity(owner_entity) {
                let secondary = beam_is_secondary(host.spawnflags(beam));
                host.clear_beam_slot(owner_entity, secondary);
            }
        }
        let origin = host.body_origin(beam);
        let end = host.pos2(beam);
        let width = host.frame(beam) as f64;
        let skin = host.skin(beam);
        host.emit_beam(beam, origin, end, width, skin, false);
        host.remove(beam);
    }

    /// `fireMonsterBeam(context, damage, secondary, update)`: register
    /// the `beam_think` callback, reuse or create the `dabeam`, stamp
    /// the creation fields, start the loop sound, schedule
    /// `freeMonsterBeam` in 0.2s, run the species `update` postthink,
    /// then the damage pass. `medic` is `context.state.medic` and
    /// `postthink_name` is the registered think name of `update`.
    pub fn fire_monster_beam(
        entity: u32,
        host: &mut dyn BeamLiveHost,
        damage: i32,
        secondary: bool,
        medic: bool,
        postthink_name: &str,
        update: &dyn Fn(u32, &mut dyn BeamLiveHost),
    ) -> Option<u32> {
        host.register_callbacks();
        let beam = match host.beam_slot(entity, secondary) {
            Some(existing) => existing,
            None => {
                let beam = host.create(BEAM_CLASS)?;
                let spec = fire_monster_beam_spec(medic, secondary);
                host.set_beam_slot(entity, secondary, beam);
                host.set_owner(beam, Some(entity));
                host.set_damage(beam, damage);
                host.set_frame(beam, spec.frame);
                host.set_spawnflags(beam, spec.spawnflags);
                host.set_skin(beam, spec.skin);
                host.add_render_flags(beam, spec.render_flags);
                host.set_postthink(beam, postthink_name);
                host.set_sound(beam, spec.sound);
                host.set_motion(beam, "stationary");
                host.set_solid(beam, "none");
                host.emit_loop_sound(beam, host.body_origin(beam), spec.sound);
                beam
            }
        };
        host.schedule(beam, BEAM_FREE, BEAM_THINK);
        update(beam, &mut *host);
        Self::update_monster_beam(beam, host, true);
        Some(beam)
    }

    /// Register the beam callbacks (`beam_think`).
    pub fn register(host: &mut dyn BeamLiveHost) {
        host.register_callbacks();
    }
}

/// `updateMonsterBeam(beam, game, damage)`.
pub fn update_monster_beam(beam: u32, host: &mut dyn BeamLiveHost, damage_pass: bool) {
    BeamLive::update_monster_beam(beam, host, damage_pass)
}

/// `freeMonsterBeam(beam, game)`.
pub fn free_monster_beam(beam: u32, host: &mut dyn BeamLiveHost) {
    BeamLive::free_monster_beam(beam, host)
}

/// `fireMonsterBeam(context, damage, secondary, update)`.
#[allow(clippy::too_many_arguments)]
pub fn fire_monster_beam(
    entity: u32,
    host: &mut dyn BeamLiveHost,
    damage: i32,
    secondary: bool,
    medic: bool,
    postthink_name: &str,
    update: &dyn Fn(u32, &mut dyn BeamLiveHost),
) -> Option<u32> {
    BeamLive::fire_monster_beam(
        entity,
        host,
        damage,
        secondary,
        medic,
        postthink_name,
        update,
    )
}

/// Whether a think name belongs to the beam callbacks.
pub fn is_beam_think(name: &str) -> bool {
    BEAM_THINK_CALLBACKS.contains(&name)
}
