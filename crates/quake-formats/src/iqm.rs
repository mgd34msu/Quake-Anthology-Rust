// SPDX-License-Identifier: GPL-2.0-or-later
//! Inter-Quake Model (`IQM`) v1/v2 binary skeletal mesh & animation parser and
//! CPU joint skinner, ported from `fteqw/engine/common/com_mesh.c`
//! (`Mod_ParseIQMMeshModel` / `Mod_CleanWeights`).

use crate::quaternion::{
    multiply_quaternion, normalize_quaternion, slerp_quaternion, Vec3f64, Vec4f64,
};

pub const IQM_MAGIC: &[u8; 16] = b"INTERQUAKEMODEL\0";
pub const IQM_VERSION_1: u32 = 1;
pub const IQM_VERSION_2: u32 = 2;
pub const IQM_LOOP_FLAG: u32 = 1 << 0;
pub const IQM_MAX_JOINTS: usize = 256;

const IQM_POSITION: u32 = 0;
const IQM_TEXCOORD: u32 = 1;
const IQM_NORMAL: u32 = 2;
const IQM_TANGENT: u32 = 3;
const IQM_BLENDINDEXES: u32 = 4;
const IQM_BLENDWEIGHTS: u32 = 5;
const IQM_COLOR: u32 = 6;

const IQM_BYTE: u32 = 0;
const IQM_UBYTE: u32 = 1;
const IQM_SHORT: u32 = 2;
const IQM_USHORT: u32 = 3;
const IQM_INT: u32 = 4;
const IQM_UINT: u32 = 5;
const IQM_HALF: u32 = 6;
const IQM_FLOAT: u32 = 7;
const IQM_DOUBLE: u32 = 8;

/// Row-major 3x4 affine transform matrix `[r0x, r0y, r0z, tx, r1x, r1y, r1z, ty, r2x, r2y, r2z, tz]`.
pub type Matrix3x4 = [f64; 12];

/// Parsed IQM sub-mesh descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct IqmMesh {
    pub name: String,
    pub material: String,
    pub first_vertex: usize,
    pub num_vertexes: usize,
    pub first_triangle: usize,
    pub num_triangles: usize,
}

/// Parsed IQM joint in the bind hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct IqmJoint {
    pub name: String,
    pub parent: i32,
    pub translate: Vec3f64,
    pub rotate: Vec4f64,
    pub scale: Vec3f64,
    pub bind_matrix: Matrix3x4,
    pub inverse_bind_matrix: Matrix3x4,
}

/// Decoded per-joint TRS pose for one animation frame (parent-local space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IqmJointPose {
    pub translate: Vec3f64,
    pub rotate: Vec4f64,
    pub scale: Vec3f64,
}

/// Parsed IQM animation clip descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct IqmAnimation {
    pub name: String,
    pub first_frame: usize,
    pub num_frames: usize,
    pub framerate: f32,
    pub looping: bool,
}

/// Per-frame bounding box and radii.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IqmBounds {
    pub min: Vec3f64,
    pub max: Vec3f64,
    pub xy_radius: f32,
    pub radius: f32,
}

/// Complete decoded Inter-Quake Model (v1 or v2).
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedIqmModel {
    pub source: String,
    pub version: u32,
    pub flags: u32,
    pub meshes: Vec<IqmMesh>,
    pub positions: Vec<Vec3f64>,
    pub tex_coords: Vec<[f64; 2]>,
    pub normals: Vec<Vec3f64>,
    pub tangents: Vec<Vec4f64>,
    pub blend_indexes: Vec<[u8; 4]>,
    pub blend_weights: Vec<[f64; 4]>,
    pub colors: Vec<Vec4f64>,
    pub triangles: Vec<[u32; 3]>,
    pub joints: Vec<IqmJoint>,
    /// Parent-local TRS poses `[frame][joint]`.
    pub frame_poses: Vec<Vec<IqmJointPose>>,
    pub animations: Vec<IqmAnimation>,
    pub bounds: Vec<IqmBounds>,
    pub comment: String,
}

#[derive(Clone, Copy, Default)]
struct VertexArrayHeader {
    format: u32,
    size: u32,
    offset: u32,
    present: bool,
}

