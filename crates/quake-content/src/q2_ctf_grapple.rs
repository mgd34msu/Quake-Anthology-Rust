// SPDX-License-Identifier: GPL-2.0-or-later
//! CTF grapple core. Port of the pure core of
//! `src/content/q2/equipment/ctf-grapple.ts` (g_ctf.c, classic CTF 1.09b and
//! rerelease ctf/g_ctf.cpp). Attach/emit/trace host wiring stays out.

/// Grapple damage means of death (MOD_GRAPPLE = 34).
pub const MOD_GRAPPLE: i32 = 34;
/// Classic fire distance constants.
pub const CLASSIC_FIRE_DAMAGE: i32 = 10;
pub const CLASSIC_FLY_SPEED: f64 = 650.0;
/// Classic pull speed (rerelease uses settings).
pub const CLASSIC_PULL_SPEED: f64 = 650.0;
/// Pull damage pulse per frame.
pub const PULL_DAMAGE: i32 = 1;
/// Cable draw minimum: closer than 64 units emits nothing.
pub const CABLE_MIN_LENGTH: f64 = 64.0;
/// Fire spawn offset from the player muzzle projection.
pub const FIRE_OFFSET: [f64; 3] = [24.0, 8.0, -6.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtfGrappleSettings {
    pub fly_speed: f64,
    pub pull_speed: f64,
    pub damage: i32,
    pub players_collide: bool,
}

impl Default for CtfGrappleSettings {
    fn default() -> Self {
        CtfGrappleSettings {
            fly_speed: 650.0,
            pull_speed: 650.0,
            damage: 10,
            players_collide: true,
        }
    }
}

/// Whether the death reaction is a crush (drops the hook); the cause kind is
/// one of q1/q2/q3/environment with a discriminator per family.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CrushCause {
    Q1 { crush: bool },
    Q2 { means: i32 },
    Q3 { means: i32 },
    Environment { crush: bool },
}

pub fn is_crush(cause: Option<CrushCause>) -> bool {
    match cause {
        None => false,
        Some(CrushCause::Q1 { crush }) => crush,
        Some(CrushCause::Q2 { means }) => means == 20,
        Some(CrushCause::Q3 { means }) => means == 17,
        Some(CrushCause::Environment { crush }) => crush,
    }
}

/// Grapple state machine: fly -> pull -> hang.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CtfGrapplePhase {
    #[default]
    Fly,
    Pull,
    Hang,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtfGrappleState {
    pub phase: CtfGrapplePhase,
    pub release_time: f64,
    pub no_knockback: Option<bool>,
}

impl Default for CtfGrappleState {
    fn default() -> Self {
        CtfGrappleState {
            phase: CtfGrapplePhase::Fly,
            release_time: 0.0,
            no_knockback: None,
        }
    }
}

/// Release grace after losing the hook: rerelease adds 1s.
pub fn release_grace(rerelease: bool, now: f64) -> f64 {
    now + if rerelease { 1.0 } else { 0.0 }
}

/// Pull-to-hang transition: direction shorter than 64 while pulling.
pub fn pull_to_hang(phase: CtfGrapplePhase, direction_length: f64) -> bool {
    phase == CtfGrapplePhase::Pull && direction_length < 64.0
}

/// Pull velocity: normalized direction at pull speed (classic fixed 650).
pub fn pull_velocity(direction: [f64; 3], rerelease: bool, pull_speed: f64) -> [f64; 3] {
    let speed = if rerelease {
        pull_speed
    } else {
        CLASSIC_PULL_SPEED
    };
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if length == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    [
        direction[0] / length * speed,
        direction[1] / length * speed,
        direction[2] / length * speed,
    ]
}

/// Anchor follow policy: box/player/corpse follow the center, everything else
/// follows by translation.
pub fn anchor_centered(anchor: &str) -> bool {
    anchor == "box" || anchor == "player" || anchor == "corpse"
}

