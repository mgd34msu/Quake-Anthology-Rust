// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene geometry contracts.
//! Port of `src/contracts/scene.ts`.
//!
//! The walk-subset structs at the top (`BspNode`, `Q1Leaf`,
//! `Q1WorldGeometry`, …) are the shapes consumed by world/render
//! queries and cannot gain fields without breaking their
//! construction sites in `quake-world`/`quake-formats`. The
//! codec-full shapes therefore carry a `Full` suffix
//! (`Q1WorldGeometryFull`, `Q2LeafFull`, …) following the
//! `Q1LeafFull` precedent, and the decoded-model / scene-snapshot
//! types below are new surfaces.

use crate::content::ResolvedResourceReferenceStripped;
use crate::identity::{ActorId, SessionId};
use crate::math::{Axis, Bounds, Plane, Vec2, Vec3, Vec4};
use crate::time::SourceTime;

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

/// `IndexRange` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexRange { pub first: i32, pub count: i32 }

/// `BspEdge` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspEdge { pub vertices: [i32; 2] }

/// `TextureProjection` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureProjection { pub s: crate::math::Vec4, pub t: crate::math::Vec4 }

/// `BspExtension` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspExtension { pub name: String, pub bytes: Vec<u8> }

/// `BspLighting` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BspLighting { Luminance8 { samples: Vec<u8> }, Rgb8 { samples: Vec<u8>, source: String } }

/// `DecoupledLightmap` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecoupledLightmap { pub width: i32, pub height: i32, pub lighting_offset: Option<i32>, pub axes: [Vec3; 2], pub offset: crate::math::Vec2 }

/// `Q1Hull` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Hull { pub clipnodes: Vec<Q1ClipNode>, pub planes: Vec<BspPlane>, pub first_clipnode: i32, pub last_clipnode: i32, pub clip_bounds: Bounds }

/// `Q1MipTexture` in `src/contracts/scene.ts` (external vs embedded).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1MipTexture { External { name: String, width: i32, height: i32 }, Embedded { name: String, width: i32, height: i32, levels: [Vec<u8>; 4] } }

impl Q1MipTexture {
    pub fn name(&self) -> &str { match self { Self::External { name, .. } | Self::Embedded { name, .. } => name } }
}

/// `Q1LeafFull` carries the full TS leaf data (bounds, faces, ambient sound).
/// The walk subset `Q1Leaf` is kept for compatibility; this is the extended
/// plane+Q1 shape used by render and world queries.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1LeafFull { pub contents: i32, pub visibility_offset: Option<i32>, pub bounds: Bounds, pub faces: IndexRange, pub ambient_sound: [i32; 4] }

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

impl BspPlane {
    /// Q1/Q2 signbits: bit per negative axis.
    pub fn compute_signbits(&self) -> i32 {
        let mut bits = 0;
        if self.plane.normal.x < 0.0 { bits |= 1; }
        if self.plane.normal.y < 0.0 { bits |= 2; }
        if self.plane.normal.z < 0.0 { bits |= 4; }
        bits
    }
    pub fn distance_to(&self, point: Vec3) -> f32 { self.plane.normal.x * point.x + self.plane.normal.y * point.y + self.plane.normal.z * point.z - self.plane.distance }
}

pub fn plane_type_from_normal(normal: Vec3) -> i32 { let ax = normal.x.abs(); let ay = normal.y.abs(); let az = normal.z.abs(); if ax >= ay && ax >= az { 0 } else if ay >= ax && ay >= az { 1 } else { 2 } }
pub fn compute_bsp_signbits(plane: &BspPlane) -> i32 { plane.compute_signbits() }

#[cfg(test)]
mod scene_extended_tests {
    use super::*;
    use crate::math::{plane, vec3};

    #[test]
    fn bsp_plane_signbits_from_normal() {
        let p = BspPlane { plane: plane(vec3(-1.0, 0.0, 0.0), 0.0), plane_type: 0, signbits: 0 };
        assert_eq!(p.compute_signbits(), 1);
        let p2 = BspPlane { plane: plane(vec3(0.0, -1.0, -1.0), 0.0), plane_type: 0, signbits: 0 };
        assert_eq!(compute_bsp_signbits(&p2), 6);
        assert_eq!(plane_type_from_normal(vec3(1.0, 0.0, 0.0)), 0);
        assert_eq!(plane_type_from_normal(vec3(0.0, 0.0, -1.0)), 2);
    }

