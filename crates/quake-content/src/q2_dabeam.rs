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

/// Beam think interval seconds (`200_ms` in Rerelease `g_xatrix_monster.cpp:139`).
pub const DABEAM_THINK: f64 = 0.2;

/// Trace mask for the beam.
pub const DABEAM_MASK: i32 = 1 | 0x2000000 | 0x4000000;

/// Damage flag (target `flags & 4` gate and the `damage` flags arg).
pub const DABEAM_DAMAGE_FLAG: i32 = 4;

/// `damage` means-of-death arg (`game.damage(..., 30, 4)`; knockback
/// is the host's `game.options.skill`, direction `movedir`, point
/// `trace.end`, normal `zero`).
pub const DABEAM_MEANS: i32 = 30;

/// Heal-adjust cap (`updated.health > 100`).
pub const DABEAM_HEAL_CAP: f64 = 100.0;

/// First-frame spark count.
pub const DABEAM_SPARK_COUNT: i32 = 10;

/// First-frame spark effect (`q2:laser-sparks`).
pub const DABEAM_SPARK_EFFECT: &str = "q2:laser-sparks";

/// Beam frame (`beam.frame = 2`).
pub const DABEAM_FRAME: i32 = 2;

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

/// `beamHit` heal gate (classic compat): negative damage heals when below cap or player above 100.
/// For Rerelease `g_xatrix_monster.cpp:50-57` (any entity with `health < max_health`), use [`beam_hit_heal_gate_rerelease`].
pub fn beam_hit_heal_gate(damage: i32, _is_player: bool, health: f64) -> bool {
    damage < 0 && health < DABEAM_HEAL_CAP
}

/// Rerelease `dabeam_pierce_t::hit` healer-ray gate (`g_xatrix_monster.cpp:50-57`):
/// heals any entity (players AND monsters) with `health < max_health`.
pub fn beam_hit_heal_gate_rerelease(damage: i32, health: f64, max_health: f64) -> bool {
    damage < 0 && health < max_health
}

/// `beamHit` healed health (`min(max_health, health - damage)` when `damage < 0`).
pub fn beam_hit_healed_health_clamped(damage: i32, health: f64, max_health: f64) -> f64 {
    (health - damage as f64).min(max_health)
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
    [
        point[0] + now.sin() * DABEAM_MEDIC_JITTER,
        point[1],
        point[2],
    ]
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
        frame: DABEAM_FRAME,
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

// ---------------------------------------------------------------------------
// `beamHit` loop completion: the multi-step driver.
//
// The host runs the world traces one step at a time (request:
// `start` chained from the beam origin through each `trace.end`,
// fixed `end = origin + movedir * 2048`, `bounds: null`, `ignore`
// chained from the beam itself through each hit actor, mask
// [`DABEAM_MASK`]) and hands them back in order; this driver threads
// the endpoint, damage/heal-adjust events, the one-time spark and
// the final beam emit exactly as the TS `for(;;)` loop does. It
// never invents a trace.
// ---------------------------------------------------------------------------

/// One `beamHit` trace step (host-supplied world outcome, already
/// collapsed through `traceGroundActor`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamTraceStep {
    /// `traceGroundActor(trace, game)`: actor hit passes through, a
    /// world hit resolves to the world actor, anything else is
    /// `None` and breaks the loop before any damage.
    pub actor: Option<u32>,
    /// `trace.end` (the running endpoint; no normal offset).
    pub end: Vec3,
    /// `trace.contact.kind === "plane"` (spark direction only).
    pub contact_is_plane: bool,
    /// Plane normal when `contact_is_plane` (spark direction only).
    pub normal: Vec3,
    /// `combat?.canTakeDamage === true` (null combat reads false).
    pub can_take_damage: bool,
    /// `entity?.laserImmune === true` (null entity reads false).
    pub laser_immune: bool,
    /// `entity?.flags ?? 0` (null entity reads 0).
    pub flags: i32,
    /// `actor !== entity.owner` inverted: the hit actor is the beam
    /// owner (TS compares `ActorId` references).
    pub actor_eq_owner: bool,
    /// Post-damage re-read present (`updated !== null`).
    pub has_updated: bool,
    /// `updated.health`, read after any damage this step.
    pub updated_health: f64,
    /// `game.host.actors.resolveOwned(actor)` for the heal adjust.
    pub owned: Option<u32>,
    /// `game.host.isMonster(actor)` / `isPlayer(actor)`.
    pub is_monster: bool,
    pub is_player: bool,
}

