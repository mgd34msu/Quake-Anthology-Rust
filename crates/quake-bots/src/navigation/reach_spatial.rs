// SPDX-License-Identifier: GPL-2.0-or-later
//! Source AAS sampling and entity queries over shared assets.
//! Port of `bots/navigation/aas-reachability-spatial.ts`.
//!
//! The live scene (`SceneQueries` + `DecodedWorld` models) is staged
//! behind `ReachabilityWorld`; movement prediction behind
//! `ReachabilityPrediction`.

use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_core::common_parse::parse_entities;
use quake_core::math::{add3, angle_vectors, cross3, dot3, length3, normalize3, scale3, sub3};
use quake_core::numeric::{native_atof, native_atoi};
use quake_world::collision2::{convert_contents, convert_surface_flags, CollisionFamily};

use super::aas::{
    aas_bbox_areas, aas_point_area, aas_trace_areas, aas_trace_client_bbox, AasAreaCrossing,
    AasAsset, AasTrace,
};
use super::reach_settings::AasMovementSettings;
use super::{aas_at, NavigationProfile};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

const ZERO: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

fn ma(start: Vec3, amount: f32, direction: Vec3) -> Vec3 {
    add3(start, scale3(direction, amount))
}

/// Staged `SceneQueries` (q3 policy) + `DecodedWorld` models surface.
/// Raw results carry the source family; the spatial host converts
/// them to q3 exactly like the TS code does.
pub trait ReachabilityWorld {
    /// Raw contents; q2 sources return merged contents.
    fn point_contents_raw(&self, point: Vec3) -> (CollisionFamily, i32);
    /// Raw trace; surface flags are provider-family values.
    fn trace_raw(
        &self,
        start: Vec3,
        end: Vec3,
        bounds: Option<Bounds>,
        mask: i32,
    ) -> (CollisionFamily, ReachTrace);
    /// Model bounds; `None` is the `RangeError` index gate.
    fn model_bounds_raw(&self, model: usize) -> Option<Bounds>;
}

/// Staged host-trace fields the reachability builder reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReachTrace {
    pub start_solid: bool,
    pub all_solid: bool,
    pub fraction: f32,
    pub end: Vec3,
    pub surface_flags: i32,
    pub entity_num: i32,
    pub plane: Option<i32>,
}

impl Default for ReachTrace {
    fn default() -> Self {
        ReachTrace {
            start_solid: false,
            all_solid: false,
            fraction: 1.0,
            end: ZERO,
            surface_flags: 0,
            entity_num: 0,
            plane: None,
        }
    }
}

/// Prediction request (`BotMovementPrediction` subset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientMovementRequest {
    pub entity_num: i32,
    pub origin: Vec3,
    pub presence: i32,
    pub on_ground: bool,
    pub velocity: Vec3,
    pub command_move: Vec3,
    pub command_frames: i32,
    pub max_frames: i32,
    pub frame_time: f32,
    pub stop_events: i32,
    pub stop_area: i32,
    pub visualize: bool,
}

/// Prediction result (`BotTravelPredictionResult` subset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelPredictionResult {
    pub end: Vec3,
    pub velocity: Vec3,
    pub frames: i32,
    pub stop_event: i32,
    pub end_area: Option<i32>,
}

/// Staged movement prediction owner.
pub trait ReachabilityPrediction {
    fn predict(&self, request: &ClientMovementRequest) -> TravelPredictionResult;
}

/// One client move (`AasClientMove`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasClientMove {
    pub end: Vec3,
    pub velocity: Vec3,
    pub end_area: i32,
    pub frames: i32,
    pub stop_event: i32,
    pub time: f32,
}

/// atoi with saturating oversized magnitudes (`decimalInteger`).
pub fn decimal_integer(text: &str) -> i32 {
    let bytes = text.as_bytes();
    let mut cursor = 0;
    while cursor < bytes.len()
        && matches!(bytes[cursor], b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ')
    {
        cursor += 1;
    }
    let mut negative = false;
    if cursor < bytes.len() && (bytes[cursor] == b'+' || bytes[cursor] == b'-') {
        negative = bytes[cursor] == b'-';
        cursor += 1;
    }
    let start = cursor;
    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
        cursor += 1;
    }
    if cursor > start {
        let digits = &text[start..cursor];
        let magnitude: i128 = digits.parse::<i128>().unwrap_or(i128::MAX);
        let limit: i128 = if negative { 2147483648 } else { 2147483647 };
        if magnitude > limit {
            return if negative { -2147483648 } else { 2147483647 };
        }
        let value = magnitude as i32;
        return if negative { -value } else { value };
    }
    native_atoi(text)
}

