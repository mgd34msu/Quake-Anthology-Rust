// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared physics family dispatch ported from `physics.ts`.
//!
//! The TS `SharedPhysics` class dispatches every body step by family:
//! Q1 uses `q1` trace policy + `pushQ1` / water transition; Q2 uses
//! `q2` policy with classic/rerelease leaf contents; Q3 uses Q3 trace.
//! This module ports the full dispatch: family tags on solids, motion
//! records, trace-policy selection, per-family stepped integration
//! through `quake-movement::swept_step`, water-transition bands,
//! pusher/walk/fly entry points, and gravity bookkeeping. The BSPTree
//! scene queries stay behind the [`PhysicsScene`] seam; source-owned
//! collision/motion/flags stay behind [`SourceBodyPhysics`] and the
//! [`SharedPhysicsOptions`] host callbacks.
//! Covered already: `PhysicsFamily`, `SharedSolid`, `SharedPhysicsFlags`,
//! `PhysicsEvent`, `DEFAULT_MASK`, family routing helpers, water bands,
//! and the open-air `step` kernel (no motion record).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_contracts::numeric::NumericProfile;

/// `PhysicsFamily` from `physics.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsFamily {
    Q1,
    Q2,
    Q3,
}

impl PhysicsFamily {
    pub fn name(self) -> &'static str {
        match self {
            PhysicsFamily::Q1 => "q1",
            PhysicsFamily::Q2 => "q2",
            PhysicsFamily::Q3 => "q3",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "q1" => Some(PhysicsFamily::Q1),
            "q2" => Some(PhysicsFamily::Q2),
            "q3" => Some(PhysicsFamily::Q3),
            _ => None,
        }
    }
}

/// Shared solid tag (`SharedSolid` subset kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct SharedSolid {
    pub solid: SolidKind,
    pub model: Option<i32>,
    pub family: PhysicsFamily,
    pub owner: Option<u32>,
    pub monster: bool,
    pub dead_monster: bool,
    pub item: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolidKind {
    None,
    Trigger,
    Box,
    Brush,
}

/// Movement flags that ride with the body (`SharedPhysicsFlags`).
/// The TS interface uses optional fields; the kernel stores one
/// concrete value per field and merges source flags over local ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedPhysicsFlags {
    pub always_touch: bool,
    pub fly: bool,
    pub swim: bool,
    pub partial_ground: bool,
    pub dead: bool,
    pub player: bool,
    pub water_level: i32,
    pub water_type: i32,
    /// `enemy`: the actor this fighter tracks (monster step).
    pub enemy: Option<u32>,
    /// `deltaYaw`: accumulated yaw drift for team-pushed players.
    pub delta_yaw: f32,
    /// `teamSlave`: pusher team membership (Q2 new-toss gate).
    pub team_slave: bool,
}

impl Default for SharedPhysicsFlags {
    fn default() -> Self {
        Self {
            always_touch: false,
            fly: false,
            swim: false,
            partial_ground: false,
            dead: false,
            player: false,
            water_level: 0,
            water_type: 0,
            enemy: None,
            delta_yaw: 0.0,
            team_slave: false,
        }
    }
}

/// `SolidKind` tag spelling for checkpoints (`SharedSolid.solid`).
impl SolidKind {
    pub fn name(self) -> &'static str {
        match self {
            SolidKind::None => "none",
            SolidKind::Trigger => "trigger",
            SolidKind::Box => "box",
            SolidKind::Brush => "brush",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "none" => Some(SolidKind::None),
            "trigger" => Some(SolidKind::Trigger),
            "box" => Some(SolidKind::Box),
            "brush" => Some(SolidKind::Brush),
            _ => None,
        }
    }
}

/// Q2/Q3 motion kinds (`Q2Motion.kind` in `content/q2/foundation/host.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2MotionKind {
    Stationary,
    Push,
    Stop,
    Toss,
    NewToss,
    Bounce,
    WallBounce,
    Fly,
    FlyMissile,
    Step,
}

impl Q2MotionKind {
    pub fn name(self) -> &'static str {
        match self {
            Q2MotionKind::Stationary => "stationary",
            Q2MotionKind::Push => "push",
            Q2MotionKind::Stop => "stop",
            Q2MotionKind::Toss => "toss",
            Q2MotionKind::NewToss => "new-toss",
            Q2MotionKind::Bounce => "bounce",
            Q2MotionKind::WallBounce => "wall-bounce",
            Q2MotionKind::Fly => "fly",
            Q2MotionKind::FlyMissile => "fly-missile",
            Q2MotionKind::Step => "step",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "stationary" => Some(Q2MotionKind::Stationary),
            "push" => Some(Q2MotionKind::Push),
            "stop" => Some(Q2MotionKind::Stop),
            "toss" => Some(Q2MotionKind::Toss),
            "new-toss" => Some(Q2MotionKind::NewToss),
            "bounce" => Some(Q2MotionKind::Bounce),
            "wall-bounce" => Some(Q2MotionKind::WallBounce),
            "fly" => Some(Q2MotionKind::Fly),
            "fly-missile" => Some(Q2MotionKind::FlyMissile),
            "step" => Some(Q2MotionKind::Step),
            _ => None,
        }
    }
}

/// Engine-owned body motion (`Q2Motion`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Motion {
    pub actor: u32,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub kind: Q2MotionKind,
    pub gravity: f32,
    pub gravity_vector: Vec3,
    pub clip_mask: i32,
    pub owner: Option<u32>,
}

/// Q2 engine edition (`SharedPhysicsOptions.q2Edition`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Q2Edition {
    #[default]
    Classic,
    Rerelease,
}

impl Q2Edition {
    pub fn name(self) -> &'static str {
        match self {
            Q2Edition::Classic => "classic",
            Q2Edition::Rerelease => "rerelease",
        }
    }

    pub fn is_rerelease(self) -> bool {
        matches!(self, Q2Edition::Rerelease)
    }
}

/// Collision shape (`ActorCollision.shape`). The TS `SharedSolid`
/// `q1Corpse` flag rides on [`ActorCollision::q1_corpse`] and on the
/// host's corpse map for solids (see `set_q1_corpse`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionShape {
    Box,
    Capsule,
    Model(i32),
}

/// Collision role (`ActorCollision.role`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionRole {
    Solid,
    Trigger,
}

/// Exact scene collision (`ActorCollision`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorCollision {
    pub family: PhysicsFamily,
    pub shape: CollisionShape,
    pub contents: i32,
    pub owner: Option<u32>,
    pub q1_corpse: bool,
    pub role: CollisionRole,
    pub monster: bool,
    pub dead_monster: bool,
}

/// `SourceBodyPhysics`: source-owned physics. Source fields stay in the
/// caller; collision and rider movement stay in the dispatcher.
pub trait SourceBodyPhysics {
    /// `collision()`: source solid tag.
    fn collision(&self) -> Option<SharedSolid>;
    /// `motion()`: source motion record.
    fn motion(&self) -> Option<Q2Motion>;
    /// `flags()`: source flags (override local on read).
    fn flags(&self) -> Option<SharedPhysicsFlags>;
    /// `writeFlags(changes)`: source write-through.
    fn write_flags(&mut self, changes: SharedPhysicsFlags);
    /// `writeAngularVelocity(value)`: source write-through.
    fn write_angular_velocity(&mut self, value: Vec3);
    /// `waterTransition()`: source-side Q1 water bookkeeping.
    fn water_transition(&mut self);
}

/// Physics event kind emitted on water/landing transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsEventKind {
    WaterEnter,
    WaterLeave,
    Land,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsEvent {
    pub actor: u32,
    pub kind: PhysicsEventKind,
    pub origin: Vec3,
}

/// Q1 trace move mode (`TracePolicy.move`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceMove {
    Normal,
    NoMonsters,
    Missile,
}

/// Q2 leaf-contents mode (rerelease merges leaf contents).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafContents {
    Merged,
    Stored,
}

/// Trace policy (`policy(family)`): family tag plus the mask/mode the
/// scene query runs with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TracePolicy {
    Q1 {
        move_mode: TraceMove,
    },
    Q2 {
        contents_mask: i32,
        leaf: LeafContents,
    },
    Q3 {
        contents_mask: i32,
    },
}

/// Scene trace request (`Q2TraceRequest` body-trace shape).
#[derive(Clone, Debug)]
pub struct TraceRequest {
    pub start: Vec3,
    pub end: Vec3,
    pub bounds: Option<Bounds>,
    pub ignore: Option<u32>,
    pub mask: i32,
    pub policy: TracePolicy,
}

/// Trace hit tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraceHit {
    None,
    World,
    Actor(u32),
}

/// Touch surface facts carried on impact.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceSurface {
    pub name: String,
    pub flags: u32,
    pub value: i32,
}

/// Trace outcome (`TraceResult` dispatch subset).
#[derive(Clone, Debug, PartialEq)]
pub struct TraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub start_solid: bool,
    pub all_solid: bool,
    pub hit: TraceHit,
    pub plane: Option<Plane>,
    pub source_plane: Plane,
    pub surface: Option<TraceSurface>,
    /// Q2 scene representation (`trace.kind === "q2"`).
    pub q2: bool,
    /// Q1 surface flags (`trace.surfaceFlags`).
    pub q1_surface_flags: Option<u32>,
}

impl TraceResult {
    /// Open-air result: the sweep completes without contact.
    pub fn open_air(end: Vec3) -> Self {
        Self {
            fraction: 1.0,
            end,
            start_solid: false,
            all_solid: false,
            hit: TraceHit::None,
            plane: None,
            source_plane: Plane {
                normal: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -1.0,
                },
                distance: 0.0,
            },
            surface: None,
            q2: false,
            q1_surface_flags: None,
        }
    }

    pub fn hit_actor(&self) -> Option<u32> {
        match self.hit {
            TraceHit::Actor(actor) => Some(actor),
            _ => None,
        }
    }
}

/// Actor registry leg (`SessionActorRegistry` dispatch subset).
pub trait PhysicsActors {
    fn is_live(&self, actor: u32) -> bool;
    /// Registry revision (bumped on allocate/bind/release).
    fn revision(&self) -> u64;
    /// All registered actor ids (candidates source).
    fn observations(&self) -> Vec<u32>;
    /// Release cleanup: dispatcher drops its per-actor maps.
    fn release_cleanup(&mut self, actor: u32);
}

/// Touch contact (`TouchContact` spawn subset).
#[derive(Clone, Debug, PartialEq)]
pub struct TouchContact {
    pub self_actor: u32,
    pub other: u32,
    pub plane: Option<Plane>,
    pub surface: Option<TraceSurface>,
    /// Rerelease scene touch (`sourceTrace.kind === "q2-rerelease"`).
    pub rerelease: bool,
    /// The opposite direction of a rerelease pair.
    pub inverted: bool,
}

/// Actor callback leg (`ActorCallbackTable` dispatch subset).
pub trait PhysicsCallbacks {
    fn touch(&mut self, contact: &TouchContact);
}

/// `stepQ2NewToss` runner seam. The full port lives in
/// `crate::new_toss`; the host wires it here when present.
pub trait NewTossRunner {
    /// Returns the TS `stepQ2NewToss` outcome tag.
    fn step(&mut self, actor: u32, elapsed: f32) -> StepOutcome;
}

/// Rerelease fly-move seam. The full port lives behind
/// `crate::q2_rerelease_slide`.
pub trait RereleaseFlyRunner {
    fn fly_move(&mut self, actor: u32, elapsed: f32, new_toss: bool);
}

/// Q1 pusher seam (`pushQ1Pusher`). The Q1 pusher kernel lives in
/// `quake-movement::q1_pusher`.
pub trait Q1PusherRunner {
    /// Returns the blocking obstacle, if any.
    fn push_move(&mut self, actor: u32, displacement: Vec3, angular: Vec3) -> Option<u32>;
}

/// Q1 pusher ground tag (`Q1PhysicsEntity.state.ground` in the TS):
/// none, riding an actor, or the world actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1GroundTag {
    None,
    Actor(u32),
    World,
}

/// Q1 pusher entity view (`Q1PhysicsEntity` in the TS projection):
/// the kernel-visible fields `readQ1Pusher`/`writeQ1Pusher` map.
/// `solid` spells `"not" | "trigger" | "box" | "slidebox" | "bsp" |
/// "corpse"`; `local_time_seconds`/`next_think_seconds` are always
/// zero here (the zero elapsed of `pushQ1` carries no think drift;
/// source think times stay with the host).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PusherEntity {
    pub actor: u32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub old_origin: Vec3,
    pub angular_velocity: Vec3,
    pub move_type: i32,
    pub flags: i32,
    pub ground: Q1GroundTag,
    pub water_level: i32,
    pub water_type: i32,
    pub solid: String,
    pub bounds: Bounds,
    pub absolute_bounds: Bounds,
    pub local_time_seconds: f64,
    pub next_think_seconds: f64,
}

