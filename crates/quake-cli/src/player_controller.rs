// SPDX-License-Identifier: GPL-2.0-or-later
//! Interactive first-person player controller backed by the unified parametric
//! `quake_engine::physics::step_character` kernel and `quake_engine::spatial::UnifiedWorld`.
//!
//! Every locomotion ruleset (`netquake`, `quakeworld`, `q2_classic`, `q2_n64`,
//! `q2_rerelease`, `q3_arena`, and custom per-actor profiles) executes through
//! a single `MoveProfile`-driven `step_character` pipeline with zero
//! `GameFamily` physics forks.

use std::sync::Arc;

use quake_contracts::content::GameFamily;
use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_contracts::scene::{BspChild, DecodedWorld, Q1ClipChild, Q3BspSurfaceKind};
use quake_core::math::{add3, angle_vectors, dot3, length3, scale3, sub3};
use quake_engine::contracts::{
    vec3, CharacterTraceShape, ContentMask, CrouchGate, EntityId, InputScaleMode, MoveProfile,
    SpatialQuery, SurfaceFlags, TraceOutcome, TraceProfile, TraceShape, WadingRule,
};
use quake_engine::physics::{step_character, CharacterInput, CharacterState, CrashLandEvent};
use quake_engine::spatial::{
    BrushSide, PatchSurface, PlanarBrush, PreExpandedHullSet, UnifiedWorld,
};
use quake_world::collision::{
    hull_point_contents, Q1ClipChild as HullClipChild, Q1ClipNode as HullClipNode, Q1Hull,
};

/// Authentic BSP liquid/hazard volume kind (swimming, drowning, slime/lava damage, warp).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiquidKind {
    #[default]
    None,
    Water,
    Slime,
    Lava,
}

impl LiquidKind {
    pub fn is_liquid(self) -> bool {
        !matches!(self, Self::None)
    }

    fn from_content_mask(mask: ContentMask) -> Self {
        if mask.contains(ContentMask::LAVA) {
            Self::Lava
        } else if mask.contains(ContentMask::SLIME) {
            Self::Slime
        } else if mask.contains(ContentMask::WATER) {
            Self::Water
        } else {
            Self::None
        }
    }
}

/// Authentic Q2/Q3 BSP surface flags (`surfaceflags.h`, `q_shared.h`).
pub const Q3_SURF_NODAMAGE: u32 = 0x1;
pub const Q3_SURF_SLICK: u32 = 0x2;
pub const Q3_SURF_SKY: u32 = 0x4;
pub const Q3_SURF_LADDER: u32 = 0x8;
pub const Q3_SURF_NOIMPACT: u32 = 0x10;
pub const Q3_SURF_METALSTEPS: u32 = 0x1000;
pub const Q3_SURF_NOSTEPS: u32 = 0x2000;
pub const Q2_SURF_SKY: u32 = 0x4;

fn q2_surface_flags_to_engine(flags: u32) -> SurfaceFlags {
    let mut out = SurfaceFlags::NONE;
    if (flags & 0x2) != 0 {
        out = out | SurfaceFlags::SLICK;
    }
    if (flags & 0x4) != 0 {
        out = out | SurfaceFlags::SKY;
    }
    if (flags & 0x8) != 0 {
        out = out | SurfaceFlags::WARP;
    }
    if (flags & 0x80) != 0 {
        out = out | SurfaceFlags::NODRAW;
    }
    out
}

fn q3_surface_flags_to_engine(flags: u32) -> SurfaceFlags {
    let mut out = SurfaceFlags::NONE;
    if (flags & Q3_SURF_NODAMAGE) != 0 {
        out = out | SurfaceFlags::NODAMAGE;
    }
    if (flags & Q3_SURF_SLICK) != 0 {
        out = out | SurfaceFlags::SLICK;
    }
    if (flags & Q3_SURF_SKY) != 0 {
        out = out | SurfaceFlags::SKY;
    }
    if (flags & Q3_SURF_LADDER) != 0 {
        out = out | SurfaceFlags::LADDER;
    }
    if (flags & Q3_SURF_NOIMPACT) != 0 {
        out = out | SurfaceFlags::NOIMPACT;
    }
    if (flags & 0x80) != 0 {
        out = out | SurfaceFlags::NODRAW;
    }
    if (flags & Q3_SURF_METALSTEPS) != 0 {
        out = out | SurfaceFlags::METALSTEPS;
    }
    if (flags & Q3_SURF_NOSTEPS) != 0 {
        out = out | SurfaceFlags::NOSTEPS;
    }
    out
}

fn engine_surface_flags_to_legacy(sf: SurfaceFlags) -> u32 {
    let mut out = 0u32;
    if sf.contains(SurfaceFlags::NODAMAGE) {
        out |= Q3_SURF_NODAMAGE;
    }
    if sf.contains(SurfaceFlags::SLICK) {
        out |= Q3_SURF_SLICK;
    }
    if sf.contains(SurfaceFlags::SKY) {
        out |= Q3_SURF_SKY;
    }
    if sf.contains(SurfaceFlags::LADDER) {
        out |= Q3_SURF_LADDER;
    }
    if sf.contains(SurfaceFlags::NOIMPACT) {
        out |= Q3_SURF_NOIMPACT;
    }
    if sf.contains(SurfaceFlags::METALSTEPS) {
        out |= Q3_SURF_METALSTEPS;
    }
    if sf.contains(SurfaceFlags::NOSTEPS) {
        out |= Q3_SURF_NOSTEPS;
    }
    out
}

/// Grappling hook ruleset variant for exact per-game / per-mod parity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GrappleStyle {
    /// Automatically resolve from `spec.family` (`QW` -> `Q1Ctf`, `Q1` -> `Q1Rogue`, `Q2` -> `Q2Ctf`, `Q3` -> `Q3Ctf`).
    #[default]
    Auto,
    /// Threewave Q1 CTF (`quakec_ctf/hook.qc`: 800 u/s, 5s timeout, 10 dmg + 1 dmg/0.1s + LOS).
    Q1Ctf,
    /// Q1 Rogue Dissolution of Eternity (`quakec_rogue/grapple.qc`: 800 u/s, 2s timeout, -2 pitch kick, 0.25s release cooldown).
    Q1Rogue,
    /// Q2 Official CTF & Q2 Rerelease CTF (`g_ctf.c` / `g_ctf.cpp`: 650 u/s fly/pull, `<64u` hang + gravity, 10 dmg reset).
    Q2Ctf,
    /// Q3A CTF grapple (`bg_pmove.c` / `g_weapon.c`: 800 u/s fly/pull, `<=100u` `10*vlen`, `-16*forward`, `PM_AirMove`).
    Q3Ctf,
}

/// Grappling hook state for Custom Game `Hook` / CTF / LMCTF modes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum HookState {
    #[default]
    Inactive,
    Flying {
        origin: [f32; 3],
        velocity: [f32; 3],
    },
    Latched {
        anchor: [f32; 3],
    },
}

/// Explicit player locomotion mode (single source of truth instead of overlapping booleans).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveMode {
    Walking,
    Swimming,
    Flying,
    Noclip,
}

/// Canonical per-edition movement ruleset selector (replaces overloading `quakeworld: bool`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveVariant {
    NetQuake,
    QuakeWorld,
    Q2Classic,
    Q2Rerelease,
    Q2N64,
    Q3Arena,
}

impl MoveVariant {
    pub fn family(self) -> GameFamily {
        match self {
            Self::NetQuake | Self::QuakeWorld => GameFamily::Q1,
            Self::Q2Classic | Self::Q2Rerelease | Self::Q2N64 => GameFamily::Q2,
            Self::Q3Arena => GameFamily::Q3,
        }
    }

    pub fn is_quakeworld(self) -> bool {
        matches!(self, Self::QuakeWorld)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NetQuake => "q1",
            Self::QuakeWorld => "qw",
            Self::Q2Classic => "q2",
            Self::Q2Rerelease => "q2-rerelease",
            Self::Q2N64 => "q2-n64",
            Self::Q3Arena => "q3",
        }
    }

    pub fn move_profile(self) -> MoveProfile {
        match self {
            Self::NetQuake => MoveProfile::netquake(),
            Self::QuakeWorld => MoveProfile::quakeworld(),
            Self::Q2Classic => PlayerController::q2_classic_profile(),
            Self::Q2Rerelease => PlayerController::q2_rerelease_profile(),
            Self::Q2N64 => MoveProfile::q2_n64(),
            Self::Q3Arena => MoveProfile::q3_arena(),
        }
    }

    /// Authentic player movement (`Pmove`) simulation tick dt per variant:
    /// - `NetQuake` / `QuakeWorld`: `72 Hz` (`1/72 s`)
    /// - `Q2Classic`: `90 Hz` (`1/90 s`, matching `qsrc/quake-2/client/cl_main.c:1439` `cl_maxfps "90"` client `Pmove`, while `Weapon_Generic` runs independently at `10 Hz`)
    /// - `Q2Rerelease` / `Q2N64`: `40 Hz` (`0.025 s`)
    /// - `Q3Arena`: `125 Hz` (`0.008 s`)
    pub fn tick_dt(self) -> f32 {
        match self {
            Self::NetQuake | Self::QuakeWorld => 1.0 / 72.0,
            Self::Q2Classic => 1.0 / 90.0,
            Self::Q2Rerelease | Self::Q2N64 => 1.0 / 40.0,
            Self::Q3Arena => 1.0 / 125.0,
        }
    }

    /// Authentic fallback weapon switch duration (`0.15s` Q2 Rerelease quick switch vs `0.60s` Q2 Classic).
    pub fn weapon_switch_duration(self) -> f32 {
        match self {
            Self::NetQuake | Self::QuakeWorld => 0.0,
            Self::Q2Classic => 0.60,
            Self::Q2Rerelease | Self::Q2N64 => 0.15,
            Self::Q3Arena => 0.45,
        }
    }

    /// Resolve movement variant from an optional movement spec, fallback product ID, map path, and mode.
    pub fn from_spec_and_context(
        spec: Option<&str>,
        fallback_product: &str,
        map_path: &str,
        mode: &str,
    ) -> Self {
        let raw = spec
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("native"))
            .unwrap_or(fallback_product);
        let s = raw.to_ascii_lowercase();
        let map_norm = map_path
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let is_q64_sp_map = (mode != "deathmatch" && !mode.starts_with("ctf"))
            && (map_norm.starts_with("maps/q64/") || map_norm.starts_with("q64/"));

        if s == "qw" || s.contains("quakeworld") || (s.starts_with("q1-") && s.ends_with("-ctf")) {
            Self::QuakeWorld
        } else if s == "q1" || s == "nq" || s == "netquake" || s.starts_with("q1-") {
            Self::NetQuake
        } else if s.starts_with("q3") {
            Self::Q3Arena
        } else if s == "q2-n64" || s == "n64" || s.ends_with("-n64") || is_q64_sp_map {
            Self::Q2N64
        } else if s == "q2-rerelease" || s.starts_with("q2-rerelease") {
            Self::Q2Rerelease
        } else if s.starts_with("q2") {
            // If `spec` was a generic `"q2"` shorthand without explicit override and `fallback_product`
            // is Q2 Rerelease / N64, honor `fallback_product` only when `spec` was omitted;
            // when `spec` was explicitly `"q2"`, use `Q2Classic`.
            Self::Q2Classic
        } else {
            Self::NetQuake
        }
    }
}

/// Player bounding box half-extents and eye height summary (kept synchronized with [`MoveProfile`]).
#[derive(Clone, Copy, Debug)]
pub struct PlayerHullSpec {
    pub family: GameFamily,
    pub quakeworld: bool,
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub view_height: f32,
    pub crouch_max_z: f32,
    pub crouch_view_height: f32,
    pub crouch_speed_scale: f32,
    pub max_speed: f32,
    pub accelerate: f32,
    pub air_accelerate: f32,
    pub friction: f32,
    pub gravity: f32,
    pub jump_speed: f32,
    pub step_height: f32,
    pub overbounce: f32,
    pub weapon_switch_duration: f32,
}

impl PlayerHullSpec {
    /// Construct a `PlayerHullSpec` directly from a pure-data [`MoveProfile`].
    pub fn from_move_profile(profile: &MoveProfile, family: GameFamily, quakeworld: bool) -> Self {
        let air_accelerate = match profile.air_accel {
            quake_engine::contracts::AirAccelMode::Uncapped { accel } => accel,
            quake_engine::contracts::AirAccelMode::CappedWish { accel, .. } => accel,
            quake_engine::contracts::AirAccelMode::DynamicAirAccel {
                sv_airaccelerate,
                fallback_accel,
                ..
            } => {
                if sv_airaccelerate != 0.0 {
                    sv_airaccelerate
                } else {
                    fallback_accel
                }
            }
        };
        let weapon_switch_duration = match family {
            GameFamily::Q1 => 0.0,
            GameFamily::Q2 => {
                if profile.quantize_position.is_none()
                    || profile.crouch_gate == CrouchGate::Disabled
                {
                    0.15
                } else {
                    0.60
                }
            }
            GameFamily::Q3 => 0.45,
        };
        Self {
            family,
            quakeworld,
            mins: [
                profile.standing_mins.x,
                profile.standing_mins.y,
                profile.standing_mins.z,
            ],
            maxs: [
                profile.standing_maxs.x,
                profile.standing_maxs.y,
                profile.standing_maxs.z,
            ],
            view_height: profile.standing_view_height,
            crouch_max_z: profile.crouched_maxs.z,
            crouch_view_height: profile.crouched_view_height,
            crouch_speed_scale: profile.crouch_speed_scale,
            max_speed: profile.max_speed,
            accelerate: profile.ground_accelerate,
            air_accelerate,
            friction: profile.ground_friction,
            gravity: profile.gravity,
            jump_speed: profile.jump_velocity,
            step_height: profile.step_height,
            overbounce: profile.overbounce,
            weapon_switch_duration,
        }
    }

    /// Movement hull & physics tuning derived from the canonical `quake_engine` [`MoveProfile`].
    pub fn for_movement(family: GameFamily, quakeworld: bool) -> Self {
        let profile = default_profile_for_movement(family, quakeworld);
        Self::from_move_profile(&profile, family, quakeworld)
    }

    /// Apply any legacy `PlayerHullSpec` overrides back onto a [`MoveProfile`] when
    /// no explicit custom profile override is active.
    fn apply_overrides(&self, profile: &mut MoveProfile) {
        profile.standing_mins = vec3(self.mins[0], self.mins[1], self.mins[2]);
        profile.standing_maxs = vec3(self.maxs[0], self.maxs[1], self.maxs[2]);
        profile.standing_view_height = self.view_height;
        profile.crouched_maxs.z = self.crouch_max_z;
        profile.crouched_view_height = self.crouch_view_height;
        profile.crouch_speed_scale = self.crouch_speed_scale;
        profile.max_speed = self.max_speed;
        profile.ground_accelerate = self.accelerate;
        match &mut profile.air_accel {
            quake_engine::contracts::AirAccelMode::Uncapped { accel }
            | quake_engine::contracts::AirAccelMode::CappedWish { accel, .. } => {
                *accel = self.air_accelerate;
            }
            quake_engine::contracts::AirAccelMode::DynamicAirAccel { fallback_accel, .. } => {
                *fallback_accel = self.air_accelerate;
            }
        }
        profile.ground_friction = self.friction;
        profile.gravity = self.gravity;
        profile.jump_velocity = self.jump_speed;
        profile.step_height = self.step_height;
        profile.overbounce = self.overbounce;
    }
}

fn default_profile_for_movement(family: GameFamily, quakeworld: bool) -> MoveProfile {
    match family {
        GameFamily::Q1 if quakeworld => MoveProfile::quakeworld(),
        GameFamily::Q1 => MoveProfile::netquake(),
        GameFamily::Q2 if quakeworld => PlayerController::q2_rerelease_profile(),
        GameFamily::Q2 => PlayerController::q2_classic_profile(),
        GameFamily::Q3 => MoveProfile::q3_arena(),
    }
}

/// Real-time keyboard/mouse input state for the local player.
#[derive(Clone, Debug, Default)]
pub struct PlayerInputState {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    /// Edge-latched jump press so fast spacebar taps never get dropped between frames.
    pub jump_pressed: bool,
    pub crouch: bool,
    pub walk: bool,
    pub attack: bool,
    /// Edge-latched attack press so fast left-clicks never get dropped in the same poll batch.
    pub attack_pressed: bool,
    pub turn_left: bool,
    pub turn_right: bool,
    pub look_up: bool,
    pub look_down: bool,
    pub mouse_dx: f32,
    pub mouse_dy: f32,
}

impl PlayerInputState {
    pub fn clear_held(&mut self) {
        self.forward = false;
        self.back = false;
        self.left = false;
        self.right = false;
        self.jump = false;
        self.jump_pressed = false;
        self.crouch = false;
        self.walk = false;
        self.attack = false;
        self.attack_pressed = false;
        self.turn_left = false;
        self.turn_right = false;
        self.look_up = false;
        self.look_down = false;
        self.mouse_dx = 0.0;
        self.mouse_dy = 0.0;
    }

    pub fn take_mouse_delta(&mut self) -> (f32, f32) {
        let d = (self.mouse_dx, self.mouse_dy);
        self.mouse_dx = 0.0;
        self.mouse_dy = 0.0;
        d
    }
}

/// One swept collision trace outcome.
#[derive(Clone, Copy, Debug)]
pub struct MoveTrace {
    pub fraction: f32,
    pub endpos: [f32; 3],
    pub normal: [f32; 3],
    pub allsolid: bool,
    pub startsolid: bool,
    /// Full Q2/Q3 brush-side surface flags (`SURF_NODAMAGE`, `SURF_SLICK`, `SURF_SKY`,
    /// `SURF_LADDER`, `SURF_NOIMPACT`, `SURF_METALSTEPS`, `SURF_NOSTEPS`).
    pub surface_flags: u32,
}

/// Unified BSP world collider backed by `quake_engine::spatial::UnifiedWorld`,
/// supporting Q1 clipnode hulls, Q2/Q3 planar brushes, Q3 quadratic Bezier patches,
/// and dynamic solid AABBs (doors, lifts, platforms).
#[derive(Clone)]
pub struct WorldCollider {
    unified: Arc<UnifiedWorld>,
    /// Q1 zero-size point BSP hull (`headnodes[0]`) kept for exact `CONTENT_SKY (-6)` lookup.
    q1_point_hull: Option<Arc<Q1Hull>>,
    dynamic_aabbs: Vec<([f32; 3], [f32; 3])>,
    /// Raw BSP entity text for navigation/director entity link extraction.
    entities_text: String,
}

