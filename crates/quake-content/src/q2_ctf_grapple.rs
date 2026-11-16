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

/// Item row registered for the grapple (`register` in `grapple.ts`:
/// `kind: "custom"`, `pickup: () => false`).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfGrappleItemRow {
    pub kind: String,
    pub classname: String,
    pub model: String,
    pub icon: String,
    pub name: String,
    pub sound: String,
    pub rotate: bool,
    pub respawn: i32,
    pub capacity: i32,
    pub quantity: i32,
    pub coop_stay: bool,
    pub droppable: bool,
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

    /// Native slot selection: `selection.kind === "enabled" &&
    /// binding === "slot" && mechanic === "q2-ctf" && nativeSlot("q2-ctf")`.
    pub fn native_slot_selection(shared: Option<&GrappleSharedSelection>) -> bool {
        match shared {
            Some(sel) => {
                sel.enabled && sel.binding == "slot" && sel.mechanic == "q2-ctf" && sel.native_slot
            }
            None => false,
        }
    }

    /// Constructor gate: equipment is `null` when `shared !== null &&
    /// !(enabled slot q2-ctf nativeSlot)`.
    pub fn from_shared(shared: Option<&GrappleSharedSelection>) -> Self {
        let disables = shared.is_some() && !Self::native_slot_selection(shared);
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

    /// `playerFrame` selected argument: `binding === "weapon-slot" &&
    /// weapon.weapon === "grapple"`.
    pub fn frame_selected(binding_weapon_slot: bool, weapon_name: &str) -> bool {
        binding_weapon_slot && weapon_name == "grapple"
    }

    /// `playerFrame` change argument: `pending !== null ||
    /// primaryHandoff === "holstering" || (rerelease && holster)`.
    pub fn frame_change_requested(
        weapon_pending: bool,
        primary_handoff: &str,
        rerelease: bool,
        holster: bool,
    ) -> bool {
        weapon_pending || primary_handoff == "holstering" || (rerelease && holster)
    }

    /// `ctfGrappleWeaponShouldReset`: `selected && !changeRequested &&
    /// phase !== "firing" && phase !== "activating"`.
    pub fn frame_should_reset(
        selected: bool,
        change_requested: bool,
        phase_firing: bool,
        phase_activating: bool,
    ) -> bool {
        selected && !change_requested && !phase_firing && !phase_activating
    }

    /// On a `playerFrame` reset the rerelease adapter re-queues the
    /// current weapon: `rerelease && primaryHandoff === "active"` sets
    /// `pending = weapon`.
    pub fn frame_reset_sets_pending(rerelease: bool, primary_handoff: &str) -> bool {
        rerelease && primary_handoff == "active"
    }

    /// `weaponFrame` change request: `pending !== null ||
    /// primaryHandoff === "holstering"` (latched holster is `false`).
    pub fn weapon_frame_change_requested(weapon_pending: bool, primary_handoff: &str) -> bool {
        weapon_pending || primary_handoff == "holstering"
    }

    /// `weaponFrame` prepareDrop: rerelease while active performs
    /// `pending ??= weapon`.
    pub fn prepare_drop_pending(
        rerelease: bool,
        primary_handoff: &str,
        pending: Option<String>,
        weapon: &str,
    ) -> Option<String> {
        if rerelease && primary_handoff == "active" && pending.is_none() {
            Some(weapon.to_string())
        } else {
            pending
        }
    }

    /// `command`: shared offhand input only when native is off and the
    /// shared binding is offhand.
    pub fn command_uses_shared(active: bool, binding: &str, enabled: bool) -> bool {
        !active && enabled && binding == "offhand"
    }

    /// `register` weapon definition edition: the rerelease definition
    /// only when `shared.selection` is enabled rerelease.
    pub fn weapon_definition_rerelease(shared: Option<&GrappleSharedSelection>) -> bool {
        match shared {
            Some(sel) => sel.enabled && sel.rerelease,
            None => false,
        }
    }

    /// `register` item row (registered whether native is on or off).
    pub fn item_row() -> CtfGrappleItemRow {
        CtfGrappleItemRow {
            kind: "custom".to_string(),
            classname: "weapon_grapple".to_string(),
            model: String::new(),
            icon: "w_grapple".to_string(),
            name: "Grapple".to_string(),
            sound: "misc/w_pkup.wav".to_string(),
            rotate: false,
            respawn: 0,
            capacity: 1,
            quantity: 0,
            coop_stay: true,
            droppable: false,
        }
    }

    /// Item `use`: `nativeEnabled && entity !== null &&
    /// requestWeapon(entity, game, "grapple") === "selected"`.
    pub fn use_succeeds(native_enabled: bool, entity_present: bool, request_selected: bool) -> bool {
        native_enabled && entity_present && request_selected
    }

    /// Constructor settings closure: `650/650/10` with
    /// `playersCollide: inputs.get(actor)?.playersCollide !== false`.
    pub fn adapter_settings(players_collide_input: Option<bool>) -> CtfAdapterSettings {
        CtfAdapterSettings {
            players_collide: players_collide_input != Some(false),
            ..CtfAdapterSettings::default()
        }
    }

    /// `state(actor)`: equipment state, or a fresh default when native
    /// is off (`?? new CtfGrappleState()`, never stored).
    pub fn state(&mut self, actor: ActorId) -> HooksState {
        if let Some(equipment) = &mut self.equipment {
            equipment.state(actor).clone()
        } else {
            HooksState::default()
        }
    }

    /// `states` getter source: equipment states when native, else the
    /// inactive fallback map.
    pub fn states_is_equipment(&self) -> bool {
        self.equipment.is_some()
    }

    /// `callbacks` getter: equipment callbacks, or `{}` when native is off.
    pub fn callbacks_present(&self) -> bool {
        self.equipment.is_some()
    }

    /// `offhand` delegation: equipment offhand when native, else the
    /// shared `command` route.
    pub fn offhand_uses_command(&self) -> bool {
        self.equipment.is_none()
    }

    /// `touch` delegation: without equipment the contact is dropped.
    pub fn touch_delegates(&self) -> bool {
        self.equipment.is_some()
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

// ---------------------------------------------------------------------------
// Live remainder (`Q2CtfGrappleEquipment` in
// `src/content/q2/equipment/ctf-grapple.ts`): sound/loop requests,
// knockback save/restore, reset routing, release cleanup, touch damage
// and attach plans, hook spawn spec with the launch-trace short circuit,
// cable geometry, and pull follow/damage/hang kernels. Host calls
// (emit/trace/damage/attach) stay with the caller; every value below is
// the exact pure decision the source makes around them.
// ---------------------------------------------------------------------------

use crate::q2_grapple_hooks::GrappleAnchor;

/// One-shot grapple sound names (`sound(..., file)` in `ctf-grapple.ts`).
pub const SOUND_GRFIRE: &str = "grfire";
pub const SOUND_GRRESET: &str = "grreset";
pub const SOUND_GRPULL: &str = "grpull";
pub const SOUND_GRHIT: &str = "grhit";
pub const SOUND_GRHURT: &str = "grhurt";
pub const SOUND_GRHANG: &str = "grhang";
/// Rerelease loop paths (`loop(hook, game, path)`).
pub const LOOP_GRFLY: &str = "weapons/grapple/grfly.wav";
pub const LOOP_GRPULL: &str = "weapons/grapple/grpull.wav";
pub const LOOP_GRHANG: &str = "weapons/grapple/grhang.wav";
/// Sound channels: loops on 0, one-shots on 1.
pub const SOUND_CHANNEL_LOOP: i32 = 0;
pub const SOUND_CHANNEL_ONCE: i32 = 1;
/// Touch/pull damage knockback and world flags (`game.damage(...)`).
pub const GRAPPLE_KNOCKBACK: i32 = 1;
pub const GRAPPLE_DAMAGE_FLAGS: i32 = 0;
/// Sky/crush surface flag (`contact.surface.nativeFlags & 4`).
pub const SURFACE_SKY_FLAG: i32 = 4;
/// Rerelease hook flags (`hook.flags |= 0x800 | 0x100000`).
pub const RERELEASE_HOOK_FLAGS: i32 = 0x800 | 0x100000;
/// Hook spawn classname/solid/motion (`fireGrapple`).
pub const HOOK_SPAWN_CLASSNAME: &str = "grapple";
pub const HOOK_SOLID: &str = "box";
pub const HOOK_MOTION: &str = "fly-missile";
/// Solid once attached (`game.solid(hook, "none")` in `touch`).
pub const ATTACHED_SOLID: &str = "none";
/// Classic launch-trace backoff (`scale(direction, -10)`).
pub const LAUNCH_BACKOFF: f64 = -10.0;
/// Rerelease cable projection offset (`{ x: 7, y: 2, z: -9 }`).
pub const CABLE_RERELEASE_OFFSET: [f64; 3] = [7.0, 2.0, -9.0];
/// Classic cable forward reach (`scale(axes.forward, 16)`).
pub const CABLE_CLASSIC_FORWARD: f64 = 16.0;

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn vlen(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// One-shot sound request (`sound(entity, owner, game, file, reliable)`):
/// `weapons/grapple/<file>.wav` on channel 1; reliable only on classic.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleSound {
    pub path: String,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub reliable: bool,
}

pub fn grapple_sound(file: &str, volume: f64, rerelease: bool, reliable: bool) -> GrappleSound {
    GrappleSound {
        path: format!("weapons/grapple/{file}.wav"),
        channel: SOUND_CHANNEL_ONCE,
        volume,
        attenuation: 1.0,
        reliable: !rerelease && reliable,
    }
}

/// Loop transition (`loop(hook, game, path)`): same path is a no-op,
/// otherwise stop the old loop (when non-empty) and start the new one
/// (when non-empty) on channel 0.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopTransition {
    pub stop: Option<String>,
    pub start: Option<String>,
    pub next_sound: String,
    pub channel: i32,
}

pub fn loop_transition(current: &str, next: &str) -> LoopTransition {
    if current == next {
        return LoopTransition {
            stop: None,
            start: None,
            next_sound: current.to_string(),
            channel: SOUND_CHANNEL_LOOP,
        };
    }
    LoopTransition {
        stop: if current.is_empty() {
            None
        } else {
            Some(current.to_string())
        },
        start: if next.is_empty() {
            None
        } else {
            Some(next.to_string())
        },
        next_sound: next.to_string(),
        channel: SOUND_CHANNEL_LOOP,
    }
}

/// `restoreKnockback`: the saved value to write back, only when a value
/// was saved and the owner resolves with a combat record; the caller
/// clears the saved slot either way.
pub fn restore_knockback_value(
    saved: Option<bool>,
    owner_resolvable: bool,
    has_combat: bool,
) -> Option<bool> {
    match saved {
        Some(value) if owner_resolvable && has_combat => Some(value),
        _ => None,
    }
}

/// Rerelease `pull` knockback capture: `if (saved === null)
/// saved = combat.noKnockback ?? false`, then traits force `true`.
pub fn capture_no_knockback(saved: Option<bool>, current: Option<bool>) -> Option<bool> {
    match saved {
        Some(value) => Some(value),
        None => Some(current.unwrap_or(false)),
    }
}

/// `resetHook` outcome: ownerless or stateless hooks are only removed;
/// owned hooks reset state (grreset when the owner is live with a body,
/// loop stop, classic prediction clear, detach, remove).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResetHookOutcome {
    RemoveOnly,
    ResetAndRemove {
        sound_grreset: bool,
        release_time: f64,
        clear_classic_prediction: bool,
    },
}

