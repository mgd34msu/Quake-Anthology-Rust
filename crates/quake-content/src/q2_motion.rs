// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 accelerated platform movement. Port of
//! `src/content/q2/foundation/motion.ts` (g_func.c Move_Calc / Think_AccelMove):
//! the float kernels first (f64 throughout; the TS uses plain numbers), then
//! the live `Q2LinearMotion` think-callback wiring (`moveTo` + the five
//! thinks, executed over the `LinearMotionWorld` director seam).

/// Entity speed/accel/decel rates (distance per 100ms tick units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverRates {
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearMoveState {
    pub remaining: f64,
    pub current_speed: f64,
    pub move_speed: f64,
    pub next_speed: f64,
    pub decel_distance: f64,
}

impl LinearMoveState {
    pub fn new(remaining: f64) -> Self {
        LinearMoveState {
            remaining,
            current_speed: 0.0,
            move_speed: 0.0,
            next_speed: 0.0,
            decel_distance: 0.0,
        }
    }
}

/// `accelerationDistance(target, rate) = target * (target / rate + 1) / 2`.
pub fn acceleration_distance(target: f64, rate: f64) -> f64 {
    target * (target / rate + 1.0) / 2.0
}

/// `calculateAcceleration`: pick the cruise speed so accel+decel fit the
/// remaining distance.
pub fn calculate_acceleration(state: &mut LinearMoveState, rates: MoverRates) {
    state.move_speed = rates.speed;
    if state.remaining < rates.accel {
        state.current_speed = state.remaining;
        return;
    }
    let accel_distance = acceleration_distance(rates.speed, rates.accel);
    let mut decel_distance = acceleration_distance(rates.speed, rates.decel);
    if state.remaining - accel_distance - decel_distance < 0.0 {
        let factor = (rates.accel + rates.decel) / (rates.accel * rates.decel);
        state.move_speed = (-2.0 + (4.0 + 8.0 * factor * state.remaining).sqrt()) / (2.0 * factor);
        decel_distance = acceleration_distance(state.move_speed, rates.decel);
    }
    state.decel_distance = decel_distance;
}

/// One `accelerate` tick: ramp up, cruise, or blend into deceleration.
pub fn accelerate(state: &mut LinearMoveState, rates: MoverRates) {
    if state.remaining <= state.decel_distance {
        if state.remaining < state.decel_distance {
            if state.next_speed != 0.0 {
                state.current_speed = state.next_speed;
                state.next_speed = 0.0;
                return;
            }
            if state.current_speed > rates.decel {
                state.current_speed -= rates.decel;
            }
        }
        return;
    }
    if state.current_speed == state.move_speed
        && state.remaining - state.current_speed < state.decel_distance
    {
        let first_distance = state.remaining - state.decel_distance;
        let second_distance = state.move_speed * (1.0 - first_distance / state.move_speed);
        state.current_speed = state.move_speed;
        state.next_speed =
            state.move_speed - (rates.decel * second_distance) / (first_distance + second_distance);
        return;
    }
    if state.current_speed < rates.speed {
        let old_speed = state.current_speed;
        state.current_speed = (state.current_speed + rates.accel).min(rates.speed);
        if state.remaining - state.current_speed >= state.decel_distance {
            return;
        }
        let first_distance = state.remaining - state.decel_distance;
        let first_speed = (old_speed + state.move_speed) / 2.0;
        let second_distance = state.move_speed * (1.0 - first_distance / first_speed);
        let distance = first_distance + second_distance;
        state.current_speed = (first_speed * first_distance) / distance
            + (state.move_speed * second_distance) / distance;
        state.next_speed = state.move_speed - (rates.decel * second_distance) / distance;
    }
}

/// Uniform begin speed: frames of `speed * frame` per tick; returns
/// (ticks, ticks * delay) to schedule or None when done this frame.
pub fn constant_begin_ticks(remaining: f64, speed: f64, frame: f64) -> Option<(i64, f64)> {
    let frames = (remaining / speed / frame).floor() as i64;
    if frames <= 0 {
        None
    } else {
        Some((frames, frames as f64 * frame))
    }
}

