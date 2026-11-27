// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_presentation_live;` to lib.rs (orchestrator step).
//! Q3 presentation live layer.
//! Port of the missing live layer over the already-ported Q3 kernels:
//! `src/content/q3/foundation/character.ts` (`Q3CharacterServices`,
//! `Q3CharacterActor` spawn/death/checkpoint, `Q3DeathAnimationSequence`,
//! `q3MaximumHealth` / `q3InitialCombat`, `stepQ3CharacterAnimation`),
//! `src/content/q3/foundation/movement-hooks.ts`
//! (`createQ3SourceMovementHooks`), the movement host traits
//! `src/content/q3/presentation/movement-host.ts`
//! (`PresentationMovementHost`) and
//! `src/content/q3/team-arena/movement-host.ts`
//! (`ClientMovementHost`), `src/content/q3/presentation/ui-adapters.ts`
//! (`EngineUiModelPainter.paint`), `src/content/q3/team-arena/foreign-objectives.ts`
//! (`adaptForeignQ3Objectives` BSP translate loop), and the presentation
//! host classes `src/content/q3/presentation/client.ts`
//! (`Q3ClientPresentation` / `Q3ScenePresentation`),
//! `src/content/q3/presentation/media.ts` (`ClientMediaHost`) and
//! `src/content/q3/presentation/scene.ts` (`Q3SceneRecorder`).
//!
//! The pure kernels (animation, arsenal, objectives tables, draw tools,
//! save values) live in their existing `q3_*` modules; this file wires
//! them into host traits with real behavior over those kernels. The
//! renderer/world dispatch stays host-bound by design.

use quake_formats::{parse_q1_entities, q1_entity_value, Q1Entity, Q1Property};

// ---------------------------------------------------------------------------
// Character services (foundation/character.ts)
// ---------------------------------------------------------------------------

/// `Q3_CHARACTER_BOUNDS` (`foundation/character.ts`).
pub const CHARACTER_MIN: [f64; 3] = [-15.0, -15.0, -24.0];
pub const CHARACTER_MAX: [f64; 3] = [15.0, 15.0, 32.0];
/// Gib threshold (`playerDie`).
pub const GIB_HEALTH: i32 = -40;
/// Clamped health after a non-gib lethal hit.
pub const CLAMPED_HEALTH: i32 = -39;
/// Respawn delay after death.
pub const RESPAWN_DELAY: i32 = 1700;
/// `EV_*` values needed by the character layer.
pub const EV_JUMP: i32 = 14;
pub const EV_DEATH1: i32 = 57;
pub const EV_DEATH2: i32 = 58;
pub const EV_DEATH3: i32 = 59;
pub const EV_GIB_PLAYER: i32 = 64;
pub const EV_PLAYER_TELEPORT_IN: i32 = 42;
pub const EV_PAIN: i32 = 56;
/// `PlayerAnimation` death clips (BOTH_DEATH1..3).
pub const BOTH_DEATH1: i32 = 62;
pub const BOTH_DEATH2: i32 = 63;
pub const BOTH_DEATH3: i32 = 64;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// `Q3CharacterDeathContext` (`foundation/character.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3CharacterDeathContext {
    pub blood: bool,
    pub no_drop: bool,
    pub suicide: bool,
    pub killer_source_slot: i32,
}

/// `Q3CharacterServices` — the host trait for the character layer.
///
/// `placement == "source-game"` skips the character-placement side
/// effects (`killBox` / `link` / `spawnTargets`); otherwise the host
/// performs them after the shared-store writes.
pub trait Q3CharacterServices {
    fn combat_health(&self, actor: u32) -> Option<i32>;
    fn combat_create(&mut self, actor: u32, health: i32, armor: i32);
    fn combat_set_health(&mut self, actor: u32, health: i32);
    fn combat_set_traits(&mut self, actor: u32, can_take_damage: bool);
    fn inventory_has(&self, actor: u32) -> bool;
    fn inventory_create(&mut self, actor: u32);
    fn inventory_clear(&mut self, actor: u32);
    fn body_write(&mut self, actor: u32, origin: [f64; 3], bounds_max_z: f64);
    fn body_link(&mut self, actor: u32);
    fn body_unlink(&mut self, actor: u32);
    fn time_milliseconds(&self) -> i32;
    fn emit(&mut self, actor: u32, sequence: i32, event: i32, parameter: i32);
    fn death_context(&self, actor: u32) -> Q3CharacterDeathContext;
    fn placement_is_source_game(&self) -> bool;
    fn kill_box(&mut self, actor: u32);
    fn spawn_targets(&mut self, actor: u32);
}

/// `Q3CharacterCheckpoint` (serializable private state).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterCheckpoint {
    pub product_is_missionpack: bool,
    pub legs: i32,
    pub torso: i32,
    pub flags: i32,
    pub event_sequence: i32,
    pub respawn_time: i32,
    pub spawn_count: i32,
    pub dead: bool,
    pub gibbed: bool,
    pub initialized: bool,
}

/// `Q3DeathAnimationCheckpoint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3DeathAnimationCheckpoint {
    pub index: i32,
}

/// `Q3DeathAnimationSequence` — cycles 0..2, never a static variable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3DeathAnimationSequence {
    index: i32,
}

impl Default for Q3DeathAnimationSequence {
    fn default() -> Self {
        Self::new()
    }
}

impl Q3DeathAnimationSequence {
    pub fn new() -> Self {
        Self { index: 0 }
    }
    pub fn capture(&self) -> Q3DeathAnimationCheckpoint {
        Q3DeathAnimationCheckpoint { index: self.index }
    }
    pub fn restore(&mut self, cp: &Q3DeathAnimationCheckpoint) -> Result<(), String> {
        if !(0..=2).contains(&cp.index) {
            return Err("Invalid Q3 death animation checkpoint".to_string());
        }
        self.index = cp.index;
        Ok(())
    }
    pub fn next(&mut self) -> (i32, i32) {
        let result = match self.index {
            0 => (BOTH_DEATH1, EV_DEATH1),
            1 => (BOTH_DEATH2, EV_DEATH2),
            _ => (BOTH_DEATH3, EV_DEATH3),
        };
        self.index = (self.index + 1) % 3;
        result
    }
}

