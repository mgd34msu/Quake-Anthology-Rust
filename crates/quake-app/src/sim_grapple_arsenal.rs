// NEEDS-LIB-REGISTRATION: pub mod sim_grapple_arsenal; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Grapple stepping and per-actor arsenal/equipment orchestration.
//!
//! Ports the `SharedSimulation` slices in
//! `src/app/bootstrap/simulation/runtime.ts` (`beginNativeEquipmentFrame`,
//! `equipmentPlayerAvailable`, `admitGrapple`, `equipmentWeaponInput`,
//! `nativeWeaponStep`, `qvmWeaponStep`) and the `GrappleRuntime`
//! stepping in `src/app/bootstrap/simulation/grapple-runtime.ts`.
//! The live entity games (`Q1EntityServices` / `Q2EntityServices` /
//! `QvmGrappleSource`) and the `Q1/Q2/Q3SelectedArsenal` weapons stay
//! behind their owners; this module owns the portable orchestration:
//! per-actor control edges, the enabled/slot/offhand step dispatch,
//! the teleport observation, the alive/respawn gate, and the
//! arsenal-step input shaping. Checkpoint shapes are the
//! `quake-persistence` `grapple_checkpoint` codec.

use std::collections::HashMap;

use quake_content::q2_grapple::{create_grapple_weapon_state, GrappleWeaponState};

/// Grapple mechanic source kind (`GrappleSource.kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleKind {
    Q1Threewave,
    Q2Ctf,
    Q2Lmctf,
    Q3Qvm,
}

impl GrappleKind {
    pub fn name(self) -> &'static str {
        match self {
            GrappleKind::Q1Threewave => "q1-threewave",
            GrappleKind::Q2Ctf => "q2-ctf",
            GrappleKind::Q2Lmctf => "q2-lmctf",
            GrappleKind::Q3Qvm => "q3-qvm",
        }
    }
}

/// Offhand vs slot binding (`selection.binding`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleBinding {
    Offhand,
    Slot,
}

/// One per-actor grapple control (`GrappleControl` in
/// `grapple-runtime.ts`): edge latches plus the movement carry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GrappleControl {
    pub teleport_bit: Option<i64>,
    pub jump: bool,
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
    pub previous_velocity: [f64; 3],
    pub prediction_suppressed: bool,
}

impl GrappleControl {
    pub fn initial() -> Self {
        Self::default()
    }
}

/// Offhand input edge latching (`GrappleRuntime.input`): `pressed`
/// rises on a held edge, `released` on a release edge, both sticky
/// until the next step consumes them.
pub fn grapple_input(control: &mut GrappleControl, held: bool) -> Result<(), String> {
    let previous = *control;
    control.held = held;
    control.pressed = previous.pressed || (held && !previous.held);
    control.released = previous.released || (!held && previous.held);
    Ok(())
}

/// Teleport observation (`observeTeleport`): a changed teleport bit
/// clears the control (the `release` control half); the tether half
/// is `grapple_release_action`. The new bit is then latched.
pub fn grapple_observe_teleport(control: &mut GrappleControl, bit: i64) -> bool {
    let changed = control.teleport_bit.is_some_and(|old| old != bit);
    if changed {
        grapple_release_control(control);
    }
    grapple_set_teleport(control, bit);
    changed
}

pub fn grapple_set_teleport(control: &mut GrappleControl, bit: i64) {
    control.teleport_bit = Some(bit);
}

/// Release (`release` control half): clears the held edge and the
/// prediction suppression. The tether half (core release/reset/abort)
/// is `grapple_release_action`.
pub fn grapple_release_control(control: &mut GrappleControl) {
    control.held = false;
    control.pressed = false;
    control.released = false;
    control.prediction_suppressed = false;
}

/// Tether release action per source kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleReleaseAction {
    CoreRelease,
    CoreReset,
    CoreAbort,
    QvmRelease,
    None,
}