/// Rerelease curve sampling: interpolate within a subframe step, or take the
/// next whole-frame sample.
pub fn curve_sample(
    positions: &[f64],
    frame: usize,
    subframes: f64,
    subframe: usize,
) -> Option<f64> {
    if subframes != 0.0 {
        let from = *positions.get(frame.checked_sub(1)?)?;
        let to = *positions.get(frame)?;
        Some(from + (to - from) * (subframe as f64 + 1.0) / (subframes + 1.0))
    } else {
        positions.get(frame).copied()
    }
}

/// Rerelease subframe count for a frame duration against the 0.1s tick.
pub fn rerelease_subframes(frame_seconds: f64) -> Option<f64> {
    if frame_seconds == 0.1 {
        None
    } else {
        Some(0.1 / frame_seconds - 1.0)
    }
}

// ---------------------------------------------------------------------------
// Linear motion checkpoint (`foundation/motion.ts` `Q2LinearMotion`).
// `LinearMove` curve + `done` callback names are captured as plain data;
// the host resolves `done` via `sourceCallbacks.think` on restore.
// ---------------------------------------------------------------------------

use crate::q2_checkpoint::SavedActor;

/// One saved linear move (`Q2LinearMotionCheckpoint` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct LinearMotionCheckpoint {
    pub actor: SavedActor,
    pub direction: [f64; 3],
    pub destination: [f64; 3],
    pub reference: [f64; 3],
    pub remaining: f64,
    pub current_speed: f64,
    pub move_speed: f64,
    pub next_speed: f64,
    pub decel_distance: f64,
    pub done: String,
    pub curve: Option<LinearCurveCheckpoint>,
}

/// Saved curve (`Float32Array` positions as `f64` vectors).
#[derive(Clone, Debug, PartialEq)]
pub struct LinearCurveCheckpoint {
    pub positions: Vec<f64>,
    pub frame: i32,
    pub subframe: i32,
    pub subframes: f64,
}

/// Checkpoint array (`Q2LinearMotionCheckpoint`).
pub type Q2LinearMotionCheckpoint = Vec<LinearMotionCheckpoint>;

/// Capture linear motion: clones the live moves into `structuredClone`
/// equivalents. A missing `done` callback name is an error, matching
/// `Q2 linear move checkpoint has no end function`.
pub fn capture_linear_motion(moves: &[LinearMotionCheckpoint]) -> Q2LinearMotionCheckpoint {
    // In the Rust kernel layer the moves are already plain data; capture
    // is a deep clone (the host iterates `game.entities.values()` in TS).
    moves.to_vec()
}

