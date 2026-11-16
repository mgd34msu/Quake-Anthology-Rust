// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 gib kernels and `throwGib`/`throwHead` spawn execution. Pure
//! core of `src/content/q2/foundation/monsters/gibs.ts`, plus the
//! entity-creation plans (`GibCreationPlan`) and the director-seam
//! execution (`throw_gib`/`throw_head` over `Q2GibDirectorHost`) that
//! drive them in TS order.

/// Gib base flag.
pub const GIB_FLAG: i32 = 2048;
/// Gib clip mask.
pub const GIB_CLIP_MASK: i32 = 3;
/// Gib lifetime: 10 + rand*10.
pub const GIB_LIFETIME_BASE: f64 = 10.0;
/// Gib angular speed.
pub const GIB_ANGULAR: f64 = 600.0;
/// Gib velocity clip bounds.
pub const GIB_CLIP_XY: f64 = 300.0;
pub const GIB_CLIP_Z_MIN: f64 = 200.0;
pub const GIB_CLIP_Z_MAX: f64 = 500.0;
/// Gib think/touch/die callback names.
pub const GIB_FREE_CALLBACK: &str = "gib_free";
pub const GIB_THINK_CALLBACK: &str = "gib_think";
pub const GIB_DIE_CALLBACK: &str = "gib_die";
pub const GIB_TOUCH_CALLBACK: &str = "gib_touch";
pub const GIB_TOUCH_UPRIGHT_CALLBACK: &str = "gib_touch_upright";
/// `animateMeat` cadence: 0.1s, final frame 10 delays 8 + rand*10.
pub const GIB_ANIMATE_DELAY: f64 = 0.1;
/// `animateMeat` final frame.
pub const GIB_ANIMATE_FINAL_FRAME: i32 = 10;
/// `animateMeat` final delay base (8 + rand*10).
pub const GIB_ANIMATE_FINAL_BASE: f64 = 8.0;
/// `gibDie` MOD gate: rerelease requires meansOfDeath 20.
pub const GIB_DIE_MOD: i32 = 20;
/// `uprightTouch` floor normal gate (normal.z > 0.7).
pub const GIB_UPRIGHT_NORMAL_Z: f64 = 0.7;
/// `uprightTouch` angle clamp.
pub const GIB_UPRIGHT_CLAMP: f64 = 5.0;
/// `organicTouch` hit sound (`misc/fhit3.wav`, channel 2).
pub const GIB_HIT_SOUND: &str = "misc/fhit3.wav";
/// `organicTouch` meat model that animates on contact.
pub const GIB_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
/// Head model paths used by `throwHead` callers.
pub const GIB_HEAD_MODEL: &str = "models/objects/gibs/head2/tris.md2";
/// Rerelease placement tries.
pub const GIB_PLACE_TRIES: i32 = 3;
/// Rerelease placement contents mask.
pub const GIB_PLACE_MASK: i32 = 3;
/// Rerelease placement contents fatal mask (same as clip mask).
pub const GIB_PLACE_FATAL_MASK: i32 = 3;
/// Rerelease extra gib flags.
pub const GIB_RERELEASE_EXTRA: i32 = (1 << 20) | (1 << 28);
/// Rerelease gib effects.
pub const GIB_EFFECTS: i32 = 2;
/// Rerelease gib render flags: (1<<24)|(1<<13)|(1<<15).
pub const GIB_RENDER_FLAGS: i32 = (1 << 24) | (1 << 13) | (1 << 15);
/// Head clears these attached models.
pub const GIB_HEAD_CLEARED_MODELS: [&str; 3] = ["model2", "model3", "model4"];
/// Head angular: classic y-only spin vs full random spin.
pub const GIB_HEAD_ANGULAR_CLASSIC_FACTOR: f64 = 1.0;
/// Head classic angular y scale 600 range.
pub const GIB_HEAD_ANGULAR_Y: f64 = 600.0;
/// Rerelease gib flag base (2 | (1<<20) | (1<<28) plus GIB_FLAG at spawn).
pub const GIB_RERELEASE_FLAG_BASE: i32 = (1 << 20) | (1 << 28);

