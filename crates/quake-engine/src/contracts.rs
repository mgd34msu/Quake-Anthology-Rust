// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared game-agnostic core contracts for the unified parametric engine.
//!
//! Every spatial trace, movement step, projectile step, pusher step, weapon,
//! armor layer, mover, trigger, renderer trait, and audio profile is
//! parameterized purely through capability structs — never via a game-family
//! enum or branch.

use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

pub use quake_contracts::math::{vec3, Bounds, Plane, Vec3};

/// Stable entity handle inside the unified simulation world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub u32);

impl EntityId {
    /// Worldspawn sentinel entity (`edict 0` / `ENTITYNUM_WORLD`).
    pub const WORLD: Self = Self(0);

    #[inline]
    pub const fn is_world(self) -> bool {
        self.0 == 0
    }
}

/// Local player seat identifier for split-screen and multi-seat play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SeatId(pub u8);

/// Unified spatial content bitmask shared across planar brushes, hulls,
/// Bezier patches, submodels, and dynamic entities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ContentMask(pub u32);

impl ContentMask {
    pub const EMPTY: Self = Self(0);
    pub const SOLID: Self = Self(0x0000_0001);
    pub const WINDOW: Self = Self(0x0000_0002);
    pub const AUX: Self = Self(0x0000_0004);
    pub const LAVA: Self = Self(0x0000_0008);
    pub const SLIME: Self = Self(0x0000_0010);
    pub const WATER: Self = Self(0x0000_0020);
    pub const MIST: Self = Self(0x0000_0040);
    pub const AREAPORTAL: Self = Self(0x0000_8000);
    pub const PLAYERCLIP: Self = Self(0x0001_0000);
    pub const MONSTERCLIP: Self = Self(0x0002_0000);
    pub const CURRENT_0: Self = Self(0x0004_0000);
    pub const CURRENT_90: Self = Self(0x0008_0000);
    pub const CURRENT_180: Self = Self(0x0010_0000);
    pub const CURRENT_270: Self = Self(0x0020_0000);
    pub const CURRENT_UP: Self = Self(0x0040_0000);
    pub const CURRENT_DOWN: Self = Self(0x0080_0000);
    pub const ORIGIN: Self = Self(0x0100_0000);
    pub const MONSTER: Self = Self(0x0200_0000);
    pub const DEADMONSTER: Self = Self(0x0400_0000);
    pub const DETAIL: Self = Self(0x0800_0000);
    pub const TRANSLUCENT: Self = Self(0x1000_0000);
    pub const LADDER: Self = Self(0x2000_0000);
    pub const NO_WATERJUMP: Self = Self(0x4000_0000);

    pub const MASK_SOLID: Self = Self(Self::SOLID.0 | Self::WINDOW.0);
    pub const MASK_PLAYERSOLID: Self =
        Self(Self::SOLID.0 | Self::PLAYERCLIP.0 | Self::WINDOW.0 | Self::MONSTER.0);
    pub const MASK_MONSTERSOLID: Self =
        Self(Self::SOLID.0 | Self::MONSTERCLIP.0 | Self::WINDOW.0 | Self::MONSTER.0);
    pub const MASK_WATER: Self = Self(Self::WATER.0 | Self::LAVA.0 | Self::SLIME.0);
    pub const MASK_SHOT: Self =
        Self(Self::SOLID.0 | Self::MONSTER.0 | Self::WINDOW.0 | Self::DEADMONSTER.0);
    pub const MASK_CURRENT: Self = Self(
        Self::CURRENT_0.0
            | Self::CURRENT_90.0
            | Self::CURRENT_180.0
            | Self::CURRENT_270.0
            | Self::CURRENT_UP.0
            | Self::CURRENT_DOWN.0,
    );
    pub const MASK_ALL: Self = Self(0xFFFF_FFFF);

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Maps legacy negative BSP29 point contents (`-1..-5`) into unified `ContentMask`.
    #[inline]
    pub const fn from_bsp29(contents: i32) -> Self {
        match contents {
            -2 => Self::SOLID,
            -3 => Self::WATER,
            -4 => Self::SLIME,
            -5 => Self::LAVA,
            _ => Self::EMPTY,
        }
    }
}

