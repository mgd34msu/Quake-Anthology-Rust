// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 grapple host seams. Port of
//! `src/content/q2/equipment/grapple-services.ts` (`GrapplePose`,
//! `GrappleAnchor`, `GrappleHooks`, `grappleBody`, `grappleVelocity`,
//! `CtfGrappleState`, `LmctfGrappleState`, capture/restore) and
//! `src/content/q2/multiplayer/ctf/native-grapple-hooks.ts`
//! (`nativeGrappleHooks` adapter). Live body-table wiring stays
//! host-bound behind [`GrappleBodyHost`] / [`GrappleGame`] traits;
//! the decision kernels in [`grapple_pose`], [`grapple_anchor`],
//! [`grapple_dead`] and related helpers are exact pure ports.
//!
//! Host seams (traits [`GrappleBodyHost`], [`GrappleGame`],
//! [`NativeHooks`], [`GrappleHooks`]) exist only because the TS
//! source is host-shaped; no stubs or canned data.

use crate::q2_checkpoint::{checkpoint_error, save_actor, SavedActor};

/// Live actor id: `(slot, generation)` (`ActorId`).
pub type ActorId = (i32, i32);
/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];
/// Zero vector (`zero` in `fields.ts`).
pub const ZERO: Vec3 = [0.0, 0.0, 0.0];

/// Weapon hand (`"left" | "center" | "right"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hand {
    Left,
    Center,
    #[default]
    Right,
}

impl Hand {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            Hand::Left => "left",
            Hand::Center => "center",
            Hand::Right => "right",
        }
    }
    /// Parse a hand, defaulting to `Right` (the native-hooks fallback).
    pub fn parse(value: &str) -> Hand {
        match value {
            "left" => Hand::Left,
            "center" => Hand::Center,
            _ => Hand::Right,
        }
    }
}

/// Grapple pose (`GrapplePose`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrapplePose {
    pub angles: Vec3,
    pub hand: Hand,
    pub view_height: f64,
    pub gravity: f64,
    pub gravity_vector: Vec3,
}

/// Grapple anchor (`GrappleAnchor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleAnchor {
    None,
    Box,
    Brush,
    World,
    Player,
    Corpse,
}

impl GrappleAnchor {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            GrappleAnchor::None => "none",
            GrappleAnchor::Box => "box",
            GrappleAnchor::Brush => "brush",
            GrappleAnchor::World => "world",
            GrappleAnchor::Player => "player",
            GrappleAnchor::Corpse => "corpse",
        }
    }
}

/// Cable event (`{ kind: "grapple-cable", ... }` in `emit`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleCableEvent {
    pub actor: ActorId,
    pub start: Vec3,
    pub end: Vec3,
    pub offset: Vec3,
}

/// Noise kind (`"weapon" | "impact"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseKind {
    Weapon,
    Impact,
}

/// CTF grapple phase (`"fly" | "pull" | "hang"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GrapplePhase {
    #[default]
    Fly,
    Pull,
    Hang,
}

impl GrapplePhase {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            GrapplePhase::Fly => "fly",
            GrapplePhase::Pull => "pull",
            GrapplePhase::Hang => "hang",
        }
    }
}

/// CTF grapple live state (`CtfGrappleState`).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfGrappleState {
    pub grapple: Option<ActorId>,
    pub grapple_state: GrapplePhase,
    pub grapple_release_time: f64,
    pub grapple_no_knockback: Option<bool>,
}

impl Default for CtfGrappleState {
    fn default() -> Self {
        CtfGrappleState {
            grapple: None,
            grapple_state: GrapplePhase::Fly,
            grapple_release_time: 0.0,
            grapple_no_knockback: None,
        }
    }
}

/// LMCTF grapple live state (`LmctfGrappleState`; `hookState` 0|1|2).
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfGrappleState {
    pub hook: Option<ActorId>,
    pub hook_state: i32,
    pub hook_length: f64,
    pub hook_held: bool,
}

impl Default for LmctfGrappleState {
    fn default() -> Self {
        LmctfGrappleState {
            hook: None,
            hook_state: 0,
            hook_length: 0.0,
            hook_held: false,
        }
    }
}

/// Saved CTF grapple (`captureCtfGrapple` output).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCtfGrapple {
    pub grapple: Option<SavedActor>,
    pub grapple_state: GrapplePhase,
    pub grapple_release_time: f64,
    pub grapple_no_knockback: Option<bool>,
}

