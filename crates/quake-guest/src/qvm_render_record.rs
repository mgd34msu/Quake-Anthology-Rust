// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM render record layouts.
//! Port of `src/compat/qvm/render-record.ts` (`readQvmRefEntity`,
//! `readQvmRefdef`, `readQvmPolyVertices`, `writeQvmOrientation`):
//! layouts from `code/cgame/tr_types.h` and `game/q_shared.h`.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::math::{Axis, Vec3, Vec4};

/// Physical bytes of one QVM `refEntity_t`.
pub const QVM_REF_ENTITY_BYTES: usize = 140;
/// Physical bytes of one QVM `refdef_t`.
pub const QVM_REFDEF_BYTES: usize = 368;
/// Physical bytes of one QVM `polyVert_t`.
pub const QVM_POLY_VERTEX_BYTES: usize = 24;
/// Physical bytes of one QVM `orientation_t`.
pub const QVM_ORIENTATION_BYTES: usize = 48;

/// One refEntity record (handles unresolved).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmRefEntity {
    pub kind: String,
    pub render_flags: i32,
    pub model: i32,
    pub lighting_origin: Vec3,
    pub shadow_plane: f32,
    pub axis: Axis,
    pub non_normalized_axes: bool,
    pub origin: Vec3,
    pub frame: i32,
    pub old_origin: Vec3,
    pub old_frame: i32,
    pub back_lerp: f32,
    pub skin_num: i32,
    pub custom_skin: i32,
    pub custom_shader: i32,
    pub shader_rgba: Vec4,
    pub shader_tex_coord: (f32, f32),
    pub shader_time: f32,
    pub radius: f32,
    pub rotation: f32,
}

/// One refdef record.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmRefdef {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub fov_x: f32,
    pub fov_y: f32,
    pub view_origin: Vec3,
    pub view_axis: Axis,
    pub time: i32,
    pub render_flags: i32,
    pub area_mask: [u8; 32],
    pub text: [String; 8],
}

/// One poly vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmPolyVertex {
    pub position: Vec3,
    pub tex_coord: (f32, f32),
    pub color: Vec4,
}

fn require_bytes(view: &[u8], bytes: usize, source: &str) -> Result<(), String> {
    if view.len() < bytes {
        return Err(format!(
            "{source}: record requires {bytes} bytes, received {}",
            view.len()
        ));
    }
    Ok(())
}

fn read_i32(view: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(view[offset..offset + 4].try_into().unwrap())
}

fn read_f32(view: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(view[offset..offset + 4].try_into().unwrap())
}

fn read_vector(view: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: read_f32(view, offset),
        y: read_f32(view, offset + 4),
        z: read_f32(view, offset + 8),
    }
}

fn read_axis(view: &[u8], offset: usize) -> Axis {
    Axis {
        forward: read_vector(view, offset),
        left: read_vector(view, offset + 12),
        up: read_vector(view, offset + 24),
    }
}

fn read_color(view: &[u8], offset: usize) -> Vec4 {
    Vec4 {
        x: view[offset] as f32,
        y: view[offset + 1] as f32,
        z: view[offset + 2] as f32,
        w: view[offset + 3] as f32,
    }
}

/// Copies the source record without resolving its model, shader
/// or skin handles.
pub fn read_qvm_ref_entity(view: &[u8]) -> Result<QvmRefEntity, String> {
    require_bytes(view, QVM_REF_ENTITY_BYTES, "QVM refEntity_t")?;
    let type_code = read_i32(view, 0);
    let kind = match type_code {
        0 => "model",
        1 => "poly",
        2 => "sprite",
        3 => "beam",
        4 => "rail-core",
        5 => "rail-rings",
        6 => "lightning",
        7 => "portal-surface",
        _ => return Err(format!("QVM refEntity_t: unsupported entity type {type_code}")),
    };
    Ok(QvmRefEntity {
        kind: kind.to_string(),
        render_flags: read_i32(view, 4),
        model: read_i32(view, 8),
        lighting_origin: read_vector(view, 12),
        shadow_plane: read_f32(view, 24),
        axis: read_axis(view, 28),
        non_normalized_axes: read_i32(view, 64) != 0,
        origin: read_vector(view, 68),
        frame: read_i32(view, 80),
        old_origin: read_vector(view, 84),
        old_frame: read_i32(view, 96),
        back_lerp: read_f32(view, 100),
        skin_num: read_i32(view, 104),
        custom_skin: read_i32(view, 108),
        custom_shader: read_i32(view, 112),
        shader_rgba: read_color(view, 116),
        shader_tex_coord: (read_f32(view, 120), read_f32(view, 124)),
        shader_time: read_f32(view, 128),
        radius: read_f32(view, 132),
        rotation: read_f32(view, 136),
    })
}