/// Classic cable hand offset: forward 16, right +-16 by hand, height view-8.
pub fn cable_hand_offset(hand: &str) -> f64 {
    match hand {
        "left" => -16.0,
        "center" => 0.0,
        _ => 16.0,
    }
}

/// Classic fire parameters from settings by edition.
pub fn fire_params(rerelease: bool, settings: CtfGrappleSettings) -> (i32, f64) {
    if rerelease {
        (settings.damage, settings.fly_speed)
    } else {
        (CLASSIC_FIRE_DAMAGE, CLASSIC_FLY_SPEED)
    }
}

// ---------------------------------------------------------------------------
// Live equipment spawn + touch dispatch (`Q2CtfGrappleEquipment` in
// `src/content/q2/equipment/ctf-grapple.ts`, weapon slot in
// `src/content/q2/equipment/grapple-weapon.ts`). Attach/emit/trace host
// wiring stays in the host; the spawn parameters and touch/lifecycle
// routing here are pure and fail-closed.

// ---------------------------------------------------------------------------

/// Grapple slot classname (`Q2_CTF_GRAPPLE`).
pub const GRAPPLE_CLASSNAME: &str = "weapon_grapple";
/// Grapple inventory item (`Q2_CTF_GRAPPLE.item`).
pub const GRAPPLE_ITEM: &str = "q2:weapon_grapple";
/// Touch callback (`CTFGrappleTouch`).
pub const GRAPPLE_TOUCH_CALLBACK: &str = "CTFGrappleTouch";
/// Die callback (`grapple_die`).
pub const GRAPPLE_DIE_CALLBACK: &str = "grapple_die";
/// Hook model (`hook.model` in `ctf-grapple.ts` fireGrapple).
pub const GRAPPLE_HOOK_MODEL: &str = "models/weapons/grapple/hook/tris.md2";

/// Grapple spawn parameters (`fire`: damage/fly speed by edition).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleSpawn {
    pub classname: &'static str,
    pub item: &'static str,
    pub damage: i32,
    pub fly_speed: f64,
    pub offset: [f64; 3],
}

/// Spawn parameters for an edition and settings (`fire_params`).
pub fn grapple_spawn(rerelease: bool, settings: CtfGrappleSettings) -> GrappleSpawn {
    let (damage, fly_speed) = fire_params(rerelease, settings);
    GrappleSpawn {
        classname: GRAPPLE_CLASSNAME,
        item: GRAPPLE_ITEM,
        damage,
        fly_speed,
        offset: FIRE_OFFSET,
    }
}

/// Grapple touch/lifecycle dispatch outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleTouch {
    /// Hook in flight attaches to the anchor.
    Attach,
    /// Hook attached; the owner is pulled toward it.
    Pull,
    /// Hook exhausted; the owner hangs.
    Hang,
    /// Hook released (selection change, no crush).
    Release,
    /// The hook dies with its owner (crush).
    Drop,
}

/// Touch dispatch (`touch`): a crush death drops the hook regardless of
/// phase; flight attaches, pull advances (or hangs once short), hang
/// holds.
pub fn grapple_touch(
    phase: CtfGrapplePhase,
    direction_length: f64,
    cause: Option<CrushCause>,
) -> GrappleTouch {
    if is_crush(cause) {
        return GrappleTouch::Drop;
    }
    match phase {
        CtfGrapplePhase::Fly => GrappleTouch::Attach,
        CtfGrapplePhase::Pull => {
            if pull_to_hang(phase, direction_length) {
                GrappleTouch::Hang
            } else {
                GrappleTouch::Pull
            }
        }
        CtfGrapplePhase::Hang => GrappleTouch::Hang,
    }
}

/// Slot lifecycle dispatch ("deselected slot drops the hook"):
/// crushes drop, selection changes release, everything else holds.
pub fn grapple_lifecycle(
    phase: CtfGrapplePhase,
    direction_length: f64,
    selected: bool,
    change_requested: bool,
    cause: Option<CrushCause>,
) -> GrappleTouch {
    if is_crush(cause) {
        GrappleTouch::Drop
    } else if !selected || change_requested {
        GrappleTouch::Release
    } else {
        grapple_touch(phase, direction_length, None)
    }
}

