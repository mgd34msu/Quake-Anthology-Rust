// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation graph construction from parsed AAS/Kex assets.
//! Port of `navigationFromAsset` in `bots/navigation/graph.ts`.
//!
//! The world is staged behind `NavWorld` (trace + contents);
//! the live scene providers implement it later.

use std::collections::HashMap;

use quake_contracts::math::{vec3, Vec3};
use quake_contracts::scene::{DecodedWorld, Q3BspSurfaceKind};

use super::aas::AasAsset;
use super::nav::{KexKind, KexNavigationAsset, TraversalHint};
use super::{
    aas_travel_mode, at, crouched_profile, distance, kex_travel_mode, midpoint,
    navigation_clusters, translated, validate_profile, NavKind, NavigationEdge,
    NavigationEntityBinding, NavigationNode, NavigationProfile, NavigationSource, TravelMode,
};

/// Staged world queries the graph builder needs (scene trace +
/// point contents).
pub trait NavWorld {
    /// Fills a trace outcome; fields mirror `TraceResult` gates in
    /// `graph.ts` (`startSolid`, `allSolid`, `fraction`, `end`).
    fn trace_for(&self, profile: &NavigationProfile, start: Vec3, end: Vec3) -> TraceOutcome;
    /// `contents(world, profile, point)` mapped to nav content bits.
    fn contents_for(&self, profile: &NavigationProfile, point: Vec3) -> u32;
}

/// Staged `TraceResult` subset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOutcome {
    pub start_solid: bool,
    pub all_solid: bool,
    pub fraction: f32,
    pub end: Vec3,
    /// Other than `None`, `contact.kind === "plane"` with this z of
    /// the plane normal.
    pub plane_normal_z: Option<f32>,
    /// Actor id when `hit.kind === "actor"`.
    pub hit_actor: Option<u32>,
}

/// Parsed navigation asset, either generation.
pub enum NavAsset<'a> {
    Aas(&'a AasAsset),
    Kex(&'a KexNavigationAsset),
}

/// Map identity (`NavigationMapIdentity` value subset).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavMapIdentity {
    pub name: String,
    pub format: String,
    pub digest: String,
}

/// Built navigation graph (value subset). Profile and asset are
/// borrowed by the caller.
#[derive(Clone, Debug)]
pub struct NavigationGraph {
    pub map: NavMapIdentity,
    pub profile: NavigationProfile,
    pub nodes: Vec<NavigationNode>,
    pub edges: Vec<NavigationEdge>,
    pub clusters: Vec<Vec<u32>>,
    pub rejected: Vec<(NavigationSource, String)>,
}