    #[test]
    fn q1_hull_and_mip() {
        let hull = Q1Hull { clipnodes: vec![], planes: vec![], first_clipnode: 0, last_clipnode: 0, clip_bounds: Bounds { min: vec3(0.0,0.0,0.0), max: vec3(1.0,1.0,1.0) } };
        assert!(hull.clipnodes.is_empty());
        let tex = Q1MipTexture::External { name: "t".to_string(), width: 16, height: 16 };
        assert_eq!(tex.name(), "t");
        let full = Q1LeafFull { contents: -1, visibility_offset: Some(0), bounds: Bounds { min: vec3(0.0,0.0,0.0), max: vec3(1.0,1.0,1.0) }, faces: IndexRange { first: 0, count: 0 }, ambient_sound: [0,0,0,0] };
        assert_eq!(full.contents, -1);
        let _ = BspEdge { vertices: [0, 1] };
        let _ = BspLighting::Luminance8 { samples: vec![] };
    }

    #[test]
    fn distance_to_plane() {
        let p = BspPlane { plane: plane(vec3(0.0, 0.0, 1.0), 10.0), plane_type: 2, signbits: 0 };
        assert!((p.distance_to(vec3(0.0, 0.0, 15.0)) - 5.0).abs() < 1e-6);
    }
}

// ---------------------------------------------------------------------------
// Codec-full geometry, decoded models, and scene snapshots.
// Port of the remaining `src/contracts/scene.ts` surfaces.

/// `IndexedModelSkin` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedModelSkin {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

/// `ModelTransform` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTransform {
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: Vec3,
}

/// `Q2LightgridChild` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2LightgridChild {
    Occluded,
    Leaf { index: i32 },
    Node { index: i32 },
}

/// `Q2LightgridNode` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LightgridNode {
    pub point: Vec3,
    pub children: [Q2LightgridChild; 8],
}

/// `Q2LightgridSample` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightgridSample {
    pub style: i32,
    pub rgb: Vec3,
}

/// `Q2LightgridLeaf` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightgridLeaf {
    pub min: Vec3,
    pub size: Vec3,
    pub first_sample: i32,
    pub point_count: i32,
}

/// `Q2Lightgrid` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Lightgrid {
    pub spacing: Vec3,
    pub scale: Vec3,
    pub min: Vec3,
    pub size: Vec3,
    pub style_count: i32,
    pub root: Q2LightgridChild,
    pub nodes: Vec<Q2LightgridNode>,
    pub leaves: Vec<Q2LightgridLeaf>,
    /// Every grid point has `style_count` entries; style 255 means no sample.
    pub samples: Vec<Q2LightgridSample>,
}

/// `Q3BspLightmap` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspLightmap {
    pub image: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub origin: Vec3,
    pub vectors: [Vec3; 3],
}

/// `Q3BspFog` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspFog {
    pub shader: String,
    pub brush: i32,
    pub visible_side: i32,
}

/// `Q3LightGridPoint` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3LightGridPoint {
    pub ambient: Vec3,
    pub directed: Vec3,
    pub lat_long: Vec2,
}

/// `BspFace` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspFace {
    pub plane: i32,
    pub back: bool,
    pub edges: IndexRange,
    pub texture_info: i32,
    pub styles: Vec<i32>,
    pub lighting_offset: Option<i32>,
}

/// `BspNode` with bounds and faces (full `src/contracts/scene.ts` shape).
#[derive(Clone, Debug, PartialEq)]
pub struct BspNodeFull {
    pub plane: i32,
    pub children: [BspChild; 2],
    pub bounds: Bounds,
    pub faces: IndexRange,
}

/// `Q1TextureInfo` with projection and flags (full shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1TextureInfoFull {
    pub projection: TextureProjection,
    pub texture: i32,
    pub flags: i32,
}

/// `Q1WorldModel` with origin (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WorldModelFull {
    pub bounds: Bounds,
    pub origin: Vec3,
    pub headnodes: Vec<i32>,
    pub visible_leaves: i32,
    pub faces: IndexRange,
}

/// `Bsp29`/`bsp2`/`2psb`/`quake64` format tag of
/// `Q1WorldGeometry` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1WorldFormat {
    Bsp29,
    Bsp2,
    TwoPsc,
    Quake64,
}