impl BitOr for ContentMask {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for ContentMask {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for ContentMask {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for ContentMask {
    #[inline]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for ContentMask {
    type Output = Self;
    #[inline]
    fn not(self) -> Self {
        Self(!self.0)
    }
}

/// Unified collision surface flags shared across brushes, patches, and movers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SurfaceFlags(pub u32);

impl SurfaceFlags {
    pub const NONE: Self = Self(0);
    pub const SLICK: Self = Self(0x0000_0002);
    pub const SKY: Self = Self(0x0000_0004);
    pub const WARP: Self = Self(0x0000_0008);
    pub const NODAMAGE: Self = Self(0x0000_0010);
    pub const NOIMPACT: Self = Self(0x0000_0020);
    pub const NOSTEPS: Self = Self(0x0000_0040);
    pub const METALSTEPS: Self = Self(0x0000_0080);
    pub const LADDER: Self = Self(0x0000_0100);
    pub const NODRAW: Self = Self(0x0000_0200);

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }
}

impl BitOr for SurfaceFlags {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitAnd for SurfaceFlags {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

/// Swept collision geometry shape for unified spatial traces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TraceShape {
    /// Zero-size point / ray trace.
    Point,
    /// Axis-aligned bounding box swept from `start` to `end`.
    Aabb { mins: Vec3, maxs: Vec3 },
    /// Vertical sphere-swept capsule inscribed within `mins..maxs`.
    Capsule { mins: Vec3, maxs: Vec3 },
    /// Pre-expanded BSP clipnode hull (`hulls[0..2]` with Minkowski offset
    /// `hull.clip_mins - mins`, selecting `0` when `size.x < 3`, `1` when
    /// `size.x <= 32`, else `2` when `hull_index` is `None`).
    PreExpandedHull {
        hull_index: Option<usize>,
        mins: Vec3,
        maxs: Vec3,
    },
}

impl TraceShape {
    #[inline]
    pub fn bounds(&self) -> (Vec3, Vec3) {
        match *self {
            Self::Point => (vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0)),
            Self::Aabb { mins, maxs }
            | Self::Capsule { mins, maxs }
            | Self::PreExpandedHull { mins, maxs, .. } => (mins, maxs),
        }
    }
}

/// Complete spatial query specification for `UnifiedWorld::trace`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceProfile {
    pub shape: TraceShape,
    pub mask: ContentMask,
    pub pass_entity: Option<EntityId>,
    pub pass_owner: Option<EntityId>,
    /// When true, skip non-BSP entities (matches `MOVE_NOMONSTERS`).
    pub ignore_non_bsp: bool,
    /// Optional symmetric box expansion against non-BSP entities (e.g. `15.0` for `MOVE_MISSILE`).
    pub missile_expansion: Option<f32>,
    /// Optional source area index for area-portal visibility filtering.
    pub source_area: Option<usize>,
}

impl TraceProfile {
    pub const fn point(mask: ContentMask) -> Self {
        Self {
            shape: TraceShape::Point,
            mask,
            pass_entity: None,
            pass_owner: None,
            ignore_non_bsp: false,
            missile_expansion: None,
            source_area: None,
        }
    }

    pub const fn aabb(mins: Vec3, maxs: Vec3, mask: ContentMask) -> Self {
        Self {
            shape: TraceShape::Aabb { mins, maxs },
            mask,
            pass_entity: None,
            pass_owner: None,
            ignore_non_bsp: false,
            missile_expansion: None,
            source_area: None,
        }
    }

    pub const fn capsule(mins: Vec3, maxs: Vec3, mask: ContentMask) -> Self {
        Self {
            shape: TraceShape::Capsule { mins, maxs },
            mask,
            pass_entity: None,
            pass_owner: None,
            ignore_non_bsp: false,
            missile_expansion: None,
            source_area: None,
        }
    }