/// TS `step` outcome (`stepQ2NewToss` result or idle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Moved,
    Stopped,
    TeamSlave,
    Removed,
    Idle,
}

/// Comparator for candidate ordering (`SharedPhysicsOptions.sourceOrder`).
pub type SourceOrder = fn(u32, u32) -> Ordering;

pub fn default_source_order(a: u32, b: u32) -> Ordering {
    a.cmp(&b)
}

/// `SharedPhysicsOptions`: host injection. The scene, actors and
/// callbacks are trait objects; getters/writers/event are optional
/// closures mirroring the TS optional fields.
pub struct SharedPhysicsOptions {
    pub q1_water_transition: Option<Box<dyn FnMut(u32)>>,
    pub actors: Box<dyn PhysicsActors>,
    pub callbacks: Box<dyn PhysicsCallbacks>,
    pub scene: Box<dyn PhysicsScene>,
    pub numeric: NumericProfile,
    pub source_order: SourceOrder,
    pub world_actor: Box<dyn FnMut() -> Option<u32>>,
    pub on_blocked: Box<dyn FnMut(u32, u32)>,
    pub get_collision: Option<Box<dyn FnMut(u32) -> Option<SharedSolid>>>,
    pub get_motion: Option<Box<dyn FnMut(u32) -> Option<Q2Motion>>>,
    pub get_flags: Option<Box<dyn FnMut(u32) -> Option<SharedPhysicsFlags>>>,
    pub write_flags: Option<Box<dyn FnMut(u32, SharedPhysicsFlags)>>,
    pub write_angular_velocity: Option<Box<dyn FnMut(u32, Vec3)>>,
    pub event: Option<Box<dyn FnMut(PhysicsEvent)>>,
    pub gravity: Option<f32>,
    pub max_velocity: Option<f32>,
    pub q2_edition: Q2Edition,
    pub stop_speed: Option<Box<dyn FnMut() -> f32>>,
    pub take_kill_velocity: Option<Box<dyn FnMut(u32) -> bool>>,
}

/// Family routing: which `PhysicsFamily` a source kind steps as.
/// Mirrors `preset_for_kind` in `simulation_runtime.rs` but spelled
/// by TS kind strings for strategy/physics tests.
pub fn physics_family_for_kind(kind: &str) -> PhysicsFamily {
    match kind {
        "q1" | "quakec" | "loading" => PhysicsFamily::Q1,
        "q2" | "q2-native" | "q2Native" => PhysicsFamily::Q2,
        "q3" | "q3-qvm" | "q3Qvm" => PhysicsFamily::Q3,
        _ => PhysicsFamily::Q2,
    }
}

/// Trace-policy spelling for a family, mirroring `policy(family)`.
pub fn trace_policy_name(family: PhysicsFamily) -> &'static str {
    match family {
        PhysicsFamily::Q1 => "q1",
        PhysicsFamily::Q2 => "q2",
        PhysicsFamily::Q3 => "q3",
    }
}

/// Leaf-contents mode Q2 rerelease reads (`merged` vs `stored`).
pub fn q2_leaf_contents(rerelease: bool) -> &'static str {
    if rerelease {
        "merged"
    } else {
        "stored"
    }
}

/// Contents mask used by `defaultMask` in the TS scheduler.
pub const DEFAULT_MASK: i32 = 0x02020003;

/// Family preset: the `quake-movement` `PhysicsPreset` the step uses.
/// Reuses the kernel presets so family dispatch cannot drift.
pub fn preset_for_family(family: PhysicsFamily) -> quake_movement::PhysicsPreset {
    match family {
        PhysicsFamily::Q1 => quake_movement::PhysicsPreset::q1(),
        PhysicsFamily::Q2 => quake_movement::PhysicsPreset::q2(),
        PhysicsFamily::Q3 => quake_movement::PhysicsPreset::q3(),
    }
}

/// Family of a `SourceRuntimeKind` (delegates to string routing so the
/// two layers share one table).
pub fn family_of_runtime_kind(kind: crate::simulation_runtime::SourceRuntimeKind) -> PhysicsFamily {
    use crate::simulation_runtime::SourceRuntimeKind as K;
    match kind {
        K::Q1 | K::Quakec | K::Loading => PhysicsFamily::Q1,
        K::Q2 | K::Q2NativeClassic | K::Q2NativeRerelease => PhysicsFamily::Q2,
        K::Q3 | K::Q3Qvm => PhysicsFamily::Q3,
    }
}

/// Zero vector (TS `zeroVec3`).
pub const ZERO_VEC3: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

pub fn v_add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

pub fn v_sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

pub fn v_scale(v: Vec3, value: f32) -> Vec3 {
    Vec3 {
        x: v.x * value,
        y: v.y * value,
        z: v.z * value,
    }
}

pub fn v_dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

pub fn v_moving(v: Vec3) -> bool {
    v.x != 0.0 || v.y != 0.0 || v.z != 0.0
}

pub fn bounds_intersect(a: Bounds, b: Bounds) -> bool {
    a.min.x <= b.max.x
        && a.min.y <= b.max.y
        && a.min.z <= b.max.z
        && b.min.x <= a.max.x
        && b.min.y <= a.max.y
        && b.min.z <= a.max.z
}

/// Slide clip with the TS deadband (`clip`): velocity minus
/// `overbounce * (v . n) * n`, components in `(-0.1, 0.1)` zeroed.
pub fn clip_velocity(velocity: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let backoff = v_dot(velocity, normal) * overbounce;
    let clipped = v_sub(velocity, v_scale(normal, backoff));
    let stop = |v: f32| {
        if v > -0.1 && v < 0.1 {
            0.0
        } else {
            v
        }
    };
    Vec3 {
        x: stop(clipped.x),
        y: stop(clipped.y),
        z: stop(clipped.z),
    }
}

/// One stepped body: swept integration state.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsBody {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub family: PhysicsFamily,
    pub ground_z: f32,
    pub water_level: i32,
    /// Orientation angles (`BodyState.angles`).
    pub angles: Vec3,
    /// Local hull bounds (`BodyState.bounds`).
    pub bounds: Bounds,
    /// Ground support actor (`BodyState.ground`).
    pub ground: Option<u32>,
}

impl PhysicsBody {
    pub fn new(origin: Vec3, family: PhysicsFamily) -> Self {
        Self {
            origin,
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            family,
            ground_z: 0.0,
            water_level: 0,
            angles: ZERO_VEC3,
            bounds: Bounds {
                min: Vec3 {
                    x: -8.0,
                    y: -8.0,
                    z: -8.0,
                },
                max: Vec3 {
                    x: 8.0,
                    y: 8.0,
                    z: 8.0,
                },
            },
            ground: None,
        }
    }
}

/// `Pushed`: one rollback entry for a pusher move (`pushMove`).
#[derive(Clone, Debug, PartialEq)]
struct Pushed {
    actor: u32,
    origin: Vec3,
    angles: Vec3,
    delta_yaw: f32,
}

/// Save image (`capture` / `restoreCheckpoint`): owned per-actor maps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhysicsCheckpoint {
    pub gravity: f32,
    pub solids: Vec<(u32, SharedSolid)>,
    pub motions: Vec<Q2Motion>,
    pub flags: Vec<(u32, SharedPhysicsFlags)>,
    pub collisions: Vec<(u32, ActorCollision)>,
    /// Spatial row actor ids (scene link list at capture time).
    pub spatial_actors: Vec<u32>,
}

/// Portable `SharedPhysics` vertical dispatch: owns bodies, world
/// gravity, and the per-actor family step. The TS scene binding stays
/// behind the seam; this kernel proves the family routing with the
/// movement crate.
pub struct SharedPhysics {
    bodies: HashMap<u32, PhysicsBody>,
    solids: HashMap<u32, SharedSolid>,
    flags: HashMap<u32, SharedPhysicsFlags>,
    collisions: HashMap<u32, ActorCollision>,
    motions: HashMap<u32, Q2Motion>,
    corpse: HashMap<u32, bool>,
    sources: HashMap<u32, Box<dyn SourceBodyPhysics>>,
    linked: HashMap<u32, ActorCollision>,
    world_gravity: f32,
    events: Vec<PhysicsEvent>,
    options: Option<SharedPhysicsOptions>,
    new_toss: Option<Box<dyn NewTossRunner>>,
    rerelease_fly: Option<Box<dyn RereleaseFlyRunner>>,
    q1_pusher: Option<Box<dyn Q1PusherRunner>>,
    push_saved: Vec<Pushed>,
    push_active: bool,
    candidate_revision: u64,
    candidate_cache: Vec<u32>,
    attached: HashSet<u32>,
}

impl SharedPhysics {
    pub fn new(gravity: f32) -> Self {
        Self {
            bodies: HashMap::new(),
            solids: HashMap::new(),
            flags: HashMap::new(),
            collisions: HashMap::new(),
            motions: HashMap::new(),
            corpse: HashMap::new(),
            sources: HashMap::new(),
            linked: HashMap::new(),
            world_gravity: gravity,
            events: Vec::new(),
            options: None,
            new_toss: None,
            rerelease_fly: None,
            q1_pusher: None,
            push_saved: Vec::new(),
            push_active: false,
            candidate_revision: 0,
            candidate_cache: Vec::new(),
            attached: HashSet::new(),
        }
    }

    pub fn with_default_gravity() -> Self {
        Self::new(800.0)
    }

    /// Inject the host (`SharedPhysicsOptions`); without it the
    /// dispatcher runs the open-air kernel (no scene, no sources).
    pub fn with_options(gravity: f32, options: SharedPhysicsOptions) -> Self {
        let mut physics = Self::new(gravity);
        physics.options = Some(options);
        physics
    }

    pub fn set_options(&mut self, options: SharedPhysicsOptions) {
        self.options = Some(options);
    }

    pub fn has_options(&self) -> bool {
        self.options.is_some()
    }

    pub fn set_new_toss(&mut self, runner: Box<dyn NewTossRunner>) {
        self.new_toss = Some(runner);
    }

    pub fn set_rerelease_fly(&mut self, runner: Box<dyn RereleaseFlyRunner>) {
        self.rerelease_fly = Some(runner);
    }

    pub fn set_q1_pusher(&mut self, runner: Box<dyn Q1PusherRunner>) {
        self.q1_pusher = Some(runner);
    }

    /// Q2 edition (`options.q2Edition`, classic by default).
    pub fn q2_edition(&self) -> Q2Edition {
        self.options
            .as_ref()
            .map(|options| options.q2_edition)
            .unwrap_or(Q2Edition::Classic)
    }

    /// World gravity option (`options.gravity ?? 800` with explicit
    /// constructor gravity winning when the option is absent).
    pub fn option_gravity(&self) -> f32 {
        self.options
            .as_ref()
            .and_then(|options| options.gravity)
            .unwrap_or(self.world_gravity)
    }

    /// Max velocity option (`options.maxVelocity ?? 2000`).
    pub fn option_max_velocity(&self) -> f32 {
        self.options
            .as_ref()
            .and_then(|options| options.max_velocity)
            .unwrap_or(2000.0)
    }

    /// `live(actor)`: host liveness; open-air kernel keeps all actors.
    pub fn is_live(&self, actor: u32) -> bool {
        self.options
            .as_ref()
            .map(|options| options.actors.is_live(actor))
            .unwrap_or(true)
    }

    /// `family(actor)`: the solid's family or `Q2` when untagged
    /// (the TS fallback is `"q2"`). Shared-read variant: resolves
    /// source-owned solids and local records. The optional
    /// `get_collision` getter needs `&mut`, so use
    /// [`Self::resolved_family`] for the full source -> getter ->
    /// local chain.
    pub fn family(&self, actor: u32) -> PhysicsFamily {
        if let Some(source) = self.sources.get(&actor) {
            if let Some(solid) = source.collision() {
                return solid.family;
            }
        }
        self.solids
            .get(&actor)
            .map(|solid| solid.family)
            .or_else(|| self.bodies.get(&actor).map(|body| body.family))
            .unwrap_or(PhysicsFamily::Q2)
    }

    /// `family(actor)` full chain (`solid(actor)?.family ?? "q2"`):
    /// source -> options getter -> local map, falling back to the
    /// open-air kernel body family before `Q2`.
    pub fn resolved_family(&mut self, actor: u32) -> PhysicsFamily {
        let body_family = self.bodies.get(&actor).map(|body| body.family);
        match self.solid_of(actor) {
            Some(solid) => solid.family,
            None => body_family.unwrap_or(PhysicsFamily::Q2),
        }
    }

