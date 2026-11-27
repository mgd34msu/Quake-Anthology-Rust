// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric Quake engine core (`contracts`, `spatial`, `physics`).
//!
//! Zero game-family enums or branches: every spatial query, character movement
//! step, projectile step, and transactional pusher step is parameterized purely
//! via capability structs so NetQuake, QuakeWorld, Q2 Classic, Q2 N64,
//! Q2 Rerelease, Q3 Arena, and custom profiles run simultaneously in one world
//! and tick.

pub mod contracts;
pub mod physics;
pub mod spatial;

pub use contracts::{
    AmmoPoolId, ArmorLayer, BallisticProfile, BallisticStopRule, ContentMask, DamageFlags,
    DamageSpec, EntityId, FrameTimeline, GuestHookPhase, MoveProfile, MoverSpec, PusherProfile,
    RenderTraits, SeatId, SpatialAudioProfile, SpatialQuery, SplashSpec, SurfaceFlags,
    TraceOutcome, TraceProfile, TraceShape, TriggerSpec, WeaponSlotSpec,
};
pub use physics::{
    clip_velocity, step_ballistic, step_character, step_pusher, BallisticState,
    BallisticStepResult, BlockedResponse, CharacterInput, CharacterState, CharacterStepResult,
    CrashLandEvent, PusherMotion, PusherRider, PusherStepResult,
};
pub use spatial::{
    AreaPortal, AreaPortalGraph, BrushSide, DynamicEntity, InlineSubmodel, PatchSurface,
    PlanarBrush, PreExpandedHullSet, UnifiedWorld,
};