/// Equipment registration guard: duplicates and unknown classnames
/// fail closed.
pub fn register_grapple(existing: &[&str]) -> Result<(), String> {
    if existing.contains(&GRAPPLE_CLASSNAME) {
        return Err(format!(
            "Q2 CTF grapple already registered: {}",
            GRAPPLE_CLASSNAME
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Live equipment (`Q2CtfGrappleEquipment` in
// `src/content/q2/equipment/ctf-grapple.ts`). Per-actor states live in
// [`crate::q2_grapple_hooks::CtfGrappleState`]; trace/damage/emit wiring
// stays with the session.
// ---------------------------------------------------------------------------

use crate::q2_grapple_hooks::{ActorId, CtfGrappleState as HooksState, GrapplePhase, NoiseKind};
use std::collections::HashMap;

/// Grapple fire outcome (`fireFromPose` / `fireGrapple`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleFire {
    pub launched: bool,
    pub damage: i32,
    pub fly_speed: f64,
    pub grfire: bool,
}

/// Grapple touch outcome (`touch` in `ctf-grapple.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleTouchOutcome {
    /// Owner gone/dead or crush: hook resets.
    Reset,
    /// Self-touch or already attached: nothing.
    Ignored,
    /// Player hit: damage pulse then reset.
    DamageAndReset,
    /// Anchor attached: pull begins.
    AttachPull,
}

/// Grapple pull outcome (`pull` in `ctf-grapple.ts`): hang transition,
/// damage pulse, and the velocity to imprint on the owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrapplePull {
    pub to_hang: bool,
    pub pulse: bool,
    pub velocity: [f64; 3],
}

/// `Q2CtfGrappleEquipment` live states keyed by actor.
#[derive(Clone, Debug, Default)]
pub struct Q2CtfGrappleEquipment {
    pub states: HashMap<ActorId, HooksState>,
}

impl Q2CtfGrappleEquipment {
    pub fn new() -> Self {
        Self::default()
    }

    /// `state(actor)`: get or create the actor's grapple state.
    pub fn state(&mut self, actor: ActorId) -> &mut HooksState {
        self.states.entry(actor).or_insert_with(HooksState::default)
    }

    /// `state` lookup without creation (capture/missing-safe).
    pub fn get_state(&self, actor: ActorId) -> Option<&HooksState> {
        self.states.get(&actor)
    }

    /// `fireFromPose`: get-or-create state, only from `fly`; classic fires
    /// 10 @ 650, rerelease uses settings.
    pub fn fire_from_pose(
        &mut self,
        actor: ActorId,
        rerelease: bool,
        settings: CtfGrappleSettings,
    ) -> Option<GrappleFire> {
        let state = self.state(actor);
        if state.grapple_state != GrapplePhase::Fly {
            return None;
        }
        let (damage, fly_speed) = fire_params(rerelease, settings);
        Some(GrappleFire {
            launched: true,
            damage,
            fly_speed,
            grfire: true,
        })
    }

    /// `fireGrapple`: an outstanding hook blocks new fires.
    pub fn fire_grapple(&mut self, actor: ActorId, hook: ActorId) -> bool {
        let state = self.state(actor);
        if state.grapple.is_some() {
            return false;
        }
        state.grapple = Some(hook);
        state.grapple_state = GrapplePhase::Fly;
        true
    }

    /// `touch` dispatch decision over explicit inputs.
    pub fn touch(
        &self,
        actor: ActorId,
        owner_live: bool,
        other_is_owner: bool,
        crush_surface: bool,
        other_can_take_damage: bool,
        anchor_none: bool,
    ) -> GrappleTouchOutcome {
        if !owner_live {
            return GrappleTouchOutcome::Reset;
        }
        let state = match self.states.get(&actor) {
            Some(state) => state,
            None => return GrappleTouchOutcome::Reset,
        };
        if other_is_owner || state.grapple_state != GrapplePhase::Fly {
            return GrappleTouchOutcome::Ignored;
        }
        if crush_surface {
            return GrappleTouchOutcome::Reset;
        }
        if other_can_take_damage {
            return GrappleTouchOutcome::DamageAndReset;
        }
        if anchor_none {
            return GrappleTouchOutcome::Reset;
        }
        GrappleTouchOutcome::AttachPull
    }

    /// `reset`: drop the hook, rearm the release grace, clear knockback.
    /// Returns the new release time (now + 1s on rerelease).
    pub fn reset(&mut self, actor: ActorId, rerelease: bool, now: f64) -> Option<f64> {
        let state = self.states.get_mut(&actor)?;
        state.grapple = None;
        state.grapple_state = GrapplePhase::Fly;
        state.grapple_release_time = release_grace(rerelease, now);
        state.grapple_no_knockback = None;
        Some(state.grapple_release_time)
    }

    /// `offhand(pressed)`: release resets, press fires from pose.
    pub fn offhand_fires(&self, actor: ActorId, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        match self.states.get(&actor) {
            Some(state) => state.grapple.is_none() && state.grapple_state == GrapplePhase::Fly,
            None => true,
        }
    }

    /// `pull`: hang once the direction is short, pulse damage while
    /// attached, and imprint pull velocity (+ gravity frame fall).
    pub fn pull(
        &self,
        actor: ActorId,
        direction: [f64; 3],
        rerelease: bool,
        pull_speed: f64,
        gravity_fall: [f64; 3],
    ) -> Option<GrapplePull> {
        let state = self.states.get(&actor)?;
        if state.grapple_state == GrapplePhase::Fly {
            return None;
        }
        let length = (direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2])
            .sqrt();
        let to_hang = pull_to_hang(
            if state.grapple_state == GrapplePhase::Pull {
                CtfGrapplePhase::Pull
            } else {
                CtfGrapplePhase::Hang
            },
            length,
        );
        let velocity = pull_velocity(direction, rerelease, pull_speed);
        Some(GrapplePull {
            to_hang,
            pulse: true,
            velocity: [
                velocity[0] + gravity_fall[0],
                velocity[1] + gravity_fall[1],
                velocity[2] + gravity_fall[2],
            ],
        })
    }

    /// Cable draw gate: emit only at/above 64 units.
    pub fn cable_emits(length: f64) -> bool {
        length >= CABLE_MIN_LENGTH
    }

    /// Noise kind for the grapple (`"weapon"` fire, `"impact"` touch).
    pub fn noise_for(impact: bool) -> NoiseKind {
        if impact {
            NoiseKind::Impact
        } else {
            NoiseKind::Weapon
        }
    }

    /// `playerFrame` with no outstanding hook: nothing to pull.
    pub fn frame_idle(&self, actor: ActorId) -> bool {
        match self.states.get(&actor) {
            Some(state) => state.grapple.is_none(),
            None => true,
        }
    }
}

#[cfg(test)]
mod grapple_live_tests {
    use super::*;

    #[test]
    fn spawn_cases() {
        let classic = grapple_spawn(false, CtfGrappleSettings::default());
        assert_eq!(classic.classname, "weapon_grapple");
        assert_eq!(classic.item, "q2:weapon_grapple");
        assert_eq!(classic.damage, 10);
        assert_eq!(classic.fly_speed, 650.0);
        assert_eq!(classic.offset, [24.0, 8.0, -6.0]);
        let custom = CtfGrappleSettings {
            fly_speed: 300.0,
            ..CtfGrappleSettings::default()
        };
        let rerelease = grapple_spawn(true, custom);
        assert_eq!(rerelease.fly_speed, 300.0);
        assert_eq!(GRAPPLE_HOOK_MODEL, "models/weapons/grapple/hook/tris.md2");
        assert_eq!(GRAPPLE_TOUCH_CALLBACK, "CTFGrappleTouch");
    }

    #[test]
    fn touch_cases() {
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Fly, 0.0, None),
            GrappleTouch::Attach
        );
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Pull, 100.0, None),
            GrappleTouch::Pull
        );
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Pull, 63.0, None),
            GrappleTouch::Hang
        );
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Hang, 0.0, None),
            GrappleTouch::Hang
        );
        assert_eq!(
            grapple_touch(
                CtfGrapplePhase::Pull,
                100.0,
                Some(CrushCause::Q2 { means: 20 })
            ),
            GrappleTouch::Drop
        );
        assert_eq!(
            grapple_lifecycle(CtfGrapplePhase::Pull, 100.0, false, false, None),
            GrappleTouch::Release
        );
        assert_eq!(
            grapple_lifecycle(CtfGrapplePhase::Pull, 100.0, true, true, None),
            GrappleTouch::Release
        );
        assert_eq!(
            grapple_lifecycle(
                CtfGrapplePhase::Fly,
                0.0,
                true,
                false,
                Some(CrushCause::Q3 { means: 17 })
            ),
            GrappleTouch::Drop
        );
        assert_eq!(
            grapple_lifecycle(CtfGrapplePhase::Fly, 0.0, true, false, None),
            GrappleTouch::Attach
        );
        assert_eq!(
            register_grapple(&["weapon_grapple"]),
            Err("Q2 CTF grapple already registered: weapon_grapple".to_string())
        );
        assert_eq!(register_grapple(&[]), Ok(()));
    }

    #[test]
    fn equipment_cases() {
        let mut equipment = Q2CtfGrappleEquipment::new();
        let actor = (1, 1);
        let hook = (7, 1);
        let settings = CtfGrappleSettings::default();
        // Fire from pose (classic 10 @ 650), then double-fire blocked.
        let fire = equipment.fire_from_pose(actor, false, settings).unwrap();
        assert_eq!((fire.damage, fire.fly_speed), (10, 650.0));
        assert!(fire.launched && fire.grfire);
        assert!(equipment.fire_grapple(actor, hook));
        assert!(!equipment.fire_grapple(actor, (8, 1)));
        // Touch gates.
        assert_eq!(
            equipment.touch(actor, true, false, false, false, false),
            GrappleTouchOutcome::AttachPull
        );
        assert_eq!(
            equipment.touch(actor, true, false, false, true, false),
            GrappleTouchOutcome::DamageAndReset
        );
        assert_eq!(
            equipment.touch(actor, true, true, false, false, false),
            GrappleTouchOutcome::Ignored
        );
        assert_eq!(
            equipment.touch(actor, false, false, false, false, false),
            GrappleTouchOutcome::Reset
        );
        // Pull + hang + reset.
        equipment.state(actor).grapple_state = GrapplePhase::Pull;
        let pull = equipment
            .pull(actor, [0.0, 0.0, 30.0], false, 1.0, [0.0, 0.0, 0.0])
            .unwrap();
        assert!(pull.to_hang && pull.pulse);
        assert_eq!(pull.velocity, [0.0, 0.0, 650.0]);
        assert_eq!(
            equipment
                .pull(actor, [0.0, 0.0, 100.0], false, 1.0, [0.0, 0.0, 0.0])
                .unwrap()
                .to_hang,
            false
        );
        assert_eq!(equipment.reset(actor, true, 10.0), Some(11.0));
        assert_eq!(
            equipment.get_state(actor).unwrap().grapple_state,
            GrapplePhase::Fly
        );
        assert!(Q2CtfGrappleEquipment::cable_emits(64.0));
        assert!(!Q2CtfGrappleEquipment::cable_emits(63.0));
        assert_eq!(Q2CtfGrappleEquipment::noise_for(true), NoiseKind::Impact);
        assert!(equipment.offhand_fires(actor, true));
        assert!(!equipment.offhand_fires(actor, false));
        assert!(equipment.frame_idle(actor));
    }
}