/// Release dispatch: Q1 releases the core, Q2-CTF resets, Q2-LMCTF
/// aborts, Q3-QVM releases the provider; no hook means nothing to
/// do except for Q1.
pub fn grapple_release_action(kind: GrappleKind, hook_present: bool) -> GrappleReleaseAction {
    if kind == GrappleKind::Q1Threewave {
        return GrappleReleaseAction::CoreRelease;
    }
    if !hook_present {
        return GrappleReleaseAction::None;
    }
    match kind {
        GrappleKind::Q2Ctf => GrappleReleaseAction::CoreReset,
        GrappleKind::Q2Lmctf => GrappleReleaseAction::CoreAbort,
        GrappleKind::Q3Qvm => GrappleReleaseAction::QvmRelease,
        GrappleKind::Q1Threewave => GrappleReleaseAction::CoreRelease,
    }
}

/// Step decision (`GrappleRuntime.step`): the outcome for one actor.
/// `Release` clears the control; `OffhandFire` fires the offhand
/// branch; `QvmRelease`/`Slot`/`Idle` map onto their TS branches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleStep {
    Release,
    QvmRelease,
    Slot,
    OffhandFire,
    Idle,
    NoControl,
}

/// Offhand step dispatch: disabled releases; missing control is a
/// no-op; slot takes the slot branch first; a released Q3-QVM edge
/// releases through the game; any other released edge releases; a
/// non-held actor idles; otherwise edges clear and the mechanic
/// fires (Q1/Q2-CTF/Q2-LMCTF/Q3-QVM fire branches collapse to
/// `OffhandFire`, with per-kind detail in `grapple_offhand_detail`).
pub fn grapple_step(
    control: Option<&GrappleControl>,
    kind: GrappleKind,
    binding: GrappleBinding,
    enabled: bool,
) -> GrappleStep {
    let Some(state) = control else {
        return GrappleStep::NoControl;
    };
    if !enabled {
        return GrappleStep::Release;
    }
    if binding == GrappleBinding::Slot {
        return GrappleStep::Slot;
    }
    if state.released && kind == GrappleKind::Q3Qvm {
        return GrappleStep::QvmRelease;
    }
    if state.released {
        return GrappleStep::Release;
    }
    if !state.held {
        return GrappleStep::Idle;
    }
    GrappleStep::OffhandFire
}

/// Offhand fire detail per source kind.
pub fn grapple_offhand_detail(kind: GrappleKind) -> &'static str {
    match kind {
        GrappleKind::Q1Threewave => "fire-on-pressed-then-trail",
        GrappleKind::Q2Ctf => "offhand-on-pressed-then-player-frame",
        GrappleKind::Q2Lmctf => "fire-on-pressed-or-hook",
        GrappleKind::Q3Qvm => "fire-on-pressed",
    }
}

/// Pulling state (`pulling`): Q1 delegates to the core, Q2-CTF pulls
/// unless the grapple state is `fly`, Q2-LMCTF pulls at hook state 2,
/// Q3-QVM delegates to the game.
pub fn grapple_pulling(kind: GrappleKind, state: Option<&str>) -> bool {
    match kind {
        GrappleKind::Q1Threewave | GrappleKind::Q3Qvm => state == Some("pulling"),
        GrappleKind::Q2Ctf => state.is_some_and(|s| s != "fly"),
        GrappleKind::Q2Lmctf => state == Some("hook-held"),
    }
}

/// Gravity scale (`gravityScale`): only Q2-LMCTF scales gravity.
pub fn grapple_gravity_scales(kind: GrappleKind) -> bool {
    kind == GrappleKind::Q2Lmctf
}

/// Grapple weapon item by mechanic (`weapon()`).
pub fn grapple_weapon_item(kind: GrappleKind) -> &'static str {
    match kind {
        GrappleKind::Q1Threewave => "q1:ctf/weapon/grapple",
        GrappleKind::Q2Ctf => "q2:weapon_grapple",
        GrappleKind::Q2Lmctf => "q2:weapon_hook",
        GrappleKind::Q3Qvm => "q3:weapon_grapplinghook",
    }
}