    /// Shared-read solid resolution (source -> local). The options
    /// getter needs `&mut`; see [`Self::solid_of`].
    fn solid_of_shared(&self, actor: u32) -> Option<SharedSolid> {
        if let Some(source) = self.sources.get(&actor) {
            if let Some(solid) = source.collision() {
                return Some(solid);
            }
        }
        self.solids.get(&actor).cloned()
    }

    /// Shared-read motion resolution (source -> local). See
    /// [`Self::motion_of`] for the options getter leg.
    fn motion_of_shared(&self, actor: u32) -> Option<Q2Motion> {
        if let Some(source) = self.sources.get(&actor) {
            if let Some(motion) = source.motion() {
                return Some(motion);
            }
        }
        self.motions.get(&actor).copied()
    }

    pub fn gravity(&self) -> f32 {
        self.world_gravity
    }

    pub fn set_world_gravity(&mut self, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("World gravity must be finite".to_string());
        }
        self.world_gravity = value;
        Ok(())
    }

    /// `setSolid`: brush solidity requires an inline model.
    pub fn set_solid(&mut self, actor: u32, solid: SharedSolid) -> Result<(), String> {
        if solid.solid == SolidKind::Brush && solid.model.is_none() {
            return Err("Brush solidity requires an inline model".to_string());
        }
        self.solids.insert(actor, solid);
        self.relink_actor(actor);
        Ok(())
    }

    pub fn solid(&self, actor: u32) -> Option<&SharedSolid> {
        self.solids.get(&actor)
    }

    /// `q1Corpse` flag for a solid (TS `solid.q1Corpse`).
    pub fn set_q1_corpse(&mut self, actor: u32, corpse: bool) {
        self.corpse.insert(actor, corpse);
    }

    pub fn q1_corpse(&self, actor: u32) -> bool {
        self.corpse.get(&actor).copied().unwrap_or(false)
    }

    /// `setCollision`: exact collision drives the solid tag verbatim.
    pub fn set_collision(&mut self, actor: u32, collision: ActorCollision) {
        let solid = SharedSolid {
            solid: match collision.role {
                CollisionRole::Trigger => SolidKind::Trigger,
                CollisionRole::Solid => match collision.shape {
                    CollisionShape::Model(_) => SolidKind::Brush,
                    _ => SolidKind::Box,
                },
            },
            model: match collision.shape {
                CollisionShape::Model(model) => Some(model),
                _ => None,
            },
            family: collision.family,
            owner: collision.owner,
            monster: collision.monster,
            dead_monster: collision.dead_monster,
            item: false,
        };
        self.collisions.insert(actor, collision.clone());
        self.solids.insert(actor, solid);
        if collision.q1_corpse {
            self.corpse.insert(actor, true);
        } else {
            self.corpse.remove(&actor);
        }
        self.relink_actor(actor);
    }

    pub fn collision(&self, actor: u32) -> Option<&ActorCollision> {
        self.collisions.get(&actor)
    }

    /// `setMotion`: motion record plus body velocity sync, then the
    /// scene relink (`bodies.link` + `linked` in the TS).
    pub fn set_motion(&mut self, motion: Q2Motion) {
        if let Some(body) = self.bodies.get_mut(&motion.actor) {
            body.velocity = motion.velocity;
        }
        self.motions.insert(motion.actor, motion);
        self.relink_actor(motion.actor);
    }

    pub fn motion(&self, actor: u32) -> Option<&Q2Motion> {
        self.motions.get(&actor)
    }

    pub fn add_body(&mut self, actor: u32, body: PhysicsBody) {
        self.bodies.insert(actor, body);
    }

    pub fn body(&self, actor: u32) -> Option<&PhysicsBody> {
        self.bodies.get(&actor)
    }

    pub fn body_mut(&mut self, actor: u32) -> Option<&mut PhysicsBody> {
        self.bodies.get_mut(&actor)
    }

    /// `setFlags`: local merge plus source/options write-through.
    /// The TS partial spread flattens to a full record here; dead
    /// actors ignore the write (TS early return).
    pub fn set_flags(&mut self, actor: u32, flags: SharedPhysicsFlags) {
        if !self.is_live(actor) {
            return;
        }
        self.flags.insert(actor, flags);
        if let Some(source) = self.sources.get_mut(&actor) {
            source.write_flags(flags);
            return;
        }
        if let Some(options) = self.options.as_mut() {
            if let Some(write) = options.write_flags.as_mut() {
                write(actor, flags);
            }
        }
    }

    pub fn flags(&self, actor: u32) -> Option<SharedPhysicsFlags> {
        self.flags.get(&actor).copied()
    }

    /// `actorFlags`: local record, source/options record wins outright
    /// (TS `{...local, ...source}` over concrete fields).
    pub fn actor_flags(&mut self, actor: u32) -> SharedPhysicsFlags {
        let local = self.flags.get(&actor).copied().unwrap_or_default();
        if let Some(source) = self.sources.get(&actor) {
            if let Some(flags) = source.flags() {
                return flags;
            }
        }
        if let Some(options) = self.options.as_mut() {
            if let Some(get) = options.get_flags.as_mut() {
                if let Some(flags) = get(actor) {
                    return flags;
                }
            }
        }
        local
    }

    /// `solid(actor)`: source -> options getter -> local map.
    pub fn solid_of(&mut self, actor: u32) -> Option<SharedSolid> {
        if let Some(source) = self.sources.get(&actor) {
            if let Some(solid) = source.collision() {
                return Some(solid);
            }
        }
        if let Some(options) = self.options.as_mut() {
            if let Some(get) = options.get_collision.as_mut() {
                if let Some(solid) = get(actor) {
                    return Some(solid);
                }
            }
        }
        self.solids.get(&actor).cloned()
    }

    /// `motion(actor)`: source -> options getter -> local map.
    pub fn motion_of(&mut self, actor: u32) -> Option<Q2Motion> {
        if let Some(source) = self.sources.get(&actor) {
            if let Some(motion) = source.motion() {
                return Some(motion);
            }
        }
        if let Some(options) = self.options.as_mut() {
            if let Some(get) = options.get_motion.as_mut() {
                if let Some(motion) = get(actor) {
                    return Some(motion);
                }
            }
        }
        self.motions.get(&actor).copied()
    }

    /// `writeAngularVelocity`: source -> options write-through.
    pub fn write_angular_velocity(&mut self, actor: u32, value: Vec3) {
        if let Some(source) = self.sources.get_mut(&actor) {
            source.write_angular_velocity(value);
            return;
        }
        if let Some(options) = self.options.as_mut() {
            if let Some(write) = options.write_angular_velocity.as_mut() {
                write(actor, value);
            }
        }
    }

    /// `solidOf(actor)`: resolved solid for the public getter.
    pub fn solid_of_actor(&mut self, actor: u32) -> Option<SharedSolid> {
        self.solid_of(actor)
    }

    /// `motionOf(actor)`: resolved motion for the public getter.
    pub fn motion_of_actor(&mut self, actor: u32) -> Option<Q2Motion> {
        self.motion_of(actor)
    }

    pub fn is_brush(&mut self, actor: u32) -> bool {
        self.solid_of(actor)
            .map(|solid| solid.solid == SolidKind::Brush)
            .unwrap_or(false)
    }

    pub fn take_events(&mut self) -> Vec<PhysicsEvent> {
        std::mem::take(&mut self.events)
    }

    /// `drainEvents`: TS takes the ring and retires it.
    pub fn drain_events(&mut self) -> Vec<PhysicsEvent> {
        self.take_events()
    }

    /// `emit`: host event sink wins; otherwise the local ring.
    pub fn emit(&mut self, event: PhysicsEvent) {
        if let Some(options) = self.options.as_mut() {
            if let Some(emit) = options.event.as_mut() {
                emit(event);
                return;
            }
        }
        self.events.push(event);
    }

    /// `bindSource(actor, source)`: TS rejects a second binding.
    pub fn bind_source_physics(
        &mut self,
        actor: u32,
        source: Box<dyn SourceBodyPhysics>,
    ) -> Result<(), String> {
        if self.sources.contains_key(&actor) {
            return Err("Actor already has source physics".to_string());
        }
        self.sources.insert(actor, source);
        Ok(())
    }

    /// Returned unbind closure body (`bindSource` finally).
    pub fn unbind_source(&mut self, actor: u32) -> bool {
        self.sources.remove(&actor).is_some()
    }

    pub fn has_source(&self, actor: u32) -> bool {
        self.sources.contains_key(&actor)
    }

    /// `bodies.attachment(actor.id)`: host-owned attachment mark.
    /// The TS body table carries the attachment; this kernel keeps
    /// the per-actor mark (`step` gate below). Transport itself
    /// stays in `quake-world` (`LiveBodyTable::transport_attachments`).
    pub fn set_attachment(&mut self, actor: u32, attached: bool) {
        if attached {
            self.attached.insert(actor);
        } else {
            self.attached.remove(&actor);
        }
    }

    pub fn is_attached(&self, actor: u32) -> bool {
        self.attached.contains(&actor)
    }

    pub fn clear_attachments(&mut self) {
        self.attached.clear();
    }

    /// Q1 pusher `collisionEnabled(actor, enabled)`: enabling
    /// re-links the actor; disabling unlinks it from traces for the
    /// duration of `SV_PushEntity` (`scene.unlink` in the TS).
    pub fn set_collision_enabled(&mut self, actor: u32, enabled: bool) {
        if enabled {
            self.relink_actor(actor);
            return;
        }
        self.linked.remove(&actor);
        if let Some(options) = self.options.as_ref() {
            options.scene.unlink(actor);
        }
    }

    /// Release cleanup (`actors.onRelease`): drop every per-actor map
    /// entry and release the registry row.
    pub fn release_actor(&mut self, actor: u32) {
        if let Some(options) = self.options.as_mut() {
            if self.sources.contains_key(&actor) {
                options.actors.release_cleanup(actor);
            }
        }
        self.sources.remove(&actor);
        self.solids.remove(&actor);
        self.collisions.remove(&actor);
        self.motions.remove(&actor);
        self.flags.remove(&actor);
        self.corpse.remove(&actor);
        self.linked.remove(&actor);
        self.attached.remove(&actor);
    }

    /// `absoluteBounds`: local bounds + origin, rotating-brush sphere,
    /// Q1 item pad (TS `absoluteBounds`).
    pub fn absolute_bounds(&self, actor: u32) -> Option<Bounds> {
        let body = self.bodies.get(&actor)?;
        let solid = self.solids.get(&actor);
        let mut bounds = Bounds {
            min: v_add(body.origin, body.bounds.min),
            max: v_add(body.origin, body.bounds.max),
        };
        if solid.map(|s| s.solid) == Some(SolidKind::Brush) && v_moving(body.angles) {
            let extent = Vec3 {
                x: body.bounds.min.x.abs().max(body.bounds.max.x.abs()),
                y: body.bounds.min.y.abs().max(body.bounds.max.y.abs()),
                z: body.bounds.min.z.abs().max(body.bounds.max.z.abs()),
            };
            let radius = v_dot(extent, extent).sqrt();
            let offset = Vec3 {
                x: radius,
                y: radius,
                z: radius,
            };
            bounds = Bounds {
                min: v_sub(body.origin, offset),
                max: v_add(body.origin, offset),
            };
        }
        let pad = if solid.map(|s| s.family) == Some(PhysicsFamily::Q1)
            && solid.map(|s| s.item).unwrap_or(false)
        {
            Vec3 {
                x: 15.0,
                y: 15.0,
                z: 0.0,
            }
        } else {
            Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            }
        };
        Some(Bounds {
            min: v_sub(bounds.min, pad),
            max: v_add(bounds.max, pad),
        })
    }

    /// `linked`: resolve the scene collision for one actor.
    pub fn linked_collision(&mut self, actor: u32) -> Option<ActorCollision> {
        if let Some(exact) = self.collisions.get(&actor) {
            return Some(exact.clone());
        }
        let solid = self.solid_of(actor)?;
        if solid.solid == SolidKind::None {
            return None;
        }
        let world = self.world_actor();
        if world == Some(actor) {
            return None;
        }
        let shape = if solid.solid == SolidKind::Brush && solid.model.is_some() {
            CollisionShape::Model(solid.model.unwrap_or(0))
        } else {
            CollisionShape::Box
        };
        let contents = if solid.family == PhysicsFamily::Q1 {
            -2
        } else if solid.solid == SolidKind::Brush {
            1
        } else if solid.dead_monster {
            0x4000000
        } else {
            0x2000000
        };
        let motion = self.motion_of(actor);
        let owner = motion.and_then(|m| m.owner).or(solid.owner);
        Some(ActorCollision {
            family: solid.family,
            shape,
            contents,
            owner,
            q1_corpse: self.q1_corpse(actor),
            role: if solid.solid == SolidKind::Trigger {
                CollisionRole::Trigger
            } else {
                CollisionRole::Solid
            },
            monster: solid.monster,
            dead_monster: solid.dead_monster,
        })
    }

    /// Recompute and publish the linked collision (`linked` writer).
    pub fn relink_actor(&mut self, actor: u32) {
        let collision = self.linked_collision(actor);
        if let Some(options) = self.options.as_ref() {
            match collision.clone() {
                Some(collision) if self.bodies.contains_key(&actor) => {
                    let bounds = self.absolute_bounds(actor);
                    let _ = bounds;
                    options.scene.link(actor, &collision);
                }
                _ => options.scene.unlink(actor),
            }
        }
        match collision {
            Some(collision) => {
                self.linked.insert(actor, collision);
            }
            None => {
                self.linked.remove(&actor);
            }
        }
    }

    pub fn linked(&self, actor: u32) -> Option<&ActorCollision> {
        self.linked.get(&actor)
    }

    /// `worldActor()` option.
    pub fn world_actor(&mut self) -> Option<u32> {
        self.options
            .as_mut()
            .and_then(|options| (options.world_actor)())
    }

    /// `policy(family, mask, move)`: full trace policy.
    pub fn policy(&self, family: PhysicsFamily, mask: i32, move_mode: TraceMove) -> TracePolicy {
        match family {
            PhysicsFamily::Q1 => TracePolicy::Q1 { move_mode },
            PhysicsFamily::Q2 => TracePolicy::Q2 {
                contents_mask: mask,
                leaf: if self.q2_edition().is_rerelease() {
                    LeafContents::Merged
                } else {
                    LeafContents::Stored
                },
            },
            PhysicsFamily::Q3 => TracePolicy::Q3 {
                contents_mask: mask,
            },
        }
    }

    /// `trace(request, family)`: scene trace dispatch (open-air miss).
    pub fn trace(&self, request: &TraceRequest, family: PhysicsFamily) -> TraceResult {
        self.trace_excluding(request, family, &[])
    }

    /// `trace(request, family)` with excludes: non-empty excludes run
    /// the scene `traceExcluding` leg (`request.exclude` in the TS).
    pub fn trace_excluding(
        &self,
        request: &TraceRequest,
        family: PhysicsFamily,
        exclude: &[u32],
    ) -> TraceResult {
        let mut request = request.clone();
        request.policy = self.policy(family, request.mask, TraceMove::Normal);
        match self.options.as_ref() {
            Some(options) => {
                if exclude.is_empty() {
                    options.scene.trace(&request)
                } else {
                    options.scene.trace_excluding(&request, exclude)
                }
            }
            None => TraceResult::open_air(request.end),
        }
    }

    /// `bodyTrace`: hull sweep with motion clip mask and Q1 move rules.
    /// Clip mask, move kind and solid come from the resolved motion
    /// (`motion(actor)`: source -> local; the `FnMut` getter needs
    /// `&mut`, see [`Self::motion_of`]).
    pub fn body_trace(
        &self,
        actor: u32,
        start: Vec3,
        end: Vec3,
        exclude: &[u32],
        exact_mask: bool,
        bounds: Option<Bounds>,
    ) -> TraceResult {
        let body = match self.bodies.get(&actor) {
            Some(body) => body,
            None => return TraceResult::open_air(end),
        };
        let family = self.family(actor);
        let resolved_motion = self.motion_of_shared(actor);
        let motion = resolved_motion.as_ref();
        let solid = self.solid_of_shared(actor).map(|s| s.solid);
        let move_mode = if family == PhysicsFamily::Q1
            && motion.map(|m| m.kind) == Some(Q2MotionKind::FlyMissile)
        {
            TraceMove::Missile
        } else if family == PhysicsFamily::Q1
            && (solid == Some(SolidKind::None) || solid == Some(SolidKind::Trigger))
        {
            TraceMove::NoMonsters
        } else {
            TraceMove::Normal
        };
        let raw_mask = motion.map(|m| m.clip_mask).unwrap_or(0);
        // `motion?.clipMask || 3`: missing/zero mask falls back to 3.
        let mask = if exact_mask || raw_mask != 0 {
            raw_mask
        } else {
            3
        };
        let request = TraceRequest {
            start,
            end,
            bounds: Some(bounds.unwrap_or(body.bounds)),
            ignore: Some(actor),
            mask,
            policy: self.policy(family, mask, move_mode),
        };
        match self.options.as_ref() {
            Some(options) => {
                if exclude.is_empty() {
                    options.scene.trace(&request)
                } else {
                    options.scene.trace_excluding(&request, exclude)
                }
            }
            None => TraceResult::open_air(end),
        }
    }

    /// `hitActor(trace)`: actor hit or the world actor.
    pub fn hit_actor(&mut self, trace: &TraceResult) -> Option<u32> {
        match trace.hit {
            TraceHit::Actor(actor) => Some(actor),
            TraceHit::World => self.world_actor(),
            TraceHit::None => None,
        }
    }

    /// `touchTriggers`: trigger sweep over the linked bounds.
    pub fn touch_triggers(&mut self, actor: u32) {
        if !self.bodies.contains_key(&actor) || !self.is_live(actor) {
            return;
        }
        let bounds = match self.absolute_bounds(actor) {
            Some(bounds) => bounds,
            None => return,
        };
        let flags = self.actor_flags(actor);
        let family = self.resolved_family(actor);
        if flags.dead && (flags.player || self.solid_of(actor).map(|s| s.monster).unwrap_or(false))
        {
            return;
        }
        let candidates = match self.options.as_ref() {
            Some(options) => options.scene.query_triggers(&bounds),
            None => Vec::new(),
        };
        for trigger in candidates {
            if !self.is_live(actor) {
                return;
            }
            if trigger == actor {
                continue;
            }
            let is_trigger = self.solid_of(trigger).map(|s| s.solid) == Some(SolidKind::Trigger);
            let linked = self.absolute_bounds(trigger);
            if !is_trigger {
                continue;
            }
            if let (Some(a), Some(b)) = (linked, Some(bounds)) {
                if !bounds_intersect(a, b) {
                    continue;
                }
            }
            let _ = family;
            if let Some(options) = self.options.as_mut() {
                options.callbacks.touch(&TouchContact {
                    self_actor: trigger,
                    other: actor,
                    plane: None,
                    surface: None,
                    rerelease: false,
                    inverted: false,
                });
            }
        }
    }

    /// `impact`: touch callbacks for one trace contact.
    pub fn impact(&mut self, actor: u32, trace: &TraceResult) {
        let other = self.hit_actor(trace);
        let other = match other {
            Some(other) => other,
            None => return,
        };
        if !self.is_live(actor) {
            return;
        }
        let plane = trace.plane.or(Some(trace.source_plane));
        let surface = if trace.q2 {
            trace.surface.clone()
        } else {
            trace.q1_surface_flags.map(|flags| TraceSurface {
                name: String::new(),
                flags: flags & 0x86,
                value: 0,
            })
        };
        let family = self.resolved_family(actor);
        if family == PhysicsFamily::Q2 && self.q2_edition().is_rerelease() && trace.q2 {
            let self_solid = self.solid_of(actor).map(|s| s.solid) != Some(SolidKind::None);
            let always = self.actor_flags(actor).always_touch;
            if self_solid || always {
                if let Some(options) = self.options.as_mut() {
                    options.callbacks.touch(&TouchContact {
                        self_actor: actor,
                        other,
                        plane,
                        surface: surface.clone(),
                        rerelease: true,
                        inverted: false,
                    });
                }
            }
            let other_solid = self.solid_of(other).map(|s| s.solid) != Some(SolidKind::None);
            let other_always = self.actor_flags(other).always_touch;
            if self.is_live(other) && (other_solid || other_always) {
                if let Some(options) = self.options.as_mut() {
                    options.callbacks.touch(&TouchContact {
                        self_actor: other,
                        other: actor,
                        plane,
                        surface,
                        rerelease: true,
                        inverted: true,
                    });
                }
            }
            return;
        }
        if self.solid_of(actor).map(|s| s.solid) != Some(SolidKind::None) {
            if let Some(options) = self.options.as_mut() {
                options.callbacks.touch(&TouchContact {
                    self_actor: actor,
                    other,
                    plane,
                    surface,
                    rerelease: false,
                    inverted: false,
                });
            }
        }
        if self.is_live(actor)
            && self.is_live(other)
            && self.solid_of(other).map(|s| s.solid) != Some(SolidKind::None)
        {
            if let Some(options) = self.options.as_mut() {
                options.callbacks.touch(&TouchContact {
                    self_actor: other,
                    other: actor,
                    plane: None,
                    surface: None,
                    rerelease: false,
                    inverted: false,
                });
            }
        }
    }

    /// `testPosition`: start-solid probe, `None` when clear.
    pub fn test_position(&self, actor: u32) -> Option<TraceResult> {
        let body = self.bodies.get(&actor)?;
        let trace = self.body_trace(actor, body.origin, body.origin, &[], false, None);
        if trace.start_solid {
            Some(trace)
        } else {
            None
        }
    }

    /// `pushEntity`: single displacement with family-ordered
    /// trigger/impact and the Q2 removed-obstacle retry.
    pub fn push_entity(
        &mut self,
        actor: u32,
        displacement: Vec3,
        exclude: &[u32],
        callbacks: bool,
    ) -> TraceResult {
        let initial = match self.bodies.get(&actor) {
            Some(body) => body.clone(),
            None => return TraceResult::open_air(displacement),
        };
        let start_origin = initial.origin;
        let end = v_add(initial.origin, displacement);
        let q1 = self.resolved_family(actor) == PhysicsFamily::Q1;
        loop {
            let trace = self.body_trace(actor, start_origin, end, exclude, false, None);
            let current = match self.bodies.get(&actor) {
                Some(current) => current.clone(),
                None => return trace,
            };
            let mut moved = current;
            moved.origin = trace.end;
            self.bodies.insert(actor, moved);
            self.relink_actor(actor);
            if q1 && callbacks && self.is_live(actor) {
                self.touch_triggers(actor);
            }
            if trace.fraction != 1.0 || (q1 && trace.start_solid) {
                let hit = self.hit_actor(&trace);
                if callbacks && self.is_live(actor) {
                    self.impact(actor, &trace);
                }
                if !q1 && hit.map(|h| !self.is_live(h)).unwrap_or(false) && self.is_live(actor) {
                    if let Some(body) = self.bodies.get_mut(&actor) {
                        body.origin = start_origin;
                    }
                    self.relink_actor(actor);
                    continue;
                }
            }
            if !q1 && callbacks && self.is_live(actor) {
                self.touch_triggers(actor);
            }
            return trace;
        }
    }

    /// Candidate list with registry-revision caching (`candidates`).
    pub fn candidates(&mut self) -> Vec<u32> {
        let revision = self
            .options
            .as_ref()
            .map(|options| options.actors.revision())
            .unwrap_or(0);
        if self.candidate_revision == revision && !self.candidate_cache.is_empty() {
            return self.candidate_cache.clone();
        }
        let mut actors = match self.options.as_ref() {
            Some(options) => options.actors.observations(),
            None => self.bodies.keys().copied().collect(),
        };
        let order = self
            .options
            .as_ref()
            .map(|options| options.source_order)
            .unwrap_or(default_source_order);
        actors.sort_by(|a, b| order(*a, *b));
        actors.retain(|actor| self.bodies.contains_key(actor));
        self.candidate_revision = revision;
        self.candidate_cache = actors.clone();
        actors
    }

    /// `pushMove`: Q1 delegation plus the non-Q1 rotation sweep.
    pub fn push_move(
        &mut self,
        actor: u32,
        displacement: Vec3,
        angular_displacement: Vec3,
    ) -> Option<u32> {
        let original = self.bodies.get(&actor).cloned()?;
        if self.resolved_family(actor) == PhysicsFamily::Q1 {
            if let Some(runner) = self.q1_pusher.as_mut() {
                return runner.push_move(actor, displacement, angular_displacement);
            }
            return self.push_q1(actor, displacement, angular_displacement);
        }
        let snap = |v: f32| (v * 8.0 + if v > 0.0 { 0.5 } else { -0.5 }).trunc() * 0.125;
        let move_delta = Vec3 {
            x: snap(displacement.x),
            y: snap(displacement.y),
            z: snap(displacement.z),
        };
        if !v_moving(move_delta) && !v_moving(angular_displacement) {
            return None;
        }
        if !self.push_active {
            self.push_saved.clear();
        }
        let delta_yaw = self.actor_flags(actor).delta_yaw;
        self.push_saved.push(Pushed {
            actor,
            origin: original.origin,
            angles: original.angles,
            delta_yaw,
        });
        let mut moved = original.clone();
        moved.origin = v_add(original.origin, move_delta);
        moved.angles = v_add(original.angles, angular_displacement);
        self.bodies.insert(actor, moved);
        self.relink_actor(actor);
        let bounds = self.absolute_bounds(actor)?;
        let candidates = self.candidates();
        for candidate in candidates {
            if candidate == actor || !self.is_live(actor) {
                continue;
            }
            let body = match self.bodies.get(&candidate) {
                Some(body) => body.clone(),
                None => continue,
            };
            let kind = self.motions.get(&candidate).map(|m| m.kind);
            if matches!(
                kind,
                Some(Q2MotionKind::Push)
                    | Some(Q2MotionKind::Stop)
                    | Some(Q2MotionKind::Stationary)
                    | None
            ) {
                continue;
            }
            let rider = body.ground == Some(actor);
            if !rider {
                let linked_bounds = self.absolute_bounds(candidate);
                let overlaps = linked_bounds
                    .map(|b| bounds_intersect(b, bounds))
                    .unwrap_or(false);
                if !overlaps || self.test_position(candidate).is_none() {
                    continue;
                }
            }
            let mut blocked =
                self.motions.get(&actor).map(|m| m.kind) == Some(Q2MotionKind::Stop) && !rider;
            if !blocked {
                let candidate_yaw = self.actor_flags(candidate).delta_yaw;
                self.push_saved.push(Pushed {
                    actor: candidate,
                    origin: body.origin,
                    angles: body.angles,
                    delta_yaw: candidate_yaw,
                });
                let pusher_origin = self.bodies.get(&actor).map(|b| b.origin)?;
                let translated = v_add(body.origin, move_delta);
                let offset = v_sub(translated, pusher_origin);
                // Rotation via the TS `angleVectors` table: rotate the
                // offset by the negated angular displacement. The
                // donor-binary64 profile uses `donorAngleVectors`.
                let flipped = v_scale(angular_displacement, -1.0);
                let donor = self
                    .options
                    .as_ref()
                    .map(|options| {
                        matches!(
                            options.numeric.arithmetic,
                            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. }
                        )
                    })
                    .unwrap_or(false);
                let axes = if donor {
                    quake_core::math::angle_vectors_rule(
                        flipped,
                        quake_core::math::AngleMathRule::Donor,
                    )
                } else {
                    quake_core::math::angle_vectors(flipped)
                };
                let rotated = Vec3 {
                    x: v_dot(offset, axes.forward),
                    y: -v_dot(offset, axes.right),
                    z: v_dot(offset, axes.up),
                };
                let delta = v_add(move_delta, v_sub(rotated, offset));
                let mut rider_body = body.clone();
                rider_body.origin = v_add(body.origin, delta);
                if !rider {
                    rider_body.ground = None;
                }
                self.bodies.insert(candidate, rider_body);
                if self.actor_flags(candidate).player {
                    let yaw = angular_displacement.y;
                    let mut flags = self.actor_flags(candidate);
                    flags.delta_yaw += yaw;
                    self.set_flags(candidate, flags);
                }
                if !self.is_live(actor) {
                    return None;
                }
                if !self.is_live(candidate) {
                    continue;
                }
                blocked = self.test_position(candidate).is_some();
                if !blocked {
                    self.relink_actor(candidate);
                    continue;
                }
                if let Some(state) = self.bodies.get(&candidate).cloned() {
                    let back_origin = v_sub(state.origin, move_delta);
                    let mut back = state;
                    back.origin = back_origin;
                    self.bodies.insert(candidate, back);
                }
                if self.test_position(candidate).is_none() {
                    self.push_saved.pop();
                    continue;
                }
            }
            if blocked {
                let saved = std::mem::take(&mut self.push_saved);
                for entry in saved.iter().rev() {
                    self.restore_entry(entry, true);
                }
                if self.is_live(actor) {
                    if let Some(options) = self.options.as_mut() {
                        (options.on_blocked)(actor, candidate);
                    }
                }
                return Some(candidate);
            }
        }
        if !self.push_active {
            let saved = self.push_saved.clone();
            for entry in saved.iter().rev() {
                if self.is_live(entry.actor) {
                    self.touch_triggers(entry.actor);
                }
            }
        }
        None
    }

    /// `pushTeam`: whole team commits before triggers/thinks.
    pub fn push_team(&mut self, actors: &[u32], elapsed: f32) -> Result<Option<u32>, String> {
        if self.push_active {
            return Err(
                "Nested pusher team movement is not permitted by the source frame".to_string(),
            );
        }
        self.push_saved.clear();
        self.push_active = true;
        let mut blocked = None;
        for actor in actors {
            if !self.is_live(*actor) {
                continue;
            }
            let body = match self.bodies.get(actor) {
                Some(body) => body.clone(),
                None => continue,
            };
            let motion = match self.motions.get(actor) {
                Some(motion) => *motion,
                None => continue,
            };
            let hit = self.push_move(
                *actor,
                v_scale(body.velocity, elapsed),
                v_scale(motion.angular_velocity, elapsed),
            );
            if hit.is_some() {
                blocked = hit;
                break;
            }
        }
        self.push_active = false;
        if blocked.is_none() {
            let saved = self.push_saved.clone();
            for entry in saved.iter().rev() {
                if self.is_live(entry.actor) {
                    self.touch_triggers(entry.actor);
                }
            }
        }
        Ok(blocked)
    }

    /// `readQ1Pusher`: full-chain projection (`actorFlags`,
    /// `solid(actor)`, `motion(actor)` incl. options getters).
    /// `None` when the actor has no body/linked bounds.
    pub fn read_q1_pusher(&mut self, actor: u32) -> Option<Q1PusherEntity> {
        let body = self.bodies.get(&actor)?.clone();
        let bounds = self.absolute_bounds(actor)?;
        let ground = body
            .ground
            .map(Q1GroundTag::Actor)
            .unwrap_or(Q1GroundTag::None);
        let flags = self.actor_flags(actor);
        let had_flags = self.flags.contains_key(&actor)
            || self
                .sources
                .get(&actor)
                .and_then(|source| source.flags())
                .is_some();
        let solid = self.solid_of(actor);
        let motion = self.motion_of(actor);
        Some(q1_view(
            actor,
            &body,
            bounds,
            ground,
            &flags,
            had_flags,
            solid.as_ref(),
            motion.as_ref(),
        ))
    }

    /// `readQ1Pusher` shared-read chain (source -> local): the
    /// `FnMut` getter legs cannot run on `&self`; hosts that need
    /// them wire [`Q1PusherRunner`] instead of the default.
    pub fn read_q1_pusher_shared(&self, actor: u32) -> Option<Q1PusherEntity> {
        let body = self.bodies.get(&actor)?.clone();
        let bounds = self.absolute_bounds(actor)?;
        let ground = body
            .ground
            .map(Q1GroundTag::Actor)
            .unwrap_or(Q1GroundTag::None);
        let source_flags = self.sources.get(&actor).and_then(|source| source.flags());
        let local_flags = self.flags.get(&actor).copied();
        let had_flags = local_flags.is_some() || source_flags.is_some();
        let flags = source_flags.or(local_flags).unwrap_or_default();
        let solid = self.solid_of_shared(actor);
        let motion = self.motion_of_shared(actor);
        Some(q1_view(
            actor,
            &body,
            bounds,
            ground,
            &flags,
            had_flags,
            solid.as_ref(),
            motion.as_ref(),
        ))
    }

    /// `writeQ1Pusher`: publish origin/angles/bounds/ground without
    /// relinking (the caller links).
    pub fn write_q1_pusher(&mut self, entity: &Q1PusherEntity) {
        let body = match self.bodies.get(&entity.actor) {
            Some(body) => body.clone(),
            None => return,
        };
        let world = self.world_actor();
        let ground = if entity.flags & 512 == 0 {
            None
        } else {
            match entity.ground {
                Q1GroundTag::Actor(ground) => Some(ground),
                Q1GroundTag::World => world,
                Q1GroundTag::None => None,
            }
        };
        let mut next = body;
        next.origin = entity.origin;
        next.angles = entity.angles;
        next.bounds = entity.bounds;
        next.ground = ground;
        self.bodies.insert(entity.actor, next);
    }

    /// `pushQ1`: the default Q1 pusher drives the sibling kernel
    /// (`quake-movement::q1_pusher::push_q1_pusher`, elapsed 0)
    /// through a [`Q1PusherAdapter`]. Returns the blocking obstacle.
    pub fn push_q1(
        &mut self,
        actor: u32,
        displacement: Vec3,
        angular_displacement: Vec3,
    ) -> Option<u32> {
        let mut adapter = Q1PusherAdapter {
            physics: self,
            blocked: None,
        };
        let result = quake_movement::q1_pusher::push_q1_pusher(
            &mut adapter,
            &quake_movement::q1_pusher::PushInput {
                actor: actor.to_string(),
                displacement,
                angular_displacement,
                elapsed_seconds: 0.0,
            },
        );
        let _ = result;
        adapter.blocked
    }

    fn restore_entry(&mut self, entry: &Pushed, angles: bool) {
        let current = match self.bodies.get(&entry.actor) {
            Some(body) => body.clone(),
            None => return,
        };
        let mut body = current;
        body.origin = entry.origin;
        if angles {
            body.angles = entry.angles;
        }
        self.bodies.insert(entry.actor, body);
        if angles && self.actor_flags(entry.actor).player {
            let mut flags = self.actor_flags(entry.actor);
            flags.delta_yaw = entry.delta_yaw;
            self.set_flags(entry.actor, flags);
        }
        self.relink_actor(entry.actor);
    }

    /// `checkBottom` object form: floor at the gravity-facing side.
    pub fn check_bottom_body(&mut self, actor: u32) -> bool {
        let body = match self.bodies.get(&actor) {
            Some(body) => body.clone(),
            None => return false,
        };
        let min = v_add(body.origin, body.bounds.min);
        let max = v_add(body.origin, body.bounds.max);
        let direction = self
            .motions
            .get(&actor)
            .map(|m| m.gravity_vector)
            .unwrap_or(Vec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            });
        check_bottom_on(&*self, actor, min, max, direction)
    }

    /// `walkMove`: yaw walk with fly/swim and step-down branches.
    pub fn walk_move(&mut self, actor: u32, yaw: f32, distance: f32) -> bool {
        let body = match self.bodies.get(&actor) {
            Some(body) => body.clone(),
            None => return false,
        };
        let radians = yaw * std::f32::consts::PI * 2.0 / 360.0;
        let wish_move = Vec3 {
            x: radians.cos() * distance,
            y: radians.sin() * distance,
            z: 0.0,
        };
        let flags = self.actor_flags(actor);
        let family = self.resolved_family(actor);
        if flags.fly || flags.swim {
            let enemy = flags.enemy;
            let attempts = if enemy.is_some() { 2 } else { 1 };
            for attempt in 0..attempts {
                let mut end = v_add(body.origin, wish_move);
                if attempt == 0 {
                    if let Some(enemy) = enemy {
                        if let Some(foe) = self.bodies.get(&enemy) {
                            let dz = body.origin.z - foe.origin.z;
                            if dz > 40.0 {
                                end.z -= 8.0;
                            } else if dz < 30.0 {
                                end.z += 8.0;
                            }
                        }
                    }
                }
                let trace = self.body_trace(actor, body.origin, end, &[], false, None);
                if trace.fraction != 1.0 {
                    continue;
                }
                let contents = self.point_contents(actor, trace.end, family);
                let water = if family == PhysicsFamily::Q1 {
                    (-5..=-3).contains(&contents)
                } else {
                    (contents & 56) != 0
                };
                if flags.swim && !water {
                    return false;
                }
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.origin = trace.end;
                }
                self.relink_actor(actor);
                self.touch_triggers(actor);
                return self.is_live(actor);
            }
            return false;
        }
        let desired = v_add(body.origin, wish_move);
        let raised = v_add(
            desired,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 18.0,
            },
        );
        let down = v_add(
            desired,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: -18.0,
            },
        );
        let mut trace = self.body_trace(actor, raised, down, &[], false, None);
        if trace.all_solid {
            return false;
        }
        if trace.start_solid {
            trace = self.body_trace(actor, desired, down, &[], false, None);
            if trace.all_solid || trace.start_solid {
                return false;
            }
        }
        if trace.fraction == 1.0 {
            if !flags.partial_ground {
                return false;
            }
            if let Some(body) = self.bodies.get_mut(&actor) {
                body.origin = desired;
                body.ground = None;
            }
            self.relink_actor(actor);
            self.touch_triggers(actor);
            return self.is_live(actor);
        }
        if !self.bottom_ok(actor, trace.end, body.bounds) {
            if !flags.partial_ground {
                return false;
            }
            if let Some(body) = self.bodies.get_mut(&actor) {
                body.origin = trace.end;
            }
            self.relink_actor(actor);
            self.touch_triggers(actor);
            return self.is_live(actor);
        }
        let ground = self.hit_actor(&trace);
        if let Some(body) = self.bodies.get_mut(&actor) {
            body.origin = trace.end;
            body.ground = ground;
        }
        let mut cleared = self.actor_flags(actor);
        cleared.partial_ground = false;
        self.set_flags(actor, cleared);
        self.relink_actor(actor);
        self.touch_triggers(actor);
        self.is_live(actor)
    }

    fn bottom_ok(&mut self, actor: u32, origin: Vec3, bounds: Bounds) -> bool {
        let min = v_add(origin, bounds.min);
        let max = v_add(origin, bounds.max);
        let direction = self
            .motions
            .get(&actor)
            .map(|m| m.gravity_vector)
            .unwrap_or(Vec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            });
        check_bottom_on(self, actor, min, max, direction)
    }

    fn point_contents(&self, _actor: u32, point: Vec3, family: PhysicsFamily) -> i32 {
        match self.options.as_ref() {
            // The scene adapter returns the edition-appropriate value
            // (rerelease merged, classic stored); open air is dry.
            Some(options) => options.scene.point_contents(point, family),
            None => -1,
        }
    }

    /// `flyMove`: rerelease seam, otherwise the swept body solver.
    pub fn fly_move(&mut self, actor: u32, elapsed: f32, new_toss: bool) {
        if self.resolved_family(actor) == PhysicsFamily::Q2 && self.q2_edition().is_rerelease() {
            if let Some(runner) = self.rerelease_fly.as_mut() {
                runner.fly_move(actor, elapsed, new_toss);
                return;
            }
            // No runner wired: the classic sweep below runs instead.
        }
        if !self.bodies.contains_key(&actor) {
            return;
        }
        if let Some(body) = self.bodies.get_mut(&actor) {
            body.ground = None;
        }
        let mut origin = self
            .bodies
            .get(&actor)
            .map(|b| b.origin)
            .unwrap_or(ZERO_VEC3);
        let mut velocity = self
            .bodies
            .get(&actor)
            .map(|b| b.velocity)
            .unwrap_or(ZERO_VEC3);
        let family = self.resolved_family(actor);
        let policy = quake_movement::sweep_body::CollisionPolicy::q2();
        let mut last: Option<TraceResult> = None;
        {
            let mut trace = |start: Vec3, end: Vec3| {
                let hit = self.body_trace(actor, start, end, &[], new_toss, None);
                let normal = hit
                    .plane
                    .map(|p| p.normal)
                    .unwrap_or(hit.source_plane.normal);
                last = Some(hit.clone());
                quake_movement::sweep_body::BodyTrace {
                    fraction: hit.fraction,
                    end: hit.end,
                    normal,
                    all_solid: hit.all_solid,
                    start_solid: hit.start_solid,
                }
            };
            quake_movement::sweep_body::sweep_body(
                &mut origin,
                &mut velocity,
                elapsed,
                &policy,
                false,
                &mut trace,
            );
        }
        if let Some(body) = self.bodies.get_mut(&actor) {
            body.origin = origin;
            body.velocity = velocity;
        }
        self.relink_actor(actor);
        let down = self
            .motions
            .get(&actor)
            .map(|m| m.gravity_vector)
            .unwrap_or(Vec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            });
        if let Some(trace) = last {
            let normal = trace
                .plane
                .map(|p| p.normal)
                .unwrap_or(trace.source_plane.normal);
            let descending = if new_toss {
                normal.z > 0.7
            } else {
                v_dot(normal, down) < -0.7
            };
            if descending {
                if let Some(hit) = self.hit_actor(&trace) {
                    let target_ok = trace.hit == TraceHit::World
                        || self.solid_of(hit).map(|s| s.solid) == Some(SolidKind::Brush);
                    if target_ok {
                        if let Some(body) = self.bodies.get_mut(&actor) {
                            body.ground = Some(hit);
                        }
                    }
                }
            }
            self.impact(actor, &trace);
            let _ = family;
        }
    }

    /// `waterTransition`: scene contents drive the wet/dry level.
    pub fn water_transition(&mut self, actor: u32, previous_origin: Vec3) {
        let body = match self.bodies.get(&actor) {
            Some(body) => body.clone(),
            None => return,
        };
        let family = self.resolved_family(actor);
        let before = self.actor_flags(actor);
        let value = self.point_contents(actor, body.origin, family);
        let wet = if family == PhysicsFamily::Q1 {
            q1_water_band(value)
        } else {
            q2_water_band(value)
        };
        let was_wet = before.water_level != 0;
        let mut flags = self.actor_flags(actor);
        flags.water_level = if wet { 1 } else { 0 };
        flags.water_type = value;
        self.set_flags(actor, flags);
        if wet != was_wet {
            self.emit(PhysicsEvent {
                actor,
                kind: if wet {
                    PhysicsEventKind::WaterEnter
                } else {
                    PhysicsEventKind::WaterLeave
                },
                origin: if wet { previous_origin } else { body.origin },
            });
        }
    }

    fn event_since(&self, before: usize) -> Option<PhysicsEventKind> {
        self.events
            .get(before..)
            .and_then(|tail| tail.last())
            .map(|event| event.kind)
    }

    /// `step(actor, elapsed)`: event-kind projection of [`Self::step_full`].
    pub fn step(&mut self, actor: u32, elapsed: f32) -> Result<Option<PhysicsEventKind>, String> {
        self.step_full(actor, elapsed).map(|(_, event)| event)
    }

    /// `step(actor, elapsed)`: full family dispatch. Actors without a
    /// motion record run the open-air kernel ([`Self::step_kernel`]).
    pub fn step_full(
        &mut self,
        actor: u32,
        elapsed: f32,
    ) -> Result<(StepOutcome, Option<PhysicsEventKind>), String> {
        if elapsed <= 0.0 || !elapsed.is_finite() {
            return Err("Physics step elapsed must be positive and finite".to_string());
        }
        if !self.bodies.contains_key(&actor) {
            return Err(format!("Actor {actor} has no physics body"));
        }
        let before = self.events.len();
        let state = self.bodies.get(&actor).cloned().expect("checked above");
        let motion = match self.motion_of(actor) {
            Some(motion) => motion,
            None => {
                let event = self.step_kernel(actor, elapsed)?;
                return Ok((StepOutcome::Idle, event));
            }
        };
        if motion.kind == Q2MotionKind::Stationary {
            return Ok((StepOutcome::Idle, self.event_since(before)));
        }
        if self.is_attached(actor) {
            if matches!(motion.kind, Q2MotionKind::Fly | Q2MotionKind::FlyMissile) {
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.angles = v_add(body.angles, v_scale(motion.angular_velocity, elapsed));
                }
            }
            self.push_entity(actor, ZERO_VEC3, &[], true);
            if self.is_live(actor) {
                self.water_transition(actor, state.origin);
            }
            return Ok((StepOutcome::Idle, self.event_since(before)));
        }
        if matches!(motion.kind, Q2MotionKind::Push | Q2MotionKind::Stop) {
            self.push_move(
                actor,
                v_scale(state.velocity, elapsed),
                v_scale(motion.angular_velocity, elapsed),
            );
            return Ok((StepOutcome::Idle, self.event_since(before)));
        }
        let family = self.resolved_family(actor);
        if motion.kind == Q2MotionKind::NewToss {
            if let Some(runner) = self.new_toss.as_mut() {
                let outcome = runner.step(actor, elapsed);
                return Ok((outcome, self.event_since(before)));
            }
            // No runner wired: classic toss fallback below.
        }
        let flags = self.actor_flags(actor);
        let mut state = state;
        if let Some(ground) = state.ground {
            if !self.is_live(ground) {
                // WinQuake keeps FL_ONGROUND on a freed support for Q1;
                // the kernel rebinds Q1 to world, others to air.
                let world = if family == PhysicsFamily::Q1 {
                    self.world_actor()
                } else {
                    None
                };
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.ground = world;
                }
                state = self.bodies.get(&actor).cloned().expect("checked above");
            } else if family != PhysicsFamily::Q1
                && v_dot(state.velocity, motion.gravity_vector) < 0.0
            {
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.ground = None;
                }
                state = self.bodies.get(&actor).cloned().expect("checked above");
            }
        }
        let maximum = self.option_max_velocity();
        let clamp = |v: f32| -> f32 {
            if v.is_finite() {
                v.max(-maximum).min(maximum)
            } else {
                0.0
            }
        };
        let mut velocity = Vec3 {
            x: clamp(state.velocity.x),
            y: clamp(state.velocity.y),
            z: clamp(state.velocity.z),
        };
        if motion.kind == Q2MotionKind::Step {
            if family == PhysicsFamily::Q1 {
                if state.ground.is_some() || flags.fly || flags.swim {
                    return Ok((StepOutcome::Idle, self.event_since(before)));
                }
                let hit_sound = state.velocity.z < -self.world_gravity * 0.1;
                velocity = v_add(
                    state.velocity,
                    v_scale(
                        motion.gravity_vector,
                        motion.gravity * self.world_gravity * elapsed,
                    ),
                );
                velocity = Vec3 {
                    x: clamp(velocity.x),
                    y: clamp(velocity.y),
                    z: clamp(velocity.z),
                };
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.velocity = velocity;
                }
                self.fly_move(actor, elapsed, false);
                if self.is_live(actor) {
                    self.relink_actor(actor);
                    self.touch_triggers(actor);
                }
                let landed = self.bodies.get(&actor).cloned();
                if hit_sound && landed.as_ref().and_then(|body| body.ground).is_some() {
                    self.emit(PhysicsEvent {
                        actor,
                        kind: PhysicsEventKind::Land,
                        origin: landed.map(|body| body.origin).unwrap_or(ZERO_VEC3),
                    });
                }
                return Ok((StepOutcome::Idle, self.event_since(before)));
            }
            let mut state = state;
            if state.ground.is_none() && v_dot(velocity, motion.gravity_vector) >= -100.0 {
                let floor = self.body_trace(
                    actor,
                    state.origin,
                    v_add(state.origin, v_scale(motion.gravity_vector, 0.25)),
                    &[],
                    false,
                    None,
                );
                if floor.fraction < 1.0
                    && !floor.start_solid
                    && v_dot(floor.source_plane.normal, motion.gravity_vector) <= -0.7
                {
                    velocity = Vec3 {
                        x: velocity.x,
                        y: velocity.y,
                        z: 0.0,
                    };
                    let ground = self.hit_actor(&floor);
                    if let Some(body) = self.bodies.get_mut(&actor) {
                        body.ground = ground;
                        body.origin = floor.end;
                        body.velocity = Vec3 {
                            x: state.velocity.x,
                            y: state.velocity.y,
                            z: 0.0,
                        };
                    }
                    state = self.bodies.get(&actor).cloned().expect("checked above");
                }
            }
            let was_grounded = state.ground.is_some();
            let falling_fast =
                v_dot(state.velocity, motion.gravity_vector) > self.world_gravity * 0.1;
            if let Some(body) = self.bodies.get_mut(&actor) {
                body.angles = v_add(body.angles, v_scale(motion.angular_velocity, elapsed));
            }
            if v_moving(motion.angular_velocity) {
                let adjustment = elapsed * 600.0;
                let friction = |value: f32| -> f32 {
                    if value > 0.0 {
                        (value - adjustment).max(0.0)
                    } else {
                        (value + adjustment).min(0.0)
                    }
                };
                let angular = Vec3 {
                    x: friction(motion.angular_velocity.x),
                    y: friction(motion.angular_velocity.y),
                    z: friction(motion.angular_velocity.z),
                };
                self.set_motion(Q2Motion {
                    angular_velocity: angular,
                    ..motion
                });
                self.write_angular_velocity(actor, angular);
            }
            if state.ground.is_none()
                && !flags.fly
                && !(flags.swim && flags.water_level > 2)
                && flags.water_level == 0
            {
                velocity = v_add(
                    velocity,
                    v_scale(
                        motion.gravity_vector,
                        motion.gravity * self.world_gravity * elapsed,
                    ),
                );
            }
            if flags.fly && velocity.z != 0.0 {
                let speed = velocity.z.abs();
                let factor = (speed - elapsed * speed.max(100.0) * 2.0).max(0.0) / speed;
                velocity = Vec3 {
                    x: velocity.x,
                    y: velocity.y,
                    z: velocity.z * factor,
                };
            }
            if flags.swim && velocity.z != 0.0 {
                let speed = velocity.z.abs();
                let factor = (speed - elapsed * speed.max(100.0) * flags.water_level as f32)
                    .max(0.0)
                    / speed;
                velocity = Vec3 {
                    x: velocity.x,
                    y: velocity.y,
                    z: velocity.z * factor,
                };
            }
            if v_moving(velocity) {
                if state.ground.is_some() || flags.fly || flags.swim {
                    let speed = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
                    if speed > 0.0 && (!flags.dead || self.check_bottom_body(actor)) {
                        let fraction = (speed - elapsed * speed.max(100.0) * 6.0).max(0.0) / speed;
                        velocity = Vec3 {
                            x: velocity.x * fraction,
                            y: velocity.y * fraction,
                            z: velocity.z,
                        };
                    }
                }
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.velocity = velocity;
                }
                self.fly_move(actor, elapsed, false);
                if self.is_live(actor) {
                    self.relink_actor(actor);
                    self.touch_triggers(actor);
                }
                let landed = self.bodies.get(&actor).cloned();
                if !was_grounded
                    && falling_fast
                    && landed.as_ref().and_then(|body| body.ground).is_some()
                {
                    self.emit(PhysicsEvent {
                        actor,
                        kind: PhysicsEventKind::Land,
                        origin: landed.map(|body| body.origin).unwrap_or(ZERO_VEC3),
                    });
                }
            } else if let Some(body) = self.bodies.get_mut(&actor) {
                body.velocity = velocity;
            }
            return Ok((StepOutcome::Idle, self.event_since(before)));
        }
        if state.ground.is_some() {
            return Ok((StepOutcome::Idle, self.event_since(before)));
        }
        if !matches!(
            motion.kind,
            Q2MotionKind::Fly | Q2MotionKind::FlyMissile | Q2MotionKind::WallBounce
        ) {
            velocity = v_add(
                velocity,
                v_scale(
                    motion.gravity_vector,
                    motion.gravity * self.world_gravity * elapsed,
                ),
            );
        }
        let previous_origin = state.origin;
        if let Some(body) = self.bodies.get_mut(&actor) {
            body.velocity = velocity;
            body.angles = v_add(body.angles, v_scale(motion.angular_velocity, elapsed));
        }
        let mut trace = self.push_entity(actor, v_scale(velocity, elapsed), &[], true);
        if family != PhysicsFamily::Q1 {
            self.water_transition(actor, previous_origin);
        }
        let mut state = match self.bodies.get(&actor).cloned() {
            Some(state) => state,
            None => return Ok((StepOutcome::Idle, self.event_since(before))),
        };
        if trace.fraction == 1.0 {
            return Ok((StepOutcome::Idle, self.event_since(before)));
        }
        for bump in 0.. {
            let current_motion = self.motion_of(actor).unwrap_or(motion);
            let normal = trace
                .plane
                .map(|p| p.normal)
                .unwrap_or(trace.source_plane.normal);
            let overbounce = match current_motion.kind {
                Q2MotionKind::WallBounce => 2.0,
                Q2MotionKind::Bounce => 1.5,
                _ => 1.0,
            };
            velocity = clip_velocity(state.velocity, normal, overbounce);
            if current_motion.kind != Q2MotionKind::WallBounce
                && v_dot(normal, current_motion.gravity_vector) < -0.7
                && (v_dot(velocity, current_motion.gravity_vector) > -60.0
                    || current_motion.kind != Q2MotionKind::Bounce)
            {
                let ground = self.hit_actor(&trace);
                if let Some(body) = self.bodies.get_mut(&actor) {
                    body.velocity = ZERO_VEC3;
                    body.ground = ground;
                }
                self.set_motion(Q2Motion {
                    velocity: ZERO_VEC3,
                    angular_velocity: ZERO_VEC3,
                    ..current_motion
                });
                self.write_angular_velocity(actor, ZERO_VEC3);
                break;
            }
            if let Some(body) = self.bodies.get_mut(&actor) {
                body.velocity = velocity;
            }
            if trace.fraction > 0.0 || bump >= 3 || !self.is_live(actor) {
                break;
            }
            trace = self.push_entity(actor, v_scale(velocity, elapsed), &[], false);
            state = match self.bodies.get(&actor).cloned() {
                Some(state) => state,
                None => break,
            };
            if trace.fraction == 1.0 {
                break;
            }
        }
        if family == PhysicsFamily::Q1 && self.is_live(actor) {
            if self.sources.contains_key(&actor) {
                if let Some(source) = self.sources.get_mut(&actor) {
                    source.water_transition();
                }
            } else if let Some(options) = self.options.as_mut() {
                if let Some(callback) = options.q1_water_transition.as_mut() {
                    callback(actor);
                }
            }
        }
        Ok((StepOutcome::Idle, self.event_since(before)))
    }

    /// Open-air kernel: swept integration without a motion record.
    /// Returns the post-step event kind if the body crossed a
    /// water or landing boundary this frame.
    fn step_kernel(
        &mut self,
        actor: u32,
        elapsed: f32,
    ) -> Result<Option<PhysicsEventKind>, String> {
        if elapsed <= 0.0 || !elapsed.is_finite() {
            return Err("Physics step elapsed must be positive and finite".to_string());
        }
        let family = self.resolved_family(actor);
        let preset = preset_for_family(family);
        // The sweep is open-air (no BSP trace) like the
        // `step_client_physics` kernel: `on_ground` is derived from
        // the body height, wish is idle, and the ground clamp keeps
        // `z >= ground_z`.
        let (origin, velocity, prev_water) = {
            let body = self
                .bodies
                .get(&actor)
                .ok_or_else(|| format!("Actor {actor} has no physics body"))?;
            let prev_water = body.water_level;
            let origin = body.origin;
            let velocity = body.velocity;
            let ground = body.ground_z;
            let on_ground = origin.z <= ground + 0.25;
            let wish = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let (mut next_origin, mut next_velocity) = quake_movement::swept_step(
                origin,
                velocity,
                wish,
                0.0,
                &preset,
                elapsed,
                on_ground,
                false,
                &[],
            );
            if next_origin.z < ground {
                next_origin.z = ground;
                next_velocity.z = 0.0;
            }
            (next_origin, next_velocity, prev_water)
        };
        let new_water = water_level_for(origin, family);
        let body = self.bodies.get_mut(&actor).expect("checked above");
        let landed =
            body.velocity.z < -1.0 && next_z(origin, body.ground_z) <= body.ground_z + 0.25;
        body.origin = origin;
        body.velocity = velocity;
        body.water_level = new_water;
        let event = if new_water > prev_water {
            Some(PhysicsEventKind::WaterEnter)
        } else if new_water < prev_water {
            Some(PhysicsEventKind::WaterLeave)
        } else if landed {
            Some(PhysicsEventKind::Land)
        } else {
            None
        };
        if let Some(kind) = event {
            self.events.push(PhysicsEvent {
                actor,
                kind,
                origin,
            });
        }
        Ok(event)
    }

    /// `capture`: requires a completed event boundary. The TS also
    /// serializes the rerelease movement context and the scene row
    /// verbatim; the kernel serializes owned maps plus linked ids.
    pub fn capture(&self) -> Result<PhysicsCheckpoint, String> {
        if self.push_active || !self.events.is_empty() {
            return Err("Physics save requires a completed event boundary".to_string());
        }
        Ok(PhysicsCheckpoint {
            gravity: self.world_gravity,
            solids: self.solids.iter().map(|(a, s)| (*a, s.clone())).collect(),
            motions: self.motions.values().copied().collect(),
            flags: self.flags.iter().map(|(a, f)| (*a, *f)).collect(),
            collisions: self
                .collisions
                .iter()
                .map(|(a, c)| (*a, c.clone()))
                .collect(),
            spatial_actors: self.linked.keys().copied().collect(),
        })
    }

    /// `restoreCheckpoint`: rebuild owned maps (duplicate rows fail).
    pub fn restore_checkpoint(&mut self, checkpoint: &PhysicsCheckpoint) -> Result<(), String> {
        self.set_world_gravity(checkpoint.gravity)?;
        self.solids.clear();
        self.motions.clear();
        self.flags.clear();
        self.collisions.clear();
        for (actor, collision) in &checkpoint.collisions {
            if self.collisions.contains_key(actor) {
                return Err("Duplicate saved collision actor".to_string());
            }
            self.collisions.insert(*actor, collision.clone());
        }
        for (actor, solid) in &checkpoint.solids {
            self.solids.insert(*actor, solid.clone());
        }
        for motion in &checkpoint.motions {
            self.motions.insert(motion.actor, *motion);
        }
        for (actor, flags) in &checkpoint.flags {
            self.flags.insert(*actor, *flags);
        }
        for actor in self.bodies.keys().copied().collect::<Vec<_>>() {
            self.relink_actor(actor);
        }
        Ok(())
    }

    /// `restoreCheckpoint` with a reconstructed set: entries for
    /// reconstructed actors survive the restore (`retain` in the TS,
    /// re-applied after the checkpoint rows win for everyone else).
    pub fn restore_checkpoint_retaining(
        &mut self,
        checkpoint: &PhysicsCheckpoint,
        reconstructed: &dyn Fn(u32) -> bool,
    ) -> Result<(), String> {
        let retained_solids: Vec<(u32, SharedSolid)> = self
            .solids
            .iter()
            .filter(|(actor, _)| reconstructed(**actor))
            .map(|(actor, solid)| (*actor, solid.clone()))
            .collect();
        let retained_motions: Vec<Q2Motion> = self
            .motions
            .iter()
            .filter(|(actor, _)| reconstructed(**actor))
            .map(|(_, motion)| *motion)
            .collect();
        let retained_flags: Vec<(u32, SharedPhysicsFlags)> = self
            .flags
            .iter()
            .filter(|(actor, _)| reconstructed(**actor))
            .map(|(actor, flags)| (*actor, *flags))
            .collect();
        let retained_collisions: Vec<(u32, ActorCollision)> = self
            .collisions
            .iter()
            .filter(|(actor, _)| reconstructed(**actor))
            .map(|(actor, collision)| (*actor, collision.clone()))
            .collect();
        self.restore_checkpoint(checkpoint)?;
        for (actor, solid) in retained_solids {
            self.solids.insert(actor, solid);
        }
        for motion in retained_motions {
            self.motions.insert(motion.actor, motion);
        }
        for (actor, flags) in retained_flags {
            self.flags.insert(actor, flags);
        }
        let retained_ids: Vec<u32> = retained_collisions
            .iter()
            .map(|(actor, _)| *actor)
            .collect();
        for (actor, collision) in retained_collisions {
            self.collisions.insert(actor, collision);
        }
        self.restore_spatial(&retained_ids);
        Ok(())
    }

    /// `restoreSpatial`: re-publish scene links for stored actors.
    pub fn restore_spatial(&mut self, actors: &[u32]) {
        for actor in actors {
            if !self.bodies.contains_key(actor) {
                continue;
            }
            self.relink_actor(*actor);
        }
    }

    /// `commitAttachments`: the `BodyTable` transport lives in
    /// `quake-world`; the kernel has no attachments to move.
    pub fn commit_attachments(&self) {}

    /// `bindSource(actor, source)`: TS rejects a second binding.
    /// Returns an error string when the actor already has source
    /// physics (mirrors the `"Actor already has source physics"` error).
    pub fn bind_source(&mut self, actor: u32, solid: SharedSolid) -> Result<(), String> {
        if self.solids.contains_key(&actor) {
            return Err("Actor already has source physics".to_string());
        }
        self.solids.insert(actor, solid);
        Ok(())
    }
}