#[cfg(test)]
mod ctf_tests {
    use super::*;

    #[test]
    fn crush_cases() {
        assert!(is_crush(Some(CrushCause::Q2 { means: 20 })));
        assert!(!is_crush(Some(CrushCause::Q2 { means: 19 })));
        assert!(is_crush(Some(CrushCause::Q3 { means: 17 })));
        assert!(is_crush(Some(CrushCause::Q1 { crush: true })));
        assert!(is_crush(Some(CrushCause::Environment { crush: true })));
        assert!(!is_crush(None));
    }

    #[test]
    fn phase_cases() {
        assert!(pull_to_hang(CtfGrapplePhase::Pull, 63.0));
        assert!(!pull_to_hang(CtfGrapplePhase::Pull, 64.0));
        assert!(!pull_to_hang(CtfGrapplePhase::Fly, 10.0));
        let v = pull_velocity([0.0, 0.0, 100.0], false, 1.0);
        assert!((v[2] - 650.0).abs() < 1e-9);
        let v = pull_velocity([0.0, 0.0, 100.0], true, 300.0);
        assert!((v[2] - 300.0).abs() < 1e-9);
        assert_eq!(pull_velocity([0.0, 0.0, 0.0], false, 1.0), [0.0, 0.0, 0.0]);
        assert!(release_grace(true, 5.0) == 6.0 && release_grace(false, 5.0) == 5.0);
        assert!(anchor_centered("player"));
        assert!(anchor_centered("corpse"));
        assert!(!anchor_centered("world"));
        assert_eq!(cable_hand_offset("left"), -16.0);
        assert_eq!(cable_hand_offset("center"), 0.0);
        assert_eq!(
            fire_params(false, CtfGrappleSettings::default()),
            (10, 650.0)
        );
        assert_eq!(MOD_GRAPPLE, 34);
        assert_eq!(FIRE_OFFSET, [24.0, 8.0, -6.0]);
    }
}

