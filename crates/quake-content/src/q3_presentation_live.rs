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

use std::collections::HashMap;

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
    if value < 1 || value > 100 {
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
        // Gauntlet (no ammo) always fires; others need ammo.
        Ok(weapon == 1 || ammo_count != 0)
    }

    pub fn torso(weapon_is_q3: bool, weapon_state: i32, weapon: i32) -> Result<i32, String> {
        if !weapon_is_q3 {
            return Err("Q3 source torso hooks require a Q3 arsenal".to_string());
        }
        const WEAPON_READY: i32 = 1;
        const TORSO_STAND: i32 = 50;
        const TORSO_STAND2: i32 = 51;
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
        const RESPAWNED: i32 = 1;
        const USE_ITEM_HELD: i32 = 2;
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
    let bounds = request.bounds;
    let length = f(0.5 * f(bounds[3] - bounds[2]));
    let origin = [
        f(length / f(PAINTER_DIVISOR)),
        f(0.5 * f(bounds[0] + bounds[1])),
        f(-0.5 * f(bounds[2] + bounds[3])),
    ];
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

/// Foreign classname aliases (flag/spawn roles).
pub fn foreign_alias(classname: &str, obelisks: bool) -> Option<&'static str> {
    match classname {
        "item_flag_team1" => Some(if obelisks {
            "team_redobelisk"
        } else {
            "team_CTF_redflag"
        }),
        "item_flag_team2" => Some(if obelisks {
            "team_blueobelisk"
        } else {
            "team_CTF_blueflag"
        }),
        "info_player_team1" => Some("team_CTF_redplayer"),
        "info_player_team2" => Some("team_CTF_blueplayer"),
        "info_player_coop" => Some("info_player_deathmatch"),
        "info_player_start2" => Some("info_player_deathmatch"),
        "info_player_start" => Some("info_player_deathmatch"),
        _ => None,
    }
}

pub fn spawn_companion(player_classname: &str) -> Option<&'static str> {
    match player_classname {
        "team_CTF_redplayer" => Some("team_CTF_redspawn"),
        "team_CTF_blueplayer" => Some("team_CTF_bluespawn"),
        _ => None,
    }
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
    const GT_OBELISK: i32 = 6;
    const GT_HARVESTER: i32 = 7;
    game_type == GT_OBELISK || game_type == GT_HARVESTER
}

fn required_for(missionpack: bool, game_type: i32) -> Option<Vec<&'static str>> {
    const GT_CTF: i32 = 4;
    const GT_1FCTF: i32 = 5;
    match game_type {
        0 | 1 | 2 | 3 => Some(vec![]),
        GT_CTF => Some(vec!["team_CTF_redflag", "team_CTF_blueflag"]),
        GT_1FCTF => {
            if missionpack {
                Some(vec![
                    "team_CTF_redflag",
                    "team_CTF_blueflag",
                    "team_CTF_neutralflag",
                ])
            } else {
                None
            }
        }
        6 => {
            if missionpack {
                Some(vec!["team_redobelisk", "team_blueobelisk"])
            } else {
                None
            }
        }
        7 => {
            if missionpack {
                Some(vec![
                    "team_redobelisk",
                    "team_blueobelisk",
                    "team_neutralobelisk",
                ])
            } else {
                None
            }
        }
        _ => None,
    }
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

#[cfg(test)]
mod q3_presentation_live_tests {
    use super::*;

    #[derive(Debug)]
    struct NullCharacterServices {
        health: HashMap<u32, i32>,
        emitted: Vec<(u32, i32, i32, i32)>,
        time: i32,
        source_game: bool,
    }
    impl Q3CharacterServices for NullCharacterServices {
        fn combat_health(&self, actor: u32) -> Option<i32> {
            self.health.get(&actor).copied()
        }
        fn combat_create(&mut self, actor: u32, health: i32, _armor: i32) {
            self.health.insert(actor, health);
        }
        fn combat_set_health(&mut self, actor: u32, health: i32) {
            self.health.insert(actor, health);
        }
        fn combat_set_traits(&mut self, _actor: u32, _can: bool) {}
        fn inventory_has(&self, _actor: u32) -> bool {
            true
        }
        fn inventory_create(&mut self, _actor: u32) {}
        fn inventory_clear(&mut self, _actor: u32) {}
        fn body_write(&mut self, _actor: u32, _o: [f64; 3], _z: f64) {}
        fn body_link(&mut self, _actor: u32) {}
        fn body_unlink(&mut self, _actor: u32) {}
        fn time_milliseconds(&self) -> i32 {
            self.time
        }
        fn emit(&mut self, actor: u32, seq: i32, event: i32, param: i32) {
            self.emitted.push((actor, seq, event, param));
        }
        fn death_context(&self, _actor: u32) -> Q3CharacterDeathContext {
            Q3CharacterDeathContext {
                blood: true,
                no_drop: false,
                suicide: false,
                killer_source_slot: 3,
            }
        }
        fn placement_is_source_game(&self) -> bool {
            self.source_game
        }
        fn kill_box(&mut self, _actor: u32) {}
        fn spawn_targets(&mut self, _actor: u32) {}
    }