fn next_z(origin: Vec3, _ground: f32) -> f32 {
    origin.z
}

/// `readQ1Pusher` field mapping: `Q1PhysicsEntity` from resolved
/// body, flags, solid and motion.
fn q1_view(
    actor: u32,
    body: &PhysicsBody,
    bounds: Bounds,
    ground: Q1GroundTag,
    flags: &SharedPhysicsFlags,
    had_flags: bool,
    solid: Option<&SharedSolid>,
    motion: Option<&Q2Motion>,
) -> Q1PusherEntity {
    let on_ground_bit = if ground != Q1GroundTag::None { 512 } else { 0 };
    let fly_bit = if flags.fly { 1 } else { 0 };
    let swim_bit = if flags.swim { 2 } else { 0 };
    let flags_bits = on_ground_bit | fly_bit | swim_bit;
    let move_type = if flags.player {
        3
    } else {
        match motion.map(|motion| motion.kind) {
            Some(Q2MotionKind::Push) | Some(Q2MotionKind::Stop) => 7,
            Some(Q2MotionKind::Step) => 4,
            Some(Q2MotionKind::Fly) => 5,
            Some(Q2MotionKind::FlyMissile) => 9,
            Some(Q2MotionKind::Bounce) | Some(Q2MotionKind::WallBounce) => 10,
            Some(Q2MotionKind::Toss) | Some(Q2MotionKind::NewToss) => 6,
            _ => 0,
        }
    };
    let solid_name = match solid {
        None => "not",
        Some(solid) if solid.dead_monster => "corpse",
        Some(solid) if solid.solid == SolidKind::Brush => "bsp",
        Some(solid) if solid.solid == SolidKind::Trigger => "trigger",
        Some(solid) if solid.solid == SolidKind::Box => "box",
        Some(_) => "not",
    };
    Q1PusherEntity {
        actor,
        origin: body.origin,
        angles: body.angles,
        velocity: body.velocity,
        old_origin: body.origin,
        angular_velocity: motion
            .map(|motion| motion.angular_velocity)
            .unwrap_or(ZERO_VEC3),
        move_type,
        flags: flags_bits,
        ground,
        water_level: if had_flags { flags.water_level } else { 0 },
        water_type: if had_flags { flags.water_type } else { -1 },
        solid: solid_name.to_string(),
        bounds: body.bounds,
        absolute_bounds: bounds,
        local_time_seconds: 0.0,
        next_think_seconds: 0.0,
    }
}