/// One damage event (host calls `game.damage(target, beam, owner,
/// beam.damage, skill, movedir, end, zero, 30, 4)`; see
/// [`DABEAM_MEANS`]). Fires for negative beam damage too: the TS
/// gate has no sign check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamDamageEvent {
    pub target: u32,
    pub end: Vec3,
}

/// One heal-adjust event (host calls `setHealth(owned, health)`);
/// `target` is the resolved owned actor, not the raw hit actor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamHealEvent {
    pub target: u32,
    pub healed_health: f64,
}

/// Spark emit spec (`{ kind: "effect", effect: "q2:laser-sparks",
/// origin, direction, count: 10, color: skin & 255 }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamSparkEmit {
    pub origin: Vec3,
    pub direction: Vec3,
    pub count: i32,
    pub color: u32,
}

/// Beam emit spec (`{ kind: "beam", actor, start, end, width: 2,
/// color: skin, visible }`; the host supplies its beam actor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamBeamEmit {
    pub start: Vec3,
    pub end: Vec3,
    pub width: f64,
    pub color: u32,
    pub visible: bool,
}

/// `beamHit` loop result: final endpoint (`entity.pos2`),
/// damage/heal-adjust events in trace order, the one-time spark (if
/// it fired) and the beam `spawnflags` after its possible clear.
/// The host then emits [`dabeam_beam_emit`] visible over
/// `origin -> endpoint`, stamps `pos2` and schedules `freeBeam` in
/// [`DABEAM_FREE`] seconds ([`DABEAM_FREE_THINK`]).
#[derive(Clone, Debug, PartialEq)]
pub struct DabeamHitResult {
    pub endpoint: Vec3,
    pub damaged: Vec<DabeamDamageEvent>,
    pub healed: Vec<DabeamHealEvent>,
    pub spark: Option<DabeamSparkEmit>,
    pub spawnflags: i32,
}

/// Spark color (`entity.skin & 255`).
pub fn dabeam_spark_color(skin: u32) -> u32 {
    skin & 255
}

