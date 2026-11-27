// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld prediction wrapper.
//! Port of `src/app/bootstrap/simulation/prediction/qw-source-state.ts`
//! (`QuakeWorldPrediction`, `qwPredictionSnapshot`,
//! `qwPredictionProfile`): native QW client continuation follows
//! the reference port `qw/client/cl_pred.ts`. Stepping is the same
//! host seam as the prediction runtime.

use quake_contracts::math::Vec3;
use quake_contracts::movement::{
    MovementProfile, MovementState, Q1MovementParameters, QwMovementProfile, QwMovementState,
};
use quake_contracts::protocol::QwUserCommand;
use quake_network::qw_player::QwPlayerState;

use quake_contracts::protocol::UserCommand;

use crate::prediction_data::{
    copy_prediction_snapshot, MovementPredictionOptions, MovementPredictionResult,
    MovementPredictionSnapshot, MovementStepper, SelectedMovementPrediction,
};

/// QW profile from movement variables (`qwPredictionProfile`).
pub fn qw_prediction_profile(
    base: &MovementProfile,
    variables: &Q1MovementParameters,
) -> QwMovementProfile {
    let (id, numeric) = match base {
        MovementProfile::Q1Netquake(profile) => {
            (profile.fields.id.clone(), profile.fields.numeric.clone())
        }
        MovementProfile::Q1Quakeworld(profile) => {
            (profile.fields.id.clone(), profile.fields.numeric.clone())
        }
        _ => unreachable!("checked by caller"),
    };
    QwMovementProfile {
        fields: quake_contracts::movement::MovementProfileFields {
            id,
            clock: quake_contracts::time::ClockProfile::Q1Quakeworld {
                maximum_command_milliseconds: 50,
            },
            numeric,
        },
        parameters: variables.clone(),
    }
}

/// Prediction health/spectator status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QwPredictionStatus {
    pub health: i32,
    pub spectator: i32,
}

/// `qwPredictionSnapshot`: playerinfo carries no oldbuttons,
/// waterjumptime, or ground, so the matching command's
/// continuation is retained.
pub fn qw_prediction_snapshot(
    base: &MovementPredictionSnapshot,
    player: &QwPlayerState,
    status: QwPredictionStatus,
    acknowledged: Option<&MovementPredictionSnapshot>,
    sequence: i64,
    command_time_milliseconds: i64,
) -> Result<MovementPredictionSnapshot, String> {
    if status.spectator != 0 {
        return Err("The native QW graphical player slice does not admit spectators".to_string());
    }
    let MovementState::Q1Quakeworld(base_state) = &base.state else {
        return Err("QW prediction requires a QW snapshot".to_string());
    };
    let continuation = match acknowledged.map(|snapshot| &snapshot.state) {
        Some(MovementState::Q1Quakeworld(acknowledged_state)) => acknowledged_state,
        _ => base_state,
    };
    let view_height = if player.flags & 1024 != 0 {
        8.0
    } else if player.flags & 512 != 0 {
        -16.0
    } else {
        22.0
    };
    Ok(MovementPredictionSnapshot {
        sequence,
        command_time_milliseconds,
        state: MovementState::Q1Quakeworld(QwMovementState {
            origin: Vec3 {
                x: player.origin[0] as f32,
                y: player.origin[1] as f32,
                z: player.origin[2] as f32,
            },
            velocity: Vec3 {
                x: player.velocity[0] as f32,
                y: player.velocity[1] as f32,
                z: player.velocity[2] as f32,
            },
            angles: base.view_angles,
            old_buttons: continuation.old_buttons,
            water_jump_time_seconds: continuation.water_jump_time_seconds,
            dead: status.health <= 0,
            spectator: 0,
            ground: continuation.ground.clone(),
        }),
        view_height,
        view_offset: Vec3 {
            x: 0.0,
            y: 0.0,
            z: view_height as f32,
        },
        environment: quake_contracts::movement::MovementEnvironment {
            health: status.health,
            gravity_multiplier: 1.0,
            ..base.environment.clone()
        },
        contact: acknowledged
            .and_then(|snapshot| snapshot.contact.clone())
            .or_else(|| base.contact.clone()),
        ..copy_prediction_snapshot(base)
    })
}

struct SentPrediction {
    command: QwUserCommand,
    time_milliseconds: i64,
    player: Option<MovementPredictionSnapshot>,
}

/// `QuakeWorldPrediction`: one seat and one server-world lifetime;
/// collision and movement remain shared engine services.
pub struct QuakeWorldPrediction {
    profile: MovementProfile,
    prediction: SelectedMovementPrediction,
    stepper: Box<MovementStepper>,
    history: Vec<(i64, SentPrediction)>,
    acknowledged_sequence: i64,
    last_sent: i64,
    view_height: f64,
    result: MovementPredictionResult,
}

