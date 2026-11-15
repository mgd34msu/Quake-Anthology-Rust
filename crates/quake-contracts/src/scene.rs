// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene geometry contracts.
//! Port of `src/contracts/scene.ts` (plane + Q1 geometry subset).

use crate::math::{Bounds, Plane, Vec3};

/// Game family of a geometry or result (`CollisionFamily` in `src/world/collision/contents.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionFamily {
    Q1,
    Q2,
    Q3,
}

/// `BspPlane` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BspPlane {
    pub plane: Plane,
    pub plane_type: i32,
    pub signbits: i32,
}

/// `BspChild` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BspChild {
    Node { index: u32 },
    Leaf { index: u32 },
}

/// `BspNode` in `src/contracts/scene.ts` (walk subset).
#[derive(Clone, Debug, PartialEq)]
pub struct BspNode {
    pub plane: i32,
    pub children: [BspChild; 2],
}

/// `Q1Leaf` in `src/contracts/scene.ts` (walk subset).
/// `visibility_offset` is the PVS data offset (None = no row data).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Leaf {
    pub contents: i32,
    pub visibility_offset: Option<i32>,
}

/// `Q1ClipChild` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q1ClipChild {
    ClipNode { index: u32 },
    Contents { value: i32 },
}

/// `Q1ClipNode` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClipNode {
    pub plane: i32,
    pub children: [Q1ClipChild; 2],
}

/// `Q1WorldModel` in `src/contracts/scene.ts` (walk subset).
/// `faces` is the `IndexRange` (first, count) of authored faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WorldModel {
    pub bounds: Bounds,
    pub headnodes: Vec<i32>,
    pub faces: (i32, i32),
    pub visible_leaves: i32,
}

/// `Q1Face` in `src/contracts/scene.ts` (surface-flags subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Face {
    pub plane: i32,
    pub texture_info: i32,
    pub edges: (i32, i32),
    pub back: bool,
}

/// `Q1Texture` in `src/contracts/scene.ts` (surface-flags subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Texture {
    pub name: String,
}

/// `Q1TextureInfo` in `src/contracts/scene.ts` (surface-flags subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TextureInfo {
    pub texture: i32,
}

/// `Q1Brush` in `src/contracts/scene.ts` (`Q1BrushListModel.brushes[]`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Brush {
    pub bounds: Bounds,
    pub contents: i32,
    pub planes: Vec<Plane>,
}

/// `Q1BrushListModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1BrushListModel {
    pub model: i32,
    pub brushes: Vec<Q1Brush>,
}

/// `Q2TextureInfo` in `src/contracts/scene.ts` (trace surface subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TextureInfo {
    pub name: String,
    pub flags: i32,
    pub value: i32,
    pub material: String,
}

/// `Q2BrushSide` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2BrushSide {
    pub plane: i32,
    pub texture_info: i32,
}

/// `Q2Brush` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Brush {
    pub sides: (i32, i32),
    pub contents: i32,
}

/// `Q2Leaf` in `src/contracts/scene.ts` (trace subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Leaf {
    pub contents: i32,
    pub merged_contents: i32,
    pub cluster: i32,
    pub area: i32,
    pub brushes: (i32, i32),
}

/// `Q2Area` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Area {
    pub portals: (i32, i32),
}

/// `Q2AreaPortal` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AreaPortal {
    pub portal: i32,
    pub other_area: i32,
}

/// `Q2Visibility` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Visibility {
    pub clusters: Vec<(i32, i32)>,
    pub compressed: Vec<u8>,
}

/// `Q2WorldModel` in `src/contracts/scene.ts` (trace subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldModel {
    pub bounds: Bounds,
    pub headnode: i32,
}

/// `Q3BspShader` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspShader {
    pub name: String,
    pub surface_flags: i32,
    pub content_flags: i32,
}

/// `Q3BspVertex` in `src/contracts/scene.ts` (position subset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspVertex {
    pub position: Vec3,
}

/// `Q3BspSurface` in `src/contracts/scene.ts` (collision subset).
/// Patches carry `width`/`height` grid dimensions (else 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspSurface {
    pub shader: i32,
    pub fog: i32,
    pub vertices: (i32, i32),
    pub indices: (i32, i32),
    pub kind: Q3BspSurfaceKind,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3BspSurfaceKind {
    Planar,
    Triangles,
    Flare,
    Patch,
}

/// `Q3BspLeaf` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspLeaf {
    pub cluster: i32,
    pub area: i32,
    pub bounds: Bounds,
    pub surfaces: (i32, i32),
    pub brushes: (i32, i32),
}