/// LMCTF pulling from the hook state (`pulling`): hook state 2 holds.
pub fn grapple_lmctf_pulling(hook_state: i64) -> bool {
    hook_state == 2
}

/// Admit failure (`GrappleRuntime.admit`): an unlive actor or a
/// missing body throws this.
pub const GRAPPLE_ADMIT_ERROR: &str = "Grapple needs an admitted actor and body";

/// Admit gate: the actor must be live with a body before its
/// control is installed.
pub fn grapple_admit_ok(is_live: bool, has_body: bool) -> bool {
    is_live && has_body
}

// ---------------------------------------------------------------------------
// Slot-bound weapon animation (`GrappleWeaponAnimation` in
// `grapple-runtime.ts`): Q2 start values, kick latch, frame timing,
// the per-kind slot-step decisions (`stepSlot`), and `weaponView`.
// ---------------------------------------------------------------------------

/// Slot weapon animation (`GrappleWeaponAnimation`): the Q2 grapple
/// weapon state plus the next-frame clock and the last kick latch.
/// The live `Q2GrappleWeapon` instance stays with its owner; this
/// is the portable clock/kick half.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleWeaponAnimation {
    pub state: GrappleWeaponState,
    pub next_frame_at: f64,
    pub kick_origin: [f64; 3],
    pub kick_pitch: f64,
}

impl GrappleWeaponAnimation {
    /// Admit-time start (`bindWeapon` initial animation: fresh weapon
    /// state, frame 0, zero kick).
    pub fn initial() -> Self {
        Self {
            state: create_grapple_weapon_state(),
            next_frame_at: 0.0,
            kick_origin: [0.0; 3],
            kick_pitch: 0.0,
        }
    }

    /// Kick latch (`kick: (origin, pitch) => ...`): the last fire kick.
    pub fn set_kick(&mut self, origin: [f64; 3], pitch: f64) {
        self.kick_origin = origin;
        self.kick_pitch = pitch;
    }
}

/// Q1 slot view model (`weaponView` Q1 branch).
pub const GRAPPLE_Q1_VIEW_MODEL: &str = "progs/v_star.mdl";

/// Slot weapon view (`weaponView`): path, frame, and kick latch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleWeaponView {
    pub path: &'static str,
    pub frame: i32,
    pub kick_origin: [f64; 3],
    pub kick_pitch: f64,
}

/// Q1 slot view: the threewave view model at the core weapon frame.
pub fn grapple_q1_view(frame: i32) -> GrappleWeaponView {
    GrappleWeaponView {
        path: GRAPPLE_Q1_VIEW_MODEL,
        frame,
        kick_origin: [0.0; 3],
        kick_pitch: 0.0,
    }
}

/// Q2 slot view: the weapon definition view model at the animation
/// frame, carrying the last kick latch.
pub fn grapple_q2_view(
    view_model: &'static str,
    animation: &GrappleWeaponAnimation,
) -> GrappleWeaponView {
    GrappleWeaponView {
        path: view_model,
        frame: animation.state.animation.frame,
        kick_origin: animation.kick_origin,
        kick_pitch: animation.kick_pitch,
    }
}

/// Q3 slot-step outcome (`stepSlot` Q3 branch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleSlotAction {
    Release,
    Fire,
    Idle,
}

/// Q3 slot decision: a released edge or a deselected slot releases;
/// a pressed, available, non-holstered actor fires; anything else
/// idles.
pub fn grapple_q3_slot_step(
    released_edge: bool,
    selected: bool,
    available: bool,
    pressed: bool,
    holstered: bool,
) -> GrappleSlotAction {
    if released_edge || !selected {
        return GrappleSlotAction::Release;
    }
    if selected && available && pressed && !holstered {
        return GrappleSlotAction::Fire;
    }
    GrappleSlotAction::Idle
}