/// Builds the navigation graph from a parsed asset, exactly like
/// `navigationFromAsset`: AAS areas become nodes with reach edges;
/// Kex nodes/links become nodes/edges with lifted hints.
pub fn navigation_from_asset(
    asset: &NavAsset,
    profile: &NavigationProfile,
    world: &dyn NavWorld,
) -> Result<NavigationGraph, String> {
    validate_profile(profile)?;
    let mut nodes: Vec<NavigationNode> = Vec::new();
    let mut edges: Vec<NavigationEdge> = Vec::new();
    match asset {
        NavAsset::Aas(asset) => {
            for number in 1..asset.areas.len() {
                let area = at(&asset.areas, number)?;
                let setting = at(&asset.settings, number)?;
                let posture = if (setting.presence & 2) == 0 && (setting.presence & 4) != 0 {
                    crouched_profile(profile).unwrap_or_else(|| profile.clone())
                } else {
                    profile.clone()
                };
                let mut origin = area.center;
                if setting.flags & 1 != 0 {
                    let floor_end = vec3(
                        area.center.x,
                        area.center.y,
                        area.bounds.min.z + posture.shape_bounds.min.z
                            - profile.maximum_step as f32,
                    );
                    let floor = world.trace_for(&posture, area.center, floor_end);
                    if !floor.start_solid
                        && !floor.all_solid
                        && floor.fraction < 1.0
                        && floor
                            .plane_normal_z
                            .map(|z| z >= profile.minimum_floor_normal as f32)
                            .unwrap_or(false)
                    {
                        origin = floor.end;
                    } else {
                        for index in setting.first_reach..setting.first_reach + setting.reach_count
                        {
                            let reach = at(&asset.reachability, index as usize)?;
                            if clear_trace(world, &posture, reach.start) {
                                origin = reach.start;
                                break;
                            }
                        }
                    }
                }
                nodes.push(NavigationNode {
                    id: number as u32,
                    origin,
                    bounds: area.bounds,
                    radius: 0.0,
                    contents: world.contents_for(profile, origin),
                    flags: setting.flags as u32,
                    presence: setting.presence as u32,
                    source_cluster: Some(setting.cluster as u32),
                    source: NavigationSource::Aas {
                        area: number as u32,
                        reachability: None,
                    },
                });
                for index in setting.first_reach..setting.first_reach + setting.reach_count {
                    let reach = at(&asset.reachability, index as usize)?;
                    let mode = aas_travel_mode(reach.travel_type as u32);
                    if reach.area == 0 {
                        continue;
                    }
                    let moving = matches!(
                        mode,
                        TravelMode::Mover | TravelMode::Teleport | TravelMode::JumpPad
                    );
                    let model = if mode == TravelMode::Mover {
                        Some(reach.face & 0xffff)
                    } else {
                        None
                    };
                    edges.push(NavigationEdge {
                        id: index as u32,
                        from: number as u32,
                        to: reach.area as u32,
                        mode,
                        start: reach.start,
                        end: reach.end,
                        travel_seconds: (std::cmp::max(1, reach.travel_time as i32) as f64) / 100.0,
                        source_travel_type: reach.travel_type as u32,
                        source_flags: 0,
                        hint: None,
                        entity: if moving {
                            Some(NavigationEntityBinding {
                                model,
                                bounds: area.bounds,
                                raw: vec![reach.face, reach.edge],
                            })
                        } else {
                            None
                        },
                        source: NavigationSource::Aas {
                            area: number as u32,
                            reachability: Some(index as u32),
                        },
                    });
                }
            }
        }
        NavAsset::Kex(asset) => {
            let rise = -profile.shape_bounds.min.z;
            let lift = |p: Vec3| vec3(p.x, p.y, p.z + rise);
            for (number, node) in asset.nodes.iter().enumerate() {
                nodes.push(NavigationNode {
                    id: number as u32,
                    origin: lift(node.origin),
                    bounds: translated(lift(node.origin), profile.shape_bounds),
                    radius: node.radius as f32,
                    contents: world.contents_for(profile, lift(node.origin)),
                    flags: node.flags as u32,
                    presence: 0,
                    source_cluster: None,
                    source: NavigationSource::Nav {
                        kind: if asset.kind == KexKind::Nav2 {
                            NavKind::Nav2
                        } else {
                            NavKind::Nav3
                        },
                        node: number as u32,
                        link: None,
                    },
                });
            }
            for (number, node) in asset.nodes.iter().enumerate() {
                for index in node.first_link..node.first_link + node.link_count {
                    let link = at(&asset.links, index as usize)?;
                    let entity = asset
                        .entities
                        .iter()
                        .find(|en| en.link as usize == index as usize);
                    let raw_hint = match link.traversal {
                        None => None,
                        Some(t) => Some(at(&asset.traversals, t as usize)?),
                    };
                    let hint = raw_hint.map(|h| TraversalHint {
                        funnel: lift(h.funnel),
                        start: lift(h.start),
                        end: lift(h.end),
                        ladder_plane: h.ladder_plane,
                    });
                    let start = hint
                        .as_ref()
                        .map(|h| h.start)
                        .unwrap_or_else(|| nodes[number].origin);
                    let end = hint
                        .as_ref()
                        .map(|h| h.end)
                        .unwrap_or_else(|| nodes[link.target as usize].origin);
                    let mode = kex_travel_mode(link.travel_type as u32);
                    let travel_seconds = if mode == TravelMode::Teleport {
                        0.01
                    } else {
                        (distance(start, end) * asset.heuristic as f64 / 320.0).max(0.01)
                    };
                    let entity_binding = match entity {
                        None => {
                            if matches!(
                                mode,
                                TravelMode::Teleport | TravelMode::JumpPad | TravelMode::Mover
                            ) {
                                Some(NavigationEntityBinding {
                                    model: None,
                                    bounds: nodes[number].bounds,
                                    raw: Vec::new(),
                                })
                            } else {
                                None
                            }
                        }
                        Some(entity) => {
                            let model = if asset.kind == KexKind::Nav3 {
                                entity.model.and_then(|m| {
                                    if m <= 1 || m == 255 {
                                        None
                                    } else {
                                        Some(m - if m > 255 { 2 } else { 1 })
                                    }
                                })
                            } else {
                                entity.model
                            };
                            Some(NavigationEntityBinding {
                                model,
                                bounds: entity.bounds,
                                raw: entity.tail.clone(),
                            })
                        }
                    };
                    edges.push(NavigationEdge {
                        id: index as u32,
                        from: number as u32,
                        to: link.target as u32,
                        mode,
                        start,
                        end,
                        travel_seconds,
                        source_travel_type: link.travel_type as u32,
                        source_flags: link.flags as u32,
                        hint,
                        entity: entity_binding,
                        source: NavigationSource::Nav {
                            kind: if asset.kind == KexKind::Nav2 {
                                NavKind::Nav2
                            } else {
                                NavKind::Nav3
                            },
                            node: number as u32,
                            link: Some(index as u32),
                        },
                    });
                }
            }
        }
    }
    let clusters = navigation_clusters(&nodes, &edges);
    let rejected = edges
        .iter()
        .filter(|edge| edge.mode == TravelMode::Unknown)
        .map(|edge| {
            (
                edge.source,
                format!("Unsupported source travel type {}", edge.source_travel_type),
            )
        })
        .collect();
    Ok(NavigationGraph {
        // `map` is filled by the caller from the world identity.
        map: NavMapIdentity::default(),
        profile: profile.clone(),
        nodes,
        edges,
        clusters,
        rejected,
    })
}