/// Kernel actor id wire (`u32` <-> decimal string).
fn q1_id(actor: &str) -> Option<u32> {
    actor.parse::<u32>().ok()
}

/// `Q1PusherEntity` -> sibling kernel record. `World` ground has no
/// rider id, so it reads as ungrounded to the kernel (which only
/// classifies actor riders).
fn q1_to_kernel(entity: &Q1PusherEntity) -> quake_movement::q1_pusher::PusherEntity {
    quake_movement::q1_pusher::PusherEntity {
        actor: entity.actor.to_string(),
        origin: entity.origin,
        angles: entity.angles,
        velocity: entity.velocity,
        angular_velocity: entity.angular_velocity,
        bounds: entity.bounds,
        absolute_bounds: entity.absolute_bounds,
        move_type: entity.move_type,
        flags: entity.flags,
        ground_actor: match entity.ground {
            Q1GroundTag::Actor(ground) => Some(ground.to_string()),
            _ => None,
        },
        solid: entity.solid.clone(),
        local_time: entity.local_time_seconds,
        next_think: entity.next_think_seconds,
    }
}

/// Sibling kernel record -> `Q1PusherEntity`. `old_origin` has no
/// kernel field; it publishes the current origin like the TS read.
fn kernel_to_q1(entity: &quake_movement::q1_pusher::PusherEntity) -> Option<Q1PusherEntity> {
    let actor = q1_id(&entity.actor)?;
    let ground = entity
        .ground_actor
        .as_deref()
        .and_then(q1_id)
        .map(Q1GroundTag::Actor)
        .unwrap_or(Q1GroundTag::None);
    Some(Q1PusherEntity {
        actor,
        origin: entity.origin,
        angles: entity.angles,
        velocity: entity.velocity,
        old_origin: entity.origin,
        angular_velocity: entity.angular_velocity,
        move_type: entity.move_type,
        flags: entity.flags,
        ground,
        water_level: 0,
        water_type: -1,
        solid: entity.solid.clone(),
        bounds: entity.bounds,
        absolute_bounds: entity.absolute_bounds,
        local_time_seconds: entity.local_time,
        next_think_seconds: entity.next_think,
    })
}