/// Q1 slot attack gate (`stepSlot` Q1 branch): the weapon attacks on
/// a selected, held actor. The weapon animate and the core trail
/// run unconditionally; only the attack is conditional.
pub fn grapple_q1_slot_attack(selected: bool, held: bool) -> bool {
    selected && held
}

/// Q2 slot frame due (`stepSlot` Q2 branch): the rerelease edition
/// steps every frame; otherwise the next-frame clock must be due.
pub fn grapple_q2_slot_frames(rerelease: bool, now: f64, next_frame_at: f64) -> bool {
    rerelease || now + 0.000001 >= next_frame_at
}

/// Next-frame clock advance (`stepSlot`): 0.1s later, millisecond
/// rounded.
pub fn grapple_next_frame(next_frame_at: f64) -> f64 {
    ((next_frame_at + 0.1) * 1000.0).round() / 1000.0
}

/// Q2 resume clock (`handoff` resume): the next frame lands 0.1s
/// after now, millisecond rounded.
pub fn grapple_resume_next_frame(now: f64) -> f64 {
    ((now + 0.1) * 1000.0).round() / 1000.0
}

/// Q2 slot plan (`stepSlot` Q2 branch): whether the weapon frame
/// steps, and the `weapon.step({ attack: held })` input for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleQ2SlotPlan {
    pub stepped: bool,
    pub attack: bool,
}

/// Q2 slot step: a pressed, selected edge latches the attack; a due
/// frame advances the next-frame clock. The live `weapon.step` and
/// `weapon.playerFrame` stay with the weapon owner.
pub fn grapple_q2_slot_step(
    animation: &mut GrappleWeaponAnimation,
    pressed: bool,
    selected: bool,
    held: bool,
    now: f64,
    rerelease: bool,
) -> GrappleQ2SlotPlan {
    if pressed && selected {
        animation.state.animation.latched_attack = true;
    }
    if grapple_q2_slot_frames(rerelease, now, animation.next_frame_at) {
        animation.next_frame_at = grapple_next_frame(animation.next_frame_at);
        return GrappleQ2SlotPlan {
            stepped: true,
            attack: held,
        };
    }
    GrappleQ2SlotPlan {
        stepped: false,
        attack: false,
    }
}

/// Per-actor grapple controls over one frame, keyed by saved actor.
#[derive(Clone, Debug, Default)]
pub struct GrappleRuntime {
    pub controls: HashMap<i64, GrappleControl>,
}