/// Spark direction: the plane normal, or `zero` for other contacts.
pub fn dabeam_spark_direction(contact_is_plane: bool, normal: Vec3) -> Vec3 {
    if contact_is_plane {
        normal
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// `beamHit` driver: iterates `steps` like the TS `for(;;)` loop
/// (`origin`/`movedir` fix the trace end, `damage` is
/// `entity.damage`, `skin`/`spawnflags` the beam's live fields).
/// Each step sets the endpoint first, then applies the damage gate,
/// the heal adjust and the non-creature spark/break; a monster or
/// player step chains through (`ignore`/`start` advance host-side).
/// An empty step list leaves `endpoint = origin + movedir * 2048`.
pub fn beam_hit_loop(
    origin: Vec3,
    movedir: Vec3,
    damage: i32,
    skin: u32,
    spawnflags: i32,
    steps: &[DabeamTraceStep],
) -> DabeamHitResult {
    let mut endpoint = dabeam_end(origin, movedir);
    let mut damaged = Vec::new();
    let mut healed = Vec::new();
    let mut spark = None;
    let mut spawnflags = spawnflags;
    for step in steps {
        endpoint = step.end;
        let Some(actor) = step.actor else {
            break;
        };
        if beam_hit_damage_gate(
            step.can_take_damage,
            step.laser_immune,
            step.flags,
            step.actor_eq_owner,
        ) {
            damaged.push(DabeamDamageEvent {
                target: actor,
                end: step.end,
            });
        }
        if step.has_updated && beam_hit_heal_gate(damage, step.is_player, step.updated_health) {
            if let Some(owned) = step.owned {
                healed.push(DabeamHealEvent {
                    target: owned,
                    healed_health: beam_hit_healed_health(damage, step.updated_health),
                });
            }
        }
        if !beam_hit_continues(step.is_monster, step.is_player) {
            if beam_hit_spark_needed(spawnflags) {
                spawnflags = beam_hit_cleared_spawnflags(spawnflags);
                spark = Some(DabeamSparkEmit {
                    origin: step.end,
                    direction: dabeam_spark_direction(step.contact_is_plane, step.normal),
                    count: DABEAM_SPARK_COUNT,
                    color: dabeam_spark_color(skin),
                });
            }
            break;
        }
    }
    DabeamHitResult {
        endpoint,
        damaged,
        healed,
        spark,
        spawnflags,
    }
}

/// Beam emit over `start -> end` at width [`DABEAM_WIDTH`] in the
/// full beam `skin` (the spark emit masks to `skin & 255` instead).
pub fn dabeam_beam_emit(start: Vec3, end: Vec3, skin: u32, visible: bool) -> DabeamBeamEmit {
    DabeamBeamEmit {
        start,
        end,
        width: DABEAM_WIDTH,
        color: skin,
        visible,
    }
}

/// `freeBeam` outcome: the hidden beam emit over the live body
/// `origin -> pos2`. The host emits it, then removes the beam
/// (`game.remove(entity)`).
pub fn free_beam_spec(origin: Vec3, pos2: Vec3, skin: u32) -> DabeamBeamEmit {
    dabeam_beam_emit(origin, pos2, skin, false)
}

/// `monsterDabeam` full sequence spec (host order: register
/// [`DABEAM_CALLBACKS`], `create("dabeam")`, stamp owner/enemy plus
/// the [`DabeamSpawn`] fields, `move` to origin/angles/bounds with
/// `link: false`, stationary, no solid, schedule `beamHit` in
/// [`DABEAM_THINK`] seconds). Owner/enemy ids stay host-stamped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamSpawnSequence {
    pub spawn: DabeamSpawn,
    pub classname: &'static str,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub link: bool,
    pub motion: &'static str,
    pub solid: &'static str,
    pub think: &'static str,
}

/// `monsterDabeam` sequence for one spawn (field setup via
/// [`monster_dabeam`]; bounds are the `±8` box).
pub fn monster_dabeam_sequence(
    damage: i32,
    medic: bool,
    origin: Vec3,
    enemy_center: Option<Vec3>,
    angles: Vec3,
    now: f64,
) -> DabeamSpawnSequence {
    DabeamSpawnSequence {
        spawn: monster_dabeam(damage, medic, origin, enemy_center, angles, now),
        classname: DABEAM_CLASS,
        bounds_min: [
            -DABEAM_HALF_EXTENT,
            -DABEAM_HALF_EXTENT,
            -DABEAM_HALF_EXTENT,
        ],
        bounds_max: [DABEAM_HALF_EXTENT, DABEAM_HALF_EXTENT, DABEAM_HALF_EXTENT],
        link: false,
        motion: "stationary",
        solid: "none",
        think: DABEAM_HIT,
    }
}

// ---------------------------------------------------------------------------
// Live layer (beamHit / freeBeam / monsterDabeam over DabeamLiveHost).
//
// Port of TS `beamHit` / `freeBeam` / `monsterDabeam` + `monsterDabeamCallbacks`
// live host mutations. Pure kernels above stay the decision core; this layer
// threads the host seams exactly as TS defines (`create`/`move`/`schedule`/
// `damage`/`emit`/`remove`, trace loop, spark first-frame, heal adjust).
// Host remainder (world trace, combat tables, body tables) stays behind the
// trait seam; the host implements `DabeamLiveHost` and owns execution.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamBodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamCombatState {
    pub can_take_damage: bool,
    pub health: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DabeamRawTrace {
    pub end: Vec3,
    pub hit_actor: Option<u32>,
    pub hit_world: bool,
    pub contact_is_plane: bool,
    pub normal: Vec3,
}

pub fn trace_ground_actor(raw: &DabeamRawTrace, host: &dyn DabeamLiveHost) -> Option<u32> {
    if let Some(a) = raw.hit_actor {
        Some(a)
    } else if raw.hit_world {
        Some(host.world_actor())
    } else {
        None
    }
}

pub trait DabeamLiveHost {
    fn now(&self) -> f64 {
        0.0
    }
    fn skill(&self) -> i32 {
        1
    }
    fn world_actor(&self) -> u32 {
        0
    }
    fn is_player(&self, _a: u32) -> bool {
        false
    }
    fn is_monster(&self, _a: u32) -> bool {
        false
    }
    fn combat_read(&self, _a: u32) -> Option<DabeamCombatState> {
        None
    }
    fn max_health(&self, _a: u32) -> f64 {
        DABEAM_HEAL_CAP
    }
    fn laser_immune(&self, _a: u32) -> bool {
        false
    }
    fn flags(&self, _a: u32) -> i32 {
        0
    }
    fn resolve_owned(&self, _a: u32) -> Option<u32> {
        None
    }
    fn body_origin(&self, _a: u32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    fn target_body(&self, _a: u32) -> Option<DabeamBodyState> {
        None
    }
    fn owner(&self, _a: u32) -> Option<u32> {
        None
    }
    fn damage_field(&self, _a: u32) -> i32 {
        0
    }
    fn skin(&self, _a: u32) -> u32 {
        0
    }
    fn movedir(&self, _a: u32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    fn spawnflags(&self, _a: u32) -> i32 {
        0
    }
    fn pos2(&self, _a: u32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    fn set_owner(&mut self, _a: u32, _o: Option<u32>) {}
    fn set_enemy(&mut self, _a: u32, _e: Option<u32>) {}
    fn set_damage(&mut self, _a: u32, _d: i32) {}
    fn set_skin(&mut self, _a: u32, _s: u32) {}
    fn set_frame(&mut self, _a: u32, _f: i32) {}
    fn set_render_flags(&mut self, _a: u32, _f: i32) {}
    fn set_movedir(&mut self, _a: u32, _m: Vec3) {}
    fn set_spawnflags(&mut self, _a: u32, _f: i32) {}
    fn set_pos2(&mut self, _a: u32, _p: Vec3) {}
    fn trace(&self, _s: Vec3, end: Vec3, _i: u32, _m: i32) -> DabeamRawTrace {
        DabeamRawTrace {
            end,
            hit_actor: None,
            hit_world: false,
            contact_is_plane: false,
            normal: [0.0, 0.0, 0.0],
        }
    }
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
        _mod: i32,
        _fl: i32,
    ) {
    }
    fn set_health(&mut self, _a: u32, _h: f64) {}
    fn emit_beam(&mut self, _a: u32, _s: Vec3, _e: Vec3, _w: f64, _c: u32, _v: bool) {}
    fn emit_spark(&mut self, _o: Vec3, _d: Vec3, _cnt: i32, _c: u32) {}
    fn create(&mut self, _c: &str) -> Option<u32> {
        None
    }
    fn remove(&mut self, _a: u32) {}
    fn schedule(&mut self, _a: u32, _d: f64, _t: &str) {}
    fn move_beam(&mut self, _a: u32, _o: Vec3, _ang: Vec3, _mn: Vec3, _mx: Vec3) {}
    fn set_motion(&mut self, _a: u32, _k: &str) {}
    fn set_solid(&mut self, _a: u32, _s: &str) {}
    fn register_callbacks(&mut self) {}
}

pub struct DabeamLive;

impl DabeamLive {
    pub fn beam_hit(beam: u32, host: &mut dyn DabeamLiveHost) {
        let origin = host.body_origin(beam);
        let movedir = host.movedir(beam);
        let end = dabeam_end(origin, movedir);
        let mut start = origin;
        let mut ignore = beam;
        let mut endpoint;
        let mut spawnflags = host.spawnflags(beam);
        let skin = host.skin(beam);
        let owner = host.owner(beam);
        let damage = host.damage_field(beam);
        loop {
            let raw = host.trace(start, end, ignore, DABEAM_MASK);
            endpoint = raw.end;
            let Some(actor) = trace_ground_actor(&raw, host) else {
                break;
            };
            let can_take = host
                .combat_read(actor)
                .map(|c| c.can_take_damage)
                .unwrap_or(false);
            let laser = host.laser_immune(actor);
            let flags = host.flags(actor);
            if beam_hit_damage_gate(can_take, laser, flags, owner == Some(actor)) {
                host.deal_damage(
                    actor,
                    beam,
                    owner,
                    damage,
                    host.skill(),
                    movedir,
                    raw.end,
                    [0.0, 0.0, 0.0],
                    DABEAM_MEANS,
                    DABEAM_DAMAGE_FLAG,
                );
            }
            if let Some(upd) = host.combat_read(actor) {
                let max_hp = host.max_health(actor);
                if beam_hit_heal_gate_rerelease(damage, upd.health, max_hp) {
                    if let Some(owned) = host.resolve_owned(actor) {
                        host.set_health(
                            owned,
                            beam_hit_healed_health_clamped(damage, upd.health, max_hp),
                        );
                    }
                }
            }
            if !beam_hit_continues(host.is_monster(actor), host.is_player(actor)) {
                if beam_hit_spark_needed(spawnflags) {
                    spawnflags = beam_hit_cleared_spawnflags(spawnflags);
                    host.set_spawnflags(beam, spawnflags);
                    host.emit_spark(
                        raw.end,
                        dabeam_spark_direction(raw.contact_is_plane, raw.normal),
                        DABEAM_SPARK_COUNT,
                        dabeam_spark_color(skin),
                    );
                }
                break;
            }
            ignore = actor;
            start = raw.end;
        }
        host.emit_beam(beam, origin, endpoint, DABEAM_WIDTH, skin, true);
        host.set_pos2(beam, endpoint);
        host.schedule(beam, DABEAM_FREE, DABEAM_FREE_THINK);
    }

    pub fn free_beam(beam: u32, host: &mut dyn DabeamLiveHost) {
        let origin = host.body_origin(beam);
        let pos2 = host.pos2(beam);
        let skin = host.skin(beam);
        host.emit_beam(beam, origin, pos2, DABEAM_WIDTH, skin, false);
        host.remove(beam);
    }

    pub fn monster_dabeam(
        owner: u32,
        host: &mut dyn DabeamLiveHost,
        target: Option<u32>,
        origin: Vec3,
        angles: Vec3,
        damage: i32,
        medic: bool,
    ) -> Option<u32> {
        host.register_callbacks();
        let beam = host.create(DABEAM_CLASS)?;
        host.set_owner(beam, Some(owner));
        host.set_enemy(beam, target);
        host.set_damage(beam, damage);
        host.set_render_flags(beam, DABEAM_RENDER_FLAGS);
        host.set_frame(beam, DABEAM_FRAME);
        host.set_skin(beam, dabeam_skin(medic));
        let movedir = match target.and_then(|t| host.target_body(t)) {
            Some(body) => {
                let center = dabeam_target_center(body.origin, body.bounds_min, body.bounds_max);
                let aim = if medic {
                    dabeam_medic_point(center, host.now())
                } else {
                    center
                };
                vec_normalize(vec_subtract(aim, origin))
            }
            None => native_forward(angles[0], angles[1]),
        };
        host.set_movedir(beam, movedir);
        let cur = host.spawnflags(beam);
        host.set_spawnflags(beam, cur | DABEAM_SPAWN_BITS);
        let h = DABEAM_HALF_EXTENT;
        host.move_beam(beam, origin, angles, [-h, -h, -h], [h, h, h]);
        host.set_motion(beam, "stationary");
        host.set_solid(beam, "none");
        host.schedule(beam, DABEAM_THINK, DABEAM_HIT);
        Some(beam)
    }

    pub fn register(host: &mut dyn DabeamLiveHost) {
        host.register_callbacks();
    }
}

pub fn beam_hit(beam: u32, host: &mut dyn DabeamLiveHost) {
    DabeamLive::beam_hit(beam, host);
}

pub fn free_beam(beam: u32, host: &mut dyn DabeamLiveHost) {
    DabeamLive::free_beam(beam, host);
}

pub fn monster_dabeam_spawn(
    owner: u32,
    host: &mut dyn DabeamLiveHost,
    target: Option<u32>,
    origin: Vec3,
    angles: Vec3,
    damage: i32,
    medic: bool,
) -> Option<u32> {
    DabeamLive::monster_dabeam(owner, host, target, origin, angles, damage, medic)
}

pub fn is_dabeam_think(name: &str) -> bool {
    DABEAM_CALLBACKS.contains(&name)
}