    pub const fn hull(mins: Vec3, maxs: Vec3, mask: ContentMask) -> Self {
        Self {
            shape: TraceShape::PreExpandedHull {
                hull_index: None,
                mins,
                maxs,
            },
            mask,
            pass_entity: None,
            pass_owner: None,
            ignore_non_bsp: false,
            missile_expansion: None,
            source_area: None,
        }
    }

    #[inline]
    pub const fn with_pass(mut self, entity: Option<EntityId>, owner: Option<EntityId>) -> Self {
        self.pass_entity = entity;
        self.pass_owner = owner;
        self
    }

    #[inline]
    pub const fn with_ignore_non_bsp(mut self, ignore: bool) -> Self {
        self.ignore_non_bsp = ignore;
        self
    }
}

/// Result of a unified spatial trace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOutcome {
    pub fraction: f32,
    pub endpos: Vec3,
    pub plane_normal: Vec3,
    pub plane_dist: f32,
    pub start_solid: bool,
    pub all_solid: bool,
    pub in_open: bool,
    pub in_water: bool,
    pub contents: ContentMask,
    pub surface_flags: SurfaceFlags,
    pub entity: Option<EntityId>,
    pub is_bsp: bool,
}

impl TraceOutcome {
    pub fn clear(end: Vec3) -> Self {
        Self {
            fraction: 1.0,
            endpos: end,
            plane_normal: vec3(0.0, 0.0, 0.0),
            plane_dist: 0.0,
            start_solid: false,
            all_solid: false,
            in_open: true,
            in_water: false,
            contents: ContentMask::EMPTY,
            surface_flags: SurfaceFlags::NONE,
            entity: None,
            is_bsp: false,
        }
    }
}

/// Read-only spatial query interface consumed by movement, ballistics, and pushers.
pub trait SpatialQuery {
    fn trace(&self, start: Vec3, end: Vec3, profile: &TraceProfile) -> TraceOutcome;
    fn point_contents(&self, point: Vec3, pass_entity: Option<EntityId>) -> ContentMask;
}

// ---------------------------------------------------------------------------
// Movement, Ballistic & Pusher Profiles (Pure Capability Data)
// ---------------------------------------------------------------------------

/// How horizontal wish directions are built from view angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WishAngleProjection {
    /// Compute `AngleVectors` with `pitch` scaled by `1 / divisor` (optionally negated)
    /// and zero `wishvel.z` without renormalizing `forward` in XY.
    PitchDivided { divisor: f32, negate_pitch: bool },
    /// Zero `forward.z` and `right.z` and renormalize both vectors in XY.
    FlatNormalized,
}

/// How command forward/side/up inputs are scaled into `wishspeed`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputScaleMode {
    /// Direct command units clamped to `max_speed` after `AddCurrents`.
    DirectClamp,
    /// `PM_CmdScale`: `max_axis / (127 * length(f, s, u)) * max_speed`.
    CmdScale3D,
}

/// Air acceleration rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AirAccelMode {
    /// Uncapped `wishspeed` with fixed acceleration factor (e.g. Q3 `1.0`).
    Uncapped { accel: f32 },
    /// Cap `wishspd` at `wish_cap` (e.g. `30.0`) while computing `accel * wish_speed * dt`.
    CappedWish { accel: f32, wish_cap: f32 },
    /// Classic/Rerelease Q2 `sv_airaccelerate`: when `0.0`, uses uncapped `fallback_accel` (`1.0`);
    /// when `> 0.0`, caps `wishspd` at `wish_cap` (`30.0`) using either `ground_accelerate` or `sv_airaccelerate`.
    DynamicAirAccel {
        sv_airaccelerate: f32,
        fallback_accel: f32,
        wish_cap: f32,
        use_ground_accel_when_nonzero: bool,
    },
}