impl Q1WorldFormat {
    pub fn name(self) -> &'static str {
        match self {
            Q1WorldFormat::Bsp29 => "bsp29",
            Q1WorldFormat::Bsp2 => "bsp2",
            Q1WorldFormat::TwoPsc => "2psb",
            Q1WorldFormat::Quake64 => "quake64",
        }
    }

    pub fn from_name(name: &str) -> Option<Q1WorldFormat> {
        match name {
            "bsp29" => Some(Q1WorldFormat::Bsp29),
            "bsp2" => Some(Q1WorldFormat::Bsp2),
            "2psb" => Some(Q1WorldFormat::TwoPsc),
            "quake64" => Some(Q1WorldFormat::Quake64),
            _ => None,
        }
    }
}

/// `Q1WorldGeometry` with every codec field (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WorldGeometryFull {
    pub format: Q1WorldFormat,
    pub entities: String,
    pub planes: Vec<BspPlane>,
    pub vertices: Vec<Vec3>,
    pub edges: Vec<BspEdge>,
    pub surface_edges: Vec<i32>,
    pub nodes: Vec<BspNodeFull>,
    pub leaves: Vec<Q1LeafFull>,
    pub leaf_faces: Vec<i32>,
    pub textures: Vec<Option<Q1MipTexture>>,
    pub texture_info: Vec<Q1TextureInfoFull>,
    pub faces: Vec<BspFace>,
    pub models: Vec<Q1WorldModelFull>,
    pub clipnodes: Vec<Q1ClipNode>,
    pub visibility: Vec<u8>,
    pub lighting: BspLighting,
    /// BSPX BRUSHLIST is optional source data, never inferred authored geometry.
    pub decoupled_lightmaps: Option<Vec<DecoupledLightmap>>,
    pub brush_list: Option<Vec<Q1BrushListModel>>,
    pub extensions: Vec<BspExtension>,
}

/// `Q2TextureInfo` with projection and next link (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TextureInfoFull {
    pub name: String,
    pub flags: i32,
    pub value: i32,
    pub material: String,
    pub projection: TextureProjection,
    pub next: Option<i32>,
}

/// `Q2Leaf` with bounds and faces (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LeafFull {
    pub contents: i32,
    pub merged_contents: i32,
    pub cluster: i32,
    pub area: i32,
    pub bounds: Bounds,
    pub faces: IndexRange,
    pub brushes: IndexRange,
}

/// `Q2Area` with an index range (full shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AreaFull {
    pub portals: IndexRange,
}

/// `Q2Brush` with an index range (full shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2BrushFull {
    pub sides: IndexRange,
    pub contents: i32,
}

/// `Q2WorldModel` with origin and faces (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldModelFull {
    pub bounds: Bounds,
    pub origin: Vec3,
    pub headnode: i32,
    pub faces: IndexRange,
}

/// `ibsp38`/`qbsp` format tag of `Q2WorldGeometry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2WorldFormat {
    Ibsp38,
    Qbsp,
}

impl Q2WorldFormat {
    pub fn name(self) -> &'static str {
        match self {
            Q2WorldFormat::Ibsp38 => "ibsp38",
            Q2WorldFormat::Qbsp => "qbsp",
        }
    }

    pub fn from_name(name: &str) -> Option<Q2WorldFormat> {
        match name {
            "ibsp38" => Some(Q2WorldFormat::Ibsp38),
            "qbsp" => Some(Q2WorldFormat::Qbsp),
            _ => None,
        }
    }
}

/// `Q2WorldGeometry` with every codec field (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldGeometryFull {
    pub format: Q2WorldFormat,
    pub entities: String,
    pub planes: Vec<BspPlane>,
    pub vertices: Vec<Vec3>,
    pub edges: Vec<BspEdge>,
    pub surface_edges: Vec<i32>,
    pub nodes: Vec<BspNodeFull>,
    pub leaves: Vec<Q2LeafFull>,
    pub leaf_faces: Vec<i32>,
    pub leaf_brushes: Vec<i32>,
    pub texture_info: Vec<Q2TextureInfoFull>,
    pub faces: Vec<BspFace>,
    pub brushes: Vec<Q2BrushFull>,
    pub brush_sides: Vec<Q2BrushSide>,
    pub models: Vec<Q2WorldModelFull>,
    pub areas: Vec<Q2AreaFull>,
    pub area_portals: Vec<Q2AreaPortal>,
    pub visibility: Option<Q2Visibility>,
    pub lighting: BspLighting,
    pub lightgrid: Option<Q2Lightgrid>,
    pub decoupled_lightmaps: Option<Vec<DecoupledLightmap>>,
    pub extensions: Vec<BspExtension>,
}