/// `q1PusherServices`: the sibling pusher kernel driven over this
/// physics instance. `read`/`candidates`/`test_position` use the
/// shared chain; `write`/`link`/`push` use the full chain.
struct Q1PusherAdapter<'a> {
    physics: &'a mut SharedPhysics,
    blocked: Option<u32>,
}

impl quake_movement::q1_pusher::PusherServices for Q1PusherAdapter<'_> {
    fn read(&self, actor: &str) -> Option<quake_movement::q1_pusher::PusherEntity> {
        let id = q1_id(actor)?;
        self.physics
            .read_q1_pusher_shared(id)
            .map(|entity| q1_to_kernel(&entity))
    }

    fn candidates(&self) -> Vec<String> {
        let mut actors: Vec<u32> = match self.physics.options.as_ref() {
            Some(options) => options.actors.observations(),
            None => self.physics.bodies.keys().copied().collect(),
        };
        let order = self
            .physics
            .options
            .as_ref()
            .map(|options| options.source_order)
            .unwrap_or(default_source_order);
        actors.sort_by(|a, b| order(*a, *b));
        actors.retain(|actor| self.physics.bodies.contains_key(actor));
        actors.iter().map(|actor| actor.to_string()).collect()
    }

    fn write(&mut self, entity: quake_movement::q1_pusher::PusherEntity) {
        if let Some(q1) = kernel_to_q1(&entity) {
            self.physics.write_q1_pusher(&q1);
        }
    }

    fn link(&mut self, actor: &str, touch_triggers: bool) {
        if let Some(id) = q1_id(actor) {
            self.physics.relink_actor(id);
            if touch_triggers {
                self.physics.touch_triggers(id);
            }
        }
    }

    fn collision_enabled(&mut self, actor: &str, enabled: bool) {
        if let Some(id) = q1_id(actor) {
            self.physics.set_collision_enabled(id, enabled);
        }
    }

    fn test_position(&self, entity: &quake_movement::q1_pusher::PusherEntity) -> bool {
        let Some(id) = q1_id(&entity.actor) else {
            return false;
        };
        self.physics.test_position(id).is_some()
    }

    fn push(
        &mut self,
        entity: quake_movement::q1_pusher::PusherEntity,
        displacement: Vec3,
    ) -> Option<quake_movement::q1_pusher::PusherEntity> {
        let q1 = kernel_to_q1(&entity)?;
        self.physics.write_q1_pusher(&q1);
        self.physics.push_entity(q1.actor, displacement, &[], true);
        self.physics
            .read_q1_pusher(q1.actor)
            .map(|moved| q1_to_kernel(&moved))
    }

    fn blocked(&mut self, pusher: &str, obstacle: &str) {
        let obstacle_id = q1_id(obstacle).unwrap_or(0);
        self.blocked = Some(obstacle_id);
        if let Some(options) = self.physics.options.as_mut() {
            (options.on_blocked)(q1_id(pusher).unwrap_or(0), obstacle_id);
        }
    }

    fn think(&mut self, _pusher: &str) {}
}

