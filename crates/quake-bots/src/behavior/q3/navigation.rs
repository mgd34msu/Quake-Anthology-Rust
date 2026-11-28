// SPDX-License-Identifier: GPL-2.0-or-later
//! Source AI navigation operations over the shared graph and
//! selected movement. Port of `bots/behavior/q3/navigation.ts`.
//!
//! The travel orchestrator itself lives in `travel/controller.ts`
//! (`SourceBotTravel`); this module services every query
//! BotNavigation exposes, including the handle-based
//! `moveToGoal`/`moveInDirection` facades over the travel
//! controller, `movementViewTarget`, and `predictVisiblePosition`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use quake_contracts::math::{bounds, Bounds, Vec3};
use quake_core::math::{add3, length3, normalize3, scale3, sub3, vec3};

use crate::behavior::library::actions::BotActionBuffer;
use crate::behavior::library::bsp_entities::{AasBspEntities, BspKey};
use crate::behavior::library::goals::BotGoal;
use crate::behavior::q3::movement_state::{BotMoveResult, BotMoveState};
use crate::behavior::q3::travel::controller::{BotTravelHost, SourceBotTravel};
use crate::behavior::q3::travel::{travel_type, SelectionStart, TravelGraph};
use crate::navigation::aas::{aas_trace_client_bbox, AasReach, AasSetting};
use crate::navigation::estimate_aas::aas_estimate_area_time;
use crate::navigation::estimates::{NavigationEstimateQuery, NavigationEstimateResult};
use crate::navigation::runtime::NavigationRuntime;
use crate::navigation::{aas_area_travel_flags, navigation_edge_travel_flag, NavigationSource};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn zero() -> Vec3 {
    vec3(0.0, 0.0, 0.0)
}

/// AAS crossing-time accumulator for predicted routes.
fn add_predicted_time(
    time: &mut i64,
    initial: &BotNavigationArea,
    origin: Vec3,
    start: Vec3,
    travel_time: i32,
) {
    *time += aas_estimate_area_time(
        &AasSetting {
            contents: initial.contents,
            flags: initial.flags,
            presence: initial.presence_type,
            cluster: initial.cluster,
            cluster_area: 0,
            reach_count: 0,
            first_reach: 0,
        },
        origin,
        start,
    ) as i64
        + travel_time as i64;
    if *time > 0x7fff_ffff {
        panic!("predicted route time exceeds source int range");
    }
}

/// Host bindings the queries read from the game.
pub trait SourceBotNavigationHost {
    fn time(&self) -> f64;
    fn point_contents(&self, point: Vec3) -> i32;
    fn model_bounds(&self, model: i32) -> Option<Bounds>;
    fn entity_model_index(&self, entity: i32) -> i32;
    /// Server trace result; `solidity` is one of the three source words.
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        hull: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> ServerTrace;
    /// Selected movement prediction on detached state; returns the
    /// event mask and end position used by the jump-pad query.
    fn predict_client_movement(&self, query: BotMovementPrediction) -> PredictedMovement;
    fn move_states_sv_gravity(&self) -> Option<f32>;
    /// The source `host.moveStates.fromHandle` accessor used by the
    /// handle-based facades and view-target query.
    fn move_state(&self, handle: i32) -> Option<BotMoveState>;
}

/// Selected movement prediction input (`BotMovementPrediction`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotMovementPrediction {
    pub entity_num: i32,
    pub origin: Vec3,
    pub presence: i32,
    pub on_ground: bool,
    pub velocity: Vec3,
    pub command_move: Vec3,
    pub command_frames: i32,
    pub max_frames: i32,
    pub frame_time: f64,
    pub stop_events: i32,
    pub stop_area: i32,
    pub hit_box: Option<Bounds>,
    pub visualize: bool,
}

/// Prediction output consumed by the jump-pad and facade queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PredictedMovement {
    pub stop_event: i32,
    pub end: Vec3,
    pub unstop: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServerTrace {
    pub solidity: &'static str,
    pub fraction: f32,
    pub entity_num: i32,
    pub end: Vec3,
}

pub struct RouteQuery {
    pub area: i32,
    pub origin: Vec3,
    pub goal_area: i32,
    pub travel_flags: i32,
}

pub struct AreaTravelTimeQuery {
    pub area: i32,
    pub origin: Option<Vec3>,
    pub goal_area: i32,
    pub travel_flags: i32,
}

pub enum RouteResult {
    Found {
        travel_time: i32,
        next_reachability: i32,
    },
    Unreachable,
}

pub const ALTERNATIVE_ALL: i32 = 1;
pub const ALTERNATIVE_CLUSTER_PORTALS: i32 = 2;
pub const ALTERNATIVE_VIEW_PORTALS: i32 = 4;

pub struct AlternativeRouteQuery {
    pub start: Vec3,
    pub start_area: i32,
    pub goal: Vec3,
    pub goal_area: i32,
    pub travel_flags: i32,
    pub maximum_goals: i32,
    pub route_type: i32,
}

pub struct AlternativeGoal {
    pub origin: Vec3,
    pub area: i32,
    pub start_travel_time: i32,
    pub goal_travel_time: i32,
    pub extra_travel_time: i32,
}