fn read_text_row(view: &[u8], offset: usize) -> String {
    view[offset..offset + 32]
        .iter()
        .map(|byte| *byte as char)
        .collect()
}

/// Owns the mask and complete byte-character rows, including
/// bytes after NUL.
pub fn read_qvm_refdef(view: &[u8]) -> Result<QvmRefdef, String> {
    require_bytes(view, QVM_REFDEF_BYTES, "QVM refdef_t")?;
    let mut area_mask = [0u8; 32];
    area_mask.copy_from_slice(&view[80..112]);
    Ok(QvmRefdef {
        x: read_i32(view, 0),
        y: read_i32(view, 4),
        width: read_i32(view, 8),
        height: read_i32(view, 12),
        fov_x: read_f32(view, 16),
        fov_y: read_f32(view, 20),
        view_origin: read_vector(view, 24),
        view_axis: read_axis(view, 36),
        time: read_i32(view, 72),
        render_flags: read_i32(view, 76),
        area_mask,
        text: [
            read_text_row(view, 112),
            read_text_row(view, 144),
            read_text_row(view, 176),
            read_text_row(view, 208),
            read_text_row(view, 240),
            read_text_row(view, 272),
            read_text_row(view, 304),
            read_text_row(view, 336),
        ],
    })
}

/// The caller owns polygon admission and grouping.
pub fn read_qvm_poly_vertices(view: &[u8], count: usize) -> Result<Vec<QvmPolyVertex>, String> {
    if count > view.len() / QVM_POLY_VERTEX_BYTES {
        return Err(format!(
            "QVM polyVert_t: invalid vertex count {count} for {} bytes",
            view.len()
        ));
    }
    Ok((0..count)
        .map(|index| {
            let offset = index * QVM_POLY_VERTEX_BYTES;
            QvmPolyVertex {
                position: read_vector(view, offset),
                tex_coord: (read_f32(view, offset + 12), read_f32(view, offset + 16)),
                color: read_color(view, offset + 20),
            }
        })
        .collect())
}

fn write_vector(view: &mut [u8], offset: usize, value: Vec3) {
    view[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
    view[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
    view[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
}

/// Writes the actual lerpTag result into `orientation_t`,
/// checking extent before mutation.
pub fn write_qvm_orientation(view: &mut [u8], origin: Vec3, axes: Axis) -> Result<(), String> {
    require_bytes(view, QVM_ORIENTATION_BYTES, "QVM orientation_t")?;
    write_vector(view, 0, origin);
    write_vector(view, 12, axes.forward);
    write_vector(view, 24, axes.left);
    write_vector(view, 36, axes.up);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ref_entity_kinds() {
        let mut raw = vec![0u8; QVM_REF_ENTITY_BYTES];
        raw[0..4].copy_from_slice(&3i32.to_le_bytes());
        let record = read_qvm_ref_entity(&raw).unwrap();
        assert_eq!(record.kind, "beam");
        raw[0..4].copy_from_slice(&8i32.to_le_bytes());
        assert!(read_qvm_ref_entity(&raw).is_err());
    }

    #[test]
    fn reads_poly_vertices() {
        let mut raw = vec![0u8; QVM_POLY_VERTEX_BYTES * 2];
        raw[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        let vertices = read_qvm_poly_vertices(&raw, 2).unwrap();
        assert_eq!(vertices[0].position.x, 1.0);
        assert!(read_qvm_poly_vertices(&raw, 3).is_err());
    }

    #[test]
    fn writes_orientation() {
        let mut out = [0u8; QVM_ORIENTATION_BYTES];
        write_qvm_orientation(
            &mut out,
            Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            Axis {
                forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
                up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            },
        )
        .unwrap();
        assert_eq!(f32::from_le_bytes(out[0..4].try_into().unwrap()), 1.0);
        let mut short = [0u8; 10];
        assert!(write_qvm_orientation(
            &mut short,
            Vec3::default(),
            Axis::default()
        )
        .is_err());
    }
}
