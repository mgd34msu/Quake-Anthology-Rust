// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement-probe admission: builds independent prediction state
//! and steps the authoritative movement provider in prediction
//! mode until the actor reaches the traversal landing (or the
//! limits run out).
//!
//! Port of `bots/navigation/movement.ts`.
//!
//! Movement probes invoke the existing authoritative movement
//! implementation in prediction mode.

use quake_contracts::math::{vec3, Vec3};

use super::nav::TraversalHint;
use super::{distance, NavigationEntityBinding, NavigationProfile, TravelMode};

/// Movement provider/input families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementKind {
    Q1Netquake,
    Q1QuakeWorld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

impl MovementKind {
    /// Source kind token.
    pub fn as_str(self) -> &'static str {
        match self {
            MovementKind::Q1Netquake => "q1-netquake",
            MovementKind::Q1QuakeWorld => "q1-quakeworld",
            MovementKind::Q2Classic => "q2-classic",
            MovementKind::Q2Rerelease => "q2-rerelease",
            MovementKind::Q3 => "q3",
        }
    }
}

/// One traversal the bot wants the movement stack to simulate.
#[derive(Clone, Debug, PartialEq)]
pub struct TraversalRequest {
    pub from: Vec3,
    pub to: Vec3,
    pub mode: TravelMode,
    pub hint: Option<TraversalHint>,
    pub entity: Option<NavigationEntityBinding>,
}

impl TraversalRequest {
    pub fn new(from: Vec3, to: Vec3, mode: TravelMode) -> Self {
        TraversalRequest {
            from,
            to,
            mode,
            hint: None,
            entity: None,
        }
    }
}

/// Outcome of one `admit` call.
#[derive(Clone, Debug, PartialEq)]
pub enum TraversalAdmission {
    Admitted { seconds: f64, trajectory: Vec<Vec3> },
    Rejected(String),
}

/// The movement profile a prediction input runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementProfileRef {
    pub kind: MovementKind,
    pub id: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PredictionElapsed {
    Milliseconds(f64),
    Seconds(f64),
}

/// One command handed to the provider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PredictionInput {
    pub kind: MovementKind,
    /// TS `execution === "prediction"`.
    pub prediction: bool,
    pub profile: MovementProfileRef,
    pub elapsed: PredictionElapsed,
}

/// One provider step result (the subset the admission reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PredictedResult {
    pub removed: bool,
    /// `state.kind === "q2-classic"`: origin is stored in eighths.
    pub classic_q2: bool,
    pub origin: Vec3,
    pub origin_eighths: Option<[f32; 3]>,
    /// `ground.kind !== "none"`.
    pub grounded: bool,
    pub water_level: f32,
}

/// Build independent prediction state; never mutate or dispatch
/// contacts to the live actor.
pub trait NavigationPrediction {
    fn provider_kind(&self) -> MovementKind;
    fn provider_id(&self) -> u32;
    fn input(
        &mut self,
        previous: Option<PredictedResult>,
        sequence: u32,
        request: &TraversalRequest,
    ) -> PredictionInput;
    /// `provider.move(input, services)`; services are owned by the
    /// provider in the staged Rust port.
    fn move_prediction(&mut self, input: &PredictionInput) -> Result<PredictedResult, String>;
}

pub trait NavigationPredictionDriver {
    fn begin(
        &mut self,
        request: &TraversalRequest,
        profile: &NavigationProfile,
    ) -> Option<Box<dyn NavigationPrediction>>;
}

/// Limits for one prediction session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationPredictionLimits {
    pub maximum_seconds: f64,
    pub maximum_commands: i64,
    pub tolerance: f64,
}

impl Default for NavigationPredictionLimits {
    fn default() -> Self {
        NavigationPredictionLimits {
            maximum_seconds: 8.0,
            maximum_commands: 512,
            tolerance: 8.0,
        }
    }
}

/// Stateful route admission over one driver + movement profile.
pub struct MovementRouteAdmission<'a> {
    driver: &'a mut dyn NavigationPredictionDriver,
    profile: NavigationProfile,
    maximum_seconds: f64,
    maximum_commands: i64,
    tolerance: f64,
    prediction: Option<Box<dyn NavigationPrediction>>,
    previous: Option<PredictedResult>,
    sequence: u32,
    failed: bool,
}