/// Saved LMCTF grapple (`captureLmctfGrapple` output).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedLmctfGrapple {
    pub hook: Option<SavedActor>,
    pub hook_state: i32,
    pub hook_length: f64,
    pub hook_held: bool,
}

/// `captureCtfGrapple`.
pub fn capture_ctf_grapple(state: &CtfGrappleState) -> SavedCtfGrapple {
    SavedCtfGrapple {
        grapple: save_actor(state.grapple),
        grapple_state: state.grapple_state,
        grapple_release_time: state.grapple_release_time,
        grapple_no_knockback: state.grapple_no_knockback,
    }
}

/// `captureLmctfGrapple`.
pub fn capture_lmctf_grapple(state: &LmctfGrappleState) -> SavedLmctfGrapple {
    SavedLmctfGrapple {
        hook: save_actor(state.hook),
        hook_state: state.hook_state,
        hook_length: state.hook_length,
        hook_held: state.hook_held,
    }
}

/// `restoreCtfGrapple`: resolves the saved grapple actor; a missing
/// actor is an error (`referenceSaved` throws in TS).
pub fn restore_ctf_grapple(
    saved: &SavedCtfGrapple,
    resolve: &impl Fn(&SavedActor) -> Option<ActorId>,
) -> Result<CtfGrappleState, String> {
    let grapple = match &saved.grapple {
        None => None,
        Some(saved_actor) => {
            Some(resolve(saved_actor).ok_or_else(|| checkpoint_error(saved_actor))?)
        }
    };
    Ok(CtfGrappleState {
        grapple,
        grapple_state: saved.grapple_state,
        grapple_release_time: saved.grapple_release_time,
        grapple_no_knockback: saved.grapple_no_knockback,
    })
}

/// `restoreLmctfGrapple`.
pub fn restore_lmctf_grapple(
    saved: &SavedLmctfGrapple,
    resolve: &impl Fn(&SavedActor) -> Option<ActorId>,
) -> Result<LmctfGrappleState, String> {
    let hook = match &saved.hook {
        None => None,
        Some(saved_actor) => {
            Some(resolve(saved_actor).ok_or_else(|| checkpoint_error(saved_actor))?)
        }
    };
    Ok(LmctfGrappleState {
        hook,
        hook_state: saved.hook_state,
        hook_length: saved.hook_length,
        hook_held: saved.hook_held,
    })
}

/// Shared body (`BodyState` subset used by the grapple).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub ground: Option<ActorId>,
}

/// Body-table seam for `grappleBody` / `grappleVelocity`
/// (`game.host.bodies` + `game.host.actors.resolveOwned`).
pub trait GrappleBodyHost {
    fn read_body(&self, actor: ActorId) -> Option<BodyState>;
    fn resolve_owned(&self, actor: ActorId) -> Option<ActorId>;
    fn write_body(&mut self, owned: ActorId, body: BodyState);
    fn link_body(&mut self, owned: ActorId);
}

/// `grappleBody`: throws when no shared body exists.
pub fn grapple_body(host: &impl GrappleBodyHost, actor: ActorId) -> Result<BodyState, String> {
    host.read_body(actor)
        .ok_or_else(|| "Grapple owner requires an existing shared body".to_string())
}

/// `grappleVelocity`: writes `velocity` into a copy of the body and
/// re-links; no-ops when the actor has no owned handle. Returns
/// `true` when a write+link happened.
pub fn grapple_velocity(
    host: &mut impl GrappleBodyHost,
    actor: ActorId,
    velocity: Vec3,
) -> Result<bool, String> {
    let owned = match host.resolve_owned(actor) {
        None => return Ok(false),
        Some(owned) => owned,
    };
    let body = grapple_body(host, actor)?;
    host.write_body(owned, BodyState { velocity, ..body });
    host.link_body(owned);
    Ok(true)
}

/// Entity view for grapple hooks (`Q2Entity` fields read by
/// `nativeGrappleHooks`).
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleEntity {
    pub actor: ActorId,
    pub classname: String,
    pub solid: String,
    pub view_height: f64,
    pub gravity: f64,
    pub gravity_vector: Vec3,
}

/// Combat view (`game.host.combat.read`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatState {
    pub can_take_damage: bool,
    pub health: f64,
}

/// Game seam for grapple hooks (`Q2GameServices` subset).
pub trait GrappleGame {
    fn entity(&self, actor: ActorId) -> Option<GrappleEntity>;
    fn body_angles(&self, entity: &GrappleEntity) -> Vec3;
    fn player_view_angles(&self, actor: ActorId) -> Option<Vec3>;
    fn world_actor(&self) -> ActorId;
    fn is_player(&self, actor: ActorId) -> bool;
    fn combat(&self, actor: ActorId) -> Option<CombatState>;
}