/// `Q3WorldGeometry.nodes[]` (`Omit<BspNode, "faces">` in
/// `src/contracts/scene.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspNode {
    pub plane: i32,
    pub children: [BspChild; 2],
    pub bounds: Bounds,
}

/// `Q3BspVertex` with texture, normal, and color (full shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspVertexFull {
    pub position: Vec3,
    pub tex_coord: Vec2,
    pub lightmap_coord: Vec2,
    pub normal: Vec3,
    pub color: Vec4,
}

/// `Q3BspLeaf` with index ranges (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspLeafFull {
    pub cluster: i32,
    pub area: i32,
    pub bounds: Bounds,
    pub surfaces: IndexRange,
    pub brushes: IndexRange,
}

/// `Q3BspModel` with index ranges (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspModelFull {
    pub bounds: Bounds,
    pub surfaces: IndexRange,
    pub brushes: IndexRange,
}

/// `Q3WorldGeometry.brushes[]` with an index range (full shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspBrushFull {
    pub sides: IndexRange,
    pub shader: i32,
}

/// `Q3WorldGeometry.brushSides[]` (full shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3BspBrushSideFull {
    pub plane: i32,
    pub shader: i32,
}

/// `Q3BspSurface` with its lightmap (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BspSurfaceFull {
    pub shader: i32,
    pub fog: i32,
    pub vertices: IndexRange,
    pub indices: IndexRange,
    pub lightmap: Q3BspLightmap,
    pub kind: Q3BspSurfaceKind,
    pub width: i32,
    pub height: i32,
}

/// `Q3WorldGeometry` with every codec field (full shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3WorldGeometryFull {
    pub entities: String,
    pub shaders: Vec<Q3BspShader>,
    pub planes: Vec<BspPlane>,
    pub nodes: Vec<Q3BspNode>,
    pub leaves: Vec<Q3BspLeafFull>,
    pub leaf_surfaces: Vec<i32>,
    pub leaf_brushes: Vec<i32>,
    pub models: Vec<Q3BspModelFull>,
    pub brushes: Vec<Q3BspBrushFull>,
    pub brush_sides: Vec<Q3BspBrushSideFull>,
    pub vertices: Vec<Q3BspVertexFull>,
    pub indices: Vec<i32>,
    pub fogs: Vec<Q3BspFog>,
    pub surfaces: Vec<Q3BspSurfaceFull>,
    pub lightmaps: Vec<Vec<u8>>,
    pub light_grid: Vec<Q3LightGridPoint>,
    pub visibility: Option<Q3BspVisibility>,
}

/// `DecodedWorld` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum DecodedWorld {
    Q1(Q1WorldGeometryFull),
    Q2(Q2WorldGeometryFull),
    Q3(Q3WorldGeometryFull),
}

/// `ModelVertex` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelVertex {
    pub position: Vec3,
    pub normal: Vec3,
}

/// `ModelFrame` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelFrame {
    pub name: String,
    pub bounds: Bounds,
    pub origin: Vec3,
    pub vertices: Vec<ModelVertex>,
}

/// `TimedFrames<T>` in `src/contracts/scene.ts`.
/// `interval_seconds` is the cumulative endpoint stored by the
/// source format.
#[derive(Clone, Debug, PartialEq)]
pub enum TimedFrames<T> {
    Single { frame: T },
    Group { frames: Vec<TimedFrameEntry<T>> },
}

/// One entry of a `TimedFrames::Group`.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedFrameEntry<T> {
    pub interval_seconds: f64,
    pub frame: T,
}

/// `PackedAliasVertex` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackedAliasVertex {
    pub position: [f64; 3],
    pub normal_index: i32,
}

/// `Q1AliasFrame` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1AliasFrame {
    pub name: String,
    pub bounds: Bounds,
    pub origin: Vec3,
    pub vertices: Vec<ModelVertex>,
    pub compressed_bounds: [PackedAliasVertex; 2],
    pub compressed_vertices: Vec<PackedAliasVertex>,
}

/// `Q1AliasFrameSet` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1AliasFrameSet {
    Single { frame: Q1AliasFrame },
    Group {
        bounds: Bounds,
        compressed_bounds: [PackedAliasVertex; 2],
        frames: Vec<TimedFrameEntry<Q1AliasFrame>>,
    },
}