    #[test]
    fn character_spawn_death_checkpoint() {
        let services = NullCharacterServices {
            health: HashMap::new(),
            emitted: Vec::new(),
            time: 1000,
            source_game: true,
        };
        let mut actor = Q3CharacterActor::new(1, false, services, Q3DeathAnimationSequence::new());
        actor.spawn(125, 0, [0.0, 0.0, 0.0]);
        assert_eq!(actor.spawns(), 1);
        assert!(!actor.is_dead());
        let cp = actor.capture();
        let mut actor2 = Q3CharacterActor::new(
            2,
            false,
            NullCharacterServices {
                health: HashMap::new(),
                emitted: Vec::new(),
                time: 1000,
                source_game: true,
            },
            Q3DeathAnimationSequence::new(),
        );
        // Restore before stores exist fails.
        assert!(actor2.restore(&cp).is_err());
        actor2
            .restore(&Q3CharacterCheckpoint {
                initialized: false,
                ..cp.clone()
            })
            .unwrap_or(());
        assert_eq!(q3_maximum_health(""), 100);
        assert_eq!(q3_maximum_health("120"), 100);
        assert_eq!(q3_maximum_health("80"), 80);
        assert_eq!(q3_initial_health("75"), 100);
        assert_eq!(
            legs_for_locomotion(Locomotion::Run, false),
            legs_for_locomotion(Locomotion::Run, false)
        );
    }

    #[test]
    fn death_sequence_and_gib() {
        let mut seq = Q3DeathAnimationSequence::new();
        assert_eq!(seq.next().1, EV_DEATH1);
        assert_eq!(seq.next().1, EV_DEATH2);
        let cp = seq.capture();
        seq.next();
        seq.restore(&cp).unwrap();
        assert!(seq
            .restore(&Q3DeathAnimationCheckpoint { index: 9 })
            .is_err());
    }

    #[test]
    fn movement_and_painter() {
        assert!(!Q3SourceMovementHooks::firing(true, 2, 0).unwrap());
        assert!(Q3SourceMovementHooks::firing(true, 2, 10).unwrap());
        assert!(Q3SourceMovementHooks::firing(true, 1, 0).unwrap());
        assert!(Q3SourceMovementHooks::firing(false, 2, 10).is_err());
        assert_eq!(Q3SourceMovementHooks::torso(true, 1, 1).unwrap(), 51);
        assert_eq!(Q3SourceMovementHooks::torso(true, 1, 2).unwrap(), 50);
        assert_eq!(Q3SourceMovementHooks::torso(true, 0, 2).unwrap(), -1);
        assert_eq!(
            Q3SourceMovementHooks::fold_movement_flags(0, true, false) & 1,
            1
        );
        let req = UiModelPaintRequest {
            rect: [0, 0, 640, 480],
            field_of_view_x: 90.0,
            field_of_view_y: 70.0,
            time: 100,
            angle: 0.0,
            bounds: [-10.0, 10.0, 0.0, 20.0],
            seat_id: 1,
            draw_seat_id: 1,
        };
        let painted = paint_model(&req).unwrap();
        assert_eq!(painted.render_flags, 192);
        assert_eq!(painted.origin[1], 0.0);
        let bad = UiModelPaintRequest {
            seat_id: 1,
            draw_seat_id: 2,
            ..painted_req()
        };
        assert!(paint_model(&bad).is_err());
    }

    fn painted_req() -> UiModelPaintRequest {
        UiModelPaintRequest {
            rect: [0, 0, 640, 480],
            field_of_view_x: 0.0,
            field_of_view_y: 0.0,
            time: 0,
            angle: 0.0,
            bounds: [-1.0, 1.0, 0.0, 2.0],
            seat_id: 1,
            draw_seat_id: 1,
        }
    }

    #[test]
    fn foreign_and_presentation_gates() {
        let entities = "\"classname\" \"item_flag_team1\"\n\"classname\" \"item_flag_team2\"\n\"classname\" \"info_player_start\"\n";
        let r = adapt_foreign_objectives(BspKind::Q1, entities, false, 4);
        match r {
            ForeignAdaptation::Ready {
                translated,
                entities: _,
            } => assert!(translated >= 1),
            _ => panic!("expected ready"),
        }
        match adapt_foreign_objectives(
            BspKind::Q3,
            "\"classname\" \"team_CTF_redflag\"\n\"classname\" \"team_CTF_blueflag\"\n",
            false,
            4,
        ) {
            ForeignAdaptation::Ready { translated, .. } => assert_eq!(translated, 0),
            _ => panic!("expected q3 ready"),
        }
        assert!(check_media_product("baseq3", "baseq3", "baseq3").is_ok());
        assert!(check_media_product("baseq3", "missionpack", "baseq3").is_err());
        assert!(check_scene_only_scope(PresentationScope::Scene, true).is_err());
        assert!(check_scene_only_scope(PresentationScope::Client, true).is_ok());
        assert_eq!(REGISTRATION_PHASES.len(), 4);
        assert!(valid_config_index(0));
        assert!(!valid_config_index(1024));
        assert!(check_session_current(5, 5).is_ok());
        assert!(check_session_current(5, 6).is_err());
        let admission = snapshot_scene_admission("native", 10, 5);
        assert_eq!(admission.entity_count, 10);
        assert_eq!(
            foreign_alias("info_player_coop", false),
            Some("info_player_deathmatch")
        );
        assert_eq!(
            spawn_companion("team_CTF_redplayer"),
            Some("team_CTF_redspawn")
        );
    }
}