pub fn reset_hook_outcome(
    has_owner: bool,
    has_state_grapple: bool,
    owner_live_with_body: bool,
    rerelease: bool,
    now: f64,
) -> ResetHookOutcome {
    if !has_owner || !has_state_grapple {
        return ResetHookOutcome::RemoveOnly;
    }
    ResetHookOutcome::ResetAndRemove {
        sound_grreset: owner_live_with_body,
        release_time: release_grace(rerelease, now),
        clear_classic_prediction: !rerelease,
    }
}

/// `reset(player)` routing: a live hook entity goes through `resetHook`;
/// a dangling grapple id clears inline; anything else is a no-op.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResetPlayerOutcome {
    ViaHook,
    DanglingClear {
        release_time: f64,
        clear_classic_prediction: bool,
    },
    Noop,
}

pub fn reset_player_outcome(
    has_hook_entity: bool,
    has_dangling_grapple: bool,
    rerelease: bool,
    now: f64,
) -> ResetPlayerOutcome {
    if has_hook_entity {
        ResetPlayerOutcome::ViaHook
    } else if has_dangling_grapple {
        ResetPlayerOutcome::DanglingClear {
            release_time: release_grace(rerelease, now),
            clear_classic_prediction: !rerelease,
        }
    } else {
        ResetPlayerOutcome::Noop
    }
}