/// `clear(world, profile, start, start)` for the AAS origin gate.
fn clear_trace(world: &dyn NavWorld, profile: &NavigationProfile, point: Vec3) -> bool {
    let result = world.trace_for(profile, point, point);
    !result.start_solid && !result.all_solid && result.fraction == 1.0
}

/// `clear` helper (`helpers.ts`): the `trace_for` leg over
/// `NavWorld` with the `!startSolid && !allSolid && fraction == 1`
/// gate. Construction reuses it for node insertion and edge
/// passability; contents/trace providers stay caller-provided
/// (host remainder for scene queries).
fn clear(world: &dyn NavWorld, profile: &NavigationProfile, start: Vec3, end: Vec3) -> bool {
    let result = world.trace_for(profile, start, end);
    !result.start_solid && !result.all_solid && result.fraction == 1.0
}

// ---------------------------------------------------------------------------
// Constructed navigation (`bots/navigation/construct.ts`).
// Geometry sampling (polygon/patch ground-face probes and leaf
// centers over `DecodedWorld`) is ported here as
// [`geometry_candidates`] / [`leaf_candidates`]; the live layer
// owns grounding, deduplication, edge linking, connection
// resolution, and clustering over the sampled candidates.
// ---------------------------------------------------------------------------

/// Construction limits (`constructNavigation` options).
#[derive(Clone, Debug, PartialEq)]
pub struct ConstructionLimits {
    pub spacing: f64,
    pub link_distance: f64,
    pub maximum_nodes: usize,
}

impl ConstructionLimits {
    /// Defaults: `spacing 48`, `linkDistance spacing * 2.1`,
    /// `maximumNodes 100000`.
    pub fn defaults() -> Self {
        let spacing = 48.0;
        Self {
            spacing,
            link_distance: spacing * 2.1,
            maximum_nodes: 100_000,
        }
    }
}

/// One ground-face candidate (geometry-sampling product).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstructionCandidate {
    pub point: Vec3,
    pub source: NavigationSource,
}

/// Host connection endpoints (`NavigationConnection`).
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationConnection {
    pub from: Vec3,
    pub to: Vec3,
    pub mode: TravelMode,
    pub id: u32,
    pub travel_seconds: f64,
    pub source_travel_type: u32,
    pub hint: Option<TraversalHint>,
    pub entity: Option<NavigationEntityBinding>,
}

/// Validates `spacing` / `linkDistance` / `maximumNodes`
/// (`RangeError "Invalid navigation construction limits"`).
pub fn validate_construction_limits(limits: &ConstructionLimits) -> Result<(), String> {
    if !limits.spacing.is_finite()
        || limits.spacing < 8.0
        || !limits.link_distance.is_finite()
        || limits.link_distance < limits.spacing
        || limits.maximum_nodes < 1
    {
        return Err("Invalid navigation construction limits".to_string());
    }
    Ok(())
}

/// Node dedup key (`constructNavigation` insert): 8-unit XY,
/// 4-unit Z quantization.
pub fn node_dedup_key(origin: Vec3) -> String {
    format!(
        "{}:{}:{}",
        (origin.x as f64 / 8.0).round() as i64,
        (origin.y as f64 / 8.0).round() as i64,
        (origin.z as f64 / 4.0).round() as i64
    )
}

fn key_number(value: f32) -> String {
    if value == 0.0 && value.is_sign_negative() {
        "-0".to_string()
    } else {
        format!("{value}")
    }
}

/// Grounded-trace cache key (`keyNumber` with `-0` sensitivity).
pub fn grounded_key(crouched: bool, point: Vec3) -> String {
    format!(
        "{}:{}:{}:{}",
        if crouched { "c" } else { "s" },
        key_number(point.x),
        key_number(point.y),
        key_number(point.z)
    )
}

/// `grounded` (`constructNavigation`): drops from above the
/// profile height to the profile floor, accepting only plane
/// hits steep enough for the profile.
pub fn grounded(world: &dyn NavWorld, profile: &NavigationProfile, point: Vec3) -> Option<Vec3> {
    let height = -(profile.shape_bounds.min.z as f64);
    let end = Vec3 {
        x: point.x,
        y: point.y,
        z: (point.z as f64 + height - profile.maximum_step - 4.0) as f32,
    };
    let start = Vec3 {
        x: point.x,
        y: point.y,
        z: (point.z as f64 + height + profile.maximum_step + 2.0) as f32,
    };
    let mut result = world.trace_for(profile, start, end);
    if result.start_solid {
        let retry = Vec3 {
            x: point.x,
            y: point.y,
            z: (point.z as f64 + height + 1.0) as f32,
        };
        result = world.trace_for(profile, retry, end);
    }
    if result.start_solid || result.all_solid || result.fraction == 1.0 {
        return None;
    }
    match result.plane_normal_z {
        Some(normal_z) if normal_z >= profile.minimum_floor_normal as f32 => Some(result.end),
        _ => None,
    }
}

