// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 client prediction history (`network/q2/prediction.ts`,
//! `cl_pred.c` and `q2repro client/predict.c`).
//!
//! The TS module is generic over the predicted state, command, and
//! ground values; that genericity is the host seam here: the
//! caller supplies a [`Q2PredictionHost`] (state copy, one-step
//! prediction, ground identity) and this file ports the history,
//! error accumulation, and classic/rerelease step bookkeeping.

use quake_contracts::math::Vec3;
use std::collections::HashMap;

/// `Q2PredictionSample` in `prediction.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PredictionSample<TState, TGround> {
    pub state: TState,
    pub origin: Vec3,
    pub view_angles: Vec3,
    pub on_ground: bool,
    pub ground: TGround,
    pub step_clip: bool,
    pub may_step: bool,
}

/// `Q2PredictionHost` in `prediction.ts`: the movement step the
/// history replays.
pub trait Q2PredictionHost<TState, TCommand, TGround> {
    fn copy(&self, state: &TState) -> TState;
    fn predict(&self, state: TState, command: &TCommand) -> Q2PredictionSample<TState, TGround>;
    fn same_ground(&self, left: &TGround, right: &TGround) -> bool;
}

/// `Q2PredictionResult` in `prediction.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PredictionResult<TState, TGround> {
    HistoryExhausted,
    Predicted {
        sample: Q2PredictionSample<TState, TGround>,
        error: Vec3,
        step: f64,
        step_time: f64,
    },
}

/// Prediction profile (`"classic" | "rerelease"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionProfile {
    Classic,
    Rerelease,
}

/// `Q2PredictionHistory` in `prediction.ts`.
pub struct Q2PredictionHistory<
    TState,
    TCommand,
    TGround,
    H: Q2PredictionHost<TState, TCommand, TGround>,
> {
    host: H,
    profile: PredictionProfile,
    capacity: i64,
    commands: HashMap<i64, TCommand>,
    origins: HashMap<i64, Vec3>,
    last_ground: Option<TGround>,
    error: Vec3,
    step: f64,
    step_time: f64,
    _state: std::marker::PhantomData<TState>,
}

impl<TState, TCommand, TGround, H: Q2PredictionHost<TState, TCommand, TGround>>
    Q2PredictionHistory<TState, TCommand, TGround, H>
{
    pub fn new(host: H, profile: PredictionProfile, capacity: i64) -> Self {
        Self {
            host,
            profile,
            capacity,
            commands: HashMap::new(),
            origins: HashMap::new(),
            last_ground: None,
            error: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            step: 0.0,
            step_time: 0.0,
            _state: std::marker::PhantomData,
        }
    }

    /// `remember`: stores the command and drops history older than
    /// `sequence - capacity` from both maps.
    pub fn remember(&mut self, sequence: i64, command: TCommand) {
        self.commands.insert(sequence, command);
        let cutoff = sequence - self.capacity;
        self.commands.retain(|key, _| *key > cutoff);
        self.origins.retain(|key, _| *key > cutoff);
    }

    /// `acknowledge`: error against the predicted origin at the
    /// acknowledged sequence. A missing prediction zeroes the
    /// error; a delta over 80 zeroes it and (in rerelease) returns
    /// early without storing the new origin.
    pub fn acknowledge(&mut self, sequence: i64, origin: Vec3) -> Vec3 {
        let Some(predicted) = self.origins.get(&sequence).copied() else {
            self.error = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            return self.error;
        };
        let delta = Vec3 {
            x: origin.x - predicted.x,
            y: origin.y - predicted.y,
            z: origin.z - predicted.z,
        };
        let magnitude = (delta.x as f64).abs() + (delta.y as f64).abs() + (delta.z as f64).abs();
        if magnitude > 80.0 {
            self.error = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            if self.profile == PredictionProfile::Rerelease {
                return self.error;
            }
        } else {
            self.error = delta;
        }
        self.origins.insert(sequence, origin);
        self.error
    }

    /// `replay`: re-predicts from the acknowledged baseline through
    /// the stored commands, then runs the classic/rerelease step
    /// bookkeeping.
    pub fn replay(
        &mut self,
        baseline: Q2PredictionSample<TState, TGround>,
        acknowledged: i64,
        current_sequence: i64,
        now_milliseconds: f64,
        frame_seconds: f64,
        pending_command: Option<&TCommand>,
    ) -> Q2PredictionResult<TState, TGround>
    where
        TCommand: Clone,
        TGround: Clone,
    {
        if current_sequence - acknowledged >= self.capacity {
            return Q2PredictionResult::HistoryExhausted;
        }
        let baseline_on_ground = baseline.on_ground;
        let mut sample = {
            let state = self.host.copy(&baseline.state);
            Q2PredictionSample {
                state,
                origin: baseline.origin,
                view_angles: baseline.view_angles,
                on_ground: baseline.on_ground,
                ground: baseline.ground,
                step_clip: baseline.step_clip,
                may_step: baseline.may_step,
            }
        };
        let last_command = if self.profile == PredictionProfile::Classic {
            current_sequence - 1
        } else {
            current_sequence
        };
        for sequence in acknowledged + 1..=last_command {
            let Some(command) = self.commands.get(&sequence).cloned() else {
                return Q2PredictionResult::HistoryExhausted;
            };
            let snapshot = self.host.copy(&sample.state);
            sample = self.host.predict(snapshot, &command);
            self.origins.insert(sequence, sample.origin);
        }
        if self.profile == PredictionProfile::Rerelease {
            if let Some(pending) = pending_command {
                let snapshot = self.host.copy(&sample.state);
                sample = self.host.predict(snapshot, pending);
                self.origins.insert(current_sequence + 1, sample.origin);
            }
        }
        let previous_key = if self.profile == PredictionProfile::Classic {
            current_sequence - 2
        } else if pending_command.is_none() {
            current_sequence - 1
        } else {
            current_sequence
        };
        if let Some(previous) = self.origins.get(&previous_key).copied() {
            let delta = sample.origin.z as f64 - previous.z as f64;
            if self.profile == PredictionProfile::Classic {
                if delta > 63.0 / 8.0 && delta < 20.0 && sample.on_ground {
                    self.step = delta;
                    self.step_time = now_milliseconds - frame_seconds * 500.0;
                }
            } else if delta.abs() > 1.0
                && delta.abs() < 20.0
                && (baseline_on_ground || sample.step_clip)
                && sample.on_ground
                && sample.may_step
                && (self.last_ground.is_none()
                    || !self
                        .host
                        .same_ground(self.last_ground.as_ref().unwrap(), &sample.ground))
            {
                let elapsed = now_milliseconds - self.step_time;
                let old = if elapsed < 100.0 {
                    (self.step * (100.0 - elapsed)) / 100.0
                } else {
                    0.0
                };
                self.step = (-32.0f64).max(32.0f64.min(old + delta));
                self.step_time = now_milliseconds;
            }
        }
        self.last_ground = Some(sample.ground.clone());
        Q2PredictionResult::Predicted {
            sample,
            error: self.error,
            step: self.step,
            step_time: self.step_time,
        }
    }

    /// `clear`.
    pub fn clear(&mut self) {
        self.commands.clear();
        self.origins.clear();
        self.last_ground = None;
        self.error = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        self.step = 0.0;
        self.step_time = 0.0;
    }
}