/// Native CTF hook seam: `Pick<Q2CtfHooks, "player" | "weapons" |
/// "setGrapplePrediction" | "gravity"> & Pick<GrappleHooks, "emit">`
/// in `native-grapple-hooks.ts`.
pub trait NativeHooks {
    fn player_hand(&self, actor: ActorId) -> Option<Hand>;
    fn player_dead(&self, actor: ActorId) -> bool;
    fn player_old_velocity(&self, actor: ActorId) -> Option<Vec3>;
    fn set_player_old_velocity(&mut self, actor: ActorId, velocity: Vec3);
    fn weapon_angles(&self, actor: ActorId) -> Option<Vec3>;
    fn weapon_hand(&self, actor: ActorId) -> Option<Hand>;
    fn silencer_shots(&self, actor: ActorId) -> i32;
    fn player_noise(&self, actor: ActorId, game: &dyn GrappleGame, origin: Vec3, kind: NoiseKind);
    fn set_grapple_prediction(&self, actor: ActorId, suppressed: bool);
    fn gravity_value(&self) -> f64;
    fn emit_cable(&self, event: GrappleCableEvent);
}

/// Full grapple hook seam (`GrappleHooks`).
pub trait GrappleHooks {
    fn pose(&self, actor: ActorId, game: &dyn GrappleGame) -> Result<GrapplePose, String>;
    fn anchor(&self, actor: ActorId, game: &dyn GrappleGame) -> GrappleAnchor;
    fn dead(&self, actor: ActorId, game: &dyn GrappleGame) -> bool;
    fn previous_velocity(&self, actor: ActorId) -> Vec3;
    fn set_previous_velocity(&mut self, actor: ActorId, velocity: Vec3);
    fn volume(&self, actor: ActorId) -> f64;
    fn noise(&self, actor: ActorId, game: &dyn GrappleGame, origin: Vec3, kind: NoiseKind);
    fn set_grapple_prediction(&self, actor: ActorId, suppressed: bool);
    fn gravity(&self) -> f64;
    fn emit(&self, event: GrappleCableEvent);
}

/// `pose` fallback chain:
/// `input?.angles ?? playerViewState?.viewAngles ?? body.angles`,
/// `input?.hand ?? player?.hand ?? "right"`.
pub fn grapple_pose(
    weapon_aim: bool,
    model_input_angles: Option<Vec3>,
    model_input_hand: Option<Hand>,
    view_angles: Option<Vec3>,
    body_angles: Vec3,
    player_hand: Option<Hand>,
    view_height: f64,
    gravity: f64,
    gravity_vector: Vec3,
) -> GrapplePose {
    let angles = if weapon_aim {
        model_input_angles.or(view_angles).unwrap_or(body_angles)
    } else {
        view_angles.unwrap_or(body_angles)
    };
    let hand = if weapon_aim {
        model_input_hand.or(player_hand).unwrap_or(Hand::Right)
    } else {
        player_hand.unwrap_or(Hand::Right)
    };
    GrapplePose {
        angles,
        hand,
        view_height,
        gravity,
        gravity_vector,
    }
}

/// `anchor` classification, exact order:
/// world -> corpse (`bodyque`) -> non-aim flag/func brush ->
/// solid none -> player -> box/brush/none.
pub fn grapple_anchor(
    is_world: bool,
    classname: Option<&str>,
    solid: Option<&str>,
    weapon_aim: bool,
    is_player: bool,
) -> GrappleAnchor {
    if is_world {
        return GrappleAnchor::World;
    }
    if classname == Some("bodyque") {
        return GrappleAnchor::Corpse;
    }
    if !weapon_aim
        && (classname.is_some_and(|c| c.starts_with("info_flag"))
            || classname.is_some_and(|c| c.starts_with("func")))
    {
        return GrappleAnchor::Brush;
    }
    if solid == Some("none") {
        return GrappleAnchor::None;
    }
    if is_player {
        return GrappleAnchor::Player;
    }
    match solid {
        Some("box") => GrappleAnchor::Box,
        Some("brush") => GrappleAnchor::Brush,
        _ => GrappleAnchor::None,
    }
}

/// `dead`: `player?.dead === true || (combat?.canTakeDamage === true &&
/// combat.health <= 0)`.
pub fn grapple_dead(player_dead: bool, can_take_damage: bool, health: f64) -> bool {
    player_dead || (can_take_damage && health <= 0.0)
}