/// Edge mode derivation (`constructNavigation` link loop):
/// swim/ladder by content bits, jump/drop by rise, crouch by
/// presence, else walk; `None` when the profile cannot traverse
/// the mode (or the drop exceeds its envelope).
pub fn edge_mode(
    from_contents: u32,
    to_contents: u32,
    rise: f64,
    from_presence: u32,
    to_presence: u32,
    profile: &NavigationProfile,
) -> Option<TravelMode> {
    const WATER: u32 = 1;
    const LADDER: u32 = 8;
    let mode = if (from_contents & WATER) != 0 && (to_contents & WATER) != 0 {
        TravelMode::Swim
    } else if (from_contents & LADDER) != 0 && (to_contents & LADDER) != 0 {
        TravelMode::Ladder
    } else if rise > profile.maximum_step {
        TravelMode::Jump
    } else if rise < -profile.maximum_step {
        TravelMode::Drop
    } else if from_presence == 4 || to_presence == 4 {
        TravelMode::Crouch
    } else {
        TravelMode::Walk
    };
    if !profile.capabilities.contains(&mode) {
        return None;
    }
    if mode == TravelMode::Drop && -rise > profile.maximum_drop {
        return None;
    }
    Some(mode)
}

/// Edge cost (`travelSeconds`: `max(0.01, distance / 320)`).
pub fn edge_travel_seconds(from: Vec3, to: Vec3) -> f64 {
    (distance(from, to) / 320.0).max(0.01)
}

// ---------------------------------------------------------------------------
// Geometry sampling (`bots/navigation/construct.ts`): polygon/patch
// ground-face probes and leaf centers over `DecodedWorld`.
// ---------------------------------------------------------------------------

/// Decoded-world kind string (`geometry.kind` in `construct.ts`).
pub fn decoded_world_kind(geometry: &DecodedWorld) -> &'static str {
    match geometry {
        DecodedWorld::Q1(_) => "q1-bsp",
        DecodedWorld::Q2(_) => "q2-bsp",
        DecodedWorld::Q3(_) => "q3-bsp",
    }
}

/// `triangleNormal` (`construct.ts`): normalized cross of `b - a`
/// and `c - a`; a zero-length result stays the zero vector.
fn triangle_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ax = a.x as f64;
    let ay = a.y as f64;
    let az = a.z as f64;
    let bx = b.x as f64 - ax;
    let by = b.y as f64 - ay;
    let bz = b.z as f64 - az;
    let cx = c.x as f64 - ax;
    let cy = c.y as f64 - ay;
    let cz = c.z as f64 - az;
    let x = by * cz - bz * cy;
    let y = bz * cx - bx * cz;
    let z = bx * cy - by * cx;
    let length = (x * x + y * y + z * z).sqrt();
    if length == 0.0 {
        return vec3(0.0, 0.0, 0.0);
    }
    vec3(
        (x / length) as f32,
        (y / length) as f32,
        (z / length) as f32,
    )
}

/// `inside` (`construct.ts`): same-sign cross test over the
/// polygon edges with a `0.001` tolerance band.
fn point_inside_polygon(point: Vec3, polygon: &[Vec3]) -> bool {
    let px = point.x as f64;
    let py = point.y as f64;
    let mut sign = 0.0f64;
    let count = polygon.len();
    for index in 0..count {
        let a = polygon[index];
        let b = polygon[(index + 1) % count];
        let cross = (b.x as f64 - a.x as f64) * (py - a.y as f64)
            - (b.y as f64 - a.y as f64) * (px - a.x as f64);
        if cross.abs() < 0.001 {
            continue;
        }
        let next = cross.signum();
        if sign != 0.0 && next != sign {
            return false;
        }
        sign = next;
    }
    true
}

/// `polygonCandidates` (`construct.ts`): the polygon center, the
/// center-to-vertex midpoints, and the `spacing` grid points inside
/// the polygon, published in that order.
fn polygon_candidates(
    polygon: &[Vec3],
    normal: Vec3,
    spacing: f64,
    source: NavigationSource,
    out: &mut Vec<ConstructionCandidate>,
) {
    if polygon.len() < 3 || (normal.z as f64) <= 0.0 {
        return;
    }
    let count = polygon.len() as f64;
    let mut center = vec3(0.0, 0.0, 0.0);
    for point in polygon {
        center.x += point.x / count as f32;
        center.y += point.y / count as f32;
        center.z += point.z / count as f32;
    }
    out.push(ConstructionCandidate {
        point: center,
        source,
    });
    for vertex in polygon {
        out.push(ConstructionCandidate {
            point: midpoint(center, *vertex),
            source,
        });
    }
    let first = polygon[0];
    let nx = normal.x as f64;
    let ny = normal.y as f64;
    let nz = normal.z as f64;
    let plane = first.x as f64 * nx + first.y as f64 * ny + first.z as f64 * nz;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for point in polygon {
        min_x = min_x.min(point.x as f64);
        max_x = max_x.max(point.x as f64);
        min_y = min_y.min(point.y as f64);
        max_y = max_y.max(point.y as f64);
    }
    let mut x = (min_x / spacing).ceil() * spacing;
    while x <= max_x {
        let mut y = (min_y / spacing).ceil() * spacing;
        while y <= max_y {
            let point = vec3(x as f32, y as f32, ((plane - x * nx - y * ny) / nz) as f32);
            if point_inside_polygon(point, polygon) {
                out.push(ConstructionCandidate { point, source });
            }
            y += spacing;
        }
        x += spacing;
    }
}