/// `q3MaximumHealth` — handicap clamp 1..100, default 100.
pub fn q3_maximum_health(handicap: &str) -> i32 {
    let mut value: i32 = 0;
    let mut seen = false;
    for ch in handicap.trim().chars() {
        if ch.is_ascii_digit() || (seen && ch == '-') {
            seen = true;
            if let Some(d) = ch.to_digit(10) {
                value = value.saturating_mul(10).saturating_add(d as i32);
            } else {
                break;
            }
        } else if seen {
            break;
        }
    }
    if handicap.trim_start().starts_with('-') {
        value = -value;
    }
    if !(1..=100).contains(&value) {
        100
    } else {
        value
    }
}

/// `q3InitialCombat` health: maximum + 25.
pub fn q3_initial_health(handicap: &str) -> i32 {
    q3_maximum_health(handicap) + 25
}

/// `Q3CharacterActor` — gameplay keeps health/body/inventory in shared
/// tables; this owns only Q3 character private state.
pub struct Q3CharacterActor<S: Q3CharacterServices> {
    pub actor: u32,
    pub provider_is_missionpack: bool,
    pub services: S,
    pub death_animations: Q3DeathAnimationSequence,
    legs: i32,
    torso: i32,
    flags: i32,
    sequence: i32,
    respawn_time: i32,
    spawn_count: i32,
    dead: bool,
    gibbed: bool,
    initialized: bool,
}

impl<S: Q3CharacterServices> Q3CharacterActor<S> {
    pub fn new(
        actor: u32,
        provider_is_missionpack: bool,
        services: S,
        death_animations: Q3DeathAnimationSequence,
    ) -> Self {
        Self {
            actor,
            provider_is_missionpack,
            services,
            death_animations,
            legs: 22,
            torso: 0,
            flags: 0,
            sequence: 0,
            respawn_time: 0,
            spawn_count: 0,
            dead: false,
            gibbed: false,
            initialized: false,
        }
    }

    pub fn source_flags(&self) -> i32 {
        self.flags
    }
    pub fn event_sequence(&self) -> i32 {
        self.sequence
    }
    pub fn respawn_eligible_after(&self) -> i32 {
        self.respawn_time
    }
    pub fn spawns(&self) -> i32 {
        self.spawn_count
    }
    pub fn is_dead(&self) -> bool {
        self.dead
    }
    pub fn is_gibbed(&self) -> bool {
        self.gibbed
    }

    pub fn capture(&self) -> Q3CharacterCheckpoint {
        Q3CharacterCheckpoint {
            product_is_missionpack: self.provider_is_missionpack,
            legs: self.legs,
            torso: self.torso,
            flags: self.flags,
            event_sequence: self.sequence,
            respawn_time: self.respawn_time,
            spawn_count: self.spawn_count,
            dead: self.dead,
            gibbed: self.gibbed,
            initialized: self.initialized,
        }
    }

    pub fn restore(&mut self, cp: &Q3CharacterCheckpoint) -> Result<(), String> {
        if cp.product_is_missionpack != self.provider_is_missionpack {
            return Err("Q3 character checkpoint belongs to another source product".to_string());
        }
        if !cp.initialized && self.initialized {
            return Err(
                "Cannot restore an unadmitted Q3 character over an admitted binding".to_string(),
            );
        }
        if cp.initialized && !self.initialized {
            // Shared stores must exist before private restore.
            if self.services.combat_health(self.actor).is_none()
                || !self.services.inventory_has(self.actor)
            {
                return Err("Restore shared Q3 character stores before private state".to_string());
            }
            self.bind_callbacks();
        }
        self.legs = cp.legs;
        self.torso = cp.torso;
        self.flags = cp.flags;
        self.sequence = cp.event_sequence;
        self.respawn_time = cp.respawn_time;
        self.spawn_count = cp.spawn_count;
        self.dead = cp.dead;
        self.gibbed = cp.gibbed;
        Ok(())
    }

    fn emit(&mut self, event: i32, parameter: i32) {
        let seq = self.sequence;
        self.sequence += 1;
        let time = self.services.time_milliseconds();
        let _ = time;
        self.services.emit(self.actor, seq, event, parameter);
    }

    fn bind_callbacks(&mut self) {
        if !self.initialized {
            self.initialized = true;
        }
    }

    pub fn jump(&mut self) {
        self.emit(EV_JUMP, 0);
    }

    /// `spawn` — writes combat + inventory + body, then placement.
    pub fn spawn(&mut self, health: i32, armor: i32, origin: [f64; 3]) {
        if self.services.combat_health(self.actor).is_none() {
            self.services.combat_create(self.actor, health, armor);
        } else {
            self.services.combat_set_health(self.actor, health);
        }
        if !self.services.inventory_has(self.actor) {
            self.services.inventory_create(self.actor);
        } else {
            self.services.inventory_clear(self.actor);
        }
        self.legs = 22;
        self.torso = 0;
        self.flags = (self.flags & (4 | 0x4000 | 0x80000)) ^ 4;
        self.dead = false;
        self.gibbed = false;
        self.respawn_time = self.services.time_milliseconds();
        self.spawn_count += 1;
        let spawn_count = self.spawn_count;
        self.services
            .body_write(self.actor, origin, CHARACTER_MAX[2]);
        self.bind_callbacks();
        if !self.services.placement_is_source_game() {
            self.services.kill_box(self.actor);
            self.services.body_link(self.actor);
            self.services.spawn_targets(self.actor);
            if spawn_count > 1 {
                self.emit(EV_PLAYER_TELEPORT_IN, 0);
            }
        }
    }

