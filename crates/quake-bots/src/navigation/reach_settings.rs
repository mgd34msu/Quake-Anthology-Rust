// SPDX-License-Identifier: GPL-2.0-or-later
//! Source AAS movement settings defaulting (`AAS_InitSettings`
//! reads LibVarValue once, in source order).

use quake_contracts::math::{vec3, Vec3};

/// `AAS_InitSettings` defaults read through LibVar values.
/// Port of `AasMovementSettings` / `initAasMovementSettings` in
/// `aas-reachability-types.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasMovementSettings {
    pub gravity_direction: Vec3,
    pub friction: f32,
    pub stop_speed: f32,
    pub gravity: f32,
    pub water_friction: f32,
    pub water_gravity: f32,
    pub max_velocity: f32,
    pub max_walk_velocity: f32,
    pub max_crouch_velocity: f32,
    pub max_swim_velocity: f32,
    pub walk_accelerate: f32,
    pub air_accelerate: f32,
    pub swim_accelerate: f32,
    pub max_step: f32,
    pub max_steepness: f32,
    pub max_water_jump: f32,
    pub max_barrier: f32,
    pub jump_velocity: f32,
    pub fall_delta5: f32,
    pub fall_delta10: f32,
    pub water_jump_time: f32,
    pub teleport_time: f32,
    pub barrier_jump_time: f32,
    pub start_crouch_time: f32,
    pub start_grapple_time: f32,
    pub start_walk_off_ledge_time: f32,
    pub start_jump_time: f32,
    pub rocket_jump_time: f32,
    pub bfg_jump_time: f32,
    pub jump_pad_time: f32,
    pub air_controlled_jump_pad_time: f32,
    pub func_bob_time: f32,
    pub start_elevator_time: f32,
    pub fall_damage5_time: f32,
    pub fall_damage10_time: f32,
    pub max_fall_height: f32,
    pub max_jump_fall_height: f32,
}

impl Default for AasMovementSettings {
    fn default() -> Self {
        AasMovementSettings {
            gravity_direction: vec3(0.0, 0.0, 0.0),
            friction: 0.0,
            stop_speed: 0.0,
            gravity: 0.0,
            water_friction: 0.0,
            water_gravity: 0.0,
            max_velocity: 0.0,
            max_walk_velocity: 0.0,
            max_crouch_velocity: 0.0,
            max_swim_velocity: 0.0,
            walk_accelerate: 0.0,
            air_accelerate: 0.0,
            swim_accelerate: 0.0,
            max_step: 0.0,
            max_steepness: 0.0,
            max_water_jump: 0.0,
            max_barrier: 0.0,
            jump_velocity: 0.0,
            fall_delta5: 0.0,
            fall_delta10: 0.0,
            water_jump_time: 0.0,
            teleport_time: 0.0,
            barrier_jump_time: 0.0,
            start_crouch_time: 0.0,
            start_grapple_time: 0.0,
            start_walk_off_ledge_time: 0.0,
            start_jump_time: 0.0,
            rocket_jump_time: 0.0,
            bfg_jump_time: 0.0,
            jump_pad_time: 0.0,
            air_controlled_jump_pad_time: 0.0,
            func_bob_time: 0.0,
            start_elevator_time: 0.0,
            fall_damage5_time: 0.0,
            fall_damage10_time: 0.0,
            max_fall_height: 0.0,
            max_jump_fall_height: 0.0,
        }
    }
}

/// Reads every source cvar in source order, `Math.fround` each.
pub fn init_aas_movement_settings(value: &mut dyn FnMut(&str, &str) -> f64) -> AasMovementSettings {
    let mut read = |name: &str, initial: &str| (value(name, initial) as f32);
    let mut s = AasMovementSettings::default();
    s.gravity_direction = vec3(0.0, 0.0, -1.0);
    s.friction = read("phys_friction", "6");
    s.stop_speed = read("phys_stopspeed", "100");
    s.gravity = read("phys_gravity", "800");
    s.water_friction = read("phys_waterfriction", "1");
    s.water_gravity = read("phys_watergravity", "400");
    s.max_velocity = read("phys_maxvelocity", "320");
    s.max_walk_velocity = read("phys_maxwalkvelocity", "320");
    s.max_crouch_velocity = read("phys_maxcrouchvelocity", "100");
    s.max_swim_velocity = read("phys_maxswimvelocity", "150");
    s.walk_accelerate = read("phys_walkaccelerate", "10");
    s.air_accelerate = read("phys_airaccelerate", "1");
    s.swim_accelerate = read("phys_swimaccelerate", "4");
    s.max_step = read("phys_maxstep", "19");
    s.max_steepness = read("phys_maxsteepness", "0.7");
    s.max_water_jump = read("phys_maxwaterjump", "18");
    s.max_barrier = read("phys_maxbarrier", "33");
    s.jump_velocity = read("phys_jumpvel", "270");
    s.fall_delta5 = read("phys_falldelta5", "40");
    s.fall_delta10 = read("phys_falldelta10", "60");
    s.water_jump_time = read("rs_waterjump", "400");
    s.teleport_time = read("rs_teleport", "50");
    s.barrier_jump_time = read("rs_barrierjump", "100");
    s.start_crouch_time = read("rs_startcrouch", "300");
    s.start_grapple_time = read("rs_startgrapple", "500");
    s.start_walk_off_ledge_time = read("rs_startwalkoffledge", "70");
    s.start_jump_time = read("rs_startjump", "300");
    s.rocket_jump_time = read("rs_rocketjump", "500");
    s.bfg_jump_time = read("rs_bfgjump", "500");
    s.jump_pad_time = read("rs_jumppad", "250");
    s.air_controlled_jump_pad_time = read("rs_aircontrolledjumppad", "300");
    s.func_bob_time = read("rs_funcbob", "300");
    s.start_elevator_time = read("rs_startelevator", "50");
    s.fall_damage5_time = read("rs_falldamage5", "300");
    s.fall_damage10_time = read("rs_falldamage10", "500");
    s.max_fall_height = read("rs_maxfallheight", "0");
    s.max_jump_fall_height = read("rs_maxjumpfallheight", "450");
    s
}