/// `die` callback (`grapple_die`): only a crush resets the hook.
pub fn die_resets(cause: Option<CrushCause>) -> bool {
    is_crush(cause)
}

/// `offhand(player, game, pressed)`: release resets, press with an
/// outstanding hook is ignored, press without one fires from pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffhandOutcome {
    Reset,
    Ignored,
    Fire,
}

pub fn offhand_outcome(pressed: bool, has_grapple: bool) -> OffhandOutcome {
    if !pressed {
        OffhandOutcome::Reset
    } else if has_grapple {
        OffhandOutcome::Ignored
    } else {
        OffhandOutcome::Fire
    }
}

/// Sky surface gate in `touch`: `(nativeFlags & 4) !== 0` resets.
pub fn surface_resets(native_flags: Option<i32>) -> bool {
    match native_flags {
        Some(flags) => flags & SURFACE_SKY_FLAG != 0,
        None => false,
    }
}

/// Touch damage gate: `edition === "classic" || hook.damage !== 0`.
pub fn touch_damage_applies(rerelease: bool, hook_damage: i32) -> bool {
    !rerelease || hook_damage != 0
}

/// Touch damage call (`game.damage(other, hook, owner, hook.damage, 1,
/// zero, hookOrigin, normal ?? zero, MOD_GRAPPLE, 0, item)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchDamageSpec {
    pub amount: i32,
    pub knockback: i32,
    pub means: i32,
    pub flags: i32,
    pub item: &'static str,
}

