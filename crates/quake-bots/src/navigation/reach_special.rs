// SPDX-License-Identifier: GPL-2.0-or-later
//! Entity, grapple and weapon-jump reachability from id Software's
//! `be_aas_reach.c`, `AAS_TravelFlagsForTeam` through
//! `AAS_Reachability_WeaponJump`. Port of
//! `bots/navigation/aas-reachability-special.ts`.

use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_core::math::{add3, angle_vectors, dot3, length3, normalize3, scale3, sub3};
use quake_core::numeric::native_atoi;

use super::aas::AasPlane;
use super::aas_at;
use super::reach_driver::ReachabilityContext;
use super::reach_geometry::{
    aas_closest_edge_points, aas_face_center, aas_fall_damage_distance, aas_max_jump_distance,
    AasClosestEdgeState,
};
use super::reach_settings::aas_stop_event;
use super::travel_type;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

const ZERO: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};
const UP: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 1.0,
};
const DOWN: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: -1.0,
};
const MAX_EPAIRKEY: usize = 128;
const FACE_SOLID: i32 = 1;
const FACE_GROUND: i32 = 4;
const AREA_WEAPONJUMP: i32 = 8192;
const LAND_EVENTS: i32 = aas_stop_event::HIT_GROUND
    | aas_stop_event::ENTER_WATER
    | aas_stop_event::ENTER_SLIME
    | aas_stop_event::ENTER_LAVA
    | aas_stop_event::HIT_GROUND_DAMAGE
    | aas_stop_event::TOUCH_JUMP_PAD
    | aas_stop_event::TOUCH_TELEPORTER;
const HAZARD_EVENTS: i32 =
    aas_stop_event::ENTER_SLIME | aas_stop_event::ENTER_LAVA | aas_stop_event::HIT_GROUND_DAMAGE;
const WEAPON_JUMP_ITEMS: [&str; 12] = [
    "item_armor_body",
    "item_armor_combat",
    "item_health_mega",
    "weapon_grenadelauncher",
    "weapon_rocketlauncher",
    "weapon_lightning",
    "weapon_plasmagun",
    "weapon_railgun",
    "weapon_bfg",
    "item_quad",
    "item_regen",
    "item_invulnerability",
];

fn z(point: Vec3, height: f32) -> Vec3 {
    vec3(point.x, point.y, height)
}

fn ma(point: Vec3, scale: f32, direction: Vec3) -> Vec3 {
    add3(point, scale3(direction, scale))
}

fn middle(a: Vec3, b: Vec3) -> Vec3 {
    scale3(add3(a, b), 0.5)
}

fn epair_text(bytes: &[u8]) -> String {
    super::reach_spatial::epair_text(bytes)
}

/// Checked signed-integer conversion.
fn source_int(value: f32) -> i32 {
    let integer = value.trunc();
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        panic!("AAS special reachability float-to-int conversion is undefined");
    }
    integer as i32
}

/// C printf float formatting: promotes the stored binary32 to
/// double and rounds ties to even. Rust's fixed-precision float
/// formatting performs the same correctly-rounded conversion of
/// the exact binary value, so it agrees with the C promotion.
pub fn fixed(value: f32, digits: usize) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    format!("{:.*}", digits, value as f64)
}

fn perimeter(min: Vec3, mid: Vec3, max: Vec3) -> Vec<Vec3> {
    vec![
        vec3(min.x, mid.y, 0.0),
        vec3(mid.x, max.y, 0.0),
        vec3(max.x, mid.y, 0.0),
        vec3(mid.x, min.y, 0.0),
        vec3(min.x, max.y, 0.0),
        vec3(max.x, max.y, 0.0),
        vec3(max.x, min.y, 0.0),
        vec3(min.x, min.y, 0.0),
    ]
}

pub struct AasReachabilitySpecial<'a> {
    pub context: ReachabilityContext<'a>,
}

impl<'a> AasReachabilitySpecial<'a> {
    fn grounded(&self, area: i32) -> bool {
        (self.context.setting(area).flags & 1) != 0
    }

    fn swim_area(&self, area: i32) -> bool {
        (self.context.setting(area).flags & 4) != 0
    }

    fn teleport_area(&self, area: i32) -> bool {
        (self.context.setting(area).contents & 64) != 0
    }

    fn jump_pad_area(&self, area: i32) -> bool {
        (self.context.setting(area).contents & 128) != 0
    }

    pub fn travel_flags_for_team(&self, entity: i32) -> i32 {
        let not_team = self.context.entities.int(entity, "bot_notteam");
        if !not_team.found {
            return 0;
        }
        match not_team.value {
            1 => travel_type::NOTTEAM1,
            2 => travel_type::NOTTEAM2,
            _ => 0,
        }
    }

