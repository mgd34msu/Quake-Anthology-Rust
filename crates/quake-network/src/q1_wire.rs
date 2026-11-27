// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 wire defaults.
//! Pure core of `src/network/q1/wire-types.ts`: axis table,
//! message/datagram limits, the binary32-rounded vector and its
//! `Vec3`/`vec3()` alias and factory, `Sys_Error`, and
//! the `EntityStateT` default struct.

use crate::q1_constants::{ENTALPHA_DEFAULT, ENTSCALE_DEFAULT};

/// Axis order.
pub const AXES: [usize; 3] = [0, 1, 2];
/// Limits.
pub const MAX_MODELS: usize = 8192;
pub const MAX_MSGLEN: usize = 1450;
pub const MAX_DATAGRAM: usize = 1450;

/// Q1 wire vector: component writes round to binary32.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WireVector(pub [f32; 3]);

impl WireVector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, index: usize, value: f64) {
        self.0[index] = value as f32;
    }

    pub fn get(&self, index: usize) -> f64 {
        self.0[index] as f64
    }
}

/// `Vec3` (`wire-types.ts`): the `WireVector` alias.
pub type Vec3 = WireVector;

/// `vec3()` (`wire-types.ts`): a zeroed wire vector.
pub fn vec3() -> Vec3 {
    WireVector::new()
}

/// `Sys_Error` (`wire-types.ts`): always throws, never returns.
pub fn sys_error(message: &str) -> ! {
    panic!("{message}")
}

/// Q1 entity wire state (`EntityStateT`).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityState {
    pub origin: WireVector,
    pub angles: WireVector,
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub alpha: i32,
    pub scale: f64,
    pub effects: i32,
}

impl Default for EntityState {
    fn default() -> Self {
        Self {
            origin: WireVector::new(),
            angles: WireVector::new(),
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            alpha: ENTALPHA_DEFAULT,
            scale: ENTSCALE_DEFAULT,
            effects: 0,
        }
    }
}

/// `Q1ExtendedEntityState` in `src/network/q1/netquake.ts` (the
/// presentation-side entity: wire fields plus a presentation-only
/// lerp finish and step flag).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ExtendedEntityState {
    pub number: i32,
    pub origin: WireVector,
    pub angles: WireVector,
    pub model_index: i32,
    pub frame: i32,
    pub color_map: i32,
    pub skin: i32,
    pub effects: i32,
    pub alpha: i32,
    pub scale: f64,
    pub lerp_finish_seconds: f64,
    pub step: bool,
}

/// `entityState` in `src/network/q1/netquake.ts`.
pub fn entity_state(number: i32, state: &EntityState) -> Q1ExtendedEntityState {
    Q1ExtendedEntityState {
        number,
        origin: state.origin,
        angles: state.angles,
        model_index: state.modelindex,
        frame: state.frame,
        color_map: state.colormap,
        skin: state.skin,
        effects: state.effects,
        alpha: state.alpha,
        scale: state.scale,
        lerp_finish_seconds: 0.0,
        step: false,
    }
}

/// `wireEntity` in `src/network/q1/netquake.ts`.
pub fn wire_entity(state: &Q1ExtendedEntityState) -> EntityState {
    EntityState {
        origin: state.origin,
        angles: state.angles,
        modelindex: state.model_index,
        frame: state.frame,
        colormap: state.color_map,
        skin: state.skin,
        alpha: state.alpha,
        scale: state.scale,
        effects: state.effects,
    }
}

impl EntityState {
    /// `clear()`.
    pub fn cleared(&mut self) {
        *self = EntityState::default();
    }

    /// `copyFrom`.
    pub fn copy_from(&mut self, src: &EntityState) {
        self.origin = src.origin;
        self.angles = src.angles;
        self.modelindex = src.modelindex;
        self.frame = src.frame;
        self.colormap = src.colormap;
        self.skin = src.skin;
        self.alpha = src.alpha;
        self.scale = src.scale;
        self.effects = src.effects;
    }
}