/// `Q2CommandPacketHistory` in `prediction.ts`: rerelease packet
/// acknowledgements refer to command numbers through a separate
/// history.
#[derive(Clone, Debug, Default)]
pub struct Q2CommandPacketHistory {
    capacity: i64,
    entries: HashMap<i64, (i64, f64)>,
}

impl Q2CommandPacketHistory {
    pub fn new(capacity: i64) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
        }
    }

    /// `sent`.
    pub fn sent(&mut self, packet_sequence: i64, command_number: i64, sent_at: f64) {
        self.entries
            .insert(packet_sequence, (command_number, sent_at));
        let cutoff = packet_sequence - self.capacity;
        self.entries.retain(|key, _| *key > cutoff);
    }

    /// `acknowledged`: `(command_number, sent_at)` or `None`.
    pub fn acknowledged(&self, packet_sequence: i64) -> Option<(i64, f64)> {
        self.entries.get(&packet_sequence).copied()
    }

    /// `clear`.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    struct LinearHost;

    impl Q2PredictionHost<i64, i64, ()> for LinearHost {
        fn copy(&self, state: &i64) -> i64 {
            *state
        }
        fn predict(&self, state: i64, command: &i64) -> Q2PredictionSample<i64, ()> {
            let next = state + *command;
            Q2PredictionSample {
                state: next,
                origin: vec3(next as f32, 0.0, 0.0),
                view_angles: vec3(0.0, 0.0, 0.0),
                on_ground: true,
                ground: (),
                step_clip: false,
                may_step: true,
            }
        }
        fn same_ground(&self, _left: &(), _right: &()) -> bool {
            true
        }
    }

    fn baseline() -> Q2PredictionSample<i64, ()> {
        Q2PredictionSample {
            state: 0,
            origin: vec3(0.0, 0.0, 0.0),
            view_angles: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            ground: (),
            step_clip: false,
            may_step: true,
        }
    }

    #[test]
    fn classic_replay_accumulates_commands() {
        let mut history = Q2PredictionHistory::new(LinearHost, PredictionProfile::Classic, 64);
        history.remember(1, 1);
        history.remember(2, 2);
        let result = history.replay(baseline(), 0, 3, 1000.0, 0.01, None);
        match result {
            Q2PredictionResult::Predicted { sample, .. } => assert_eq!(sample.state, 3),
            Q2PredictionResult::HistoryExhausted => panic!("unexpected exhaustion"),
        }
    }

    #[test]
    fn acknowledge_reports_error_and_clears_on_miss() {
        let mut history = Q2PredictionHistory::new(LinearHost, PredictionProfile::Classic, 64);
        assert_eq!(
            history.acknowledge(9, vec3(1.0, 0.0, 0.0)),
            vec3(0.0, 0.0, 0.0)
        );
        history.remember(1, 5);
        let _ = history.replay(baseline(), 0, 2, 1000.0, 0.01, None);
        let error = history.acknowledge(1, vec3(6.0, 0.0, 0.0));
        assert_eq!(error, vec3(1.0, 0.0, 0.0));
    }

    #[test]
    fn packet_history_evicts_old_entries() {
        let mut packets = Q2CommandPacketHistory::new(2);
        packets.sent(1, 10, 100.0);
        packets.sent(2, 11, 101.0);
        packets.sent(3, 12, 102.0);
        assert_eq!(packets.acknowledged(1), None);
        assert_eq!(packets.acknowledged(3), Some((12, 102.0)));
        packets.clear();
        assert_eq!(packets.acknowledged(3), None);
    }
}