/// `Q3BspModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspModel {
    pub bounds: Bounds,
    pub surfaces: (i32, i32),
    pub brushes: (i32, i32),
}

/// `Q3WorldGeometry.brushes[]` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspBrush {
    pub sides: (i32, i32),
    pub shader: i32,
}

/// `Q3WorldGeometry.brushSides[]` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspBrushSide {
    pub plane: i32,
    pub shader: i32,
}

/// `Q3WorldGeometry.visibility` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspVisibility {
    pub cluster_count: i32,
    pub bytes_per_cluster: i32,
    pub bits: Vec<u8>,
}

/// `Q3WorldGeometry` in `src/contracts/scene.ts` (collision subset).
/// Fogs, lightmaps, and lightgrid are not consumed by collision.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3WorldGeometry {
    pub entities: String,
    pub shaders: Vec<Q3BspShader>,
    pub planes: Vec<BspPlane>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<Q3BspLeaf>,
    pub leaf_surfaces: Vec<i32>,
    pub leaf_brushes: Vec<i32>,
    pub models: Vec<Q3BspModel>,
    pub brushes: Vec<Q3BspBrush>,
    pub brush_sides: Vec<Q3BspBrushSide>,
    pub vertices: Vec<Q3BspVertex>,
    pub indices: Vec<i32>,
    pub surfaces: Vec<Q3BspSurface>,
    pub visibility: Option<Q3BspVisibility>,
}

/// `Q2WorldGeometry` in `src/contracts/scene.ts` (trace subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldGeometry {
    pub planes: Vec<BspPlane>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<Q2Leaf>,
    pub leaf_brushes: Vec<i32>,
    pub texture_info: Vec<Q2TextureInfo>,
    pub brushes: Vec<Q2Brush>,
    pub brush_sides: Vec<Q2BrushSide>,
    pub models: Vec<Q2WorldModel>,
    pub areas: Vec<Q2Area>,
    pub area_portals: Vec<Q2AreaPortal>,
    pub visibility: Option<Q2Visibility>,
}

/// Wire-frame 3-vector (`Vector` in `src/contracts/scene.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vector {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Wire-frame 4-vector (`Color` in `src/contracts/scene.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

/// `SceneLight` cone (`SceneLightCone` in `src/contracts/scene.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLightCone {
    pub direction: Vector,
    pub cos_half_angle: f64,
}

/// `SceneLight` shadow (`SceneLightShadow` in `src/contracts/scene.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum SceneLightShadow {
    Empty,
    Cast { resolution: i32 },
}

/// `SceneLightProfile` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneLightProfile {
    Q1,
    Q3,
    Q2 {
        scale: f64,
        cone: Option<SceneLightCone>,
        shadow: SceneLightShadow,
    },
}

/// `SceneLight` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLight {
    pub origin: Vector,
    pub color: Vector,
    pub radius: f64,
    pub additive: bool,
    pub profile: SceneLightProfile,
}

/// `SceneParticle` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneParticle {
    Indexed {
        origin: Vector,
        size: f64,
        palette_index: i32,
        alpha: f64,
    },
    Rgba {
        origin: Vector,
        size: f64,
        color: Color,
        rotation: f64,
    },
}

/// `SceneLightStyle` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneLightStyle {
    Q1 { style: i32, value: f64 },
    Q2 { style: i32, rgb: Vector, white: f64 },
}

/// `ModelPoseJoint` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPoseJoint {
    pub position: Vector,
    pub orientation: Color,
    pub scale: f64,
}

/// `ModelPose` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelPose {
    Frame {
        frame: i32,
        previous_frame: i32,
        back_lerp: f64,
    },
    Skeleton {
        joints: Vec<ModelPoseJoint>,
    },
}

/// `Q1WorldGeometry` in `src/contracts/scene.ts` (solid-space walk subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WorldGeometry {
    pub planes: Vec<BspPlane>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<Q1Leaf>,
    pub models: Vec<Q1WorldModel>,
    pub clipnodes: Vec<Q1ClipNode>,
    pub vertices: Vec<crate::math::Vec3>,
    pub edges: Vec<(i32, i32)>,
    pub surface_edges: Vec<i32>,
    pub faces: Vec<Q1Face>,
    pub textures: Vec<Q1Texture>,
    pub texture_info: Vec<Q1TextureInfo>,
    pub visibility: Vec<u8>,
    /// BSPX BRUSHLIST: optional authored brush geometry, never inferred.
    pub brush_list: Option<Vec<Q1BrushListModel>>,
}