pub const ROUTE_STOP_NONE: i32 = 0;
pub const ROUTE_STOP_NO_ROUTE: i32 = 1;
pub const ROUTE_STOP_USE_TRAVEL_TYPE: i32 = 2;
pub const ROUTE_STOP_ENTER_CONTENTS: i32 = 4;
pub const ROUTE_STOP_ENTER_AREA: i32 = 8;

pub struct PredictRouteQuery {
    pub area: i32,
    pub origin: Vec3,
    pub goal_area: i32,
    pub travel_flags: i32,
    pub maximum_areas: i32,
    pub maximum_time: i32,
    pub stop_event: i32,
    pub stop_contents: i32,
    pub stop_travel_flags: i32,
    pub stop_area: i32,
}

pub struct PredictedRoute {
    pub succeeded: bool,
    pub stop_event: i32,
    pub end_area: i32,
    pub end_contents: i32,
    pub end_travel_flags: i32,
    pub end_position: Vec3,
    pub time: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotNavigationArea {
    pub contents: i32,
    pub flags: i32,
    pub presence_type: i32,
    pub cluster: i32,
    pub reachable_area_count: i32,
}

/// Source area zero remains invalid even when a foreign navigation graph uses node zero.
pub struct SourceBotNavigation<'a, H: SourceBotNavigationHost> {
    host: H,
    base: Rc<RefCell<NavigationRuntime<'a>>>,
    for_client: Rc<dyn Fn(i32) -> Rc<RefCell<NavigationRuntime<'a>>> + 'a>,
    selected: RefCell<Option<Rc<RefCell<NavigationRuntime<'a>>>>>,
    bsp_entities: AasBspEntities,
    crouched_bounds: Bounds,
    /// 0 for AAS graphs, 1 for foreign graphs.
    offset: i32,
}