/// Water acceleration formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterAccelMode {
    /// `addspeed = wishspeed - newspeed` (scalar post-friction speed).
    ScalarNewSpeed,
    /// `addspeed = wishspeed - dot(vel, wishdir)`.
    DotProduct,
}

/// Edge-friction dropoff probe strategy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeFrictionProbe {
    None,
    PointRay { forward_dist: f32, down_dist: f32 },
    FullHull { forward_dist: f32, down_dist: f32 },
}

/// When crouch posture can be entered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrouchGate {
    /// Crouch disabled (posture always standing).
    Disabled,
    /// Crouch initiation requires being on ground.
    GroundOnly,
    /// Crouch allowed on ground, or in air when `waterlevel <= 1`, not above water, and not on ladder.
    GroundOrDryAir,
    /// Crouch allowed on ground or in air.
    Unrestricted,
}

/// How waist-level water depth (`waterlevel == 2`) is probed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaistProbeMode {
    /// `(mins.z + maxs.z) * 0.5`.
    BoundsMidpoint,
    /// `(mins.z + view_height) * 0.5`.
    HalfToEye,
}

/// How waist-deep (`waterlevel == 2`) grounded wading behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WadingRule {
    /// `waterlevel >= 2` always enters `WaterMove`.
    SwimAtWaist,
    /// Grounded `waterlevel == 2` remains in `WalkMove` (scaled by `1 - (1 - swim_scale) * (wl / 3)`)
    /// and may jump; enters `WaterMove` only when `waterlevel > 2` or ungrounded `waterlevel >= 2`.
    GroundWadeAtWaist,
}

/// Condition under which upward velocity detaches the character from ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GroundKickoffRule {
    /// Detach when `vel.z > max_up_vel` (e.g. `180.0`).
    VelZAbove(f32),
    /// Detach when `vel.z > min_vz && dot(vel, ground_normal) > min_dot` (e.g. `0.0`, `10.0`).
    DotNormalAbove { min_vz: f32, min_dot: f32 },
}

/// Step-up / slide integration strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepSlideMode {
    /// Slide first; if blocked by vertical wall while grounded/in-water, step up `+step_height`,
    /// fly horizontally, `TryUnstick` on `< 1/32` XY progress, `WallFriction`, then push down `-step_height + old_vz * dt`.
    WalkWithWallFriction,
    /// Slide on ground AND slide from `+step_height` then drop `-step_height`; choose larger XY distance
    /// (unless down-trace normal `< min_walk_normal_z`), copying `down_vel.z`.
    CompareHorizontalDist,
    /// Slide move with gravity midpoint split; if bumped and eligible, trace up `step_height`,
    /// slide, trace down actual `step_size`, and clip velocity against floor normal.
    StepUpAndClip,
}

/// Post-landing timer policy (`PMF_TIME_LAND`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LandLockoutRule {
    None,
    /// Apply `high_ms` if `vz < high_vz`, else `low_ms` if `vz < low_vz`.
    /// `blocks_jump` controls whether `PMF_TIME_LAND` blocks `PM_CheckJump`
    /// (`true` in Q2 `pmove.c:780`, `false` in Q3 `bg_pmove.c:359-393`).
    ThresholdMs {
        low_vz: f32,
        low_ms: u32,
        high_vz: f32,
        high_ms: u32,
        require_crouch: bool,
        blocks_jump: bool,
    },
    /// Apply fixed `ms` on every landing (optionally gated on crouch).
    AlwaysMs {
        ms: u32,
        require_crouch: bool,
        blocks_jump: bool,
    },
}

impl LandLockoutRule {
    #[inline]
    pub const fn blocks_jump(self) -> bool {
        match self {
            Self::None => false,
            Self::ThresholdMs { blocks_jump, .. } | Self::AlwaysMs { blocks_jump, .. } => {
                blocks_jump
            }
        }
    }
}