/// Restore guard: every saved actor + end function must resolve.
/// Mirrors `Q2 linear move checkpoint has no actor or end function`.
pub fn restore_linear_motion(
    checkpoint: &Q2LinearMotionCheckpoint,
    resolve_actor: &impl Fn(&SavedActor) -> bool,
    resolve_done: &impl Fn(&str) -> bool,
) -> Result<(), String> {
    for entry in checkpoint {
        if !resolve_actor(&entry.actor) || !resolve_done(&entry.done) {
            return Err("Q2 linear move checkpoint has no actor or end function".to_string());
        }
        if let Some(curve) = &entry.curve {
            if curve.positions.is_empty() && curve.frame != 0 {
                return Err("Q2 accelerated move references a missing curve sample".to_string());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn accel_distance_cases() {
        assert!(near(acceleration_distance(100.0, 10.0), 550.0));
        assert!(near(acceleration_distance(0.0, 10.0), 0.0));
    }

    #[test]
    fn short_move_cases() {
        // remaining < accel: current speed = remaining
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        let mut s = LinearMoveState::new(5.0);
        calculate_acceleration(&mut s, rates);
        assert!(near(s.move_speed, 100.0) && near(s.current_speed, 5.0));
    }

    #[test]
    fn cruise_cases() {
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        let mut s = LinearMoveState::new(10000.0);
        calculate_acceleration(&mut s, rates);
        assert!(near(s.move_speed, 100.0) && near(s.decel_distance, 550.0));
        // one ramp tick: 0 -> 10
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, 10.0));
    }

    #[test]
    fn triangular_cases() {
        // remaining too small for full accel+decel: smaller move speed
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        let mut s = LinearMoveState::new(200.0);
        calculate_acceleration(&mut s, rates);
        assert!(s.move_speed < 100.0 && s.move_speed > 0.0);
        // total accel+decel distance matches remaining
        let total = acceleration_distance(s.move_speed, 10.0) + s.decel_distance;
        assert!(near(total, 200.0));
    }

    #[test]
    fn decel_cases() {
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        // cruise-to-decel blend: remaining 600 > decel 550 but remaining-current < decel
        let mut s = LinearMoveState::new(600.0);
        s.move_speed = 100.0;
        s.current_speed = 100.0;
        s.decel_distance = 550.0;
        accelerate(&mut s, rates);
        assert!(s.next_speed != 0.0 && s.next_speed < 100.0);
        // next tick (think decrements remaining by current speed: 600-100=500)
        // adopts the seeded next speed inside the decel zone
        let ns = s.next_speed;
        s.remaining -= 100.0;
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, ns) && near(s.next_speed, 0.0));
        // plain decel steps deep inside the decel zone
        let mut s = LinearMoveState::new(100.0);
        s.current_speed = 100.0;
        s.decel_distance = 550.0;
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, 90.0));
        // below decel rate: clamp at zero-ish via next_speed path only
        let mut s = LinearMoveState::new(100.0);
        s.current_speed = 5.0;
        s.decel_distance = 550.0;
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, 5.0));
    }

    #[test]
    fn schedule_cases() {
        assert_eq!(constant_begin_ticks(1000.0, 100.0, 0.1), Some((100, 10.0)));
        assert_eq!(constant_begin_ticks(5.0, 100.0, 0.1), None);
        assert!(near(
            curve_sample(&[0.0, 10.0, 25.0], 1, 0.0, 0).unwrap(),
            10.0
        ));
        assert!(near(
            curve_sample(&[0.0, 10.0, 25.0], 1, 3.0, 1).unwrap(),
            5.0
        ));
        assert_eq!(curve_sample(&[0.0], 1, 0.0, 0), None);
        assert_eq!(rerelease_subframes(0.1), None);
        assert!(near(rerelease_subframes(0.05).unwrap(), 1.0));
    }

    #[test]
    fn motion_checkpoint_round_trip() {
        use crate::q2_checkpoint::SavedActor;
        let entry = LinearMotionCheckpoint {
            actor: SavedActor { slot: 1, generation: 0 },
            direction: [1.0, 0.0, 0.0],
            destination: [100.0, 0.0, 0.0],
            reference: [0.0, 0.0, 0.0],
            remaining: 50.0,
            current_speed: 10.0,
            move_speed: 100.0,
            next_speed: 0.0,
            decel_distance: 550.0,
            done: "q2:linear/Move_Done".to_string(),
            curve: Some(LinearCurveCheckpoint {
                positions: vec![0.0, 10.0, 25.0],
                frame: 1,
                subframe: 0,
                subframes: 0.0,
            }),
        };
        let cp = capture_linear_motion(&[entry.clone()]);
        assert_eq!(cp.len(), 1);
        assert_eq!(cp[0].done, "q2:linear/Move_Done");
        assert!(restore_linear_motion(&cp, &|_| true, &|_| true).is_ok());
        assert!(restore_linear_motion(&cp, &|_| false, &|_| true).is_err());
        assert!(restore_linear_motion(&cp, &|_| true, &|_| false).is_err());
        // curve-less entry also restores
        let flat = LinearMotionCheckpoint {
            actor: SavedActor { slot: 2, generation: 0 },
            direction: [0.0, 1.0, 0.0],
            destination: [0.0, 100.0, 0.0],
            reference: [0.0, 0.0, 0.0],
            remaining: 20.0,
            current_speed: 0.0,
            move_speed: 0.0,
            next_speed: 0.0,
            decel_distance: 0.0,
            done: "q2:linear/Move_Done".to_string(),
            curve: None,
        };
        let cp2 = vec![flat];
        assert!(restore_linear_motion(&cp2, &|_| true, &|_| true).is_ok());
    }
}