/// Gib impulse scale: damage < 50 -> 0.7 else 1.2.
pub fn gib_impulse_scale(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}
/// Metallic velocity factor: 1 else 0.5.
pub fn gib_metallic_factor(metallic: bool) -> f64 {
    if metallic {
        1.0
    } else {
        0.5
    }
}
/// Clip gib velocity.
pub fn gib_clip(velocity: [f64; 3]) -> [f64; 3] {
    [
        velocity[0].clamp(-GIB_CLIP_XY, GIB_CLIP_XY),
        velocity[1].clamp(-GIB_CLIP_XY, GIB_CLIP_XY),
        velocity[2].clamp(GIB_CLIP_Z_MIN, GIB_CLIP_Z_MAX),
    ]
}
/// Gib lifetime.
pub fn gib_lifetime(rand: f64) -> f64 {
    GIB_LIFETIME_BASE + rand * 10.0
}
/// `animateMeat` schedule delay for one tick. `rand` is the host
/// random draw consumed only on the final frame.
pub fn gib_animate_delay(frame: i32, rand: f64) -> f64 {
    if frame == GIB_ANIMATE_FINAL_FRAME {
        GIB_ANIMATE_FINAL_BASE + rand * 10.0
    } else {
        GIB_ANIMATE_DELAY
    }
}
/// `animateMeat` next think: final frame schedules `gib_free`,
/// otherwise `gib_think`.
pub fn gib_animate_next(frame: i32) -> &'static str {
    if frame == GIB_ANIMATE_FINAL_FRAME {
        GIB_FREE_CALLBACK
    } else {
        GIB_THINK_CALLBACK
    }
}
/// `gibDie` removal gate: classic always removes; rerelease removes
/// only for MOD 20 hits.
pub fn gib_die_removes(rerelease: bool, means_of_death: Option<i32>) -> bool {
    if !rerelease {
        true
    } else {
        means_of_death == Some(GIB_DIE_MOD)
    }
}
/// `uprightTouch` gate: contact plane normal z above 0.7.
pub fn gib_upright_gate(normal_z: f64) -> bool {
    normal_z > GIB_UPRIGHT_NORMAL_Z
}
/// `uprightTouch` clamp for x/z angles.
pub fn gib_upright_clamp(angle: f64) -> f64 {
    angle.clamp(-GIB_UPRIGHT_CLAMP, GIB_UPRIGHT_CLAMP)
}
/// `organicTouch` gate: grounded (ground != null) enables the touch.
pub fn gib_organic_grounded(grounded: bool) -> bool {
    grounded
}
/// `organicTouch` meat-model gate.
pub fn gib_organic_animates(model: &str) -> bool {
    model == GIB_MEAT_MODEL
}
/// `throwGib` center: `origin + bounds.min + half`, with a -1 nudge in
/// classic (rerelease uses the exact center).
pub fn gib_center(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    half: [f64; 3],
    rerelease: bool,
) -> [f64; 3] {
    let nudge = if rerelease { 0.0 } else { -1.0 };
    [
        origin[0] + bounds_min[0] + half[0] + nudge,
        origin[1] + bounds_min[1] + half[1] + nudge,
        origin[2] + bounds_min[2] + half[2] + nudge,
    ]
}
/// `throwGib` half extents of the source bounds.
pub fn gib_half_extents(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> [f64; 3] {
    [
        (bounds_max[0] - bounds_min[0]) * 0.5,
        (bounds_max[1] - bounds_min[1]) * 0.5,
        (bounds_max[2] - bounds_min[2]) * 0.5,
    ]
}
/// `throwGib` raw impulse before scaling: (100*crand, 100*crand,
/// 200 + 100*rand).
pub fn gib_impulse_vec(crand_x: f64, crand_y: f64, rand_z: f64) -> [f64; 3] {
    [100.0 * crand_x, 100.0 * crand_y, 200.0 + 100.0 * rand_z]
}
/// `throwGib` velocity: source velocity plus scaled impulse.
pub fn gib_velocity(
    source_velocity: [f64; 3],
    impulse: [f64; 3],
    damage: f64,
    metallic: bool,
) -> [f64; 3] {
    let scale = gib_impulse_scale(damage) * gib_metallic_factor(metallic);
    [
        source_velocity[0] + impulse[0] * scale,
        source_velocity[1] + impulse[1] * scale,
        source_velocity[2] + impulse[2] * scale,
    ]
}
/// `throwGib` maximum placement tries. The TS placement block runs
/// only when `!head || rerelease`: classic heads keep the source
/// origin (0 tries, no placement draws), classic non-heads place
/// once, and rerelease (head or not) retries up to 3 times while
/// `pointContents(origin) & 3 != 0`.
pub fn gib_placement_tries(head: bool, rerelease: bool) -> i32 {
    if head && !rerelease {
        0
    } else if rerelease {
        GIB_PLACE_TRIES
    } else {
        1
    }
}
/// `throwGib` placement failure: rerelease non-head gibs inside
/// contents are removed (null).
pub fn gib_placement_removed(rerelease: bool, head: bool, contents: i32) -> bool {
    rerelease && !head && (contents & GIB_PLACE_FATAL_MASK) != 0
}
/// `throwGib` effects: rerelease 2; classic `(effects | 2) & ~0x4000`.
pub fn gib_effects(rerelease: bool, existing: i32) -> i32 {
    if rerelease {
        GIB_EFFECTS
    } else {
        (existing | 2) & !0x4000
    }
}
/// `throwGib` flags: base 2048 plus rerelease extra bits.
pub fn gib_flags(existing: i32, rerelease: bool) -> i32 {
    let extra = if rerelease { GIB_RERELEASE_EXTRA } else { 0 };
    existing | GIB_FLAG | extra
}
/// `throwGib` server flags: clear bit 4, set bit 2 in rerelease.
pub fn gib_server_flags(existing: i32, rerelease: bool) -> i32 {
    let mut flags = existing & !4;
    if rerelease {
        flags |= 2;
    }
    flags
}
/// `throwGib` clip mask is always 3.
pub fn gib_clip_mask() -> i32 {
    GIB_CLIP_MASK
}
/// `throwGib` touch selection: rerelease -> upright or null; classic
/// metallic -> null, organic -> gib_touch.
pub fn gib_touch(rerelease: bool, upright: bool, metallic: bool) -> Option<&'static str> {
    if rerelease {
        if upright {
            Some(GIB_TOUCH_UPRIGHT_CALLBACK)
        } else {
            None
        }
    } else if metallic {
        None
    } else {
        Some(GIB_TOUCH_CALLBACK)
    }
}
/// `throwGib` solid/motion: always "none" solid; metallic bounces,
/// organic tosses.
pub fn gib_solid() -> &'static str {
    "none"
}
/// `throwGib` motion name.
pub fn gib_motion(metallic: bool) -> &'static str {
    if metallic {
        "bounce"
    } else {
        "toss"
    }
}
/// `throwGib` combat: health 0, mass 0, canTakeDamage true.
pub const GIB_COMBAT_HEALTH: f64 = 0.0;
/// `throwGib` combat mass.
pub const GIB_COMBAT_MASS: i32 = 0;
/// `throwGib` dies with `gibDie`, pain/use cleared.
pub fn gib_die_callback() -> &'static str {
    GIB_DIE_CALLBACK
}
/// `throwGib` options (`Q2GibOptions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GibOptions {
    /// Head reuses the dying actor.
    pub head: bool,
    /// Metallic (bounce, no organic touch).
    pub metallic: bool,
    /// Skinned (inherits the source skin).
    pub skinned: bool,
    /// Upright (rerelease upright touch).
    pub upright: bool,
}
/// `throwGib` vs `throwHead` classnames: rerelease sets "gib".
pub fn gib_classname(rerelease: bool, existing: &str) -> String {
    if rerelease {
        "gib".to_string()
    } else {
        existing.to_string()
    }
}
/// `throwGib` ang velocity for one draw set. Classic heads keep the
/// existing x/z and randomize y; otherwise all axes random 0..600.
pub fn gib_angular_velocity(
    head: bool,
    rerelease: bool,
    existing: [f64; 3],
    crand_y: f64,
    rand: [f64; 3],
) -> [f64; 3] {
    if head && !rerelease {
        [existing[0], crand_y * GIB_HEAD_ANGULAR_Y, existing[2]]
    } else {
        [
            rand[0] * GIB_ANGULAR,
            rand[1] * GIB_ANGULAR,
            rand[2] * GIB_ANGULAR,
        ]
    }
}
/// `throwGib` angles: rerelease random 0..359 per axis; classic keeps
/// the gib's angles.
pub fn gib_angles(rerelease: bool, existing: [f64; 3], rand: [f64; 3]) -> [f64; 3] {
    if rerelease {
        [rand[0] * 359.0, rand[1] * 359.0, rand[2] * 359.0]
    } else {
        existing
    }
}
/// `pointContents` placement gate: `(contents & 3) != 0`.
pub fn gib_contents_solid(contents: i32) -> bool {
    (contents & GIB_PLACE_MASK) != 0
}