fn read_u16_le(data: &[u8], offset: usize) -> Result<u16, String> {
    let slice = data
        .get(offset..offset + 2)
        .ok_or_else(|| format!("IQM unexpected EOF at {offset}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_i16_le(data: &[u8], offset: usize) -> Result<i16, String> {
    let slice = data
        .get(offset..offset + 2)
        .ok_or_else(|| format!("IQM unexpected EOF at {offset}"))?;
    Ok(i16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(data: &[u8], offset: usize) -> Result<u32, String> {
    let slice = data
        .get(offset..offset + 4)
        .ok_or_else(|| format!("IQM unexpected EOF at {offset}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(data: &[u8], offset: usize) -> Result<i32, String> {
    let slice = data
        .get(offset..offset + 4)
        .ok_or_else(|| format!("IQM unexpected EOF at {offset}"))?;
    Ok(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f32_le(data: &[u8], offset: usize) -> Result<f32, String> {
    let slice = data
        .get(offset..offset + 4)
        .ok_or_else(|| format!("IQM unexpected EOF at {offset}"))?;
    Ok(f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f64_le(data: &[u8], offset: usize) -> Result<f64, String> {
    let slice = data
        .get(offset..offset + 8)
        .ok_or_else(|| format!("IQM unexpected EOF at {offset}"))?;
    Ok(f64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn half_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1f) as i32;
    let mant = (bits & 0x03ff) as u32;
    let f_bits = if exp == 0 {
        if mant == 0 {
            sign << 31
        } else {
            let mut m = mant;
            let mut e = -14i32;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03ff;
            (sign << 31) | (((e + 127) as u32) << 23) | (m << 13)
        }
    } else if exp == 31 {
        (sign << 31) | (0xffu32 << 23) | (mant << 13)
    } else {
        (sign << 31) | (((exp - 15 + 127) as u32) << 23) | (mant << 13)
    };
    f32::from_bits(f_bits)
}

fn format_byte_size(fmt: u32) -> Option<usize> {
    match fmt {
        IQM_BYTE | IQM_UBYTE => Some(1),
        IQM_SHORT | IQM_USHORT | IQM_HALF => Some(2),
        IQM_INT | IQM_UINT | IQM_FLOAT => Some(4),
        IQM_DOUBLE => Some(8),
        _ => None,
    }
}

fn read_string(text_lump: &[u8], offset: u32) -> String {
    let start = offset as usize;
    if start >= text_lump.len() {
        return String::new();
    }
    let slice = &text_lump[start..];
    let end = slice
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn import_float_array(
    data: &[u8],
    header: VertexArrayHeader,
    components: usize,
    count: usize,
    defaults: &[f64],
) -> Result<Vec<f64>, String> {
    let mut out = vec![0.0f64; count * components];
    if !header.present || header.offset == 0 {
        for v in 0..count {
            for c in 0..components {
                out[v * components + c] = defaults[c];
            }
        }
        return Ok(out);
    }
    let elem_size = format_byte_size(header.format)
        .ok_or_else(|| format!("Unsupported IQM vertex array format {}", header.format))?;
    let sz = header.size as usize;
    let base = header.offset as usize;
    let needed = count
        .checked_mul(sz)
        .and_then(|n| n.checked_mul(elem_size))
        .and_then(|n| base.checked_add(n))
        .ok_or_else(|| "IQM vertex array size overflow".to_string())?;
    if needed > data.len() {
        return Err("IQM vertex array extends past end of file".to_string());
    }
    for i in 0..count {
        for j in 0..components {
            out[i * components + j] = if j < sz {
                let off = base + (i * sz + j) * elem_size;
                match header.format {
                    IQM_BYTE => (data[off] as i8) as f64 / 127.0,
                    IQM_UBYTE => data[off] as f64 / 255.0,
                    IQM_SHORT => read_i16_le(data, off)? as f64 / 32767.0,
                    IQM_USHORT => read_u16_le(data, off)? as f64 / 65535.0,
                    IQM_INT => read_i32_le(data, off)? as f64 / 2147483647.0,
                    IQM_UINT => read_u32_le(data, off)? as f64 / 4294967295.0,
                    IQM_HALF => f64::from(half_to_f32(read_u16_le(data, off)?)),
                    IQM_FLOAT => f64::from(read_f32_le(data, off)?),
                    IQM_DOUBLE => read_f64_le(data, off)?,
                    _ => defaults[j],
                }
            } else {
                defaults[j]
            };
        }
    }
    Ok(out)
}

fn import_bone_indexes(
    data: &[u8],
    header: VertexArrayHeader,
    count: usize,
    max_joints: usize,
) -> Result<Vec<[u8; 4]>, String> {
    let mut out = vec![[0u8; 4]; count];
    if !header.present || header.offset == 0 {
        return Ok(out);
    }
    let elem_size = format_byte_size(header.format)
        .ok_or_else(|| format!("Unsupported IQM blend index format {}", header.format))?;
    let sz = header.size as usize;
    let base = header.offset as usize;
    let needed = count
        .checked_mul(sz)
        .and_then(|n| n.checked_mul(elem_size))
        .and_then(|n| base.checked_add(n))
        .ok_or_else(|| "IQM blend index array size overflow".to_string())?;
    if needed > data.len() {
        return Err("IQM blend index array extends past end of file".to_string());
    }
    let limit = max_joints.min(IQM_MAX_JOINTS);
    for (i, slot) in out.iter_mut().enumerate() {
        for (j, dest) in slot.iter_mut().enumerate().take(sz.min(4)) {
            let off = base + (i * sz + j) * elem_size;
            let raw = match header.format {
                IQM_BYTE | IQM_UBYTE => u32::from(data[off]),
                IQM_SHORT | IQM_USHORT => u32::from(read_u16_le(data, off)?),
                IQM_INT | IQM_UINT => read_u32_le(data, off)?,
                _ => 0,
            };
            *dest = if (raw as usize) < limit { raw as u8 } else { 0 };
        }
    }
    Ok(out)
}

/// Port of `Mod_CleanWeights` from `fteqw/engine/common/com_mesh.c:8319-8351`.
fn clean_weights(weights: &mut [[f64; 4]], indexes: &mut [[u8; 4]]) {
    for (w, idx) in weights.iter_mut().zip(indexes.iter_mut()) {
        let total = w[0] + w[1] + w[2] + w[3];
        if total <= 0.0 || !total.is_finite() {
            *w = [1.0, 0.0, 0.0, 0.0];
        } else if !(0.99..=1.01).contains(&total) {
            let inv = 1.0 / total;
            w[0] *= inv;
            w[1] *= inv;
            w[2] *= inv;
            w[3] *= inv;
        }
        let mut j = 3usize;
        while j > 0 {
            if w[j] != 0.0 && w[j - 1] == 0.0 {
                w[j - 1] = w[j];
                idx[j - 1] = idx[j];
                w[j] = 0.0;
                if j < 3 {
                    j += 1;
                }
            } else {
                j -= 1;
            }
        }
    }
}

/// Reconstruct IQM v1 unit quaternion `w = -sqrt(max(1 - (x^2+y^2+z^2), 0))`.
pub fn iqm_v1_quaternion(x: f64, y: f64, z: f64) -> Vec4f64 {
    let w = -(1.0 - (x * x + y * y + z * z)).max(0.0).sqrt();
    normalize_quaternion(Vec4f64 { x, y, z, w })
}

/// Build a row-major 3x4 affine matrix from translation, quaternion `(x, y, z, w)` and scale.
pub fn matrix_from_trs(translate: Vec3f64, rotate: Vec4f64, scale: Vec3f64) -> Matrix3x4 {
    let q = normalize_quaternion(rotate);
    let x = q.x;
    let y = q.y;
    let z = q.z;
    let w = q.w;
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;

    let r00 = (1.0 - 2.0 * (yy + zz)) * scale.x;
    let r01 = (2.0 * (xy - wz)) * scale.y;
    let r02 = (2.0 * (xz + wy)) * scale.z;

    let r10 = (2.0 * (xy + wz)) * scale.x;
    let r11 = (1.0 - 2.0 * (xx + zz)) * scale.y;
    let r12 = (2.0 * (yz - wx)) * scale.z;

    let r20 = (2.0 * (xz - wy)) * scale.x;
    let r21 = (2.0 * (yz + wx)) * scale.y;
    let r22 = (1.0 - 2.0 * (xx + yy)) * scale.z;

    [
        r00,
        r01,
        r02,
        translate.x,
        r10,
        r11,
        r12,
        translate.y,
        r20,
        r21,
        r22,
        translate.z,
    ]
}

/// Multiply two row-major 3x4 affine matrices: `parent * child`.
pub fn multiply_matrix_3x4(parent: &Matrix3x4, child: &Matrix3x4) -> Matrix3x4 {
    [
        parent[0] * child[0] + parent[1] * child[4] + parent[2] * child[8],
        parent[0] * child[1] + parent[1] * child[5] + parent[2] * child[9],
        parent[0] * child[2] + parent[1] * child[6] + parent[2] * child[10],
        parent[0] * child[3] + parent[1] * child[7] + parent[2] * child[11] + parent[3],
        parent[4] * child[0] + parent[5] * child[4] + parent[6] * child[8],
        parent[4] * child[1] + parent[5] * child[5] + parent[6] * child[9],
        parent[4] * child[2] + parent[5] * child[6] + parent[6] * child[10],
        parent[4] * child[3] + parent[5] * child[7] + parent[6] * child[11] + parent[7],
        parent[8] * child[0] + parent[9] * child[4] + parent[10] * child[8],
        parent[8] * child[1] + parent[9] * child[5] + parent[10] * child[9],
        parent[8] * child[2] + parent[9] * child[6] + parent[10] * child[10],
        parent[8] * child[3] + parent[9] * child[7] + parent[10] * child[11] + parent[11],
    ]
}

/// Invert a general invertible 3x4 affine matrix (supports non-uniform scale).
pub fn invert_matrix_3x4(m: &Matrix3x4) -> Matrix3x4 {
    let a00 = m[0];
    let a01 = m[1];
    let a02 = m[2];
    let a10 = m[4];
    let a11 = m[5];
    let a12 = m[6];
    let a20 = m[8];
    let a21 = m[9];
    let a22 = m[10];

    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;

    let c10 = -(a01 * a22 - a02 * a21);
    let c11 = a00 * a22 - a02 * a20;
    let c12 = -(a00 * a21 - a01 * a20);

    let c20 = a01 * a12 - a02 * a11;
    let c21 = -(a00 * a12 - a02 * a10);
    let c22 = a00 * a11 - a01 * a10;

    let det = a00 * c00 + a01 * c01 + a02 * c02;
    if det.abs() <= 1e-12 {
        return [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    }
    let inv_det = 1.0 / det;
    let i00 = c00 * inv_det;
    let i01 = c10 * inv_det;
    let i02 = c20 * inv_det;
    let i10 = c01 * inv_det;
    let i11 = c11 * inv_det;
    let i12 = c21 * inv_det;
    let i20 = c02 * inv_det;
    let i21 = c12 * inv_det;
    let i22 = c22 * inv_det;

    let tx = -(i00 * m[3] + i01 * m[7] + i02 * m[11]);
    let ty = -(i10 * m[3] + i11 * m[7] + i12 * m[11]);
    let tz = -(i20 * m[3] + i21 * m[7] + i22 * m[11]);

    [i00, i01, i02, tx, i10, i11, i12, ty, i20, i21, i22, tz]
}

fn transform_point(m: &Matrix3x4, p: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3],
        y: m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7],
        z: m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11],
    }
}

fn transform_normal(m: &Matrix3x4, n: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: m[0] * n.x + m[1] * n.y + m[2] * n.z,
        y: m[4] * n.x + m[5] * n.y + m[6] * n.z,
        z: m[8] * n.x + m[9] * n.y + m[10] * n.z,
    }
}

fn normalize3(v: Vec3f64) -> Vec3f64 {
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len <= 1e-12 {
        v
    } else {
        Vec3f64 {
            x: v.x / len,
            y: v.y / len,
            z: v.z / len,
        }
    }
}

/// Parse an IQM v1 or v2 binary file (`Mod_ParseIQMMeshModel`).
pub fn parse_iqm(bytes: &[u8], source: &str) -> Result<DecodedIqmModel, String> {
    if bytes.len() < 124 {
        return Err(format!(
            "{source}: IQM header truncated ({} bytes)",
            bytes.len()
        ));
    }
    if &bytes[0..16] != IQM_MAGIC {
        return Err(format!("{source}: invalid IQM magic"));
    }
    let version = read_u32_le(bytes, 16)?;
    if version != IQM_VERSION_1 && version != IQM_VERSION_2 {
        return Err(format!("{source}: unsupported IQM version {version}"));
    }
    let filesize = read_u32_le(bytes, 20)? as usize;
    if filesize > bytes.len() || filesize < 124 {
        return Err(format!(
            "{source}: IQM filesize {filesize} invalid for {}-byte buffer",
            bytes.len()
        ));
    }
    let data = &bytes[..filesize];
    let flags = read_u32_le(data, 24)?;
    let num_text = read_u32_le(data, 28)? as usize;
    let ofs_text = read_u32_le(data, 32)? as usize;
    let num_meshes = read_u32_le(data, 36)? as usize;
    let ofs_meshes = read_u32_le(data, 40)? as usize;
    let num_vertexarrays = read_u32_le(data, 44)? as usize;
    let num_vertexes = read_u32_le(data, 48)? as usize;
    let ofs_vertexarrays = read_u32_le(data, 52)? as usize;
    let num_triangles = read_u32_le(data, 56)? as usize;
    let ofs_triangles = read_u32_le(data, 60)? as usize;
    let _ofs_adjacency = read_u32_le(data, 64)? as usize;
    let num_joints = read_u32_le(data, 68)? as usize;
    let ofs_joints = read_u32_le(data, 72)? as usize;
    let num_poses = read_u32_le(data, 76)? as usize;
    let ofs_poses = read_u32_le(data, 80)? as usize;
    let num_anims = read_u32_le(data, 84)? as usize;
    let ofs_anims = read_u32_le(data, 88)? as usize;
    let num_frames = read_u32_le(data, 92)? as usize;
    let num_framechannels = read_u32_le(data, 96)? as usize;
    let ofs_frames = read_u32_le(data, 100)? as usize;
    let ofs_bounds = read_u32_le(data, 104)? as usize;
    let num_comment = read_u32_le(data, 108)? as usize;
    let ofs_comment = read_u32_le(data, 112)? as usize;

    if num_joints > IQM_MAX_JOINTS || num_poses > IQM_MAX_JOINTS {
        return Err(format!(
            "{source}: IQM joint/pose count ({num_joints}/{num_poses}) exceeds {IQM_MAX_JOINTS}"
        ));
    }
    if num_joints > 0 && num_poses > 0 && num_joints != num_poses {
        return Err(format!(
            "{source}: IQM mismatched joints ({num_joints}) and poses ({num_poses})"
        ));
    }
    if num_frames > 0 && num_poses == 0 {
        return Err(format!("{source}: animated IQM has frames without poses"));
    }

    let text_lump = if num_text > 0 {
        data.get(ofs_text..ofs_text + num_text)
            .ok_or_else(|| format!("{source}: IQM text lump out of bounds"))?
    } else {
        &[]
    };

    let comment = if num_comment > 0 {
        let slice = data
            .get(ofs_comment..ofs_comment + num_comment)
            .ok_or_else(|| format!("{source}: IQM comment lump out of bounds"))?;
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        String::from_utf8_lossy(&slice[..end]).into_owned()
    } else {
        String::new()
    };

    // Parse vertex array directory.
    let mut vpos = VertexArrayHeader::default();
    let mut vtcoord = VertexArrayHeader::default();
    let mut vnorm = VertexArrayHeader::default();
    let mut vtang = VertexArrayHeader::default();
    let mut vbone = VertexArrayHeader::default();
    let mut vweight = VertexArrayHeader::default();
    let mut vcolor = VertexArrayHeader::default();

    for i in 0..num_vertexarrays {
        let off = ofs_vertexarrays
            .checked_add(i * 20)
            .ok_or_else(|| format!("{source}: IQM vertexarray offset overflow"))?;
        let va_type = read_u32_le(data, off)?;
        let _va_flags = read_u32_le(data, off + 4)?;
        let va_format = read_u32_le(data, off + 8)?;
        let va_size = read_u32_le(data, off + 12)?;
        let va_offset = read_u32_le(data, off + 16)?;
        let header = VertexArrayHeader {
            format: va_format,
            size: va_size,
            offset: va_offset,
            present: true,
        };
        match va_type {
            IQM_POSITION => vpos = header,
            IQM_TEXCOORD => vtcoord = header,
            IQM_NORMAL => vnorm = header,
            IQM_TANGENT => vtang = header,
            IQM_BLENDINDEXES => vbone = header,
            IQM_BLENDWEIGHTS => vweight = header,
            IQM_COLOR => vcolor = header,
            _ => {}
        }
    }

    if num_vertexes > 0 && (!vpos.present || !vtcoord.present) {
        return Err(format!(
            "{source}: IQM missing required position/texcoord arrays"
        ));
    }

    let pos_raw = import_float_array(data, vpos, 3, num_vertexes, &[0.0, 0.0, 0.0])?;
    let positions: Vec<Vec3f64> = (0..num_vertexes)
        .map(|i| Vec3f64 {
            x: pos_raw[i * 3],
            y: pos_raw[i * 3 + 1],
            z: pos_raw[i * 3 + 2],
        })
        .collect();

    let uv_raw = import_float_array(data, vtcoord, 2, num_vertexes, &[0.0, 0.0])?;
    let tex_coords: Vec<[f64; 2]> = (0..num_vertexes)
        .map(|i| [uv_raw[i * 2], uv_raw[i * 2 + 1]])
        .collect();

    let norm_raw = import_float_array(data, vnorm, 3, num_vertexes, &[0.0, 0.0, 1.0])?;
    let normals: Vec<Vec3f64> = (0..num_vertexes)
        .map(|i| Vec3f64 {
            x: norm_raw[i * 3],
            y: norm_raw[i * 3 + 1],
            z: norm_raw[i * 3 + 2],
        })
        .collect();

    let tangents = if vtang.present {
        let raw = import_float_array(data, vtang, 4, num_vertexes, &[1.0, 0.0, 0.0, 1.0])?;
        (0..num_vertexes)
            .map(|i| Vec4f64 {
                x: raw[i * 4],
                y: raw[i * 4 + 1],
                z: raw[i * 4 + 2],
                w: raw[i * 4 + 3],
            })
            .collect()
    } else {
        Vec::new()
    };

    let colors = if vcolor.present {
        let raw = import_float_array(data, vcolor, 4, num_vertexes, &[1.0, 1.0, 1.0, 1.0])?;
        (0..num_vertexes)
            .map(|i| Vec4f64 {
                x: raw[i * 4],
                y: raw[i * 4 + 1],
                z: raw[i * 4 + 2],
                w: raw[i * 4 + 3],
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut blend_indexes = Vec::new();
    let mut blend_weights = Vec::new();
    if vbone.present && vweight.present && num_joints > 0 {
        blend_indexes = import_bone_indexes(data, vbone, num_vertexes, num_joints)?;
        let raw = import_float_array(data, vweight, 4, num_vertexes, &[0.0, 0.0, 0.0, 0.0])?;
        blend_weights = (0..num_vertexes)
            .map(|i| [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]])
            .collect();
        clean_weights(&mut blend_weights, &mut blend_indexes);
    }

    // Parse meshes.
    let mut meshes = Vec::with_capacity(num_meshes);
    for i in 0..num_meshes {
        let off = ofs_meshes
            .checked_add(i * 24)
            .ok_or_else(|| format!("{source}: IQM mesh offset overflow"))?;
        let name = read_string(text_lump, read_u32_le(data, off)?);
        let material = read_string(text_lump, read_u32_le(data, off + 4)?);
        let first_vertex = read_u32_le(data, off + 8)? as usize;
        let mesh_verts = read_u32_le(data, off + 12)? as usize;
        let first_triangle = read_u32_le(data, off + 16)? as usize;
        let mesh_tris = read_u32_le(data, off + 20)? as usize;
        if first_vertex.saturating_add(mesh_verts) > num_vertexes
            || first_triangle.saturating_add(mesh_tris) > num_triangles
        {
            return Err(format!("{source}: IQM mesh {i} range exceeds model counts"));
        }
        meshes.push(IqmMesh {
            name,
            material,
            first_vertex,
            num_vertexes: mesh_verts,
            first_triangle,
            num_triangles: mesh_tris,
        });
    }

    // Parse triangles.
    let mut triangles = Vec::with_capacity(num_triangles);
    for i in 0..num_triangles {
        let off = ofs_triangles
            .checked_add(i * 12)
            .ok_or_else(|| format!("{source}: IQM triangle offset overflow"))?;
        let a = read_u32_le(data, off)?;
        let b = read_u32_le(data, off + 4)?;
        let c = read_u32_le(data, off + 8)?;
        if (a as usize) >= num_vertexes
            || (b as usize) >= num_vertexes
            || (c as usize) >= num_vertexes
        {
            return Err(format!(
                "{source}: IQM triangle {i} index ({a}, {b}, {c}) >= {num_vertexes}"
            ));
        }
        triangles.push([a, b, c]);
    }

    // Parse bind-pose joints (v1: 44 bytes, v2: 48 bytes).
    let mut joints: Vec<IqmJoint> = Vec::with_capacity(num_joints);
    let joint_stride = if version == IQM_VERSION_1 { 44 } else { 48 };
    for i in 0..num_joints {
        let off = ofs_joints
            .checked_add(i * joint_stride)
            .ok_or_else(|| format!("{source}: IQM joint offset overflow"))?;
        let name = read_string(text_lump, read_u32_le(data, off)?);
        let parent = read_i32_le(data, off + 4)?;
        if parent >= i as i32 {
            return Err(format!(
                "{source}: IQM joint {i} parent {parent} is not earlier in hierarchy"
            ));
        }
        let translate = Vec3f64 {
            x: f64::from(read_f32_le(data, off + 8)?),
            y: f64::from(read_f32_le(data, off + 12)?),
            z: f64::from(read_f32_le(data, off + 16)?),
        };
        let (rotate, scale_off) = if version == IQM_VERSION_1 {
            let rx = f64::from(read_f32_le(data, off + 20)?);
            let ry = f64::from(read_f32_le(data, off + 24)?);
            let rz = f64::from(read_f32_le(data, off + 28)?);
            (iqm_v1_quaternion(rx, ry, rz), off + 32)
        } else {
            let rx = f64::from(read_f32_le(data, off + 20)?);
            let ry = f64::from(read_f32_le(data, off + 24)?);
            let rz = f64::from(read_f32_le(data, off + 28)?);
            let rw = f64::from(read_f32_le(data, off + 32)?);
            (
                normalize_quaternion(Vec4f64 {
                    x: rx,
                    y: ry,
                    z: rz,
                    w: rw,
                }),
                off + 36,
            )
        };
        let scale = Vec3f64 {
            x: f64::from(read_f32_le(data, scale_off)?),
            y: f64::from(read_f32_le(data, scale_off + 4)?),
            z: f64::from(read_f32_le(data, scale_off + 8)?),
        };
        let local = matrix_from_trs(translate, rotate, scale);
        let bind_matrix = if parent >= 0 {
            multiply_matrix_3x4(&joints[parent as usize].bind_matrix, &local)
        } else {
            local
        };
        let inverse_bind_matrix = invert_matrix_3x4(&bind_matrix);
        joints.push(IqmJoint {
            name,
            parent,
            translate,
            rotate,
            scale,
            bind_matrix,
            inverse_bind_matrix,
        });
    }

    // Parse poses & decode frame channels into per-frame parent-local TRS poses.
    let mut frame_poses: Vec<Vec<IqmJointPose>> = Vec::with_capacity(num_frames);
    if num_frames > 0 && num_poses > 0 {
        let channels_per_pose = if version == IQM_VERSION_1 {
            9usize
        } else {
            10usize
        };
        let pose_stride = 8 + channels_per_pose * 8;
        struct RawPose {
            mask: u32,
            offset: [f64; 10],
            scale: [f64; 10],
        }
        let mut poses = Vec::with_capacity(num_poses);
        let mut expected_channels = 0usize;
        for j in 0..num_poses {
            let off = ofs_poses
                .checked_add(j * pose_stride)
                .ok_or_else(|| format!("{source}: IQM pose offset overflow"))?;
            let _parent = read_i32_le(data, off)?;
            let mask = read_u32_le(data, off + 4)?;
            let mut offset = [0.0f64; 10];
            let mut scale = [0.0f64; 10];
            for c in 0..channels_per_pose {
                offset[c] = f64::from(read_f32_le(data, off + 8 + c * 4)?);
                scale[c] = f64::from(read_f32_le(data, off + 8 + (channels_per_pose + c) * 4)?);
                if (mask & (1u32 << c)) != 0 {
                    expected_channels += 1;
                }
            }
            poses.push(RawPose {
                mask,
                offset,
                scale,
            });
        }
        if expected_channels != num_framechannels {
            return Err(format!(
                "{source}: IQM framechannels mismatch (header {num_framechannels} vs pose masks {expected_channels})"
            ));
        }
        let total_u16s = num_frames
            .checked_mul(num_framechannels)
            .ok_or_else(|| format!("{source}: IQM frame data count overflow"))?;
        let frame_bytes = total_u16s
            .checked_mul(2)
            .and_then(|n| ofs_frames.checked_add(n))
            .ok_or_else(|| format!("{source}: IQM frame data offset overflow"))?;
        if frame_bytes > data.len() {
            return Err(format!("{source}: IQM frame data exceeds file length"));
        }
        let mut cursor = ofs_frames;
        for _ in 0..num_frames {
            let mut row = Vec::with_capacity(num_poses);
            for pose in &poses {
                let mut ch = [0.0f64; 10];
                for (c, slot) in ch.iter_mut().enumerate().take(channels_per_pose) {
                    let mut v = pose.offset[c];
                    if (pose.mask & (1u32 << c)) != 0 {
                        let sample = f64::from(read_u16_le(data, cursor)?);
                        cursor += 2;
                        v += sample * pose.scale[c];
                    }
                    *slot = v;
                }
                let translate = Vec3f64 {
                    x: ch[0],
                    y: ch[1],
                    z: ch[2],
                };
                let (rotate, scale) = if version == IQM_VERSION_1 {
                    (
                        iqm_v1_quaternion(ch[3], ch[4], ch[5]),
                        Vec3f64 {
                            x: ch[6],
                            y: ch[7],
                            z: ch[8],
                        },
                    )
                } else {
                    (
                        normalize_quaternion(Vec4f64 {
                            x: ch[3],
                            y: ch[4],
                            z: ch[5],
                            w: ch[6],
                        }),
                        Vec3f64 {
                            x: ch[7],
                            y: ch[8],
                            z: ch[9],
                        },
                    )
                };
                row.push(IqmJointPose {
                    translate,
                    rotate,
                    scale,
                });
            }
            frame_poses.push(row);
        }
    }

    // Parse animation clips.
    let mut animations = Vec::with_capacity(num_anims);
    for i in 0..num_anims {
        let off = ofs_anims
            .checked_add(i * 20)
            .ok_or_else(|| format!("{source}: IQM anim offset overflow"))?;
        let name = read_string(text_lump, read_u32_le(data, off)?);
        let first_frame = read_u32_le(data, off + 4)? as usize;
        let anim_frames = read_u32_le(data, off + 8)? as usize;
        let framerate = read_f32_le(data, off + 12)?;
        let anim_flags = read_u32_le(data, off + 16)?;
        animations.push(IqmAnimation {
            name,
            first_frame,
            num_frames: anim_frames,
            framerate: if framerate > 0.0 && framerate.is_finite() {
                framerate
            } else {
                10.0
            },
            looping: (anim_flags & IQM_LOOP_FLAG) != 0,
        });
    }

    // Parse per-frame bounds if present.
    let mut bounds = Vec::new();
    if ofs_bounds > 0 && num_frames > 0 {
        bounds.reserve(num_frames);
        for i in 0..num_frames {
            let off = ofs_bounds
                .checked_add(i * 32)
                .ok_or_else(|| format!("{source}: IQM bounds offset overflow"))?;
            bounds.push(IqmBounds {
                min: Vec3f64 {
                    x: f64::from(read_f32_le(data, off)?),
                    y: f64::from(read_f32_le(data, off + 4)?),
                    z: f64::from(read_f32_le(data, off + 8)?),
                },
                max: Vec3f64 {
                    x: f64::from(read_f32_le(data, off + 12)?),
                    y: f64::from(read_f32_le(data, off + 16)?),
                    z: f64::from(read_f32_le(data, off + 20)?),
                },
                xy_radius: read_f32_le(data, off + 24)?,
                radius: read_f32_le(data, off + 28)?,
            });
        }
    }

    Ok(DecodedIqmModel {
        source: source.to_string(),
        version,
        flags,
        meshes,
        positions,
        tex_coords,
        normals,
        tangents,
        blend_indexes,
        blend_weights,
        colors,
        triangles,
        joints,
        frame_poses,
        animations,
        bounds,
        comment,
    })
}

/// Compute per-joint skinning matrices (`world_pose * inverse_bind_matrix`) for the
/// given `(frame, previous_frame, back_lerp)` tuple.
pub fn sample_iqm_skin_matrices(
    model: &DecodedIqmModel,
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
) -> Result<Vec<Matrix3x4>, String> {
    if model.joints.is_empty() {
        return Ok(Vec::new());
    }
    if frame < 0 || previous_frame < 0 || !back_lerp.is_finite() {
        return Err("Invalid IQM frame selection".to_string());
    }
    if model.frame_poses.is_empty() {
        // Bind pose -> identity skinning matrices.
        return Ok(vec![
            [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0
            ];
            model.joints.len()
        ]);
    }
    let count = model.frame_poses.len() as i64;
    let cur_idx = (frame % count) as usize;
    let prev_idx = (previous_frame % count) as usize;
    let cur_row = &model.frame_poses[cur_idx];
    let prev_row = &model.frame_poses[prev_idx];
    let lerp = back_lerp.clamp(0.0, 1.0);

    let mut world_poses: Vec<Matrix3x4> = Vec::with_capacity(model.joints.len());
    let mut skin_mats: Vec<Matrix3x4> = Vec::with_capacity(model.joints.len());
    for (idx, joint) in model.joints.iter().enumerate() {
        let cur = cur_row[idx];
        let pose = if lerp == 0.0 || cur_idx == prev_idx {
            cur
        } else {
            let prev = prev_row[idx];
            let w_cur = 1.0 - lerp;
            IqmJointPose {
                translate: Vec3f64 {
                    x: prev.translate.x * lerp + cur.translate.x * w_cur,
                    y: prev.translate.y * lerp + cur.translate.y * w_cur,
                    z: prev.translate.z * lerp + cur.translate.z * w_cur,
                },
                rotate: slerp_quaternion(&prev.rotate, &cur.rotate, lerp),
                scale: Vec3f64 {
                    x: prev.scale.x * lerp + cur.scale.x * w_cur,
                    y: prev.scale.y * lerp + cur.scale.y * w_cur,
                    z: prev.scale.z * lerp + cur.scale.z * w_cur,
                },
            }
        };
        let local = matrix_from_trs(pose.translate, pose.rotate, pose.scale);
        let world = if joint.parent >= 0 {
            multiply_matrix_3x4(&world_poses[joint.parent as usize], &local)
        } else {
            local
        };
        world_poses.push(world);
        skin_mats.push(multiply_matrix_3x4(&world, &joint.inverse_bind_matrix));
    }
    Ok(skin_mats)
}

/// Skin one sub-mesh of `model` using precomputed `skin_matrices` (or return static
/// bind-space vertices when the model has no joints/weights).
pub fn skin_iqm_mesh(
    model: &DecodedIqmModel,
    mesh: &IqmMesh,
    skin_matrices: &[Matrix3x4],
) -> Vec<(Vec3f64, Vec3f64)> {
    let start = mesh.first_vertex;
    let end = start + mesh.num_vertexes;
    let has_skinning = !skin_matrices.is_empty()
        && model.blend_indexes.len() >= end
        && model.blend_weights.len() >= end;

    let mut out = Vec::with_capacity(mesh.num_vertexes);
    if !has_skinning {
        for i in start..end {
            out.push((model.positions[i], model.normals[i]));
        }
        return out;
    }

    for i in start..end {
        let pos = model.positions[i];
        let norm = model.normals[i];
        let idx = model.blend_indexes[i];
        let w = model.blend_weights[i];
        let mut blended = [0.0f64; 12];
        for lane in 0..4 {
            let weight = w[lane];
            if weight == 0.0 {
                continue;
            }
            let mat = &skin_matrices[idx[lane] as usize];
            for k in 0..12 {
                blended[k] += mat[k] * weight;
            }
        }
        let skinned_pos = transform_point(&blended, pos);
        let skinned_norm = normalize3(transform_normal(&blended, norm));
        out.push((skinned_pos, skinned_norm));
    }
    out
}

/// Compose two quaternions (re-exported helper for IQM pose builders).
pub fn compose_iqm_rotation(parent: Vec4f64, child: Vec4f64) -> Vec4f64 {
    normalize_quaternion(multiply_quaternion(parent, child))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_i32(buf: &mut Vec<u8>, v: i32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    /// Build a minimal valid IQM v1 or v2 binary buffer with 2 joints, 1 triangle, 2 frames.
    fn build_test_iqm(version: u32) -> Vec<u8> {
        let mut buf = vec![0u8; 124];
        buf[0..16].copy_from_slice(IQM_MAGIC);

        let ofs_text = buf.len() as u32;
        let text = b"\0body\0models/test/skin.tga\0root\0child\0walk\0";
        buf.extend_from_slice(text);
        let num_text = text.len() as u32;
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }

        // Vertex data: 3 vertices.
        let ofs_pos = buf.len() as u32;
        for p in [[0.0f32, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]] {
            for c in p {
                push_f32(&mut buf, c);
            }
        }
        let ofs_uv = buf.len() as u32;
        for uv in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
            push_f32(&mut buf, uv[0]);
            push_f32(&mut buf, uv[1]);
        }
        let ofs_norm = buf.len() as u32;
        for _ in 0..3 {
            push_f32(&mut buf, 0.0);
            push_f32(&mut buf, 0.0);
            push_f32(&mut buf, 1.0);
        }
        let ofs_bone = buf.len() as u32;
        // Vertex 0 -> joint 0, Vertex 1 -> joint 1, Vertex 2 -> 50/50 joint 0 & 1
        buf.extend_from_slice(&[0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0]);
        let ofs_weight = buf.len() as u32;
        buf.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 128, 127, 0, 0]);

        let ofs_vertexarrays = buf.len() as u32;
        let arrays = [
            (IQM_POSITION, IQM_FLOAT, 3u32, ofs_pos),
            (IQM_TEXCOORD, IQM_FLOAT, 2, ofs_uv),
            (IQM_NORMAL, IQM_FLOAT, 3, ofs_norm),
            (IQM_BLENDINDEXES, IQM_UBYTE, 4, ofs_bone),
            (IQM_BLENDWEIGHTS, IQM_UBYTE, 4, ofs_weight),
        ];
        for (ty, fmt, sz, off) in arrays {
            push_u32(&mut buf, ty);
            push_u32(&mut buf, 0);
            push_u32(&mut buf, fmt);
            push_u32(&mut buf, sz);
            push_u32(&mut buf, off);
        }

        let ofs_meshes = buf.len() as u32;
        push_u32(&mut buf, 1); // "body"
        push_u32(&mut buf, 6); // "models/test/skin.tga"
        push_u32(&mut buf, 0);
        push_u32(&mut buf, 3);
        push_u32(&mut buf, 0);
        push_u32(&mut buf, 1);

        let ofs_triangles = buf.len() as u32;
        push_u32(&mut buf, 0);
        push_u32(&mut buf, 1);
        push_u32(&mut buf, 2);

        // Joints: root at (0,0,0), child at (5,0,0) under parent 0.
        let ofs_joints = buf.len() as u32;
        let joint_defs = [(27u32, -1i32, [0.0f32, 0.0, 0.0]), (32, 0, [5.0, 0.0, 0.0])];
        for (name_off, parent, tr) in joint_defs {
            push_u32(&mut buf, name_off);
            push_i32(&mut buf, parent);
            for c in tr {
                push_f32(&mut buf, c);
            }
            if version == IQM_VERSION_1 {
                push_f32(&mut buf, 0.0);
                push_f32(&mut buf, 0.0);
                push_f32(&mut buf, 0.0);
            } else {
                push_f32(&mut buf, 0.0);
                push_f32(&mut buf, 0.0);
                push_f32(&mut buf, 0.0);
                push_f32(&mut buf, 1.0);
            }
            push_f32(&mut buf, 1.0);
            push_f32(&mut buf, 1.0);
            push_f32(&mut buf, 1.0);
        }

        // Poses: joint 0 animates tx (mask 1), joint 1 animates ty (mask 2).
        let ofs_poses = buf.len() as u32;
        let ch_count = if version == IQM_VERSION_1 { 9 } else { 10 };
        for (parent, mask, base_tx) in [(-1i32, 1u32, 0.0f32), (0i32, 2u32, 5.0f32)] {
            push_i32(&mut buf, parent);
            push_u32(&mut buf, mask);
            let mut offsets = [0.0f32; 10];
            offsets[0] = base_tx;
            if version == IQM_VERSION_1 {
                offsets[6] = 1.0;
                offsets[7] = 1.0;
                offsets[8] = 1.0;
            } else {
                offsets[6] = 1.0; // qw
                offsets[7] = 1.0; // sx
                offsets[8] = 1.0; // sy
                offsets[9] = 1.0; // sz
            }
            for &v in &offsets[..ch_count] {
                push_f32(&mut buf, v);
            }
            let mut scales = [0.0f32; 10];
            scales[0] = 1.0;
            scales[1] = 1.0;
            for &v in &scales[..ch_count] {
                push_f32(&mut buf, v);
            }
        }

        // 2 frames, 2 channels per frame:
        // Frame 0: root tx += 0, child ty += 0 (matches bind pose)
        // Frame 1: root tx += 10, child ty += 20
        let ofs_frames = buf.len() as u32;
        push_u16(&mut buf, 0);
        push_u16(&mut buf, 0);
        push_u16(&mut buf, 10);
        push_u16(&mut buf, 20);

        let ofs_anims = buf.len() as u32;
        push_u32(&mut buf, 38); // "walk"
        push_u32(&mut buf, 0);
        push_u32(&mut buf, 2);
        push_f32(&mut buf, 24.0);
        push_u32(&mut buf, IQM_LOOP_FLAG);

        let filesize = buf.len() as u32;
        let fields: [u32; 27] = [
            version,
            filesize,
            0,
            num_text,
            ofs_text,
            1,
            ofs_meshes,
            arrays.len() as u32,
            3,
            ofs_vertexarrays,
            1,
            ofs_triangles,
            0,
            2,
            ofs_joints,
            2,
            ofs_poses,
            1,
            ofs_anims,
            2,
            2,
            ofs_frames,
            0,
            0,
            0,
            0,
            0,
        ];
        for (i, val) in fields.iter().enumerate() {
            let off = 16 + i * 4;
            buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parses_and_skins_iqm_v1_and_v2() {
        for version in [IQM_VERSION_1, IQM_VERSION_2] {
            let data = build_test_iqm(version);
            let model = parse_iqm(&data, "test.iqm").expect("valid IQM");
            assert_eq!(model.version, version);
            assert_eq!(model.meshes.len(), 1);
            assert_eq!(model.meshes[0].name, "body");
            assert_eq!(model.meshes[0].material, "models/test/skin.tga");
            assert_eq!(model.joints.len(), 2);
            assert_eq!(model.animations.len(), 1);
            assert_eq!(model.animations[0].name, "walk");
            assert!(model.animations[0].looping);

            // Frame 0 is identical to bind pose.
            let m0 = sample_iqm_skin_matrices(&model, 0, 0, 0.0).unwrap();
            let v0 = skin_iqm_mesh(&model, &model.meshes[0], &m0);
            assert!((v0[0].0.x - 0.0).abs() < 1e-5);
            assert!((v0[1].0.x - 10.0).abs() < 1e-5);

            // Frame 1: root shifts +10 X, child shifts +10 X and +20 Y.
            let m1 = sample_iqm_skin_matrices(&model, 1, 1, 0.0).unwrap();
            let v1 = skin_iqm_mesh(&model, &model.meshes[0], &m1);
            assert!((v1[0].0.x - 10.0).abs() < 1e-5);
            assert!((v1[0].0.y - 0.0).abs() < 1e-5);
            assert!((v1[1].0.x - 20.0).abs() < 1e-5);
            assert!((v1[1].0.y - 20.0).abs() < 1e-5);

            // Midpoint interpolation (back_lerp = 0.5 between frame 0 and 1).
            let mid = sample_iqm_skin_matrices(&model, 1, 0, 0.5).unwrap();
            let vm = skin_iqm_mesh(&model, &model.meshes[0], &mid);
            assert!((vm[0].0.x - 5.0).abs() < 1e-5);
            assert!((vm[1].0.x - 15.0).abs() < 1e-5);
            assert!((vm[1].0.y - 10.0).abs() < 1e-5);
        }
    }
}