/// Waterjump edge probe and velocity configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterJumpSpec {
    pub forward_dist: f32,
    pub solid_z_offset: f32,
    pub clear_z_offset: f32,
    pub forward_speed: f32,
    pub use_3d_forward: bool,
    pub up_speed: f32,
    pub duration_ms: u32,
    pub min_entry_vz: Option<f32>,
    pub cancel_on_falling: bool,
    pub skip_gravity_during_waterjump: bool,
    pub require_forward_or_jump: bool,
}

/// Ladder detection and climbing physics configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LadderMode {
    /// No ladder climbing.
    Disabled,
    /// Classic `PM_AddCurrents` ladder (`±climb_speed` Z, `±lateral_clamp` XY, accelerated + step-slid).
    ClassicAddCurrents {
        probe_dist: f32,
        climb_speed: f32,
        lateral_clamp: f32,
        pitch_threshold_deg: f32,
    },
    /// KEX Rerelease ladder (perpendicular ladder-plane strafing, underwater speed boost, crouch/jump climb).
    KexRerelease {
        probe_dist: f32,
        climb_speed: f32,
        underwater_climb_speed: f32,
        side_speed_clamp: f32,
        ladder_mod: f32,
        pitch_threshold_deg: f32,
    },
}

/// Character collision volume representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterTraceShape {
    Aabb,
    Capsule,
    PreExpandedHull,
}

/// Complete, pure-data character locomotion profile.
///
/// Every era (`netquake`, `quakeworld`, `q2_classic`, `q2_n64`, `q2_rerelease`,
/// `q3_arena`) and any custom rule mix is constructed as data on `MoveProfile`
/// and executed through a single `step_character` kernel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveProfile {
    pub standing_mins: Vec3,
    pub standing_maxs: Vec3,
    pub standing_view_height: f32,
    pub crouched_mins: Vec3,
    pub crouched_maxs: Vec3,
    pub crouched_view_height: f32,
    pub crouch_gate: CrouchGate,
    pub crouch_speed_scale: f32,
    pub trace_shape: CharacterTraceShape,
    pub trace_mask: ContentMask,

    pub gravity: f32,
    pub max_speed: f32,
    pub stop_speed: f32,
    pub ground_friction: f32,
    /// Highest `water_level` at which ground friction still applies (`1` for NQ/QW/Q3, `3` for Q2).
    pub ground_friction_max_water_level: u8,
    pub water_friction: f32,
    /// Minimum `water_level` at which water friction applies (`2` for NQ/QW, `1` for Q2/Q3).
    pub water_friction_min_level: u8,
    pub water_friction_scales_by_level: bool,
    pub friction_stop_snap: f32,
    pub friction_ignores_z_on_ground: bool,
    pub ground_accelerate: f32,
    pub air_accel: AirAccelMode,
    pub water_accelerate: f32,
    pub water_speed_scale: f32,
    pub water_accel_mode: WaterAccelMode,
    pub water_sink_speed: f32,
    pub water_step_up: bool,

    pub jump_velocity: f32,
    pub jump_adds_to_z: bool,
    pub jump_clamp_min_to_jump_vel: bool,
    /// Optional `[water, slime, lava]` upward swim velocities when holding jump in `waterlevel >= 2`.
    pub water_jump_button_speeds: Option<[f32; 3]>,

    pub wish_projection: WishAngleProjection,
    pub ground_wish_on_slope: bool,
    pub preserve_slope_speed: bool,
    pub input_scale_mode: InputScaleMode,
    pub edge_friction: f32,
    pub edge_friction_probe: EdgeFrictionProbe,

    pub ground_probe_dist: f32,
    pub ground_kickoff: GroundKickoffRule,
    pub min_walk_normal_z: f32,
    pub waist_probe_mode: WaistProbeMode,
    pub wading_rule: WadingRule,

    pub step_height: f32,
    pub overbounce: f32,
    pub symmetric_overclip: bool,
    pub clip_stop_epsilon: f32,
    pub gravity_midpoint_split: bool,
    pub three_plane_crease_slide: bool,
    pub step_slide_mode: StepSlideMode,
    /// Whether airborne movement runs step-slide (`true` for Q2/Q3) or pure slide/fly (`false` for NQ/QW).
    pub air_step_slide: bool,
    pub stair_snap_down: Option<f32>,
    pub correct_all_solid_26: bool,
    pub nudge_eighth_grid: bool,
    pub quantize_position: Option<f32>,
    pub snap_velocity_int: bool,

    pub land_lockout: LandLockoutRule,
    pub trick_jump_ms: u32,
    pub crash_land_enabled: bool,
    pub water_jump: WaterJumpSpec,
    pub ladder_mode: LadderMode,
}