impl<'a, H: SourceBotNavigationHost> SourceBotNavigation<'a, H> {
    /// The selected runtime cell; travel constructs its graph over it.
    pub fn graph_rc(&self) -> Rc<RefCell<NavigationRuntime<'a>>> {
        self.runtime()
    }

    pub fn new(
        host: H,
        base: Rc<RefCell<NavigationRuntime<'a>>>,
        for_client: Rc<dyn Fn(i32) -> Rc<RefCell<NavigationRuntime<'a>>> + 'a>,
        bsp_entities: AasBspEntities,
        crouched_bounds: Bounds,
    ) -> SourceBotNavigation<'a, H> {
        let asset = base.borrow().graph_asset().is_some();
        let offset = if asset { 0 } else { 1 };
        SourceBotNavigation {
            host,
            selected: RefCell::new(None),
            base,
            for_client,
            bsp_entities,
            crouched_bounds,
            offset,
        }
    }

    fn runtime(&self) -> Rc<RefCell<NavigationRuntime<'a>>> {
        self.selected
            .borrow()
            .clone()
            .unwrap_or_else(|| Rc::clone(&self.base))
    }

    fn with_graph<R>(&self, think: impl FnOnce(&mut TravelGraph<'_, 'a>) -> R) -> R {
        let runtime = self.runtime();
        let mut guard = runtime.borrow_mut();
        let mut graph = TravelGraph::new(&mut guard);
        graph.time = f(self.host.time());
        think(&mut graph)
    }

    pub fn with_client<T>(&self, client: i32, think: impl FnOnce(&Self) -> T) -> T {
        let previous = self.selected.replace(Some((self.for_client)(client)));
        let result = think(self);
        self.selected.replace(previous);
        result
    }

    pub fn ready(&self) -> bool {
        self.runtime().borrow().graph_node_count() > 0
    }

    fn source(&self, node: u32) -> i32 {
        (node as i32) + self.offset
    }

    fn node(&self, area: i32) -> u32 {
        (area - self.offset).max(0) as u32
    }

    pub fn point_area(&self, origin: Vec3) -> i32 {
        match self.runtime().borrow_mut().area_at(origin) {
            Ok(Some(node)) => self.source(node),
            _ => 0,
        }
    }

    pub fn area(&self, number: i32) -> BotNavigationArea {
        let empty = BotNavigationArea {
            contents: 0,
            flags: 0,
            presence_type: 0,
            cluster: 0,
            reachable_area_count: 0,
        };
        if number == 0 {
            return empty;
        }
        let runtime = self.runtime();
        let node = match runtime.borrow().node(self.node(number)) {
            Some(node) => node,
            None => return empty,
        };
        let source = runtime
            .borrow()
            .graph_asset()
            .and_then(|asset| match &node.source {
                NavigationSource::Aas { area, .. } => asset.settings.get((*area) as usize).copied(),
                _ => None,
            });
        let outgoing = runtime.borrow().outgoing(node.id);
        BotNavigationArea {
            contents: match source {
                Some(setting) => setting.contents,
                None => {
                    ((node.contents & 1) | ((node.contents & 4) >> 1) | ((node.contents & 2) << 1))
                        as i32
                }
            },
            flags: source
                .map(|setting| setting.flags)
                .unwrap_or(node.flags as i32),
            presence_type: source
                .map(|setting| setting.presence)
                .unwrap_or(node.presence as i32),
            cluster: source
                .map(|setting| setting.cluster)
                .unwrap_or(node.source_cluster.unwrap_or(0) as i32),
            reachable_area_count: outgoing.len() as i32,
        }
    }

    pub fn bbox_areas(&self, area_bounds: Bounds) -> Vec<i32> {
        self.runtime()
            .borrow()
            .bbox_areas(area_bounds)
            .iter()
            .map(|node| self.source(*node))
            .collect()
    }

    pub fn trace_areas(&self, start: Vec3, end: Vec3, maximum: i64) -> Vec<(i32, Vec3)> {
        let crossings = self
            .runtime()
            .borrow()
            .trace_areas(start, end, maximum)
            .unwrap_or_default();
        crossings
            .into_iter()
            .map(|(area, point)| (self.source(area), point))
            .collect()
    }

    pub fn set_area_enabled(&self, area: i32, enabled: bool) {
        if area != 0 {
            let runtime = self.runtime();
            let _ = runtime.borrow_mut().enable_area(self.node(area), enabled);
        }
    }

    fn selected_estimate(&self, query: &AreaTravelTimeQuery) -> NavigationEstimateResult {
        // AAS_AreaRouteToGoalArea answers 1 for equal areas before it range-tests either.
        if query.area == query.goal_area && self.runtime().borrow().graph_asset().is_some() {
            return NavigationEstimateResult::Estimate {
                travel_time: 1,
                first_edge: None,
            };
        }
        if query.area == 0 || query.goal_area == 0 {
            return NavigationEstimateResult::Unreachable;
        }
        self.runtime()
            .borrow()
            .estimate(&NavigationEstimateQuery {
                start_node: self.node(query.area),
                goal_node: self.node(query.goal_area),
                origin: query.origin,
                travel_flags: Some(query.travel_flags as f64),
            })
            .unwrap_or(NavigationEstimateResult::Unreachable)
    }

    pub fn route(&self, query: &RouteQuery) -> RouteResult {
        let estimate = self.selected_estimate(&AreaTravelTimeQuery {
            area: query.area,
            origin: Some(query.origin),
            goal_area: query.goal_area,
            travel_flags: query.travel_flags,
        });
        match estimate {
            NavigationEstimateResult::Estimate {
                travel_time,
                first_edge,
            } => RouteResult::Found {
                travel_time: travel_time as i32,
                next_reachability: first_edge
                    .map(|edge| edge.id as i32 + self.offset)
                    .unwrap_or(0),
            },
            NavigationEstimateResult::Unreachable => RouteResult::Unreachable,
        }
    }

    pub fn area_travel_time_to_goal(&self, query: &AreaTravelTimeQuery) -> i32 {
        match self.selected_estimate(query) {
            NavigationEstimateResult::Estimate { travel_time, .. } => travel_time as i32,
            NavigationEstimateResult::Unreachable => 0,
        }
    }

    pub fn predict_route(&self, query: &PredictRouteQuery) -> PredictedRoute {
        let mut area = query.area;
        let mut origin = query.origin;
        let mut end_area = query.goal_area;
        let mut end_position = query.origin;
        let mut end_travel_flags = 0;
        let mut end_contents = 0;
        // i64 accumulator: the source int check happens after each add.
        let mut time: i64 = 0;
        let initial = self.area(query.area);
        let result = |succeeded: bool,
                      stop_event: i32,
                      end_area: i32,
                      end_contents: i32,
                      end_travel_flags: i32,
                      end_position: Vec3,
                      time: i64|
         -> PredictedRoute {
            PredictedRoute {
                succeeded,
                stop_event,
                end_area,
                end_contents,
                end_travel_flags,
                end_position,
                time: time as i32,
            }
        };
        let mut count = 0;
        let node_limit = self.runtime().borrow().graph_node_count();
        while area != query.goal_area
            && (query.maximum_areas == 0
                || (query.maximum_areas > 0 && count < query.maximum_areas as usize))
            && count < node_limit
        {
            let selected = self.selected_estimate(&AreaTravelTimeQuery {
                area,
                origin: Some(origin),
                goal_area: query.goal_area,
                travel_flags: query.travel_flags,
            });
            let edge = match selected {
                NavigationEstimateResult::Estimate {
                    first_edge: Some(edge),
                    ..
                } => edge,
                _ => {
                    return result(
                        false,
                        ROUTE_STOP_NO_ROUTE,
                        end_area,
                        end_contents,
                        end_travel_flags,
                        end_position,
                        time,
                    )
                }
            };
            let flags = navigation_edge_travel_flag(&edge) as i32;
            let destination = self.source(edge.to);
            let record: Option<AasReach> = self
                .runtime()
                .borrow()
                .graph_asset()
                .and_then(|asset| asset.reachability.get(edge.id as usize).copied());
            let travel_time = record
                .map(|record| record.travel_time as i32)
                .unwrap_or_else(|| (f(edge.travel_seconds * 100.0)).trunc().max(1.0) as i32);
            if (query.stop_event & ROUTE_STOP_USE_TRAVEL_TYPE) != 0 {
                if flags & query.stop_travel_flags != 0 {
                    end_area = area;
                    end_contents = self.area(area).contents;
                    end_travel_flags = flags;
                    end_position = edge.start;
                    return result(
                        true,
                        ROUTE_STOP_USE_TRAVEL_TYPE,
                        end_area,
                        end_contents,
                        end_travel_flags,
                        end_position,
                        time,
                    );
                }
                let dest = self.area(destination);
                let contents_flags =
                    aas_area_travel_flags(dest.contents as u32, dest.flags as u32) as i32;
                if contents_flags & query.stop_travel_flags != 0 {
                    end_area = destination;
                    end_contents = dest.contents;
                    end_travel_flags = contents_flags;
                    end_position = edge.end;
                    add_predicted_time(&mut time, &initial, query.origin, edge.start, travel_time);
                    return result(
                        true,
                        ROUTE_STOP_USE_TRAVEL_TYPE,
                        end_area,
                        end_contents,
                        end_travel_flags,
                        end_position,
                        time,
                    );
                }
            }
            let mut crossed: Vec<i32> = Vec::new();
            match record {
                None => {
                    crossed = self
                        .trace_areas(edge.start, edge.end, 32)
                        .iter()
                        .map(|(area, _)| *area)
                        .collect();
                }
                Some(reach) => match reach.travel_type & 0xffffff {
                    t if t == travel_type::BARRIERJUMP || t == travel_type::WATERJUMP => {
                        crossed = self
                            .trace_areas(
                                edge.start,
                                vec3(edge.start.x, edge.start.y, edge.end.z),
                                32,
                            )
                            .iter()
                            .map(|(area, _)| *area)
                            .collect();
                    }
                    t if t == travel_type::WALKOFFLEDGE => {
                        crossed = self
                            .trace_areas(vec3(edge.end.x, edge.end.y, edge.start.z), edge.end, 32)
                            .iter()
                            .map(|(area, _)| *area)
                            .collect();
                    }
                    t if t == travel_type::GRAPPLEHOOK => {
                        crossed = self
                            .trace_areas(edge.start, edge.end, 32)
                            .iter()
                            .map(|(area, _)| *area)
                            .collect();
                    }
                    _ => {}
                },
            }
            for check in crossed.iter().chain(std::iter::once(&destination)) {
                if (query.stop_event & ROUTE_STOP_ENTER_CONTENTS) != 0
                    && (self.area(*check).contents & query.stop_contents) != 0
                {
                    end_area = *check;
                    end_contents = self.area(*check).contents;
                    end_position = edge.end;
                    add_predicted_time(&mut time, &initial, query.origin, edge.start, travel_time);
                    return result(
                        true,
                        ROUTE_STOP_ENTER_CONTENTS,
                        end_area,
                        end_contents,
                        end_travel_flags,
                        end_position,
                        time,
                    );
                }
                if (query.stop_event & ROUTE_STOP_ENTER_AREA) != 0 && *check == query.stop_area {
                    end_area = *check;
                    end_contents = self.area(*check).contents;
                    end_position = edge.start;
                    return result(
                        true,
                        ROUTE_STOP_ENTER_AREA,
                        end_area,
                        end_contents,
                        end_travel_flags,
                        end_position,
                        time,
                    );
                }
            }
            add_predicted_time(&mut time, &initial, query.origin, edge.start, travel_time);
            end_area = destination;
            end_contents = self.area(destination).contents;
            end_position = edge.end;
            end_travel_flags = flags;
            area = destination;
            origin = edge.end;
            if query.maximum_time != 0 && time > query.maximum_time as i64 {
                break;
            }
            count += 1;
        }
        result(
            area == query.goal_area,
            0,
            end_area,
            end_contents,
            end_travel_flags,
            end_position,
            time,
        )
    }

    pub fn alternative_route_goals(&self, query: &AlternativeRouteQuery) -> Vec<AlternativeGoal> {
        if query.start_area == 0 || query.goal_area == 0 {
            return Vec::new();
        }
        let direct = self.area_travel_time_to_goal(&AreaTravelTimeQuery {
            area: query.start_area,
            origin: Some(query.start),
            goal_area: query.goal_area,
            travel_flags: query.travel_flags,
        });
        // Source keeps candidates in graph-node insertion order.
        let mut candidate_order: Vec<i32> = Vec::new();
        let mut candidates: std::collections::HashMap<i32, (i32, i32)> =
            std::collections::HashMap::new();
        let node_ids: Vec<u32> = self
            .runtime()
            .borrow()
            .graph_nodes()
            .iter()
            .map(|node| node.id)
            .collect();
        for node_id in node_ids {
            let number = self.source(node_id);
            let area = self.area(number);
            if (query.route_type & ALTERNATIVE_ALL) == 0
                && !((query.route_type & ALTERNATIVE_CLUSTER_PORTALS) != 0
                    && (area.contents & 8) != 0)
                && !((query.route_type & ALTERNATIVE_VIEW_PORTALS) != 0
                    && (area.contents & 512) != 0)
            {
                continue;
            }
            if area.reachable_area_count == 0 {
                continue;
            }
            let start = self.area_travel_time_to_goal(&AreaTravelTimeQuery {
                area: query.start_area,
                origin: Some(query.start),
                goal_area: number,
                travel_flags: query.travel_flags,
            });
            if start == 0 || start as f64 > f(f(1.1) * f(direct as f64)) {
                continue;
            }
            let goal = self.area_travel_time_to_goal(&AreaTravelTimeQuery {
                area: number,
                origin: None,
                goal_area: query.goal_area,
                travel_flags: query.travel_flags,
            });
            if goal == 0 || goal as f64 > f(f(0.8) * f(direct as f64)) {
                continue;
            }
            candidates.insert(number, (start, goal));
            candidate_order.push(number);
        }
        let mut goals: Vec<AlternativeGoal> = Vec::new();
        let mut visited: HashSet<i32> = HashSet::new();
        for first in candidate_order {
            if visited.contains(&first) {
                continue;
            }
            let mut cluster: Vec<i32> = Vec::new();
            let mut stack = vec![first];
            while let Some(current) = stack.pop() {
                if visited.contains(&current) || !candidates.contains_key(&current) {
                    continue;
                }
                visited.insert(current);
                cluster.push(current);
                for neighbor in self.neighbors(current).into_iter().rev() {
                    stack.push(neighbor);
                }
            }
            let center_of = |area: i32| -> Option<Vec3> {
                if let Some(asset) = self.runtime().borrow().graph_asset() {
                    // AAS center; falls back to node origin when missing.
                    return asset.areas.get(area as usize).map(|record| record.center);
                }
                self.runtime()
                    .borrow()
                    .node(self.node(area))
                    .map(|node| node.origin)
            };
            let mut center = zero();
            for area in &cluster {
                if let Some(origin) = center_of(*area) {
                    center = add3(center, origin);
                }
            }
            center = scale3(center, 1.0 / cluster.len() as f32);
            let first_area = cluster[0];
            let mut best_area = first_area;
            let mut best_distance: f32 = 999999.0;
            for area in &cluster {
                let Some(origin) = center_of(*area) else {
                    continue;
                };
                let distance = length3(sub3(origin, center));
                if distance < best_distance {
                    best_area = *area;
                    best_distance = distance;
                }
            }
            let origin = center_of(best_area).expect("Alternative route candidate vanished");
            let times = candidates[&best_area];
            goals.push(AlternativeGoal {
                origin,
                area: best_area,
                start_travel_time: times.0,
                goal_travel_time: times.1,
                extra_travel_time: (times.0 + times.1 - direct) & 65535,
            });
            // Checked after publishing each goal, so zero and negative limits yield one.
            if goals.len() as i64 >= query.maximum_goals as i64 {
                break;
            }
        }
        goals
    }

    fn neighbors(&self, area: i32) -> Vec<i32> {
        let runtime = self.runtime();
        if let Some(asset) = runtime.borrow().graph_asset() {
            let Some(record) = asset.areas.get(area as usize).copied() else {
                return Vec::new();
            };
            let mut result = Vec::new();
            for index in 0..record.face_count {
                let Some(face_index) = asset.face_indexes.get((record.first_face + index) as usize)
                else {
                    panic!("AAS alternative route references an absent face");
                };
                let Some(face) = asset.faces.get((*face_index).unsigned_abs() as usize) else {
                    panic!("AAS alternative route references an absent face");
                };
                let other = if face.front_area == area {
                    face.back_area
                } else {
                    face.front_area
                };
                if other != 0 {
                    result.push(other);
                }
            }
            return result;
        }
        // Source uses a Set, so first-insertion order wins.
        let mut result: Vec<i32> = Vec::new();
        for edge in runtime.borrow().graph_edges() {
            let other = if edge.from == self.node(area) {
                Some(self.source(edge.to))
            } else if edge.to == self.node(area) {
                Some(self.source(edge.from))
            } else {
                None
            };
            if let Some(other) = other {
                if !result.contains(&other) {
                    result.push(other);
                }
            }
        }
        result
    }

    pub fn presence_bounds(&self, presence: i32) -> Bounds {
        if presence == 4 {
            self.crouched_bounds
        } else {
            self.runtime().borrow().graph_profile_shape_bounds()
        }
    }

    pub fn drop_to_floor(&self, origin: Vec3, hull: Bounds) -> (bool, Vec3) {
        let trace = self.host.trace(
            origin,
            vec3(origin.x, origin.y, origin.z - 100.0),
            Some(hull),
            0,
            1,
        );
        if trace.solidity == "clear" {
            (true, trace.end)
        } else {
            (false, origin)
        }
    }

    pub fn best_reachable_area(&self, origin: Vec3, hull: Bounds) -> (i32, Vec3) {
        let mut start = origin;
        let mut area = self.point_area(start);
        let mut queried: HashSet<(u32, u32, u32)> = HashSet::new();
        let key = |point: Vec3| (point.x.to_bits(), point.y.to_bits(), point.z.to_bits());
        queried.insert(key(origin));
        for i in 0..5 {
            if area != 0 {
                break;
            }
            for j in 0..5 {
                if area != 0 {
                    break;
                }
                for k in -1..=1 {
                    if area != 0 {
                        break;
                    }
                    for l in -1..=1 {
                        if area != 0 {
                            break;
                        }
                        start = vec3(
                            origin.x + j as f32 * 4.0 * k as f32,
                            origin.y + j as f32 * 4.0 * l as f32,
                            origin.z + i as f32 * 4.0,
                        );
                        if !queried.insert(key(start)) {
                            continue;
                        }
                        area = self.point_area(start);
                    }
                }
            }
        }
        if area != 0 {
            let end = vec3(start.x, start.y, start.z - 50.0);
            start = vec3(start.x, start.y, start.z + 0.25);
            // AAS_TraceClientBBox walks the area tree and ignores entities, so a door or plat linked over the floor cannot change the answer.
            let aas_floor = {
                let runtime = self.runtime();
                let rt = runtime.borrow();
                rt.graph_asset().map(|asset| {
                    let trace = aas_trace_client_bbox(asset, start, end, 4, &mut |_| {});
                    match trace {
                        Ok(trace) if !trace.start_solid => Some(trace.end),
                        _ => None,
                    }
                })
            };
            let floor = match aas_floor {
                Some(result) => result,
                None => self.floor_below(start, end),
            };
            let Some(floor) = floor else {
                return (area, start);
            };
            area = self.point_area(floor);
            if area != 0 {
                return (area, floor);
            }
        }
        // AAS_LinkEntityClientBBox grows the box by the crouch hull, so a box that touches no area itself still finds one.
        let hulls = self.presence_bounds(4);
        let areas = self.bbox_areas(bounds(
            sub3(add3(origin, hull.min), hulls.max),
            sub3(add3(origin, hull.max), hulls.min),
        ));
        for number in &areas {
            if (self.area(*number).flags & 5) != 0 {
                return (*number, origin);
            }
        }
        (areas.first().copied().unwrap_or(0), origin)
    }

    /// The hull-sized drop for graphs with no area tree to walk; null when the start is solid.
    fn floor_below(&self, start: Vec3, end: Vec3) -> Option<Vec3> {
        let trace = self
            .host
            .trace(start, end, Some(self.presence_bounds(4)), -1, 1 | 0x10000);
        if trace.solidity == "clear" {
            Some(trace.end)
        } else {
            None
        }
    }

    pub fn fuzzy_point_reachability_area(&self, origin: Vec3) -> i32 {
        let mut first = self.point_area(origin);
        if first != 0 && self.area(first).reachable_area_count != 0 {
            return first;
        }
        for (area, _point) in self.trace_areas(origin, vec3(origin.x, origin.y, origin.z + 4.0), 10)
        {
            if self.area(area).reachable_area_count != 0 {
                return area;
            }
        }
        let mut best = 0;
        let mut distance: f32 = 999999.0;
        for z in [1, 0, -1] {
            for x in [1, 0, -1] {
                for y in [1, 0, -1] {
                    for (area, point) in self.trace_areas(
                        origin,
                        vec3(
                            origin.x + x as f32 * 8.0,
                            origin.y + y as f32 * 8.0,
                            origin.z + z as f32 * 12.0,
                        ),
                        10,
                    ) {
                        if self.area(area).reachable_area_count != 0 {
                            let candidate = length3(sub3(point, origin));
                            if candidate < distance {
                                distance = candidate;
                                best = area;
                            }
                        }
                        if first == 0 {
                            first = area;
                        }
                    }
                }
            }
            if best != 0 {
                return best;
            }
        }
        first
    }

    pub fn reachability_area(&self, origin: Vec3, client: i32) -> i32 {
        let trace = self.host.trace(
            origin,
            vec3(origin.x, origin.y, origin.z - 3.0),
            Some(self.presence_bounds(4)),
            client,
            1 | 0x10000,
        );
        if trace.solidity == "clear" && trace.fraction < 1.0 && trace.entity_num != 1023 {
            if trace.entity_num == 1022 {
                return self.fuzzy_point_reachability_area(origin);
            }
            let model = self.host.entity_model_index(trace.entity_num);
            let runtime = self.runtime();
            if let Some(mover) = runtime.borrow().mover_edge(model as u32) {
                return self.source(mover.to);
            }
            if self.swimming(origin) {
                return self.fuzzy_point_reachability_area(origin);
            }
            let area = self.fuzzy_point_reachability_area(origin);
            if area != 0 && self.area(area).reachable_area_count != 0 {
                return area;
            }
            let floor = self.host.trace(
                origin,
                vec3(origin.x, origin.y, origin.z - 800.0),
                Some(self.presence_bounds(4)),
                -1,
                1 | 0x10000,
            );
            return self.fuzzy_point_reachability_area(if floor.solidity != "clear" {
                origin
            } else {
                floor.end
            });
        }
        self.fuzzy_point_reachability_area(origin)
    }

    pub fn swimming(&self, origin: Vec3) -> bool {
        (self.host.point_contents(add3(origin, vec3(0.0, 0.0, -2.0))) & (8 | 16 | 32)) != 0
    }

    pub fn predict_client_movement(&self, query: BotMovementPrediction) -> Vec3 {
        self.host.predict_client_movement(query).end
    }

    fn text(&self, bytes: &[u8]) -> String {
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    fn jump_pad_info(&self, entity: i32) -> Option<JumpPadInfo> {
        let entities = &self.bsp_entities;
        let mut model = vec![0u8; 128];
        entities.value(entity, &BspKey::Text("model"), &mut model);
        let model_text = self.text(&model);
        let model_number = model_text
            .strip_prefix('*')
            .map(|digits| digits.trim().parse::<i32>().unwrap_or(0))
            .unwrap_or(0);
        let pad_bounds = self.host.model_bounds(model_number)?;
        let center = scale3(add3(pad_bounds.min, pad_bounds.max), 0.5);
        let floor = self.host.trace(
            vec3(center.x, center.y, center.z + 64.0),
            center,
            Some(self.presence_bounds(4)),
            -1,
            1 | 0x10000,
        );
        let bottom = if floor.solidity != "clear" {
            center
        } else {
            floor.end
        };
        let start = vec3(bottom.x, bottom.y, bottom.z + 0.125);
        let mut target = vec![0u8; 128];
        entities.value(entity, &BspKey::Text("target"), &mut target);
        let target_name = self.text(&target);
        let mut destination = entities.next_entity(0);
        while destination != 0 {
            let mut name = vec![0u8; 128];
            if entities.value(destination, &BspKey::Text("targetname"), &mut name)
                && self.text(&name) == target_name
            {
                break;
            }
            destination = entities.next_entity(destination);
        }
        if destination == 0 {
            return None;
        }
        let gravity = self.host.move_states_sv_gravity().unwrap_or(800.0);
        let point = entities.vector(destination, &BspKey::Text("origin")).value;
        let dz = (point.z - center.z) as f64;
        let time = f(f(dz / f(0.5 * gravity as f64))).sqrt();
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(time > 0.0) {
            return None;
        }
        let delta = sub3(point, center);
        let push = scale3(
            normalize3(delta),
            f(f(length3(delta) as f64 / time) * f(1.1)) as f32,
        );
        Some(JumpPadInfo {
            start,
            bounds: pad_bounds,
            velocity: vec3(push.x, push.y, f(time * gravity as f64) as f32),
        })
    }

    /// AAS_BestReachableFromJumpPadArea: the largest jump-pad area of the first
    /// trigger_push whose launch flight hits the item box.
    pub fn best_reachable_from_jump_pad_area(&self, origin: Vec3, item_bounds: Bounds) -> i32 {
        let entities = &self.bsp_entities;
        let item_box = bounds(add3(origin, item_bounds.min), add3(origin, item_bounds.max));
        let hull = self.presence_bounds(4);
        let mut classname = vec![0u8; 128];
        let mut entity = entities.next_entity(0);
        while entity != 0 {
            if entities.value(entity, &BspKey::Text("classname"), &mut classname)
                && self.text(&classname) == "trigger_push"
            {
                if let Some(pad) = self.jump_pad_info(entity) {
                    let areas: Vec<i32> = self
                        .bbox_areas(bounds(
                            sub3(pad.bounds.min, hull.max),
                            sub3(pad.bounds.max, hull.min),
                        ))
                        .into_iter()
                        .filter(|area| (self.area(*area).contents & 128) != 0)
                        .collect();
                    if !areas.is_empty() {
                        let prediction = self.host.predict_client_movement(BotMovementPrediction {
                            entity_num: -1,
                            origin: pad.start,
                            presence: 2,
                            on_ground: false,
                            velocity: pad.velocity,
                            command_move: vec3(pad.velocity.x, pad.velocity.y, 0.0),
                            command_frames: 0,
                            max_frames: 30,
                            frame_time: f(0.1),
                            stop_events: 2048,
                            stop_area: 0,
                            hit_box: Some(item_box),
                            visualize: false,
                        });
                        if (prediction.stop_event & 2048) != 0 {
                            // The loaded graph keeps area boxes but not the faces AAS_AreaVolume sums, so the box volume ranks the pad areas.
                            let mut best = 0;
                            let mut volume = 0.0;
                            for area in &areas {
                                let Some(node) = self.runtime().borrow().node(self.node(*area))
                                else {
                                    continue;
                                };
                                let size = sub3(node.bounds.max, node.bounds.min);
                                let candidate = f(f(size.x as f64 * size.y as f64) * size.z as f64);
                                if candidate >= volume {
                                    best = *area;
                                    volume = candidate;
                                }
                            }
                            return best;
                        }
                    }
                }
            }
            entity = entities.next_entity(entity);
        }
        0
    }

    /// BotAddToTarget: walks `start` to `end` while the look-ahead
    /// budget lasts. `Some(target)` runs the budget out, `None`
    /// reaches `end` and the caller adopts it as the output.
    fn add_to_target(start: Vec3, end: Vec3, maximum: f64, travelled: &mut f64) -> Option<Vec3> {
        let direction = sub3(end, start);
        let length = length3(direction) as f64;
        if f(*travelled + length) < maximum {
            *travelled = f(*travelled + length);
            return None;
        }
        let unit = normalize3(direction);
        let remain = f(maximum - *travelled);
        *travelled = maximum;
        Some(add3(start, scale3(unit, remain as f32)))
    }

    /// The point travelled along the reachabilities from the
    /// current last reachability, within `look_ahead` of the `BotMoveState` origin.
    pub fn movement_view_target(
        &self,
        handle: i32,
        goal: BotGoal,
        travel_flags: i32,
        look_ahead: f64,
    ) -> Option<Vec3> {
        let state = self.host.move_state(handle)?;
        if state.last_reachability() == 0 {
            return None;
        }
        self.with_graph(|graph| {
            let mut travelled = 0.0;
            let mut output;
            let mut end = state.origin();
            let mut number = state.last_reachability();
            while number != 0 && travelled < look_ahead {
                let Some(reach) = graph.reach(number) else {
                    break;
                };
                match Self::add_to_target(end, reach.start, look_ahead, &mut travelled) {
                    Some(target) => return Some(target),
                    None => output = reach.start,
                }
                let type_ = reach.travel_type & travel_type::MASK;
                // Never look beyond a teleporter or a weapon jump.
                if type_ == travel_type::TELEPORT
                    || type_ == travel_type::ROCKETJUMP
                    || type_ == travel_type::BFGJUMP
                {
                    return Some(output);
                }
                if type_ != travel_type::JUMPPAD
                    && type_ != travel_type::ELEVATOR
                    && type_ != travel_type::FUNCBOB
                {
                    match Self::add_to_target(reach.start, reach.end, look_ahead, &mut travelled) {
                        Some(target) => return Some(target),
                        None => {
                            let _ = reach.end;
                        }
                    }
                }
                let (next, _flags) = graph.select(
                    Some(&state),
                    goal,
                    travel_flags,
                    travel_flags,
                    Some(SelectionStart {
                        area: reach.area,
                        origin: reach.end,
                        last_goal_area: state.last_goal_area(),
                        last_area: state.last_area(),
                        avoid: Some(state.clone()),
                    }),
                );
                number = next;
                end = reach.end;
            }
            None
        })
    }

    /// The endpoint of the first visible reach toward the goal,
    /// hopping at most twenty reachabilities.
    pub fn predict_visible_position(
        &self,
        origin: Vec3,
        area: i32,
        goal: BotGoal,
        travel_flags: i32,
    ) -> Option<Vec3> {
        if area == 0 {
            return None;
        }
        if area == goal.area {
            return Some(goal.origin);
        }
        self.with_graph(|graph| {
            let (mut number, _flags) = graph.select(
                None,
                goal,
                travel_flags,
                travel_flags,
                Some(SelectionStart {
                    area,
                    origin,
                    last_goal_area: -1,
                    last_area: -1,
                    avoid: None,
                }),
            );
            for _hop in 0..20 {
                if number == 0 {
                    break;
                }
                let Some(reach) = graph.reach(number) else {
                    break;
                };
                if reach.area == goal.area {
                    return Some(reach.end);
                }
                let trace = self.host.trace(reach.end, goal.origin, None, -1, 1);
                if trace.fraction == 1.0 && trace.solidity == "clear" {
                    return Some(reach.end);
                }
                let (next, _flags) = graph.select(
                    None,
                    goal,
                    travel_flags,
                    travel_flags,
                    Some(SelectionStart {
                        area: reach.area,
                        origin: reach.end,
                        last_goal_area: -1,
                        last_area: -1,
                        avoid: None,
                    }),
                );
                number = next;
            }
            None
        })
    }
}