impl GrappleRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn admit(&mut self, actor: i64) {
        self.controls.insert(actor, GrappleControl::initial());
    }

    pub fn release_actor(&mut self, actor: i64) {
        self.controls.remove(&actor);
    }

    pub fn input(&mut self, actor: i64, held: bool) -> Result<(), String> {
        let Some(control) = self.controls.get_mut(&actor) else {
            return Err("Actor has no selected offhand grapple".to_string());
        };
        grapple_input(control, held)
    }

    /// Control-half release (`release`): clears the held edge and
    /// the prediction suppression but keeps the control. Tether
    /// dispatch is `grapple_release_action`; full per-slot teardown
    /// is `release_actor`.
    pub fn release(&mut self, actor: i64) {
        if let Some(control) = self.controls.get_mut(&actor) {
            grapple_release_control(control);
        }
    }

    /// Teleport observation (`observeTeleport`): no-op without a
    /// control; a changed bit clears the control and returns `true`.
    pub fn observe_teleport(&mut self, actor: i64, bit: i64) -> bool {
        match self.controls.get_mut(&actor) {
            Some(control) => grapple_observe_teleport(control, bit),
            None => false,
        }
    }

    /// Jump latch (`jump`).
    pub fn jump(&self, actor: i64) -> bool {
        self.controls
            .get(&actor)
            .map(|control| control.jump)
            .unwrap_or(false)
    }

    /// Jump latch write (`setJump`): no-op without a control.
    pub fn set_jump(&mut self, actor: i64, jump: bool) {
        if let Some(control) = self.controls.get_mut(&actor) {
            control.jump = jump;
        }
    }

    /// Held edge (`held`).
    pub fn held(&self, actor: i64) -> bool {
        self.controls
            .get(&actor)
            .map(|control| control.held)
            .unwrap_or(false)
    }

    /// Previous velocity (`previousVelocity`): zero without a control.
    pub fn previous_velocity(&self, actor: i64) -> [f64; 3] {
        self.controls
            .get(&actor)
            .map(|control| control.previous_velocity)
            .unwrap_or([0.0; 3])
    }

    /// Previous velocity write (`setPreviousVelocity`): no-op
    /// without a control.
    pub fn set_previous_velocity(&mut self, actor: i64, velocity: [f64; 3]) {
        if let Some(control) = self.controls.get_mut(&actor) {
            control.previous_velocity = velocity;
        }
    }

    /// Prediction suppression (`prediction`).
    pub fn prediction(&self, actor: i64) -> bool {
        self.controls
            .get(&actor)
            .map(|control| control.prediction_suppressed)
            .unwrap_or(false)
    }

    /// Prediction suppression write (`setPrediction`): no-op
    /// without a control.
    pub fn set_prediction(&mut self, actor: i64, suppressed: bool) {
        if let Some(control) = self.controls.get_mut(&actor) {
            control.prediction_suppressed = suppressed;
        }
    }

    pub fn step(
        &mut self,
        actor: i64,
        kind: GrappleKind,
        binding: GrappleBinding,
        enabled: bool,
    ) -> GrappleStep {
        let step = grapple_step(self.controls.get(&actor), kind, binding, enabled);
        match step {
            // The generic release branch clears held/prediction too
            // (`release`); the Q3-QVM offhand branch clears only the
            // pressed/released edges before `game.release` and keeps
            // held/prediction.
            GrappleStep::Release => {
                if let Some(control) = self.controls.get_mut(&actor) {
                    grapple_release_control(control);
                }
            }
            GrappleStep::QvmRelease => {
                if let Some(control) = self.controls.get_mut(&actor) {
                    control.pressed = false;
                    control.released = false;
                }
            }
            GrappleStep::OffhandFire | GrappleStep::Slot => {
                if let Some(control) = self.controls.get_mut(&actor) {
                    control.pressed = false;
                    control.released = false;
                }
            }
            _ => {}
        }
        step
    }
}

// ---------------------------------------------------------------------------
// SharedSimulation per-actor arsenal/equipment orchestration
// (`runtime.ts`): availability, respawn gates, frame-begin dispatch,
// and the arsenal-step input shaping.
// ---------------------------------------------------------------------------

/// Equipment offer is no longer available: `admitGrapple` is a
/// no-op when the selection is disabled, so the admit slot is only
/// configured for `slot` bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentAction {
    AdmitGrapple,
    HandGrenadeRespawn,
    ReleaseGrapple,
    StepHandGrenade,
    None,
}

/// `equipmentPlayerAvailable`: the strategy doorstep wins when
/// present; otherwise the actor needs a live, non-intermission,
/// non-cutscene player with positive health.
pub fn equipment_player_available(
    strategy_available: Option<bool>,
    player_present: bool,
    intermission: bool,
    cutscene: bool,
    health: f64,
) -> bool {
    if let Some(available) = strategy_available {
        return available;
    }
    player_present && !intermission && !cutscene && health > 0.0
}

/// Respawn gate (`beginNativeEquipmentFrame`): an available actor
/// whose last recorded liveness was `false` respawns hand grenades,
/// releases any stale grapple, and re-admits the grapple.
pub fn equipment_respawn_gate(available: bool, alive: Option<bool>) -> bool {
    available && alive == Some(false)
}

/// Lifecycles a hand-grenade step reads (`stepHandGrenade`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentLifecycle {
    Alive,
    Dead,
    Removing,
}

