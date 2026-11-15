// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 wire defaults.
//! Pure core of `src/network/q1/wire-types.ts`: axis table,
//! message/datagram limits, the binary32-rounded vector, and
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

#[cfg(test)]
mod q1_wire_tests {
    use super::*;

    #[test]
    fn vectors() {
        let mut vector = WireVector::new();
        vector.set(0, 1.1);
        assert_eq!(vector.get(0), 1.1f32 as f64);
        assert_ne!(vector.get(0), 1.1);
        assert_eq!(AXES, [0, 1, 2]);
    }

    #[test]
    fn entity_defaults() {
        let mut entity = EntityState::default();
        assert_eq!(entity.alpha, ENTALPHA_DEFAULT);
        assert_eq!(entity.scale, ENTSCALE_DEFAULT);
        entity.modelindex = 5;
        entity.cleared();
        assert_eq!(entity.modelindex, 0);
        let source = EntityState::default();
        entity.copy_from(&source);
        assert_eq!(entity, source);
    }

    #[test]
    fn extended_entity_roundtrip() {
        let mut state = EntityState::default();
        state.modelindex = 7;
        state.frame = 3;
        let extended = entity_state(12, &state);
        assert_eq!(extended.number, 12);
        assert_eq!(extended.model_index, 7);
        assert_eq!(extended.lerp_finish_seconds, 0.0);
        assert!(!extended.step);
        let wired = wire_entity(&extended);
        assert_eq!(wired, state);
    }
}
