// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot travel routing translated from id Software's
//! `code/botlib/be_ai_move.c` (BotGetReachabilityToGoal and
//! avoid-spot policy) and `code/game/be_ai_move.h`.
//! Port of `bots/behavior/q3/travel/routing.ts`.

use quake_contracts::math::Vec3;
use quake_core::math::{add3, dot3, normalize3, scale3, sub3, vec3};

use crate::behavior::library::goals::BotGoal;
use crate::behavior::q3::movement_state::{BotAvoidSpot, BotMoveState};
use crate::navigation::aas::AasReach;
use crate::navigation::estimates::{NavigationEstimateQuery, NavigationEstimateResult};
use crate::navigation::movement::TraversalAdmission;
use crate::navigation::runtime::NavigationRuntime;
use crate::navigation::{NavigationEdge, NavigationSource, TravelMode, KEX_TRAVEL_BARRIER_JUMP};

const F: fn(f64) -> f64 = |value| value as f32 as f64;

pub const TRAVEL_BARRIERJUMP: i32 = 4;

pub mod travel_type {
    //! `TravelType` in `bots/behavior/q3/navigation-types.ts`.
    #![allow(non_upper_case_globals)]
    pub const INVALID: i32 = 1;
    pub const WALK: i32 = 2;
    pub const CROUCH: i32 = 3;
    pub const BARRIERJUMP: i32 = 4;
    pub const JUMP: i32 = 5;
    pub const LADDER: i32 = 6;
    pub const WALKOFFLEDGE: i32 = 7;
    pub const SWIM: i32 = 8;
    pub const WATERJUMP: i32 = 9;
    pub const TELEPORT: i32 = 10;
    pub const ELEVATOR: i32 = 11;
    pub const ROCKETJUMP: i32 = 12;
    pub const BFGJUMP: i32 = 13;
    pub const GRAPPLEHOOK: i32 = 14;
    pub const DOUBLEJUMP: i32 = 15;
    pub const RAMPJUMP: i32 = 16;
    pub const STRAFEJUMP: i32 = 17;
    pub const JUMPPAD: i32 = 18;
    pub const FUNCBOB: i32 = 19;
    pub const MASK: i32 = 0xffffff;
    pub const NOTTEAM1: i32 = 1 << 24;
    pub const NOTTEAM2: i32 = 2 << 24;
}

pub mod travel_flags {
    //! `TravelFlags` in `bots/behavior/q3/navigation-types.ts`.
    #![allow(non_upper_case_globals)]
    pub const INVALID: i32 = 0x00000001;
    pub const WALK: i32 = 0x00000002;
    pub const CROUCH: i32 = 0x00000004;
    pub const BARRIERJUMP: i32 = 0x00000008;
    pub const JUMP: i32 = 0x00000010;
    pub const LADDER: i32 = 0x00000020;
    pub const WALKOFFLEDGE: i32 = 0x00000080;
    pub const SWIM: i32 = 0x00000100;
    pub const WATERJUMP: i32 = 0x00000200;
    pub const TELEPORT: i32 = 0x00000400;
    pub const ELEVATOR: i32 = 0x00000800;
    pub const ROCKETJUMP: i32 = 0x00001000;
    pub const BFGJUMP: i32 = 0x00002000;
    pub const GRAPPLEHOOK: i32 = 0x00004000;
    pub const DOUBLEJUMP: i32 = 0x00008000;
    pub const RAMPJUMP: i32 = 0x00010000;
    pub const STRAFEJUMP: i32 = 0x00020000;
    pub const JUMPPAD: i32 = 0x00040000;
    pub const AIR: i32 = 0x00080000;
    pub const WATER: i32 = 0x00100000;
    pub const SLIME: i32 = 0x00200000;
    pub const LAVA: i32 = 0x00400000;
    pub const DONOTENTER: i32 = 0x00800000;
    pub const FUNCBOB: i32 = 0x01000000;
    pub const FLIGHT: i32 = 0x02000000;
    pub const BRIDGE: i32 = 0x04000000;
    pub const NOTTEAM1: i32 = 0x08000000;
    pub const NOTTEAM2: i32 = 0x10000000;
    pub const DEFAULT: i32 = 0x011c0fbe;
}

