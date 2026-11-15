// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM trace record writing.
//! Port of `src/compat/qvm/trace-record.ts` (`writeQvmTrace`,
//! `QVM_TRACE_BYTES`): `trace_t` and `cplane_t` from id Software's
//! `code/game/q_shared.h`. Copyright (C) 1999-2005 Id Software,
//! Inc. GPL-2.0-or-later.

use quake_contracts::math::Vec3;

/// Physical bytes of one QVM `trace_t` record.
pub const QVM_TRACE_BYTES: usize = 56;

/// Source trace plane (`cplane_t` view retained after the plane
/// becomes invalid).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceTracePlane {
    pub normal: Vec3,
    pub distance: f32,
    pub plane_type: u8,
    pub signbits: u8,
}

/// Source trace result plus the hit entity number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmTraceRecord {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f32,
    pub end: Vec3,
    pub plane: SourceTracePlane,
    pub surface_flags: i32,
    pub contents: i32,
    pub entity_num: i32,
}

/// Write a resolved allocation. The source trace work starts with
/// zeroed padding.
pub fn write_qvm_trace(destination: &mut [u8], value: &QvmTraceRecord) -> Result<(), String> {
    if destination.len() < QVM_TRACE_BYTES {
        return Err(format!(
            "QVM trace_t: record requires {QVM_TRACE_BYTES} bytes, received {}",
            destination.len()
        ));
    }
    fn put_i32(destination: &mut [u8], offset: usize, value: i32) {
        destination[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn put_f32(destination: &mut [u8], offset: usize, value: f32) {
        destination[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    put_i32(destination, 0, value.all_solid as i32);
    put_i32(destination, 4, value.start_solid as i32);
    put_f32(destination, 8, value.fraction);
    put_f32(destination, 12, value.end.x);
    put_f32(destination, 16, value.end.y);
    put_f32(destination, 20, value.end.z);
    put_f32(destination, 24, value.plane.normal.x);
    put_f32(destination, 28, value.plane.normal.y);
    put_f32(destination, 32, value.plane.normal.z);
    put_f32(destination, 36, value.plane.distance);
    destination[40] = value.plane.plane_type;
    destination[41] = value.plane.signbits;
    destination[42] = 0;
    destination[43] = 0;
    put_i32(destination, 44, value.surface_flags);
    put_i32(destination, 48, value.contents);
    put_i32(destination, 52, value.entity_num);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> QvmTraceRecord {
        QvmTraceRecord {
            all_solid: false,
            start_solid: true,
            fraction: 0.5,
            end: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            plane: SourceTracePlane {
                normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                distance: 64.0,
                plane_type: 0,
                signbits: 5,
            },
            surface_flags: 7,
            contents: -1,
            entity_num: 12,
        }
    }

    #[test]
    fn writes_full_record() {
        let mut out = [0xffu8; QVM_TRACE_BYTES];
        write_qvm_trace(&mut out, &record()).unwrap();
        let read_i32 = |offset: usize| i32::from_le_bytes(out[offset..offset + 4].try_into().unwrap());
        let read_f32 = |offset: usize| f32::from_le_bytes(out[offset..offset + 4].try_into().unwrap());
        assert_eq!(read_i32(0), 0);
        assert_eq!(read_i32(4), 1);
        assert_eq!(read_f32(8), 0.5);
        assert_eq!(read_f32(12), 1.0);
        assert_eq!(read_f32(16), 2.0);
        assert_eq!(read_f32(20), 3.0);
        assert_eq!(read_f32(36), 64.0);
        assert_eq!(out[41], 5);
        assert_eq!(read_i32(44), 7);
        assert_eq!(read_i32(48), -1);
        assert_eq!(read_i32(52), 12);
    }

    #[test]
    fn rejects_short_buffer() {
        let mut out = [0u8; 40];
        assert!(write_qvm_trace(&mut out, &record()).is_err());
    }
}