/// `Q1AliasModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1AliasModel {
    pub bounds: Bounds,
    pub flags: i64,
    pub sync: ModelSync,
    pub eye_position: Vec3,
    pub scale: Vec3,
    pub scale_origin: Vec3,
    pub bounding_radius: f64,
    pub size: f64,
    pub skin_width: i32,
    pub skin_height: i32,
    pub skins: Vec<TimedFrames<Vec<u8>>>,
    pub texture_coordinates: Vec<AliasTexCoord>,
    pub triangles: Vec<Q1AliasTriangle>,
    pub frames: Vec<Q1AliasFrameSet>,
}

/// `Q1AliasModel.sync` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSync {
    Synchronized,
    Random,
}

impl ModelSync {
    pub fn name(self) -> &'static str {
        match self {
            ModelSync::Synchronized => "synchronized",
            ModelSync::Random => "random",
        }
    }

    pub fn from_name(name: &str) -> Option<ModelSync> {
        match name {
            "synchronized" => Some(ModelSync::Synchronized),
            "random" => Some(ModelSync::Random),
            _ => None,
        }
    }
}

/// One texture coordinate of `Q1AliasModel` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AliasTexCoord {
    pub on_seam: bool,
    pub s: f64,
    pub t: f64,
}

/// One triangle of `Q1AliasModel` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1AliasTriangle {
    pub front: bool,
    pub vertices: [i32; 3],
}

/// `SpriteFrame` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SpriteFrame {
    pub width: i32,
    pub height: i32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub pixels: Vec<u8>,
}

/// `Q1SpriteModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SpriteModel {
    pub bounds: Bounds,
    pub orientation: i32,
    pub max_width: i32,
    pub max_height: i32,
    pub bounding_radius: f64,
    pub sync: ModelSync,
    pub beam_length: f64,
    pub frames: Vec<TimedFrames<SpriteFrame>>,
}

/// One frame of `Q2SpriteModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpriteFrame {
    pub image: String,
    pub width: i32,
    pub height: i32,
    pub origin_x: i32,
    pub origin_y: i32,
}

/// `Q2SpriteModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpriteModel {
    pub bounds: Bounds,
    pub frames: Vec<Q2SpriteFrame>,
}

/// `SpriteModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SpriteModel {
    Q1(Q1SpriteModel),
    Q2(Q2SpriteModel),
}

/// `Q2AliasFrame` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AliasFrame {
    pub name: String,
    pub bounds: Bounds,
    pub origin: Vec3,
    pub vertices: Vec<ModelVertex>,
    pub scale: Vec3,
    pub translation: Vec3,
    pub compressed_vertices: Vec<PackedAliasVertex>,
}

/// `Q2AliasModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AliasModel {
    pub bounds: Bounds,
    pub skin_width: i32,
    pub skin_height: i32,
    pub skins: Vec<String>,
    pub texture_coordinates: Vec<Vec2>,
    pub triangles: Vec<Q2AliasTriangle>,
    pub frames: Vec<Q2AliasFrame>,
    pub gl_commands: Vec<i32>,
}

/// One triangle of `Q2AliasModel` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AliasTriangle {
    pub vertices: [i32; 3],
    pub tex_coords: [i32; 3],
}

/// `ModelTag` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTag {
    pub name: String,
    pub origin: Vec3,
    pub axis: Axis,
}

/// One surface of `Q3MeshModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MeshSurface {
    pub name: String,
    pub shaders: Vec<String>,
    pub texture_coordinates: Vec<Vec2>,
    pub indices: Vec<i32>,
    pub frames: Vec<Vec<ModelVertex>>,
}

/// `Q3MeshModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MeshModel {
    pub name: String,
    pub frames: Vec<Q3MeshFrameHeader>,
    pub tags: Vec<Vec<ModelTag>>,
    pub surfaces: Vec<Q3MeshSurface>,
}

/// One frame header of `Q3MeshModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MeshFrameHeader {
    pub name: String,
    pub bounds: Bounds,
    pub local_origin: Vec3,
    pub radius: f64,
}

/// `Md5Joint` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Joint {
    pub name: String,
    pub parent: i32,
    pub scale_positions: bool,
}

/// `Md4Bone` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md4Bone {
    pub matrix: [Vec4; 3],
}