const TYPE_FLAGS: [i32; 20] = [
    travel_flags::INVALID,
    travel_flags::INVALID,
    travel_flags::WALK,
    travel_flags::CROUCH,
    travel_flags::BARRIERJUMP,
    travel_flags::JUMP,
    travel_flags::LADDER,
    travel_flags::WALKOFFLEDGE,
    travel_flags::SWIM,
    travel_flags::WATERJUMP,
    travel_flags::TELEPORT,
    travel_flags::ELEVATOR,
    travel_flags::ROCKETJUMP,
    travel_flags::BFGJUMP,
    travel_flags::GRAPPLEHOOK,
    travel_flags::DOUBLEJUMP,
    travel_flags::RAMPJUMP,
    travel_flags::STRAFEJUMP,
    travel_flags::JUMPPAD,
    travel_flags::FUNCBOB,
];

/// The source's lines 174-178 test zero tfl, so reachability team bits
/// are ignored.
pub fn travel_flag_for_type(travel_type: i32) -> i32 {
    let flags = TYPE_FLAGS.get((travel_type & 0xffffff) as usize).copied();
    flags.unwrap_or(travel_flags::INVALID)
}

/// One stored reachability record with its graph edge attached.
#[derive(Clone, Debug, PartialEq)]
pub struct TravelReachability {
    pub area: i32,
    pub face: i32,
    pub edge: i32,
    pub start: Vec3,
    pub end: Vec3,
    pub travel_type: i32,
    pub travel_time: i32,
    pub padding: i32,
    pub graph_edge: NavigationEdge,
}

fn ma(start: Vec3, distance: f64, direction: Vec3) -> Vec3 {
    add3(start, scale3(direction, distance as f32))
}

pub fn movement_angle_difference(first: f64, second: f64) -> f64 {
    let first = F(first);
    let second = F(second);
    let mut difference = F(first - second);
    if first > second {
        if difference > 180.0 {
            difference = F(difference - 360.0);
        }
    } else if difference < -180.0 {
        difference = F(difference + 360.0);
    }
    difference
}

pub fn movement_distance_squared(first: Vec3, second: Vec3) -> f64 {
    dot3(sub3(second, first), sub3(second, first)) as f64
}

pub fn distance_from_line_squared(point: Vec3, start: Vec3, end: Vec3) -> f64 {
    // AAS_ProjectPointOntoVector, followed by the source's first-outside-axis endpoint choice.
    let direction = normalize3(sub3(end, start));
    let projection = ma(start, dot3(sub3(point, start), direction) as f64, direction);
    for axis in 0..3 {
        let (component, first_cmp, second_cmp) = match axis {
            0 => (projection.x, start.x, end.x),
            1 => (projection.y, start.y, end.y),
            _ => (projection.z, start.z, end.z),
        };
        if (component > first_cmp && component > second_cmp)
            || (component < first_cmp && component < second_cmp)
        {
            let endpoint = if F((component - first_cmp) as f64).abs()
                < F((component - second_cmp) as f64).abs()
            {
                start
            } else {
                end
            };
            return movement_distance_squared(point, endpoint);
        }
    }
    movement_distance_squared(point, projection)
}

const DISCONTINUOUS_TRAVEL: [i32; 9] = [
    travel_type::WALKOFFLEDGE,
    travel_type::JUMP,
    travel_type::TELEPORT,
    travel_type::ELEVATOR,
    travel_type::GRAPPLEHOOK,
    travel_type::ROCKETJUMP,
    travel_type::BFGJUMP,
    travel_type::JUMPPAD,
    travel_type::FUNCBOB,
];

/// The source's discontinuous-personal-approach guard set. Anything not
/// in this list allows the mid-segment avoid-spot probe.
pub fn avoid_movement_spots(
    origin: Vec3,
    reach: &TravelReachability,
    spots: &[BotAvoidSpot],
    count: usize,
) -> i32 {
    let travel = reach.travel_type & travel_type::MASK;
    let check_between = !DISCONTINUOUS_TRAVEL.contains(&travel);
    let mut result: i32 = crate::behavior::q3::movement_state::BotAvoidSpotType::Clear as i32;
    for spot in spots.iter().take(count) {
        let squared_radius = F(spot.radius * spot.radius);
        let mut squared_distance = distance_from_line_squared(spot.origin, origin, reach.start);
        if squared_distance < squared_radius
            && movement_distance_squared(spot.origin, origin) > squared_distance
        {
            result = spot.spot_type;
        } else if check_between {
            squared_distance = distance_from_line_squared(spot.origin, reach.start, reach.end);
            if squared_distance < squared_radius
                && movement_distance_squared(spot.origin, reach.start) > squared_distance
            {
                result = spot.spot_type;
            }
        } else {
            // Source discards this result; the following comparison still uses origin→start distance.
            let _ = movement_distance_squared(spot.origin, reach.end);
            if squared_distance < squared_radius
                && movement_distance_squared(spot.origin, reach.start) > squared_distance
            {
                result = spot.spot_type;
            }
        }
        if result == crate::behavior::q3::movement_state::BotAvoidSpotType::Always as i32 {
            return result;
        }
    }
    result
}

