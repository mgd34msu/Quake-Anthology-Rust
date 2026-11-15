// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q1_decoder_checkpoint; in crates/quake-network/src/lib.rs
//! Q1 wire-entity decoder checkpoint.
//! Port of `src/network/q1/decoder-checkpoint.ts` (`captureWireEntity`,
//! `readNqWireEntity`, `captureQwWireEntity`, `readQwWireEntity`).
//! The checkpoint is the exact JSON-shaped wire view the decoder
//! retains across restores: origin/angles vectors, model/frame/
//! colormap, skin, alpha, scale, effects, plus the QW-only
//! `number`/`flags` pair.
//!
//! Divergences: the TS value layer (`SaveReader`, `Vec3`) becomes
//! typed Rust structs; validation mirrors the TS field rules
//! (integer coercion is explicit, non-finite values are rejected
//! instead of being carried as NaN through the checkpoint).

use crate::q1_wire::{EntityState, WireVector};
use crate::qw_delta::QwEntityState;

/// Wire view shared by the NQ and QW checkpoint shapes.
#[derive(Clone, Debug, PartialEq)]
pub struct WireEntityCheckpoint {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub alpha: i32,
    pub scale: i32,
    pub effects: i32,
}

/// QW checkpoint adds the entity number and flags.
#[derive(Clone, Debug, PartialEq)]
pub struct QwWireEntityCheckpoint {
    pub base: WireEntityCheckpoint,
    pub number: i32,
    pub flags: u32,
}

/// `captureWireEntity` for the NQ `EntityState`.
pub fn capture_wire_entity(state: &EntityState) -> WireEntityCheckpoint {
    WireEntityCheckpoint {
        origin: vec3_of(&state.origin),
        angles: vec3_of(&state.angles),
        modelindex: state.modelindex,
        frame: state.frame,
        colormap: state.colormap,
        skin: state.skin,
        alpha: state.alpha,
        scale: scale_to_checkpoint(state.scale),
        effects: state.effects,
    }
}

/// `captureWireEntity` for a QW entity (skin via `skinnum`).
pub fn capture_qw_wire_entity(state: &QwEntityState) -> QwWireEntityCheckpoint {
    QwWireEntityCheckpoint {
        base: WireEntityCheckpoint {
            origin: f32_vec3(state.origin),
            angles: f32_vec3(state.angles),
            modelindex: state.modelindex,
            frame: state.frame,
            colormap: i32::from(state.colormap),
            skin: i32::from(state.skinnum),
            alpha: i32::from(state.alpha),
            scale: i32::from(state.scale),
            effects: i32::from(state.effects),
        },
        number: state.number,
        flags: state.flags,
    }
}

/// Exact TS `captureQwWireEntity` spread shape: number/flags ride
/// alongside the shared fields, not nested under `base`.
pub fn capture_qw_wire_entity_flat(state: &QwEntityState) -> serde_like_checkpoint {
    let checkpoint = capture_qw_wire_entity(state);
    serde_like_checkpoint {
        origin: checkpoint.base.origin,
        angles: checkpoint.base.angles,
        modelindex: checkpoint.base.modelindex,
        frame: checkpoint.base.frame,
        colormap: checkpoint.base.colormap,
        skin: checkpoint.base.skin,
        alpha: checkpoint.base.alpha,
        scale: checkpoint.base.scale,
        effects: checkpoint.base.effects,
        number: checkpoint.number,
        flags: checkpoint.flags,
    }
}

/// Flat serialized form mirroring the TS `captureQwWireEntity` object.
#[derive(Clone, Debug, PartialEq)]
pub struct serde_like_checkpoint {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub alpha: i32,
    pub scale: i32,
    pub effects: i32,
    pub number: i32,
    pub flags: u32,
}

/// `readNqWireEntity`: restore the NQ wire state from a checkpoint.
pub fn read_nq_wire_entity(
    checkpoint: &WireEntityCheckpoint,
) -> Result<EntityState, String> {
    require_finite_vector(&checkpoint.origin, "origin")?;
    require_finite_vector(&checkpoint.angles, "angles")?;
    let mut state = EntityState::default();
    state.origin = wire_vector(checkpoint.origin);
    state.angles = wire_vector(checkpoint.angles);
    state.modelindex = checkpoint.modelindex;
    state.frame = checkpoint.frame;
    state.colormap = checkpoint.colormap;
    state.skin = checkpoint.skin;
    state.alpha = checkpoint.alpha;
    state.scale = checkpoint.scale as f64;
    state.effects = checkpoint.effects;
    Ok(state)
}