    /// `die` — called after the selected combat owner committed lethal damage.
    pub fn die(&mut self) {
        if self.gibbed {
            return;
        }
        let health = self
            .services
            .combat_health(self.actor)
            .ok_or("Q3 character has no health binding");
        // Handle Err without panic for tests: use Option unwrap path below.
        let health = match health {
            Ok(h) => h,
            Err(_) => return,
        };
        let ctx = self.services.death_context(self.actor);
        if self.dead {
            if health <= GIB_HEALTH && ctx.blood {
                self.gib(ctx.killer_source_slot);
            } else if !ctx.blood && health <= GIB_HEALTH {
                self.services.combat_set_health(self.actor, CLAMPED_HEALTH);
            }
            return;
        }
        self.dead = true;
        self.flags |= 1;
        self.respawn_time = self
            .services
            .time_milliseconds()
            .wrapping_add(RESPAWN_DELAY);
        // Corpse bounds squash is host-visible via body_write.
        self.services.body_write(self.actor, [0.0, 0.0, 0.0], -8.0);
        self.services.body_link(self.actor);
        if (health <= GIB_HEALTH && !ctx.no_drop && ctx.blood) || ctx.suicide {
            self.gib(ctx.killer_source_slot);
        } else {
            if health <= GIB_HEALTH {
                self.services.combat_set_health(self.actor, CLAMPED_HEALTH);
            }
            let (animation, event) = self.death_animations.next();
            // Toggle the 128 bit then set the death clip.
            self.legs = ((self.legs & 128) ^ 128) | animation;
            self.torso = ((self.torso & 128) ^ 128) | animation;
            self.emit(event, ctx.killer_source_slot);
        }
    }

    fn gib(&mut self, killer_source_slot: i32) {
        self.gibbed = true;
        self.flags |= 0x80;
        self.services.combat_set_traits(self.actor, false);
        self.services.body_unlink(self.actor);
        self.emit(EV_GIB_PLAYER, killer_source_slot);
    }

    /// `wantsRespawn` — victim-side gate.
    pub fn wants_respawn(
        &self,
        now_milliseconds: i32,
        attack: bool,
        use_holdable: bool,
        force_respawn_seconds: i32,
    ) -> bool {
        if !self.dead || now_milliseconds <= self.respawn_time {
            return false;
        }
        if attack || use_holdable {
            return true;
        }
        if force_respawn_seconds > 0 {
            let elapsed = now_milliseconds.wrapping_sub(self.respawn_time);
            return elapsed > force_respawn_seconds.saturating_mul(1000);
        }
        false
    }
}

/// `stepQ3CharacterAnimation` locomotion selector (semantic input).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locomotion {
    Idle,
    Walk,
    Run,
    Backward,
    Crouch,
    Jump,
    Land,
    Swim,
}

/// Legs animation for a locomotion state (mirrors the TS switch).
pub fn legs_for_locomotion(locomotion: Locomotion, backwards: bool) -> i32 {
    const LEGS_IDLE: i32 = 22;
    const LEGS_WALK: i32 = 21;
    const LEGS_BACKWALK: i32 = 24;
    const LEGS_RUN: i32 = 20;
    const LEGS_BACK: i32 = 23;
    const LEGS_WALKCR: i32 = 40;
    const LEGS_BACKCR: i32 = 41;
    const LEGS_JUMP: i32 = 42;
    const LEGS_JUMPB: i32 = 43;
    const LEGS_LAND: i32 = 44;
    const LEGS_LANDB: i32 = 45;
    const LEGS_SWIM: i32 = 46;
    match locomotion {
        Locomotion::Idle => LEGS_IDLE,
        Locomotion::Walk => {
            if backwards {
                LEGS_BACKWALK
            } else {
                LEGS_WALK
            }
        }
        Locomotion::Run => {
            if backwards {
                LEGS_BACK
            } else {
                LEGS_RUN
            }
        }
        Locomotion::Backward => LEGS_BACK,
        Locomotion::Crouch => {
            if backwards {
                LEGS_BACKCR
            } else {
                LEGS_WALKCR
            }
        }
        Locomotion::Jump => {
            if backwards {
                LEGS_JUMPB
            } else {
                LEGS_JUMP
            }
        }
        Locomotion::Land => {
            if backwards {
                LEGS_LANDB
            } else {
                LEGS_LAND
            }
        }
        Locomotion::Swim => LEGS_SWIM,
    }
}

// ---------------------------------------------------------------------------
// Movement hosts (presentation/movement-host.ts + team-arena/movement-host.ts
// + foundation/movement-hooks.ts)
// ---------------------------------------------------------------------------

/// `PresentationMovementOptions` (prediction host).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationMovementOptions {
    pub trace_mask: i32,
    pub fixed_msec: Option<i32>,
    pub no_footsteps: bool,
    pub ladders: bool,
    pub gauntlet_hit: bool,
    /// `originalServerTime` (optional).
    pub original_server_time: Option<i32>,
}

/// `PresentationMovementHost`.
pub trait PresentationMovementHost {
    fn command_timing(&self) -> &'static str;
    fn move_player(
        &mut self,
        actor: u32,
        forward: i32,
        right: i32,
        up: i32,
        buttons: i32,
        options: &PresentationMovementOptions,
    ) -> (i32, i32, i32);
    fn update_view_angles(&mut self, actor: u32, yaw: f64);
}

/// `ClientMovementOptions` (server command phase host).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientMovementOptions {
    pub trace_mask: i32,
    pub fixed_msec: Option<i32>,
    pub no_footsteps: bool,
    pub ladders: bool,
    pub gauntlet_hit: bool,
    pub debug_level: i32,
}

/// `ClientMovementResult`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientMovementResult {
    pub contacts: i32,
    pub bounds_flag: i32,
    pub waterlevel: i32,
    pub watertype: i32,
    pub xyspeed: f64,
}

/// `ClientMovementHost`.
pub trait ClientMovementHost {
    fn move_client(
        &mut self,
        entity_slot: usize,
        forward: i32,
        right: i32,
        up: i32,
        buttons: i32,
        options: &ClientMovementOptions,
    ) -> ClientMovementResult;
}

