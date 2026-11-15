// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease nav vocabulary. Port of `bots/behavior/rerelease/nav.ts`
//! (link types, traversal caps, steer, and the SourceRereleaseNavigation
//! adapter over the shared NavigationRuntime).

use std::cell::RefCell;
use std::collections::HashSet;

use crate::navigation::runtime::{NavRouteQuery, NavRouteResult, NavigationRuntime, TrainStep};
use crate::navigation::{
    navigation_edge_is_barrier_jump, NavigationEdge, NavigationNode, TravelMode, KEX_TRAVEL_TRAIN,
};

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavLinkType {
    Walk = 0,
    LongJump = 1,
    Teleport = 2,
    WalkOffLedge = 3,
    Pusher = 4,
    BarrierJump = 5,
    Elevator = 6,
    Train = 7,
    ManualLongJump = 8,
    Crouch = 9,
    Ladder = 10,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NavGraphNode {
    pub index: i32,
    pub origin: (f64, f64, f64),
    pub radius: f64,
    pub flags: i32,
}

pub struct NavTraverseCaps<'a> {
    pub jump: bool,
    pub walk_off_ledge: bool,
    pub entity_traversal: bool,
    pub swim: bool,
    pub max_drop: f64,
    pub max_jump_height: f64,
    pub avoid: Option<Box<dyn Fn(&NavGraphNode) -> bool + 'a>>,
}

impl<'a> NavTraverseCaps<'a> {
    pub fn default_caps() -> Self {
        NavTraverseCaps {
            jump: true,
            walk_off_ledge: true,
            entity_traversal: true,
            swim: true,
            max_drop: 0.0,
            max_jump_height: 0.0,
            avoid: None,
        }
    }
}

pub fn nav_link_is_jump(ty: i32) -> bool {
    ty == NavLinkType::LongJump as i32
        || ty == NavLinkType::BarrierJump as i32
        || ty == NavLinkType::ManualLongJump as i32
}

pub fn nav_link_is_entity(ty: i32) -> bool {
    ty == NavLinkType::Teleport as i32
        || ty == NavLinkType::Pusher as i32
        || ty == NavLinkType::Elevator as i32
        || ty == NavLinkType::Train as i32
}

pub const PLAN_START_ABOVE: f64 = 56.0;

pub fn nav_link_type_from_int(value: i32) -> Option<i32> {
    if (0..=10).contains(&value) {
        Some(value)
    } else {
        None
    }
}