impl QuakeWorldPrediction {
    pub fn new(
        options: MovementPredictionOptions,
        initial: MovementPredictionSnapshot,
        variables: &Q1MovementParameters,
        stepper: Box<MovementStepper>,
    ) -> Result<Self, String> {
        match options.profile.kind() {
            "q1-netquake" | "q1-quakeworld" => {}
            _ => return Err("QW prediction requires Q1 movement parameters".to_string()),
        }
        let MovementState::Q1Quakeworld(state) = &initial.state else {
            return Err("QW prediction requires an admitted native player".to_string());
        };
        if state.spectator != 0 {
            return Err("QW prediction requires an admitted native player".to_string());
        }
        let profile =
            MovementProfile::Q1Quakeworld(qw_prediction_profile(&options.profile, variables));
        let options = MovementPredictionOptions {
            profile: profile.clone(),
            ..options
        };
        let prediction =
            SelectedMovementPrediction::new(options, copy_prediction_snapshot(&initial))?;
        let acknowledged_sequence = initial.sequence;
        let last_sent = initial.sequence;
        let view_height = initial.view_height;
        let mut wrapper = Self {
            profile,
            prediction,
            stepper,
            history: Vec::new(),
            acknowledged_sequence,
            last_sent,
            view_height,
            result: MovementPredictionResult {
                status: crate::prediction_data::PredictionStatus::Unchanged,
                player: copy_prediction_snapshot(&initial),
                effects: Vec::new(),
            },
        };
        wrapper.predict();
        Ok(wrapper)
    }

    pub fn sent(&mut self, sequence: i64, command: QwUserCommand, now: i64) {
        if sequence <= self.last_sent {
            return;
        }
        let entry = crate::prediction_data::PredictionCommand {
            angle_space: None,
            sequence,
            time_milliseconds: now,
            command: UserCommand::Q1Quakeworld(command.clone()),
            arsenal: None,
        };
        let _ = self.prediction.submit(entry);
        self.last_sent = sequence;
        self.history.push((
            sequence,
            SentPrediction {
                command,
                time_milliseconds: now,
                player: None,
            },
        ));
        while self.history.len() > 64 {
            self.history.remove(0);
        }
        self.predict();
    }

    pub fn acknowledged(&mut self, sequence: i64) {
        self.acknowledged_sequence = self.acknowledged_sequence.max(sequence);
    }

    pub fn receive(
        &mut self,
        base: &MovementPredictionSnapshot,
        player: &QwPlayerState,
        variables: &Q1MovementParameters,
        status: QwPredictionStatus,
    ) -> Result<(), String> {
        let acknowledged = self
            .history
            .iter()
            .find(|(sequence, _)| *sequence == self.acknowledged_sequence)
            .map(|(_, sent)| (&sent.player, sent.time_milliseconds));
        let (acknowledged_snapshot, time_milliseconds) = match acknowledged {
            Some((Some(snapshot), time)) => (Some(snapshot), time),
            Some((None, time)) => (None, time),
            None => (None, base.command_time_milliseconds),
        };
        let snapshot = qw_prediction_snapshot(
            base,
            player,
            status,
            acknowledged_snapshot,
            self.acknowledged_sequence,
            time_milliseconds,
        )?;
        self.profile =
            MovementProfile::Q1Quakeworld(qw_prediction_profile(&self.profile, variables));
        self.view_height = snapshot.view_height;
        self.prediction.set_profile(self.profile.clone());
        self.prediction
            .receive(copy_prediction_snapshot(&snapshot))?;
        self.history
            .retain(|(sequence, _)| *sequence > self.acknowledged_sequence);
        self.predict();
        Ok(())
    }

    fn predict(&mut self) {
        let view_height = self.view_height;
        let mut history_entries = std::mem::take(&mut self.history);
        let result = {
            let stepper: &MovementStepper = &self.stepper;
            self.prediction.replay(stepper, &mut |player| {
                if let Some((_, sent)) = history_entries
                    .iter_mut()
                    .find(|(sequence, _)| *sequence == player.sequence)
                {
                    sent.player = Some(client_continuation(&player, &sent.command, view_height));
                }
            })
        };
        self.history = history_entries;
        let command = self
            .history
            .iter()
            .find(|(sequence, _)| *sequence == result.player.sequence)
            .map(|(_, sent)| sent.command.clone());
        self.result = match command {
            Some(command) => {
                let player = client_continuation(&result.player, &command, view_height);
                MovementPredictionResult {
                    status: result.status,
                    player,
                    effects: result.effects,
                }
            }
            None => result,
        };
    }

    pub fn replay(&self) -> MovementPredictionResult {
        MovementPredictionResult {
            status: self.result.status,
            player: copy_prediction_snapshot(&self.result.player),
            effects: self.result.effects.clone(),
        }
    }
}

/// `clientContinuation`: `CL_PredictUsercmd` writes `to.oldbuttons =
/// pmove.cmd.buttons`, unlike the server's PMove latch.
fn client_continuation(
    player: &MovementPredictionSnapshot,
    command: &QwUserCommand,
    view_height: f64,
) -> MovementPredictionSnapshot {
    let mut out = copy_prediction_snapshot(player);
    let MovementState::Q1Quakeworld(state) = &mut out.state else {
        panic!("QW replay changed movement family");
    };
    state.old_buttons = command.buttons as i32;
    out.view_height = view_height;
    out.view_offset = Vec3 {
        x: 0.0,
        y: 0.0,
        z: view_height as f32,
    };
    out
}