// ---------------------------------------------------------------------------
// `throwGib`/`throwHead` spawn execution (`gibs.ts` lines 55-131):
// entity-creation plans built and driven over the director seam.
// Random draws are consumed in TS order: placement crandoms per try
// (skipped for classic heads), impulse (crand, crand, rand), angular
// velocity (1 crand for classic heads, else 3 rands), rerelease
// angles (3 rands), lifetime (1 rand). `pointContents` is probed
// only in rerelease (once per try in the loop condition, short-
// circuited at 3 tries, plus once for the fatal gate after it).
// ---------------------------------------------------------------------------

/// Classname passed to `game.create` for non-head gibs; rerelease
/// also stamps it as the resulting classname.
pub const GIB_CREATE_CLASSNAME: &str = "gib";
/// `throwGib` frame reset.
pub const GIB_FRAME: i32 = 0;
/// `throwGib` oldFrame reset.
pub const GIB_OLD_FRAME: i32 = -1;
/// Classic gib scale (rerelease inherits the source scale).
pub const GIB_CLASSIC_SCALE: f64 = 1.0;
/// Combat-create armor kinds (`regular`/`powered` both "none").
pub const GIB_COMBAT_ARMOR_NONE: &str = "none";
/// Head loop-stop emit fields (`game.host.emit` sound stop).
pub const GIB_LOOP_STOP_PATH: &str = "";
pub const GIB_LOOP_STOP_CHANNEL: i32 = 0;
pub const GIB_LOOP_STOP_VOLUME: f64 = 0.0;
pub const GIB_LOOP_STOP_ATTENUATION: f64 = 1.0;
pub const GIB_LOOP_STOP_ACTION: &str = "stop";
/// `q2GibCallbacks` registration table (`game.sourceCallbacks.register`
/// runs as the first `throwGib` statement).
pub const GIB_THINK_CALLBACKS: [&str; 2] = [GIB_FREE_CALLBACK, GIB_THINK_CALLBACK];
pub const GIB_DIE_CALLBACKS: [&str; 1] = [GIB_DIE_CALLBACK];
pub const GIB_TOUCH_CALLBACKS: [&str; 2] = [GIB_TOUCH_CALLBACK, GIB_TOUCH_UPRIGHT_CALLBACK];