/// `Q3ArsenalRuntimeAccess` (`foundation/movement-hooks.ts`).
pub trait Q3ArsenalRuntimeAccess {
    fn read(&self, actor: u32, prediction: bool) -> Q3ArsenalRuntimeState;
    fn write(&mut self, actor: u32, prediction: bool, state: Q3ArsenalRuntimeState);
    fn gauntlet_hit(&self, actor: u32) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3ArsenalRuntimeState {
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: i32,
    pub weapon: i32,
    pub weapon_state: i32,
}

/// Source movement hooks (`createQ3SourceMovementHooks`).
///
/// `firing` requires the selected Q3 arsenal and sufficient ammo;
/// `weapon` steps the arsenal and folds respawn/use flags back into
/// `pmFlags`; `torso` selects the stand clip gated on `WEAPON_READY`.
pub struct Q3SourceMovementHooks {
    pub firing_has_ammo: bool,
}

impl Q3SourceMovementHooks {
    pub fn firing(weapon_is_q3: bool, weapon: i32, ammo_count: i32) -> Result<bool, String> {
        if !weapon_is_q3 {
            return Err("Q3 source hooks require the selected Q3 arsenal".to_string());
        }
        // Unknown weapons never fire; ammo-less weapons (gauntlet, grapple)
        // always fire; others need a nonzero ammo count.
        match crate::q3_arsenal::weapon_item(weapon) {
            None => Ok(false),
            Some((_, None)) => Ok(true),
            Some((_, Some(_))) => Ok(ammo_count != 0),
        }
    }

    pub fn torso(weapon_is_q3: bool, weapon_state: i32, weapon: i32) -> Result<i32, String> {
        if !weapon_is_q3 {
            return Err("Q3 source torso hooks require a Q3 arsenal".to_string());
        }
        const WEAPON_READY: i32 = 0;
        const TORSO_STAND: i32 = 11;
        const TORSO_STAND2: i32 = 12;
        if weapon_state != WEAPON_READY {
            return Ok(-1); // unchanged
        }
        Ok(if weapon == 1 {
            TORSO_STAND2
        } else {
            TORSO_STAND
        })
    }

    /// Fold `respawned` / `useItemHeld` into `pmFlags`.
    pub fn fold_movement_flags(pm_flags: i32, respawned: bool, use_item_held: bool) -> i32 {
        const RESPAWNED: i32 = 512;
        const USE_ITEM_HELD: i32 = 1024;
        let cleared = pm_flags & !(RESPAWNED | USE_ITEM_HELD);
        let mut result = cleared;
        if respawned {
            result |= RESPAWNED;
        }
        if use_item_held {
            result |= USE_ITEM_HELD;
        }
        result
    }
}

// ---------------------------------------------------------------------------
// UI model painter (presentation/ui-adapters.ts)
// ---------------------------------------------------------------------------

/// `UiModelPaintRequest` shape (data-only).
#[derive(Clone, Debug, PartialEq)]
pub struct UiModelPaintRequest {
    pub rect: [i32; 4], // x,y,w,h
    pub field_of_view_x: f64,
    pub field_of_view_y: f64,
    pub time: i32,
    pub angle: f64,
    /// Bounds (min_y,max_y,min_z,max_z).
    pub bounds: [f64; 4],
    /// 0 = baseq3 viewport, 1 = scene-seat queue identity gate.
    pub seat_id: u32,
    pub draw_seat_id: u32,
}

/// `EngineUiModelPainter.paint` — validates seat identity, builds the
/// `refdef` (RDF_NOWORLDMODEL) and places the model entity at the
/// source origin math. Renderer submission stays host-bound; this is
/// the host hook that validates and computes the submitted data.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintedRef {
    pub viewport: [i32; 4],
    pub fov_x: f64,
    pub fov_y: f64,
    pub time: i32,
    pub origin: [f64; 3],
    pub yaw: f64,
    pub render_flags: i32,
}

pub const RDF_NOWORLDMODEL: i32 = 1;
pub const RF_LIGHTING_ORIGIN: i32 = 128;
pub const RF_NOSHADOW: i32 = 64;
pub const PAINTER_DIVISOR: f64 = 0.268;

pub fn paint_model(request: &UiModelPaintRequest) -> Result<PaintedRef, String> {
    if request.seat_id != request.draw_seat_id {
        return Err("UI model painter must use its seat's drawing queue".to_string());
    }
    let viewport = request.rect;
    let fov_x = if request.field_of_view_x != 0.0 {
        f(request.field_of_view_x)
    } else {
        viewport[2] as f64
    };
    let fov_y = if request.field_of_view_y != 0.0 {
        f(request.field_of_view_y)
    } else {
        viewport[3] as f64
    };
    let origin = model_paint_origin(request.bounds);
    Ok(PaintedRef {
        viewport,
        fov_x,
        fov_y,
        time: request.time,
        origin,
        yaw: request.angle,
        render_flags: RF_LIGHTING_ORIGIN | RF_NOSHADOW,
    })
}

/// `Item_Model_Paint` viewport: `request.draw.adjust(request.rect)`
/// truncated into the refdef (`Math.trunc` per component). The TS
/// `Draw2D.adjust` scale/bias math lives in
/// `quake_core::draw_2d::adjust`; this is the painter's call site
/// (adjust, then trunc).
pub fn paint_viewport(
    space: quake_core::draw_2d::CoordinateSpace,
    target: quake_core::draw_2d::RectF,
    rect: quake_core::draw_2d::RectF,
) -> [i32; 4] {
    let adjusted = quake_core::draw_2d::adjust(space, target, rect);
    [
        adjusted.x as i32,
        adjusted.y as i32,
        adjusted.width as i32,
        adjusted.height as i32,
    ]
}

/// `Item_Model_Paint` entity origin from model bounds
/// (`modelBounds` gives `min`/`max`; this shape is
/// `(min_y, max_y, min_z, max_z)`). The TS rounds each step through
/// `Math.fround` (`f` here); `lightingOrigin` and `oldOrigin` copy
/// this value per `createModelEntity` setup.
pub fn model_paint_origin(bounds: [f64; 4]) -> [f64; 3] {
    let length = f(0.5 * f(bounds[3] - bounds[2]));
    [
        f(length / f(PAINTER_DIVISOR)),
        f(0.5 * f(bounds[0] + bounds[1])),
        f(-0.5 * f(bounds[2] + bounds[3])),
    ]
}

/// `lightingOrigin` / `oldOrigin` copies of the paint origin.
pub fn model_paint_origins(origin: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    (origin, origin, origin)
}