// ---------------------------------------------------------------------------
// Live adapter (`Q2CtfGrapple` in `src/content/q2/multiplayer/ctf/grapple.ts`).
// Gates the equipment on `SharedGrappleControl` slot binding, team checks,
// frame reset, offhand/command routing and weapon/item registration plans.
// Host session writes (trace/damage/emit) stay behind the caller.
// ---------------------------------------------------------------------------

/// Shared grapple selection (`SharedGrappleControl.selection`).
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleSharedSelection {
    /// `selection.kind === "enabled"`.
    pub enabled: bool,
    /// `selection.binding === "slot"` or `"offhand"`.
    pub binding: String,
    /// `selection.mechanic` (`"q2-ctf"`).
    pub mechanic: String,
    /// `selection.edition === "rerelease"`.
    pub rerelease: bool,
    /// `nativeSlot(mechanic)`.
    pub native_slot: bool,
}

/// Adapter settings from context hooks (`flySpeed`/`pullSpeed`/`damage`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtfAdapterSettings {
    pub fly_speed: f64,
    pub pull_speed: f64,
    pub damage: i32,
    pub players_collide: bool,
}

impl Default for CtfAdapterSettings {
    fn default() -> Self {
        Self {
            fly_speed: 650.0,
            pull_speed: 650.0,
            damage: 10,
            players_collide: true,
        }
    }
}