impl<'a> MovementRouteAdmission<'a> {
    /// Mirrors `createMovementRouteAdmission` limits validation.
    pub fn new(
        driver: &'a mut dyn NavigationPredictionDriver,
        profile: NavigationProfile,
        options: NavigationPredictionLimits,
    ) -> Result<Self, String> {
        let maximum_seconds = options.maximum_seconds;
        let maximum_commands = options.maximum_commands;
        let tolerance = options.tolerance;
        if !maximum_seconds.is_finite()
            || maximum_seconds <= 0.0
            || maximum_commands <= 0
            || !tolerance.is_finite()
            || tolerance <= 0.0
        {
            return Err("Invalid navigation prediction limits".to_string());
        }
        Ok(MovementRouteAdmission {
            driver,
            profile,
            maximum_seconds,
            maximum_commands,
            tolerance,
            prediction: None,
            previous: None,
            sequence: 0,
            failed: false,
        })
    }

    pub fn admit(&mut self, request: &TraversalRequest) -> Result<TraversalAdmission, String> {
        if self.failed {
            return Err(
                "Discard a failed navigation prediction before trying another route".to_string(),
            );
        }
        if self.prediction.is_none() {
            let profile = self.profile.clone();
            self.prediction = self.driver.begin(request, &profile);
        }
        let prediction = match self.prediction.as_mut() {
            Some(p) => p,
            None => {
                return Ok(TraversalAdmission::Rejected(format!(
                    "selected movement cannot predict {}",
                    request.mode.as_str()
                )))
            }
        };
        if prediction.provider_kind() != self.profile.movement_kind
            || prediction.provider_id() != self.profile.movement_id
        {
            return Err(
                "TypeError: Navigation predictor is not the selected movement provider".to_string(),
            );
        }
        let mut seconds = 0.0;
        let mut trajectory = vec![request.from];
        for _command in 0..self.maximum_commands {
            if !matches!(
                seconds.partial_cmp(&self.maximum_seconds),
                Some(std::cmp::Ordering::Less)
            ) {
                break;
            }
            let input = prediction.input(self.previous, self.sequence, request);
            self.sequence += 1;
            if input.profile.kind != self.profile.movement_kind
                || input.profile.id != self.profile.movement_id
            {
                return Err(
                    "TypeError: Navigation prediction changed the selected movement profile"
                        .to_string(),
                );
            }
            let elapsed = match input.elapsed {
                PredictionElapsed::Milliseconds(value) => value / 1000.0,
                PredictionElapsed::Seconds(value) => value,
            };
            if !elapsed.is_finite() || elapsed <= 0.0 {
                return Err("Navigation prediction must advance source time".to_string());
            }
            // step(): execution + kind dispatch.
            if !input.prediction {
                return Err(
                    "TypeError: Navigation must use noncommitting movement prediction".to_string(),
                );
            }
            if input.kind != prediction.provider_kind() {
                return Err("TypeError: Navigation movement input/provider disagree".to_string());
            }
            let result = prediction.move_prediction(&input)?;
            if result.removed {
                self.failed = true;
                return Ok(TraversalAdmission::Rejected(
                    "movement removed the predicted actor".to_string(),
                ));
            }
            seconds += elapsed;
            let origin = if result.classic_q2 {
                let e = result
                    .origin_eighths
                    .expect("q2-classic result carries eighths origin");
                vec3(e[0] / 8.0, e[1] / 8.0, e[2] / 8.0)
            } else {
                result.origin
            };
            trajectory.push(origin);
            let grounded =
                result.grounded || result.water_level > 0.0 || request.mode == TravelMode::Ladder;
            self.previous = Some(result);
            if distance(origin, request.to) <= self.tolerance && grounded {
                return Ok(TraversalAdmission::Admitted {
                    seconds,
                    trajectory,
                });
            }
        }
        self.failed = true;
        Ok(TraversalAdmission::Rejected(format!(
            "selected movement did not reach the landing within {}s/{} commands",
            fmt_seconds(self.maximum_seconds),
            self.maximum_commands
        )))
    }
}

/// Mirrors JS number-to-string for the whole-valued cases the
/// timeout message prints (`8s`), falling back to shortest repr.
fn fmt_seconds(value: f64) -> String {
    if value.fract() == 0.0 && value.is_finite() {
        format!("{}", value as i64)
    } else {
        format!("{}", value)
    }
}

/// One-shot admission factory: every call builds a fresh
/// prediction session. Mirrors `createMovementAdmission`.
pub struct MovementAdmission<'a> {
    driver: &'a mut dyn NavigationPredictionDriver,
    options: NavigationPredictionLimits,
}

impl<'a> MovementAdmission<'a> {
    pub fn new(
        driver: &'a mut dyn NavigationPredictionDriver,
        options: NavigationPredictionLimits,
    ) -> Self {
        MovementAdmission { driver, options }
    }

    pub fn admit(
        &mut self,
        request: &TraversalRequest,
        profile: &NavigationProfile,
    ) -> Result<TraversalAdmission, String> {
        MovementRouteAdmission::new(self.driver, profile.clone(), self.options)?.admit(request)
    }
}