/// Source initial values for controlled fixtures.
pub fn default_aas_movement_settings() -> AasMovementSettings {
    init_aas_movement_settings(&mut |_name, initial| {
        initial.parse().expect("source default is numeric")
    })
}

/// `AasLibVarValue` (`aas-reachability-types.ts`): the cvar
/// lookup `initAasMovementSettings` reads once, in source order.
pub type AasLibVarValue<'a> = dyn FnMut(&str, &str) -> f64 + 'a;

/// `AasClientMove` (`aas-reachability-types.ts`): one client
/// movement prediction result with its stop event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasClientMove {
    pub end: Vec3,
    pub velocity: Vec3,
    pub end_area: i32,
    pub frames: i32,
    pub stop_event: i32,
    pub time: f64,
}

/// `AasReachabilityWorld` (`aas-reachability-types.ts`): an
/// `AasWorld` with mutable area settings and point queries.
pub trait AasReachabilityWorld {
    fn point_area(&self, point: Vec3) -> i32;
    fn setting(&self, area: i32) -> Option<super::aas::AasAreaSettings>;
}

/// `AasStopEvent` bit flags.
#[allow(non_upper_case_globals)]
pub mod aas_stop_event {
    pub const NONE: i32 = 0;
    pub const HIT_GROUND: i32 = 1;
    pub const LEAVE_GROUND: i32 = 2;
    pub const ENTER_WATER: i32 = 4;
    pub const ENTER_SLIME: i32 = 8;
    pub const ENTER_LAVA: i32 = 16;
    pub const HIT_GROUND_DAMAGE: i32 = 32;
    pub const GAP: i32 = 64;
    pub const TOUCH_JUMP_PAD: i32 = 128;
    pub const TOUCH_TELEPORTER: i32 = 256;
    pub const ENTER_AREA: i32 = 512;
    pub const HIT_GROUND_AREA: i32 = 1024;
    pub const HIT_BOUNDING_BOX: i32 = 2048;
    pub const TOUCH_CLUSTER_PORTAL: i32 = 4096;
}

#[cfg(test)]
mod tests;

/// One linked reachability record: binary32 source link fields
/// with ordinary lifetime. Port of `AasLinkedReachability`.
#[derive(Clone, Debug)]
pub struct AasLinkedReachability {
    bytes: [u8; 48],
    /// Diagnostic next pointer (diagnosticBytes trick kept shape).
    pub next: Option<Box<AasLinkedReachability>>,
}

impl Default for AasLinkedReachability {
    fn default() -> Self {
        Self::new()
    }
}

impl AasLinkedReachability {
    pub fn new() -> Self {
        AasLinkedReachability {
            bytes: [0; 48],
            next: None,
        }
    }

    fn i32(&self, offset: usize) -> i32 {
        i32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ])
    }

    fn set_i32(&mut self, offset: usize, value: i32) {
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn f32(&self, offset: usize) -> f32 {
        f32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ])
    }

    fn set_f32(&mut self, offset: usize, value: f32) {
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn vec(&self, offset: usize) -> Vec3 {
        Vec3 {
            x: self.f32(offset),
            y: self.f32(offset + 4),
            z: self.f32(offset + 8),
        }
    }

    fn set_vec(&mut self, offset: usize, value: Vec3) {
        self.set_f32(offset, value.x);
        self.set_f32(offset + 4, value.y);
        self.set_f32(offset + 8, value.z);
    }

    pub fn area(&self) -> i32 {
        self.i32(0)
    }
    pub fn set_area(&mut self, value: i32) {
        self.set_i32(0, value);
    }
    pub fn face(&self) -> i32 {
        self.i32(4)
    }
    pub fn set_face(&mut self, value: i32) {
        self.set_i32(4, value);
    }
    pub fn edge(&self) -> i32 {
        self.i32(8)
    }
    pub fn set_edge(&mut self, value: i32) {
        self.set_i32(8, value);
    }
    pub fn start(&self) -> Vec3 {
        self.vec(12)
    }
    pub fn set_start(&mut self, value: Vec3) {
        self.set_vec(12, value);
    }
    pub fn end(&self) -> Vec3 {
        self.vec(24)
    }
    pub fn set_end(&mut self, value: Vec3) {
        self.set_vec(24, value);
    }
    pub fn travel_type(&self) -> i32 {
        self.i32(36)
    }
    pub fn set_travel_type(&mut self, value: i32) {
        self.set_i32(36, value);
    }
    pub fn travel_time(&self) -> u16 {
        u16::from_le_bytes([self.bytes[40], self.bytes[41]])
    }
    /// Truncates; range-checked against the source integer
    /// conversion, `RangeError` verbatim.
    pub fn set_travel_time(&mut self, value: f64) -> Result<(), String> {
        let integer = value.trunc();
        if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
            return Err(
                "AAS reachability travel time exceeds source integer conversion range".to_string(),
            );
        }
        self.bytes[40..42].copy_from_slice(&(integer as i64 as u16).to_le_bytes());
        Ok(())
    }

    pub fn clear(&mut self) {
        self.bytes = [0; 48];
        self.next = None;
    }

    pub fn bytes(&self) -> &[u8; 48] {
        &self.bytes
    }
}