/// `crandom()` (`host.random() * 2 - 1`) for one host draw.
pub fn gib_crandom(random: f64) -> f64 {
    random * 2.0 - 1.0
}

/// Source snapshot: `game.body(self)` reads plus `self.skin`/`self.scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GibSourceSnapshot {
    /// `body.origin` (also the classic-head placement origin and the
    /// loop-stop emit origin).
    pub origin: [f64; 3],
    /// `body.velocity`.
    pub velocity: [f64; 3],
    /// `body.bounds.min`.
    pub bounds_min: [f64; 3],
    /// `body.bounds.max`.
    pub bounds_max: [f64; 3],
    /// `self.skin` (used only when `skinned`).
    pub skin: i32,
    /// `self.scale` (used only in rerelease).
    pub scale: f64,
}

impl Default for GibSourceSnapshot {
    fn default() -> Self {
        Self {
            origin: [0.0, 0.0, 0.0],
            velocity: [0.0, 0.0, 0.0],
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
            skin: 0,
            scale: GIB_CLASSIC_SCALE,
        }
    }
}

/// Gib snapshot taken after create/reuse, before `throwGib` writes:
/// the fresh `create("gib")` entity, or `self` itself for heads.
#[derive(Clone, Debug, PartialEq)]
pub struct GibEntitySnapshot {
    /// Existing classname (kept in classic, overwritten in rerelease).
    pub classname: String,
    /// Existing effects (classic `(effects | 2) & ~0x4000`).
    pub effects: i32,
    /// Existing flags (`flags |= 2048 | extra`).
    pub flags: i32,
    /// Existing server flags (`(serverFlags & ~4) | extra`).
    pub server_flags: i32,
    /// Existing angular velocity (x/z survive for classic heads).
    pub angular_velocity: [f64; 3],
    /// `game.body(gib).angles` (the classic result angles).
    pub angles: [f64; 3],
    /// `game.host.combat.read(gib) !== null`: selects combat
    /// `setTraits` over `create`.
    pub has_combat: bool,
}

impl Default for GibEntitySnapshot {
    fn default() -> Self {
        Self {
            classname: GIB_CREATE_CLASSNAME.to_string(),
            effects: 0,
            flags: 0,
            server_flags: 0,
            angular_velocity: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            has_combat: false,
        }
    }
}

/// Combat step: `combat.create` when the gib has no combat record,
/// otherwise `combat.setTraits({ canTakeDamage: true })`.
#[derive(Clone, Debug, PartialEq)]
pub enum GibCombatPlan {
    /// `combat.create(gib.actor, { ... })`.
    Create {
        health: f64,
        armor_regular: &'static str,
        armor_powered: &'static str,
        mass: i32,
        can_take_damage: bool,
        invulnerable: bool,
        /// TS `team: null`.
        team: Option<u32>,
    },
    /// `combat.setTraits(gib.actor, { canTakeDamage })`.
    SetCanTakeDamage { can_take_damage: bool },
}

/// Head loop-stop emit (`{ kind: "sound", path: "", loop: "stop" }`).
/// The actor is the gib; filled in by the execution seam.
#[derive(Clone, Debug, PartialEq)]
pub struct GibLoopStopPlan {
    /// Source body origin (not the placement origin).
    pub origin: [f64; 3],
    pub path: &'static str,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub reliable: bool,
    pub loop_action: &'static str,
}