/// `previousVelocity`: `player?.oldVelocity ?? zero`.
pub fn grapple_previous_velocity(player_old_velocity: Option<Vec3>) -> Vec3 {
    player_old_velocity.unwrap_or(ZERO)
}

/// `volume`: silenced shots -> 0.2, else 1.
pub fn grapple_volume(silencer_shots: i32) -> f64 {
    if silencer_shots > 0 {
        0.2
    } else {
        1.0
    }
}

/// Silenced volume (`0.2`).
pub const SILENCED_VOLUME: f64 = 0.2;
/// Loud volume (`1`).
pub const LOUD_VOLUME: f64 = 1.0;

/// Adapter returned by `nativeGrappleHooks(hooks, weaponAim = true)`.
#[derive(Debug)]
pub struct NativeGrappleAdapter<H: NativeHooks> {
    hooks: H,
    weapon_aim: bool,
}

/// `nativeGrappleHooks(hooks, weaponAim = true)`.
pub fn native_grapple_hooks<H: NativeHooks>(hooks: H, weapon_aim: bool) -> NativeGrappleAdapter<H> {
    NativeGrappleAdapter { hooks, weapon_aim }
}

impl<H: NativeHooks> NativeGrappleAdapter<H> {
    fn pose_for(&self, actor: ActorId, game: &dyn GrappleGame) -> Result<GrapplePose, String> {
        let entity = game.entity(actor).ok_or_else(|| {
            "Native grapple binding requires its source player entity".to_string()
        })?;
        let (model_input_angles, model_input_hand) = if self.weapon_aim {
            (
                self.hooks.weapon_angles(actor),
                self.hooks.weapon_hand(actor),
            )
        } else {
            (None, None)
        };
        Ok(grapple_pose(
            self.weapon_aim,
            model_input_angles,
            model_input_hand,
            game.player_view_angles(actor),
            game.body_angles(&entity),
            self.hooks.player_hand(actor),
            entity.view_height,
            entity.gravity,
            entity.gravity_vector,
        ))
    }
    fn anchor_for(&self, actor: ActorId, game: &dyn GrappleGame) -> GrappleAnchor {
        if actor == game.world_actor() {
            return GrappleAnchor::World;
        }
        let entity = game.entity(actor);
        grapple_anchor(
            false,
            entity.as_ref().map(|e| e.classname.as_str()),
            entity.as_ref().map(|e| e.solid.as_str()),
            self.weapon_aim,
            game.is_player(actor),
        )
    }
    fn dead_for(&self, actor: ActorId, game: &dyn GrappleGame) -> bool {
        let player_dead = self.hooks.player_dead(actor);
        let (can_take_damage, health) = match game.combat(actor) {
            Some(combat) => (combat.can_take_damage, combat.health),
            None => (false, f64::INFINITY),
        };
        grapple_dead(player_dead, can_take_damage, health)
    }
}

impl<H: NativeHooks> GrappleHooks for NativeGrappleAdapter<H> {
    fn pose(&self, actor: ActorId, game: &dyn GrappleGame) -> Result<GrapplePose, String> {
        self.pose_for(actor, game)
    }
    fn anchor(&self, actor: ActorId, game: &dyn GrappleGame) -> GrappleAnchor {
        self.anchor_for(actor, game)
    }
    fn dead(&self, actor: ActorId, game: &dyn GrappleGame) -> bool {
        self.dead_for(actor, game)
    }
    fn previous_velocity(&self, actor: ActorId) -> Vec3 {
        grapple_previous_velocity(self.hooks.player_old_velocity(actor))
    }
    fn set_previous_velocity(&mut self, actor: ActorId, velocity: Vec3) {
        self.hooks.set_player_old_velocity(actor, velocity);
    }
    fn volume(&self, actor: ActorId) -> f64 {
        grapple_volume(self.hooks.silencer_shots(actor))
    }
    fn noise(&self, actor: ActorId, game: &dyn GrappleGame, origin: Vec3, kind: NoiseKind) {
        self.hooks.player_noise(actor, game, origin, kind);
    }
    fn set_grapple_prediction(&self, actor: ActorId, suppressed: bool) {
        self.hooks.set_grapple_prediction(actor, suppressed);
    }
    fn gravity(&self) -> f64 {
        self.hooks.gravity_value()
    }
    fn emit(&self, event: GrappleCableEvent) {
        self.hooks.emit_cable(event);
    }
}
