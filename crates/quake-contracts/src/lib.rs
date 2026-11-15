// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared engine contracts: type-only boundaries.
//! Port of `src/contracts/`.
//!
//! This layer sits in the lowest tier of the layering rule
//! (see `docs/architecture.md`) and defines ownership and data
//! shapes, not behavior. Implementations live elsewhere.

pub mod common;
pub mod abi_values;
pub mod content;
pub mod equipment;
pub mod execution;
pub mod gameplay;
pub mod identity;
pub mod materials;
pub mod math;
pub mod mod_callbacks;
pub mod mod_client_outputs;
pub mod mods;
pub mod native_weapon;
pub mod weapon_behaviors;
pub mod movement;
pub mod numeric;
pub mod native_mod_callbacks;
pub mod qvm_mod_callbacks;
pub mod qc_weapon_stage;
pub mod mod_client_presentation;
pub mod original_pickups;
pub mod pickups;
pub mod player;
pub mod presentation;
pub mod protocol;
pub mod scene;
pub mod scene_trace;
pub mod session;
pub mod source_items;
pub mod source_match;
pub mod provider_frame;
pub mod time;
pub mod ui;
pub mod world;

pub use common::{CommandContext, CommandDialect, CommandOrigin, CvarInfoTarget, ModuleIdentity};
pub use content::{
    create_content_digest, create_content_id, create_mount_id, create_mount_plan_id,
    create_recipe_id, is_content_digest, is_content_id, GameFamily,
};
pub use gameplay::{
    ArsenalIntent, InventoryCountPolicy, InventoryEntry, ItemId, MissionGate, ObjectiveId,
    SourceArithmetic,
};
pub use identity::{
    create_identity_owner, same_actor, ActorId, CallbackId, ClientId, IdentityOwner, OwnedActor,
    ProviderId, SeatId, SessionId,
};
pub use math::{Axis, Bounds, Plane, Vec2, Vec3, Vec4};
pub use mod_callbacks::{
    ModCallbackInput, ModClientInput, ModClientInputBinding, ModClientInputBindingPhase,
    ModClientInputOutput, ModClientScalarInput, ModClientScope, ModRuntimeValue,
};
pub use mod_client_outputs::{
    ModClientMovementMode, ModClientMovementOutputs, ModClientOutput, ModClientOutputChannel,
    ModClientOutputDeclaration, MovementModeValue, StanceValue,
};
pub use mods::{
    encode_uri_component, mod_instance_provider, mod_selection_key, read_mod_selection,
    ModSelection,
};
pub use movement::{
    ActorAnimationState, AnimationState, AnimationStepInput, AnimationStepResult, ArsenalState,
    EquipmentMovement, FixedMovementPose, LocomotionAnimation, MovementCommand, MovementContact,
    MovementContinuation, MovementEffect, MovementEnvironment, MovementInput,
    MovementInputApplication, MovementInputContinuation, MovementOutcome, MovementProfile,
    MovementProfileFields, MovementProvider, MovementResult, MovementResultFields,
    MovementServices, MovementSourceTrace, MovementState, MovementTouchContact,
    OrderedMovementEffect, PredictableMovementEvent, Q1MovementInput, Q1MovementParameters,
    Q1MovementProfile, Q1MovementResult, Q1MovementState, Q2MovementInput, Q2MovementProfile,
    Q2MovementResult, Q2RereleaseMovementInput, Q2RereleaseMovementPresentation,
    Q2RereleaseMovementProfile, Q2RereleaseMovementResult, Q3MovementInput, Q3MovementProfile,
    Q3MovementResult, Q3MovementState, QwMovementInput, QwMovementProfile, QwMovementResult,
    QwMovementState, WeaponState, WeaponStepInput, WeaponStepResult,
};
pub use protocol::{
    AngleWords, Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand,
    UserCommand,
};
pub use scene::BspPlane;
pub use session::{ActorCommand, CommandSource, ModClientCommand};
pub use source_match::{
    original_team, read_source_match_field, source_score, source_team, source_team_command,
    validate_source_match_field, write_source_match_field, ObjectiveRow, SourceMatchField,
    SourceMatchPlayer, SourceMatchServices, SourceObjectiveBinding, SourceObjectiveChange,
    SourceObjectiveState, SourcePrimaryMatch, SourceTeamAlias, SourceTeamCommand, SourceTeamValue,
};
pub use world::{TouchContact, TouchSurface};
pub mod held_weapon;
pub mod render;
pub mod flare;
pub mod model_attachment;