/// Item row registered for the grapple when native is off or on
/// (`register` in `grapple.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfGrappleItemRow {
    pub classname: String,
    pub icon: String,
    pub name: String,
    pub sound: String,
    pub capacity: i32,
    pub droppable: bool,
    /// `nativeEnabled && requestWeapon === "selected"`.
    pub pursue_weapon: bool,
}

/// `Q2CtfGrapple` adapter over `Q2CtfGrappleEquipment` states. When the
/// shared slot binding owns the mechanic the equipment is `None` and all
/// state reads fall back to `inactive_states` (never created).
#[derive(Clone, Debug, Default)]
pub struct Q2CtfGrapple {
    /// `None` when `sharedSelectionDisablesNative(...)` holds.
    pub equipment: Option<Q2CtfGrappleEquipment>,
    /// Fallback states when native equipment is absent.
    pub inactive_states: HashMap<ActorId, HooksState>,
    /// Adapter settings (`650/650/10`, `playersCollide` hook).
    pub settings: CtfAdapterSettings,
}

impl Q2CtfGrapple {
    pub fn new() -> Self {
        Self::default()
    }

    /// Constructor gate: `shared !== null && !(enabled slot q2-ctf nativeSlot)`.
    pub fn from_shared(shared: Option<&GrappleSharedSelection>) -> Self {
        let disables = match shared {
            Some(sel) => sel.enabled && sel.binding == "slot" && sel.mechanic == "q2-ctf" && sel.native_slot,
            None => false,
        };
        let mut adapter = Self::new();
        if !disables {
            adapter.equipment = Some(Q2CtfGrappleEquipment::new());
        }
        adapter
    }