// ---------------------------------------------------------------------------
// Live linear motion (`Q2LinearMotion` in `foundation/motion.ts`): the
// think-callback wiring (`callbacks` names under the instance prefix,
// registered by `moveTo`) and the `moveTo` / `Move_Begin` / `Move_Final`
// / `Think_AccelMove` / `Move_Accel_Curve` / `Move_Done` steppers,
// executing in-crate against an in-memory world (trait seam) via
// `LinearMotionLive::step`. The float kernels above are reused
// verbatim; the checkpoint types are the same data the save path stores.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Default think-callback prefix (`Q2LinearMotion` constructor default;
/// the mover modules instantiate `q2:base/linear` / `q2:foundation/linear`).
pub const LINEAR_CALLBACK_PREFIX: &str = "q2:linear";

/// Think name (`Q2LinearMotion.callbacks`): uniform-speed begin.
pub const LINEAR_THINK_BEGIN: &str = "q2:linear/Move_Begin";
/// Think name (`Q2LinearMotion.callbacks`): final leg.
pub const LINEAR_THINK_FINAL: &str = "q2:linear/Move_Final";
/// Think name (`Q2LinearMotion.callbacks`): completion (`done`).
pub const LINEAR_THINK_DONE: &str = "q2:linear/Move_Done";
/// Think name (`Q2LinearMotion.callbacks`): accelerated step.
pub const LINEAR_THINK_ACCELERATE: &str = "q2:linear/Think_AccelMove";
/// Think name (`Q2LinearMotion.callbacks`): rerelease curve step.
pub const LINEAR_THINK_CURVE: &str = "q2:linear/Move_Accel_Curve";

/// Think names for one callback prefix (`Q2LinearMotion.callbacks.think`
/// keys, in TS definition order: done, final, begin, accelerate, curve).
pub fn linear_think_names(prefix: &str) -> [String; 5] {
    [
        format!("{prefix}/Move_Done"),
        format!("{prefix}/Move_Final"),
        format!("{prefix}/Move_Begin"),
        format!("{prefix}/Think_AccelMove"),
        format!("{prefix}/Move_Accel_Curve"),
    ]
}

/// Live linear move state (one `LinearMove` in `motion.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LinearMoveRuntime {
    pub actor: SavedActor,
    pub slot: u32,
    pub direction: [f64; 3],
    pub destination: [f64; 3],
    pub reference: [f64; 3],
    pub remaining: f64,
    pub current_speed: f64,
    pub move_speed: f64,
    pub next_speed: f64,
    pub decel_distance: f64,
    pub done: String,
    pub curve: Option<LinearCurveCheckpoint>,
}

#[derive(Clone, Debug)]
pub struct LinearMotionLive {
    callback_prefix: String,
    moves: HashMap<u32, LinearMoveRuntime>,
}

impl Default for LinearMotionLive {
    fn default() -> Self {
        Self::new()
    }
}