/// Handle-based travel facades over the travel controller.
impl<'a, H: SourceBotNavigationHost + BotTravelHost> SourceBotNavigation<'a, H> {
    pub fn move_in_direction<'b>(
        &self,
        travel: &mut SourceBotTravel<'a, H>,
        actions: &'b mut BotActionBuffer<'a>,
        handle: i32,
        direction: Vec3,
        speed: f64,
        move_type: i32,
    ) -> bool {
        let Some(mut state) = self.host.move_state(handle) else {
            return false;
        };
        let client = state.client();
        self.with_client(client, |_| {
            travel.move_in_direction(actions, &mut state, direction, speed, move_type)
        })
    }

    pub fn move_to_goal<'b>(
        &self,
        travel: &mut SourceBotTravel<'a, H>,
        actions: &'b mut BotActionBuffer<'a>,
        result: &mut BotMoveResult,
        handle: i32,
        goal: Option<BotGoal>,
        travel_flags: i32,
    ) {
        let Some(mut state) = self.host.move_state(handle) else {
            result.failure = true;
            return;
        };
        let client = state.client();
        self.with_client(client, |_| {
            travel.move_to_goal(result, actions, &mut state, goal, travel_flags);
        });
    }
}

struct JumpPadInfo {
    start: Vec3,
    bounds: Bounds,
    velocity: Vec3,
}