/// Stopping rule for ballistic / bouncing projectiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BallisticStopRule {
    /// Never come to rest on bounce (unlimited wallbounce).
    Never,
    /// Stop immediately on any impact (rockets, bolts, nails).
    StopOnImpact,
    /// Come to rest when `normal.z > min_normal_z && vel.z < max_vel_z`.
    FloorNormalAndVelZ { min_normal_z: f32, max_vel_z: f32 },
    /// Come to rest when `normal.z > min_normal_z && speed < max_speed`.
    FloorNormalAndSpeed { min_normal_z: f32, max_speed: f32 },
    /// Come to rest on any floor with `normal.z > min_normal_z`.
    FloorNormalAlways { min_normal_z: f32 },
}

/// Complete, pure-data projectile / toss / bounce profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallisticProfile {
    pub gravity: f32,
    pub gravity_scale: f32,
    pub backoff: f32,
    pub post_reflect_scale: f32,
    pub stop_epsilon: f32,
    pub surface_clearance: f32,
    pub stop_rule: BallisticStopRule,
    pub max_bounces: Option<u32>,
    pub max_velocity: f32,
    pub trace_shape: TraceShape,
    pub trace_mask: ContentMask,
    pub missile_expansion: Option<f32>,
    pub ignore_noimpact_sky: bool,
}

/// Complete, pure-data transactional pusher profile (`SV_PushMove` / `SV_PushRotate`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PusherProfile {
    /// Clear `on_ground` flag on non-walking riders during push.
    pub clear_onground_for_non_walkers: bool,
    /// Collapse pinched non-solid/trigger corpse bounds instead of blocking the pusher.
    pub collapse_nonsolid_corpses: bool,
    /// Rotate carried riders around the pusher pivot when angular velocity is nonzero.
    pub rotate_riders: bool,
    /// Content mask used when sweeping carried/pushed riders against the world.
    pub rider_trace_mask: ContentMask,
}

impl Default for PusherProfile {
    fn default() -> Self {
        Self {
            clear_onground_for_non_walkers: true,
            collapse_nonsolid_corpses: true,
            rotate_riders: true,
            rider_trace_mask: ContentMask::MASK_PLAYERSOLID,
        }
    }
}

// ---------------------------------------------------------------------------
// Wave-2 Ready Combat, Weapon, Mover, Trigger, Render, Audio & Guest Contracts
// ---------------------------------------------------------------------------

/// Bitflags modifying damage evaluation and armor absorption.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DamageFlags(pub u32);

impl DamageFlags {
    pub const NONE: Self = Self(0);
    pub const RADIUS: Self = Self(0x0001);
    pub const NO_ARMOR: Self = Self(0x0002);
    pub const ENERGY: Self = Self(0x0004);
    pub const NO_KNOCKBACK: Self = Self(0x0008);
    pub const BULLET: Self = Self(0x0010);
    pub const NO_PROTECTION: Self = Self(0x0020);
    pub const PIERCE_PLAYER_ARMOR: Self = Self(0x0040);
    pub const SELF_HALF: Self = Self(0x0080);
    pub const TELEFRAG: Self = Self(0x0100);

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl BitOr for DamageFlags {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// Parametric armor or power-armor layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorLayer {
    pub kind_tag: u16,
    pub save_ratio: f32,
    pub energy_save_ratio: f32,
    pub max_absorb: Option<f32>,
    /// Optional 3D frontal cone dot threshold (e.g. `0.3` for power screen).
    pub frontal_cone_dot: Option<f32>,
    pub resource_cost_per_point: f32,
    pub depletes_when_invuln: bool,
}

/// Parametric splash-damage envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplashSpec {
    pub radius: f32,
    pub max_damage: f32,
    pub falloff_per_unit: f32,
    pub damage_scale: f32,
    pub self_scale: f32,
    pub require_dual_los: bool,
    pub knockback_scale: f32,
}