/// Water-transition bands from `physics.ts` `waterTransition`:
/// Q1: `-3..-5` or `-9..-14`; Q2/others: `(value & 56) != 0`.
pub fn water_level_for(origin: Vec3, family: PhysicsFamily) -> i32 {
    // Open-air world: no contents table, so the kernel reports
    // level 0 (dry). The bands are exposed for the seam tests.
    let _ = (origin, family);
    0
}

/// Q1 water band check (used by the seam when a trace is present).
pub fn q1_water_band(contents: i32) -> bool {
    (-5..=-3).contains(&contents) || (-14..=-9).contains(&contents)
}

/// Q2 water band check.
pub fn q2_water_band(contents: i32) -> bool {
    (contents & 56) != 0
}

/// `waterTransition` band: the wet/dry level for one contents value.
/// Q1 uses its `-3..-5` / `-9..-14` bands; Q2 and Q3 share bit 32
/// (`(value & 56) != 0` in the TS scheduler).
pub fn water_level_from_contents(contents: i32, family: PhysicsFamily) -> i32 {
    let wet = match family {
        PhysicsFamily::Q1 => q1_water_band(contents),
        PhysicsFamily::Q2 | PhysicsFamily::Q3 => q2_water_band(contents),
    };
    if wet {
        1
    } else {
        0
    }
}