/// Hand-grenade lifecycle for this frame: alive players step alive,
/// dead players step dead.
pub fn equipment_lifecycle(available: bool) -> EquipmentLifecycle {
    if available {
        EquipmentLifecycle::Alive
    } else {
        EquipmentLifecycle::Dead
    }
}

/// Frame-begin gate: with no grapple and no grenades there is
/// nothing to orchestrate (`beginNativeEquipmentFrame` early-out).
pub fn equipment_frame_active(grapple: bool, grenades: bool) -> bool {
    grapple || grenades
}

// ---------------------------------------------------------------------------
// Per-actor arsenal-step input shaping (`nativeWeaponStep` /
// `qvmWeaponStep` / `equipmentWeaponInput`): the attack gate and the
// command rewrite shared by both paths.
// ---------------------------------------------------------------------------

/// The command a selected-arsenal step runs with: buttons carry the
/// attack bit only when the step is active and reached the attack
/// decision; otherwise bit 0 clears. The gauntlet rule (Q3 gauntlet)
/// needs the attack bit, activity, and positive health.
#[derive(Clone, Debug, PartialEq)]
pub struct ArsenalStep {
    pub buttons: i64,
    pub gauntlet_hit: bool,
    pub haste: bool,
    pub quad_until: f64,
    pub elapsed_ms: f64,
}

/// Q3 gauntlet gate: active Q3 source weapon 1 with the attack bit
/// and positive health counts as a gauntlet hit.
pub fn gauntlet_gate(
    active: bool,
    arsenal_q3: bool,
    source_weapon: i64,
    buttons: i64,
    health: f64,
) -> bool {
    active && arsenal_q3 && source_weapon == 1 && buttons & 1 != 0 && health > 0.0
}

/// Shared `nativeWeaponStep` / `qvmWeaponStep` command rewrite.
/// Native zeroes quad/haste; QVM keeps the typed environment. Both
/// mask bit 0 when inactive.
pub fn arsenal_step(
    active: bool,
    reached_decision: bool,
    buttons: i64,
    quad_until: f64,
    haste: bool,
    arsenal_q3: bool,
    source_weapon: i64,
    health: f64,
    elapsed_ms: f64,
) -> ArsenalStep {
    let effective_active = active && reached_decision;
    let out_buttons = if effective_active {
        buttons
    } else {
        buttons & !1
    };
    ArsenalStep {
        buttons: out_buttons,
        gauntlet_hit: gauntlet_gate(
            effective_active,
            arsenal_q3,
            source_weapon,
            out_buttons,
            health,
        ),
        haste,
        quad_until,
        elapsed_ms,
    }
}

/// `equipmentWeaponInput` guest-UI haste rule: haste until (seconds)
/// beats the current time, or the foreign match flags haste.
pub fn equipment_haste(haste_until_ms: f64, time_seconds: f64, foreign_haste: bool) -> bool {
    haste_until_ms > time_seconds * 1000.0 || foreign_haste
}

/// `equipmentWeaponInput` ducked rule: the live body max z below
/// standing (32) means ducked.
pub fn equipment_ducked(body_max_z: Option<f64>) -> bool {
    body_max_z.unwrap_or(32.0) < 32.0
}

/// `equipmentWeaponInput` guest-UI quad rule: undefined powerup
/// until reads as 0.
pub fn equipment_quad(quad_until: Option<f64>) -> f64 {
    quad_until.unwrap_or(0.0)
}

/// `admitGrapple` slot gate: only `slot` bindings configure the
/// inventory item and weapon slot; `offhand` only admits.
pub fn grapple_slot_configures(binding: GrappleBinding) -> bool {
    binding == GrappleBinding::Slot
}

/// `primaryHandoff` dispatch: the selected arsenal wins over the
/// strategy when present.
pub fn primary_handoff_source(selected_arsenal: bool) -> &'static str {
    if selected_arsenal {
        "selected-arsenal"
    } else {
        "strategy"
    }
}