/// Complete damage specification for direct hits and splash events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageSpec {
    pub amount: f32,
    pub knockback: f32,
    pub flags: DamageFlags,
    pub damage_scale: f32,
    pub splash: Option<SplashSpec>,
    pub means_of_death: u32,
}

/// Frame-driven animation and fire timeline for weapons and entities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTimeline {
    pub frame_rate_hz: f32,
    pub first_frame: u16,
    pub frame_count: u16,
    pub fire_frame: u16,
    pub looping: bool,
    pub quick_switch_hz: Option<f32>,
}

/// Stable ammo pool identifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AmmoPoolId(pub u16);

/// Parametric weapon slot specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponSlotSpec {
    pub slot: u8,
    pub tier: u8,
    pub ammo_pool: Option<AmmoPoolId>,
    pub ammo_per_shot: u16,
    pub refire_secs: f32,
    pub fire_delay_secs: f32,
    pub damage: DamageSpec,
    pub ballistic: Option<BallisticProfile>,
    pub view_kick_pitch: f32,
    pub aim_assist_dot: Option<f32>,
    pub timeline: FrameTimeline,
}

/// Parametric brush mover specification (doors, plats, trains, rotators).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverSpec {
    pub speed: f32,
    pub lip: f32,
    pub wait_secs: f32,
    pub crush_damage: f32,
    pub reverse_on_block: bool,
    pub shoot_only: bool,
    pub rotation_axis: Option<Vec3>,
    pub rotation_degrees: f32,
    pub pivot: Vec3,
    pub area_portal: Option<usize>,
}

/// Parametric world trigger specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerSpec {
    pub delay_secs: f32,
    pub wait_secs: f32,
    pub count: u32,
    pub push_speed: f32,
    pub hurt_damage: f32,
    pub start_off: bool,
    pub toggleable: bool,
    pub teleport_exit_speed: f32,
    pub filter_mask: ContentMask,
}

/// Parametric rendering and presentation traits (pickups, viewmodels, death camera, lights).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderTraits {
    pub rotate_deg_per_sec: f32,
    pub bob_amplitude: f32,
    pub bob_base_z: f32,
    pub bob_freq_scale: f32,
    pub dlight_radius: f32,
    pub dlight_color: [f32; 3],
    pub minlight: bool,
    pub glow: bool,
    pub weapon_bob_forward_scale: f32,
    pub rotational_gun_bob: bool,
    pub death_view_height: f32,
    pub death_roll_deg: f32,
    pub death_pitch_deg: f32,
}

/// Parametric spatial audio attenuation and stereo law profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialAudioProfile {
    pub full_volume_dist: f32,
    pub attenuation_scale: f32,
    pub static_attenuation_scale: f32,
    pub stereo_pan_scale: f32,
    pub stereo_pan_base: f32,
    pub eye_only_underwater_muffle: bool,
    pub wall_occlusion: bool,
}

/// Hook phase where stacked guest VMs (`.dat`, `.dll`, `.so`, `.qvm`) intercept engine execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuestHookPhase {
    PreFrame,
    PostFrame,
    ClientThink,
    EntityThink,
    Touch,
    Blocked,
    Use,
    Pain,
    Die,
    TraceOverride,
    WeaponFire,
}