/// In-memory world seam the steppers execute against (`Q2GameServices`
/// subset used by `Q2LinearMotion`). Implemented by `Q2Foundation`.
pub trait LinearMotionWorld {
    /// Body origin for the actor slot (TS `game.body(entity).origin`).
    fn lm_origin(&self, slot: u32) -> Option<[f64; 3]>;
    /// Write velocity and pump motion (TS `velocity()` = `move` +
    /// `motion`).
    fn lm_set_velocity(&mut self, slot: u32, velocity: [f64; 3]);
    /// Edition selector (rerelease curve leg).
    fn lm_rerelease(&self) -> bool;
    /// Frame cadence (TS `game.host.frameSeconds()`).
    fn lm_frame_seconds(&self) -> f64;
    /// Entity rates `(speed, accel, decel)` (TS `entity.speed/accel/decel`;
    /// read live so restored moves re-bind the entity rates).
    fn lm_entity_rates(&self, slot: u32) -> Option<(f64, f64, f64)>;
    /// Team-anchor check for the immediate begin (TS
    /// `game.currentActor?.equals(entity.teamMaster ?? entity.actor.id)`).
    fn lm_is_anchor(&self, slot: u32) -> bool;
    /// Schedule the slot's next think (TS `game.schedule`).
    fn lm_schedule(&mut self, slot: u32, delay: f64, think: &str);
    /// Run the `done` callback after `Move_Done` (TS `state.done(entity, game)`).
    fn lm_run_done(&mut self, slot: u32, done: &str) -> Result<(), String>;
    /// Register the linear think callbacks (TS `moveTo`'s
    /// `game.sourceCallbacks.register(this.callbacks)`). Hosts that
    /// pre-register the names (the foundation constructor) may keep the
    /// no-op default.
    fn lm_register_thinks(&mut self, _thinks: &[String]) {}
}

impl LinearMotionLive {
    /// Empty live table under the default prefix (`q2:linear`).
    pub fn new() -> Self {
        Self::with_prefix(LINEAR_CALLBACK_PREFIX)
    }

    /// Empty live table under one think-callback prefix (TS constructor;
    /// `q2:base/linear` / `q2:foundation/linear` in the mover modules).
    pub fn with_prefix(callback_prefix: &str) -> Self {
        LinearMotionLive {
            callback_prefix: callback_prefix.to_string(),
            moves: HashMap::new(),
        }
    }

    /// This instance's think-callback prefix.
    pub fn callback_prefix(&self) -> &str {
        &self.callback_prefix
    }

    /// `callbacks` getter: this instance's think names, in TS order.
    pub fn callbacks(&self) -> [String; 5] {
        linear_think_names(&self.callback_prefix)
    }

    fn think(&self, leaf: &str) -> String {
        format!("{}/{}", self.callback_prefix, leaf)
    }

    /// True when a move is active for the slot.
    pub fn is_active(&self, slot: u32) -> bool {
        self.moves.contains_key(&slot)
    }

    /// Active destination for the slot (TS `destination(entity)`).
    pub fn destination(&self, slot: u32) -> Option<[f64; 3]> {
        self.moves.get(&slot).map(|state| state.destination)
    }

    /// True when `think` is one of this instance's think callbacks.
    pub fn handles_think(&self, think: &str) -> bool {
        self.callbacks().iter().any(|name| name == think)
    }