fn source_travel_type(edge: &NavigationEdge) -> i32 {
    match &edge.source {
        NavigationSource::Aas { .. } => edge.source_travel_type as i32,
        NavigationSource::Nav { .. } | NavigationSource::Constructed { .. } => match edge.mode {
            TravelMode::Walk => travel_type::WALK,
            TravelMode::Crouch => travel_type::CROUCH,
            TravelMode::Jump => {
                if edge.source_travel_type == KEX_TRAVEL_BARRIER_JUMP
                    || edge.source_travel_type == 11
                {
                    travel_type::BARRIERJUMP
                } else {
                    travel_type::JUMP
                }
            }
            TravelMode::Drop => travel_type::WALKOFFLEDGE,
            TravelMode::Swim => travel_type::SWIM,
            TravelMode::WaterJump => travel_type::WATERJUMP,
            TravelMode::Ladder => travel_type::LADDER,
            TravelMode::Teleport => travel_type::TELEPORT,
            TravelMode::Mover => travel_type::ELEVATOR,
            TravelMode::JumpPad => travel_type::JUMPPAD,
            TravelMode::Grapple => travel_type::GRAPPLEHOOK,
            TravelMode::RocketJump => travel_type::ROCKETJUMP,
            TravelMode::BfgJump => travel_type::BFGJUMP,
            TravelMode::DoubleJump => travel_type::DOUBLEJUMP,
            TravelMode::RampJump => travel_type::RAMPJUMP,
            TravelMode::StrafeJump => travel_type::STRAFEJUMP,
            TravelMode::Unknown => travel_type::INVALID,
        },
    }
}

pub struct SelectionStart {
    pub area: i32,
    pub origin: Vec3,
    pub last_goal_area: i32,
    pub last_area: i32,
    pub avoid: Option<BotMoveState>,
}

impl SelectionStart {
    pub fn empty() -> SelectionStart {
        SelectionStart {
            area: 0,
            origin: vec3(0.0, 0.0, 0.0),
            last_goal_area: -1,
            last_area: -1,
            avoid: None,
        }
    }
}

pub mod controller;
pub mod ground;
pub mod special;

/// Source handles keep zero invalid while the shared foreign graph may use node/edge zero.
/// Source handles keep zero invalid while the shared foreign graph may use node/edge zero.
pub struct TravelGraph<'rt, 'at> {
    pub offset: i32,
    pub time: f64,
    runtime: &'rt mut NavigationRuntime<'at>,
}

impl<'rt, 'at> TravelGraph<'rt, 'at> {
    pub fn new(runtime: &'rt mut NavigationRuntime<'at>) -> TravelGraph<'rt, 'at> {
        let offset = if runtime.graph_asset().is_some() {
            0
        } else {
            1
        };
        TravelGraph {
            offset,
            time: 0.0,
            runtime,
        }
    }

    fn area(&self, node: u32) -> i32 {
        (node as i32) + self.offset
    }

    fn node(&self, area: i32) -> u32 {
        (area - self.offset).max(0) as u32
    }

    fn handle(&self, edge: &NavigationEdge) -> i32 {
        (edge.id as i32) + self.offset
    }

    #[allow(dead_code)]
    pub(crate) fn reach(&mut self, number: i32) -> Option<TravelReachability> {
        if number == 0 {
            return None;
        }
        let edge = self.runtime.edge((number - self.offset).max(0) as u32)?;
        Some(self.describe(&edge))
    }

    fn describe(&self, edge: &NavigationEdge) -> TravelReachability {
        let record: Option<&AasReach> = self
            .runtime
            .graph_asset()
            .and_then(|asset| asset.reachability.get(edge.id as usize));
        TravelReachability {
            area: self.area(edge.to),
            face: record.map(|record| record.face).unwrap_or_else(|| {
                edge.entity
                    .as_ref()
                    .and_then(|entity| entity.model)
                    .unwrap_or(0)
            }),
            edge: record
                .map(|record| record.edge)
                .unwrap_or_else(|| (edge.end.z - edge.start.z).trunc() as i32),
            start: edge.start,
            end: edge.end,
            travel_type: source_travel_type(edge),
            travel_time: record
                .map(|record| record.travel_time as i32)
                .unwrap_or_else(|| (edge.travel_seconds * 100.0).trunc().max(1.0) as i32),
            padding: record.map(|record| record.padding as i32).unwrap_or(0),
            graph_edge: edge.clone(),
        }
    }