/// `readQwWireEntity`: restore the QW wire state from a checkpoint.
pub fn read_qw_wire_entity(
    checkpoint: &QwWireEntityCheckpoint,
) -> Result<QwEntityState, String> {
    require_finite_vector(&checkpoint.base.origin, "origin")?;
    require_finite_vector(&checkpoint.base.angles, "angles")?;
    let mut state = QwEntityState::default();
    state.origin = [checkpoint.base.origin[0] as f32, checkpoint.base.origin[1] as f32, checkpoint.base.origin[2] as f32];
    state.angles = [checkpoint.base.angles[0] as f32, checkpoint.base.angles[1] as f32, checkpoint.base.angles[2] as f32];
    state.modelindex = checkpoint.base.modelindex;
    state.frame = checkpoint.base.frame;
    state.colormap = u8::try_from(checkpoint.base.colormap).map_err(|_| "QW colormap outside u8 range".to_string())?;
    state.skinnum = u8::try_from(checkpoint.base.skin).map_err(|_| "QW skinnum outside u8 range".to_string())?;
    state.effects = u8::try_from(checkpoint.base.effects).map_err(|_| "QW effects outside u8 range".to_string())?;
    state.alpha = u8::try_from(checkpoint.base.alpha).map_err(|_| "QW alpha outside u8 range".to_string())?;
    state.scale = u8::try_from(checkpoint.base.scale).map_err(|_| "QW scale outside u8 range".to_string())?;
    state.number = checkpoint.number;
    state.flags = checkpoint.flags;
    Ok(state)
}

/// Round-trip one NQ state through the checkpoint.
pub fn nq_checkpoint_round_trip(state: &EntityState) -> Result<EntityState, String> {
    read_nq_wire_entity(&capture_wire_entity(state))
}

fn vec3_of(vector: &WireVector) -> [f64; 3] {
    [vector.get(0), vector.get(1), vector.get(2)]
}

fn f32_vec3(values: [f32; 3]) -> [f64; 3] {
    [f64::from(values[0]), f64::from(values[1]), f64::from(values[2])]
}

fn scale_to_checkpoint(scale: f64) -> i32 {
    if !scale.is_finite() {
        return 0;
    }
    let clamped = scale.clamp(i32::MIN as f64, i32::MAX as f64);
    clamped as i32
}

fn wire_vector(values: [f64; 3]) -> WireVector {
    WireVector([values[0] as f32, values[1] as f32, values[2] as f32])
}

fn require_finite_vector(values: &[f64; 3], field: &str) -> Result<(), String> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err(format!("Q1 checkpoint {field} must be finite"));
    }
    Ok(())
}

#[cfg(test)]
mod q1_decoder_checkpoint_tests {
    use super::*;

    fn sample_nq() -> EntityState {
        let mut state = EntityState::default();
        state.origin = WireVector([1.5, -2.25, 3.0]);
        state.angles = WireVector([10.0, 20.0, 30.0]);
        state.modelindex = 7;
        state.frame = 12;
        state.colormap = 3;
        state.skin = 1;
        state.alpha = 200;
        state.scale = 100.0;
        state.effects = 5;
        state
    }

    #[test]
    fn nq_capture_uses_wire_fields() {
        let checkpoint = capture_wire_entity(&sample_nq());
        assert_eq!(checkpoint.origin, [1.5, -2.25, 3.0]);
        assert_eq!(checkpoint.angles, [10.0, 20.0, 30.0]);
        assert_eq!(checkpoint.modelindex, 7);
        assert_eq!(checkpoint.frame, 12);
        assert_eq!(checkpoint.colormap, 3);
        assert_eq!(checkpoint.skin, 1);
        assert_eq!(checkpoint.alpha, 200);
        assert_eq!(checkpoint.scale, 100);
        assert_eq!(checkpoint.effects, 5);
    }

    #[test]
    fn nq_round_trip_preserves_state() {
        let state = sample_nq();
        let restored = nq_checkpoint_round_trip(&state).expect("round trip");
        assert_eq!(restored, state);
    }

    #[test]
    fn qw_capture_carries_number_and_flags() {
        let mut state = QwEntityState::default();
        state.number = 42;
        state.flags = 0x1234;
        state.origin = [1.0, 2.0, 3.0];
        state.skinnum = 9;
        let flat = capture_qw_wire_entity_flat(&state);
        assert_eq!(flat.number, 42);
        assert_eq!(flat.flags, 0x1234);
        assert_eq!(flat.skin, 9);
        assert_eq!(flat.origin, [1.0, 2.0, 3.0]);
        let checkpoint = capture_qw_wire_entity(&state);
        assert_eq!(checkpoint.number, 42);
        let restored = read_qw_wire_entity(&checkpoint).expect("qw restore");
        assert_eq!(restored.number, 42);
        assert_eq!(restored.flags, 0x1234);
        assert_eq!(restored.skinnum, 9);
    }

    #[test]
    fn checkpoint_rejects_non_finite_vectors() {
        let mut checkpoint = capture_wire_entity(&sample_nq());
        checkpoint.origin[1] = f64::NAN;
        assert!(read_nq_wire_entity(&checkpoint).is_err());
        let mut qw = capture_qw_wire_entity(&QwEntityState::default());
        qw.base.angles[0] = f64::INFINITY;
        assert!(read_qw_wire_entity(&qw).is_err());
    }

    #[test]
    fn checkpoint_rejects_qw_byte_overflow() {
        let mut checkpoint = capture_qw_wire_entity(&QwEntityState::default());
        checkpoint.base.colormap = 300;
        assert!(read_qw_wire_entity(&checkpoint).is_err());
    }
}