/// `Md4Frame` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Frame {
    pub bounds: Bounds,
    pub local_origin: Vec3,
    pub radius: f64,
    pub bones: Vec<Md4Bone>,
}

/// `Md4Weight` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md4Weight {
    pub bone_index: i32,
    pub bone_weight: f64,
    pub offset: Vec3,
}

/// `Md4Vertex` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Vertex {
    pub normal: Vec3,
    pub tex_coords: Vec2,
    pub weights: Vec<Md4Weight>,
}

/// `Md4Surface` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Surface {
    pub name: String,
    pub shader: String,
    pub vertices: Vec<Md4Vertex>,
    pub triangles: Vec<[i32; 3]>,
    pub bone_references: Vec<i32>,
}

/// `Md4Model` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Model {
    pub version: i32,
    pub name: String,
    pub num_bones: i32,
    pub byte_length: i32,
    pub frames: Vec<Md4Frame>,
    pub lods: Vec<Md4Lod>,
}

/// One LOD of `Md4Model` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Lod {
    pub surfaces: Vec<Md4Surface>,
}

/// `SkeletonJointPose` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeletonJointPose {
    pub position: Vec3,
    pub orientation: Vec4,
    pub scale: f64,
}

/// `Md5Model` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Model {
    pub joints: Vec<Md5Joint>,
    pub frame_rate: i32,
    pub frames: Vec<Md5Frame>,
    pub meshes: Vec<Md5Mesh>,
    /// Q2 replacement skins come from the MD2 skin list,
    /// independently of mesh.shader.
    pub skin_selection: Md5SkinSelection,
}

/// One frame of `Md5Model` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Frame {
    pub bounds: Bounds,
    pub joints: Vec<SkeletonJointPose>,
}

/// One mesh of `Md5Model` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Mesh {
    pub shader: String,
    pub vertices: Vec<Md5MeshVertex>,
    pub indices: Vec<i32>,
    pub weights: Vec<Md5MeshWeight>,
}

/// One vertex of an `Md5Model` mesh in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md5MeshVertex {
    pub tex_coord: Vec2,
    pub normal: Vec3,
    pub weights: IndexRange,
}

/// One weight of an `Md5Model` mesh in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md5MeshWeight {
    pub joint: i32,
    pub bias: f64,
    pub position: Vec3,
}

/// `Md5Model.skinSelection` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Md5SkinSelection {
    MeshShaders,
    Q1MdlReplacement {
        mesh_skin_groups: Vec<Vec<TimedFrames<String>>>,
        flags: i64,
        timing: Md5SkinTiming,
    },
    Q2Md2Replacement {
        skins: Vec<String>,
        source_frame_count: i32,
        scale_source: Option<String>,
        diagnostics: Vec<String>,
    },
}

/// `Md5Model.skinSelection.timing` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Md5SkinTiming {
    EntityFrame,
    ElapsedTime { frame_rate: i32 },
}

/// `ModelReplacement` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelReplacement {
    pub resource: ResolvedResourceReferenceStripped,
    pub model: Md5Model,
}

/// `DecodedModel` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum DecodedModel {
    Q1Alias {
        model: Q1AliasModel,
        replacement: Option<ModelReplacement>,
    },
    Q2Alias {
        model: Q2AliasModel,
        replacement: Option<ModelReplacement>,
    },
    Sprite(SpriteModel),
    Q3Mesh(Q3MeshModel),
    Md4(Md4Model),
    Md5(Md5Model),
    BrushModel { world: DecodedWorld, model: i32 },
}

/// `SceneEntity.flags` kind in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneFlagsKind {
    Q1,
    Q2,
    Q3,
}

impl SceneFlagsKind {
    pub fn name(self) -> &'static str {
        match self {
            SceneFlagsKind::Q1 => "q1",
            SceneFlagsKind::Q2 => "q2",
            SceneFlagsKind::Q3 => "q3",
        }
    }

    pub fn from_name(name: &str) -> Option<SceneFlagsKind> {
        match name {
            "q1" => Some(SceneFlagsKind::Q1),
            "q2" => Some(SceneFlagsKind::Q2),
            "q3" => Some(SceneFlagsKind::Q3),
            _ => None,
        }
    }
}