    pub fn teleport(&mut self) {
        let mut classname_buffer = [0u8; MAX_EPAIRKEY];
        let mut model_buffer = [0u8; MAX_EPAIRKEY];
        let mut target_buffer = [0u8; MAX_EPAIRKEY];
        let mut target_name_buffer = [0u8; MAX_EPAIRKEY];
        let mut model_buffer_initialized = false;
        let mut entity = self.context.entities.next_entity(0);
        while entity != 0 {
            if !self
                .context
                .entities
                .value(entity, "classname", &mut classname_buffer)
                .unwrap_or(false)
            {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let classname = epair_text(&classname_buffer);
            if classname != "trigger_multiple" && classname != "trigger_teleport" {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            if self
                .context
                .entities
                .value(entity, "model", &mut model_buffer)
                .unwrap_or(false)
            {
                model_buffer_initialized = true;
            }
            self.context.print(
                1,
                &format!("{} model = \"{}\"\n", classname, epair_text(&model_buffer)),
            );
            if !model_buffer_initialized {
                panic!("AAS_Reachability_Teleport would read an uninitialized model suffix");
            }
            let model_index = {
                let text = epair_text(&model_buffer);
                let suffix: String = text.chars().skip(1).collect();
                native_atoi(suffix.as_str()) as usize
            };
            let model = self
                .context
                .spatial
                .model_bounds(model_index, ZERO)
                .expect("teleport model");
            if !self
                .context
                .entities
                .value(entity, "target", &mut target_buffer)
                .unwrap_or(false)
            {
                self.context.print(
                    3,
                    &format!(
                        "{} at {} {} {} without target\n",
                        classname,
                        fixed(model.origin.x, 0),
                        fixed(model.origin.y, 0),
                        fixed(model.origin.z, 0)
                    ),
                );
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            if classname == "trigger_multiple" {
                let mut relay = self.context.entities.next_entity(0);
                while relay != 0 {
                    if !self
                        .context
                        .entities
                        .value(relay, "classname", &mut classname_buffer)
                        .unwrap_or(false)
                        || epair_text(&classname_buffer) != "target_teleporter"
                    {
                        relay = self.context.entities.next_entity(relay);
                        continue;
                    }
                    if self
                        .context
                        .entities
                        .value(relay, "targetname", &mut target_name_buffer)
                        .unwrap_or(false)
                        && epair_text(&target_name_buffer) == epair_text(&target_buffer)
                    {
                        break;
                    }
                    relay = self.context.entities.next_entity(relay);
                }
                if relay == 0 {
                    entity = self.context.entities.next_entity(entity);
                    continue;
                }
                if !self
                    .context
                    .entities
                    .value(relay, "target", &mut target_buffer)
                    .unwrap_or(false)
                {
                    self.context.print(3, "target_teleporter without target\n");
                    entity = self.context.entities.next_entity(entity);
                    continue;
                }
            }
            let target = epair_text(&target_buffer);
            let mut destination = self.context.entities.next_entity(0);
            while destination != 0 {
                if self
                    .context
                    .entities
                    .value(destination, "targetname", &mut target_name_buffer)
                    .unwrap_or(false)
                    && epair_text(&target_name_buffer) == target
                {
                    break;
                }
                destination = self.context.entities.next_entity(destination);
            }
            if destination == 0 {
                self.context.print(
                    3,
                    &format!("teleporter without misc_teleporter_dest ({})\n", target),
                );
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let parsed_origin = self.context.entities.vector(destination, "origin");
            if !parsed_origin.found {
                self.context.print(
                    3,
                    &format!("teleporter destination ({}) without origin\n", target),
                );
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let mut destination_origin = parsed_origin.value;
            let mut destination_area = self.context.point_area(destination_origin);
            if !self.teleport_area(destination_area) && !self.jump_pad_area(destination_area) {
                let trace = self.context.spatial.trace_client_bbox(
                    destination_origin,
                    z(destination_origin, destination_origin.z - 64.0),
                    4,
                );
                if trace.start_solid {
                    self.context.print(
                        3,
                        &format!("teleporter destination ({}) in solid\n", target),
                    );
                    entity = self.context.entities.next_entity(entity);
                    continue;
                }
                let _ = self.context.point_area(trace.end);
                let angle = self.context.entities.float(destination, "angle").value;
                let velocity = if angle != 0.0 {
                    scale3(angle_vectors(vec3(0.0, angle, 0.0)).forward, 400.0)
                } else {
                    ZERO
                };
                let prediction = self
                    .context
                    .spatial
                    .predict_client_movement(super::reach_spatial::ClientMovementRequest {
                        entity_num: -1,
                        origin: destination_origin,
                        presence: 2,
                        on_ground: false,
                        velocity,
                        command_move: ZERO,
                        command_frames: 0,
                        max_frames: 30,
                        frame_time: f(0.1) as f32,
                        stop_events: LAND_EVENTS,
                        stop_area: 0,
                        visualize: false,
                    })
                    .expect("teleport prediction");
                destination_area = self.context.point_area(prediction.end);
                if (prediction.stop_event
                    & (aas_stop_event::ENTER_SLIME | aas_stop_event::ENTER_LAVA))
                    != 0
                {
                    self.context.print(
                        2,
                        &format!("teleported into slime or lava at dest {}\n", target),
                    );
                }
                destination_origin = prediction.end;
            }
            let bounds = Bounds {
                min: add3(model.origin, model.bounds.min),
                max: add3(model.origin, model.bounds.max),
            };
            let midpoint = middle(bounds.min, bounds.max);
            let areas = self.context.spatial.link_client_bounds(bounds, 4);
            if areas.is_empty() {
                self.context.print(1, "trigger_multiple not in any area\n");
            }
            for link_area in areas {
                if !self.teleport_area(link_area) {
                    continue;
                }
                let Some(mut reach) = self.context.allocate() else {
                    break;
                };
                reach.set_area(destination_area);
                reach.set_face(0);
                reach.set_edge(0);
                reach.set_start(midpoint);
                reach.set_end(destination_origin);
                reach.set_travel_type(travel_type::TELEPORT | self.travel_flags_for_team(entity));
                reach
                    .set_travel_time(self.context.movement_settings.teleport_time as f64)
                    .expect("travel time");
                self.context.link(link_area, reach);
                self.context.count("teleport");
            }
            entity = self.context.entities.next_entity(entity);
        }
    }

    pub fn elevator(&mut self) {
        let mut classname_buffer = [0u8; MAX_EPAIRKEY];
        let mut model_buffer = [0u8; MAX_EPAIRKEY];
        if self.context.debug {
            self.context.log("AAS_Reachability_Elevator\r\n");
        }
        let mut entity = self.context.entities.next_entity(0);
        while entity != 0 {
            if !self
                .context
                .entities
                .value(entity, "classname", &mut classname_buffer)
                .unwrap_or(false)
                || epair_text(&classname_buffer) != "func_plat"
            {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            if self.context.debug {
                self.context.log("found func plat\r\n");
            }
            if !self
                .context
                .entities
                .value(entity, "model", &mut model_buffer)
                .unwrap_or(false)
            {
                self.context.print(3, "func_plat without model\n");
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let model_number = {
                let text = epair_text(&model_buffer);
                let suffix: String = text.chars().skip(1).collect();
                native_atoi(suffix.as_str())
            };
            if model_number <= 0 {
                self.context
                    .print(3, "func_plat with invalid model number\n");
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let model = self
                .context
                .spatial
                .model_bounds(model_number as usize, ZERO)
                .expect("elevator model");
            let origin = self.context.entities.vector(entity, "origin").value;
            let mut min = model.bounds.min;
            let mut max = model.bounds.max;
            let mut lip = self.context.entities.float(entity, "lip").value;
            if lip == 0.0 {
                lip = 8.0;
            }
            let mut height = self.context.entities.float(entity, "height").value;
            if height == 0.0 {
                height = f(f(max.z as f64 - min.z as f64) - lip as f64) as f32;
            }
            let mut speed = self.context.entities.float(entity, "speed").value;
            if speed == 0.0 {
                speed = 200.0;
            }
            let pos2 = z(origin, origin.z - height);
            let sum = add3(min, max);
            let center = vec3(
                pos2.x + 0.5 * sum.x,
                pos2.y + 0.5 * sum.y,
                pos2.z + 0.5 * sum.z,
            );
            let platform_bottom = z(
                center,
                (f(max.z as f64 - f(origin.z as f64 - pos2.z as f64)) + 2.0) as f32,
            );
            let platform_top = z(center, max.z + 2.0);
            min = sub3(min, vec3(1.0, 1.0, 1.0));
            max = add3(max, vec3(1.0, 1.0, 1.0));
            let mid = middle(min, max);
            let bottom_sides = perimeter(min, mid, max);
            for offset in bottom_sides
                .iter()
                .copied()
                .map(Some)
                .chain(std::iter::once(None))
            {
                let (bottom_origin, area1) = if let Some(offset) = offset {
                    let mut bottom_origin = vec3(
                        origin.x + offset.x,
                        origin.y + offset.y,
                        platform_bottom.z + 16.0,
                    );
                    let mut area1 = self.context.point_area(bottom_origin);
                    let mut k = 0;
                    while k < 16 {
                        if area1 != 0 && (self.grounded(area1) || self.swim_area(area1)) {
                            break;
                        }
                        bottom_origin = z(bottom_origin, bottom_origin.z + 4.0);
                        area1 = self.context.point_area(bottom_origin);
                        k += 1;
                    }
                    if k >= 16 {
                        continue;
                    }
                    (bottom_origin, area1)
                } else {
                    let mut bottom_origin = z(platform_top, platform_top.z + 24.0);
                    let area1 = self.context.point_area(bottom_origin);
                    if area1 == 0 {
                        continue;
                    }
                    bottom_origin = z(platform_bottom, platform_bottom.z + 24.0);
                    (bottom_origin, area1)
                };
                for _n in 0..3 {
                    let mut created = false;
                    min = sub3(min, vec3(4.0, 4.0, 4.0));
                    max = add3(max, vec3(4.0, 4.0, 4.0));
                    let top_sides = perimeter(min, mid, max);
                    for offset in top_sides {
                        let mut top_origin = vec3(
                            origin.x + offset.x,
                            origin.y + offset.y,
                            platform_top.z + 16.0,
                        );
                        let mut area2 = self.context.point_area(top_origin);
                        let mut l = 0;
                        while l < 16 {
                            if area2 != 0 && (self.grounded(area2) || self.swim_area(area2)) {
                                let trace = self.context.spatial.trace_client_bbox(
                                    z(platform_top, platform_top.z + 32.0),
                                    z(top_origin, top_origin.z + 1.0),
                                    4,
                                );
                                if trace.fraction >= 1.0 {
                                    break;
                                }
                            }
                            top_origin = z(top_origin, top_origin.z + 4.0);
                            area2 = self.context.point_area(top_origin);
                            l += 1;
                        }
                        if l >= 16
                            || area2 == area1
                            || !self.grounded(area2)
                            || self.context.exists(area1, area2)
                        {
                            continue;
                        }
                        let outward = normalize3(sub3(bottom_origin, platform_bottom));
                        let start = vec3(
                            bottom_origin.x + f(24.0 * outward.x as f64) as f32,
                            bottom_origin.y + f(24.0 * outward.y as f64) as f32,
                            bottom_origin.z,
                        );
                        let in_range = [0usize, 1, 2].iter().all(|&axis| {
                            let (s, o_min, o_max) = match axis {
                                0 => (
                                    start.x,
                                    f(origin.x as f64 + min.x as f64) as f32,
                                    f(origin.x as f64 + max.x as f64) as f32,
                                ),
                                1 => (
                                    start.y,
                                    f(origin.y as f64 + min.y as f64) as f32,
                                    f(origin.y as f64 + max.y as f64) as f32,
                                ),
                                _ => (
                                    start.z,
                                    f(origin.z as f64 + min.z as f64) as f32,
                                    f(origin.z as f64 + max.z as f64) as f32,
                                ),
                            };
                            s >= o_min && s <= o_max
                        });
                        if !in_range {
                            continue;
                        }
                        let Some(mut reach) = self.context.allocate() else {
                            continue;
                        };
                        reach.set_area(area2);
                        reach.set_face(model_number);
                        reach.set_edge(source_int(height));
                        reach.set_start(start);
                        reach.set_end(top_origin);
                        reach.set_travel_type(
                            travel_type::ELEVATOR | self.travel_flags_for_team(entity),
                        );
                        reach
                            .set_travel_time(f(self.context.movement_settings.start_elevator_time
                                as f64
                                + f(f(height as f64 * 100.0) / speed as f64)))
                            .expect("travel time");
                        self.context.link(area1, reach);
                        // TS writes n = 9999 on creation: the j loop
                        // finishes, then the n loop exits.
                        created = true;
                        self.context.count("elevator");
                        if self.context.debug {
                            self.context
                                .log(&format!("elevator reach from {} to {}\r\n", area1, area2));
                        }
                    }
                    if created {
                        break;
                    }
                }
                let _ = (bottom_origin, area1);
            }
            entity = self.context.entities.next_entity(entity);
        }
    }

    fn find_face_reachabilities(
        &mut self,
        points: &[Vec3],
        plane: &AasPlane,
        towards_face: bool,
    ) -> Option<Box<super::reach_settings::AasLinkedReachability>> {
        let settings = self.context.movement_settings;
        let mut links: Option<Box<super::reach_settings::AasLinkedReachability>> = None;
        let mut best_face = 0i32;
        let mut best_plane: Option<AasPlane> = None;
        let mut state = AasClosestEdgeState::default();
        let area_count = self.context.asset.areas.len() as i32;
        for area_number in 1..area_count {
            let area = *aas_at(&self.context.asset.areas, area_number as usize).expect("area");
            let mut best_distance = 999999.0f32;
            for j in 0..area.face_count {
                let face_number = *aas_at(
                    &self.context.asset.face_indexes,
                    (area.first_face + j) as usize,
                )
                .expect("face index");
                let face = *aas_at(
                    &self.context.asset.faces,
                    face_number.unsigned_abs() as usize,
                )
                .expect("face");
                if (face.flags & FACE_GROUND) == 0 {
                    continue;
                }
                let face_plane =
                    *aas_at(&self.context.asset.planes, face.plane as usize).expect("plane");
                for k in 0..face.edge_count {
                    let edge = *aas_at(
                        &self.context.asset.edges,
                        (*aas_at(
                            &self.context.asset.edge_indexes,
                            (face.first_edge + k) as usize,
                        )
                        .expect("edge index"))
                        .unsigned_abs() as usize,
                    )
                    .expect("edge");
                    let v1 =
                        *aas_at(&self.context.asset.vertices, edge[0] as usize).expect("vertex");
                    let v2 =
                        *aas_at(&self.context.asset.vertices, edge[1] as usize).expect("vertex");
                    for l in 0..points.len() {
                        let distance = aas_closest_edge_points(
                            v1,
                            v2,
                            points[l],
                            points[(l + 1) % points.len()],
                            &face_plane,
                            plane,
                            &mut state,
                            &mut best_distance,
                        );
                        if distance < best_distance {
                            best_face = face_number;
                            best_plane = Some(face_plane);
                            best_distance = distance;
                        }
                    }
                }
            }
            if best_distance > 192.0 {
                continue;
            }
            let Some(range) = state.range else {
                panic!("AAS_FindFaceReachabilities would read uninitialized closest-edge points");
            };
            let Some(best_plane) = best_plane else {
                panic!("AAS_FindFaceReachabilities would read uninitialized closest-edge points");
            };
            let mut start = middle(range.start1, range.start2);
            let mut end = middle(range.end1, range.end2);
            if !towards_face {
                std::mem::swap(&mut start, &mut end);
            }
            state.range = Some(super::reach_geometry::AasClosestEdgeRange {
                start1: start,
                end1: end,
                start2: range.start2,
                end2: range.end2,
            });
            let horizontal_distance = length3(z(sub3(end, start), 0.0));
            if horizontal_distance
                > f(2.0 * aas_max_jump_distance(&settings, settings.jump_velocity) as f64) as f32
            {
                continue;
            }
            if f(end.z as f64 - 32.0) as f32 > start.z || end.z < f(start.z as f64 - 128.0) as f32 {
                continue;
            }
            if horizontal_distance > 32.0
                && !self
                    .context
                    .spatial
                    .horizontal_velocity_for_jump(0.0, start, end)
                    .0
            {
                continue;
            }
            start = z(start, start.z + 1.0);
            end = z(end, end.z + 1.0);
            state.range = Some(super::reach_geometry::AasClosestEdgeRange {
                start1: start,
                end1: end,
                start2: range.start2,
                end2: range.end2,
            });
            let test = z(if towards_face { end } else { start }, 0.0);
            let test_point = z(
                test,
                f(
                    f(best_plane.distance as f64 - dot3(best_plane.normal, test) as f64)
                        / best_plane.normal.z as f64,
                ) as f32,
            );
            if !self
                .context
                .spatial
                .point_inside_face(best_face.abs(), test_point, f(0.1) as f32)
                && f(end.z as f64 - 16.0) as f32 > start.z
            {
                continue;
            }
            let Some(mut reach) = self.context.allocate() else {
                return links;
            };
            reach.set_area(area_number);
            reach.set_face(0);
            reach.set_edge(0);
            reach.set_start(start);
            reach.set_end(end);
            reach.set_travel_type(0);
            reach.set_travel_time(0.0).expect("travel time");
            let start = reach.start();
            let end = reach.end();
            reach.next = links;
            links = Some(reach);
            self.context
                .permanent_line(start, end, if towards_face { 1 } else { 2 });
        }
        links
    }

    pub fn func_bobbing(&mut self) {
        let mut classname_buffer = [0u8; MAX_EPAIRKEY];
        let mut model_buffer = [0u8; MAX_EPAIRKEY];
        let mut entity = self.context.entities.next_entity(0);
        while entity != 0 {
            if !self
                .context
                .entities
                .value(entity, "classname", &mut classname_buffer)
                .unwrap_or(false)
                || epair_text(&classname_buffer) != "func_bobbing"
            {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let mut height = self.context.entities.float(entity, "height").value;
            if height == 0.0 {
                height = 32.0;
            }
            if !self
                .context
                .entities
                .value(entity, "model", &mut model_buffer)
                .unwrap_or(false)
            {
                self.context.print(3, "func_bobbing without model\n");
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let model_number = {
                let text = epair_text(&model_buffer);
                let suffix: String = text.chars().skip(1).collect();
                native_atoi(suffix.as_str())
            };
            if model_number <= 0 {
                self.context
                    .print(3, "func_bobbing with invalid model number\n");
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let origin = self.context.entities.vector(entity, "origin").value;
            let model = self
                .context
                .spatial
                .model_bounds(model_number as usize, ZERO)
                .expect("funcbob model");
            let min = add3(model.bounds.min, origin);
            let max = add3(model.bounds.max, origin);
            let mid = middle(min, max);
            let spawn_flags = self.context.entities.int(entity, "spawnflags").value;
            let axis: usize = if (spawn_flags & 1) != 0 {
                0
            } else if (spawn_flags & 2) != 0 {
                1
            } else {
                2
            };
            let component = |point: Vec3| match axis {
                0 => point.x,
                1 => point.y,
                _ => point.z,
            };
            let move_start = {
                let mut point = mid;
                match axis {
                    0 => point.x = f(mid.x as f64 - height as f64) as f32,
                    1 => point.y = f(mid.y as f64 - height as f64) as f32,
                    _ => point.z = f(mid.z as f64 - height as f64) as f32,
                }
                point
            };
            let move_end = {
                let mut point = mid;
                match axis {
                    0 => point.x = f(mid.x as f64 + height as f64) as f32,
                    1 => point.y = f(mid.y as f64 + height as f64) as f32,
                    _ => point.z = f(mid.z as f64 + height as f64) as f32,
                }
                point
            };
            self.context.log(&format!(
                "funcbob model {}, start = {{{}, {}, {}}} end = {{{}, {}, {}}}\n",
                model_number,
                fixed(move_start.x, 1),
                fixed(move_start.y, 1),
                fixed(move_start.z, 1),
                fixed(move_end.x, 1),
                fixed(move_end.y, 1),
                fixed(move_end.z, 1),
            ));
            let make_face = |point: Vec3| -> [Vec3; 4] {
                let top = f(f(point.z as f64 + f(max.z as f64 - mid.z as f64)) + 24.0) as f32;
                [
                    vec3(
                        point.x + f(max.x as f64 - mid.x as f64) as f32,
                        point.y + f(max.y as f64 - mid.y as f64) as f32,
                        top,
                    ),
                    vec3(
                        point.x + f(max.x as f64 - mid.x as f64) as f32,
                        point.y + f(min.y as f64 - mid.y as f64) as f32,
                        top,
                    ),
                    vec3(
                        point.x + f(min.x as f64 - mid.x as f64) as f32,
                        point.y + f(min.y as f64 - mid.y as f64) as f32,
                        top,
                    ),
                    vec3(
                        point.x + f(min.x as f64 - mid.x as f64) as f32,
                        point.y + f(max.y as f64 - mid.y as f64) as f32,
                        top,
                    ),
                ]
            };
            let start_points = make_face(move_start);
            let end_points = make_face(move_end);
            let start_plane = AasPlane {
                normal: UP,
                distance: start_points[0].z,
                plane_type: 2,
            };
            let end_plane = AasPlane {
                normal: UP,
                distance: end_points[0].z,
                plane_type: 2,
            };
            let top_offset = f(f(max.z as f64 - mid.z as f64) + 24.0) as f32;
            let start_top = z(move_start, move_start.z + top_offset);
            let end_top = z(move_end, move_end.z + top_offset);
            if self.context.point_area(start_top) == 0 || self.context.point_area(end_top) == 0 {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            for direction in 0..2 {
                let starts = if direction == 0 {
                    self.find_face_reachabilities(&start_points, &start_plane, true)
                } else {
                    self.find_face_reachabilities(&end_points, &end_plane, true)
                };
                let ends = if direction == 0 {
                    self.find_face_reachabilities(&end_points, &end_plane, false)
                } else {
                    self.find_face_reachabilities(&start_points, &start_plane, false)
                };
                let mut starts = starts;
                let mut ends = ends;
                while let Some(mut start_reach) = starts.take() {
                    starts = start_reach.next.take();
                    let end_top_point = if direction == 0 { start_top } else { end_top };
                    let outward = normalize3(z(sub3(start_reach.start(), end_top_point), 0.0));
                    let mut start = ma(start_reach.start(), 1.0, outward);
                    let mut end = ma(start_reach.start(), 16.0, outward);
                    start = z(start, start.z + 1.0);
                    end = z(end, end.z + 1.0);
                    let crossings = self.context.spatial.trace_areas(start, end, 10);
                    if crossings.is_empty() {
                        continue;
                    }
                    if crossings.len() > 1 {
                        start_reach.set_start(crossings[1].point);
                    } else {
                        start_reach.set_start(end);
                    }
                    if self.context.point_area(start_reach.start()) == 0
                        || self.context.point_area(start_reach.end()) == 0
                    {
                        continue;
                    }
                    // The end list is re-walked per start reach.
                    let mut cursor = ends.take();
                    // NOTE: `cursor` visits each end reach per start
                    // reach exactly like the TS nested loops; the
                    // re-linked remainder is restored below.
                    let mut visited: Vec<Box<super::reach_settings::AasLinkedReachability>> =
                        Vec::new();
                    while let Some(mut end_reach) = cursor.take() {
                        cursor = end_reach.next.take();
                        self.context.log(&format!(
                            "funcbob reach from area {} to {}\n",
                            start_reach.area(),
                            end_reach.area()
                        ));
                        let Some(mut reach) = self.context.allocate() else {
                            panic!("AAS_Reachability_FuncBobbing would dereference a failed reachability allocation");
                        };
                        let (high, low) = if direction == 0 {
                            (component(move_start), component(move_end))
                        } else {
                            (component(move_end), component(move_start))
                        };
                        reach.set_edge((source_int(high) << 16) | (source_int(low) & 0xffff));
                        reach.set_face((spawn_flags << 16) | model_number);
                        reach.set_start(start_reach.start());
                        reach.set_end(end_reach.end());
                        reach.set_travel_type(
                            travel_type::FUNCBOB | self.travel_flags_for_team(entity),
                        );
                        reach
                            .set_travel_time(self.context.movement_settings.func_bob_time as f64)
                            .expect("travel time");
                        self.context.count("funcbob");
                        let area = start_reach.area();
                        self.context.link(area, reach);
                        visited.push(end_reach);
                    }
                    // Restore the end list (TS keeps the lists alive
                    // across the start loop).
                    ends = None;
                    for end_reach in visited.into_iter().rev() {
                        let mut end_reach = end_reach;
                        end_reach.next = ends;
                        ends = Some(end_reach);
                    }
                }
                // Free the temporary lists.
                let mut link = starts;
                while let Some(current) = link.take() {
                    let mut current = current;
                    let next = current.next.take();
                    link = next;
                    self.context.free(current);
                }
                let mut link = ends;
                while let Some(current) = link.take() {
                    let mut current = current;
                    let next = current.next.take();
                    link = next;
                    self.context.free(current);
                }
                if (spawn_flags & 3) == 0 {
                    break;
                }
            }
            entity = self.context.entities.next_entity(entity);
        }
    }

    pub fn jump_pad(&mut self) {
        let mut classname_buffer = [0u8; MAX_EPAIRKEY];
        let visualize_jump_pads =
            source_int((self.context.variables)("bot_visualizejumppads", "0") as f32) != 0;
        let mut entity = self.context.entities.next_entity(0);
        while entity != 0 {
            if !self
                .context
                .entities
                .value(entity, "classname", &mut classname_buffer)
                .unwrap_or(false)
                || epair_text(&classname_buffer) != "trigger_push"
            {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let pad = self.context.spatial.get_jump_pad_info(entity);
            let Some(pad) = pad else {
                entity = self.context.entities.next_entity(entity);
                continue;
            };
            let areas = self.context.spatial.link_client_bounds(pad.bounds, 4);
            let pad_link = areas.iter().copied().find(|&area| self.jump_pad_area(area));
            if pad_link.is_none() {
                self.context
                    .print(1, "trigger_push not in any jump pad area\n");
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            self.context.print(
                1,
                &format!(
                    "found a trigger_push with velocity {} {} {}\n",
                    fixed(pad.velocity.x, 6),
                    fixed(pad.velocity.y, 6),
                    fixed(pad.velocity.z, 6)
                ),
            );
            let mut start = pad.start;
            let mut velocity = pad.velocity;
            if velocity.x != 0.0 || velocity.y != 0.0 {
                let mut move_opt: Option<super::reach_spatial::AasClientMove> = None;
                let mut destination_area = 0;
                let mut frame = 0;
                while frame < 20 {
                    let move_now = self
                        .context
                        .spatial
                        .predict_client_movement(super::reach_spatial::ClientMovementRequest {
                            entity_num: -1,
                            origin: start,
                            presence: 2,
                            on_ground: false,
                            velocity,
                            command_move: ZERO,
                            command_frames: 0,
                            max_frames: 30,
                            frame_time: f(0.1) as f32,
                            stop_events: LAND_EVENTS,
                            stop_area: 0,
                            visualize: visualize_jump_pads,
                        })
                        .expect("jump pad prediction");
                    move_opt = Some(move_now);
                    destination_area = move_now.end_area;
                    let found = areas
                        .iter()
                        .any(|&area| self.jump_pad_area(area) && area == destination_area);
                    if !found {
                        break;
                    }
                    start = move_now.end;
                    velocity = move_now.velocity;
                    frame += 1;
                }
                let frame = frame;
                if destination_area != 0 && frame < 20 {
                    let move_now = move_opt.expect("jump pad move");
                    for &link_area in &areas {
                        if !self.jump_pad_area(link_area)
                            || self.context.exists(link_area, destination_area)
                        {
                            continue;
                        }
                        let Some(mut reach) = self.context.allocate() else {
                            return;
                        };
                        reach.set_area(destination_area);
                        reach.set_face(source_int(velocity.z));
                        reach.set_edge(source_int(
                            (f(f(velocity.x as f64 * velocity.x as f64)
                                + f(velocity.y as f64 * velocity.y as f64)))
                            .sqrt() as f32,
                        ));
                        reach.set_start(start);
                        reach.set_end(move_now.end);
                        reach.set_travel_type(
                            travel_type::JUMPPAD | self.travel_flags_for_team(entity),
                        );
                        reach
                            .set_travel_time(self.context.movement_settings.jump_pad_time as f64)
                            .expect("travel time");
                        self.context.link(link_area, reach);
                        self.context.count("jumppad");
                    }
                }
            }
            // Air-controlled sweep (source continue retains the
            // temporary area links).
            if velocity.x.abs() > 100.0 || velocity.y.abs() > 100.0 {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let area_count = self.context.asset.areas.len() as i32;
            for destination_area in 1..area_count {
                let blocked = areas.iter().any(|&area| {
                    self.context.exists(area, destination_area)
                        || (self.jump_pad_area(area) && area == destination_area)
                });
                if blocked {
                    continue;
                }
                let area =
                    *aas_at(&self.context.asset.areas, destination_area as usize).expect("area");
                for i in 0..area.face_count {
                    let face_number = *aas_at(
                        &self.context.asset.face_indexes,
                        (area.first_face + i) as usize,
                    )
                    .expect("face index");
                    let face = *aas_at(
                        &self.context.asset.faces,
                        face_number.unsigned_abs() as usize,
                    )
                    .expect("face");
                    if (face.flags & FACE_GROUND) == 0 {
                        continue;
                    }
                    let face_center = aas_face_center(self.context.asset, face_number);
                    if face_center.z < start.z {
                        continue;
                    }
                    let jump = self.context.spatial.horizontal_velocity_for_jump(
                        velocity.z,
                        start,
                        face_center,
                    );
                    if !(jump.0 && jump.1 < 150.0) {
                        continue;
                    }
                    let direction = normalize3(z(sub3(face_center, start), 0.0));
                    let command = scale3(direction, jump.1);
                    let prediction = self
                        .context
                        .spatial
                        .predict_client_movement(super::reach_spatial::ClientMovementRequest {
                            entity_num: -1,
                            origin: start,
                            presence: 2,
                            on_ground: false,
                            velocity,
                            command_move: command,
                            command_frames: 30,
                            max_frames: 30,
                            frame_time: f(0.1) as f32,
                            stop_events: (LAND_EVENTS & !aas_stop_event::HIT_GROUND)
                                | aas_stop_event::HIT_GROUND_AREA,
                            stop_area: destination_area,
                            visualize: false,
                        })
                        .expect("jump pad air prediction");
                    if prediction.frames >= 30
                        || (prediction.stop_event & HAZARD_EVENTS) != 0
                        || (prediction.stop_event
                            & (aas_stop_event::HIT_GROUND_AREA
                                | aas_stop_event::TOUCH_JUMP_PAD
                                | aas_stop_event::TOUCH_TELEPORTER))
                            == 0
                    {
                        continue;
                    }
                    let returns = areas.contains(&prediction.end_area);
                    if returns {
                        continue;
                    }
                    for &link_area in &areas {
                        if !self.jump_pad_area(link_area)
                            || self.context.exists(link_area, destination_area)
                        {
                            continue;
                        }
                        let Some(mut reach) = self.context.allocate() else {
                            return;
                        };
                        reach.set_area(prediction.end_area);
                        reach.set_face(source_int(velocity.z));
                        reach.set_edge(source_int(
                            (f(f(command.x as f64 * command.x as f64)
                                + f(command.y as f64 * command.y as f64)))
                            .sqrt() as f32,
                        ));
                        reach.set_start(start);
                        reach.set_end(face_center);
                        reach.set_travel_type(
                            travel_type::JUMPPAD | self.travel_flags_for_team(entity),
                        );
                        reach
                            .set_travel_time(
                                self.context.movement_settings.air_controlled_jump_pad_time as f64,
                            )
                            .expect("travel time");
                        self.context.link(link_area, reach);
                        self.context.count("jumppad");
                    }
                }
            }
            entity = self.context.entities.next_entity(entity);
        }
    }

    pub fn grapple(&mut self, from: i32, to: i32) -> bool {
        if (!self.grounded(from) && !self.swim_area(from))
            || (self.context.setting(from).presence & 2) == 0
        {
            return false;
        }
        if self.swim_area(from) {
            return false;
        }
        let settings = self.context.movement_settings;
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        if area2.bounds.max.z < area1.bounds.min.z {
            return false;
        }
        if self.context.point_area(area1.center) == 0 {
            self.context.log(&format!(
                "area {} center {} {} {} in solid?\r\n",
                from,
                fixed(area1.center.x, 6),
                fixed(area1.center.y, 6),
                fixed(area1.center.z, 6)
            ));
        }
        let floor = self.context.spatial.trace_client_bbox(
            area1.center,
            z(area1.center, area1.center.z - 1000.0),
            4,
        );
        if floor.start_solid {
            return false;
        }
        let area_start = floor.end;
        for i in 0..area2.face_count {
            let face_number = *aas_at(
                &self.context.asset.face_indexes,
                (area2.first_face + i) as usize,
            )
            .expect("face index");
            let face = *aas_at(
                &self.context.asset.faces,
                face_number.unsigned_abs() as usize,
            )
            .expect("face");
            if (face.flags & FACE_SOLID) == 0 {
                continue;
            }
            let edge = *aas_at(
                &self.context.asset.edges,
                (*aas_at(&self.context.asset.edge_indexes, face.first_edge as usize)
                    .expect("edge index"))
                .unsigned_abs() as usize,
            )
            .expect("edge");
            let vertex = *aas_at(&self.context.asset.vertices, edge[0] as usize).expect("vertex");
            let plane = *aas_at(&self.context.asset.planes, face.plane as usize).expect("plane");
            if dot3(plane.normal, sub3(vertex, area_start)) > 0.0 {
                continue;
            }
            let face_center = aas_face_center(self.context.asset, face_number);
            if face_center.z < f(area_start.z as f64 + 64.0) as f32
                || dot3(plane.normal, DOWN) < 0.0
            {
                continue;
            }
            let delta = sub3(face_center, area_start);
            let horizontal_distance = length3(z(delta, 0.0));
            if horizontal_distance == 0.0
                || horizontal_distance > 2000.0
                || f(delta.z as f64 / horizontal_distance as f64)
                    < (2.0 * std::f64::consts::PI * 15.0 / 360.0).tan()
            {
                continue;
            }
            let bsp_trace = self.context.spatial.trace(
                face_center,
                ma(face_center, -500.0, plane.normal),
                None,
                1,
            );
            if (bsp_trace.surface_flags & 4) != 0 || f(bsp_trace.fraction as f64 * 500.0) > 32.0 {
                continue;
            }
            let start = ma(area_start, 4.0, normalize3(sub3(face_center, area_start)));
            let approach = self
                .context
                .spatial
                .trace_client_bbox(start, bsp_trace.end, 2);
            if length3(sub3(approach.end, face_center)) > 24.0 {
                continue;
            }
            let landing = self.context.spatial.trace_client_bbox(
                approach.end,
                z(
                    approach.end,
                    approach.end.z - aas_fall_damage_distance(&settings) as f32,
                ),
                2,
            );
            if landing.fraction >= 1.0 {
                continue;
            }
            let destination_area = self.context.point_area(landing.end);
            if (self.context.setting(destination_area).contents & (2 | 4)) != 0
                || destination_area == from
                || self.context.exists(from, destination_area)
                || !self.grounded(destination_area)
            {
                continue;
            }
            let crossings = self
                .context
                .spatial
                .trace_areas(area_start, bsp_trace.end, 20);
            if crossings.len() >= 20
                || crossings
                    .iter()
                    .any(|crossing| (self.context.setting(crossing.area).contents & 8) != 0)
            {
                continue;
            }
            let Some(mut reach) = self.context.allocate() else {
                return false;
            };
            reach.set_area(destination_area);
            reach.set_face(face_number);
            reach.set_edge(0);
            reach.set_start(area_start);
            reach.set_end(bsp_trace.end);
            reach.set_travel_type(travel_type::GRAPPLEHOOK);
            reach
                .set_travel_time(
                    settings.start_grapple_time as f64
                        + length3(sub3(reach.end(), reach.start())) as f64 * 0.25,
                )
                .expect("travel time");
            self.context.link(from, reach);
            self.context.count("grapple");
        }
        false
    }

    pub fn set_weapon_jump_area_flags(&mut self) {
        let bounds = Bounds {
            min: vec3(-15.0, -15.0, -15.0),
            max: vec3(15.0, 15.0, 15.0),
        };
        let mut classname_buffer = [0u8; MAX_EPAIRKEY];
        let mut count = 0;
        let mut entity = self.context.entities.next_entity(0);
        while entity != 0 {
            if !self
                .context
                .entities
                .value(entity, "classname", &mut classname_buffer)
                .unwrap_or(false)
            {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let classname = epair_text(&classname_buffer);
            if !WEAPON_JUMP_ITEMS.contains(&classname.as_str()) {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let parsed = self.context.entities.vector(entity, "origin");
            if !parsed.found {
                entity = self.context.entities.next_entity(entity);
                continue;
            }
            let mut origin = parsed.value;
            if (self.context.entities.int(entity, "spawnflags").value & 1) == 0 {
                let dropped = self.context.spatial.drop_to_floor(origin, bounds);
                origin = dropped.1;
                if !dropped.0 {
                    self.context.print(
                        1,
                        &format!(
                            "{} in solid at ({} {} {})\n",
                            classname,
                            fixed(origin.x, 1),
                            fixed(origin.y, 1),
                            fixed(origin.z, 1)
                        ),
                    );
                }
            }
            let area = self.context.spatial.best_reachable_area(
                origin,
                bounds,
                &self.context.settings.clone(),
            );
            self.context.setting_mut(area.0).flags |= AREA_WEAPONJUMP;
            count += 1;
            entity = self.context.entities.next_entity(entity);
        }
        let area_count = self.context.asset.areas.len() as i32;
        for area in 1..area_count {
            if !self.jump_pad_area(area) {
                continue;
            }
            self.context.setting_mut(area).flags |= AREA_WEAPONJUMP;
            count += 1;
        }
        self.context
            .print(1, &format!("{} weapon jump areas\n", count));
    }

    pub fn weapon_jump(&mut self, from: i32, to: i32) -> bool {
        if !self.grounded(from)
            || self.swim_area(from)
            || !self.grounded(to)
            || (self.context.setting(to).flags & AREA_WEAPONJUMP) == 0
        {
            return false;
        }
        let settings = self.context.movement_settings;
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        if area2.bounds.max.z < area1.bounds.min.z {
            return false;
        }
        if self.context.point_area(area1.center) == 0 {
            self.context.log(&format!(
                "area {} center {} {} {} in solid?\r\n",
                from,
                fixed(area1.center.x, 6),
                fixed(area1.center.y, 6),
                fixed(area1.center.z, 6)
            ));
        }
        let floor = self.context.spatial.trace_client_bbox(
            area1.center,
            z(area1.center, area1.center.z - 1000.0),
            4,
        );
        if floor.start_solid {
            return false;
        }
        let start = floor.end;
        for i in 0..area2.face_count {
            let face_number = *aas_at(
                &self.context.asset.face_indexes,
                (area2.first_face + i) as usize,
            )
            .expect("face index");
            let face = *aas_at(
                &self.context.asset.faces,
                face_number.unsigned_abs() as usize,
            )
            .expect("face");
            if (face.flags & FACE_GROUND) == 0 {
                continue;
            }
            let face_center = aas_face_center(self.context.asset, face_number);
            if face_center.z < f(start.z as f64 + 64.0) as f32 {
                continue;
            }
            // The compiled source loop permits only n == 0, the rocket-jump branch.
            let velocity = self.context.spatial.rocket_jump_z_velocity(start);
            let jump =
                self.context
                    .spatial
                    .horizontal_velocity_for_jump(velocity, start, face_center);
            if !(jump.0 && jump.1 < 300.0) {
                continue;
            }
            let command = scale3(normalize3(z(sub3(face_center, start), 0.0)), jump.1);
            let prediction = self
                .context
                .spatial
                .predict_client_movement(super::reach_spatial::ClientMovementRequest {
                    entity_num: -1,
                    origin: start,
                    presence: 2,
                    on_ground: true,
                    velocity: vec3(0.0, 0.0, velocity),
                    command_move: command,
                    command_frames: 30,
                    max_frames: 30,
                    frame_time: f(0.1) as f32,
                    stop_events: (LAND_EVENTS & !aas_stop_event::TOUCH_TELEPORTER)
                        | aas_stop_event::HIT_GROUND_AREA,
                    stop_area: to,
                    visualize: false,
                })
                .expect("rocket jump prediction");
            if prediction.frames >= 30
                || (prediction.stop_event & HAZARD_EVENTS) != 0
                || (prediction.stop_event
                    & (aas_stop_event::HIT_GROUND_AREA | aas_stop_event::TOUCH_JUMP_PAD))
                    == 0
            {
                continue;
            }
            let Some(mut reach) = self.context.allocate() else {
                return false;
            };
            reach.set_area(to);
            reach.set_face(0);
            reach.set_edge(0);
            reach.set_start(start);
            reach.set_end(face_center);
            reach.set_travel_type(travel_type::ROCKETJUMP);
            reach
                .set_travel_time(settings.rocket_jump_time as f64)
                .expect("travel time");
            self.context.link(from, reach);
            self.context.count("rocketjump");
            return true;
        }
        false
    }
}