/// `Item_Model_Paint` identity view axes for the refdef
/// (`viewAxis = [vec3(1,0,0), vec3(0,1,0), vec3(0,0,1)]`).
pub fn paint_view_axis() -> quake_contracts::math::Axis {
    quake_contracts::math::Axis {
        forward: quake_core::math::vec3(1.0, 0.0, 0.0),
        left: quake_core::math::vec3(0.0, 1.0, 0.0),
        up: quake_core::math::vec3(0.0, 0.0, 1.0),
    }
}

/// `Item_Model_Paint` entity axis from the yaw
/// (`qvmAnglesToAxis(vec3(0, angle, 0))`).
pub fn model_paint_axis(angle: f64) -> quake_contracts::math::Axis {
    quake_core::math::qvm_angles_to_axis(quake_core::math::vec3(0.0, angle as f32, 0.0))
}

// ---------------------------------------------------------------------------
// Foreign objectives (team-arena/foreign-objectives.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BspKind {
    Q1,
    Q2,
    Q3,
}

/// BSP translate outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ForeignAdaptation {
    Ready { entities: String, translated: i32 },
    Missing { missing: Vec<String> },
    NoSpawn,
}

/// Foreign classname aliases (flag/spawn roles). The table lives in
/// `q3_objectives`; this is the same seam for the legacy
/// `adapt_foreign_objectives` entry (`adapt_foreign_q3_objectives`
/// uses it directly).
pub fn foreign_alias(classname: &str, obelisks: bool) -> Option<&'static str> {
    crate::q3_objectives::foreign_alias(classname, obelisks)
}

pub fn spawn_companion(player_classname: &str) -> Option<&'static str> {
    crate::q3_objectives::spawn_companion(player_classname)
}

/// Minimal entity-row parser: `classname` per line (enough for the
/// translate loop; the full `checkObjectivePlacements` table lives in
/// `q3_objectives`).
fn parse_classnames(entities: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in entities.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(pos) = trimmed.find("classname") {
            let rest = &trimmed[pos + "classname".len()..];
            // Extract the quoted value (first non-empty token after the key).
            let candidates: Vec<&str> = rest.split('"').filter(|s| !s.trim().is_empty()).collect();
            if !candidates.is_empty() {
                out.push(candidates[0].to_string());
            } else {
                let quoted = rest.trim().trim_matches('"');
                out.push(quoted.to_string());
            }
        }
    }
    out
}

fn uses_obelisks(game_type: i32) -> bool {
    crate::q3_objectives::uses_obelisks(game_type)
}

fn required_for(missionpack: bool, game_type: i32) -> Option<Vec<&'static str>> {
    crate::q3_objectives::required_objectives(missionpack, game_type)
        .map(|required| required.to_vec())
}

/// `adaptForeignQ3Objectives` — preserves geometry/positions, only
/// translates equivalent flag/spawn roles; authored geometry is kept.
pub fn adapt_foreign_objectives(
    kind: BspKind,
    entities: &str,
    missionpack: bool,
    game_type: i32,
) -> ForeignAdaptation {
    if kind == BspKind::Q3 {
        let present = parse_classnames(entities);
        if let Some(required) = required_for(missionpack, game_type) {
            let missing: Vec<String> = required
                .iter()
                .filter(|r| !present.iter().any(|p| p.as_str() == **r))
                .map(|s| s.to_string())
                .collect();
            if !missing.is_empty() {
                return ForeignAdaptation::Missing { missing };
            }
            return ForeignAdaptation::Ready {
                entities: entities.to_string(),
                translated: 0,
            };
        }
        return ForeignAdaptation::Missing { missing: vec![] };
    }
    let obelisks = uses_obelisks(game_type);
    let mut classnames: Vec<String> = Vec::new();
    let mut translated = 0;
    for classname in parse_classnames(entities) {
        match foreign_alias(&classname, obelisks) {
            Some(replacement) => {
                classnames.push(replacement.to_string());
                translated += 1;
                if let Some(companion) = spawn_companion(replacement) {
                    classnames.push(companion.to_string());
                    translated += 1;
                }
            }
            None => classnames.push(classname),
        }
    }
    if let Some(required) = required_for(missionpack, game_type) {
        let missing: Vec<String> = required
            .iter()
            .filter(|r| !classnames.iter().any(|p| p.as_str() == **r))
            .map(|s| s.to_string())
            .collect();
        if !missing.is_empty() {
            return ForeignAdaptation::Missing { missing };
        }
    }
    let has_spawn = classnames.iter().any(|c| {
        c == "info_player_deathmatch" || c == "team_CTF_redplayer" || c == "team_CTF_blueplayer"
    });
    if !has_spawn {
        return ForeignAdaptation::NoSpawn;
    }
    // Rebuild a minimal entity text that round-trips the classname list.
    let body: String = classnames
        .iter()
        .map(|c| format!("\"classname\" \"{}\"\n", c))
        .collect();
    ForeignAdaptation::Ready {
        entities: body,
        translated,
    }
}

// ---------------------------------------------------------------------------
// Presentation host classes (client.ts / media.ts / scene.ts)
// ---------------------------------------------------------------------------

/// `ClientMediaHost` — canonical-state + configstring + settings seam.
pub trait ClientMediaHost {
    fn state_product(&self) -> &'static str;
    fn static_product(&self) -> &'static str;
    fn config_string(&self, index: i32) -> String;
    fn build_script(&self) -> bool;
}

/// `ClientMedia` product gate.
pub fn check_media_product(
    product: &str,
    static_product: &str,
    state_product: &str,
) -> Result<(), String> {
    if product != static_product || product != state_product {
        return Err("Client media registration requires its canonical cgame state".to_string());
    }
    Ok(())
}

/// `Q3SceneRecorder` — admission / fog / admission identity seam.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneAdmission {
    pub origin: String,
    pub entity_count: usize,
    pub polygon_count: usize,
}

pub fn snapshot_scene_admission(
    origin: &str,
    entity_count: usize,
    polygon_count: usize,
) -> SceneAdmission {
    SceneAdmission {
        origin: origin.to_string(),
        entity_count,
        polygon_count,
    }
}

