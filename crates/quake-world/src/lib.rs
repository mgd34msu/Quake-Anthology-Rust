// SPDX-License-Identifier: GPL-2.0-or-later
//! World authority layer: actor registry, bodies, scheduler, spatial.
//! Port of `src/world/`.

#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant,
    clippy::result_large_err,
    clippy::should_implement_trait,
    clippy::new_without_default,
    clippy::len_without_is_empty,
    clippy::wrong_self_convention,
    clippy::doc_lazy_continuation
)]

pub mod actor_trace;
pub mod adapt;
pub mod aim;
pub mod authority;
pub mod body;
pub mod brush;
pub mod capsule;
pub mod cells;
pub mod client_outputs;
pub mod clip_solids;
pub mod clocks;
pub mod collision;
pub mod collision2;
pub mod damage_modifier;
pub mod event_target;
pub mod feedback;
pub mod gameplay;
pub mod media;
pub mod message_routing;
pub mod mod_callback_inputs;
pub mod mod_client_applications;
pub mod mod_client_command;
pub mod mod_client_input;
pub mod mod_client_input_values;
pub mod mod_client_outputs;
pub mod mod_commands;
pub mod mod_match;
pub mod mod_objectives;
pub mod mod_operation;
pub mod model;
pub mod model_match;
pub mod mutations;
pub mod pipeline;
pub mod pvs;
pub mod q1_aim;
pub mod q1_provider;
pub mod q2_provider;
pub mod q2_scene;
pub mod q3_clip_models;
pub mod q3_collision;
pub mod q3_map;
pub mod q3_patch;
pub mod q3_polylib;
pub mod q3_settings;
pub mod q3_topology;
pub mod q3_world;
pub mod qc_link;
pub mod rerelease_spatial;
pub mod scene_queries;

pub mod callback_inputs;
pub mod pickup_rules;
pub mod placement_offsets;
pub mod q3_model;
pub mod registry;
pub mod resources;
pub mod rules;
pub mod scheduler;
pub mod session;
pub mod skin;
pub mod solid_space;
pub mod source_slots;
pub mod spatial;
pub mod sweep;
pub mod transitions;
pub mod triangle;
pub mod triggers;
pub mod unified_events;
pub mod unified_prediction;

pub use aim::{aim_q1, Q1AimTargets};
pub use authority::{apply_damage, require_policy, DamageOutcome, DamageRequest, PolicyRegistry};
pub use body::{BodyAttachment, BodyState, BodyTable, FollowKind, LinkedBody};
pub use clocks::{same_time_unit, validate_time, SourceClock};
pub use collision::{
    create_q1_collision, hull_point_contents, q1_hull_point_contents, trace_hull, trace_point,
    Q1ClipChild, Q1ClipNode, Q1Collision, Q1CollisionOptions, Q1CollisionTrace, Q1Hull,
    TraceResult, TraceShape, Q1_CONTENTS_EMPTY, Q1_CONTENTS_SOLID,
};
pub use gameplay::{
    absorb_native_armor, inventory_give, validate_armor_fallback, Arithmetic, ArmorDamageFlags,
    ArmorState, CombatState, PoweredProtectionState, Q2ArmorProfile, Reaction, RegularArmorState,
    SharedInventoryTable, VictimArmorContext,
};
pub use media::{trace_brush_media, MediaEndpoint, MediumBrush, TraceMedia};
pub use mod_client_applications::{
    ApplicationError, ApplicationEvent, ApplicationInput, ApplicationOutcome, ModClientApplications,
};
pub use mod_client_command::{
    mod_client_command_aim, mod_client_command_impulse, mod_client_command_scalar,
    mod_client_move_scale, mod_client_output_changes,
};
pub use mod_client_input_values::{
    mod_client_input_values, ModClientAngleSpace, ModClientApplication, ModClientEvent,
    ModClientEventKind, ModClientIdentity, ModClientScope,
};
pub use mod_client_outputs::{
    read_mod_client_outputs, validate_mod_client_outputs, ModClientOutputLease, ModClientOutputs,
    SourceModClientOutputs,
};
pub use mod_commands::{
    read_mod_command, ModCommandBinding, ModCommandInvokeHandler, ModCommandReadScriptHandler,
};
pub use mod_match::ModMatchState;
pub use q1_client_visibility::Q1ClientEye;
pub use q3_clip_models::{
    create_box_model, create_box_model_with_counters, create_capsule_model,
    create_capsule_model_with_counters, CollisionDebugHost, CollisionDebugSurface, DebugBlock,
};
pub use qc_link::qc_link_bounds;
pub use registry::{next_actor_generation, SessionActorRegistry};
pub use resources::{CloseError, ResourceScope, SessionResource};
pub use scene_queries::{
    create_scene_queries_q1, create_scene_queries_q2, create_scene_queries_q3, SharedSceneQueries,
};
pub use scheduler::{
    think_callback_time, think_result, FrameScheduler, PendingThink, SchedulerOptions,
    ThinkNotRunReason, ThinkResult,
};
pub use session_mods::ModContribution;
pub use source_slots::{
    quake_edict_lifetime, ActorLifetimePolicy, LifetimeClear, LifetimeExhaustion, LifetimeReuse,
    SourceActorSlots, SourceActorSlotsOptions, SourceSlotState, SourceSlotStorage,
};
pub use spatial::{
    bounds_center, bounds_contain_point, bounds_intersect, bounds_overlap, ActorCollision,
    ActorCollisionShape, CollisionRole, Q3Owner, SpatialActor, SpatialIndex, VisitAction,
};
pub use transitions::{
    MissionGate, SharedTransitionCoordinator, TransitionDecision, TransitionIntent, TransitionMode,
};
pub use triggers::{touch_q1_triggers, Q1TriggerServices};

pub use capsule::{bsp_trace_point, capsule_bounds, capsule_plane_offset, capsule_trace_q1};

pub use rules::{check_damage, DamageCheck};

pub use brush::{brush_contains_point, brush_trace, Brush};

pub use model::{
    bounds_overlap as model_bounds_overlap, point_in_bounds, sphere_overlap, ModelBounds,
};

pub use model_match::{match_trace, MatchModel};

pub use triangle::{trace_triangle, Triangle, TriangleHit};

pub use skin::{trace_mesh, trace_mesh_all, SkinMesh};

pub use feedback::{feedback_kick, DamageFeedback, FeedbackKind};

pub use mod_operation::{ModOperation, Registration, RegistrationKind};
pub use pipeline::{
    admit_damage, after_health, handled_outcome, run_pipeline, DamageEvent, Preparation,
};

pub mod debug_lines;
pub mod world_text_store;

pub mod actor_callbacks;

pub mod actors;
pub mod gameplay_authority;
pub mod mods_host;
pub mod movement_providers;
pub mod q1_client_visibility;
pub mod q3_allocation;
pub mod q3_engine_world;
pub mod q3_server_world;
pub mod session_barrels;
pub mod session_mods;
pub mod world_navigation;
pub mod world_prediction;