pub fn steer_direction(from: (f64, f64, f64), to: (f64, f64, f64)) -> (f64, f64, f64) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    if dx.abs() < 0.001 && dy.abs() < 0.001 {
        return (0.0, 0.0, 0.0);
    }
    let len = (dx * dx + dy * dy).sqrt();
    (dx / len, dy / len, 0.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct NavTraversal {
    pub funnel: (f64, f64, f64),
    pub start: (f64, f64, f64),
    pub end: (f64, f64, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct NavGraphLink {
    pub from: i32,
    pub to: i32,
    pub link_type: i32,
    pub traversal: Option<NavTraversal>,
    pub entity_bounds: Option<((f64, f64, f64), (f64, f64, f64))>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NavPath {
    pub nodes: Vec<i32>,
    pub points: Vec<(f64, f64, f64)>,
    pub links: Vec<Option<NavGraphLink>>,
    pub cost: f64,
    pub generation: i32,
    pub map_digest: String,
}

pub struct NavPlanOptions<'a> {
    pub caps: Option<&'a NavTraverseCaps<'a>>,
    pub visible: Option<&'a dyn Fn((f64, f64, f64), (f64, f64, f64)) -> bool>,
    pub max_radius: Option<f64>,
    pub start_above: Option<f64>,
}

impl<'a> NavPlanOptions<'a> {
    pub fn new() -> Self {
        NavPlanOptions {
            caps: None,
            visible: None,
            max_radius: None,
            start_above: None,
        }
    }
}

fn node_view(node: &NavigationNode) -> NavGraphNode {
    NavGraphNode {
        index: node.id as i32,
        origin: (
            node.origin.x as f64,
            node.origin.y as f64,
            node.origin.z as f64,
        ),
        radius: node.radius as f64,
        flags: node.flags as i32,
    }
}

pub fn nav_link_type(edge: &NavigationEdge) -> Option<i32> {
    let t = match edge.mode {
        TravelMode::Walk | TravelMode::Swim => NavLinkType::Walk,
        TravelMode::Crouch => NavLinkType::Crouch,
        TravelMode::Ladder => NavLinkType::Ladder,
        TravelMode::Jump | TravelMode::WaterJump => {
            if navigation_edge_is_barrier_jump(edge) {
                NavLinkType::BarrierJump
            } else {
                NavLinkType::LongJump
            }
        }
        TravelMode::Drop => NavLinkType::WalkOffLedge,
        TravelMode::Teleport => NavLinkType::Teleport,
        TravelMode::JumpPad => NavLinkType::Pusher,
        TravelMode::Mover => {
            if edge.source_travel_type == KEX_TRAVEL_TRAIN {
                NavLinkType::Train
            } else {
                NavLinkType::Elevator
            }
        }
        TravelMode::RocketJump
        | TravelMode::BfgJump
        | TravelMode::Grapple
        | TravelMode::DoubleJump
        | TravelMode::RampJump
        | TravelMode::StrafeJump
        | TravelMode::Unknown => return None,
    };
    Some(t as i32)
}

fn link_view(edge: &NavigationEdge, ty: i32) -> NavGraphLink {
    NavGraphLink {
        from: edge.from as i32,
        to: edge.to as i32,
        link_type: ty,
        traversal: edge.hint.as_ref().map(|hint| NavTraversal {
            funnel: (
                hint.funnel.x as f64,
                hint.funnel.y as f64,
                hint.funnel.z as f64,
            ),
            start: (
                hint.start.x as f64,
                hint.start.y as f64,
                hint.start.z as f64,
            ),
            end: (hint.end.x as f64, hint.end.y as f64, hint.end.z as f64),
        }),
        entity_bounds: edge.entity.as_ref().map(|entity| {
            (
                (
                    entity.bounds.min.x as f64,
                    entity.bounds.min.y as f64,
                    entity.bounds.min.z as f64,
                ),
                (
                    entity.bounds.max.x as f64,
                    entity.bounds.max.y as f64,
                    entity.bounds.max.z as f64,
                ),
            )
        }),
    }
}

pub fn plan_edge_eligible(edge: &NavigationEdge, caps: &NavTraverseCaps<'_>) -> bool {
    let Some(ty) = nav_link_type(edge) else {
        return false;
    };
    if !caps.jump && nav_link_is_jump(ty) {
        return false;
    }
    if !caps.entity_traversal && nav_link_is_entity(ty) {
        return false;
    }
    if !caps.walk_off_ledge && ty == NavLinkType::WalkOffLedge as i32 {
        return false;
    }
    if !caps.swim && edge.mode == TravelMode::Swim {
        return false;
    }
    if caps.max_drop > 0.0
        && edge.mode != TravelMode::Mover
        && edge.start.z - edge.end.z >= caps.max_drop as f32
    {
        return false;
    }
    if caps.max_jump_height > 0.0
        && nav_link_is_jump(ty)
        && edge.end.z - edge.start.z >= caps.max_jump_height as f32
    {
        return false;
    }
    true
}

#[derive(Clone, Debug, PartialEq)]
pub enum BotTransportStep {
    Move {
        approach: bool,
        target: (f64, f64, f64),
    },
    Wait,
    Ride,
    Unavailable,
}

pub trait BotNavigation {
    fn node_count(&self) -> usize;
    fn nodes(&self) -> Vec<NavGraphNode>;
    fn plan_path(
        &mut self,
        start: (f64, f64, f64),
        goal: (f64, f64, f64),
        options: &NavPlanOptions,
    ) -> Option<NavPath>;
    fn path_valid(&mut self, path: &NavPath) -> bool;
    fn transport(
        &mut self,
        link: &NavGraphLink,
        origin: (f64, f64, f64),
    ) -> Option<BotTransportStep>;
}

/// Holds only a borrowed runtime. No source graph, reachability cache, or
/// world state is recreated.
pub struct SourceRereleaseNavigation<'a> {
    runtime: RefCell<NavigationRuntime<'a>>,
    ground: Option<Box<dyn Fn() -> Option<u32> + 'a>>,
}

impl<'a> SourceRereleaseNavigation<'a> {
    pub fn new(
        runtime: NavigationRuntime<'a>,
        ground: Option<Box<dyn Fn() -> Option<u32> + 'a>>,
    ) -> Self {
        SourceRereleaseNavigation {
            runtime: RefCell::new(runtime),
            ground,
        }
    }

    pub fn runtime(&self) -> std::cell::Ref<'_, NavigationRuntime<'a>> {
        self.runtime.borrow()
    }

    pub fn runtime_mut(&self) -> std::cell::RefMut<'_, NavigationRuntime<'a>> {
        self.runtime.borrow_mut()
    }
}

impl<'a> BotNavigation for SourceRereleaseNavigation<'a> {
    fn node_count(&self) -> usize {
        self.runtime.borrow().graph_node_count()
    }

    fn nodes(&self) -> Vec<NavGraphNode> {
        self.runtime
            .borrow()
            .graph_nodes()
            .iter()
            .map(node_view)
            .collect()
    }

    fn plan_path(
        &mut self,
        start: (f64, f64, f64),
        goal: (f64, f64, f64),
        options: &NavPlanOptions,
    ) -> Option<NavPath> {
        let default_caps = NavTraverseCaps::default_caps();
        let caps = options.caps.unwrap_or(&default_caps);
        let mut disabled_areas: HashSet<u32> = HashSet::new();
        if let Some(avoid) = &caps.avoid {
            for view in self.nodes() {
                let index = view.index;
                if avoid(&view) {
                    disabled_areas.insert(index as u32);
                }
            }
        }
        let start_node = self.nearest(
            start,
            options.max_radius,
            &disabled_areas,
            options.visible,
            options.start_above,
        )?;
        let goal_node = self.nearest(
            goal,
            options.max_radius,
            &disabled_areas,
            options.visible,
            None,
        )?;
        let mut query = NavRouteQuery::new(
            quake_contracts::math::Vec3 {
                x: start.0 as f32,
                y: start.1 as f32,
                z: start.2 as f32,
            },
            quake_contracts::math::Vec3 {
                x: goal.0 as f32,
                y: goal.1 as f32,
                z: goal.2 as f32,
            },
        );
        query.start_node = Some(start_node);
        query.goal_node = Some(goal_node);
        query.disabled_areas = disabled_areas;
        let caps_jump = caps.jump;
        let caps_entity = caps.entity_traversal;
        let caps_ledge = caps.walk_off_ledge;
        let caps_swim = caps.swim;
        let caps_drop = caps.max_drop;
        let caps_jump_h = caps.max_jump_height;
        query.edge_filter = Some(std::rc::Rc::new(move |edge: &NavigationEdge| {
            let Some(ty) = nav_link_type(edge) else {
                return false;
            };
            if !caps_jump && nav_link_is_jump(ty) {
                return false;
            }
            if !caps_entity && nav_link_is_entity(ty) {
                return false;
            }
            if !caps_ledge && ty == NavLinkType::WalkOffLedge as i32 {
                return false;
            }
            if !caps_swim && edge.mode == TravelMode::Swim {
                return false;
            }
            if caps_drop > 0.0
                && edge.mode != TravelMode::Mover
                && edge.start.z - edge.end.z >= caps_drop as f32
            {
                return false;
            }
            if caps_jump_h > 0.0
                && nav_link_is_jump(ty)
                && edge.end.z - edge.start.z >= caps_jump_h as f32
            {
                return false;
            }
            true
        }));
        let route = match self.runtime.borrow_mut().route(&query) {
            Ok(NavRouteResult::Route(route)) => route,
            Ok(NavRouteResult::Unreachable) | Ok(NavRouteResult::NoRoute(_)) | Err(_) => {
                return None
            }
        };
        let mut points: Vec<(f64, f64, f64)> = Vec::new();
        let mut links: Vec<Option<NavGraphLink>> = Vec::new();
        let mut append = |point: (f64, f64, f64), link: Option<NavGraphLink>| {
            if let Some(previous) = points.last() {
                let dx = previous.0 - point.0;
                let dy = previous.1 - point.1;
                let dz = previous.2 - point.2;
                if (dx * dx + dy * dy + dz * dz).sqrt() < 1.0 {
                    if link.is_some() {
                        *links.last_mut().unwrap() = link;
                    }
                    return;
                }
            }
            points.push(point);
            links.push(link);
        };
        let route_points: Vec<(f64, f64, f64)> = route
            .points
            .iter()
            .map(|p| (p.x as f64, p.y as f64, p.z as f64))
            .collect();
        let mut cursor: usize = 0;
        let nearest_trajectory_index = |from: usize, point: (f64, f64, f64)| -> usize {
            let mut selected = from;
            let mut distance = f64::INFINITY;
            for index in from..route_points.len() {
                let candidate = route_points[index];
                let dx = candidate.0 - point.0;
                let dy = candidate.1 - point.1;
                let dz = candidate.2 - point.2;
                let next = (dx * dx + dy * dy + dz * dz).sqrt();
                if next < distance {
                    selected = index;
                    distance = next;
                }
            }
            selected
        };
        for edge in &route.edges {
            let Some(ty) = nav_link_type(edge) else {
                return None;
            };
            let link = link_view(edge, ty);
            let begin = nearest_trajectory_index(
                cursor,
                (
                    edge.start.x as f64,
                    edge.start.y as f64,
                    edge.start.z as f64,
                ),
            );
            while cursor < begin {
                let point = route_points[cursor];
                append(point, None);
                cursor += 1;
            }
            let end = nearest_trajectory_index(
                cursor,
                (edge.end.x as f64, edge.end.y as f64, edge.end.z as f64),
            );
            if ty != NavLinkType::Walk as i32 || edge.entity.is_some() {
                if link.traversal.is_some() {
                    append(
                        (
                            edge.start.x as f64,
                            edge.start.y as f64,
                            edge.start.z as f64,
                        ),
                        Some(link.clone()),
                    );
                    append(
                        (edge.end.x as f64, edge.end.y as f64, edge.end.z as f64),
                        None,
                    );
                } else {
                    append(
                        (edge.end.x as f64, edge.end.y as f64, edge.end.z as f64),
                        Some(link.clone()),
                    );
                }
                cursor = end + 1;
            } else {
                while cursor <= end {
                    let point = route_points[cursor];
                    append(point, None);
                    cursor += 1;
                }
            }
        }
        while cursor < route_points.len() {
            let point = route_points[cursor];
            append(point, None);
            cursor += 1;
        }
        Some(NavPath {
            nodes: route.nodes.iter().map(|n| *n as i32).collect(),
            points,
            links,
            cost: route.travel_seconds,
            generation: route.generation as i32,
            map_digest: route.map.digest,
        })
    }

    fn path_valid(&mut self, path: &NavPath) -> bool {
        let mut runtime = self.runtime.borrow_mut();
        let generation = runtime.generation() as i32;
        let digest = runtime.map_digest().to_string();
        generation == path.generation && digest == path.map_digest
    }

    fn transport(
        &mut self,
        link: &NavGraphLink,
        origin: (f64, f64, f64),
    ) -> Option<BotTransportStep> {
        if link.link_type != NavLinkType::Train as i32 {
            return None;
        }
        let runtime = self.runtime.borrow();
        let edge = runtime
            .outgoing(link.from as u32)
            .into_iter()
            .find(|candidate| {
                candidate.to == link.to as u32
                    && nav_link_type(candidate) == Some(NavLinkType::Train as i32)
                    && match &link.traversal {
                        None => true,
                        Some(t) => {
                            let dx = candidate.start.x as f64 - t.start.0;
                            let dy = candidate.start.y as f64 - t.start.1;
                            let dz = candidate.start.z as f64 - t.start.2;
                            let ex = candidate.end.x as f64 - t.end.0;
                            let ey = candidate.end.y as f64 - t.end.1;
                            let ez = candidate.end.z as f64 - t.end.2;
                            (dx * dx + dy * dy + dz * dz).sqrt() == 0.0
                                && (ex * ex + ey * ey + ez * ez).sqrt() == 0.0
                        }
                    }
            });
        let Some(edge) = edge else {
            return Some(BotTransportStep::Unavailable);
        };
        let ground_actor = self.ground.as_ref().map(|g| g()).flatten();
        match runtime.train_step(
            &edge,
            quake_contracts::math::Vec3 {
                x: origin.0 as f32,
                y: origin.1 as f32,
                z: origin.2 as f32,
            },
            ground_actor,
        ) {
            Some(TrainStep::Move { stage, target }) => Some(BotTransportStep::Move {
                approach: stage == crate::navigation::runtime::TrainStage::Approach,
                target: (target.x as f64, target.y as f64, target.z as f64),
            }),
            Some(TrainStep::Wait) => Some(BotTransportStep::Wait),
            Some(TrainStep::Ride) => Some(BotTransportStep::Ride),
            Some(TrainStep::Unavailable) | None => Some(BotTransportStep::Unavailable),
        }
    }
}

impl<'a> SourceRereleaseNavigation<'a> {
    fn nearest(
        &self,
        point: (f64, f64, f64),
        max_radius: Option<f64>,
        disabled: &HashSet<u32>,
        visible: Option<&dyn Fn((f64, f64, f64), (f64, f64, f64)) -> bool>,
        above: Option<f64>,
    ) -> Option<u32> {
        let mut selected: Option<u32> = None;
        let mut best = max_radius.unwrap_or(512.0);
        for node in self.runtime.borrow().graph_nodes() {
            if disabled.contains(&node.id) {
                continue;
            }
            let origin = (
                node.origin.x as f64,
                node.origin.y as f64,
                node.origin.z as f64,
            );
            if let Some(above) = above {
                if origin.2 > point.2 + above {
                    continue;
                }
            }
            let dx = point.0 - origin.0;
            let dy = point.1 - origin.1;
            let dz = point.2 - origin.2;
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            if distance > best {
                continue;
            }
            if let Some(visible) = visible {
                if !visible(point, origin) {
                    continue;
                }
            }
            selected = Some(node.id);
            best = distance;
        }
        selected
    }
}

#[cfg(test)]
mod tests;