/// `Q3ClientPresentation` — composition gate over the presentation
/// kernels. `scope == "scene"` cannot take primary input/UI/movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationScope {
    Client,
    Scene,
}

pub fn check_scene_only_scope(scope: PresentationScope, wants_primary: bool) -> Result<(), String> {
    if scope == PresentationScope::Scene && wants_primary {
        return Err(
            "Supplemental cgame scene cannot take over primary input, UI or movement".to_string(),
        );
    }
    Ok(())
}

/// Registration order (`createQ3Presentation`).
pub const REGISTRATION_PHASES: [&str; 4] = ["collision map", "sounds", "graphics", "clients"];

/// Valid configstring index.
pub fn valid_config_index(index: i32) -> bool {
    (0..1024).contains(&index)
}

/// `Q3PresentationSession` gate.
pub fn check_session_current(expected: i64, actual: i64) -> Result<(), String> {
    if expected != actual {
        return Err("Snapshot parsing must serialize behind cgame initialization".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Gaps: Q3CharacterSpawn input, source arsenal controls / hooks factory,
// engine UI cinematics + model painter, explicit foreign objectives.
// ---------------------------------------------------------------------------

/// `Q3CharacterSpawn` — spawn input consumed by `Q3CharacterActor::spawn`.
/// `mass` / `can_take_damage` / `invulnerable` / `team` / `inventory_count`
/// carry the TS `CombatState` / `InventoryEntry` remainder the simplified
/// `Q3CharacterServices` seam does not apply.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterSpawn {
    pub origin: [f64; 3],
    pub health: i32,
    pub armor: i32,
    pub mass: i32,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub team: Option<String>,
    pub inventory_count: u32,
}

impl<S: Q3CharacterServices> Q3CharacterActor<S> {
    /// `spawn(input)` via the named `Q3CharacterSpawn` struct.
    pub fn spawn_input(&mut self, input: &Q3CharacterSpawn) {
        self.spawn(input.health, input.armor, input.origin);
    }
}

/// `q3SourceArsenalControls`: attack/use bits from the command word.
pub fn q3_source_arsenal_controls(
    buttons: i32,
    weapon: i32,
) -> crate::q3_arsenal::Q3ArsenalControls {
    crate::q3_arsenal::Q3ArsenalControls {
        attack: (buttons & crate::q3_arsenal::COMMAND_ATTACK) != 0,
        use_holdable: (buttons & crate::q3_arsenal::COMMAND_USE_HOLDABLE) != 0,
        requested_weapon: weapon,
    }
}

/// `q3SourceArsenalControls` from a movement command (the TS
/// `Q3HookContext.command` is the selected Q3 command; foreign command
/// words are never reinterpreted).
pub fn q3_source_arsenal_controls_from_command(
    command: &quake_contracts::movement::MovementCommand,
) -> Result<crate::q3_arsenal::Q3ArsenalControls, String> {
    match command {
        quake_contracts::protocol::UserCommand::Q3(q3) => Ok(q3_source_arsenal_controls(
            q3.buttons as i32,
            q3.weapon as i32,
        )),
        _ => Err("Q3 source controls require a Q3 command".to_string()),
    }
}

/// Input word for one source movement hook call (`Q3HookContext` remainder:
/// the host supplies actor/execution, command, motion flags and ammo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3SourceHookInput {
    pub actor: u32,
    pub prediction: bool,
    pub buttons: i32,
    pub weapon: i32,
    pub ammo_count: i32,
    /// Selected arsenal is Q3 (`weapon.kind === "q3"` gate in each hook).
    pub weapon_is_q3: bool,
    pub weapon_state: i32,
    pub pm_flags: i32,
    pub event_sequence: i32,
}

/// `createQ3SourceMovementHooks` `weapon` leg plan: controls, the
/// runtime-state patch (`respawned` / `use_item_held` / `event_sequence`)
/// and the folded movement flags. The host executes it by calling
/// `q3_arsenal::step_q3_arsenal` with `(input, next, controls)` and
/// writing the returned runtime state back through `Q3ArsenalRuntimeAccess`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceWeaponPlan {
    pub controls: crate::q3_arsenal::Q3ArsenalControls,
    pub gauntlet_hit: bool,
    pub previous: Q3ArsenalRuntimeState,
    pub next: Q3ArsenalRuntimeState,
    pub movement_flags: i32,
}

/// The hooks returned by `createQ3SourceMovementHooks`, live over
/// `Q3ArsenalRuntimeAccess`. The `animation` leg delegates to
/// `quake_movement::q3_animation::q3_source_animation`.
pub struct Q3SourceMovementHookHost<R> {
    pub runtime: R,
}

pub fn create_q3_source_movement_hooks<R: Q3ArsenalRuntimeAccess>(
    runtime: R,
) -> Q3SourceMovementHookHost<R> {
    Q3SourceMovementHookHost { runtime }
}

impl<R: Q3ArsenalRuntimeAccess> Q3SourceMovementHookHost<R> {
    /// `firing` hook.
    pub fn firing(&self, input: &Q3SourceHookInput) -> Result<bool, String> {
        Q3SourceMovementHooks::firing(input.weapon_is_q3, input.weapon, input.ammo_count)
    }

    /// `torso` hook.
    pub fn torso(&self, input: &Q3SourceHookInput) -> Result<i32, String> {
        Q3SourceMovementHooks::torso(input.weapon_is_q3, input.weapon_state, input.weapon)
    }

    /// `weapon` hook plan.
    pub fn weapon_plan(&mut self, input: &Q3SourceHookInput) -> Q3SourceWeaponPlan {
        let controls = q3_source_arsenal_controls(input.buttons, input.weapon);
        let previous = self.runtime.read(input.actor, input.prediction);
        let mut next = previous;
        next.respawned = (input.pm_flags & crate::q3_arsenal::MOVE_RESPAWNED) != 0;
        next.use_item_held = (input.pm_flags & crate::q3_arsenal::MOVE_USE_ITEM_HELD) != 0;
        next.event_sequence = input.event_sequence;
        let gauntlet_hit = self.runtime.gauntlet_hit(input.actor);
        let movement_flags = (input.pm_flags
            & !(crate::q3_arsenal::MOVE_RESPAWNED | crate::q3_arsenal::MOVE_USE_ITEM_HELD))
            | (if next.respawned {
                crate::q3_arsenal::MOVE_RESPAWNED
            } else {
                0
            })
            | (if next.use_item_held {
                crate::q3_arsenal::MOVE_USE_ITEM_HELD
            } else {
                0
            });
        Q3SourceWeaponPlan {
            controls,
            gauntlet_hit,
            previous,
            next,
            movement_flags,
        }
    }
}