/// Full `throwGib` entity-creation plan: every field write and
/// service call of the TS spawn, as one pure value. `throw_gib_plan`
/// returns `None` for the TS `return null` path (rerelease non-head
/// still inside contents after placement); the executor then removes
/// the gib it created and yields no actor.
#[derive(Clone, Debug, PartialEq)]
pub struct GibCreationPlan {
    /// Always true: registration runs before anything else.
    pub register_callbacks: bool,
    /// Head: the gib is the dying actor itself (`gib = self`).
    pub reuse_source: bool,
    /// `game.create(classname)` for non-heads; `None` for heads.
    pub create_classname: Option<&'static str>,
    /// Echoed `Q2GibOptions`.
    pub options: GibOptions,
    /// Edition (`game.options.edition === "rerelease"`).
    pub rerelease: bool,
    /// Placement tries actually consumed (0 for classic heads).
    pub placement_tries: i32,
    /// `gib.model`.
    pub model: String,
    /// Heads clear `model2`/`model3`/`model4` to "".
    pub cleared_models: Option<[&'static str; 3]>,
    /// Heads stop the dying actor's looping sound.
    pub loop_stop: Option<GibLoopStopPlan>,
    /// Resulting classname ("gib" in rerelease, else existing).
    pub classname: String,
    pub frame: i32,
    pub old_frame: i32,
    /// `skinned ? self.skin : 0`.
    pub skin: i32,
    pub effects: i32,
    /// Rerelease only; `None` leaves render flags untouched.
    pub render_flags: Option<i32>,
    pub flags: i32,
    pub server_flags: i32,
    pub clip_mask: i32,
    /// `rerelease ? self.scale : 1`.
    pub scale: f64,
    pub angular_velocity: [f64; 3],
    /// `game.move` origin (placement result).
    pub origin: [f64; 3],
    /// `game.move` velocity (clipped).
    pub velocity: [f64; 3],
    /// `game.move` angles.
    pub angles: [f64; 3],
    /// `game.move` bounds: always zero/zero.
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    /// `game.move` ground: always `None` (TS null).
    pub ground: Option<u32>,
    /// `game.move` link argument: always false.
    pub move_link: bool,
    /// Combat create vs setTraits.
    pub combat: GibCombatPlan,
    /// `gib.die = gibDie`.
    pub die: &'static str,
    /// `gib.pain = null`.
    pub pain: Option<&'static str>,
    /// `gib.use = null`.
    pub use_callback: Option<&'static str>,
    /// Upright/organic touch, or `None` (TS null).
    pub touch: Option<&'static str>,
    /// `game.solid(gib, "none")`.
    pub solid: &'static str,
    /// `game.motion(gib, "bounce" | "toss")`.
    pub motion: &'static str,
    /// `game.schedule` delay (`10 + random * 10`).
    pub schedule_delay: f64,
    /// `game.schedule` think (`freeGib`).
    pub schedule_think: &'static str,
    /// `game.link(gib)`.
    pub link: bool,
    /// `game.show(gib)`.
    pub show: bool,
}

/// Director/world seam for gib spawn execution. Covers the
/// `Q2GameServices` surface `throwGib` touches (`sourceCallbacks.register`,
/// `create`/`remove`/`body`/`move`/`solid`/`motion`/`schedule`/`link`/
/// `show`, `options.edition`) and the `Q2FoundationHost` queries
/// (`random`/`pointContents`/`combat`/`emit`). All methods default
/// to no-ops so existing hosts keep compiling.
pub trait Q2GibDirectorHost {
    fn edition_rerelease(&self) -> bool {
        false
    }
    fn random(&mut self) -> f64 {
        0.5
    }
    /// `crandom()` over this host's random stream.
    fn crandom(&mut self) -> f64 {
        gib_crandom(self.random())
    }
    fn point_contents(&self, _point: [f64; 3]) -> i32 {
        0
    }
    /// `game.sourceCallbacks.register(q2GibCallbacks)`.
    fn register_gib_callbacks(&mut self) {}
    /// `game.create(classname)`; returns the new actor id.
    fn create_gib_entity(&mut self, _classname: &str) -> u32 {
        0
    }
    /// `game.remove(gib)` (placement-failure path).
    fn remove_gib_entity(&mut self, _actor: u32) {}
    /// `game.body(self)` + `self.skin`/`self.scale`.
    fn gib_source_snapshot(&self, _actor: u32) -> GibSourceSnapshot {
        GibSourceSnapshot::default()
    }
    /// Gib entity/body/combat state after create/reuse.
    fn gib_entity_snapshot(&self, _actor: u32) -> GibEntitySnapshot {
        GibEntitySnapshot::default()
    }
    /// Plain field writes: model, cleared attached models, classname,
    /// frame/oldFrame, skin, effects, renderFlags, flags, serverFlags,
    /// clipMask, scale, angularVelocity, die/pain/use/touch.
    fn configure_gib(&mut self, _actor: u32, _plan: &GibCreationPlan) {}
    /// `game.host.emit({ kind: "sound", loop: "stop", ... })` (heads).
    fn emit_gib_loop_stop(&mut self, _actor: u32, _stop: &GibLoopStopPlan) {}
    /// `game.move(gib, { origin, velocity, angles, bounds zero/zero,
    /// ground: null }, false)`.
    fn move_gib(&mut self, _actor: u32, _plan: &GibCreationPlan) {}
    /// `combat.create` / `combat.setTraits` per the plan.
    fn apply_gib_combat(&mut self, _actor: u32, _combat: &GibCombatPlan) {}
    fn solid_gib(&mut self, _actor: u32, _solid: &str) {}
    fn motion_gib(&mut self, _actor: u32, _motion: &str) {}
    fn schedule_gib(&mut self, _actor: u32, _delay: f64, _think: &str) {}
    fn link_gib(&mut self, _actor: u32) {}
    fn show_gib(&mut self, _actor: u32) {}
}

/// Build the `throwGib` creation plan over the director seam. The
/// gib entity must already exist (created, or the source for heads);
/// `gib` is its pre-write snapshot. Returns `None` exactly where TS
/// removes the gib and returns null. Draw order and `pointContents`
/// probing follow TS (see the section note above).
pub fn throw_gib_plan(
    host: &mut dyn Q2GibDirectorHost,
    source: &GibSourceSnapshot,
    gib: &GibEntitySnapshot,
    model: &str,
    damage: f64,
    options: GibOptions,
) -> Option<GibCreationPlan> {
    let rerelease = host.edition_rerelease();
    let half = gib_half_extents(source.bounds_min, source.bounds_max);
    let center = gib_center(source.origin, source.bounds_min, half, rerelease);
    let mut origin = source.origin;
    let mut placement_tries = 0;
    if !options.head || rerelease {
        loop {
            let px = host.crandom();
            let py = host.crandom();
            let pz = host.crandom();
            origin = [
                center[0] + px * half[0],
                center[1] + py * half[1],
                center[2] + pz * half[2],
            ];
            placement_tries += 1;
            if !(rerelease
                && placement_tries < GIB_PLACE_TRIES
                && gib_contents_solid(host.point_contents(origin)))
            {
                break;
            }
        }
        if rerelease && gib_contents_solid(host.point_contents(origin)) && !options.head {
            return None;
        }
    }
    let impulse_x = host.crandom();
    let impulse_y = host.crandom();
    let impulse_rand_z = host.random();
    let velocity = gib_clip(gib_velocity(
        source.velocity,
        gib_impulse_vec(impulse_x, impulse_y, impulse_rand_z),
        damage,
        options.metallic,
    ));
    let angular_velocity = if options.head && !rerelease {
        let crand_y = host.crandom();
        gib_angular_velocity(true, false, gib.angular_velocity, crand_y, [0.0, 0.0, 0.0])
    } else {
        let ax = host.random();
        let ay = host.random();
        let az = host.random();
        gib_angular_velocity(
            options.head,
            rerelease,
            gib.angular_velocity,
            0.0,
            [ax, ay, az],
        )
    };
    let angles = if rerelease {
        let ax = host.random();
        let ay = host.random();
        let az = host.random();
        gib_angles(true, gib.angles, [ax, ay, az])
    } else {
        gib.angles
    };
    let schedule_delay = gib_lifetime(host.random());
    Some(GibCreationPlan {
        register_callbacks: true,
        reuse_source: options.head,
        create_classname: if options.head {
            None
        } else {
            Some(GIB_CREATE_CLASSNAME)
        },
        options,
        rerelease,
        placement_tries,
        model: model.to_string(),
        cleared_models: if options.head {
            Some(GIB_HEAD_CLEARED_MODELS)
        } else {
            None
        },
        loop_stop: if options.head {
            Some(GibLoopStopPlan {
                origin: source.origin,
                path: GIB_LOOP_STOP_PATH,
                channel: GIB_LOOP_STOP_CHANNEL,
                volume: GIB_LOOP_STOP_VOLUME,
                attenuation: GIB_LOOP_STOP_ATTENUATION,
                reliable: false,
                loop_action: GIB_LOOP_STOP_ACTION,
            })
        } else {
            None
        },
        classname: gib_classname(rerelease, &gib.classname),
        frame: GIB_FRAME,
        old_frame: GIB_OLD_FRAME,
        skin: if options.skinned { source.skin } else { 0 },
        effects: gib_effects(rerelease, gib.effects),
        render_flags: if rerelease {
            Some(GIB_RENDER_FLAGS)
        } else {
            None
        },
        flags: gib_flags(gib.flags, rerelease),
        server_flags: gib_server_flags(gib.server_flags, rerelease),
        clip_mask: gib_clip_mask(),
        scale: if rerelease {
            source.scale
        } else {
            GIB_CLASSIC_SCALE
        },
        angular_velocity,
        origin,
        velocity,
        angles,
        bounds_min: [0.0, 0.0, 0.0],
        bounds_max: [0.0, 0.0, 0.0],
        ground: None,
        move_link: false,
        combat: if gib.has_combat {
            GibCombatPlan::SetCanTakeDamage {
                can_take_damage: true,
            }
        } else {
            GibCombatPlan::Create {
                health: GIB_COMBAT_HEALTH,
                armor_regular: GIB_COMBAT_ARMOR_NONE,
                armor_powered: GIB_COMBAT_ARMOR_NONE,
                mass: GIB_COMBAT_MASS,
                can_take_damage: true,
                invulnerable: false,
                team: None,
            }
        },
        die: gib_die_callback(),
        pain: None,
        use_callback: None,
        touch: gib_touch(rerelease, options.upright, options.metallic),
        solid: gib_solid(),
        motion: gib_motion(options.metallic),
        schedule_delay,
        schedule_think: GIB_FREE_CALLBACK,
        link: true,
        show: true,
    })
}

/// `throwHead` plan: `throwGib` with `{ head: true }` only.
pub fn throw_head_plan(
    host: &mut dyn Q2GibDirectorHost,
    source: &GibSourceSnapshot,
    gib: &GibEntitySnapshot,
    model: &str,
    damage: f64,
) -> Option<GibCreationPlan> {
    throw_gib_plan(
        host,
        source,
        gib,
        model,
        damage,
        GibOptions {
            head: true,
            metallic: false,
            skinned: false,
            upright: false,
        },
    )
}

/// Execute `throwGib` over the director seam, in TS order: register
/// callbacks, snapshot the source body, create (or reuse for heads),
/// build the plan (placement may fail), remove-and-return-`None` on
/// failure, then configure fields, stop the head loop sound, move,
/// apply combat, set solid/motion, schedule `freeGib`, link, show.
/// Returns the gib actor (the source actor for heads).
pub fn throw_gib(
    host: &mut dyn Q2GibDirectorHost,
    source: u32,
    model: &str,
    damage: f64,
    options: GibOptions,
) -> Option<u32> {
    host.register_gib_callbacks();
    let source_snapshot = host.gib_source_snapshot(source);
    let gib = if options.head {
        source
    } else {
        host.create_gib_entity(GIB_CREATE_CLASSNAME)
    };
    let gib_snapshot = host.gib_entity_snapshot(gib);
    let plan = match throw_gib_plan(
        host,
        &source_snapshot,
        &gib_snapshot,
        model,
        damage,
        options,
    ) {
        Some(plan) => plan,
        None => {
            host.remove_gib_entity(gib);
            return None;
        }
    };
    host.configure_gib(gib, &plan);
    if let Some(stop) = &plan.loop_stop {
        host.emit_gib_loop_stop(gib, stop);
    }
    host.move_gib(gib, &plan);
    host.apply_gib_combat(gib, &plan.combat);
    host.solid_gib(gib, plan.solid);
    host.motion_gib(gib, plan.motion);
    host.schedule_gib(gib, plan.schedule_delay, plan.schedule_think);
    host.link_gib(gib);
    host.show_gib(gib);
    Some(gib)
}

/// Execute `throwHead`: `throwGib` with `{ head: true }` only, so
/// the dying actor itself becomes the gib.
pub fn throw_head(
    host: &mut dyn Q2GibDirectorHost,
    source: u32,
    model: &str,
    damage: f64,
) -> Option<u32> {
    throw_gib(
        host,
        source,
        model,
        damage,
        GibOptions {
            head: true,
            metallic: false,
            skinned: false,
            upright: false,
        },
    )
}
#[cfg(test)]
mod q2_gibs_tests {
    use super::*;