fn digit(b: Option<u8>) -> bool {
    matches!(b, Some(b'0'..=b'9'))
}

fn hex_digit(b: Option<u8>) -> bool {
    matches!(b, Some(b'0'..=b'9') | Some(b'a'..=b'f') | Some(b'A'..=b'F'))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScannedFloat {
    pub value: f64,
    pub end: usize,
}

/// C-locale glibc 2.44 `%lf` consumption, then native atof
/// conversion. An incomplete exponent/infinity/payload fails.
pub fn scan_float(text: &str, start: usize) -> Option<ScannedFloat> {
    let bytes = text.as_bytes();
    let at = |index: usize| -> Option<u8> { bytes.get(index).copied() };
    let mut cursor = start;
    while matches!(at(cursor), Some(b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ')) {
        cursor += 1;
    }
    let beginning = cursor;
    if at(cursor) == Some(b'+') || at(cursor) == Some(b'-') {
        cursor += 1;
    }
    let word = text[cursor..].to_ascii_lowercase();
    if word.starts_with("inf") {
        if word.as_bytes().get(3) == Some(&b'i') {
            if !word.starts_with("infinity") {
                return None;
            }
            cursor += 8;
        } else {
            cursor += 3;
        }
    } else if word.starts_with("nan") {
        cursor += 3;
        if at(cursor) == Some(b'(') {
            cursor += 1;
            while matches!(
                at(cursor),
                Some(b'a'..=b'z') | Some(b'A'..=b'Z') | Some(b'0'..=b'9') | Some(b'_')
            ) {
                cursor += 1;
            }
            if at(cursor) != Some(b')') {
                return None;
            }
            cursor += 1;
        }
    } else {
        let hexadecimal = word.starts_with("0x");
        if hexadecimal {
            cursor += 2;
        }
        let is_digit = if hexadecimal { hex_digit } else { digit };
        let mut digits = 0;
        while is_digit(at(cursor)) {
            cursor += 1;
            digits += 1;
        }
        if at(cursor) == Some(b'.') {
            cursor += 1;
            while is_digit(at(cursor)) {
                cursor += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        let exponent = at(cursor).map(|b| b.to_ascii_lowercase());
        if exponent == Some(if hexadecimal { b'p' } else { b'e' }) {
            cursor += 1;
            if at(cursor) == Some(b'+') || at(cursor) == Some(b'-') {
                cursor += 1;
            }
            let exponent_start = cursor;
            while digit(at(cursor)) {
                cursor += 1;
            }
            if cursor == exponent_start {
                return None;
            }
        }
    }
    Some(ScannedFloat {
        value: native_atof(&text[beginning..cursor]),
        end: cursor,
    })
}

pub struct IntFloat {
    pub found: bool,
    pub value: f32,
}

pub struct IntInt {
    pub found: bool,
    pub value: i32,
}

pub struct IntVec {
    pub found: bool,
    pub value: Vec3,
}

/// BSP entity records (`AasReachabilityEntities`).
#[derive(Clone, Debug)]
pub struct AasReachabilityEntities {
    records: Vec<Vec<(String, String)>>,
}

impl AasReachabilityEntities {
    pub fn new(text: &str) -> Result<AasReachabilityEntities, String> {
        let records = parse_entities(text).map_err(|error| format!("{}", error))?;
        if records.len() >= 2048 {
            return Err("Too many BSP entities for AAS generation".to_string());
        }
        Ok(AasReachabilityEntities { records })
    }

    pub fn next_entity(&self, previous: i32) -> i32 {
        let next = previous + 1;
        if next > 0 && next <= self.records.len() as i32 {
            next
        } else {
            0
        }
    }

    /// Copies the epair text into `output` (NUL-terminated);
    /// returns true when the key exists.
    pub fn value(&self, entity: i32, key: &str, output: &mut [u8]) -> Result<bool, String> {
        if output.is_empty() {
            return Err("Empty BSP epair output".to_string());
        }
        output[0] = 0;
        let Some(value) = self.record(entity).and_then(|pairs| {
            pairs
                .iter()
                .rev()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        }) else {
            return Ok(false);
        };
        output.fill(0);
        for (i, &byte) in value.as_bytes().iter().take(output.len() - 1).enumerate() {
            output[i] = byte;
        }
        Ok(true)
    }

    fn record(&self, entity: i32) -> Option<&Vec<(String, String)>> {
        self.records.get((entity - 1) as usize)
    }

    fn text(&self, entity: i32, key: &str) -> Option<String> {
        self.record(entity)
            .and_then(|pairs| {
                pairs
                    .iter()
                    .rev()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            })
            .map(|value| {
                value
                    .split('\0')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(127)
                    .collect()
            })
    }

    pub fn int(&self, entity: i32, key: &str) -> IntInt {
        match self.text(entity, key) {
            Some(text) => IntInt {
                found: true,
                value: decimal_integer(&text),
            },
            None => IntInt {
                found: false,
                value: 0,
            },
        }
    }

    pub fn float(&self, entity: i32, key: &str) -> IntFloat {
        match self.text(entity, key) {
            Some(text) => IntFloat {
                found: true,
                value: native_atof(&text) as f32,
            },
            None => IntFloat {
                found: false,
                value: 0.0,
            },
        }
    }

    pub fn vector(&self, entity: i32, key: &str) -> IntVec {
        let text = self.text(entity, key);
        let mut value = ZERO;
        let mut cursor = 0;
        if let Some(text) = text.as_deref() {
            for axis in 0..3 {
                let Some(scanned) = scan_float(text, cursor) else {
                    break;
                };
                match axis {
                    0 => value.x = scanned.value as f32,
                    1 => value.y = scanned.value as f32,
                    _ => value.z = scanned.value as f32,
                }
                cursor = scanned.end;
            }
        }
        IntVec {
            found: text.is_some(),
            value,
        }
    }
}

/// Decodes NUL-terminated epair bytes into text.
pub fn epair_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| byte as char)
        .collect()
}

pub struct AasReachabilitySpatial<'a> {
    pub world: &'a dyn ReachabilityWorld,
    pub asset: &'a AasAsset,
    pub entities: &'a AasReachabilityEntities,
    pub settings: AasMovementSettings,
    pub profile: &'a NavigationProfile,
    pub prediction: &'a dyn ReachabilityPrediction,
    pub prediction_client: i32,
    pub print: &'a dyn Fn(u8, &str),
}

pub struct ModelBounds {
    pub bounds: Bounds,
    pub origin: Vec3,
}

pub struct JumpPadInfo {
    pub start: Vec3,
    pub bounds: Bounds,
    pub velocity: Vec3,
}

impl<'a> AasReachabilitySpatial<'a> {
    // -- host queries --------------------------------------------
    pub fn point_contents(&self, point: Vec3) -> i32 {
        let (family, contents) = self.world.point_contents_raw(point);
        convert_contents(contents, family, CollisionFamily::Q3)
    }

    pub fn trace(&self, start: Vec3, end: Vec3, bounds: Option<Bounds>, mask: i32) -> ReachTrace {
        let (family, trace) = self.world.trace_raw(start, end, bounds, mask);
        let flags = trace.surface_flags;
        ReachTrace {
            surface_flags: convert_surface_flags(flags, family, CollisionFamily::Q3),
            ..trace
        }
    }

    pub fn model_bounds(&self, model: usize, angles: Vec3) -> Result<ModelBounds, String> {
        let mut bounds = self.world.model_bounds_raw(model).ok_or_else(|| {
            format!(
                "AAS reachability index {} outside {}",
                model, "world models"
            )
        })?;
        if angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0 {
            let radius = length3(vec3(
                f64::max((bounds.min.x as f64).abs(), (bounds.max.x as f64).abs()) as f32,
                f64::max((bounds.min.y as f64).abs(), (bounds.max.y as f64).abs()) as f32,
                f64::max((bounds.min.z as f64).abs(), (bounds.max.z as f64).abs()) as f32,
            ));
            bounds = Bounds {
                min: vec3(-radius, -radius, -radius),
                max: vec3(radius, radius, radius),
            };
        }
        Ok(ModelBounds {
            bounds,
            origin: ZERO,
        })
    }

    // -- movement --------------------------------------------------
    pub fn predict_client_movement(
        &self,
        request: ClientMovementRequest,
    ) -> Result<AasClientMove, String> {
        let mut stamped = request;
        stamped.entity_num = self.prediction_client;
        let result = self.prediction.predict(&stamped);
        let end_area = result.end_area.ok_or_else(|| {
            "Error: AAS generation prediction requires an AAS end area".to_string()
        })?;
        let frames = if result.stop_event == 0 {
            result.frames
        } else {
            result.frames.max(0).saturating_sub(1)
        };
        Ok(AasClientMove {
            end: result.end,
            velocity: result.velocity,
            frames,
            time: f(frames as f64 * request.frame_time as f64) as f32,
            stop_event: result.stop_event,
            end_area,
        })
    }

    pub fn horizontal_velocity_for_jump(
        &self,
        z_velocity: f32,
        start: Vec3,
        end: Vec3,
    ) -> (bool, f32) {
        let gravity = self.settings.gravity as f64;
        let maximum = self.settings.max_velocity as f64;
        let ascent = f(z_velocity as f64 / gravity);
        let maximum_jump = f(0.5 * gravity * ascent * ascent);
        let height = f(f(start.z as f64 + maximum_jump) - end.z as f64);
        if height < 0.0 {
            return (false, self.settings.max_velocity);
        }
        let time = f((height / (0.5 * gravity)).sqrt());
        let denominator = f(time + ascent);
        if denominator == 0.0 {
            return (false, self.settings.max_velocity);
        }
        let direction = sub3(end, start);
        let speed = f((f(direction.x as f64 * direction.x as f64)
            + f(direction.y as f64 * direction.y as f64))
        .sqrt()
            / denominator);
        if speed > maximum {
            (false, self.settings.max_velocity)
        } else {
            (true, speed as f32)
        }
    }

    pub fn rocket_jump_z_velocity(&self, origin: Vec3) -> f32 {
        let vectors = angle_vectors(vec3(90.0, 0.0, 0.0));
        let forward = vectors.forward;
        let right = vectors.right;
        let start = vec3(
            f(origin.x as f64 + f(f(forward.x as f64 * 8.0) + f(right.x as f64 * 8.0))) as f32,
            f(origin.y as f64 + f(f(forward.y as f64 * 8.0) + f(right.y as f64 * 8.0))) as f32,
            f(f(origin.z as f64 + 8.0)
                + f(f(f(forward.z as f64 * 8.0) + f(right.z as f64 * 8.0)) - 8.0))
                as f32,
        );
        let trace = self.trace(start, ma(start, 500.0, forward), None, 1);
        let distance = length3(sub3(trace.end, vec3(origin.x, origin.y, origin.z + 4.0))) as f64;
        let points = f((120.0f64 - 0.5 * distance).max(0.0) * 0.5);
        let direction = normalize3(sub3(origin, trace.end));
        f(
            f(direction.z as f64 * ((1600.0 * points) / 200.0))
                + self.settings.jump_velocity as f64,
        ) as f32
    }

    // -- AAS-native queries ----------------------------------------
    pub fn trace_areas(&self, start: Vec3, end: Vec3, maximum: i32) -> Vec<AasAreaCrossing> {
        aas_trace_areas(self.asset, start, end, maximum as i64).unwrap_or_default()
    }

    pub fn trace_client_bbox(&self, start: Vec3, end: Vec3, presence: i32) -> AasTrace {
        let print = self.print;
        aas_trace_client_bbox(self.asset, start, end, presence, &mut |text: &str| {
            print(3, text)
        })
        .expect("AAS client bbox trace on a valid asset")
    }

    /// Presence-adjusted area list, in `aasBBoxAreas` order.
    pub fn link_client_bounds(&self, bounds: Bounds, presence: i32) -> Vec<i32> {
        let client = self
            .asset
            .bboxes
            .iter()
            .find(|bbox| bbox.presence == presence)
            .map(|bbox| bbox.bounds)
            .or({
                if presence == 4 {
                    self.profile.crouched_shape_bounds
                } else {
                    Some(self.profile.shape_bounds)
                }
            })
            .expect("Missing AAS presence bounds");
        let shrunk = Bounds {
            min: sub3(bounds.min, client.max),
            max: sub3(bounds.max, client.min),
        };
        aas_bbox_areas(self.asset, shrunk, 1 << 62).unwrap_or_default()
    }

    pub fn point_area(&self, point: Vec3) -> i32 {
        aas_point_area(self.asset, point).expect("AAS point area on a valid asset")
    }

    pub fn best_reachable_area(
        &self,
        origin: Vec3,
        bounds: Bounds,
        settings: &[super::aas::AasSetting],
    ) -> (i32, Vec3) {
        let mut start = origin;
        let mut area = self.point_area(start);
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
                        area = self.point_area(start);
                    }
                }
            }
        }
        if area != 0 {
            let end = vec3(start.x, start.y, start.z - 50.0);
            start = vec3(start.x, start.y, start.z + 0.25);
            let trace = self.trace_client_bbox(start, end, 4);
            if trace.start_solid {
                return (area, start);
            }
            area = self.point_area(trace.end);
            if area != 0 {
                return (area, trace.end);
            }
        }
        let head = self.link_client_bounds(
            Bounds {
                min: add3(origin, bounds.min),
                max: add3(origin, bounds.max),
            },
            4,
        );
        for &link_area in &head {
            if (aas_at(settings, link_area as usize).expect("setting").flags & 5) != 0 {
                return (link_area, origin);
            }
        }
        for &link_area in &head {
            if link_area != 0 {
                return (link_area, origin);
            }
        }
        (0, origin)
    }

    pub fn drop_to_floor(&self, origin: Vec3, bounds: Bounds) -> (bool, Vec3) {
        let trace = self.trace(
            origin,
            vec3(origin.x, origin.y, origin.z - 100.0),
            Some(bounds),
            1,
        );
        if trace.start_solid {
            (false, origin)
        } else {
            (true, trace.end)
        }
    }

    pub fn point_inside_face(&self, number: i32, point: Vec3, epsilon: f32) -> bool {
        let face = aas_at(&self.asset.faces, number as usize).expect("face");
        let normal = aas_at(&self.asset.planes, face.plane as usize)
            .expect("plane")
            .normal;
        for i in 0..face.edge_count {
            let index: i32 = *aas_at(&self.asset.edge_indexes, (face.first_edge + i) as usize)
                .expect("edge index");
            let edge = aas_at(&self.asset.edges, index.unsigned_abs() as usize).expect("edge");
            let origin = *aas_at(
                &self.asset.vertices,
                edge[if index < 0 { 1 } else { 0 }] as usize,
            )
            .expect("vertex");
            let direction = sub3(
                *aas_at(
                    &self.asset.vertices,
                    edge[if index < 0 { 0 } else { 1 }] as usize,
                )
                .expect("vertex"),
                origin,
            );
            if dot3(sub3(point, origin), cross3(direction, normal)) < -(f(epsilon as f64) as f32) {
                return false;
            }
        }
        true
    }

    pub fn get_jump_pad_info(&self, entity: i32) -> Option<JumpPadInfo> {
        let mut model_buffer = [0u8; 128];
        let mut target_buffer = [0u8; 128];
        let mut name_buffer = [0u8; 128];
        self.entities
            .value(entity, "model", &mut model_buffer)
            .ok()?;
        let model_name = epair_text(&model_buffer);
        let model_index = if model_name.is_empty() {
            0
        } else {
            native_atoi(model_name.chars().skip(1).collect::<String>().as_str()) as usize
        };
        let model = self.model_bounds(model_index, ZERO).ok()?;
        let bounds = Bounds {
            min: add3(model.origin, model.bounds.min),
            max: add3(model.origin, model.bounds.max),
        };
        let center = scale3(add3(bounds.min, bounds.max), 0.5);
        let trace = self.trace_client_bbox(vec3(center.x, center.y, center.z + 64.0), center, 4);
        let bottom = if trace.start_solid { center } else { trace.end };
        let start = vec3(bottom.x, bottom.y, bottom.z + 0.125);
        self.entities
            .value(entity, "target", &mut target_buffer)
            .ok()?;
        let target_name = epair_text(&target_buffer);
        let mut target = self.entities.next_entity(0);
        while target != 0 {
            if self
                .entities
                .value(target, "targetname", &mut name_buffer)
                .unwrap_or(false)
                && epair_text(&name_buffer) == target_name
            {
                break;
            }
            target = self.entities.next_entity(target);
        }
        if target == 0 {
            (self.print)(
                1,
                &format!("trigger_push without target entity {}\n", target_name),
            );
            return None;
        }
        let destination = self.entities.vector(target, "origin").value;
        let height = f(destination.z as f64 - center.z as f64);
        let time = f((height / (0.5 * self.settings.gravity as f64)).sqrt());
        if time == 0.0 {
            return None;
        }
        if !time.is_finite() {
            panic!("Jump-pad target produces a non-finite source flight time");
        }
        let delta = sub3(destination, center);
        let distance = length3(delta) as f64;
        let forward = f(f(distance / time) * 1.1) as f32;
        let push = scale3(normalize3(delta), forward);
        Some(JumpPadInfo {
            start,
            bounds,
            velocity: vec3(
                push.x,
                push.y,
                f(time * self.settings.gravity as f64) as f32,
            ),
        })
    }
}
