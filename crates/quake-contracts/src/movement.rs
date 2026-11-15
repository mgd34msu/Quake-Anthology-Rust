// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement contract surface. Port of `src/contracts/movement.ts`:
//! movement states, profiles, inputs, results, effects, and the
//! provider/services provider boundary.

use crate::gameplay::{InventoryEntry, ItemId};
use crate::identity::{ActorId, OwnedActor, ProviderId};
use crate::math::Plane;
use crate::math::{Bounds, Vec3, Vec4};
use crate::mod_client_outputs::ModClientMovementOutputs;
use crate::numeric::{NumericOperations, NumericProfile};
use crate::protocol::{
    AngleWords, Q1UserCommand, Q2MovementState, Q2RereleaseMovementState, Q2RereleaseUserCommand,
    Q2UserCommand, Q3UserCommand, QwUserCommand, UserCommand,
};
use crate::scene_trace::{SceneQueries, TraceHit, TraceResult, TraceShape};
use crate::time::{FrameContext, SourceTime};
use crate::world::TouchSurface;

/// These are source command shapes; the selected wire codec does not choose movement.
pub type MovementCommand = UserCommand;

/// Shared equipment contributes movement at the original player's Pmove boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentMovement {
    pub speed_multiplier: Option<f32>,
    pub pose: Option<FixedMovementPose>,
    pub velocity: Option<Vec3>,
    pub gravity_scale: f32,
    pub prediction_suppressed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1MovementState {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub angular_velocity: Vec3,
    pub view_angles: Vec3,
    pub punch_angles: Vec3,
    pub move_type: i32,
    pub flags: i32,
    pub ground: TraceHit,
    pub water_level: i32,
    pub water_type: i32,
    pub teleport_time_seconds: f32,
    pub water_jump_direction: Vec3,
    pub ideal_pitch: f32,
    pub fix_angle: bool,
    pub health: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QwMovementState {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub old_buttons: i32,
    pub water_jump_time_seconds: f32,
    pub dead: bool,
    pub spectator: i32,
    pub ground: TraceHit,
}

/// `Pick<Q3PlayerState, ...>` from `src/contracts/movement.ts`: the
/// Q3 fields the movement provider consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MovementState {
    pub command_time_milliseconds: i32,
    pub movement_type: i32,
    pub bob_cycle: i32,
    pub movement_flags: i32,
    pub movement_time_milliseconds: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub gravity: f32,
    pub speed: i32,
    pub delta_angle_words: AngleWords,
    pub movement_direction: i32,
    pub grapple_point: Vec3,
    pub flags: i32,
    pub view_angles: Vec3,
    pub view_height: f32,
    pub ground: TraceHit,
    pub predictable_event_sequence: u32,
    pub jump_pad: Option<ActorId>,
    pub movement_frame: i32,
    pub jump_pad_frame: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MovementState {
    Q1Netquake(Q1MovementState),
    Q1Quakeworld(QwMovementState),
    Q2Classic(Q2MovementState),
    Q2Rerelease(Q2RereleaseMovementState),
    Q3(Q3MovementState),
}

impl MovementState {
    pub fn kind(&self) -> &'static str {
        match self {
            MovementState::Q1Netquake(_) => "q1-netquake",
            MovementState::Q1Quakeworld(_) => "q1-quakeworld",
            MovementState::Q2Classic(_) => "q2-classic",
            MovementState::Q2Rerelease(_) => "q2-rerelease",
            MovementState::Q3(_) => "q3",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovementProfileFields {
    pub id: ProviderId,
    pub clock: crate::time::ClockProfile,
    pub numeric: NumericProfile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1MovementParameters {
    pub gravity: f32,
    pub stop_speed: f32,
    pub max_speed: f32,
    pub spectator_max_speed: f32,
    pub accelerate: f32,
    pub air_accelerate: f32,
    pub water_accelerate: f32,
    pub friction: f32,
    pub water_friction: f32,
    pub entity_gravity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1MovementProfile {
    pub fields: MovementProfileFields,
    pub edition: Q1MovementEdition,
    pub parameters: Q1MovementParameters,
    pub edge_friction: f32,
    pub no_clip_angle_hack: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q1MovementEdition {
    Classic,
    Rerelease,
    Quake64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QwMovementProfile {
    pub fields: MovementProfileFields,
    pub parameters: Q1MovementParameters,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2MovementProfile {
    pub fields: MovementProfileFields,
    pub strafejump_hack: Option<bool>,
    pub air_accelerate: f32,
    pub snap_initial: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseMovementProfile {
    pub fields: MovementProfileFields,
    pub air_accelerate: f32,
    pub n64_physics: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3MovementProfile {
    pub fields: MovementProfileFields,
    pub product: Q3Product,
    pub fixed_milliseconds: Option<i32>,
    pub no_footsteps: bool,
    pub ladders: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q3Product {
    Baseq3,
    Missionpack,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MovementProfile {
    Q1Netquake(Q1MovementProfile),
    Q1Quakeworld(QwMovementProfile),
    Q2Classic(Q2MovementProfile),
    Q2Rerelease(Q2RereleaseMovementProfile),
    Q3(Q3MovementProfile),
}

impl MovementProfile {
    pub fn kind(&self) -> &'static str {
        match self {
            MovementProfile::Q1Netquake(_) => "q1-netquake",
            MovementProfile::Q1Quakeworld(_) => "q1-quakeworld",
            MovementProfile::Q2Classic(_) => "q2-classic",
            MovementProfile::Q2Rerelease(_) => "q2-rerelease",
            MovementProfile::Q3(_) => "q3",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WeaponState {
    Q1 {
        frame: i32,
        attack_finished_seconds: f32,
        source_weapon: i32,
    },
    Q2 {
        gun_frame: i32,
        state: i32,
        pending_weapon: Option<ItemId>,
        machinegun_shots: i32,
        grenade_time: SourceTime,
        grenade_blew_up: bool,
    },
    Q3 {
        source_weapon: i32,
        state: i32,
        time_milliseconds: i32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArsenalState {
    pub provider: ProviderId,
    pub active_weapon: Option<ItemId>,
    pub state: WeaponState,
    pub ammo: Vec<InventoryEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AnimationState {
    Q1 {
        frame: i32,
        next_frame_seconds: f32,
    },
    Q2 {
        frame: i32,
        end_frame: i32,
        priority: i32,
        duck: bool,
        run: bool,
    },
    Q3 {
        legs: i32,
        torso: i32,
        legs_timer_milliseconds: i32,
        torso_timer_milliseconds: i32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorAnimationState {
    pub provider: ProviderId,
    pub state: AnimationState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FixedMovementPose {
    pub crouched: bool,
    pub bounds: Bounds,
    pub view_height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovementEnvironment {
    pub client_outputs: Option<ModClientMovementOutputs>,
    pub speed_multiplier: Option<f32>,
    pub pose: Option<FixedMovementPose>,
    pub health: i32,
    pub flight: bool,
    pub haste: bool,
    pub invulnerable: bool,
    pub gravity_multiplier: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovementInputFields {
    pub actor: OwnedActor,
    pub command_sequence: u32,
    pub frame: FrameContext,
    pub shape: TraceShape,
    pub current_bounds: Option<Bounds>,
    pub environment: MovementEnvironment,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub prediction: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1MovementInput {
    pub fields: MovementInputFields,
    pub command: Q1UserCommand,
    pub state: Q1MovementState,
    pub profile: Q1MovementProfile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QwMovementInput {
    pub fields: MovementInputFields,
    pub command: QwUserCommand,
    pub state: QwMovementState,
    pub profile: QwMovementProfile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2MovementInput {
    pub fields: MovementInputFields,
    pub command: Q2UserCommand,
    pub state: Q2MovementState,
    pub profile: Q2MovementProfile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseMovementInput {
    pub fields: MovementInputFields,
    pub command: Q2RereleaseUserCommand,
    pub state: Q2RereleaseMovementState,
    pub profile: Q2RereleaseMovementProfile,
    pub view_offset: Vec3,
    pub snap_initial: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3MovementInput {
    pub fields: MovementInputFields,
    pub command: Q3UserCommand,
    pub state: Q3MovementState,
    pub profile: Q3MovementProfile,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MovementInput {
    Q1Netquake(Q1MovementInput),
    Q1Quakeworld(QwMovementInput),
    Q2Classic(Q2MovementInput),
    Q2Rerelease(Q2RereleaseMovementInput),
    Q3(Q3MovementInput),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovementContact {
    pub target: TraceHit,
    pub trace: TraceResult,
    pub substep: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredictableMovementEvent {
    pub provider: ProviderId,
    pub sequence: u32,
    pub event: i32,
    pub parameter: i32,
}

/// This order records source execution, including repeated effects within one command.
#[derive(Clone, Debug, PartialEq)]
pub enum MovementEffect {
    Event(PredictableMovementEvent),
    Weapon {
        provider: ProviderId,
        before: WeaponState,
        after: WeaponState,
    },
    WeaponSelection {
        provider: ProviderId,
        before: Option<ItemId>,
        after: Option<ItemId>,
    },
    Ammo {
        item: ItemId,
        before: i32,
        after: i32,
    },
    Animation {
        provider: ProviderId,
        before: AnimationState,
        after: AnimationState,
    },
    Touch {
        target: TraceHit,
        substep: i32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderedMovementEffect {
    pub substep: i32,
    pub sequence: u32,
    pub time: SourceTime,
    pub effect: MovementEffect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovementResultFields {
    pub actor: ActorId,
    pub command_sequence: u32,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub view_height: f32,
    pub ground: TraceHit,
    pub water_level: i32,
    pub water_type: i32,
    pub horizontal_speed: f32,
    pub contacts: Vec<MovementContact>,
    pub effects: Vec<OrderedMovementEffect>,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MovementOutcome<TState> {
    Active {
        fields: MovementResultFields,
        state: TState,
    },
    ActorRemoved {
        actor: ActorId,
        command_sequence: u32,
        effects: Vec<OrderedMovementEffect>,
    },
}

pub type Q1MovementResult = MovementOutcome<Q1MovementState>;
pub type QwMovementResult = MovementOutcome<QwMovementState>;
pub type Q2MovementResult = MovementOutcome<Q2MovementState>;

pub struct Q2RereleaseMovementPresentation {
    pub screen_blend: Vec4,
    pub render_flags: i32,
    pub jump_sound: bool,
    pub step_clip: bool,
    pub impact_delta: f32,
}

pub enum Q2RereleaseMovementResult {
    Active {
        fields: MovementResultFields,
        state: Q2RereleaseMovementState,
        presentation: Q2RereleaseMovementPresentation,
    },
    ActorRemoved {
        actor: ActorId,
        command_sequence: u32,
        effects: Vec<OrderedMovementEffect>,
    },
}

pub type Q3MovementResult = MovementOutcome<Q3MovementState>;

pub enum MovementResult {
    Q1Netquake(Q1MovementResult),
    Q1Quakeworld(QwMovementResult),
    Q2Classic(Q2MovementResult),
    Q2Rerelease(Q2RereleaseMovementResult),
    Q3(Q3MovementResult),
}

pub struct WeaponStepInput {
    pub actor: OwnedActor,
    pub command: MovementCommand,
    pub frame: FrameContext,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub environment: MovementEnvironment,
    pub gauntlet_hit: bool,
}

pub struct WeaponStepResult {
    pub continuation: Option<MovementContinuation>,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub effects: Vec<MovementEffect>,
}

pub enum LocomotionAnimation {
    Idle,
    Walk,
    Run,
    Backward,
    Crouch,
    Jump,
    Land,
    Swim,
}

pub struct AnimationStepInput {
    pub actor: OwnedActor,
    pub frame: FrameContext,
    pub animation: ActorAnimationState,
    pub locomotion: LocomotionAnimation,
    pub backwards: bool,
    pub force: bool,
}

pub struct AnimationStepResult {
    pub animation: ActorAnimationState,
    pub effects: Vec<MovementEffect>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MovementContinuation {
    Continue { state: MovementState },
    ActorRemoved,
}

pub enum MovementInputContinuation {
    Continue {
        state: MovementState,
        command: UserCommand,
    },
    ActorRemoved,
}

pub struct MovementInputApplication {
    pub begin: Box<dyn Fn(UserCommand, &FrameContext, &MovementState) -> MovementInputContinuation>,
    pub end: Box<dyn Fn(&MovementState, bool, Option<(Bounds, f32)>) -> MovementContinuation>,
}

/// Nested source touches finish here; the returned state includes teleports and velocity changes.
pub struct MovementTouchContact {
    pub self_actor: OwnedActor,
    pub other: TraceHit,
    pub plane: Option<Plane>,
    pub surface: Option<TouchSurface>,
    pub source_trace: Option<MovementSourceTrace>,
}

pub struct MovementSourceTrace {
    pub trace: TraceResult,
    pub inverted: bool,
}

pub trait MovementServices {
    fn input_application(&self) -> Option<&MovementInputApplication>;
    fn scene(&self) -> &dyn SceneQueries;
    fn numeric(&self) -> &dyn NumericOperations;
    fn touch(&self, contact: &MovementTouchContact, state: &MovementState) -> MovementContinuation;
    fn weapon_step(&self, input: &WeaponStepInput, state: &MovementState) -> WeaponStepResult;
    fn animation_step(&self, input: &AnimationStepInput) -> AnimationStepResult;
}

pub trait MovementProvider {
    fn kind(&self) -> &'static str;
    fn id(&self) -> &ProviderId;
    fn move_q1(
        &self,
        _input: &Q1MovementInput,
        _services: &dyn MovementServices,
    ) -> Q1MovementResult {
        panic!("movement provider kind mismatch");
    }
    fn move_qw(
        &self,
        _input: &QwMovementInput,
        _services: &dyn MovementServices,
    ) -> QwMovementResult {
        panic!("movement provider kind mismatch");
    }
    fn move_q2(
        &self,
        _input: &Q2MovementInput,
        _services: &dyn MovementServices,
    ) -> Q2MovementResult {
        panic!("movement provider kind mismatch");
    }
    fn move_q2_rerelease(
        &self,
        _input: &Q2RereleaseMovementInput,
        _services: &dyn MovementServices,
    ) -> Q2RereleaseMovementResult {
        panic!("movement provider kind mismatch");
    }
    fn move_q3(
        &self,
        _input: &Q3MovementInput,
        _services: &dyn MovementServices,
    ) -> Q3MovementResult {
        panic!("movement provider kind mismatch");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_tags_match_oracle() {
        let oracle = [
            "q1-netquake",
            "q1-quakeworld",
            "q2-classic",
            "q2-rerelease",
            "q3",
        ];
        assert_eq!(
            MovementState::Q1Netquake(Q1MovementState {
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                old_origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                angular_velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                view_angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                punch_angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                move_type: 0,
                flags: 0,
                ground: TraceHit::None,
                water_level: 0,
                water_type: 0,
                teleport_time_seconds: 0.0,
                water_jump_direction: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                ideal_pitch: 0.0,
                fix_angle: false,
                health: 100,
            })
            .kind(),
            oracle[0]
        );
        assert_eq!(
            MovementState::Q1Quakeworld(QwMovementState {
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                old_buttons: 0,
                water_jump_time_seconds: 0.0,
                dead: false,
                spectator: 0,
                ground: TraceHit::None,
            })
            .kind(),
            oracle[1]
        );
        assert_eq!(
            MovementState::Q2Classic(Q2MovementState {
                state_type: 0,
                origin_eighths: [0, 0, 0],
                velocity_eighths: [0, 0, 0],
                flags: 0,
                time_eight_milliseconds: 0,
                gravity: 0.0,
                delta_angle_shorts: [0, 0, 0],
            })
            .kind(),
            oracle[2]
        );
        assert_eq!(
            MovementState::Q2Rerelease(Q2RereleaseMovementState {
                state_type: 0,
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                flags: 0,
                time_milliseconds: 0,
                gravity: 0.0,
                delta_angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                view_height: 0.0,
            })
            .kind(),
            oracle[3]
        );
        assert_eq!(
            MovementState::Q3(Q3MovementState {
                command_time_milliseconds: 0,
                movement_type: 0,
                bob_cycle: 0,
                movement_flags: 0,
                movement_time_milliseconds: 0,
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                gravity: 0.0,
                speed: 0,
                delta_angle_words: [0, 0, 0],
                movement_direction: 0,
                grapple_point: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                flags: 0,
                view_angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0
                },
                view_height: 0.0,
                ground: TraceHit::None,
                predictable_event_sequence: 0,
                jump_pad: None,
                movement_frame: 0,
                jump_pad_frame: 0,
            })
            .kind(),
            oracle[4]
        );
    }
}
