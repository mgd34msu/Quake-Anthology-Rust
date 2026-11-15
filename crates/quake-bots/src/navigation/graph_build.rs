// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation graph construction from parsed AAS/Kex assets.
//! Port of `navigationFromAsset` in `bots/navigation/graph.ts`.
//!
//! The world is staged behind `NavWorld` (trace + contents);
//! the live scene providers implement it later.

use quake_contracts::math::{vec3, Vec3};

use super::aas::AasAsset;
use super::nav::{KexKind, KexNavigationAsset, TraversalHint};
use super::{
    aas_travel_mode, at, crouched_profile, distance, kex_travel_mode, navigation_clusters,
    translated, validate_profile, NavKind, NavigationEdge, NavigationEntityBinding, NavigationNode,
    NavigationProfile, NavigationSource, TravelMode,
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
                        Some((reach.face & 0xffff) as i32)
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

#[cfg(test)]
mod tests;