/// `SceneEntity` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEntity {
    pub opacity: Option<f64>,
    pub actor: Option<ActorId>,
    pub resource: ResolvedResourceReferenceStripped,
    pub model: DecodedModel,
    pub transform: ModelTransform,
    pub previous_origin: Vec3,
    pub pose: ModelPose,
    pub skin: i32,
    pub color: Vec4,
    pub shader_time: SourceTime,
    pub flags: SceneEntityFlags,
    pub lighting_origin: Vec3,
    pub shadow_plane: i32,
    pub attachments: Vec<SceneEntityAttachment>,
}

/// `SceneEntity.flags` in `src/contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneEntityFlags {
    pub kind: SceneFlagsKind,
    pub bits: i64,
}

/// One attachment of `SceneEntity` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEntityAttachment {
    pub tag: String,
    pub entity: Box<SceneEntity>,
}

/// `SceneSnapshot` in `src/contracts/scene.ts` ("A retained
/// presentation sample. Simulation and guest state remain with their
/// owners.").
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSnapshot {
    pub session: SessionId,
    pub time: SourceTime,
    pub world: Option<SceneSnapshotWorld>,
    pub entities: Vec<SceneEntity>,
    pub lights: Vec<SceneLight>,
    pub particles: Vec<SceneParticle>,
    pub light_styles: Vec<SceneLightStyle>,
    pub area_bits: Option<Vec<u8>>,
}

/// `SceneSnapshot.world` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSnapshotWorld {
    pub resource: ResolvedResourceReferenceStripped,
    pub geometry: DecodedWorld,
}

#[cfg(test)]
mod scene_full_tests {
    use super::*;
    use crate::math::vec3;

    #[test]
    fn timed_frames_variants() {
        let single = TimedFrames::Single { frame: 7 };
        assert!(matches!(single, TimedFrames::Single { frame: 7 }));
        let group = TimedFrames::Group {
            frames: vec![TimedFrameEntry { interval_seconds: 0.1, frame: 1 }],
        };
        assert!(matches!(group, TimedFrames::Group { frames } if frames.len() == 1));
    }

    #[test]
    fn sync_and_format_names() {
        assert_eq!(Q1WorldFormat::Bsp29.name(), "bsp29");
        assert_eq!(Q1WorldFormat::from_name("quake64"), Some(Q1WorldFormat::Quake64));
        assert_eq!(Q1WorldFormat::from_name("bad"), None);
        assert_eq!(Q2WorldFormat::Ibsp38.name(), "ibsp38");
        assert_eq!(ModelSync::Synchronized.name(), "synchronized");
        assert_eq!(ModelSync::from_name("random"), Some(ModelSync::Random));
        assert_eq!(SceneFlagsKind::from_name("q3"), Some(SceneFlagsKind::Q3));
    }

    #[test]
    fn lightgrid_and_snapshot_shapes() {
        let grid = Q2Lightgrid {
            spacing: vec3(64.0, 64.0, 64.0),
            scale: vec3(1.0, 1.0, 1.0),
            min: vec3(0.0, 0.0, 0.0),
            size: vec3(128.0, 128.0, 128.0),
            style_count: 1,
            root: Q2LightgridChild::Occluded,
            nodes: vec![],
            leaves: vec![],
            samples: vec![Q2LightgridSample { style: 255, rgb: vec3(0.0, 0.0, 0.0) }],
        };
        assert_eq!(grid.style_count, 1);
        let pose = ModelPose::Frame { frame: 0, previous_frame: 1, back_lerp: 0.5 };
        assert!(matches!(pose, ModelPose::Frame { back_lerp, .. } if back_lerp == 0.5));
    }

    #[test]
    fn bsp_face_and_full_geometry_shapes() {
        let face = BspFace {
            plane: 0,
            back: false,
            edges: IndexRange { first: 0, count: 3 },
            texture_info: 0,
            styles: vec![0],
            lighting_offset: None,
        };
        assert_eq!(face.edges.count, 3);
        let geometry = Q1WorldGeometryFull {
            format: Q1WorldFormat::Bsp29,
            entities: String::new(),
            planes: vec![],
            vertices: vec![],
            edges: vec![],
            surface_edges: vec![],
            nodes: vec![],
            leaves: vec![],
            leaf_faces: vec![],
            textures: vec![],
            texture_info: vec![],
            faces: vec![],
            models: vec![],
            clipnodes: vec![],
            visibility: vec![],
            lighting: BspLighting::Luminance8 { samples: vec![] },
            decoupled_lightmaps: None,
            brush_list: None,
            extensions: vec![],
        };
        assert!(matches!(DecodedWorld::Q1(geometry), DecodedWorld::Q1(_)));
    }
}