pub fn touch_damage_spec(hook_damage: i32) -> TouchDamageSpec {
    TouchDamageSpec {
        amount: hook_damage,
        knockback: GRAPPLE_KNOCKBACK,
        means: MOD_GRAPPLE,
        flags: GRAPPLE_DAMAGE_FLAGS,
        item: GRAPPLE_ITEM,
    }
}

/// Attach follow (`bodies.attach` in `touch`): box/player/corpse follow
/// the center, everything else follows by translation offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachFollow {
    Center,
    Translation,
}

pub fn attach_follow(anchor: GrappleAnchor) -> AttachFollow {
    match anchor {
        GrappleAnchor::Box | GrappleAnchor::Player | GrappleAnchor::Corpse => AttachFollow::Center,
        _ => AttachFollow::Translation,
    }
}

/// Translation attach offset: `hookOrigin - bodyOrigin`.
pub fn attach_translation_offset(hook_origin: [f64; 3], body_origin: [f64; 3]) -> [f64; 3] {
    vsub(hook_origin, body_origin)
}

/// Centered anchor point: `bodyOrigin + 0.5 * (boundsMin + boundsMax)`
/// (also the `pull` follow target for centered anchors).
pub fn anchor_center(origin: [f64; 3], bounds_min: [f64; 3], bounds_max: [f64; 3]) -> [f64; 3] {
    vadd(origin, vscale(vadd(bounds_min, bounds_max), 0.5))
}

/// Sounds/effects on a successful `touch` attach: classic plays a
/// reliable `grpull` on the owner, both play `grhit` on the hook,
/// rerelease starts the `grpull` loop; sparks always emit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchAttachPlan {
    pub classic_grpull_reliable: bool,
    pub grhit: bool,
    pub rerelease_loop: Option<&'static str>,
    pub sparks: bool,
}

pub fn touch_attach_plan(rerelease: bool) -> TouchAttachPlan {
    TouchAttachPlan {
        classic_grpull_reliable: !rerelease,
        grhit: true,
        rerelease_loop: if rerelease { Some(LOOP_GRPULL) } else { None },
        sparks: true,
    }
}

/// `fireFromPose` sound timing: classic plays a reliable `grfire`
/// before launching; rerelease plays `grfire` after, only when the
/// launch succeeded. Weapon noise follows either way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireSoundPlan {
    pub before_reliable_grfire: bool,
    pub after_grfire: bool,
}

pub fn fire_sound_plan(rerelease: bool, launched: bool) -> FireSoundPlan {
    FireSoundPlan {
        before_reliable_grfire: !rerelease,
        after_grfire: rerelease && launched,
    }
}