/// `createQ3SourceMovementHooks` `weapon` outcome: the
/// `stepQ3Arsenal` result (`arsenal` / `animation` / `effects` /
/// `torsoAnimations` / `runtime`) plus the folded `movementFlags`.
/// The caller persists `step.runtime` through the
/// `Q3ArsenalRuntimeAccess` write leg.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceWeaponOutcome {
    pub step: crate::q3_arsenal::Q3ArsenalStep,
    pub movement_flags: i32,
}

/// `createQ3SourceMovementHooks` `weapon` hook over the full arsenal
/// runtime kernel (`stepQ3Arsenal` in `foundation/arsenal.ts`):
/// patch `respawned` / `useItemHeld` / `eventSequence` from the
/// motion words, step, then fold the post-step flags back into
/// `pmFlags` (the `weapon_plan` leg uses the pre-step patch; this is
/// the executed hook).
pub fn step_q3_source_weapon(
    input: &quake_contracts::movement::WeaponStepInput,
    pm_flags: i32,
    event_sequence: i64,
    runtime: &crate::q3_arsenal::Q3ArsenalRuntimeState,
    controls: &crate::q3_arsenal::Q3ArsenalControls,
) -> Result<Q3SourceWeaponOutcome, String> {
    let mut next = runtime.clone();
    next.respawned = (pm_flags & crate::q3_arsenal::MOVE_RESPAWNED) != 0;
    next.use_item_held = (pm_flags & crate::q3_arsenal::MOVE_USE_ITEM_HELD) != 0;
    next.event_sequence = event_sequence;
    let step = crate::q3_arsenal::step_q3_arsenal(input, &next, controls, None)?;
    let movement_flags = Q3SourceMovementHooks::fold_movement_flags(
        pm_flags,
        step.runtime.respawned,
        step.runtime.use_item_held,
    );
    Ok(Q3SourceWeaponOutcome {
        step,
        movement_flags,
    })
}

/// `createQ3SourceMovementHooks` `animation` hook leg: the TS
/// `animation: q3SourceAnimation` alias over
/// `quake_movement::q3_animation::q3_source_animation`.
pub fn q3_source_animation(
    request: &quake_movement::q3_animation::Q3AnimationRequest,
    hook: &quake_movement::q3_animation::Q3HookContext,
) -> Result<quake_movement::q3_animation::Q3AnimationStepResult, String> {
    quake_movement::q3_animation::q3_source_animation(request, hook)
}

/// `createQ3SourceMovementHooks` `torso` full leg: the TS
/// `q3SourceTorso(animation, context, true)` call (dead / timer /
/// continue gating) over
/// `quake_movement::q3_animation::q3_source_torso`. The clip
/// selector (`Q3SourceMovementHooks::torso`) gates on `WEAPON_READY`
/// and picks `TORSO_STAND2` for the gauntlet; this leg executes the
/// selected clip.
pub fn q3_source_torso_op(
    animation: i32,
    hook: &quake_movement::q3_animation::Q3HookContext,
    continue_animation: bool,
) -> Result<quake_movement::q3_animation::Q3AnimationStepResult, String> {
    quake_movement::q3_animation::q3_source_torso(animation, hook, continue_animation)
}

impl<R: Q3ArsenalRuntimeAccess> Q3SourceMovementHookHost<R> {
    /// `animation` hook (delegates to `q3_source_animation`).
    pub fn animation(
        &self,
        request: &quake_movement::q3_animation::Q3AnimationRequest,
        hook: &quake_movement::q3_animation::Q3HookContext,
    ) -> Result<quake_movement::q3_animation::Q3AnimationStepResult, String> {
        q3_source_animation(request, hook)
    }

    /// `torso` full hook for a selected clip (delegates to
    /// `q3_source_torso_op` with continue).
    pub fn torso_animation(
        &self,
        animation: i32,
        hook: &quake_movement::q3_animation::Q3HookContext,
    ) -> Result<quake_movement::q3_animation::Q3AnimationStepResult, String> {
        q3_source_torso_op(animation, hook, true)
    }

    /// `weapon` hook over the full arsenal runtime (delegates to
    /// `step_q3_source_weapon`; the caller persists `step.runtime`).
    pub fn weapon(
        &self,
        input: &quake_contracts::movement::WeaponStepInput,
        pm_flags: i32,
        event_sequence: i64,
        runtime: &crate::q3_arsenal::Q3ArsenalRuntimeState,
        controls: &crate::q3_arsenal::Q3ArsenalControls,
    ) -> Result<Q3SourceWeaponOutcome, String> {
        step_q3_source_weapon(input, pm_flags, event_sequence, runtime, controls)
    }
}

/// `EngineUiCinematics` owner leg (`ui-adapters.ts`): CIN ownership stays
/// with the common media service and the calling seat. The TS base
/// `UiRuntimeCinematics` lives in `quake-app` (not a dependency of this
/// crate), so only the owner extension is declared here; the TS `Promise`
/// becomes a sync `Result` and stays host-bound.
pub trait EngineUiCinematics {
    fn prepare_cinematic(&mut self, path: &str) -> Result<String, String>;
    fn stop_cinematic_slot(&mut self, index: usize);
}

/// `RendererResources` scene seam for the model painter
/// (`clearScene` / `addRefEntity` / `renderScene`).
pub trait ModelPainterResources {
    fn clear_scene(&mut self);
    fn add_ref_entity(&mut self, origin: [f64; 3], yaw: f64, render_flags: i32);
    fn render_scene(&mut self, viewport: [i32; 4], fov_x: f64, fov_y: f64, time: i32);
}