    #[test]
    fn impulse() {
        assert_eq!(GIB_FLAG, 2048);
        assert_eq!(GIB_CLIP_MASK, 3);
        assert_eq!(gib_impulse_scale(49.0), 0.7);
        assert_eq!(gib_impulse_scale(50.0), 1.2);
        assert_eq!(gib_impulse_scale(200.0), 1.2);
        assert_eq!(gib_metallic_factor(true), 1.0);
        assert_eq!(gib_metallic_factor(false), 0.5);
    }

    #[test]
    fn clips() {
        assert_eq!(gib_clip([400.0, -400.0, 600.0]), [300.0, -300.0, 500.0]);
        assert_eq!(gib_clip([10.0, 20.0, 100.0]), [10.0, 20.0, 200.0]);
        assert_eq!(gib_clip([10.0, 20.0, 300.0]), [10.0, 20.0, 300.0]);
        assert_eq!(gib_lifetime(0.0), 10.0);
        assert_eq!(gib_lifetime(0.5), 15.0);
        assert_eq!(GIB_EFFECTS, 2);
        assert_eq!(GIB_RENDER_FLAGS, (1 << 24) | (1 << 13) | (1 << 15));
        assert_eq!(GIB_ANGULAR, 600.0);
    }

    #[test]
    fn animate_and_die() {
        assert_eq!(gib_animate_delay(10, 0.5), 13.0);
        assert_eq!(gib_animate_delay(9, 0.5), 0.1);
        assert_eq!(gib_animate_next(10), GIB_FREE_CALLBACK);
        assert_eq!(gib_animate_next(9), GIB_THINK_CALLBACK);
        assert!(gib_die_removes(false, None));
        assert!(gib_die_removes(true, Some(20)));
        assert!(!gib_die_removes(true, Some(19)));
        assert!(!gib_die_removes(true, None));
    }