/// Rerelease hook combat record (`combat.create` in `fireGrapple`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HookCombatSpec {
    pub health: i32,
    pub mass: i32,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub no_knockback: bool,
}

/// Hook entity spec (`fireGrapple`): `grapple` projectile, box solid,
/// fly-missile motion; rerelease adds flags, a die callback and combat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HookSpawnSpec {
    pub classname: &'static str,
    pub model: &'static str,
    pub damage: i32,
    pub effects: i32,
    pub projectile: bool,
    pub solid: &'static str,
    pub motion: &'static str,
    pub flags_or: i32,
    pub has_die: bool,
    pub combat: Option<HookCombatSpec>,
}

pub fn hook_spawn_spec(rerelease: bool, damage: i32, effects: i32) -> HookSpawnSpec {
    HookSpawnSpec {
        classname: HOOK_SPAWN_CLASSNAME,
        model: GRAPPLE_HOOK_MODEL,
        damage,
        effects,
        projectile: true,
        solid: HOOK_SOLID,
        motion: HOOK_MOTION,
        flags_or: if rerelease { RERELEASE_HOOK_FLAGS } else { 0 },
        has_die: rerelease,
        combat: if rerelease {
            Some(HookCombatSpec {
                health: 0,
                mass: 0,
                can_take_damage: true,
                invulnerable: false,
                no_knockback: true,
            })
        } else {
            None
        },
    }
}

/// Launch-trace short circuit (`fireGrapple`): `fraction < 1` backs the
/// hook off and touches immediately, returning `false`; classic backs
/// off 10 along the direction with no plane/surface, rerelease steps
/// out along the plane normal with plane and surface. A clear launch
/// starts the rerelease `grfly` loop and returns `true`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LaunchTraceOutcome {
    Launched { loop_grfly: bool },
    Blocked {
        classic_backoff: bool,
        include_plane_surface: bool,
    },
}

pub fn launch_trace_outcome(trace_fraction: f64, rerelease: bool) -> LaunchTraceOutcome {
    if trace_fraction < 1.0 {
        LaunchTraceOutcome::Blocked {
            classic_backoff: !rerelease,
            include_plane_surface: rerelease,
        }
    } else {
        LaunchTraceOutcome::Launched { loop_grfly: rerelease }
    }
}

/// Blocked-launch hook origin: classic `launchOrigin + dir * -10`,
/// rerelease `traceEnd + planeNormal`.
pub fn blocked_launch_origin(
    rerelease: bool,
    launch_origin: [f64; 3],
    direction: [f64; 3],
    trace_end: [f64; 3],
    plane_normal: [f64; 3],
) -> [f64; 3] {
    if rerelease {
        vadd(trace_end, plane_normal)
    } else {
        vadd(launch_origin, vscale(direction, LAUNCH_BACKOFF))
    }
}

/// Rerelease cable gate (`cable`): hanging emits nothing; otherwise the
/// cable runs from the `7/2/-9` projection with a zero offset.
pub fn cable_rerelease_emits(phase: GrapplePhase) -> bool {
    phase != GrapplePhase::Hang
}

/// Classic cable start: `origin + forward*16 + right*hand +
/// (0, 0, viewHeight - 8)`; the emit reuses `origin` with
/// `offset = start - origin` and is suppressed under 64 units.
pub fn cable_classic_start(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    hand: &str,
    view_height: f64,
) -> [f64; 3] {
    vadd(
        vadd(
            vadd(origin, vscale(forward, CABLE_CLASSIC_FORWARD)),
            vscale(right, cable_hand_offset(hand)),
        ),
        [0.0, 0.0, view_height - 8.0],
    )
}

pub fn cable_classic_offset(start: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    vsub(start, origin)
}

pub fn cable_classic_emits(start: [f64; 3], end: [f64; 3]) -> bool {
    vlen(vsub(start, end)) >= CABLE_MIN_LENGTH
}

/// `pull` enemy follow: centered anchors move the hook to the body
/// center, everything else copies the body velocity onto the hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyFollow {
    ToCenter,
    CopyVelocity,
}

pub fn enemy_follow(anchor: GrappleAnchor) -> EnemyFollow {
    match attach_follow(anchor) {
        AttachFollow::Center => EnemyFollow::ToCenter,
        AttachFollow::Translation => EnemyFollow::CopyVelocity,
    }
}