/// `geometryCandidates` (`construct.ts`): ground-face probe
/// candidates over decoded BSP geometry. Q1/Q2 faces walk the
/// surface-edge loops with back-face flipped normals; Q3 surfaces
/// walk patch grids and triangle index triples with authored-normal
/// flips. `slope` is `profile.minimumFloorNormal`.
pub fn geometry_candidates(
    geometry: &DecodedWorld,
    spacing: f64,
    slope: f64,
) -> Result<Vec<ConstructionCandidate>, String> {
    if !spacing.is_finite() || spacing <= 0.0 {
        return Err("Invalid navigation construction limits".to_string());
    }
    let mut out: Vec<ConstructionCandidate> = Vec::new();
    match geometry {
        DecodedWorld::Q1(world) => {
            let Some(model) = world.models.first() else {
                return Err("Navigation construction requires a world model".to_string());
            };
            for index in model.faces.first..(model.faces.first + model.faces.count) {
                let face = at(&world.faces, index as usize)?;
                let plane = at(&world.planes, face.plane as usize)?;
                let sign = if face.back { -1.0 } else { 1.0 };
                let normal = vec3(
                    plane.plane.normal.x * sign,
                    plane.plane.normal.y * sign,
                    plane.plane.normal.z * sign,
                );
                if (normal.z as f64) < slope {
                    continue;
                }
                let mut polygon: Vec<Vec3> = Vec::new();
                for edge_index in face.edges.first..(face.edges.first + face.edges.count) {
                    let signed = *at(&world.surface_edges, edge_index as usize)?;
                    let edge = at(&world.edges, signed.unsigned_abs() as usize)?;
                    let vertex = at(
                        &world.vertices,
                        edge.vertices[if signed < 0 { 1 } else { 0 }] as usize,
                    )?;
                    polygon.push(*vertex);
                }
                polygon_candidates(
                    &polygon,
                    normal,
                    spacing,
                    NavigationSource::Constructed {
                        surface: Some(index as u32),
                        leaf: None,
                    },
                    &mut out,
                );
            }
        }
        DecodedWorld::Q2(world) => {
            let Some(model) = world.models.first() else {
                return Err("Navigation construction requires a world model".to_string());
            };
            for index in model.faces.first..(model.faces.first + model.faces.count) {
                let face = at(&world.faces, index as usize)?;
                let plane = at(&world.planes, face.plane as usize)?;
                let sign = if face.back { -1.0 } else { 1.0 };
                let normal = vec3(
                    plane.plane.normal.x * sign,
                    plane.plane.normal.y * sign,
                    plane.plane.normal.z * sign,
                );
                if (normal.z as f64) < slope {
                    continue;
                }
                let mut polygon: Vec<Vec3> = Vec::new();
                for edge_index in face.edges.first..(face.edges.first + face.edges.count) {
                    let signed = *at(&world.surface_edges, edge_index as usize)?;
                    let edge = at(&world.edges, signed.unsigned_abs() as usize)?;
                    let vertex = at(
                        &world.vertices,
                        edge.vertices[if signed < 0 { 1 } else { 0 }] as usize,
                    )?;
                    polygon.push(*vertex);
                }
                polygon_candidates(
                    &polygon,
                    normal,
                    spacing,
                    NavigationSource::Constructed {
                        surface: Some(index as u32),
                        leaf: None,
                    },
                    &mut out,
                );
            }
        }
        DecodedWorld::Q3(world) => {
            let Some(model) = world.models.first() else {
                return Err("Navigation construction requires a world model".to_string());
            };
            for index in model.surfaces.first..(model.surfaces.first + model.surfaces.count) {
                let surface = at(&world.surfaces, index as usize)?;
                let source = NavigationSource::Constructed {
                    surface: Some(index as u32),
                    leaf: None,
                };
                if surface.kind == Q3BspSurfaceKind::Flare {
                    continue;
                }
                if surface.kind == Q3BspSurfaceKind::Patch {
                    for row in 0..(surface.height - 1) {
                        for column in 0..(surface.width - 1) {
                            let first = surface.vertices.first + row * surface.width + column;
                            let polygon = [
                                at(&world.vertices, first as usize)?.position,
                                at(&world.vertices, (first + 1) as usize)?.position,
                                at(&world.vertices, (first + surface.width + 1) as usize)?.position,
                                at(&world.vertices, (first + surface.width) as usize)?.position,
                            ];
                            let mut normal = triangle_normal(polygon[0], polygon[1], polygon[2]);
                            let authored = at(&world.vertices, first as usize)?.normal;
                            if normal.x * authored.x + normal.y * authored.y + normal.z * authored.z
                                < 0.0
                            {
                                normal = vec3(-normal.x, -normal.y, -normal.z);
                            }
                            if (normal.z as f64) >= slope {
                                polygon_candidates(&polygon, normal, spacing, source, &mut out);
                            }
                        }
                    }
                } else {
                    let mut offset = surface.indices.first;
                    while offset + 2 < surface.indices.first + surface.indices.count {
                        let slots = [
                            surface.vertices.first + at(&world.indices, offset as usize)?,
                            surface.vertices.first + at(&world.indices, (offset + 1) as usize)?,
                            surface.vertices.first + at(&world.indices, (offset + 2) as usize)?,
                        ];
                        let polygon = [
                            at(&world.vertices, slots[0] as usize)?.position,
                            at(&world.vertices, slots[1] as usize)?.position,
                            at(&world.vertices, slots[2] as usize)?.position,
                        ];
                        let mut normal = triangle_normal(polygon[0], polygon[1], polygon[2]);
                        let authored = at(&world.vertices, slots[0] as usize)?.normal;
                        if normal.x * authored.x + normal.y * authored.y + normal.z * authored.z
                            < 0.0
                        {
                            normal = vec3(-normal.x, -normal.y, -normal.z);
                        }
                        if (normal.z as f64) >= slope {
                            polygon_candidates(&polygon, normal, spacing, source, &mut out);
                        }
                        offset += 3;
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Leaf-center candidates (the `constructNavigation` leaf loop):
/// one candidate per decoded leaf at its bounds midpoint. The
/// contents gate (`(medium & 9) != 0 && (medium & 6) == 0`) needs
/// the live world and is applied by [`construct_from_geometry`].
pub fn leaf_candidates(geometry: &DecodedWorld) -> Vec<ConstructionCandidate> {
    match geometry {
        DecodedWorld::Q1(world) => world
            .leaves
            .iter()
            .enumerate()
            .map(|(index, leaf)| ConstructionCandidate {
                point: midpoint(leaf.bounds.min, leaf.bounds.max),
                source: NavigationSource::Constructed {
                    surface: None,
                    leaf: Some(index as u32),
                },
            })
            .collect(),
        DecodedWorld::Q2(world) => world
            .leaves
            .iter()
            .enumerate()
            .map(|(index, leaf)| ConstructionCandidate {
                point: midpoint(leaf.bounds.min, leaf.bounds.max),
                source: NavigationSource::Constructed {
                    surface: None,
                    leaf: Some(index as u32),
                },
            })
            .collect(),
        DecodedWorld::Q3(world) => world
            .leaves
            .iter()
            .enumerate()
            .map(|(index, leaf)| ConstructionCandidate {
                point: midpoint(leaf.bounds.min, leaf.bounds.max),
                source: NavigationSource::Constructed {
                    surface: None,
                    leaf: Some(index as u32),
                },
            })
            .collect(),
    }
}

/// Full constructed-navigation pipeline (`constructNavigation`
/// `load.ts` path): sample ground-face probes and leaf centers
/// over `geometry`, contents-gate the leaf centers over the live
/// world, then ground/link the combined candidates.
pub fn construct_from_geometry(
    map: &NavMapIdentity,
    profile: &NavigationProfile,
    world: &dyn NavWorld,
    geometry: &DecodedWorld,
    limits: &ConstructionLimits,
    connections: &[NavigationConnection],
) -> Result<NavigationGraph, String> {
    // Error precedence mirrors `constructNavigation`: profile,
    // identity, and limits validate before any sampling runs.
    validate_profile(profile)?;
    if map.format != decoded_world_kind(geometry) {
        return Err("Navigation map identity and decoded geometry disagree".to_string());
    }
    validate_construction_limits(limits)?;
    let candidates = geometry_candidates(geometry, limits.spacing, profile.minimum_floor_normal)?;
    // Leaf centers skip `grounded` in `constructNavigation` and go
    // straight to `insert`; keep them apart so
    // `construct_navigation_impl` can do the same.
    let mut leaves: Vec<ConstructionCandidate> = Vec::new();
    for center in leaf_candidates(geometry) {
        let medium = world.contents_for(profile, center.point);
        if (medium & 9) != 0 && (medium & 6) == 0 {
            leaves.push(center);
        }
    }
    construct_navigation_impl(
        map,
        decoded_world_kind(geometry),
        profile,
        world,
        &candidates,
        &leaves,
        limits,
        connections,
    )
}

/// `constructNavigation` (`construct.ts`) over injected
/// ground-face candidates. `geometry_kind` is the decoded-world
/// kind (`map.format` agreement mirrors the TS identity check);
/// `candidates` are the polygon/patch probe products (see
/// [`geometry_candidates`] / [`construct_from_geometry`] for the
/// sampled path over `DecodedWorld`).
pub fn construct_navigation(
    map: &NavMapIdentity,
    geometry_kind: &str,
    profile: &NavigationProfile,
    world: &dyn NavWorld,
    candidates: &[ConstructionCandidate],
    limits: &ConstructionLimits,
    connections: &[NavigationConnection],
) -> Result<NavigationGraph, String> {
    construct_navigation_impl(
        map,
        geometry_kind,
        profile,
        world,
        candidates,
        &[],
        limits,
        connections,
    )
}

/// Shared construction body: grounded ground-face probes plus
/// ungrounded leaf centers (which `insert` directly).
fn construct_navigation_impl(
    map: &NavMapIdentity,
    geometry_kind: &str,
    profile: &NavigationProfile,
    world: &dyn NavWorld,
    candidates: &[ConstructionCandidate],
    leaf_candidates: &[ConstructionCandidate],
    limits: &ConstructionLimits,
    connections: &[NavigationConnection],
) -> Result<NavigationGraph, String> {
    validate_profile(profile)?;
    if map.format != geometry_kind {
        return Err("Navigation map identity and decoded geometry disagree".to_string());
    }
    validate_construction_limits(limits)?;
    let mut nodes: Vec<NavigationNode> = Vec::new();
    let mut edges: Vec<NavigationEdge> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut rejected: Vec<(NavigationSource, String)> = Vec::new();
    let crouched = crouched_profile(profile);
    let mut grounded_cache: HashMap<String, Option<Vec3>> = HashMap::new();
    let grounded_once = |posture: &NavigationProfile,
                         point: Vec3,
                         cache: &mut HashMap<String, Option<Vec3>>|
     -> Option<Vec3> {
        let key = grounded_key(!std::ptr::eq(posture, profile), point);
        if let Some(cached) = cache.get(&key) {
            return *cached;
        }
        let result = grounded(world, posture, point);
        cache.insert(key, result);
        result
    };
    // Seed profile identity for the `posture != profile` cache
    // split: standing posture is `profile` itself, crouched is distinct.
    let mut insert_node = |origin: Vec3,
                           source: NavigationSource,
                           posture: &NavigationProfile,
                           presence: u32|
     -> Result<(), String> {
        let key = node_dedup_key(origin);
        if seen.contains(&key) {
            return Ok(());
        }
        if !clear(world, posture, origin, origin) {
            return Ok(());
        }
        // `contents(world, profile, origin)`: the medium is sampled
        // under the standing profile, not the insert posture.
        let medium = world.contents_for(profile, origin);
        if (medium & 6) != 0 {
            return Ok(());
        }
        if nodes.len() >= limits.maximum_nodes {
            return Err(format!(
                "Navigation construction exceeds {} nodes; no partial graph was published",
                limits.maximum_nodes
            ));
        }
        seen.insert(key);
        nodes.push(NavigationNode {
            id: nodes.len() as u32,
            origin,
            bounds: translated(origin, posture.shape_bounds),
            radius: (limits.spacing / 2.0) as f32,
            contents: medium,
            flags: 0,
            presence,
            source_cluster: None,
            source,
        });
        Ok(())
    };
    for candidate in candidates {
        if let Some(origin) = grounded_once(profile, candidate.point, &mut grounded_cache) {
            insert_node(origin, candidate.source, profile, 2)?;
        } else if let Some(posture) = &crouched {
            if let Some(origin) = grounded_once(posture, candidate.point, &mut grounded_cache) {
                insert_node(origin, candidate.source, posture, 4)?;
            }
        }
    }
    // Leaf centers `insert` directly, without a `grounded` drop.
    for candidate in leaf_candidates {
        insert_node(candidate.point, candidate.source, profile, 2)?;
    }
    // Spatial bins over `linkDistance` for the 3x3 neighbor walk.
    let mut bins: HashMap<String, Vec<u32>> = HashMap::new();
    let bin_key = |point: Vec3, dx: i64, dy: i64| -> String {
        format!(
            "{}:{}",
            (point.x as f64 / limits.link_distance).floor() as i64 + dx,
            (point.y as f64 / limits.link_distance).floor() as i64 + dy
        )
    };
    for node in &nodes {
        bins.entry(bin_key(node.origin, 0, 0))
            .or_default()
            .push(node.id);
    }
    let mut pair_clear: HashMap<String, bool> = HashMap::new();
    let mut pair_grounded: HashMap<String, bool> = HashMap::new();
    let pair_key = |a: u32, b: u32, crouched_leg: bool| -> String {
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        format!("{low}:{high}:{}", if crouched_leg { "c" } else { "s" })
    };
    let node_list = nodes.clone();
    for node in &node_list {
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(bucket) = bins.get(&bin_key(node.origin, dx, dy)) else {
                    continue;
                };
                for other_id in bucket.iter().copied() {
                    if other_id == node.id {
                        continue;
                    }
                    let other = node_list[other_id as usize];
                    let rise = other.origin.z as f64 - node.origin.z as f64;
                    let flat = ((node.origin.x as f64 - other.origin.x as f64).powi(2)
                        + (node.origin.y as f64 - other.origin.y as f64).powi(2))
                    .sqrt();
                    if flat > limits.link_distance
                        || rise.abs() > profile.maximum_drop.max(limits.link_distance)
                    {
                        continue;
                    }
                    let Some(mode) = edge_mode(
                        node.contents,
                        other.contents,
                        rise,
                        node.presence,
                        other.presence,
                        profile,
                    ) else {
                        continue;
                    };
                    match mode {
                        TravelMode::Walk | TravelMode::Crouch => {
                            let posture = if mode == TravelMode::Crouch {
                                crouched.as_ref().unwrap_or(profile)
                            } else {
                                profile
                            };
                            // `pairKey` splits on posture identity
                            // (`posture === profile ? "s" : "c"`).
                            let key = pair_key(node.id, other.id, !std::ptr::eq(posture, profile));
                            let passable = *pair_clear.entry(key.clone()).or_insert_with(|| {
                                clear(world, posture, node.origin, other.origin) || {
                                    let up = (profile.maximum_step + 1.0) as f32;
                                    clear(
                                        world,
                                        posture,
                                        Vec3 {
                                            x: node.origin.x,
                                            y: node.origin.y,
                                            z: node.origin.z + up,
                                        },
                                        Vec3 {
                                            x: other.origin.x,
                                            y: other.origin.y,
                                            z: other.origin.z + up,
                                        },
                                    )
                                }
                            });
                            if !passable {
                                continue;
                            }
                            let supported = *pair_grounded.entry(key).or_insert_with(|| {
                                let middle = midpoint(node.origin, other.origin);
                                let foot = Vec3 {
                                    x: middle.x,
                                    y: middle.y,
                                    z: middle.z + posture.shape_bounds.min.z,
                                };
                                grounded_once(posture, foot, &mut grounded_cache).is_some()
                            });
                            if !supported {
                                continue;
                            }
                        }
                        TravelMode::Swim => {
                            let key = pair_key(node.id, other.id, false);
                            let passable = *pair_clear.entry(key).or_insert_with(|| {
                                clear(world, profile, node.origin, other.origin)
                            });
                            if !passable {
                                continue;
                            }
                        }
                        _ => {}
                    }
                    edges.push(NavigationEdge {
                        id: edges.len() as u32,
                        from: node.id,
                        to: other.id,
                        mode,
                        start: node.origin,
                        end: other.origin,
                        travel_seconds: edge_travel_seconds(node.origin, other.origin),
                        source_travel_type: 0,
                        source_flags: 0,
                        hint: None,
                        entity: None,
                        source: node.source,
                    });
                }
            }
        }
    }
    // Host connections resolve to the nearest nodes within
    // `linkDistance * 2`; misses land in `rejected`.
    let nearest = |point: Vec3| -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut best_distance = limits.link_distance * 2.0;
        for (index, node) in nodes.iter().enumerate() {
            let distance = distance(node.origin, point);
            if distance < best_distance {
                best = Some(index);
                best_distance = distance;
            }
        }
        best
    };
    for connection in connections {
        let from = nearest(connection.from);
        let to = nearest(connection.to);
        if from.is_none() || to.is_none() {
            rejected.push((
                NavigationSource::Constructed {
                    surface: None,
                    leaf: None,
                },
                format!(
                    "Source connection {} has no nearby navigation {}",
                    connection.id,
                    if from.is_none() {
                        "start"
                    } else {
                        "destination"
                    }
                ),
            ));
            continue;
        }
        let (from, to) = (from.unwrap(), to.unwrap());
        edges.push(NavigationEdge {
            id: edges.len() as u32,
            from: from as u32,
            to: to as u32,
            mode: connection.mode,
            start: connection.from,
            end: connection.to,
            travel_seconds: connection.travel_seconds,
            source_travel_type: connection.source_travel_type,
            source_flags: 0,
            // `hint ?? (mode === "mover" ? {funnel, start, end} : null)`:
            // mover connections without an authored hint get a funnel
            // at the resolved start node.
            hint: connection.hint.or_else(|| {
                if connection.mode == TravelMode::Mover {
                    Some(TraversalHint {
                        funnel: nodes[from].origin,
                        start: connection.from,
                        end: connection.to,
                        ladder_plane: None,
                    })
                } else {
                    None
                }
            }),
            entity: connection.entity.clone(),
            source: NavigationSource::Constructed {
                surface: None,
                leaf: None,
            },
        });
    }
    let clusters = navigation_clusters(&nodes, &edges);
    Ok(NavigationGraph {
        map: map.clone(),
        profile: profile.clone(),
        nodes,
        edges,
        clusters,
        rejected,
    })
}

/// `NavigationConstructionProvider` over injected candidates:
/// wires [`construct_navigation`] into the `load.ts` pipeline.
/// For decoded BSP geometry, use [`construct_from_geometry`],
/// which samples candidates via [`geometry_candidates`].
pub struct CandidateConstructionProvider {
    pub candidates: Vec<ConstructionCandidate>,
    pub limits: ConstructionLimits,
    pub connections: Vec<NavigationConnection>,
}

impl CandidateConstructionProvider {
    pub fn new(
        candidates: Vec<ConstructionCandidate>,
        limits: ConstructionLimits,
        connections: Vec<NavigationConnection>,
    ) -> Self {
        Self {
            candidates,
            limits,
            connections,
        }
    }
}

impl crate::navigation::load::NavigationConstructionProvider for CandidateConstructionProvider {
    fn construct(
        &self,
        map: &NavMapIdentity,
        profile: &NavigationProfile,
        world: &dyn NavWorld,
    ) -> Result<NavigationGraph, String> {
        construct_navigation(
            map,
            &map.format.clone(),
            profile,
            world,
            &self.candidates,
            &self.limits,
            &self.connections,
        )
    }
}