    #[allow(dead_code)]
    fn outgoing(&mut self, area: i32) -> Vec<TravelReachability> {
        self.runtime
            .outgoing(self.node(area))
            .iter()
            .map(|edge| self.describe(edge))
            .collect()
    }

    fn settings_contents(&self, area: i32) -> i32 {
        self.runtime
            .graph_asset()
            .and_then(|asset| asset.settings.get(area as usize))
            .map(|setting| setting.contents)
            .unwrap_or(0)
    }

    fn select_start(state: &BotMoveState) -> SelectionStart {
        SelectionStart {
            area: state.area(),
            origin: state.origin(),
            last_goal_area: state.last_goal_area(),
            last_area: state.last_area(),
            avoid: Some(state.clone()),
        }
    }

    /// BotGetReachabilityToGoal; `from` replaces the state's own position
    /// and history, as the lookahead callers pass a reachability's end.
    pub fn select(
        &mut self,
        state: Option<&BotMoveState>,
        goal: BotGoal,
        mut travel_flags: i32,
        mut move_travel_flags: i32,
        from: Option<SelectionStart>,
    ) -> (i32, i32) {
        let mut flags = 0;
        let from = match from {
            Some(from) => from,
            None => match state {
                Some(state) => Self::select_start(state),
                None => SelectionStart::empty(),
            },
        };
        if (self.settings_contents(from.area) | self.settings_contents(goal.area)) & 256 != 0 {
            travel_flags |= travel_flags::DONOTENTER;
            move_travel_flags |= travel_flags::DONOTENTER;
        }
        let mut candidates: Vec<(NavigationEdge, i32)> = Vec::new();
        let outgoing_edges: Vec<NavigationEdge> = self.runtime.outgoing(self.node(from.area));
        for edge in &outgoing_edges {
            let reach = self.describe(edge);
            let number = self.handle(edge);
            if travel_flag_for_type(reach.travel_type) & travel_flags == 0
                || travel_flag_for_type(reach.travel_type) & move_travel_flags == 0
            {
                continue;
            }
            if let Some(avoid) = &from.avoid {
                if avoid.avoid_reach() == number
                    && (avoid.avoid_reach_times() as f64) >= self.time
                    && avoid.avoid_reach_tries() > 4
                {
                    continue;
                }
            }
            if from.last_goal_area == goal.area && reach.area == from.last_area {
                continue;
            }
            if self.runtime.graph_asset().is_some()
                && !self
                    .runtime
                    .edge_selectable(edge, Some(move_travel_flags as f64))
            {
                continue;
            }
            let query = NavigationEstimateQuery {
                start_node: edge.to,
                goal_node: self.node(goal.area),
                origin: Some(reach.end),
                travel_flags: Some(travel_flags as f64),
            };
            let tail_time: i32 = match self.runtime.estimate(&query) {
                Ok(NavigationEstimateResult::Estimate { travel_time, .. }) => travel_time as i32,
                _ => continue,
            };
            if tail_time == 0 {
                continue;
            }
            if let Some(avoid) = &from.avoid {
                let spots: Vec<BotAvoidSpot> = (0..avoid.num_avoid_spots().max(0) as usize)
                    .map(|index| avoid.avoid_spot(index))
                    .collect();
                if avoid_movement_spots(from.origin, &reach, &spots, spots.len()) != 0 {
                    flags |=
                        crate::behavior::q3::movement_state::BotMoveResultFlag::BlockedByAvoidSpot
                            as i32;
                    continue;
                }
            }
            candidates.push((edge.clone(), tail_time.wrapping_add(reach.travel_time)));
        }
        candidates.sort_by_key(|candidate| candidate.1);
        if let Some(first) = candidates.first() {
            if self.runtime.graph_asset().is_some() {
                return (self.handle(&first.0), flags);
            }
        }
        for (edge, _) in &candidates {
            match self.runtime.admit_edge(edge, from.origin) {
                Ok(TraversalAdmission::Admitted { .. }) => {
                    let number = self.handle(edge);
                    return (number, flags);
                }
                Ok(TraversalAdmission::Rejected(_)) => continue,
                Err(_) => continue,
            }
        }
        (0, flags)
    }
}