/// Scene/BSPTree queries leg (`physics.ts` `SharedSceneQueries` +
/// `checkBottom` + `trace` seam). The BSPTree itself stays in
/// `quake-world` (`SceneQueries`); this leg owns the family-dispatched
/// policy selection, the water-band mapping over scene contents, and
/// the ground/bottom probes the pusher and walk paths run.
pub trait PhysicsScene {
    /// `scene.pointContents`: raw contents at a point.
    fn point_contents(&self, point: Vec3, family: PhysicsFamily) -> i32;
    /// `checkBottom` floor: highest world z at `(x, y)` at or below
    /// `reference_z`, or `None` when the probe misses.
    fn floor_below(&self, x: f32, y: f32, reference_z: f32) -> Option<f32>;
    /// Scene link (`scene.link(body, collision)`); open-air is a no-op.
    fn link(&self, _actor: u32, _collision: &ActorCollision) {}
    /// Scene unlink; open-air is a no-op.
    fn unlink(&self, _actor: u32) {}
    /// Trigger actors overlapping `bounds` (`scene.queryActors`).
    fn query_triggers(&self, _bounds: &Bounds) -> Vec<u32> {
        Vec::new()
    }
    /// Scene trace; open air always misses.
    fn trace(&self, request: &TraceRequest) -> TraceResult {
        TraceResult::open_air(request.end)
    }
    /// Scene trace excluding actors; open air always misses.
    fn trace_excluding(&self, request: &TraceRequest, _exclude: &[u32]) -> TraceResult {
        self.trace(request)
    }
}

/// Open-air scene: empty contents everywhere, no floors. This is the
/// separable default the host swaps in; the real `SharedSceneQueries`
/// adapter implements the trait over the BSPTree.
pub struct OpenAirScene;

impl PhysicsScene for OpenAirScene {
    fn point_contents(&self, _point: Vec3, _family: PhysicsFamily) -> i32 {
        -1
    }
    fn floor_below(&self, _x: f32, _y: f32, _reference_z: f32) -> Option<f32> {
        None
    }
}

/// `checkBottom` kernel: the middle probe and four corners must all
/// hit within 18 units vertically, else the ledge fails the check.
pub fn check_bottom(scene: &dyn PhysicsScene, family: PhysicsFamily, min: Vec3, max: Vec3) -> bool {
    let floor = match scene.floor_below((min.x + max.x) / 2.0, (min.y + max.y) / 2.0, max.z) {
        Some(floor) => floor,
        None => return false,
    };
    let _ = family;
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            let corner = scene.floor_below(x, y, floor + 18.0);
            match corner {
                Some(corner_z) if (corner_z - floor).abs() <= 18.0 => {}
                _ => return false,
            }
        }
    }
    true
}

/// Walk-step ground snap: the raised→down probe lands on the first
/// floor below; `check_bottom` gates ledges unless partial ground.
pub fn walk_ground_z(scene: &dyn PhysicsScene, desired: Vec3, partial_ground: bool) -> Option<f32> {
    match scene.floor_below(desired.x, desired.y, desired.z + 18.0) {
        Some(z) => Some(z),
        None if partial_ground => Some(desired.z - 18.0),
        None => None,
    }
}

/// `checkBottom` object form: point traces down from the floor at
/// the gravity-facing side; corners must agree within 18 units.
fn check_bottom_on(
    physics: &SharedPhysics,
    actor: u32,
    min: Vec3,
    max: Vec3,
    direction: Vec3,
) -> bool {
    let family = physics.family(actor);
    let floor = if direction.z > 0.0 { max.z } else { min.z };
    let probe = |x: f32, y: f32| {
        physics.trace(
            &TraceRequest {
                start: Vec3 { x, y, z: floor },
                end: Vec3 {
                    x,
                    y,
                    z: floor + direction.z * 36.0,
                },
                bounds: None,
                ignore: Some(actor),
                mask: DEFAULT_MASK,
                policy: physics.policy(family, DEFAULT_MASK, TraceMove::NoMonsters),
            },
            family,
        )
    };
    let middle = probe((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
    if middle.fraction == 1.0 {
        return false;
    }
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            let corner = probe(x, y);
            if corner.fraction == 1.0 || (corner.end.z - middle.end.z) * direction.z > 18.0 {
                return false;
            }
        }
    }
    true
}

/// Water transition over the scene: wet/dry level plus the
/// enter/leave event the TS `waterTransition` emits.
pub fn water_transition(
    scene: &dyn PhysicsScene,
    family: PhysicsFamily,
    point: Vec3,
    previous_level: i32,
) -> (i32, Option<PhysicsEventKind>) {
    let contents = scene.point_contents(point, family);
    let level = water_level_from_contents(contents, family);
    let event = if level != previous_level {
        if level > previous_level {
            Some(PhysicsEventKind::WaterEnter)
        } else {
            Some(PhysicsEventKind::WaterLeave)
        }
    } else {
        None
    };
    (level, event)
}