impl WorldCollider {
    pub fn empty() -> Self {
        Self::from_unified(UnifiedWorld::new())
    }

    /// Wrap an already-constructed `quake_engine::spatial::UnifiedWorld`.
    pub fn from_unified(world: UnifiedWorld) -> Self {
        Self {
            unified: Arc::new(world),
            q1_point_hull: None,
            dynamic_aabbs: Vec::new(),
            entities_text: String::new(),
        }
    }

    /// Raw BSP entity lump text if constructed from a decoded BSP world.
    pub fn entities_text(&self) -> &str {
        &self.entities_text
    }

    /// Check whether a point lies inside Q1 `CONTENT_SKY` (`-6`) for grappling-hook sky cancellation.
    pub fn point_is_sky(&self, point: [f32; 3]) -> bool {
        if let Some(ref hull) = self.q1_point_hull {
            return hull_point_contents(hull, vec3(point[0], point[1], point[2])) == -6;
        }
        false
    }

    /// Query BSP medium/liquid contents at a world-space point (Water, Slime, Lava, or None).
    pub fn point_liquid(&self, point: [f32; 3]) -> LiquidKind {
        let mask = self.point_contents(vec3(point[0], point[1], point[2]), None);
        LiquidKind::from_content_mask(mask)
    }

    /// Update the dynamic solid AABBs for inline brush movers (doors, lifts, bridges).
    pub fn set_dynamic_aabbs(&mut self, aabbs: Vec<([f32; 3], [f32; 3])>) {
        self.dynamic_aabbs = aabbs;
    }

    /// Zero-size point ray trace against world geometry and dynamic movers.
    pub fn trace_ray(&self, start: [f32; 3], end: [f32; 3]) -> MoveTrace {
        self.trace_box(start, end, [0.0; 3], [0.0; 3])
    }