    #[test]
    fn touches() {
        assert!(gib_upright_gate(0.8));
        assert!(!gib_upright_gate(0.7));
        assert_eq!(gib_upright_clamp(10.0), 5.0);
        assert_eq!(gib_upright_clamp(-10.0), -5.0);
        assert!(gib_organic_grounded(true));
        assert!(!gib_organic_grounded(false));
        assert!(gib_organic_animates(GIB_MEAT_MODEL));
        assert!(!gib_organic_animates("other"));
        assert_eq!(
            gib_touch(true, true, false),
            Some(GIB_TOUCH_UPRIGHT_CALLBACK)
        );
        assert_eq!(gib_touch(true, false, false), None);
        assert_eq!(gib_touch(false, false, true), None);
        assert_eq!(gib_touch(false, false, false), Some(GIB_TOUCH_CALLBACK));
    }

    #[test]
    fn spawn_kernels() {
        let half = gib_half_extents([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
        assert_eq!(half, [16.0, 16.0, 28.0]);
        let center = gib_center([0.0, 0.0, 0.0], [-16.0, -16.0, -24.0], half, false);
        assert_eq!(center, [-1.0, -1.0, 3.0]);
        let center_r = gib_center([0.0, 0.0, 0.0], [-16.0, -16.0, -24.0], half, true);
        assert_eq!(center_r, [0.0, 0.0, 4.0]);
        let impulse = gib_impulse_vec(1.0, -1.0, 0.5);
        assert_eq!(impulse, [100.0, -100.0, 250.0]);
        let velocity = gib_velocity([0.0, 0.0, 0.0], impulse, 60.0, false);
        assert_eq!(velocity, [60.0, -60.0, 150.0]);
        assert!(gib_placement_removed(true, false, 1));
        assert!(!gib_placement_removed(true, true, 1));
        assert!(!gib_placement_removed(false, false, 1));
        assert_eq!(gib_effects(true, 0), 2);
        assert_eq!(gib_flags(0, true), GIB_FLAG | GIB_RERELEASE_EXTRA);
        assert_eq!(gib_server_flags(4, true), 2);
        assert_eq!(gib_solid(), "none");
        assert_eq!(gib_motion(true), "bounce");
        assert_eq!(gib_motion(false), "toss");
        assert_eq!(gib_die_callback(), GIB_DIE_CALLBACK);
        assert_eq!(gib_classname(true, "gib"), "gib");
        let ang = gib_angular_velocity(true, false, [1.0, 2.0, 3.0], 0.5, [0.1, 0.2, 0.3]);
        assert_eq!(ang, [1.0, 300.0, 3.0]);
        let ang2 = gib_angular_velocity(false, true, [0.0, 0.0, 0.0], 0.0, [1.0, 0.5, 0.0]);
        assert_eq!(ang2[0], 600.0);
        let angles = gib_angles(true, [0.0, 0.0, 0.0], [1.0, 0.5, 0.0]);
        assert_eq!(angles[0], 359.0);
        assert!(gib_contents_solid(1));
        assert!(!gib_contents_solid(4));
    }
}
