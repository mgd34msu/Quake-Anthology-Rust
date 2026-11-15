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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Left,
    Center,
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

impl Default for Hand {
    fn default() -> Self {
        Hand::Right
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

#[cfg(test)]
mod grapple_hooks_tests {
    use super::*;
    use std::cell::RefCell;

    struct MockHost {
        body: RefCell<Option<BodyState>>,
        owned: RefCell<Option<ActorId>>,
        writes: RefCell<Vec<(ActorId, Vec3)>>,
        links: RefCell<Vec<ActorId>>,
    }

    impl GrappleBodyHost for MockHost {
        fn read_body(&self, _actor: ActorId) -> Option<BodyState> {
            self.body.borrow().clone()
        }
        fn resolve_owned(&self, _actor: ActorId) -> Option<ActorId> {
            *self.owned.borrow()
        }
        fn write_body(&mut self, owned: ActorId, body: BodyState) {
            self.writes.borrow_mut().push((owned, body.velocity));
            *self.body.borrow_mut() = Some(body);
        }
        fn link_body(&mut self, owned: ActorId) {
            self.links.borrow_mut().push(owned);
        }
    }

    struct MockGame {
        entity: Option<GrappleEntity>,
        view: Option<Vec3>,
        world: ActorId,
        is_player: bool,
        combat: Option<CombatState>,
    }

    impl GrappleGame for MockGame {
        fn entity(&self, _actor: ActorId) -> Option<GrappleEntity> {
            self.entity.clone()
        }
        fn body_angles(&self, _entity: &GrappleEntity) -> Vec3 {
            [1.0, 2.0, 3.0]
        }
        fn player_view_angles(&self, _actor: ActorId) -> Option<Vec3> {
            self.view
        }
        fn world_actor(&self) -> ActorId {
            self.world
        }
        fn is_player(&self, _actor: ActorId) -> bool {
            self.is_player
        }
        fn combat(&self, _actor: ActorId) -> Option<CombatState> {
            self.combat
        }
    }

    #[derive(Debug)]
    struct MockNative {
        hand: Option<Hand>,
        dead: bool,
        old_velocity: Option<Vec3>,
        weapon_angles: Option<Vec3>,
        weapon_hand: Option<Hand>,
        silencer: i32,
        gravity: f64,
        predicted: RefCell<Vec<(ActorId, bool)>>,
        emitted: RefCell<Vec<GrappleCableEvent>>,
        noised: RefCell<Vec<(ActorId, NoiseKind)>>,
    }

    impl NativeHooks for MockNative {
        fn player_hand(&self, _actor: ActorId) -> Option<Hand> {
            self.hand
        }
        fn player_dead(&self, _actor: ActorId) -> bool {
            self.dead
        }
        fn player_old_velocity(&self, _actor: ActorId) -> Option<Vec3> {
            self.old_velocity
        }
        fn set_player_old_velocity(&mut self, _actor: ActorId, _velocity: Vec3) {}
        fn weapon_angles(&self, _actor: ActorId) -> Option<Vec3> {
            self.weapon_angles
        }
        fn weapon_hand(&self, _actor: ActorId) -> Option<Hand> {
            self.weapon_hand
        }
        fn silencer_shots(&self, _actor: ActorId) -> i32 {
            self.silencer
        }
        fn player_noise(
            &self,
            actor: ActorId,
            _game: &dyn GrappleGame,
            _origin: Vec3,
            kind: NoiseKind,
        ) {
            self.noised.borrow_mut().push((actor, kind));
        }
        fn set_grapple_prediction(&self, actor: ActorId, suppressed: bool) {
            self.predicted.borrow_mut().push((actor, suppressed));
        }
        fn gravity_value(&self) -> f64 {
            self.gravity
        }
        fn emit_cable(&self, event: GrappleCableEvent) {
            self.emitted.borrow_mut().push(event);
        }
    }

    #[test]
    fn pose_fallbacks() {
        let p = grapple_pose(
            true,
            Some([9.0, 9.0, 9.0]),
            Some(Hand::Left),
            Some([1.0, 1.0, 1.0]),
            [2.0, 2.0, 2.0],
            Some(Hand::Right),
            14.0,
            1.0,
            [0.0, 0.0, -1.0],
        );
        assert_eq!(p.angles, [9.0, 9.0, 9.0]);
        assert_eq!(p.hand, Hand::Left);
        let p = grapple_pose(
            true,
            None,
            None,
            Some([1.0, 1.0, 1.0]),
            [2.0, 2.0, 2.0],
            None,
            14.0,
            1.0,
            [0.0, 0.0, -1.0],
        );
        assert_eq!(p.angles, [1.0, 1.0, 1.0]);
        assert_eq!(p.hand, Hand::Right);
        let p = grapple_pose(
            true,
            None,
            None,
            None,
            [2.0, 2.0, 2.0],
            Some(Hand::Center),
            14.0,
            1.0,
            [0.0, 0.0, -1.0],
        );
        assert_eq!(p.angles, [2.0, 2.0, 2.0]);
        assert_eq!(p.hand, Hand::Center);
        // Non-aim ignores weapon input.
        let p = grapple_pose(
            false,
            Some([9.0, 9.0, 9.0]),
            Some(Hand::Left),
            Some([1.0, 1.0, 1.0]),
            [2.0, 2.0, 2.0],
            Some(Hand::Right),
            14.0,
            1.0,
            [0.0, 0.0, -1.0],
        );
        assert_eq!(p.angles, [1.0, 1.0, 1.0]);
        assert_eq!(p.hand, Hand::Right);
    }

    #[test]
    fn anchor_order() {
        assert_eq!(
            grapple_anchor(true, Some("func_door"), Some("brush"), true, false),
            GrappleAnchor::World
        );
        assert_eq!(
            grapple_anchor(false, Some("bodyque"), Some("box"), true, false),
            GrappleAnchor::Corpse
        );
        assert_eq!(
            grapple_anchor(false, Some("info_flag_team1"), Some("box"), false, false),
            GrappleAnchor::Brush
        );
        assert_eq!(
            grapple_anchor(false, Some("info_flag_team1"), Some("box"), true, false),
            GrappleAnchor::Box
        );
        assert_eq!(
            grapple_anchor(false, Some("func_door"), Some("box"), false, false),
            GrappleAnchor::Brush
        );
        assert_eq!(
            grapple_anchor(false, Some("func_door"), Some("box"), true, true),
            GrappleAnchor::Player
        );
        assert_eq!(
            grapple_anchor(false, Some("monster_soldier"), Some("none"), true, true),
            GrappleAnchor::None
        );
        assert_eq!(
            grapple_anchor(false, Some("monster_soldier"), Some("brush"), true, false),
            GrappleAnchor::Brush
        );
        assert_eq!(
            grapple_anchor(false, Some("monster_soldier"), Some("trigger"), true, false),
            GrappleAnchor::None
        );
        assert_eq!(
            grapple_anchor(false, None, None, true, false),
            GrappleAnchor::None
        );
    }

    #[test]
    fn dead_volume_previous() {
        assert!(grapple_dead(true, false, 100.0));
        assert!(grapple_dead(false, true, 0.0));
        assert!(grapple_dead(false, true, -5.0));
        assert!(!grapple_dead(false, true, 1.0));
        assert!(!grapple_dead(false, false, 0.0));
        assert_eq!(grapple_volume(1), 0.2);
        assert_eq!(grapple_volume(0), 1.0);
        assert_eq!(grapple_volume(-1), 1.0);
        assert_eq!(grapple_previous_velocity(None), ZERO);
        assert_eq!(
            grapple_previous_velocity(Some([1.0, 2.0, 3.0])),
            [1.0, 2.0, 3.0]
        );
    }

    #[test]
    fn capture_restore_roundtrip() {
        let live = CtfGrappleState {
            grapple: Some((3, 2)),
            grapple_state: GrapplePhase::Pull,
            grapple_release_time: 7.5,
            grapple_no_knockback: Some(false),
        };
        let saved = capture_ctf_grapple(&live);
        assert_eq!(
            saved.grapple,
            Some(SavedActor {
                slot: 3,
                generation: 2
            })
        );
        let restored = restore_ctf_grapple(&saved, &|s| Some((s.slot, s.generation))).unwrap();
        assert_eq!(restored, live);
        let err = restore_ctf_grapple(&saved, &|_| None).unwrap_err();
        assert_eq!(err, "Q2 checkpoint references missing actor 3:2");
        let lm = LmctfGrappleState {
            hook: None,
            hook_state: 2,
            hook_length: 41.0,
            hook_held: true,
        };
        let lm_saved = capture_lmctf_grapple(&lm);
        assert_eq!(lm_saved.hook, None);
        let lm_rest = restore_lmctf_grapple(&lm_saved, &|_| None).unwrap();
        assert_eq!(lm_rest, lm);
    }

    #[test]
    fn body_velocity() {
        let mut host = MockHost {
            body: RefCell::new(Some(BodyState {
                origin: [1.0, 2.0, 3.0],
                angles: [0.0, 0.0, 0.0],
                velocity: [0.0, 0.0, 0.0],
                bounds_min: [-1.0, -1.0, -1.0],
                bounds_max: [1.0, 1.0, 1.0],
                ground: None,
            })),
            owned: RefCell::new(Some((5, 1))),
            writes: RefCell::new(Vec::new()),
            links: RefCell::new(Vec::new()),
        };
        assert!(grapple_velocity(&mut host, (5, 1), [9.0, 9.0, 9.0]).unwrap());
        assert_eq!(host.writes.borrow().len(), 1);
        assert_eq!(host.links.borrow().len(), 1);
        let no_body = MockHost {
            body: RefCell::new(None),
            owned: RefCell::new(Some((5, 1))),
            writes: RefCell::new(Vec::new()),
            links: RefCell::new(Vec::new()),
        };
        assert_eq!(
            grapple_body(&no_body, (5, 1)).unwrap_err(),
            "Grapple owner requires an existing shared body"
        );
        let unowned = MockHost {
            body: RefCell::new(Some(BodyState {
                origin: [0.0, 0.0, 0.0],
                angles: [0.0, 0.0, 0.0],
                velocity: [0.0, 0.0, 0.0],
                bounds_min: [0.0, 0.0, 0.0],
                bounds_max: [0.0, 0.0, 0.0],
                ground: None,
            })),
            owned: RefCell::new(None),
            writes: RefCell::new(Vec::new()),
            links: RefCell::new(Vec::new()),
        };
        let mut unowned = unowned;
        assert!(!grapple_velocity(&mut unowned, (5, 1), [1.0, 1.0, 1.0]).unwrap());
    }

    #[test]
    fn adapter_wiring() {
        let native = MockNative {
            hand: None,
            dead: false,
            old_velocity: None,
            weapon_angles: Some([4.0, 5.0, 6.0]),
            weapon_hand: Some(Hand::Center),
            silencer: 0,
            gravity: 800.0,
            predicted: RefCell::new(Vec::new()),
            emitted: RefCell::new(Vec::new()),
            noised: RefCell::new(Vec::new()),
        };
        let adapter = native_grapple_hooks(native, true);
        let game = MockGame {
            entity: Some(GrappleEntity {
                actor: (1, 0),
                classname: "player".to_string(),
                solid: "box".to_string(),
                view_height: 14.0,
                gravity: 1.0,
                gravity_vector: [0.0, 0.0, -1.0],
            }),
            view: None,
            world: (0, 0),
            is_player: true,
            combat: None,
        };
        let pose = adapter.pose((1, 0), &game).unwrap();
        assert_eq!(pose.angles, [4.0, 5.0, 6.0]);
        assert_eq!(pose.hand, Hand::Center);
        assert_eq!(adapter.anchor((1, 0), &game), GrappleAnchor::Player);
        assert_eq!(adapter.anchor((0, 0), &game), GrappleAnchor::World);
        assert!(!adapter.dead((1, 0), &game));
        assert_eq!(adapter.previous_velocity((1, 0)), ZERO);
        assert_eq!(adapter.volume((1, 0)), 1.0);
        assert_eq!(adapter.gravity(), 800.0);
        adapter.emit(GrappleCableEvent {
            actor: (1, 0),
            start: [0.0, 0.0, 0.0],
            end: [1.0, 1.0, 1.0],
            offset: [0.0, 0.0, 0.0],
        });
        adapter.set_grapple_prediction((1, 0), true);
        assert_eq!(adapter.hooks.emitted.borrow().len(), 1);
        assert_eq!(adapter.hooks.predicted.borrow().len(), 1);
        // Missing entity errors like TS.
        let game2 = MockGame {
            entity: None,
            view: None,
            world: (0, 0),
            is_player: false,
            combat: None,
        };
        assert_eq!(
            adapter.pose((9, 0), &game2).unwrap_err(),
            "Native grapple binding requires its source player entity"
        );
    }
}