/// Classic `pull` damage pulse gate: classic edition only, pulse
/// enabled, target can take damage, and `canDamage(owner, enemy)`.
pub fn pull_damage_pulses(
    rerelease: bool,
    damage_pulse: bool,
    can_take_damage: bool,
    can_damage: bool,
) -> bool {
    !rerelease && damage_pulse && can_take_damage && can_damage
}

/// Pull pulse damage call (`game.damage(enemy, hook, owner, 1, 1,
/// hookVelocity, hookOrigin, zero, MOD_GRAPPLE, 0, item)` + `grhurt`).
pub fn pull_damage_spec() -> TouchDamageSpec {
    TouchDamageSpec {
        amount: PULL_DAMAGE,
        knockback: GRAPPLE_KNOCKBACK,
        means: MOD_GRAPPLE,
        flags: GRAPPLE_DAMAGE_FLAGS,
        item: GRAPPLE_ITEM,
    }
}

/// Hang transition side effect: classic suppresses prediction and
/// plays a reliable `grhang`; rerelease starts the `grhang` loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HangEffect {
    ClassicPredictionAndSound,
    RereleaseLoop,
}

pub fn hang_effect(rerelease: bool) -> HangEffect {
    if rerelease {
        HangEffect::RereleaseLoop
    } else {
        HangEffect::ClassicPredictionAndSound
    }
}

/// Pull direction: `hookOrigin - (ownerOrigin + (0, 0, viewHeight))`.
pub fn pull_direction(hook_origin: [f64; 3], owner_origin: [f64; 3], view_height: f64) -> [f64; 3] {
    vsub(hook_origin, vadd(owner_origin, [0.0, 0.0, view_height]))
}

/// Full `pull` frame velocity: pull velocity plus
/// `gravityVector * (poseGravity * hooks.gravity() * frameSeconds)`.
pub fn pull_frame_velocity(
    direction: [f64; 3],
    rerelease: bool,
    pull_speed: f64,
    gravity_vector: [f64; 3],
    pose_gravity: f64,
    hook_gravity: f64,
    frame_seconds: f64,
) -> [f64; 3] {
    vadd(
        pull_velocity(direction, rerelease, pull_speed),
        vscale(gravity_vector, pose_gravity * hook_gravity * frame_seconds),
    )
}

/// One orphan reset by `bind` release cleanup: its hook actor was
/// released, so state re-arms to fly with a fresh release time. The
/// caller restores `saved_no_knockback` and, on classic with a live
/// owner, clears grapple prediction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReleasedOrphan {
    pub owner: ActorId,
    pub release_time: f64,
    pub saved_no_knockback: Option<bool>,
    pub clear_classic_prediction: bool,
}

/// `bind` release cleanup result: the released owner's own hook to
/// loop-stop/cancel/remove (caller checks liveness), plus orphans.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseCleanup {
    pub removed_hook: Option<ActorId>,
    pub orphans: Vec<ReleasedOrphan>,
}

impl Q2CtfGrappleEquipment {
    /// `bind` `onRelease` handler: drop the released actor's own state
    /// (returning its hook), then reset every state whose grapple was
    /// the released actor.
    pub fn on_release(&mut self, released: ActorId, rerelease: bool, now: f64) -> ReleaseCleanup {
        let removed_hook = self.states.remove(&released).and_then(|state| state.grapple);
        let release_time = release_grace(rerelease, now);
        let mut orphans = Vec::new();
        for (owner, state) in &mut self.states {
            if state.grapple != Some(released) {
                continue;
            }
            state.grapple = None;
            state.grapple_state = GrapplePhase::Fly;
            state.grapple_release_time = release_time;
            orphans.push(ReleasedOrphan {
                owner: *owner,
                release_time,
                saved_no_knockback: state.grapple_no_knockback.take(),
                clear_classic_prediction: !rerelease,
            });
        }
        ReleaseCleanup {
            removed_hook,
            orphans,
        }
    }

    /// `playerFrame`: no hook entity is idle, otherwise pull runs
    /// (with the `damagePulse` argument threaded through).
    pub fn player_frame_pulls(&self, actor: ActorId) -> bool {
        match self.states.get(&actor) {
            Some(state) => state.grapple.is_some(),
            None => false,
        }
    }
}