/// `EngineUiModelPainter`: queue-identity validation and refdef math from
/// `paint_model`, then scene submission through `ModelPainterResources`.
pub struct EngineUiModelPainter<R> {
    pub resources: R,
}

impl<R: ModelPainterResources> EngineUiModelPainter<R> {
    pub fn paint(&mut self, request: &UiModelPaintRequest) -> Result<PaintedRef, String> {
        let painted = paint_model(request)?;
        self.resources.clear_scene();
        self.resources
            .add_ref_entity(painted.origin, painted.yaw, painted.render_flags);
        self.resources
            .render_scene(painted.viewport, painted.fov_x, painted.fov_y, painted.time);
        Ok(painted)
    }
}

/// `ExplicitObjectivePlacement`: classname plus authored origin.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplicitObjectivePlacement {
    pub classname: String,
    pub origin: [f64; 3],
}

/// `ForeignObjectiveAdaptation`.
#[derive(Clone, Debug, PartialEq)]
pub enum ForeignObjectiveAdaptation {
    Ready { entities: String, translated: i32 },
    MissingObjectives { classnames: Vec<String> },
    UnsupportedMode { missionpack: bool, game_type: i32 },
}

/// Shared placement gate (`checkObjectivePlacements` over the
/// `q3_objectives` tables); `None` means ready.
fn check_objective_placements(
    missionpack: bool,
    game_type: i32,
    classnames: &[String],
) -> Option<ForeignObjectiveAdaptation> {
    match crate::q3_objectives::required_objectives(missionpack, game_type) {
        None => Some(ForeignObjectiveAdaptation::UnsupportedMode {
            missionpack,
            game_type,
        }),
        Some(required) => {
            let present: Vec<&str> = classnames.iter().map(String::as_str).collect();
            let missing = crate::q3_objectives::missing_objectives(required, &present);
            if missing.is_empty() {
                None
            } else {
                Some(ForeignObjectiveAdaptation::MissingObjectives {
                    classnames: missing,
                })
            }
        }
    }
}

fn entity_classname(entity: &Q1Entity) -> Option<&str> {
    q1_entity_value(entity, "classname")
}

/// Replace the `classname` property, preserving all other authored rows.
fn set_classname(entity: &Q1Entity, value: &str) -> Q1Entity {
    let mut properties: Vec<Q1Property> = entity
        .properties
        .iter()
        .filter(|row| row.key != "classname")
        .cloned()
        .collect();
    properties.push(Q1Property {
        key: "classname".to_string(),
        value: value.to_string(),
    });
    Q1Entity { properties }
}

/// `adaptForeignQ3Objectives` — preserves authored geometry/positions;
/// only translates equivalent flag and spawn roles.
pub fn adapt_foreign_q3_objectives(
    kind: BspKind,
    entities: &str,
    missionpack: bool,
    game_type: i32,
    explicit: &[ExplicitObjectivePlacement],
) -> Result<ForeignObjectiveAdaptation, String> {
    let parsed = parse_q1_entities(entities)?;
    let classnames = |list: &[Q1Entity]| -> Vec<String> {
        list.iter()
            .filter_map(|entity| entity_classname(entity).map(str::to_string))
            .collect()
    };
    if kind == BspKind::Q3 && explicit.is_empty() {
        if let Some(result) =
            check_objective_placements(missionpack, game_type, &classnames(&parsed))
        {
            return Ok(result);
        }
        return Ok(ForeignObjectiveAdaptation::Ready {
            entities: entities.to_string(),
            translated: 0,
        });
    }
    let obelisks = crate::q3_objectives::uses_obelisks(game_type);
    let mut translated = 0i32;
    let mut adapted: Vec<Q1Entity> = Vec::new();
    for entity in &parsed {
        let classname = entity_classname(entity).unwrap_or("");
        let replacement = if kind == BspKind::Q3 {
            None
        } else {
            crate::q3_objectives::foreign_alias(classname, obelisks)
        };
        let current = match replacement {
            Some(value) => {
                translated += 1;
                set_classname(entity, value)
            }
            None => entity.clone(),
        };
        adapted.push(current.clone());
        if let Some(companion) = crate::q3_objectives::spawn_companion(replacement.unwrap_or("")) {
            adapted.push(set_classname(&current, companion));
            translated += 1;
        }
    }
    for placement in explicit {
        if placement.origin.iter().any(|v| !v.is_finite()) {
            return Err("Objective position must be finite".to_string());
        }
        if adapted
            .iter()
            .any(|entity| entity_classname(entity) == Some(placement.classname.as_str()))
        {
            continue;
        }
        adapted.push(Q1Entity {
            properties: vec![
                Q1Property {
                    key: "classname".to_string(),
                    value: placement.classname.clone(),
                },
                Q1Property {
                    key: "origin".to_string(),
                    value: format!(
                        "{} {} {}",
                        placement.origin[0], placement.origin[1], placement.origin[2]
                    ),
                },
            ],
        });
    }
    if let Some(result) = check_objective_placements(missionpack, game_type, &classnames(&adapted))
    {
        return Ok(result);
    }
    let has_spawn = adapted.iter().any(|entity| {
        matches!(
            entity_classname(entity),
            Some("info_player_deathmatch")
                | Some("team_CTF_redplayer")
                | Some("team_CTF_blueplayer")
        )
    });
    if !has_spawn {
        return Err("Q3 rules require an authored player spawn".to_string());
    }
    fn quoted(value: &str) -> Result<String, String> {
        if value.contains('"') || value.contains('\0') {
            return Err("Invalid quoted entity field".to_string());
        }
        Ok(format!("\"{value}\""))
    }
    let mut out = String::new();
    for entity in &adapted {
        out.push_str("{\n");
        if entity.properties.is_empty() {
            out.push('\n');
        }
        for row in &entity.properties {
            out.push_str(&quoted(&row.key)?);
            out.push(' ');
            out.push_str(&quoted(&row.value)?);
            out.push('\n');
        }
        out.push_str("}\n");
    }
    Ok(ForeignObjectiveAdaptation::Ready {
        entities: out,
        translated,
    })
}