    /// Build a unified collider from a decoded Q1, Q2, or Q3 BSP world.
    pub fn from_decoded(world: &DecodedWorld) -> Self {
        let mut unified = UnifiedWorld::new();
        let mut q1_point_hull: Option<Arc<Q1Hull>> = None;

        match world {
            DecodedWorld::Q1(q1) => {
                let first_clipnode = q1.models.first().map(|m| m.headnodes[1]).unwrap_or(0);
                let planes: Vec<Plane> = q1.planes.iter().map(|p| p.plane).collect();
                let clipnodes: Vec<HullClipNode> = q1
                    .clipnodes
                    .iter()
                    .map(|cn| HullClipNode {
                        plane: cn.plane,
                        children: [
                            convert_q1_child(cn.children[0]),
                            convert_q1_child(cn.children[1]),
                        ],
                    })
                    .collect();
                let point_head = q1.models.first().map(|m| m.headnodes[0]).unwrap_or(0);
                let point_nodes: Vec<HullClipNode> = q1
                    .nodes
                    .iter()
                    .map(|node| {
                        let map_child = |child: BspChild| match child {
                            BspChild::Node { index } => HullClipChild::ClipNode { index },
                            BspChild::Leaf { index } => HullClipChild::Contents {
                                value: q1
                                    .leaves
                                    .get(index as usize)
                                    .map(|leaf| leaf.contents)
                                    .unwrap_or(-1),
                            },
                        };
                        HullClipNode {
                            plane: node.plane,
                            children: [map_child(node.children[0]), map_child(node.children[1])],
                        }
                    })
                    .collect();
                let point_hull = if !point_nodes.is_empty() && point_head >= 0 {
                    Some(Q1Hull {
                        planes: planes.clone(),
                        clipnodes: point_nodes,
                        first_clipnode: point_head,
                        last_clipnode: q1.nodes.len() as i32 - 1,
                        clip_bounds: Bounds {
                            min: vec3(0.0, 0.0, 0.0),
                            max: vec3(0.0, 0.0, 0.0),
                        },
                    })
                } else {
                    None
                };
                if let Some(ref ph) = point_hull {
                    q1_point_hull = Some(Arc::new(ph.clone()));
                }
                let hull = if !clipnodes.is_empty() && first_clipnode >= 0 {
                    Some(Q1Hull {
                        planes: planes.clone(),
                        clipnodes: clipnodes.clone(),
                        first_clipnode,
                        last_clipnode: q1.clipnodes.len() as i32 - 1,
                        clip_bounds: Bounds {
                            min: vec3(-16.0, -16.0, -24.0),
                            max: vec3(16.0, 16.0, 32.0),
                        },
                    })
                } else {
                    None
                };
                let big_clipnode = q1.models.first().map(|m| m.headnodes[2]).unwrap_or(-1);
                let big_hull = if !clipnodes.is_empty()
                    && big_clipnode >= 0
                    && (big_clipnode as usize) < clipnodes.len()
                {
                    Some(Q1Hull {
                        planes,
                        clipnodes,
                        first_clipnode: big_clipnode,
                        last_clipnode: q1.clipnodes.len() as i32 - 1,
                        clip_bounds: Bounds {
                            min: vec3(-32.0, -32.0, -24.0),
                            max: vec3(32.0, 32.0, 64.0),
                        },
                    })
                } else {
                    None
                };
                unified.add_hull_set(PreExpandedHullSet::new(
                    [point_hull, hull, big_hull],
                    SurfaceFlags::NONE,
                ));
            }
            DecodedWorld::Q2(q2) => {
                // Collect ONLY worldspawn (`models[0]`) brush indices by walking `models[0].headnode`.
                // Inline brush models (`models[1..N]`) are driven dynamically via `dynamic_aabbs`.
                let mut world_brush_mask = vec![false; q2.brushes.len()];
                let mut collected_any = false;
                if let Some(m0) = q2.models.first() {
                    let mut stack: Vec<BspChild> = Vec::new();
                    if m0.headnode >= 0 {
                        stack.push(BspChild::Node {
                            index: m0.headnode as u32,
                        });
                    } else {
                        stack.push(BspChild::Leaf {
                            index: (-1 - m0.headnode) as u32,
                        });
                    }
                    let mut visited_nodes = vec![false; q2.nodes.len()];
                    while let Some(child) = stack.pop() {
                        match child {
                            BspChild::Node { index } => {
                                let ni = index as usize;
                                if ni < q2.nodes.len() && !visited_nodes[ni] {
                                    visited_nodes[ni] = true;
                                    let node = &q2.nodes[ni];
                                    stack.push(node.children[0]);
                                    stack.push(node.children[1]);
                                }
                            }
                            BspChild::Leaf { index } => {
                                if let Some(leaf) = q2.leaves.get(index as usize) {
                                    let first = leaf.brushes.first.max(0) as usize;
                                    let count = leaf.brushes.count.max(0) as usize;
                                    let end = (first + count).min(q2.leaf_brushes.len());
                                    for &bidx in &q2.leaf_brushes[first..end] {
                                        if let Some(slot) = world_brush_mask.get_mut(bidx as usize)
                                        {
                                            *slot = true;
                                            collected_any = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                for (bidx, brush) in q2.brushes.iter().enumerate() {
                    if collected_any && !world_brush_mask[bidx] {
                        continue;
                    }
                    let contents = ContentMask(brush.contents as u32);
                    let relevant = ContentMask::MASK_PLAYERSOLID
                        | ContentMask::MASK_WATER
                        | ContentMask::LADDER
                        | ContentMask::MASK_CURRENT
                        | ContentMask::NO_WATERJUMP;
                    if !contents.intersects(relevant) {
                        continue;
                    }
                    let first = brush.sides.first as usize;
                    let count = brush.sides.count as usize;
                    if first + count > q2.brush_sides.len() || count < 4 {
                        continue;
                    }
                    let mut sides = Vec::with_capacity(count);
                    for side in &q2.brush_sides[first..first + count] {
                        let raw_flags = if side.texture_info >= 0 {
                            q2.texture_info
                                .get(side.texture_info as usize)
                                .map(|ti| ti.flags as u32)
                                .unwrap_or(0)
                        } else {
                            0u32
                        };
                        if let Some(p) = q2.planes.get(side.plane as usize) {
                            sides.push(BrushSide {
                                plane: p.plane,
                                surface_flags: q2_surface_flags_to_engine(raw_flags),
                            });
                        }
                    }
                    if let Some(pb) = build_planar_brush(sides, contents) {
                        unified.add_brush(pb);
                    }
                }
            }
            DecodedWorld::Q3(q3) => {
                // 1. Worldspawn brushes (`models[0].brushes`).
                let (b_start, b_end) = q3
                    .models
                    .first()
                    .map(|m0| {
                        let s = m0.brushes.first.max(0) as usize;
                        let c = m0.brushes.count.max(0) as usize;
                        (s.min(q3.brushes.len()), (s + c).min(q3.brushes.len()))
                    })
                    .unwrap_or((0, q3.brushes.len()));
                for brush in &q3.brushes[b_start..b_end] {
                    let (raw_contents, brush_shader_flags) = q3
                        .shaders
                        .get(brush.shader as usize)
                        .map(|s| (s.content_flags as u32, s.surface_flags as u32))
                        .unwrap_or((0, 0u32));
                    let mut contents = ContentMask(raw_contents);
                    let first = brush.sides.first as usize;
                    let count = brush.sides.count as usize;
                    if first + count > q3.brush_sides.len() || count < 4 {
                        continue;
                    }
                    let mut sides = Vec::with_capacity(count);
                    let mut has_ladder = (brush_shader_flags & Q3_SURF_LADDER) != 0;
                    for side in &q3.brush_sides[first..first + count] {
                        let raw_flags = q3
                            .shaders
                            .get(side.shader as usize)
                            .map(|sh| sh.surface_flags as u32)
                            .unwrap_or(brush_shader_flags);
                        if (raw_flags & Q3_SURF_LADDER) != 0 {
                            has_ladder = true;
                        }
                        if let Some(p) = q3.planes.get(side.plane as usize) {
                            sides.push(BrushSide {
                                plane: p.plane,
                                surface_flags: q3_surface_flags_to_engine(raw_flags),
                            });
                        }
                    }
                    if has_ladder {
                        contents |= ContentMask::LADDER;
                    }
                    let relevant = ContentMask::MASK_PLAYERSOLID
                        | ContentMask::MASK_WATER
                        | ContentMask::LADDER;
                    if !contents.intersects(relevant) {
                        continue;
                    }
                    if let Some(pb) = build_planar_brush(sides, contents) {
                        unified.add_brush(pb);
                    }
                }

                // 2. Worldspawn quadratic Bezier curve patches (`cm_patch.c` via `UnifiedWorld::add_patch`).
                let (s_start, s_end) = q3
                    .models
                    .first()
                    .map(|m0| {
                        let s = m0.surfaces.first.max(0) as usize;
                        let c = m0.surfaces.count.max(0) as usize;
                        (s.min(q3.surfaces.len()), (s + c).min(q3.surfaces.len()))
                    })
                    .unwrap_or((0, q3.surfaces.len()));
                for surface in &q3.surfaces[s_start..s_end] {
                    if surface.kind != Q3BspSurfaceKind::Patch {
                        continue;
                    }
                    let w = surface.width.max(0) as usize;
                    let h = surface.height.max(0) as usize;
                    if w < 3 || h < 3 || (w & 1) == 0 || (h & 1) == 0 {
                        continue;
                    }
                    let (raw_contents, raw_sflags) = q3
                        .shaders
                        .get(surface.shader as usize)
                        .map(|s| (s.content_flags as u32, s.surface_flags as u32))
                        .unwrap_or((0, 0));
                    let contents = ContentMask(raw_contents);
                    if !contents.intersects(ContentMask::MASK_PLAYERSOLID) {
                        continue;
                    }
                    let v_first = surface.vertices.first.max(0) as usize;
                    let v_count = surface.vertices.count.max(0) as usize;
                    if v_count < w * h || v_first + w * h > q3.vertices.len() {
                        continue;
                    }
                    let control_points: Vec<Vec3> = q3.vertices[v_first..v_first + w * h]
                        .iter()
                        .map(|v| v.position)
                        .collect();
                    let patch = PatchSurface::from_bezier(
                        w,
                        h,
                        &control_points,
                        contents,
                        q3_surface_flags_to_engine(raw_sflags),
                    );
                    unified.add_patch(patch);
                }
            }
        }

        let mut collider = if matches!(world, DecodedWorld::Q1(q1) if q1.planes.is_empty()) {
            Self::empty()
        } else {
            Self::from_unified(unified)
        };
        collider.q1_point_hull = q1_point_hull;
        collider.entities_text = match world {
            DecodedWorld::Q1(q1) => q1.entities.clone(),
            DecodedWorld::Q2(q2) => q2.entities.clone(),
            DecodedWorld::Q3(q3) => q3.entities.clone(),
        };
        collider
    }

    /// Swept AABB/point trace from `start` to `end` against the unified world and dynamic movers.
    pub fn trace_box(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        mins: [f32; 3],
        maxs: [f32; 3],
    ) -> MoveTrace {
        let is_point = mins == [0.0; 3] && maxs == [0.0; 3];
        let tp = if is_point {
            TraceProfile::point(ContentMask::MASK_SHOT)
        } else {
            TraceProfile::aabb(
                vec3(mins[0], mins[1], mins[2]),
                vec3(maxs[0], maxs[1], maxs[2]),
                ContentMask::MASK_PLAYERSOLID,
            )
        };
        let out = self.trace(
            vec3(start[0], start[1], start[2]),
            vec3(end[0], end[1], end[2]),
            &tp,
        );
        let legacy_flags = engine_surface_flags_to_legacy(out.surface_flags);
        MoveTrace {
            fraction: out.fraction,
            endpos: [out.endpos.x, out.endpos.y, out.endpos.z],
            normal: [out.plane_normal.x, out.plane_normal.y, out.plane_normal.z],
            allsolid: out.all_solid,
            startsolid: out.start_solid,
            surface_flags: legacy_flags,
        }
    }
}

impl SpatialQuery for WorldCollider {
    fn trace(&self, start: Vec3, end: Vec3, profile: &TraceProfile) -> TraceOutcome {
        let mut best = self.unified.trace(start, end, profile);
        // `dynamic_aabbs` are inline `SOLID_BSP` brush movers (doors, lifts, bridges);
        // per `WinQuake/world.c:832`, `MOVE_NOMONSTERS` (`ignore_non_bsp`) still clips against `SOLID_BSP`!
        if !self.dynamic_aabbs.is_empty() && profile.mask.intersects(ContentMask::SOLID) {
            let (smins, smaxs) = profile.shape.bounds();
            let sw_min = vec3(
                start.x.min(end.x) + smins.x - 1.0,
                start.y.min(end.y) + smins.y - 1.0,
                start.z.min(end.z) + smins.z - 1.0,
            );
            let sw_max = vec3(
                start.x.max(end.x) + smaxs.x + 1.0,
                start.y.max(end.y) + smaxs.y + 1.0,
                start.z.max(end.z) + smaxs.z + 1.0,
            );
            for &(bmin, bmax) in &self.dynamic_aabbs {
                if bmax[0] < sw_min.x
                    || bmin[0] > sw_max.x
                    || bmax[1] < sw_min.y
                    || bmin[1] > sw_max.y
                    || bmax[2] < sw_min.z
                    || bmin[2] > sw_max.z
                {
                    continue;
                }
                trace_dynamic_aabb_into(
                    vec3(bmin[0], bmin[1], bmin[2]),
                    vec3(bmax[0], bmax[1], bmax[2]),
                    start,
                    end,
                    &profile.shape,
                    &mut best,
                );
            }
        }
        best
    }

    fn point_contents(&self, point: Vec3, pass_entity: Option<EntityId>) -> ContentMask {
        let mut mask = self.unified.point_contents(point, pass_entity);
        for &(bmin, bmax) in &self.dynamic_aabbs {
            if point.x >= bmin[0]
                && point.x <= bmax[0]
                && point.y >= bmin[1]
                && point.y <= bmax[1]
                && point.z >= bmin[2]
                && point.z <= bmax[2]
            {
                mask |= ContentMask::SOLID;
            }
        }
        mask
    }
}

fn convert_q1_child(child: Q1ClipChild) -> HullClipChild {
    match child {
        Q1ClipChild::ClipNode { index } => HullClipChild::ClipNode { index },
        Q1ClipChild::Contents { value } => HullClipChild::Contents { value },
    }
}

fn build_planar_brush(sides: Vec<BrushSide>, contents: ContentMask) -> Option<PlanarBrush> {
    if sides.is_empty() {
        return None;
    }
    let mut min = vec3(-1e9, -1e9, -1e9);
    let mut max = vec3(1e9, 1e9, 1e9);
    for side in &sides {
        let n = side.plane.normal;
        let d = side.plane.distance;
        if n.x == 1.0 && n.y == 0.0 && n.z == 0.0 {
            max.x = max.x.min(d);
        } else if n.x == -1.0 && n.y == 0.0 && n.z == 0.0 {
            min.x = min.x.max(-d);
        } else if n.y == 1.0 && n.x == 0.0 && n.z == 0.0 {
            max.y = max.y.min(d);
        } else if n.y == -1.0 && n.x == 0.0 && n.z == 0.0 {
            min.y = min.y.max(-d);
        } else if n.z == 1.0 && n.x == 0.0 && n.y == 0.0 {
            max.z = max.z.min(d);
        } else if n.z == -1.0 && n.x == 0.0 && n.y == 0.0 {
            min.z = min.z.max(-d);
        }
    }
    Some(PlanarBrush::from_sides(
        sides,
        Bounds { min, max },
        contents,
    ))
}

fn trace_dynamic_aabb_into(
    bmin: Vec3,
    bmax: Vec3,
    start: Vec3,
    end: Vec3,
    shape: &TraceShape,
    best: &mut TraceOutcome,
) {
    const DIST_EPSILON: f32 = 0.03125;
    let planes = [
        (vec3(1.0, 0.0, 0.0), bmax.x),
        (vec3(-1.0, 0.0, 0.0), -bmin.x),
        (vec3(0.0, 1.0, 0.0), bmax.y),
        (vec3(0.0, -1.0, 0.0), -bmin.y),
        (vec3(0.0, 0.0, 1.0), bmax.z),
        (vec3(0.0, 0.0, -1.0), -bmin.z),
    ];

    let (s, e, capsule_params) = match *shape {
        TraceShape::Capsule { mins, maxs } => {
            let center = scale3(add3(mins, maxs), 0.5);
            let half = sub3(maxs, center);
            let radius = half.x.min(half.z);
            let offset = vec3(0.0, 0.0, half.z - radius);
            (
                add3(start, center),
                add3(end, center),
                Some((radius, offset)),
            )
        }
        _ => (start, end, None),
    };

    let mut enter_frac = -1.0f32;
    let mut leave_frac = 1.0f32;
    let mut hit_normal = vec3(0.0, 0.0, 0.0);
    let mut hit_dist = 0.0f32;
    let mut start_out = false;
    let mut get_out = false;

    for (n, raw_dist) in planes {
        let dist = match *shape {
            TraceShape::Point => raw_dist,
            TraceShape::Capsule { .. } => {
                let (radius, offset) = capsule_params.unwrap_or((0.0, vec3(0.0, 0.0, 0.0)));
                raw_dist + radius + dot3(n, offset).abs()
            }
            TraceShape::Aabb { mins, maxs } | TraceShape::PreExpandedHull { mins, maxs, .. } => {
                let ofs = vec3(
                    if n.x < 0.0 { maxs.x } else { mins.x },
                    if n.y < 0.0 { maxs.y } else { mins.y },
                    if n.z < 0.0 { maxs.z } else { mins.z },
                );
                raw_dist - dot3(n, ofs)
            }
        };
        let d1 = dot3(s, n) - dist;
        let d2 = dot3(e, n) - dist;
        if d2 >= 0.0 {
            get_out = true;
        }
        if d1 >= 0.0 {
            start_out = true;
        }
        if d1 >= 0.0 && (d2 >= DIST_EPSILON || d2 >= d1) {
            return;
        }
        if d1 < 0.0 && d2 < 0.0 {
            continue;
        }
        if d1 > d2 {
            let f = ((d1 - DIST_EPSILON) / (d1 - d2)).max(0.0);
            if f > enter_frac {
                enter_frac = f;
                hit_normal = n;
                hit_dist = raw_dist;
            }
        } else {
            let f = ((d1 + DIST_EPSILON) / (d1 - d2)).min(1.0);
            if f < leave_frac {
                leave_frac = f;
            }
        }
    }

    if !start_out {
        best.start_solid = true;
        if !get_out {
            best.all_solid = true;
            best.fraction = 0.0;
            best.endpos = start;
            best.contents = ContentMask::SOLID;
            best.is_bsp = true;
        }
        return;
    }
    if enter_frac < leave_frac && enter_frac > -1.0 {
        let f = enter_frac.clamp(0.0, 1.0);
        if f < best.fraction {
            best.fraction = f;
            best.endpos = vec3(
                start.x + f * (end.x - start.x),
                start.y + f * (end.y - start.y),
                start.z + f * (end.z - start.z),
            );
            best.plane_normal = hit_normal;
            best.plane_dist = hit_dist;
            best.contents = ContentMask::SOLID;
            best.surface_flags = SurfaceFlags::NONE;
            best.entity = Some(EntityId::WORLD);
            best.is_bsp = true;
        }
    }
}

/// Authentic Quake 3 `weaponstate_t` (`bg_public.h:158`, `bg_pmove.c:1469-1706`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Q3WeaponState {
    #[default]
    Ready,
    Dropping,
    Raising,
    Firing,
}

/// Interactive local player state driven by `quake_engine::physics::step_character`.
pub struct PlayerController {
    pub origin: [f32; 3],
    /// Previous fixed-tick origin for smooth unlocked high-refresh-rate interpolation.
    pub prev_origin: [f32; 3],
    pub velocity: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub crouched: bool,
    pub in_water: bool,
    /// Liquid volume at player's torso/feet (`None`/`Water`/`Slime`/`Lava`).
    pub liquid: LiquidKind,
    /// Liquid volume at player's eyes (triggers underwater warp, drowning air timer, audio filter).
    pub eye_liquid: LiquidKind,
    /// Grappling hook state (`Hook` / CTF / LMCTF).
    pub hook: HookState,
    pub noclip: bool,
    pub fly: bool,
    /// Active Q3 Flight powerup (`PW_FLIGHT`) — enables `MoveMode::Flying` without clobbering `fly` cheat.
    pub flight_active: bool,
    /// Active movement speed multiplier (Q3 Haste = `1.3`, TA Scout = `1.5`, default `1.0`).
    pub speed_multiplier: f32,
    pub god: bool,
    pub always_run: bool,
    pub invert_mouse: bool,
    pub sensitivity: f32,
    pub mouse_acceleration: f32,
    pub mouse_smoothing: bool,
    prev_mouse_dx: f32,
    prev_mouse_dy: f32,
    pub fov: f32,
    pub spec: PlayerHullSpec,
    /// Active movement ruleset variant (`NetQuake`, `QuakeWorld`, `Q2Classic`, `Q2Rerelease`, `Q2N64`, `Q3Arena`).
    pub move_variant: MoveVariant,
    /// Pure-data locomotion profile driving `quake_engine::physics::step_character`.
    pub move_profile: MoveProfile,
    /// Stable entity handle inside `UnifiedWorld` so multiple players step concurrently.
    pub entity_id: EntityId,
    /// True when the caller explicitly set a custom `MoveProfile` via `with_profile`/`set_move_profile`.
    custom_profile: bool,
    /// Tracks `(spec.family, spec.quakeworld)` to detect external `player.spec = ...` reassignment.
    synced_spec_key: (GameFamily, bool),
    /// Tracks `n64_physics` to sync `MoveProfile::q2_n64()` when toggled directly on legacy instances.
    synced_n64_physics: bool,
    /// Persistent `CharacterState` carried across ticks for exact `step_character` continuity.
    char_state: CharacterState,
    /// Most recent `CrashLandEvent` emitted by `step_character`.
    pub last_crash_land: CrashLandEvent,
    /// Most recent `stepped_height` emitted by `step_character`.
    pub last_step_height: f32,
    /// Parametric flight friction & acceleration (derived from profile data, zero `GameFamily` match).
    flight_friction: f32,
    flight_accelerate: f32,
    pub bob_phase: f32,
    /// Accessibility view-bob multiplier (`0.0..=1.5`, default `1.0`).
    pub bob_scale: f32,
    pub weapon_kick: f32,
    pub punch_pitch: f32,
    /// Authentic `V_CalcRoll` strafe camera roll angle in degrees.
    pub view_roll: f32,
    /// Smooth stair-step camera offset (`CG_StepOffset`, decays toward 0).
    pub step_smooth_offset: f32,
    pub prev_step_smooth_offset: f32,
    pub fire_cooldown: f32,
    /// Authentic Q1 `attack_finished = time + 0.2` post-release lockout for `0.10s` rapid weapons.
    pub q1_held_release_cooldown: f32,
    pub fire_anim_timer: f32,
    pub fire_anim_duration: f32,
    /// Monotonic shot counter for per-shot Q1 `.mdl` frame cycling.
    pub shot_counter: u32,
    /// Q3 spinning barrel coast-down timer.
    pub barrel_spin_timer: f32,
    /// Weapon raise/lower switch animation timer.
    pub weapon_switch_timer: f32,
    pub weapon_switch_duration: f32,
    pub pending_weapon_slot: Option<usize>,
    /// When true (Q2 base weapons driven by 10Hz `p_weapon.c:Weapon_Generic`), the Q2 frame
    /// machine is the single authority for firing cadence, fire frames, and weapon switching.
    pub q2_frame_driven_switch: bool,
    /// Authentic Quake 3 `pm->ps->weaponstate` (`bg_pmove.c:1469-1706`).
    pub q3_weapon_state: Q3WeaponState,
    /// Elapsed seconds in the current Q3 torso/hand animation.
    pub q3_torso_anim_time: f32,
    pub step_timer: f32,
    pub active_weapon_slot: usize,
    /// Authentic 0..3 waterlevel (`0 = dry`, `1 = feet`, `2 = waist`, `3 = eyes`).
    pub waterlevel: u8,
    /// True when contacting a `CONTENTS_LADDER` brush.
    pub on_ladder: bool,
    /// `PMF_TIME_KNOCKBACK` timer (suppresses ground friction & uses air_accel on blast knockback).
    pub knockback_timer: f32,
    /// `PMF_TIME_LAND` timer (brief landing pause after heavy fall).
    pub land_timer: f32,
    /// Prevents auto-pogo on held Jump unless `auto_jump` is enabled.
    jump_held: bool,
    pub auto_jump: bool,
    /// Landing impact speed (> 0 on the tick the player transitions airborne -> ground).
    pub landed_impact_speed: f32,
    /// Water transition on the current tick: +1 entered water, -1 exited water, 0 none.
    pub water_transition: i8,
    /// True on the tick the player enters a waterjump vault.
    pub water_jumped: bool,
    /// Persistent `FL_WATERJUMP` / `PMF_TIME_WATERJUMP` vault timer.
    pub waterjump_time: f32,
    pub waterjump_dir: [f32; 2],
    was_in_water: bool,
    was_in_any_liquid: bool,
    air_fall_speed: f32,
    /// Q2 Rerelease N64 physics toggle (`pm_config.n64_physics` for `q64/*` SP/coop maps).
    pub n64_physics: bool,
    /// Q1 Hipnotic Wetsuit active flag (`1.25x` swim speed at wl=2, `1.5x` at wl=3).
    pub wetsuit_active: bool,
    /// Surface flags of the currently occupied ground brush (`Q3_SURF_NODAMAGE`, `METALSTEPS`, `NOSTEPS`, etc.).
    pub ground_surface_flags: u32,
    /// Q2 Rerelease `PMF_TIME_TRICK` (`64ms`) double-jump window on upward landing.
    pub trick_jump_timer: f32,
    /// Monotonic simulation clock in seconds (`V_CalcBob`, Q3 step/duck/land/zoom timing).
    pub sim_time: f32,
    /// Grappling hook ruleset variant (`Auto` resolves per family).
    pub grapple_style: GrappleStyle,
    /// Elapsed flight time of the active grappling hook.
    pub hook_flight_time: f32,
    /// True when Q2 CTF grapple transitioned to `CTF_GRAPPLE_STATE_HANG` (`vlen < 64`).
    pub hook_hanging: bool,
    /// Seconds elapsed since the hook was last released.
    pub hook_release_time: f32,
    /// Q1 Rogue `GrappleReset` `0.25s` refire cooldown.
    pub hook_cooldown: f32,
    /// Authentic grapple sound effects queued for playback by the host/renderer.
    pub hook_sound_queue: Vec<&'static str>,
    /// Q2 CTF `TE_GRAPPLE_CABLE` visibility (`false` when hanging `< 64u`).
    pub hook_cable_visible: bool,
    /// Q2 CTF `FL_NO_KNOCKBACK` while hanging.
    pub hook_no_knockback: bool,
    /// Q1 `PlayerJump` underwater swim-stroke sound (`misc/water1.wav` / `misc/water2.wav` every 1.0s).
    pub swim_stroke_sound: Option<&'static str>,
    swim_stroke_timer: f32,
    swim_stroke_toggle: bool,
    /// Q3A `+zoom` / `-zoom` state (`ZOOM_TIME = 150ms`, `zoom_fov = 22.5`).
    pub zoomed: bool,
    pub zoom_fov: f32,
    zoom_time: f32,
    /// Death camera state.
    pub is_dead: bool,
    /// Directional damage view kick.
    pub dmg_roll: f32,
    pub dmg_pitch: f32,
    pub dmg_time: f32,
    /// WinQuake `oldz` linear stair-smoothing state (`80 u/s`, max `12u`).
    q1_old_z: f32,
    /// Q3A linear step smoothing (`STEP_TIME = 200ms`, `MAX_STEP_CHANGE = 32`).
    q3_step_change: f32,
    q3_step_time: f32,
    /// Q3A smooth crouch viewheight (`DUCK_TIME = 100ms`).
    q3_duck_change: f32,
    q3_duck_time: f32,
    prev_view_height: f32,
    /// Q3A landing camera dip (`LAND_DEFLECT_TIME = 150ms`, `LAND_RETURN_TIME = 300ms`).
    q3_land_change: f32,
    q3_land_time: f32,
    /// Q3A view bob/run pitch and roll contributions (`cg_view.c:366-394`).
    pub q3_bob_pitch: f32,
    pub q3_bob_roll: f32,
    q3_bob_cycle: u32,
    q3_bob_frac_sin: f32,
    /// Last computed Q1/QW `V_CalcBob` value (frozen mid-air in QW per `QW/client/view.c:120-121`).
    last_q1_bob: f32,
    /// Q2 `SV_CalcViewOffset` bob cycle state (`quake-2/game/p_view.c:270-316, 1014-1037`).
    q2_bob_time: f32,
    q2_bob_cycle: u32,
    q2_bob_frac_sin: f32,
    q2_bob_pitch: f32,
    q2_bob_roll: f32,
    /// True when the active session is deathmatch (gates SP-only N64 crouch hint).
    pub is_deathmatch: bool,
    /// Q2 64 SP crouch press counter & `10s` cooldown (`rerelease/p_client.cpp:3164-3173`).
    pub n64_crouch_warn_times: u8,
    pub n64_crouch_warning_until: f32,
    prev_crouch_held: bool,
    /// Queued centerprint localization key/message emitted by controller rules (e.g. `"$g_n64_crouching"`).
    pub pending_centerprint: Option<String>,
}

fn flight_params_for_profile(profile: &MoveProfile) -> (f32, f32) {
    if profile.gravity_midpoint_split {
        // Q3 `pm_flightfriction = 3.0`, `pm_flyaccelerate = 8.0`.
        (3.0, 8.0)
    } else if profile.ground_friction >= 6.0 {
        // Q2 `PM_FlyMove`: `1.5 * pm_friction` (`9.0`), `accel = 10.0`.
        (profile.ground_friction * 1.5, profile.ground_accelerate)
    } else {
        // Q1 direct fly (`0.0` friction => instant target wish velocity).
        (0.0, 0.0)
    }
}

fn infer_variant_from_profile(profile: &MoveProfile) -> MoveVariant {
    if profile.input_scale_mode == InputScaleMode::CmdScale3D
        || profile.gravity_midpoint_split
        || profile.snap_velocity_int
    {
        MoveVariant::Q3Arena
    } else if profile.trace_shape == CharacterTraceShape::PreExpandedHull {
        if profile.water_accel_mode == quake_engine::contracts::WaterAccelMode::DotProduct {
            MoveVariant::QuakeWorld
        } else {
            MoveVariant::NetQuake
        }
    } else if profile.crouch_gate == CrouchGate::Disabled {
        MoveVariant::Q2N64
    } else if profile.quantize_position.is_none() {
        MoveVariant::Q2Rerelease
    } else {
        MoveVariant::Q2Classic
    }
}

fn infer_family_from_profile(profile: &MoveProfile) -> (GameFamily, bool) {
    let v = infer_variant_from_profile(profile);
    (v.family(), v.is_quakeworld())
}

impl PlayerController {
    /// Classic Q2 profile with `PM_GoodPosition` eighth-grid unstick and `1/8` position quantization.
    pub fn q2_classic_profile() -> MoveProfile {
        let mut p = MoveProfile::q2_classic();
        p.nudge_eighth_grid = true;
        p
    }

    /// Q2 KEX Rerelease profile with waist-deep grounded wading (`WadingRule::GroundWadeAtWaist`),
    /// `64ms` `trick_jump_ms`, `18u` downward stair snap, and perpendicular KEX ladder strafing.
    pub fn q2_rerelease_profile() -> MoveProfile {
        let mut p = MoveProfile::q2_rerelease();
        p.wading_rule = WadingRule::GroundWadeAtWaist;
        p
    }

    pub fn new(family: GameFamily, origin: [f32; 3], yaw: f32) -> Self {
        let profile = default_profile_for_movement(family, false);
        let mut p = Self::with_profile(profile, EntityId(1), origin, yaw);
        p.custom_profile = false;
        p.spec = PlayerHullSpec::for_movement(family, false);
        p.weapon_switch_duration = p.spec.weapon_switch_duration;
        p.synced_spec_key = (family, false);
        p
    }

    pub fn with_movement(family: GameFamily, quakeworld: bool, origin: [f32; 3], yaw: f32) -> Self {
        if !quakeworld {
            return Self::new(family, origin, yaw);
        }
        let profile = default_profile_for_movement(family, true);
        let mut p = Self::with_profile(profile, EntityId(1), origin, yaw);
        p.custom_profile = false;
        p.spec = PlayerHullSpec::for_movement(family, true);
        p.weapon_switch_duration = p.spec.weapon_switch_duration;
        p.synced_spec_key = (family, true);
        p
    }

    /// Construct a player controller from a dedicated [`MoveVariant`].
    pub fn with_variant(variant: MoveVariant, origin: [f32; 3], yaw: f32) -> Self {
        let mut p = match variant {
            MoveVariant::NetQuake => Self::new(GameFamily::Q1, origin, yaw),
            MoveVariant::QuakeWorld => Self::with_movement(GameFamily::Q1, true, origin, yaw),
            MoveVariant::Q2Classic => Self::new(GameFamily::Q2, origin, yaw),
            MoveVariant::Q3Arena => Self::new(GameFamily::Q3, origin, yaw),
            MoveVariant::Q2Rerelease | MoveVariant::Q2N64 => {
                Self::with_profile(variant.move_profile(), EntityId(1), origin, yaw)
            }
        };
        p.custom_profile = true;
        p.move_variant = variant;
        p.n64_physics = variant == MoveVariant::Q2N64;
        p.synced_n64_physics = p.n64_physics;
        p.spec.weapon_switch_duration = variant.weapon_switch_duration();
        p.weapon_switch_duration = p.spec.weapon_switch_duration;
        p
    }

    /// Switch the active [`MoveVariant`] at runtime (updating `spec`, `move_profile`, `n64_physics`,
    /// `weapon_switch_duration`, and tick cadence atomically).
    pub fn set_move_variant(&mut self, variant: MoveVariant) {
        self.set_move_profile(variant.move_profile());
        self.move_variant = variant;
        self.n64_physics = variant == MoveVariant::Q2N64;
        self.synced_n64_physics = self.n64_physics;
        self.spec.weapon_switch_duration = variant.weapon_switch_duration();
        self.weapon_switch_duration = self.spec.weapon_switch_duration;
    }

    /// Construct a player controller directly from any pure-data [`MoveProfile`] and [`EntityId`],
    /// allowing multiple concurrent actors with distinct profiles to step in the same world.
    pub fn with_profile(
        profile: MoveProfile,
        entity_id: EntityId,
        origin: [f32; 3],
        yaw: f32,
    ) -> Self {
        let (family, quakeworld) = infer_family_from_profile(&profile);
        Self::build_internal(profile, family, quakeworld, true, entity_id, origin, yaw)
    }

    /// Replace the active [`MoveProfile`] at runtime (synchronizing hull spec & posture bounds).
    pub fn set_move_profile(&mut self, profile: MoveProfile) {
        let variant = infer_variant_from_profile(&profile);
        let (family, qw) = (variant.family(), variant.is_quakeworld());
        self.move_variant = variant;
        self.move_profile = profile;
        self.custom_profile = true;
        self.n64_physics = variant == MoveVariant::Q2N64;
        self.synced_n64_physics = self.n64_physics;
        self.spec = PlayerHullSpec::from_move_profile(&profile, family, qw);
        self.weapon_switch_duration = self.spec.weapon_switch_duration;
        self.synced_spec_key = (self.spec.family, self.spec.quakeworld);
        let (ff, fa) = flight_params_for_profile(&profile);
        self.flight_friction = ff;
        self.flight_accelerate = fa;
        if profile.crouch_gate == CrouchGate::Disabled {
            self.crouched = false;
        }
        let (mins, maxs, vh) = profile.posture_dimensions(self.crouched);
        self.char_state.mins = mins;
        self.char_state.maxs = maxs;
        self.char_state.view_height = vh;
        self.char_state.crouched = self.crouched;
    }

    fn build_internal(
        profile: MoveProfile,
        family: GameFamily,
        quakeworld: bool,
        custom_profile: bool,
        entity_id: EntityId,
        origin: [f32; 3],
        yaw: f32,
    ) -> Self {
        let default_slot = match family {
            GameFamily::Q2 => 0,                  // Blaster
            GameFamily::Q1 | GameFamily::Q3 => 1, // Q1 Shotgun / Q3 Machinegun
        };
        let move_variant = infer_variant_from_profile(&profile);
        let spec = PlayerHullSpec::from_move_profile(&profile, family, quakeworld);
        let mut char_state =
            CharacterState::new(entity_id, vec3(origin[0], origin[1], origin[2]), &profile);
        char_state.view_angles = vec3(0.0, yaw, 0.0);
        let (flight_friction, flight_accelerate) = flight_params_for_profile(&profile);
        Self {
            origin,
            prev_origin: origin,
            velocity: [0.0; 3],
            yaw,
            pitch: 0.0,
            on_ground: false,
            crouched: false,
            in_water: false,
            liquid: LiquidKind::None,
            eye_liquid: LiquidKind::None,
            hook: HookState::Inactive,
            noclip: false,
            fly: false,
            flight_active: false,
            speed_multiplier: 1.0,
            god: false,
            always_run: true,
            invert_mouse: false,
            sensitivity: 0.08,
            mouse_acceleration: 0.0,
            mouse_smoothing: false,
            prev_mouse_dx: 0.0,
            prev_mouse_dy: 0.0,
            fov: 90.0,
            spec,
            move_variant,
            move_profile: profile,
            entity_id,
            custom_profile,
            synced_spec_key: (family, quakeworld),
            synced_n64_physics: false,
            char_state,
            last_crash_land: CrashLandEvent::None,
            last_step_height: 0.0,
            flight_friction,
            flight_accelerate,
            bob_phase: 0.0,
            bob_scale: 1.0,
            weapon_kick: 0.0,
            punch_pitch: 0.0,
            view_roll: 0.0,
            step_smooth_offset: 0.0,
            prev_step_smooth_offset: 0.0,
            fire_cooldown: 0.0,
            q1_held_release_cooldown: 0.0,
            fire_anim_timer: 0.0,
            fire_anim_duration: 0.25,
            shot_counter: 0,
            barrel_spin_timer: 0.0,
            weapon_switch_timer: 0.0,
            weapon_switch_duration: spec.weapon_switch_duration,
            pending_weapon_slot: None,
            q2_frame_driven_switch: false,
            q3_weapon_state: Q3WeaponState::Ready,
            q3_torso_anim_time: 0.0,
            step_timer: 0.0,
            active_weapon_slot: default_slot,
            waterlevel: 0,
            on_ladder: false,
            knockback_timer: 0.0,
            land_timer: 0.0,
            jump_held: false,
            auto_jump: false,
            landed_impact_speed: 0.0,
            water_transition: 0,
            water_jumped: false,
            waterjump_time: 0.0,
            waterjump_dir: [0.0, 0.0],
            was_in_water: false,
            was_in_any_liquid: false,
            air_fall_speed: 0.0,
            n64_physics: false,
            wetsuit_active: false,
            ground_surface_flags: 0,
            trick_jump_timer: 0.0,
            sim_time: 0.0,
            grapple_style: GrappleStyle::Auto,
            hook_flight_time: 0.0,
            hook_hanging: false,
            hook_release_time: 10.0,
            hook_cooldown: 0.0,
            hook_sound_queue: Vec::new(),
            hook_cable_visible: false,
            hook_no_knockback: false,
            swim_stroke_sound: None,
            swim_stroke_timer: 0.0,
            swim_stroke_toggle: false,
            zoomed: false,
            zoom_fov: 22.5,
            zoom_time: -10.0,
            is_dead: false,
            dmg_roll: 0.0,
            dmg_pitch: 0.0,
            dmg_time: 0.0,
            q1_old_z: origin[2],
            q3_step_change: 0.0,
            q3_step_time: -10.0,
            q3_duck_change: 0.0,
            q3_duck_time: -10.0,
            prev_view_height: spec.view_height,
            q3_land_change: 0.0,
            q3_land_time: -10.0,
            q3_bob_pitch: 0.0,
            q3_bob_roll: 0.0,
            q3_bob_cycle: 0,
            q3_bob_frac_sin: 0.0,
            last_q1_bob: 0.0,
            q2_bob_time: 0.0,
            q2_bob_cycle: 0,
            q2_bob_frac_sin: 0.0,
            q2_bob_pitch: 0.0,
            q2_bob_roll: 0.0,
            is_deathmatch: false,
            n64_crouch_warn_times: 0,
            n64_crouch_warning_until: 0.0,
            prev_crouch_held: false,
            pending_centerprint: None,
        }
    }

    /// Authentic fixed player movement timestep for this controller's active [`MoveVariant`]:
    /// Q1/QW = 72 Hz, Q2 Classic = 90 Hz (`cl_maxfps 90`), Q2 Rerelease / N64 = 40 Hz (`0.025s`), Q3 = 125 Hz.
    pub fn active_tick_dt(&self) -> f32 {
        Self::authentic_tick_dt(self.move_variant)
    }

    /// Authentic fixed player movement timestep per [`MoveVariant`]:
    /// - `NetQuake` / `QuakeWorld`: `72 Hz` (`1/72 s`)
    /// - `Q2Classic`: `90 Hz` (`1/90 s`, `cl_maxfps 90`)
    /// - `Q2Rerelease` / `Q2N64`: `40 Hz` (`0.025 s`)
    /// - `Q3Arena`: `125 Hz` (`0.008 s`)
    pub fn authentic_tick_dt(variant: MoveVariant) -> f32 {
        variant.tick_dt()
    }

    /// Begin a weapon switch matching original per-game source rules.
    pub fn request_weapon_switch(&mut self, slot: usize) {
        if slot == self.active_weapon_slot && self.pending_weapon_slot.is_none() {
            return;
        }
        if self.spec.family == GameFamily::Q1 {
            if self.fire_cooldown <= 0.0 {
                self.active_weapon_slot = slot;
                self.pending_weapon_slot = None;
                self.weapon_switch_timer = 0.0;
                self.fire_anim_timer = 0.0;
            } else {
                self.pending_weapon_slot = Some(slot);
            }
            return;
        }
        if self.q2_frame_driven_switch || self.spec.family == GameFamily::Q3 {
            self.pending_weapon_slot = Some(slot);
            return;
        }
        let dur = self.spec.weapon_switch_duration;
        if dur <= 0.0 {
            self.active_weapon_slot = slot;
            self.pending_weapon_slot = None;
            self.weapon_switch_timer = 0.0;
            return;
        }
        self.pending_weapon_slot = Some(slot);
        self.weapon_switch_duration = dur;
        if self.weapon_switch_timer <= 0.0 {
            self.weapon_switch_timer = dur;
        }
    }

    /// Vertical weapon viewmodel offset (`0.0` raised, `1.0` lowered during switch).
    pub fn weapon_switch_drop(&self) -> f32 {
        let dur = self.weapon_switch_duration.max(0.01);
        let half = dur * 0.5;
        if self.weapon_switch_timer <= 0.0 {
            0.0
        } else if self.weapon_switch_timer > half {
            ((dur - self.weapon_switch_timer) / half).clamp(0.0, 1.0)
        } else {
            (self.weapon_switch_timer / half).clamp(0.0, 1.0)
        }
    }

    /// Resolve active grappling-hook ruleset (`Auto` -> family default).
    pub fn effective_grapple_style(&self) -> GrappleStyle {
        match self.grapple_style {
            GrappleStyle::Auto => match self.spec.family {
                GameFamily::Q1 if self.spec.quakeworld => GrappleStyle::Q1Ctf,
                GameFamily::Q1 => GrappleStyle::Q1Rogue,
                GameFamily::Q2 => GrappleStyle::Q2Ctf,
                GameFamily::Q3 => GrappleStyle::Q3Ctf,
            },
            explicit => explicit,
        }
    }

    /// True when the player's grappling hook state suppresses falling damage.
    pub fn suppresses_fall_damage(&self) -> bool {
        match self.effective_grapple_style() {
            GrappleStyle::Q2Ctf => {
                matches!(self.hook, HookState::Latched { .. }) || self.hook_release_time <= 0.2
            }
            _ => false,
        }
    }

    /// Launch or release the grappling hook along the player's current aim vector.
    pub fn fire_hook(&mut self) {
        let style = self.effective_grapple_style();
        if style == GrappleStyle::Q1Rogue && self.hook_cooldown > 0.0 {
            return;
        }
        let yaw_rad = self.yaw.to_radians();
        let pitch_rad = self.pitch.to_radians();
        let forward = [
            yaw_rad.cos() * pitch_rad.cos(),
            yaw_rad.sin() * pitch_rad.cos(),
            -pitch_rad.sin(),
        ];
        let right = [yaw_rad.sin(), -yaw_rad.cos(), 0.0];
        let view_h = if self.crouched {
            self.spec.crouch_view_height
        } else {
            self.spec.view_height
        };
        let (spawn_origin, speed) = match style {
            GrappleStyle::Q1Ctf => {
                self.hook_sound_queue.push("weapons/chain1.wav");
                (
                    [
                        self.origin[0] + forward[0] * 16.0,
                        self.origin[1] + forward[1] * 16.0,
                        self.origin[2] + forward[2] * 16.0 + 16.0,
                    ],
                    800.0,
                )
            }
            GrappleStyle::Q1Rogue => {
                self.punch_pitch = self.punch_pitch.min(-2.0);
                self.hook_sound_queue.push("weapons/chain1.wav");
                (
                    [
                        self.origin[0] + forward[0] * 16.0,
                        self.origin[1] + forward[1] * 16.0,
                        self.origin[2] + forward[2] * 16.0 + 16.0,
                    ],
                    800.0,
                )
            }
            GrappleStyle::Q2Ctf => {
                self.hook_sound_queue.push("weapons/grapple/grfire.wav");
                self.hook_sound_queue.push("weapons/grapple/grfly.wav");
                (
                    [
                        self.origin[0] + forward[0] * 24.0 + right[0] * 8.0,
                        self.origin[1] + forward[1] * 24.0 + right[1] * 8.0,
                        self.origin[2] + forward[2] * 24.0 + (view_h - 6.0),
                    ],
                    650.0,
                )
            }
            GrappleStyle::Q3Ctf | GrappleStyle::Auto => {
                let eye = self.eye_origin();
                (
                    [
                        eye[0] + forward[0] * 16.0,
                        eye[1] + forward[1] * 16.0,
                        eye[2] + forward[2] * 16.0,
                    ],
                    800.0,
                )
            }
        };
        self.hook_flight_time = 0.0;
        self.hook_hanging = false;
        self.hook_cable_visible = true;
        self.hook_no_knockback = false;
        self.hook = HookState::Flying {
            origin: spawn_origin,
            velocity: [forward[0] * speed, forward[1] * speed, forward[2] * speed],
        };
    }

    pub fn release_hook(&mut self) {
        let was_active = !matches!(self.hook, HookState::Inactive);
        let style = self.effective_grapple_style();
        self.hook = HookState::Inactive;
        self.hook_flight_time = 0.0;
        self.hook_hanging = false;
        self.hook_cable_visible = false;
        self.hook_no_knockback = false;
        if was_active {
            self.hook_release_time = 0.0;
            match style {
                GrappleStyle::Q1Rogue => {
                    self.hook_cooldown = 0.25;
                    self.fire_cooldown = self.fire_cooldown.max(0.25);
                }
                GrappleStyle::Q2Ctf => {
                    self.hook_sound_queue.push("weapons/grapple/grreset.wav");
                }
                _ => {}
            }
        }
    }

    /// True if currently standing on a `SURF_NODAMAGE` surface (suppresses fall damage & crunch).
    pub fn ground_no_damage(&self) -> bool {
        (self.ground_surface_flags & Q3_SURF_NODAMAGE) != 0
    }

    /// True if currently standing on a `SURF_NOSTEPS` surface (silences footsteps).
    pub fn ground_no_steps(&self) -> bool {
        (self.ground_surface_flags & Q3_SURF_NOSTEPS) != 0
    }

    /// Effective horizontal FOV in degrees (Q3 clamps `[1, 160]` and lerps smoothly over `150ms` for `+zoom`).
    pub fn effective_fov_x(&self) -> f32 {
        if self.spec.family != GameFamily::Q3 {
            return self.fov;
        }
        const ZOOM_TIME: f32 = 0.15;
        let base_fov = self.fov.clamp(1.0, 160.0);
        let z_fov = self.zoom_fov.clamp(1.0, 160.0);
        let f = ((self.sim_time - self.zoom_time) / ZOOM_TIME).clamp(0.0, 1.0);
        if self.zoomed {
            base_fov + f * (z_fov - base_fov)
        } else if self.zoom_time >= 0.0 && f < 1.0 {
            z_fov + f * (base_fov - z_fov)
        } else {
            base_fov
        }
    }

    /// Effective `(fov_x, fov_y)` in degrees including exact Q3A underwater FOV warp.
    pub fn effective_fov_xy(&self, aspect: f32) -> (f32, f32) {
        let mut fov_x = self.effective_fov_x();
        let asp = aspect.max(0.1);
        let half_x_tan = (fov_x.to_radians() * 0.5).tan().max(1e-4);
        let mut fov_y = (1.0 / (asp / half_x_tan)).atan().to_degrees() * 2.0;
        if self.spec.family == GameFamily::Q3 && self.eye_liquid.is_liquid() {
            let phase = self.sim_time * 0.4 * std::f32::consts::TAU;
            let v = 1.0 * phase.sin();
            fov_x += v;
            fov_y -= v;
        }
        (fov_x, fov_y)
    }

    /// Exact Q3A `cg.zoomSensitivity = fov_y / 75.0` when zoomed (`cg_view.c:538-542`).
    pub fn zoom_sensitivity_scale(&self, aspect: f32) -> f32 {
        if self.spec.family == GameFamily::Q3 && self.zoomed {
            let (_fx, fy) = self.effective_fov_xy(aspect);
            fy / 75.0
        } else {
            1.0
        }
    }

    /// Exact WinQuake / QW `V_CalcBob` (`WinQuake/view.c:110-136`).
    pub fn calc_q1_bob(&self) -> f32 {
        const CL_BOB: f32 = 0.02;
        const CL_BOBCYCLE: f32 = 0.6;
        const CL_BOBUP: f32 = 0.5;
        let speed_xy =
            (self.velocity[0] * self.velocity[0] + self.velocity[1] * self.velocity[1]).sqrt();
        let mut cycle = (self.sim_time % CL_BOBCYCLE) / CL_BOBCYCLE;
        if cycle < CL_BOBUP {
            cycle = std::f32::consts::PI * cycle / CL_BOBUP;
        } else {
            cycle =
                std::f32::consts::PI + std::f32::consts::PI * (cycle - CL_BOBUP) / (1.0 - CL_BOBUP);
        }
        let bob = speed_xy * CL_BOB;
        let bob = (bob * 0.3 + bob * 0.7 * cycle.sin()).clamp(-7.0, 4.0);
        bob * self.bob_scale
    }

    fn q3_view_z_offset(&self) -> f32 {
        let mut dz = 0.0f32;
        let duck_dt = self.sim_time - self.q3_duck_time;
        if (0.0..0.1).contains(&duck_dt) {
            dz -= self.q3_duck_change * (0.1 - duck_dt) / 0.1;
        }
        let land_dt = self.sim_time - self.q3_land_time;
        if (0.0..0.15).contains(&land_dt) {
            dz += self.q3_land_change * (land_dt / 0.15);
        } else if (0.15..0.45).contains(&land_dt) {
            dz += self.q3_land_change * (1.0 - (land_dt - 0.15) / 0.30);
        }
        dz
    }

    /// Apply directional camera damage kick:
    /// - Q1/QW `V_ParseDamage` (`WinQuake/view.c:365-380`): `count = max(10, 0.5*blood + 0.5*armor)`, `0.6` kick over `0.5s`.
    /// - Q2 `P_DamageFeedback` (`quake-2/game/p_view.c:71-145`): `DAMAGE_TIME = 0.3s`.
    /// - Q3A `CG_DamageFeedback` (`cg_playerstate.c:91-155`): `DAMAGE_TIME = 500ms`, `kick = clamp(dmg, 5, 10)`.
    pub fn apply_damage_kick(
        &mut self,
        damage: f32,
        armor_damage: f32,
        attacker_origin: Option<[f32; 3]>,
    ) {
        let yaw_rad = self.yaw.to_radians();
        let pitch_rad = self.pitch.to_radians();
        let forward = [
            yaw_rad.cos() * pitch_rad.cos(),
            yaw_rad.sin() * pitch_rad.cos(),
            -pitch_rad.sin(),
        ];
        let right = [yaw_rad.sin(), -yaw_rad.cos(), 0.0];
        let (side_r, side_f) = if let Some(src) = attacker_origin {
            let dx = src[0] - self.origin[0];
            let dy = src[1] - self.origin[1];
            let dz = src[2] - self.origin[2];
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            if len > 1e-3 {
                let dir = [dx / len, dy / len, dz / len];
                (
                    dir[0] * right[0] + dir[1] * right[1] + dir[2] * right[2],
                    dir[0] * forward[0] + dir[1] * forward[1] + dir[2] * forward[2],
                )
            } else {
                (0.0, -1.0)
            }
        } else {
            (0.0, -1.0)
        };
        match self.spec.family {
            GameFamily::Q1 => {
                let count = (damage * 0.5 + armor_damage * 0.5).max(10.0);
                self.dmg_roll = count * side_r * 0.6;
                self.dmg_pitch = count * side_f * 0.6;
                self.dmg_time = 0.5;
            }
            GameFamily::Q3 => {
                let kick = (damage + armor_damage).clamp(5.0, 10.0);
                self.dmg_pitch = side_f * kick;
                self.dmg_roll = side_r * kick;
                self.dmg_time = 0.5;
            }
            GameFamily::Q2 => {
                let kick = (damage * 0.5).clamp(2.0, 10.0);
                self.dmg_roll = side_r * kick * 0.5;
                self.dmg_pitch = side_f * kick * 0.5;
                self.dmg_time = 0.3;
            }
        }
    }

    fn active_damage_kick_angles(&self) -> (f32, f32) {
        if self.dmg_time <= 0.0 {
            return (0.0, 0.0);
        }
        match self.spec.family {
            GameFamily::Q3 => {
                let elapsed = (0.5 - self.dmg_time).max(0.0);
                let ratio = if elapsed < 0.1 {
                    elapsed / 0.1
                } else {
                    (1.0 - (elapsed - 0.1) / 0.4).max(0.0)
                };
                (ratio * self.dmg_pitch, ratio * self.dmg_roll)
            }
            GameFamily::Q1 => {
                let ratio = (self.dmg_time / 0.5).clamp(0.0, 1.0);
                (ratio * self.dmg_pitch, ratio * self.dmg_roll)
            }
            GameFamily::Q2 => {
                let ratio = (self.dmg_time / 0.3).clamp(0.0, 1.0);
                (ratio * self.dmg_pitch, ratio * self.dmg_roll)
            }
        }
    }

    /// Interpolated eye position between `prev_origin` and `origin` for smooth unlocked FPS.
    pub fn interpolated_eye_origin(&self, alpha: f32) -> [f32; 3] {
        let a = alpha.clamp(0.0, 1.0);
        let ix = self.prev_origin[0] + (self.origin[0] - self.prev_origin[0]) * a;
        let iy = self.prev_origin[1] + (self.origin[1] - self.prev_origin[1]) * a;
        let iz = self.prev_origin[2] + (self.origin[2] - self.prev_origin[2]) * a;
        if self.is_dead {
            let dead_z = match self.spec.family {
                GameFamily::Q1 if self.spec.quakeworld => -16.0, // QW/client/view.c:903 PF_DEAD
                GameFamily::Q1 => -8.0,                          // WinQuake dead viewheight
                GameFamily::Q2 => -2.0,                          // quake-2/game/p_client.c:559
                GameFamily::Q3 => -16.0,                         // bg_public.h:47 DEAD_VIEWHEIGHT
            };
            return [ix, iy, iz + dead_z];
        }
        let speed =
            (self.velocity[0] * self.velocity[0] + self.velocity[1] * self.velocity[1]).sqrt();
        let bob = if self.noclip {
            0.0
        } else {
            match self.spec.family {
                GameFamily::Q1 => {
                    if self.spec.quakeworld {
                        if self.on_ground {
                            self.calc_q1_bob()
                        } else {
                            // QW/client/view.c:120-121: airborne freezes last bob (never snaps to 0).
                            self.last_q1_bob
                        }
                    } else {
                        // WinQuake/view.c:112-136: NQ computes V_CalcBob continuously even mid-air.
                        self.calc_q1_bob()
                    }
                }
                GameFamily::Q2 => {
                    if self.on_ground {
                        (self.q2_bob_frac_sin * speed * 0.005).min(6.0) * self.bob_scale
                    } else {
                        0.0
                    }
                }
                GameFamily::Q3 => {
                    if self.on_ground {
                        (self.q3_bob_frac_sin * speed * 0.005).min(6.0) * self.bob_scale
                    } else {
                        0.0
                    }
                }
            }
        };
        let (_, _, eye_z) = self.move_profile.posture_dimensions(self.crouched);
        let extra_z = if self.spec.family == GameFamily::Q3 {
            self.q3_view_z_offset()
        } else {
            0.0
        };
        let smooth_step = self.prev_step_smooth_offset
            + (self.step_smooth_offset - self.prev_step_smooth_offset) * a;
        [ix, iy, iz + eye_z + bob + smooth_step + extra_z]
    }

    /// Apply instantaneous velocity knockback (explosions / rocket jumping / Q3 `PMF_TIME_KNOCKBACK`).
    pub fn apply_knockback(&mut self, impulse: [f32; 3]) {
        self.velocity[0] += impulse[0];
        self.velocity[1] += impulse[1];
        self.velocity[2] += impulse[2];
        let mag =
            (impulse[0] * impulse[0] + impulse[1] * impulse[1] + impulse[2] * impulse[2]).sqrt();
        // Q3 `g_combat.c:920`: `if (!targ->client->ps.pm_time)` — never overwrite an active timer.
        if self.move_profile.gravity_midpoint_split && mag > 0.0 && self.knockback_timer <= 0.0 {
            let t = (mag * 0.0004).clamp(0.05, 0.20);
            self.knockback_timer = t;
        }
        if impulse[2] > 20.0 {
            self.on_ground = false;
        }
    }

    /// Trigger weapon recoil kick, camera pitch punch, and source-accurate fire timing.
    pub fn notify_weapon_fired(&mut self, cooldown: f32, kick_pitch: f32) {
        if self.q2_frame_driven_switch {
            self.fire_cooldown = 0.0;
            self.fire_anim_duration = 0.12;
            self.fire_anim_timer = 0.12;
        } else if self.spec.family == GameFamily::Q3 {
            self.fire_cooldown = self.fire_cooldown.max(0.0) + cooldown;
            self.fire_anim_duration = 0.40;
            self.fire_anim_timer = 0.40;
            self.q3_weapon_state = Q3WeaponState::Firing;
            self.q3_torso_anim_time = 0.0;
        } else if self.spec.family == GameFamily::Q1 {
            self.fire_cooldown = self.fire_cooldown.max(0.0) + cooldown;
            self.q1_held_release_cooldown = if cooldown <= 0.105 { 0.20 } else { 0.0 };
            self.fire_anim_duration = if cooldown >= 0.45 {
                cooldown.max(0.60)
            } else {
                0.12
            };
            self.fire_anim_timer = self.fire_anim_duration;
        } else {
            self.fire_cooldown = self.fire_cooldown.max(0.0) + cooldown;
            self.fire_anim_duration = cooldown.max(0.12);
            self.fire_anim_timer = self.fire_anim_duration;
        }
        self.shot_counter = self.shot_counter.wrapping_add(1);
        self.barrel_spin_timer = 1.0;
        self.weapon_kick = 1.0;
        // Authentic `weapons.qc` (`self.punchangle_x = -2;`) & `p_weapon.c` (`kick_angles[0] = ...;`):
        // assign temporary view punch rather than accumulating unboundedly across rapid-fire ticks!
        if kick_pitch > 0.0 {
            self.punch_pitch = self.punch_pitch.min(-kick_pitch);
        }
    }

    /// Normalized `[0.0, 1.0)` progress through the active weapon firing animation.
    pub fn fire_anim_progress(&self) -> Option<f32> {
        if self.fire_anim_timer > 0.0 && self.fire_anim_duration > 0.001 {
            Some(1.0 - (self.fire_anim_timer / self.fire_anim_duration).clamp(0.0, 1.0))
        } else {
            None
        }
    }

    /// Elapsed seconds since the current weapon firing animation started.
    pub fn fire_anim_elapsed(&self) -> Option<f32> {
        if self.fire_anim_timer > 0.0 && self.fire_anim_duration > 0.001 {
            Some((self.fire_anim_duration - self.fire_anim_timer).max(0.0))
        } else {
            None
        }
    }

    /// Effective view pitch including weapon recoil kick, damage kick, Q2/Q3 bob/runpitch, and death tilt.
    pub fn view_pitch(&self) -> f32 {
        if self.is_dead {
            return match self.spec.family {
                GameFamily::Q2 | GameFamily::Q3 => -15.0,
                GameFamily::Q1 => self.pitch.clamp(-89.0, 89.0),
            };
        }
        let (dmg_p, _) = self.active_damage_kick_angles();
        let bob_p = match self.spec.family {
            GameFamily::Q2 => self.q2_bob_pitch * self.bob_scale,
            GameFamily::Q3 => self.q3_bob_pitch * self.bob_scale,
            GameFamily::Q1 => 0.0,
        };
        (self.pitch + self.punch_pitch + dmg_p + bob_p).clamp(-89.0, 89.0)
    }

    /// Effective camera strafe roll angle (`V_CalcRoll` / Q2 & Q3 runroll + bobroll + damage kick / death roll).
    pub fn view_roll(&self) -> f32 {
        if self.is_dead {
            return match self.spec.family {
                GameFamily::Q1 => 80.0, // WinQuake/view.c:824, QW/client/view.c:908
                GameFamily::Q2 | GameFamily::Q3 => 40.0, // quake-2/game/p_view.c:241, bg_public.h
            };
        }
        let (_, dmg_r) = self.active_damage_kick_angles();
        match self.spec.family {
            GameFamily::Q3 => self.q3_bob_roll * self.bob_scale + dmg_r,
            GameFamily::Q2 => self.q2_bob_roll * self.bob_scale + dmg_r,
            GameFamily::Q1 => self.view_roll * self.bob_scale + dmg_r,
        }
    }

    /// Explicit locomotion mode derived in priority order (Noclip > Fly > Swimming > Walking).
    pub fn move_mode(&self) -> MoveMode {
        if self.noclip {
            MoveMode::Noclip
        } else if self.fly || self.flight_active {
            MoveMode::Flying
        } else if self.in_water && self.waterjump_time <= 0.0 {
            MoveMode::Swimming
        } else {
            MoveMode::Walking
        }
    }

    /// Active upper AABB extent derived directly from `self.move_profile`.
    pub fn active_maxs(&self) -> [f32; 3] {
        let (_, maxs, _) = self.move_profile.posture_dimensions(self.crouched);
        [maxs.x, maxs.y, maxs.z]
    }

    /// Eye position in world space (including crouch drop, stair smoothing, and walk bob).
    pub fn eye_origin(&self) -> [f32; 3] {
        self.interpolated_eye_origin(1.0)
    }

    /// Apply accumulated mouse look deltas immediately (once per render frame).
    pub fn apply_mouse_look(&mut self, input: &mut PlayerInputState) {
        let (raw_dx, raw_dy) = input.take_mouse_delta();
        let (dx, dy) = if self.mouse_smoothing {
            let sdx = (raw_dx + self.prev_mouse_dx) * 0.5;
            let sdy = (raw_dy + self.prev_mouse_dy) * 0.5;
            self.prev_mouse_dx = raw_dx;
            self.prev_mouse_dy = raw_dy;
            (sdx, sdy)
        } else {
            self.prev_mouse_dx = 0.0;
            self.prev_mouse_dy = 0.0;
            (raw_dx, raw_dy)
        };
        let accel = self.mouse_acceleration.max(0.0);
        let zoom_scale = self.zoom_sensitivity_scale(4.0 / 3.0);
        let eff_sens = if accel > 1e-4 {
            let rate = (dx * dx + dy * dy).sqrt();
            self.sensitivity * zoom_scale * (1.0 + accel * rate * 0.025)
        } else {
            self.sensitivity * zoom_scale
        };
        let y_sign = if self.invert_mouse { -1.0 } else { 1.0 };
        self.yaw = (self.yaw - dx * eff_sens).rem_euclid(360.0);
        self.pitch = (self.pitch + dy * eff_sens * y_sign).clamp(-89.0, 89.0);
    }

    /// Advance player orientation and physics by `dt` seconds through
    /// `quake_engine::physics::step_character` backed by `collider: &WorldCollider`.
    /// Returns `(fired_weapon, jumped, footstep)`.
    pub fn step(
        &mut self,
        dt: f32,
        input: &mut PlayerInputState,
        collider: &WorldCollider,
    ) -> (bool, bool, bool) {
        if dt <= 0.0 || !dt.is_finite() {
            return (false, false, false);
        }
        let dt = dt.min(0.125);
        self.sim_time += dt;
        self.prev_origin = self.origin;
        self.prev_step_smooth_offset = self.step_smooth_offset;
        self.apply_mouse_look(input);

        // Keep `move_profile` synchronized if legacy host code mutated `self.spec` or `self.n64_physics`.
        if !self.custom_profile {
            let cur_key = (self.spec.family, self.spec.quakeworld);
            if cur_key != self.synced_spec_key {
                let p = default_profile_for_movement(cur_key.0, cur_key.1);
                self.set_move_profile(p);
                self.custom_profile = false;
                self.synced_spec_key = cur_key;
            }
            if self.n64_physics != self.synced_n64_physics {
                let p = if self.n64_physics {
                    MoveProfile::q2_n64()
                } else {
                    default_profile_for_movement(self.spec.family, self.spec.quakeworld)
                };
                self.set_move_profile(p);
                self.custom_profile = false;
                self.synced_n64_physics = self.n64_physics;
            }
        }

        // Q2 64 SP crouch press warning (`rerelease/p_client.cpp:3164-3173`):
        // every 3rd crouch press up to 12 presses (with a 10s cooldown) emits `"$g_n64_crouching"`.
        let crouch_just_pressed = input.crouch && !self.prev_crouch_held;
        self.prev_crouch_held = input.crouch;
        if crouch_just_pressed
            && !self.is_deathmatch
            && (self.move_variant == MoveVariant::Q2N64
                || (self.spec.family == GameFamily::Q2
                    && self.move_profile.crouch_gate == CrouchGate::Disabled))
            && self.n64_crouch_warn_times < 12
            && self.sim_time >= self.n64_crouch_warning_until
        {
            self.n64_crouch_warn_times += 1;
            if self.n64_crouch_warn_times.is_multiple_of(3) {
                self.n64_crouch_warning_until = self.sim_time + 10.0;
                self.pending_centerprint = Some("$g_n64_crouching".to_string());
            }
        }

        // Non-Q3/non-Q2-base fallback weapon switch timer.
        if !self.q2_frame_driven_switch
            && self.spec.family != GameFamily::Q3
            && self.weapon_switch_timer > 0.0
        {
            let prev = self.weapon_switch_timer;
            let swap_at = self.weapon_switch_duration * 0.5;
            self.weapon_switch_timer = (self.weapon_switch_timer - dt).max(0.0);
            if prev > swap_at && self.weapon_switch_timer <= swap_at {
                if let Some(next_slot) = self.pending_weapon_slot.take() {
                    self.active_weapon_slot = next_slot;
                }
            }
        }

        self.hook_cooldown = (self.hook_cooldown - dt).max(0.0);
        self.hook_release_time += dt;
        self.dmg_time = (self.dmg_time - dt).max(0.0);
        self.swim_stroke_sound = None;
        self.swim_stroke_timer = (self.swim_stroke_timer - dt).max(0.0);

        match self.spec.family {
            GameFamily::Q1 => {}
            GameFamily::Q3 => {
                let step_dt = self.sim_time - self.q3_step_time;
                if (0.0..0.2).contains(&step_dt) {
                    self.step_smooth_offset = -self.q3_step_change * (0.2 - step_dt) / 0.2;
                } else {
                    self.step_smooth_offset = 0.0;
                }
            }
            GameFamily::Q2 => {
                // Authentic Q2 `100ms` linear stair glide (`cl_ents.c:1391-1393`): a 16u step smooths
                // over 0.10s (`160 u/s`), scaling proportionally if multiple stairs are stacked quickly.
                let abs_off = self.step_smooth_offset.abs();
                if abs_off > 0.05 {
                    let rate = (abs_off / 0.10).max(160.0);
                    let delta = rate * dt;
                    if delta >= abs_off {
                        self.step_smooth_offset = 0.0;
                    } else {
                        self.step_smooth_offset -= self.step_smooth_offset.signum() * delta;
                    }
                } else {
                    self.step_smooth_offset = 0.0;
                }
            }
        }

        // Keyboard look fallback (arrow keys).
        let key_turn = 140.0 * dt;
        if input.turn_left {
            self.yaw = (self.yaw + key_turn).rem_euclid(360.0);
        }
        if input.turn_right {
            self.yaw = (self.yaw - key_turn).rem_euclid(360.0);
        }
        if input.look_up {
            self.pitch = (self.pitch - key_turn * 0.7).clamp(-89.0, 89.0);
        }
        if input.look_down {
            self.pitch = (self.pitch + key_turn * 0.7).clamp(-89.0, 89.0);
        }

        // Weapon timing & switch state machines.
        self.fire_anim_timer = (self.fire_anim_timer - dt).max(0.0);
        self.barrel_spin_timer = (self.barrel_spin_timer - dt).max(0.0);
        self.weapon_kick = (self.weapon_kick - dt * 5.5).max(0.0);
        if self.spec.family == GameFamily::Q1 {
            let drop = 10.0 * dt;
            if self.punch_pitch.abs() <= drop {
                self.punch_pitch = 0.0;
            } else {
                self.punch_pitch -= self.punch_pitch.signum() * drop;
            }
        } else {
            self.punch_pitch += (-self.punch_pitch) * (dt * 14.0).min(1.0);
        }

        let fired = self.step_weapon_state(dt, input);

        // Advance grappling hook flight & reel-in pull.
        let (grapple_skip_gravity, q3_grapple_air_move) = self.step_grapple(dt, input, collider);

        let fmove = (if input.forward { 1.0 } else { 0.0 }) - (if input.back { 1.0 } else { 0.0 });
        let smove = (if input.right { 1.0 } else { 0.0 }) - (if input.left { 1.0 } else { 0.0 });
        let walk_mode = if self.always_run {
            input.walk
        } else {
            !input.walk
        };

        self.landed_impact_speed = 0.0;
        self.water_jumped = false;
        self.last_crash_land = CrashLandEvent::None;
        self.last_step_height = 0.0;

        // Effective per-step MoveProfile (pure capability data — zero GameFamily physics forks).
        let mut eff_profile = self.move_profile;
        if !self.custom_profile {
            self.spec.apply_overrides(&mut eff_profile);
        }
        eff_profile.max_speed *= self.speed_multiplier;
        if self.wetsuit_active {
            let wetsuit_mult = if self.waterlevel >= 3 {
                1.5
            } else if self.waterlevel == 2 {
                1.25
            } else {
                1.0
            };
            eff_profile.water_speed_scale *= wetsuit_mult;
        }
        if grapple_skip_gravity || q3_grapple_air_move {
            eff_profile.gravity = 0.0;
        }

        let pre_step_z = self.origin[2];
        let mut jumped = false;

        if self.move_mode() == MoveMode::Flying {
            // Parametric free-flight (driven solely by `eff_profile` + `flight_friction`/`flight_accelerate`).
            self.step_flight(dt, fmove, smove, walk_mode, input, &eff_profile, collider);
        } else {
            // Synchronize external state mutations into `CharacterState`.
            let mut st = self.char_state.clone();
            st.entity = self.entity_id;
            st.origin = vec3(self.origin[0], self.origin[1], self.origin[2]);
            st.velocity = vec3(self.velocity[0], self.velocity[1], self.velocity[2]);
            st.view_angles = vec3(self.pitch, self.yaw, 0.0);
            st.on_ground = self.on_ground;
            st.crouched = self.crouched;
            st.on_ladder = self.on_ladder;
            st.water_level = self.waterlevel;
            st.dead = self.is_dead;
            st.noclip = self.noclip;
            st.land_timer_ms = (self.land_timer.max(0.0) * 1000.0).round() as u32;
            st.trick_timer_ms = (self.trick_jump_timer.max(0.0) * 1000.0).round() as u32;
            st.waterjump_timer_ms = (self.waterjump_time.max(0.0) * 1000.0).round() as u32;
            st.waterjump_dir = vec3(
                self.waterjump_dir[0] * eff_profile.water_jump.forward_speed,
                self.waterjump_dir[1] * eff_profile.water_jump.forward_speed,
                0.0,
            );
            st.knockback_timer_ms = (self.knockback_timer.max(0.0) * 1000.0).round() as u32;
            st.jump_held = if self.auto_jump || input.jump_pressed {
                false
            } else {
                self.jump_held
            };

            let want_jump = input.jump || input.jump_pressed;
            let (forward_move, right_move, up_move) = match eff_profile.input_scale_mode {
                InputScaleMode::DirectClamp => {
                    let mag = eff_profile.max_speed * if walk_mode { 0.5 } else { 1.0 };
                    let up = if self.noclip {
                        (if input.jump { mag } else { 0.0 })
                            - (if input.crouch { mag } else { 0.0 })
                    } else {
                        0.0
                    };
                    (fmove * mag, smove * mag, up)
                }
                InputScaleMode::CmdScale3D => {
                    let mag = if walk_mode { 64.0 } else { 127.0 };
                    let up = if self.noclip || self.waterlevel >= 2 {
                        (if input.jump { mag } else { 0.0 })
                            - (if input.crouch { mag } else { 0.0 })
                    } else {
                        0.0
                    };
                    (fmove * mag, smove * mag, up)
                }
            };

            let msec = (dt * 1000.0).round().clamp(1.0, 200.0) as u32;
            let char_input = CharacterInput {
                forward_move,
                right_move,
                up_move,
                view_angles: vec3(self.pitch, self.yaw, 0.0),
                jump: want_jump,
                crouch: input.crouch,
                msec,
            };

            let pre_step_fall_speed = (-st.velocity.z).max(0.0);
            let step_res = step_character(collider, &mut st, &char_input, &eff_profile);

            // Sync all post-step state back from `CharacterState` & `CharacterStepResult`.
            self.origin = [st.origin.x, st.origin.y, st.origin.z];
            self.velocity = [st.velocity.x, st.velocity.y, st.velocity.z];
            self.on_ground = st.on_ground;
            self.crouched = st.crouched;
            self.on_ladder = st.on_ladder;
            self.waterlevel = st.water_level;
            self.jump_held = st.jump_held;
            self.land_timer = st.land_timer_ms as f32 * 0.001;
            self.trick_jump_timer = st.trick_timer_ms as f32 * 0.001;
            self.waterjump_time = st.waterjump_timer_ms as f32 * 0.001;
            if st.waterjump_timer_ms > 0 {
                let dlen = (st.waterjump_dir.x * st.waterjump_dir.x
                    + st.waterjump_dir.y * st.waterjump_dir.y)
                    .sqrt();
                if dlen > 1e-3 {
                    self.waterjump_dir = [st.waterjump_dir.x / dlen, st.waterjump_dir.y / dlen];
                }
            }
            self.knockback_timer = st.knockback_timer_ms as f32 * 0.001;
            self.ground_surface_flags = engine_surface_flags_to_legacy(st.ground_surface_flags);
            self.last_crash_land = step_res.crash_land;
            self.last_step_height = step_res.stepped_height;
            self.water_jumped = step_res.entered_waterjump;
            jumped = step_res.jumped;

            let (_, _, eye_z) = eff_profile.posture_dimensions(self.crouched);
            self.eye_liquid =
                collider.point_liquid([self.origin[0], self.origin[1], self.origin[2] + eye_z]);
            self.liquid = if self.eye_liquid.is_liquid() {
                self.eye_liquid
            } else {
                LiquidKind::from_content_mask(st.water_type)
            };
            self.in_water = match eff_profile.wading_rule {
                WadingRule::SwimAtWaist => self.waterlevel >= 2,
                WadingRule::GroundWadeAtWaist => {
                    self.waterlevel > 2 || (!self.on_ground && self.waterlevel >= 2)
                }
            };

            // Underwater swim-stroke sound cue when holding jump in waist+ liquid on profiles with swim-up buttons.
            if eff_profile.water_jump_button_speeds.is_some()
                && self.waterlevel >= 2
                && input.jump
                && !self.water_jumped
                && self.swim_stroke_timer <= 0.0
            {
                self.swim_stroke_timer = 1.0;
                self.swim_stroke_sound = Some(if self.swim_stroke_toggle {
                    "misc/water2.wav"
                } else {
                    "misc/water1.wav"
                });
                self.swim_stroke_toggle = !self.swim_stroke_toggle;
            }

            // Landing impact & camera dip accounting.
            if step_res.landed {
                if eff_profile.crash_land_enabled {
                    // Q3 `PM_CrashLand` (`bg_pmove.c:949-997`): reset bobCycle and derive impact from
                    // landing-frame pre-impact velocity / `crash_land_delta` (70 u/s / `delta >= 1` threshold).
                    self.bob_phase = 0.0;
                    self.q3_bob_cycle = 0;
                    self.q3_bob_frac_sin = 0.0;
                    let delta_speed = (step_res.crash_land_delta.max(0.0) * 10_000.0).sqrt();
                    let impact_speed = pre_step_fall_speed.max(delta_speed);
                    if !self.ground_no_damage()
                        && (step_res.crash_land_delta >= 1.0 || impact_speed >= 70.0)
                    {
                        self.landed_impact_speed = impact_speed;
                        if impact_speed > 200.0 {
                            self.q3_land_change = if impact_speed > 600.0 {
                                -24.0
                            } else if impact_speed > 400.0 {
                                -16.0
                            } else {
                                -8.0
                            };
                            self.q3_land_time = self.sim_time;
                        }
                    }
                } else {
                    let impact_threshold =
                        if eff_profile.trace_shape == CharacterTraceShape::PreExpandedHull {
                            300.0
                        } else {
                            180.0
                        };
                    if !self.ground_no_damage() && self.air_fall_speed > impact_threshold {
                        self.landed_impact_speed = self.air_fall_speed;
                    }
                    // Q2 `P_FallingDamage` (`quake-2/game/p_view.c:525-564`): heavy fall (`delta > 30`)
                    // deals `MOD_FALLING` damage and triggers `P_DamageFeedback` camera kick.
                    if self.spec.family == GameFamily::Q2 && !self.ground_no_damage() {
                        let fall_v = pre_step_fall_speed.max(self.air_fall_speed);
                        let mut delta = fall_v * fall_v * 0.0001;
                        if self.waterlevel == 3 {
                            delta = 0.0;
                        } else if self.waterlevel == 2 {
                            delta *= 0.25;
                        } else if self.waterlevel == 1 {
                            delta *= 0.5;
                        }
                        if delta > 30.0 {
                            let fall_damage = ((delta - 30.0) * 0.5).max(1.0);
                            self.apply_damage_kick(fall_damage, 0.0, None);
                        }
                    }
                }
                self.air_fall_speed = 0.0;
            } else if !self.on_ground && !self.noclip && self.velocity[2] < 0.0 {
                self.air_fall_speed = self.air_fall_speed.max(-self.velocity[2]);
            } else if self.on_ground || self.noclip || self.in_water {
                self.air_fall_speed = 0.0;
            }

            // Clear edge-latched jump press after consumption or airborne release.
            if jumped || (!self.on_ground && !input.jump) || self.noclip || self.in_water {
                input.jump_pressed = false;
            }

            self.char_state = st;
        }

        // Water enter/exit transitions (Q1 `FL_INWATER` triggers at `waterlevel > 0`; Q2/Q3 at waist).
        if eff_profile.water_friction_min_level >= 2 {
            let in_any_liq = self.waterlevel > 0;
            self.water_transition = if in_any_liq && !self.was_in_any_liquid {
                1
            } else if !in_any_liq && self.was_in_any_liquid {
                -1
            } else {
                0
            };
            self.was_in_any_liquid = in_any_liq;
        } else {
            self.water_transition = if self.in_water && !self.was_in_water {
                1
            } else if !self.in_water && self.was_in_water {
                -1
            } else {
                0
            };
        }
        self.was_in_water = self.in_water;

        // Track smooth crouch viewheight (`DUCK_TIME = 100ms`).
        let (_, _, new_view_h) = eff_profile.posture_dimensions(self.crouched);
        if (new_view_h - self.prev_view_height).abs() > 0.01 {
            if self.spec.family == GameFamily::Q3 {
                self.q3_duck_change = new_view_h - self.prev_view_height;
                self.q3_duck_time = self.sim_time;
            }
            self.prev_view_height = new_view_h;
        }

        // Smooth stair-step camera offset.
        let step_dz = self.origin[2] - pre_step_z;
        match self.spec.family {
            GameFamily::Q1 => {
                if (self.origin[2] - self.q1_old_z).abs() > 32.0 {
                    self.q1_old_z = self.origin[2];
                    self.step_smooth_offset = 0.0;
                } else if self.on_ground && self.origin[2] - self.q1_old_z > 0.0 {
                    self.q1_old_z += dt * 80.0;
                    if self.q1_old_z > self.origin[2] {
                        self.q1_old_z = self.origin[2];
                    }
                    if self.origin[2] - self.q1_old_z > 12.0 {
                        self.q1_old_z = self.origin[2] - 12.0;
                    }
                    self.step_smooth_offset = self.q1_old_z - self.origin[2];
                } else {
                    self.q1_old_z = self.origin[2];
                    self.step_smooth_offset = 0.0;
                }
            }
            GameFamily::Q3 => {
                if self.on_ground && step_dz > 0.0 && step_dz <= 32.0 {
                    let prev_rem = {
                        let dt_s = self.sim_time - self.q3_step_time;
                        if (0.0..0.2).contains(&dt_s) {
                            self.q3_step_change * (0.2 - dt_s) / 0.2
                        } else {
                            0.0
                        }
                    };
                    self.q3_step_change = (prev_rem + step_dz).clamp(-32.0, 32.0);
                    self.q3_step_time = self.sim_time;
                    self.step_smooth_offset = -self.q3_step_change;
                }
            }
            GameFamily::Q2 => {
                if step_dz.abs() > 32.0 {
                    self.step_smooth_offset = 0.0;
                    self.prev_step_smooth_offset = 0.0;
                } else if self.on_ground
                    && !jumped
                    && step_dz.abs() >= 3.0
                    && step_dz.abs() <= eff_profile.step_height + 2.0
                {
                    self.step_smooth_offset =
                        (self.step_smooth_offset - step_dz).clamp(-36.0, 36.0);
                }
            }
        }

        // Authentic view roll & Q1/Q2/Q3 bob/runpitch/runroll.
        let yaw_rad = self.yaw.to_radians();
        let forward_2d = [yaw_rad.cos(), yaw_rad.sin(), 0.0];
        let right_2d = [yaw_rad.sin(), -yaw_rad.cos(), 0.0];
        let fwd_vel = self.velocity[0] * forward_2d[0] + self.velocity[1] * forward_2d[1];
        let side_vel = self.velocity[0] * right_2d[0] + self.velocity[1] * right_2d[1];
        let horiz =
            (self.velocity[0] * self.velocity[0] + self.velocity[1] * self.velocity[1]).sqrt();
        let msec_f = dt * 1000.0;
        let has_move_input = fmove != 0.0 || smove != 0.0;
        match self.spec.family {
            GameFamily::Q1 => {
                let sign = if side_vel < 0.0 { -1.0 } else { 1.0 };
                let mag = side_vel.abs();
                let val = if mag < 200.0 { mag * 2.0 / 200.0 } else { 2.0 };
                self.view_roll = val * sign;
                // WinQuake computes V_CalcBob continuously; QW freezes last bob while airborne.
                if !self.spec.quakeworld || self.on_ground {
                    self.last_q1_bob = self.calc_q1_bob();
                }
            }
            GameFamily::Q3 => {
                let mut bp = fwd_vel * 0.002;
                let mut br = -side_vel * 0.005;
                if self.on_ground && !self.noclip {
                    if !has_move_input {
                        if horiz < 5.0 {
                            self.bob_phase = 0.0;
                            self.q3_bob_cycle = 0;
                        }
                    } else {
                        // `bg_pmove.c:1362-1404`: bobmove = 0.5 crouched / 0.4 run / 0.3 walk.
                        let bobmove = if self.crouched {
                            0.5
                        } else if !walk_mode {
                            0.4
                        } else {
                            0.3
                        };
                        let prev_half = (self.bob_phase / std::f32::consts::PI).floor() as u32;
                        self.bob_phase += bobmove * msec_f * std::f32::consts::PI / 128.0;
                        let next_half = (self.bob_phase / std::f32::consts::PI).floor() as u32;
                        if next_half != prev_half {
                            self.q3_bob_cycle = self.q3_bob_cycle.wrapping_add(1);
                        }
                    }
                    self.q3_bob_frac_sin = if horiz > 1.0 {
                        self.bob_phase.sin().abs()
                    } else {
                        0.0
                    };
                    let bob_spd = horiz.max(200.0);
                    let mut dp = self.q3_bob_frac_sin * 0.002 * bob_spd;
                    let mut dr = self.q3_bob_frac_sin * 0.002 * bob_spd;
                    if self.crouched {
                        dp *= 3.0;
                        dr *= 3.0;
                    }
                    if (self.q3_bob_cycle & 1) != 0 {
                        dr = -dr;
                    }
                    bp += dp;
                    br += dr;
                } else {
                    self.q3_bob_frac_sin = 0.0;
                }
                self.q3_bob_pitch = bp;
                self.q3_bob_roll = br;
                self.view_roll = br;
            }
            GameFamily::Q2 => {
                // `quake-2/game/p_view.c:270-316, 1014-1037` + `SV_CalcRoll` (`p_view.c:50-60`).
                if horiz < 5.0 {
                    self.q2_bob_time = 0.0;
                    self.q2_bob_cycle = 0;
                    self.q2_bob_frac_sin = 0.0;
                } else if self.on_ground && !self.noclip {
                    let bobmove_per_ms = if self.crouched {
                        0.0075
                    } else if horiz > 210.0 {
                        0.0025
                    } else if horiz > 100.0 {
                        0.00125
                    } else {
                        0.000625
                    };
                    self.q2_bob_time += bobmove_per_ms * msec_f;
                    self.q2_bob_cycle = self.q2_bob_time.floor() as u32;
                    self.q2_bob_frac_sin = (self.q2_bob_time * std::f32::consts::PI).sin().abs();
                } else {
                    self.q2_bob_frac_sin = 0.0;
                }
                let sign = if side_vel < 0.0 { -1.0 } else { 1.0 };
                let mag = side_vel.abs();
                let sv_roll = if mag < 200.0 { mag * 2.0 / 200.0 } else { 2.0 } * sign;
                let crouch_mult = if self.crouched { 6.0 } else { 1.0 };
                let bp = fwd_vel * 0.002 + self.q2_bob_frac_sin * 0.002 * horiz * crouch_mult;
                let mut bob_r = self.q2_bob_frac_sin * 0.002 * horiz * crouch_mult;
                if (self.q2_bob_cycle & 1) != 0 {
                    bob_r = -bob_r;
                }
                let br = side_vel * 0.005 + bob_r + sv_roll;
                self.q2_bob_pitch = bp;
                self.q2_bob_roll = br;
                self.view_roll = br;
            }
        }

        // Bob & footsteps (suppress footsteps on `SURF_NOSTEPS`, Q2 walk/crouch `p_view.c:803`,
        // and Q3 stealth-walk/crouch/no-input `bg_pmove.c:1347-1400`).
        let mut footstep = false;
        let allow_footstep = match self.spec.family {
            GameFamily::Q1 => self.on_ground && horiz > 80.0,
            GameFamily::Q2 => self.on_ground && horiz > 225.0 && !self.crouched,
            GameFamily::Q3 => {
                self.on_ground && !walk_mode && !self.crouched && has_move_input && horiz > 5.0
            }
        };
        if allow_footstep {
            if self.spec.family == GameFamily::Q1 {
                self.bob_phase += dt * 10.5;
            }
            self.step_timer += dt;
            if self.step_timer >= 0.36 {
                self.step_timer = 0.0;
                if !self.ground_no_steps() {
                    footstep = true;
                }
            }
        } else {
            self.step_timer = 0.25;
        }

        (fired, jumped, footstep)
    }

    fn step_weapon_state(&mut self, dt: f32, input: &mut PlayerInputState) -> bool {
        if self.q2_frame_driven_switch {
            self.fire_cooldown = 0.0;
            false
        } else if self.spec.family == GameFamily::Q3 {
            self.q3_torso_anim_time += dt;
            if self.fire_cooldown > 0.0 {
                self.fire_cooldown -= dt;
            }
            if self.fire_cooldown <= 0.0 || self.q3_weapon_state != Q3WeaponState::Firing {
                if let Some(next_slot) = self.pending_weapon_slot {
                    if next_slot != self.active_weapon_slot
                        && self.q3_weapon_state != Q3WeaponState::Dropping
                    {
                        self.q3_weapon_state = Q3WeaponState::Dropping;
                        self.fire_cooldown = self.fire_cooldown.max(0.0) + 0.200;
                        self.q3_torso_anim_time = 0.0;
                    } else if next_slot == self.active_weapon_slot
                        && self.q3_weapon_state != Q3WeaponState::Dropping
                    {
                        self.pending_weapon_slot = None;
                    }
                }
            }
            self.weapon_switch_timer = match self.q3_weapon_state {
                Q3WeaponState::Dropping => self.fire_cooldown.max(0.0) + 0.250,
                Q3WeaponState::Raising => self.fire_cooldown.max(0.0),
                _ => 0.0,
            };
            if self.fire_cooldown > 0.0 {
                false
            } else if self.q3_weapon_state == Q3WeaponState::Dropping {
                if let Some(next_slot) = self.pending_weapon_slot.take() {
                    self.active_weapon_slot = next_slot;
                }
                self.q3_weapon_state = Q3WeaponState::Raising;
                self.fire_cooldown = self.fire_cooldown.max(0.0) + 0.250;
                self.q3_torso_anim_time = 0.0;
                self.weapon_switch_timer = 0.250;
                false
            } else if self.q3_weapon_state == Q3WeaponState::Raising {
                self.q3_weapon_state = Q3WeaponState::Ready;
                self.q3_torso_anim_time = 0.0;
                self.weapon_switch_timer = 0.0;
                false
            } else {
                let want_fire = input.attack || input.attack_pressed;
                if want_fire {
                    input.attack_pressed = false;
                    self.q3_weapon_state = Q3WeaponState::Firing;
                    self.q3_torso_anim_time = 0.0;
                    true
                } else {
                    self.fire_cooldown = 0.0;
                    if self.q3_weapon_state == Q3WeaponState::Firing
                        && self.q3_torso_anim_time >= 0.40
                    {
                        self.q3_weapon_state = Q3WeaponState::Ready;
                    }
                    false
                }
            }
        } else {
            self.fire_cooldown = (self.fire_cooldown - dt).max(0.0);
            self.q1_held_release_cooldown = (self.q1_held_release_cooldown - dt).max(0.0);
            let want_fire = input.attack || input.attack_pressed;
            if self.spec.family == GameFamily::Q1
                && !want_fire
                && self.q1_held_release_cooldown > self.fire_cooldown
            {
                self.fire_cooldown = self.q1_held_release_cooldown;
                self.q1_held_release_cooldown = 0.0;
            }
            if self.spec.family == GameFamily::Q1 && self.fire_cooldown <= 0.0 {
                if let Some(next_slot) = self.pending_weapon_slot.take() {
                    self.active_weapon_slot = next_slot;
                    self.fire_anim_timer = 0.0;
                }
            }
            if want_fire && self.fire_cooldown <= 0.0 && self.weapon_switch_timer <= 0.0 {
                input.attack_pressed = false;
                true
            } else {
                false
            }
        }
    }

    fn step_grapple(
        &mut self,
        dt: f32,
        input: &PlayerInputState,
        collider: &WorldCollider,
    ) -> (bool, bool) {
        let grapple_skip_gravity = false;
        let mut q3_grapple_air_move = false;
        let gstyle = self.effective_grapple_style();
        let axes = angle_vectors(vec3(self.pitch, self.yaw, 0.0));
        let forward_3d = [axes.forward.x, axes.forward.y, axes.forward.z];
        let up_3d = [axes.up.x, axes.up.y, axes.up.z];
        let (_, _, eye_z) = self.move_profile.posture_dimensions(self.crouched);

        match self.hook {
            HookState::Inactive => {}
            HookState::Flying { origin, velocity } => {
                self.hook_flight_time += dt;
                let next = [
                    origin[0] + velocity[0] * dt,
                    origin[1] + velocity[1] * dt,
                    origin[2] + velocity[2] * dt,
                ];
                let tr = collider.trace_ray(origin, next);
                if tr.fraction < 1.0 {
                    let hit_sky = match gstyle {
                        GrappleStyle::Q1Ctf | GrappleStyle::Q1Rogue => {
                            collider.point_is_sky(tr.endpos) || collider.point_is_sky(next)
                        }
                        GrappleStyle::Q2Ctf => (tr.surface_flags & Q2_SURF_SKY) != 0,
                        GrappleStyle::Q3Ctf | GrappleStyle::Auto => {
                            (tr.surface_flags & (Q3_SURF_SKY | Q3_SURF_NOIMPACT)) != 0
                        }
                    };
                    if hit_sky {
                        self.release_hook();
                    } else {
                        self.hook = HookState::Latched { anchor: tr.endpos };
                        match gstyle {
                            GrappleStyle::Q1Ctf => {
                                self.hook_sound_queue.push("player/axhit2.wav");
                            }
                            GrappleStyle::Q1Rogue => {
                                self.hook_sound_queue.push("weapons/tink1.wav");
                            }
                            GrappleStyle::Q2Ctf => {
                                self.hook_sound_queue.push("weapons/grapple/grhit.wav");
                                self.hook_sound_queue.push("weapons/grapple/grpull.wav");
                            }
                            _ => {}
                        }
                    }
                } else {
                    let expired = match gstyle {
                        GrappleStyle::Q1Ctf => self.hook_flight_time >= 5.0,
                        GrappleStyle::Q1Rogue => self.hook_flight_time >= 2.0,
                        GrappleStyle::Q2Ctf | GrappleStyle::Q3Ctf | GrappleStyle::Auto => false,
                    };
                    if expired || collider.point_is_sky(next) {
                        self.release_hook();
                    } else {
                        self.hook = HookState::Flying {
                            origin: next,
                            velocity,
                        };
                    }
                }
            }
            HookState::Latched { anchor } => match gstyle {
                GrappleStyle::Q1Ctf | GrappleStyle::Q1Rogue => {
                    let up_off = if input.jump { 0.0 } else { 16.0 };
                    let pull_from = [
                        self.origin[0] + up_3d[0] * up_off + forward_3d[0] * 16.0,
                        self.origin[1] + up_3d[1] * up_off + forward_3d[1] * 16.0,
                        self.origin[2] + up_3d[2] * up_off + forward_3d[2] * 16.0,
                    ];
                    let dx = anchor[0] - pull_from[0];
                    let dy = anchor[1] - pull_from[1];
                    let dz = anchor[2] - pull_from[2];
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    let pull = if dist <= 100.0 { dist * 10.0 } else { 1000.0 };
                    if dist > 1e-3 {
                        self.velocity =
                            [(dx / dist) * pull, (dy / dist) * pull, (dz / dist) * pull];
                        self.on_ground = false;
                    }
                }
                GrappleStyle::Q2Ctf => {
                    let pull_from = [self.origin[0], self.origin[1], self.origin[2] + eye_z];
                    let dx = anchor[0] - pull_from[0];
                    let dy = anchor[1] - pull_from[1];
                    let dz = anchor[2] - pull_from[2];
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    self.hook_cable_visible = dist >= 64.0;
                    if dist < 64.0 {
                        if !self.hook_hanging {
                            self.hook_hanging = true;
                            self.hook_no_knockback = true;
                            self.hook_sound_queue.push("weapons/grapple/grhang.wav");
                        }
                    } else {
                        self.hook_hanging = false;
                        self.hook_no_knockback = false;
                    }
                    if dist > 1e-3 {
                        let pull = 650.0;
                        self.velocity =
                            [(dx / dist) * pull, (dy / dist) * pull, (dz / dist) * pull];
                        self.on_ground = false;
                    } else {
                        self.velocity = [0.0; 3];
                    }
                }
                GrappleStyle::Q3Ctf | GrappleStyle::Auto => {
                    let dx = anchor[0] - 16.0 * forward_3d[0] - self.origin[0];
                    let dy = anchor[1] - 16.0 * forward_3d[1] - self.origin[1];
                    let dz = anchor[2] - 16.0 * forward_3d[2] - self.origin[2];
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    let pull = if dist > 100.0 { 800.0 } else { 10.0 * dist };
                    if dist > 1e-3 {
                        self.velocity =
                            [(dx / dist) * pull, (dy / dist) * pull, (dz / dist) * pull];
                    } else {
                        self.velocity = [0.0; 3];
                    }
                    self.on_ground = false;
                    q3_grapple_air_move = true;
                }
            },
        }
        (grapple_skip_gravity, q3_grapple_air_move)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_flight(
        &mut self,
        dt: f32,
        fmove: f32,
        smove: f32,
        walk_mode: bool,
        input: &mut PlayerInputState,
        profile: &MoveProfile,
        collider: &WorldCollider,
    ) {
        let axes = angle_vectors(vec3(self.pitch, self.yaw, 0.0));
        let up = (if input.jump { 1.0 } else { 0.0 }) - (if input.crouch { 1.0 } else { 0.0 });
        let max_fly = profile.max_speed * if walk_mode { 0.5 } else { 1.0 };

        let mut vel = vec3(self.velocity[0], self.velocity[1], self.velocity[2]);
        let wish = add3(
            add3(
                scale3(axes.forward, fmove * max_fly),
                scale3(axes.right, smove * max_fly),
            ),
            vec3(0.0, 0.0, up * max_fly),
        );

        if self.flight_friction <= 0.0 {
            vel = wish;
        } else {
            let speed = length3(vel);
            if profile.friction_stop_snap > 0.0 && speed < profile.friction_stop_snap {
                vel = vec3(0.0, 0.0, 0.0);
            } else if speed > 0.001 {
                let control = if profile.gravity_midpoint_split {
                    speed
                } else {
                    speed.max(profile.stop_speed)
                };
                let drop = control * self.flight_friction * dt;
                vel = scale3(vel, (speed - drop).max(0.0) / speed);
            }
            let wlen = length3(wish);
            if wlen > 0.001 {
                let wspeed = wlen.min(max_fly);
                let wdir = scale3(wish, 1.0 / wlen);
                let cur = dot3(vel, wdir);
                let add = wspeed - cur;
                if add > 0.0 {
                    let acc = (self.flight_accelerate * dt * wspeed).min(add);
                    vel = add3(vel, scale3(wdir, acc));
                }
            }
        }

        // Slide along solid geometry with zero gravity.
        let (mins, maxs, _) = profile.posture_dimensions(self.crouched);
        let mut org = vec3(self.origin[0], self.origin[1], self.origin[2]);
        let end = add3(org, scale3(vel, dt));
        let tp = TraceProfile::aabb(mins, maxs, profile.trace_mask)
            .with_pass(Some(self.entity_id), None);
        let tr = collider.trace(org, end, &tp);
        if !tr.all_solid {
            org = tr.endpos;
            if tr.fraction < 1.0 {
                vel = quake_engine::physics::clip_velocity(vel, tr.plane_normal, profile);
            }
        }
        self.origin = [org.x, org.y, org.z];
        self.velocity = [vel.x, vel.y, vel.z];
        self.on_ground = false;
        self.air_fall_speed = 0.0;
        input.jump_pressed = false;
    }
}

/// Separated spawn lists matching Q2 Official CTF (`g_ctf.c:441-509`), Q3A (`g_client.c:219,228,296`),
/// and Q1 MG1 hub (`quakec_mg1/client.qc:839-867`).
#[derive(Clone, Debug, Default)]
pub struct CategorizedSpawnPoints {
    pub team1: Vec<([f32; 3], f32)>,
    pub team2: Vec<([f32; 3], f32)>,
    pub deathmatch: Vec<([f32; 3], f32)>,
    pub coop: Vec<([f32; 3], f32)>,
    pub start: Vec<([f32; 3], f32)>,
}

fn parse_entity_spawn(entity: &quake_formats::Q1Entity, z_offset: f32) -> Option<([f32; 3], f32)> {
    let origin_text = quake_formats::q1_entity_value(entity, "origin")?;
    let parts: Vec<f32> = origin_text
        .split_whitespace()
        .filter_map(|part| part.parse().ok())
        .collect();
    if parts.len() != 3 {
        return None;
    }
    let angle: f32 = if let Some(val) = quake_formats::q1_entity_value(entity, "angle") {
        val.trim().parse().unwrap_or(0.0)
    } else if let Some(vals) = quake_formats::q1_entity_value(entity, "angles") {
        vals.split_whitespace()
            .nth(1)
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    } else {
        0.0
    };
    Some(([parts[0], parts[1], parts[2] + z_offset], angle))
}

/// Parse `info_player_team1`, `info_player_team2`, `info_player_deathmatch`, `info_player_coop`,
/// and `info_player_start` into separate spawn lists (`g_ctf.c:441-509`), applying Q3A `+9.0` Z offset.
pub fn parse_categorized_spawns(entities_text: &str, family: GameFamily) -> CategorizedSpawnPoints {
    let mut out = CategorizedSpawnPoints::default();
    let Ok(entities) = quake_formats::parse_q1_entities(entities_text) else {
        return out;
    };
    let z_off = if family == GameFamily::Q3 { 9.0 } else { 4.0 };
    for entity in &entities {
        let Some(cn) = quake_formats::q1_entity_value(entity, "classname") else {
            continue;
        };
        let Some(sp) = parse_entity_spawn(entity, z_off) else {
            continue;
        };
        match cn {
            "info_player_team1" | "team_CTF_redplayer" | "info_player_red" => out.team1.push(sp),
            "info_player_team2" | "team_CTF_blueplayer" | "info_player_blue" => out.team2.push(sp),
            "info_player_deathmatch" => out.deathmatch.push(sp),
            "info_player_coop" => out.coop.push(sp),
            "info_player_start" => out.start.push(sp),
            _ => {}
        }
    }
    out
}

/// Exact Q2 Official CTF `SelectCTFSpawnPoint` (`quake-2/ctf/g_ctf.c:441-509`).
pub fn select_ctf_spawn_point(
    entities_text: &str,
    team: u8,
    ctf_state: u32,
    living_positions: &[[f32; 3]],
    family: GameFamily,
) -> Option<([f32; 3], f32)> {
    let spawns = parse_categorized_spawns(entities_text, family);
    let pool: &[([f32; 3], f32)] = if ctf_state == 0 {
        let team_pool = if team == 2 {
            &spawns.team2
        } else {
            &spawns.team1
        };
        if !team_pool.is_empty() {
            team_pool
        } else if !spawns.deathmatch.is_empty() {
            &spawns.deathmatch
        } else {
            &spawns.start
        }
    } else if !spawns.deathmatch.is_empty() {
        &spawns.deathmatch
    } else if team == 2 && !spawns.team2.is_empty() {
        &spawns.team2
    } else if !spawns.team1.is_empty() {
        &spawns.team1
    } else {
        &spawns.start
    };
    if pool.is_empty() {
        return None;
    }
    if living_positions.is_empty() || pool.len() <= 2 {
        return Some(pool[0]);
    }
    let mut scored: Vec<(usize, f32)> = pool
        .iter()
        .enumerate()
        .map(|(i, &(org, _))| {
            let min_d2 = living_positions
                .iter()
                .map(|p| {
                    let dx = org[0] - p[0];
                    let dy = org[1] - p[1];
                    let dz = org[2] - p[2];
                    dx * dx + dy * dy + dz * dz
                })
                .fold(f32::INFINITY, f32::min);
            (i, min_d2)
        })
        .collect();
    scored.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let chosen_idx = scored.last().map(|&(i, _)| i).unwrap_or(0);
    Some(pool[chosen_idx])
}

/// Extract the best singleplayer spawn origin and yaw from a BSP's entities lump.
pub fn find_spawn_point(entities_text: &str) -> Option<([f32; 3], f32)> {
    find_spawn_point_inner(entities_text, "singleplayer", None)
}

/// Extract the best spawn origin and yaw from a BSP's entities lump for `mode`
/// (`"singleplayer"` | `"coop"` | `"deathmatch"` | `"ctf"` | `"ctf_team1"` | `"ctf_team2"`).
pub fn find_spawn_point_for_mode(entities_text: &str, mode: &str) -> Option<([f32; 3], f32)> {
    if mode == "singleplayer" {
        return find_spawn_point(entities_text);
    }
    if mode == "ctf_team1" {
        return select_ctf_spawn_point(entities_text, 1, 0, &[], GameFamily::Q2)
            .or_else(|| find_spawn_point_inner(entities_text, mode, None));
    }
    if mode == "ctf_team2" {
        return select_ctf_spawn_point(entities_text, 2, 0, &[], GameFamily::Q2)
            .or_else(|| find_spawn_point_inner(entities_text, mode, None));
    }
    find_spawn_point_inner(entities_text, mode, None)
}

fn find_spawn_point_inner(
    entities_text: &str,
    mode: &str,
    family_hint: Option<GameFamily>,
) -> Option<([f32; 3], f32)> {
    let entities = quake_formats::parse_q1_entities(entities_text).ok()?;
    let is_q3_map = match family_hint {
        Some(GameFamily::Q3) => true,
        Some(GameFamily::Q1 | GameFamily::Q2) => false,
        None => entities.iter().any(|e| {
            matches!(
                quake_formats::q1_entity_value(e, "classname"),
                Some(
                    "team_CTF_redplayer"
                        | "team_CTF_blueplayer"
                        | "team_CTF_redspawn"
                        | "team_CTF_bluespawn"
                        | "weapon_plasmagun"
                        | "weapon_lightning"
                        | "item_armor_shard"
                        | "item_armor_combat"
                        | "item_armor_body"
                        | "target_push"
                        | "trigger_push"
                )
            )
        }),
    };
    let z_offset = if is_q3_map { 9.0 } else { 4.0 };
    let parse_spawn = |entity: &quake_formats::Q1Entity| parse_entity_spawn(entity, z_offset);

    let preferred: &[&str] = match mode {
        "ctf" | "ctf_team1" => &[
            "info_player_team1",
            "team_CTF_redplayer",
            "info_player_red",
            "info_player_team2",
            "team_CTF_blueplayer",
            "info_player_blue",
            "info_player_deathmatch",
            "info_player_start",
        ],
        "ctf_team2" => &[
            "info_player_team2",
            "team_CTF_blueplayer",
            "info_player_blue",
            "info_player_team1",
            "team_CTF_redplayer",
            "info_player_red",
            "info_player_deathmatch",
            "info_player_start",
        ],
        "deathmatch" => &[
            "info_player_deathmatch",
            "team_CTF_redplayer",
            "team_CTF_blueplayer",
            "info_player_red",
            "info_player_blue",
            "info_player_team1",
            "info_player_team2",
            "info_player_start",
            "info_player_coop",
        ],
        "coop" => &[
            "info_player_coop",
            "info_player_start",
            "info_player_deathmatch",
        ],
        _ => &[
            "info_player_start",
            "info_player_team1",
            "info_player_team2",
            "team_CTF_redplayer",
            "team_CTF_blueplayer",
            "info_player_red",
            "info_player_blue",
            "info_player_deathmatch",
            "info_player_coop",
        ],
    };
    let is_dm = mode == "deathmatch" || mode.starts_with("ctf");
    let has_sp_start = entities
        .iter()
        .any(|e| quake_formats::q1_entity_value(e, "classname") == Some("info_player_start"));
    if !has_sp_start && !mode.starts_with("ctf") {
        for entity in &entities {
            if quake_formats::q1_entity_value(entity, "classname") != Some("info_player_deathmatch")
            {
                continue;
            }
            let sf = quake_formats::q1_entity_value(entity, "spawnflags")
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(0);
            if (sf & 1) != 0 {
                if let Some(spawn) = parse_spawn(entity) {
                    return Some(spawn);
                }
            }
        }
    }
    for &target in preferred {
        for entity in &entities {
            let classname = quake_formats::q1_entity_value(entity, "classname").unwrap_or("");
            if classname != target {
                continue;
            }
            let sf = quake_formats::q1_entity_value(entity, "spawnflags")
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(0);
            if !is_dm && (sf & 1792) == 1792 {
                continue;
            }
            if is_dm && (sf & 2048) != 0 {
                continue;
            }
            if quake_formats::q1_entity_value(entity, "targetname")
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
            {
                if let Some(spawn) = parse_spawn(entity) {
                    return Some(spawn);
                }
            }
        }
    }
    for &target in preferred {
        for entity in &entities {
            let classname = quake_formats::q1_entity_value(entity, "classname").unwrap_or("");
            if classname == target {
                if let Some(spawn) = parse_spawn(entity) {
                    return Some(spawn);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_world(flags: SurfaceFlags) -> WorldCollider {
        let mut world = UnifiedWorld::new();
        world.add_brush(PlanarBrush::from_aabb(
            vec3(-512.0, -512.0, -64.0),
            vec3(512.0, 512.0, 0.0),
            ContentMask::SOLID,
            flags,
        ));
        WorldCollider::from_unified(world)
    }

    #[test]
    fn find_spawn_point_parses_origin_and_angle() {
        let entities = r#"
{
"classname" "worldspawn"
"message" "Test"
}
{
"classname" "info_player_start"
"origin" "128 -64 32"
"angle" "90"
}
"#;
        let (origin, yaw) = find_spawn_point(entities).expect("spawn point");
        assert!((origin[0] - 128.0).abs() < 1e-4);
        assert!((origin[1] + 64.0).abs() < 1e-4);
        assert!((origin[2] - 36.0).abs() < 1e-4);
        assert!((yaw - 90.0).abs() < 1e-4);
    }

    #[test]
    fn player_controller_collides_with_floor_brush_and_jumps() {
        let collider = floor_world(SurfaceFlags::NONE);
        let mut player = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 48.0], 0.0);
        let mut input = PlayerInputState::default();
        for _ in 0..40 {
            player.step(0.02, &mut input, &collider);
        }
        assert!(player.on_ground, "player should settle on floor");
        assert!(
            (player.origin[2] - 24.0).abs() < 0.5,
            "player origin.z should rest at ~24.0, got {}",
            player.origin[2]
        );
        // Wait out any Classic Q2 landing lockout (`144ms`) before jumping.
        for _ in 0..12 {
            player.step(0.02, &mut input, &collider);
        }
        input.jump = true;
        let (_fired, jumped, _step) = player.step(0.02, &mut input, &collider);
        assert!(jumped);
        assert!(!player.on_ground);
        assert!(player.velocity[2] > 200.0);
    }

    #[test]
    fn player_controller_noclip_moves_freely() {
        let collider = WorldCollider::empty();
        let mut player = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 0.0], 0.0);
        player.noclip = true;
        let mut input = PlayerInputState {
            forward: true,
            ..Default::default()
        };
        player.step(0.05, &mut input, &collider);
        assert!(
            player.origin[0] > 10.0,
            "noclip should move forward along +X"
        );
    }

    #[test]
    fn crouch_shrinks_hull_and_checks_ceiling_headroom() {
        let mut world = UnifiedWorld::new();
        world.add_brush(PlanarBrush::from_aabb(
            vec3(-512.0, -512.0, -64.0),
            vec3(512.0, 512.0, 0.0),
            ContentMask::SOLID,
            SurfaceFlags::NONE,
        ));
        world.add_brush(PlanarBrush::from_aabb(
            vec3(-512.0, -512.0, 32.0),
            vec3(512.0, 512.0, 64.0),
            ContentMask::SOLID,
            SurfaceFlags::NONE,
        ));
        let collider = WorldCollider::from_unified(world);
        let mut player = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
        player.on_ground = true;
        let mut input = PlayerInputState {
            crouch: true,
            ..Default::default()
        };
        player.step(0.016, &mut input, &collider);
        assert!(player.crouched);
        assert_eq!(player.active_maxs()[2], 4.0);
        input.crouch = false;
        player.step(0.016, &mut input, &collider);
        assert!(
            player.crouched,
            "player must stay crouched under 32u Q2 vent ceiling"
        );
    }

    #[test]
    fn q2_ladder_climbing_and_q3_125hz_snap_vector_work() {
        let mut world = UnifiedWorld::new();
        world.add_brush(PlanarBrush::from_aabb(
            vec3(16.5, -32.0, 0.0),
            vec3(40.0, 32.0, 256.0),
            ContentMask::LADDER,
            SurfaceFlags::LADDER,
        ));
        let collider = WorldCollider::from_unified(world);
        let mut p = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
        let mut input = PlayerInputState {
            forward: true,
            jump: true,
            ..Default::default()
        };
        for _ in 0..8 {
            p.step(1.0 / 60.0, &mut input, &collider);
        }
        assert!(p.on_ladder, "Q2 player facing ladder must engage climb");
        assert!(
            p.origin[2] > 26.0,
            "ladder climb must raise player Z (got {})",
            p.origin[2]
        );

        let mut q3p = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
        let mut q3_in = PlayerInputState {
            forward: true,
            ..Default::default()
        };
        q3p.step(1.0 / 125.0, &mut q3_in, &WorldCollider::empty());
        assert_eq!(q3p.velocity[0].fract(), 0.0);
        assert_eq!(q3p.velocity[2].fract(), 0.0);

        let qw = PlayerHullSpec::for_movement(GameFamily::Q1, true);
        assert_eq!(qw.air_accelerate, 10.0);
        assert_eq!(qw.weapon_switch_duration, 0.0);
    }

    #[test]
    fn q3_movement_on_real_q1_e1m1_does_not_bounce_on_spawn() {
        let root = std::path::Path::new("/home/buzzkill/Projects/qfiles");
        if !root.exists() {
            return;
        }
        let Ok(catalog) = quake_content::catalog_index::discover_installed_content_sync(
            "/home/buzzkill/Projects/qfiles",
            None,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        ) else {
            return;
        };
        let Ok(reader) = quake_cli::catalog_reader::CatalogSceneAssetReader::from_catalog(
            &catalog,
            "q1-classic-id1",
        ) else {
            return;
        };
        let Ok(Some(asset)) =
            quake_render::textures::SceneAssetReader::read(&reader, "maps/e1m1.bsp")
        else {
            return;
        };
        let q1 = quake_formats::q1_bsp::decode_q1_world_full(&asset.bytes, "maps/e1m1.bsp")
            .expect("decode e1m1.bsp");
        let spawn = find_spawn_point(&q1.entities).expect("e1m1 info_player_start");
        let collider = WorldCollider::from_decoded(&DecodedWorld::Q1(q1));
        let mut p = PlayerController::with_movement(GameFamily::Q3, false, spawn.0, spawn.1);
        let mut input = PlayerInputState::default();
        for _ in 0..30 {
            p.step(1.0 / 125.0, &mut input, &collider);
        }
        let settled_z = p.origin[2];
        for tick in 0..60 {
            p.step(1.0 / 125.0, &mut input, &collider);
            assert!(
                p.on_ground,
                "Q3 player must stay grounded on e1m1 at tick {tick} (z={}, vz={})",
                p.origin[2], p.velocity[2]
            );
            assert_eq!(
                p.velocity[2], 0.0,
                "Q3 player must have zero vertical bounce velocity at tick {tick}"
            );
            assert!(
                (p.origin[2] - settled_z).abs() < 0.01,
                "Q3 player must not oscillate vertically on e1m1 (dz={})",
                p.origin[2] - settled_z
            );
        }
    }

    #[test]
    fn q1_water_friction_waist_probe_idle_sink_and_wetsuit_parity() {
        let mut world = UnifiedWorld::new();
        world.add_brush(PlanarBrush::from_aabb(
            vec3(-512.0, -512.0, -512.0),
            vec3(512.0, 512.0, 4.0),
            ContentMask::WATER,
            SurfaceFlags::NONE,
        ));
        let collider = WorldCollider::from_unified(world);

        let mut p = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 0.0], 0.0);
        let mut inp = PlayerInputState::default();
        p.step(1.0 / 72.0, &mut inp, &collider);
        assert_eq!(
            p.waterlevel, 2,
            "waist probe at +4.0 must hit water at z<=4.0"
        );
        assert_eq!(p.water_transition, 1, "Q1 enter triggers at waterlevel > 0");

        let mut sink_p = PlayerController::new(GameFamily::Q1, [0.0, 0.0, -20.0], 0.0);
        let mut idle = PlayerInputState::default();
        for _ in 0..120 {
            sink_p.step(1.0 / 72.0, &mut idle, &collider);
        }
        assert!(
            sink_p.velocity[2] > -43.5 && sink_p.velocity[2] < -15.0,
            "Q1 idle sink should settle under 42 u/s (got {})",
            sink_p.velocity[2]
        );

        let mut swim_p = PlayerController::new(GameFamily::Q1, [0.0, 0.0, -20.0], 0.0);
        swim_p.velocity = [0.0, 0.0, 180.0];
        let mut j_in = PlayerInputState {
            jump: true,
            jump_pressed: true,
            ..Default::default()
        };
        swim_p.step(1.0 / 72.0, &mut j_in, &collider);
        assert!(!swim_p.water_jumped);
        assert_eq!(swim_p.swim_stroke_sound, Some("misc/water1.wav"));

        // Exact WinQuake `sv_user.c:280` water friction (`sv_friction = 4.0`, NOT `4.0 * waterlevel`).
        let mut nq = PlayerController::with_movement(GameFamily::Q1, false, [0.0, 0.0, -30.0], 0.0);
        nq.velocity = [200.0, 0.0, 0.0];
        let mut none_in = PlayerInputState::default();
        nq.step(0.05, &mut none_in, &collider);
        assert!(
            (nq.velocity[0] - 160.0).abs() < 2.0,
            "WinQuake sv_user.c:280 wl=3 drag uses sv_friction=4.0 -> ~160 u/s (got vx={})",
            nq.velocity[0]
        );

        let mut normal_sw = PlayerController::new(GameFamily::Q1, [0.0, 0.0, -30.0], 0.0);
        let mut wet_sw = PlayerController::new(GameFamily::Q1, [0.0, 0.0, -30.0], 0.0);
        wet_sw.wetsuit_active = true;
        let mut fwd = PlayerInputState {
            forward: true,
            ..Default::default()
        };
        for _ in 0..40 {
            normal_sw.step(1.0 / 72.0, &mut fwd, &collider);
            wet_sw.step(1.0 / 72.0, &mut fwd, &collider);
        }
        assert!(
            wet_sw.velocity[0] > normal_sw.velocity[0] * 1.35,
            "wetsuit at wl=3 must boost swim speed by 1.5x ({} vs {})",
            wet_sw.velocity[0],
            normal_sw.velocity[0]
        );
    }

    #[test]
    fn q3_surface_flags_and_knockback_parity() {
        let collider = floor_world(SurfaceFlags::NODAMAGE | SurfaceFlags::NOSTEPS);
        let mut q3 = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.1], 0.0);
        q3.apply_knockback([200.0, 0.0, 0.0]);
        assert!(q3.knockback_timer > 0.0);
        let mut j_in = PlayerInputState {
            jump: true,
            jump_pressed: true,
            ..Default::default()
        };
        let (_, jumped, _) = q3.step(1.0 / 125.0, &mut j_in, &collider);
        assert!(
            jumped,
            "Q3 player must still jump during horizontal knockback"
        );

        let mut q3_pad = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.1], 0.0);
        q3_pad.air_fall_speed = 700.0;
        let mut idle = PlayerInputState::default();
        q3_pad.step(1.0 / 125.0, &mut idle, &collider);
        assert!(q3_pad.ground_no_damage());
        assert!(q3_pad.ground_no_steps());
        assert_eq!(q3_pad.landed_impact_speed, 0.0);
    }

    #[test]
    fn move_variants_tick_rates_weapon_switch_and_n64_crouch_warning_parity() {
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q1-classic-id1",
                "maps/e1m1.bsp",
                "singleplayer"
            ),
            MoveVariant::NetQuake
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q1-rerelease-mg1",
                "maps/mg1m1.bsp",
                "singleplayer"
            ),
            MoveVariant::NetQuake
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q1-classic-ctf",
                "maps/ctf1.bsp",
                "deathmatch"
            ),
            MoveVariant::QuakeWorld
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q2-classic-baseq2",
                "maps/base1.bsp",
                "singleplayer"
            ),
            MoveVariant::Q2Classic
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q2-rerelease-baseq2",
                "maps/base1.bsp",
                "singleplayer"
            ),
            MoveVariant::Q2Rerelease
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q2-rerelease-mg2",
                "maps/mgu1m1.bsp",
                "singleplayer"
            ),
            MoveVariant::Q2Rerelease
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q2-rerelease-n64",
                "maps/q64/outpost.bsp",
                "singleplayer"
            ),
            MoveVariant::Q2N64
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                None,
                "q2-classic-baseq2",
                "maps/q64/outpost.bsp",
                "singleplayer"
            ),
            MoveVariant::Q2N64
        );
        assert_eq!(
            MoveVariant::from_spec_and_context(
                Some("q3"),
                "q3-missionpack",
                "maps/q64/outpost.bsp",
                "singleplayer"
            ),
            MoveVariant::Q3Arena
        );

        let q2_cl = PlayerController::with_variant(MoveVariant::Q2Classic, [0.0, 0.0, 24.0], 0.0);
        let q2_rr = PlayerController::with_variant(MoveVariant::Q2Rerelease, [0.0, 0.0, 24.0], 0.0);
        let mut q2_64 = PlayerController::with_variant(MoveVariant::Q2N64, [0.0, 0.0, 24.0], 0.0);
        assert!((q2_cl.active_tick_dt() - (1.0 / 90.0)).abs() < 1e-6);
        assert!((q2_rr.active_tick_dt() - 0.025).abs() < 1e-6);
        assert!((q2_64.active_tick_dt() - 0.025).abs() < 1e-6);
        assert!((q2_cl.spec.weapon_switch_duration - 0.60).abs() < 1e-6);
        assert!((q2_rr.spec.weapon_switch_duration - 0.15).abs() < 1e-6);
        assert_eq!(q2_cl.move_profile.quantize_position, Some(0.125));
        assert_eq!(q2_rr.move_profile.quantize_position, None);
        assert_eq!(q2_64.move_profile.crouch_gate, CrouchGate::Disabled);

        let collider = floor_world(SurfaceFlags::NONE);
        for press in 1..=3 {
            let mut down = PlayerInputState {
                crouch: true,
                ..Default::default()
            };
            q2_64.step(0.025, &mut down, &collider);
            let mut up = PlayerInputState::default();
            q2_64.step(0.025, &mut up, &collider);
            if press < 3 {
                assert!(q2_64.pending_centerprint.is_none());
            } else {
                assert_eq!(
                    q2_64.pending_centerprint.take().as_deref(),
                    Some("$g_n64_crouching")
                );
            }
        }
        // Cooldown suppresses counter increments during the next 10s window.
        let mut down = PlayerInputState {
            crouch: true,
            ..Default::default()
        };
        q2_64.step(0.025, &mut down, &collider);
        assert_eq!(q2_64.n64_crouch_warn_times, 3);
    }

    #[test]
    fn q2_stair_camera_interpolation_is_continuous_without_jumps() {
        let mut world = UnifiedWorld::new();
        world.add_brush(PlanarBrush::from_aabb(
            vec3(-256.0, -128.0, -32.0),
            vec3(512.0, 128.0, 0.0),
            ContentMask::SOLID,
            SurfaceFlags::NONE,
        ));
        for step in 1..=4 {
            let x0 = (step as f32) * 32.0;
            let z1 = (step as f32) * 16.0;
            world.add_brush(PlanarBrush::from_aabb(
                vec3(x0, -128.0, 0.0),
                vec3(512.0, 128.0, z1),
                ContentMask::SOLID,
                SurfaceFlags::NONE,
            ));
        }
        let collider = WorldCollider::from_unified(world);

        for variant in [MoveVariant::Q2Classic, MoveVariant::Q2Rerelease] {
            let dt = variant.tick_dt();
            let mut pc = PlayerController::with_variant(variant, [-32.0, 0.0, 24.125], 0.0);
            pc.bob_scale = 0.0;
            let mut prev_cam_z = pc.interpolated_eye_origin(1.0)[2];
            let mut input = PlayerInputState {
                forward: true,
                ..Default::default()
            };
            let ticks = (1.2 / dt).round() as usize;
            for _ in 0..ticks {
                pc.step(dt, &mut input, &collider);
                for &alpha in &[0.0f32, 0.25, 0.5, 0.75, 1.0] {
                    let cam_z = pc.interpolated_eye_origin(alpha)[2];
                    let dz = cam_z - prev_cam_z;
                    assert!(
                        dz >= -0.25,
                        "{variant:?} camera dipped on stairs! dz={dz:.3}, cam_z={cam_z:.3}, prev={prev_cam_z:.3}"
                    );
                    assert!(
                        dz <= 4.5,
                        "{variant:?} camera jumped abruptly on stairs! dz={dz:.3}, cam_z={cam_z:.3}, prev={prev_cam_z:.3}"
                    );
                    prev_cam_z = cam_z;
                }
            }
            assert!(
                pc.origin[2] >= 84.0,
                "{variant:?} should have climbed all 4 stairs (z >= 84), got z={}",
                pc.origin[2]
            );
        }
    }
}