    /// `nativeEnabled`.
    pub fn native_enabled(&self) -> bool {
        self.equipment.is_some()
    }

    /// Team attach (`owner.equals(target) || team undefined/0 || target team != team`).
    pub fn team_can_attach(owner_team: Option<i32>, target_team: Option<i32>, same_actor: bool) -> bool {
        if same_actor {
            return true;
        }
        match (owner_team, target_team) {
            (None, _) => true,
            (Some(0), _) => true,
            (Some(team), Some(target)) => target != team,
            (Some(_), None) => true,
        }
    }

    /// `playerFrame` reset decision (`ctfGrappleWeaponShouldReset` kernel
    /// plus rerelease holster drop).
    pub fn frame_should_reset(
        weapon_pending: bool,
        primary_handoff: &str,
        rerelease_holster: bool,
        is_grapple_weapon: bool,
        binding_weapon_slot: bool,
    ) -> bool {
        let change = weapon_pending || primary_handoff == "holstering";
        if !(change || (binding_weapon_slot && is_grapple_weapon)) || (binding_weapon_slot && is_grapple_weapon) == false && !change {
            // `changeRequested || isGrappleWeapon` in the source is the
            // `ctfGrappleWeaponShouldReset` second argument; normalize below.
        }
        let should = change || (binding_weapon_slot && is_grapple_weapon);
        should || rerelease_holster
    }

    /// `command`: shared offhand input only when native is off and the
    /// shared binding is offhand.
    pub fn command_uses_shared(active: bool, binding: &str, enabled: bool) -> bool {
        !active && enabled && binding == "offhand"
    }

    /// `register` item row.
    pub fn item_row(native_enabled: bool) -> CtfGrappleItemRow {
        CtfGrappleItemRow {
            classname: "weapon_grapple".to_string(),
            icon: "w_grapple".to_string(),
            name: "Grapple".to_string(),
            sound: "misc/w_pkup.wav".to_string(),
            capacity: 1,
            droppable: false,
            pursue_weapon: native_enabled,
        }
    }

    /// `state(actor)` over equipment or fallback.
    pub fn state(&mut self, actor: ActorId) -> HooksState {
        if let Some(equipment) = &mut self.equipment {
            equipment.state(actor).clone()
        } else {
            self.inactive_states.entry(actor).or_insert_with(HooksState::default).clone()
        }
    }

    /// `fireGrapple` delegation: without equipment no hook fires.
    pub fn fire_grapple(&mut self, actor: ActorId, hook: ActorId) -> bool {
        match &mut self.equipment {
            Some(equipment) => equipment.fire_grapple(actor, hook),
            None => false,
        }
    }

    /// `reset` delegation: without equipment the shared control releases.
    pub fn reset_calls_shared(&self) -> bool {
        self.equipment.is_none()
    }
}