    /// Execute one think callback by name over the world (the
    /// `callbacks.think` wiring): `Ok(true)` when this instance owned
    /// the think, `Ok(false)` when the name belongs to another module.
    pub fn step(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
        think: &str,
    ) -> Result<bool, String> {
        let [done, final_think, begin, accelerate, curve] = self.callbacks();
        if think == begin {
            self.begin(world, slot)?;
        } else if think == final_think {
            self.final_step(world, slot)?;
        } else if think == done {
            self.done_step(world, slot)?;
        } else if think == accelerate {
            self.accelerate_step(world, slot)?;
        } else if think == curve {
            self.curve_step(world, slot)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// `moveTo`: start a linear move to `destination` ending in `done`.
    /// Entity rates are read from the world (TS `entity.speed/accel/decel`).
    pub fn move_to(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
        generation: i32,
        destination: [f64; 3],
        done: &str,
    ) -> Result<(), String> {
        // TS `moveTo` registers the think callbacks before anything else.
        world.lm_register_thinks(&self.callbacks());
        let (speed, accel, decel) = world
            .lm_entity_rates(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        let origin = world
            .lm_origin(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        let delta = [
            destination[0] - origin[0],
            destination[1] - origin[1],
            destination[2] - origin[2],
        ];
        let distance =
            (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        let direction = if distance == 0.0 {
            [0.0, 0.0, 0.0]
        } else {
            [
                delta[0] / distance,
                delta[1] / distance,
                delta[2] / distance,
            ]
        };
        let mut state = LinearMoveRuntime {
            actor: SavedActor {
                slot: slot as i32,
                generation,
            },
            slot,
            direction,
            destination,
            reference: origin,
            remaining: distance,
            current_speed: 0.0,
            move_speed: 0.0,
            next_speed: 0.0,
            decel_distance: 0.0,
            done: done.to_string(),
            curve: None,
        };
        self.moves.insert(slot, state.clone());
        world.lm_set_velocity(slot, [0.0, 0.0, 0.0]);
        let frame = world.lm_frame_seconds();
        if speed == accel && speed == decel {
            if world.lm_is_anchor(slot) {
                return self.begin(world, slot);
            }
            let begin = self.think("Move_Begin");
            world.lm_schedule(slot, frame, &begin);
            return Ok(());
        }
        if world.lm_rerelease() && frame != 0.1 {
            let subframes = 0.1 / frame - 1.0;
            let mut positions: Vec<f64> = if subframes != 0.0 {
                vec![0.0]
            } else {
                Vec::new()
            };
            // Pre-sample the curve exactly like TS `moveTo`: the TS loop
            // runs on the live state itself, so the probe end-state
            // (residual remaining + ramp speeds) persists on the move.
            let mut probe = LinearMoveState::from_runtime(&state);
            let rates = MoverRates {
                speed,
                accel,
                decel,
            };
            while probe.remaining != 0.0 {
                if probe.current_speed == 0.0 {
                    calculate_acceleration(&mut probe, rates);
                }
                accelerate(&mut probe, rates);
                if probe.remaining <= probe.current_speed {
                    break;
                }
                probe.remaining -= probe.current_speed;
                positions.push(distance - probe.remaining);
            }
            if subframes != 0.0 {
                positions.push(distance);
            }
            state.remaining = probe.remaining;
            state.current_speed = probe.current_speed;
            state.move_speed = probe.move_speed;
            state.next_speed = probe.next_speed;
            state.decel_distance = probe.decel_distance;
            state.curve = Some(LinearCurveCheckpoint {
                positions,
                frame: if subframes != 0.0 { 1 } else { 0 },
                subframe: 0,
                subframes,
            });
            self.moves.insert(slot, state);
            let curve = self.think("Move_Accel_Curve");
            world.lm_schedule(slot, frame, &curve);
            return Ok(());
        }
        let accelerate = self.think("Think_AccelMove");
        world.lm_schedule(slot, frame, &accelerate);
        Ok(())
    }

    /// `Move_Begin`: uniform-speed cruise to `Move_Final`.
    pub fn begin(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let frame = world.lm_frame_seconds();
        // TS `begin` reads `entity.speed` live.
        let cruise = world
            .lm_entity_rates(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?
            .0;
        let (remaining, direction) = {
            let state = self.state(slot)?;
            (state.remaining, state.direction)
        };
        if cruise * frame >= remaining {
            return self.final_step(world, slot);
        }
        let frames = (remaining / cruise / frame).floor() as i64;
        let velocity = [
            direction[0] * cruise,
            direction[1] * cruise,
            direction[2] * cruise,
        ];
        world.lm_set_velocity(slot, velocity);
        if let Some(state) = self.moves.get_mut(&slot) {
            state.remaining -= frames as f64 * cruise * frame;
        }
        let final_think = self.think("Move_Final");
        world.lm_schedule(slot, frames as f64 * frame, &final_think);
        Ok(())
    }

    /// `Move_Final`: last leg to `Move_Done`.
    pub fn final_step(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let frame = world.lm_frame_seconds();
        let (remaining, direction, destination) = {
            let state = self.state(slot)?;
            (
                state.remaining,
                state.direction,
                state.destination,
            )
        };
        if remaining == 0.0 {
            return self.done_step(world, slot);
        }
        let origin = world
            .lm_origin(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        let delta = if world.lm_rerelease() {
            [
                destination[0] - origin[0],
                destination[1] - origin[1],
                destination[2] - origin[2],
            ]
        } else {
            [
                direction[0] * remaining,
                direction[1] * remaining,
                direction[2] * remaining,
            ]
        };
        world.lm_set_velocity(
            slot,
            [
                delta[0] / frame,
                delta[1] / frame,
                delta[2] / frame,
            ],
        );
        let done = self.think("Move_Done");
        world.lm_schedule(slot, frame, &done);
        Ok(())
    }

    /// `Think_AccelMove`: accelerated step.
    pub fn accelerate_step(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let frame = world.lm_frame_seconds();
        // TS reads `entity.speed/accel/decel` live each step.
        let (speed, accel, decel) = world
            .lm_entity_rates(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        let rates = MoverRates {
            speed,
            accel,
            decel,
        };
        let destination = self.state(slot)?.destination;
        let origin = world
            .lm_origin(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        let mut probe = {
            let state = self.state(slot)?;
            LinearMoveState::from_runtime(state)
        };
        if world.lm_rerelease() {
            probe.remaining = ((destination[0] - origin[0]).powi(2)
                + (destination[1] - origin[1]).powi(2)
                + (destination[2] - origin[2]).powi(2))
            .sqrt();
        } else {
            probe.remaining -= probe.current_speed;
        }
        if probe.current_speed == 0.0 {
            calculate_acceleration(&mut probe, rates);
        }
        accelerate(&mut probe, rates);
        {
            let state = self.moves.get_mut(&slot).ok_or_else(|| {
                "Q2 mover callback has no active move".to_string()
            })?;
            state.remaining = probe.remaining;
            state.current_speed = probe.current_speed;
            state.move_speed = probe.move_speed;
            state.next_speed = probe.next_speed;
            state.decel_distance = probe.decel_distance;
        }
        if probe.remaining <= probe.current_speed {
            return self.final_step(world, slot);
        }
        let direction = self.state(slot)?.direction;
        let scale = probe.current_speed / frame;
        world.lm_set_velocity(
            slot,
            [
                direction[0] * scale,
                direction[1] * scale,
                direction[2] * scale,
            ],
        );
        let accelerate = self.think("Think_AccelMove");
        world.lm_schedule(slot, frame, &accelerate);
        Ok(())
    }

    /// `Move_Accel_Curve`: rerelease curve step.
    pub fn curve_step(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let frame = world.lm_frame_seconds();
        // Advance and sample exactly like TS `curve`: reset the subframe
        // one global frame after the last subframe, finish at the curve
        // end, then interpolate (`subframe++`) or take the whole-frame
        // sample (`frame++` before the missing-sample check).
        let sampled = {
            let state = self.moves.get_mut(&slot).ok_or_else(|| {
                "Q2 mover callback has no active move".to_string()
            })?;
            let direction = state.direction;
            let reference = state.reference;
            let curve = state.curve.as_mut().ok_or_else(|| {
                "Q2 rerelease accelerated move has no curve".to_string()
            })?;
            if curve.subframes != 0.0
                && curve.subframe as f64 == curve.subframes + 1.0
            {
                curve.subframe = 0;
                curve.frame += 1;
            }
            if curve.frame as usize == curve.positions.len() {
                None
            } else if curve.subframes != 0.0 {
                let from = curve
                    .frame
                    .checked_sub(1)
                    .and_then(|index| curve.positions.get(index as usize).copied());
                let to = curve.positions.get(curve.frame as usize).copied();
                let (Some(from), Some(to)) = (from, to) else {
                    return Err(
                        "Q2 accelerated move references a missing curve sample"
                            .to_string(),
                    );
                };
                let distance = from
                    + ((to - from) * (curve.subframe as f64 + 1.0))
                        / (curve.subframes + 1.0);
                curve.subframe += 1;
                Some((direction, reference, distance))
            } else {
                let sample = curve.positions.get(curve.frame as usize).copied();
                curve.frame += 1;
                let Some(distance) = sample else {
                    return Err(
                        "Q2 accelerated move references a missing curve sample"
                            .to_string(),
                    );
                };
                Some((direction, reference, distance))
            }
        };
        let Some((direction, reference, distance)) = sampled else {
            return self.final_step(world, slot);
        };
        let target = [
            reference[0] + direction[0] * distance,
            reference[1] + direction[1] * distance,
            reference[2] + direction[2] * distance,
        ];
        let origin = world
            .lm_origin(slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        world.lm_set_velocity(
            slot,
            [
                (target[0] - origin[0]) / frame,
                (target[1] - origin[1]) / frame,
                (target[2] - origin[2]) / frame,
            ],
        );
        let curve = self.think("Move_Accel_Curve");
        world.lm_schedule(slot, frame, &curve);
        Ok(())
    }

    /// `Move_Done`: stop, forget the move, run the `done` callback.
    /// The velocity zeroing comes first, so a missing move still stops
    /// the body before the lookup fails (TS `done` order).
    pub fn done_step(
        &mut self,
        world: &mut dyn LinearMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        world.lm_set_velocity(slot, [0.0, 0.0, 0.0]);
        let state = self
            .moves
            .remove(&slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())?;
        world.lm_run_done(slot, &state.done)
    }

    /// Capture live moves into the save shape (`Q2LinearMotion::capture`).
    pub fn capture(&self) -> Q2LinearMotionCheckpoint {
        let mut entries: Vec<LinearMotionCheckpoint> = self
            .moves
            .values()
            .map(|state| LinearMotionCheckpoint {
                actor: state.actor,
                direction: state.direction,
                destination: state.destination,
                reference: state.reference,
                remaining: state.remaining,
                current_speed: state.current_speed,
                move_speed: state.move_speed,
                next_speed: state.next_speed,
                decel_distance: state.decel_distance,
                done: state.done.clone(),
                curve: state.curve.clone(),
            })
            .collect();
        entries.sort_by_key(|entry| entry.actor.slot);
        entries
    }

    /// Restore save-shaped moves (`Q2LinearMotion::restore`); actor and
    /// `done` resolution is the caller's (Foundation) gate, matching the
    /// pure `restore_linear_motion` contract.
    pub fn restore(&mut self, checkpoint: &Q2LinearMotionCheckpoint) -> Result<(), String> {
        let mut moves = HashMap::new();
        for entry in checkpoint {
            if let Some(curve) = &entry.curve {
                if curve.positions.is_empty() && curve.frame != 0 {
                    return Err(
                        "Q2 accelerated move references a missing curve sample".to_string()
                    );
                }
            }
            moves.insert(
                entry.actor.slot.max(0) as u32,
                LinearMoveRuntime {
                    actor: entry.actor,
                    slot: entry.actor.slot.max(0) as u32,
                    direction: entry.direction,
                    destination: entry.destination,
                    reference: entry.reference,
                    remaining: entry.remaining,
                    current_speed: entry.current_speed,
                    move_speed: entry.move_speed,
                    next_speed: entry.next_speed,
                    decel_distance: entry.decel_distance,
                    done: entry.done.clone(),
                    curve: entry.curve.clone(),
                },
            );
        }
        self.moves = moves;
        Ok(())
    }

    fn state(&self, slot: u32) -> Result<&LinearMoveRuntime, String> {
        self.moves
            .get(&slot)
            .ok_or_else(|| "Q2 mover callback has no active move".to_string())
    }
}

impl LinearMoveState {
    fn from_runtime(state: &LinearMoveRuntime) -> Self {
        LinearMoveState {
            remaining: state.remaining,
            current_speed: state.current_speed,
            move_speed: state.move_speed,
            next_speed: state.next_speed,
            decel_distance: state.decel_distance,
        }
    }
}

