// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared Q1/Q2 alias-model helpers (port of `formats/q12-model/common.ts`).
use crate::quaternion::Vec3f64;
use quake_core::math::Vec3Out;
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `fail` in `formats/q12-model/common.ts`.
pub fn fail(reader: &BinaryReader, message: impl Into<String>) -> BinaryError {
    BinaryError::new(reader.source(), reader.offset(), message)
}

/// `count` in `formats/q12-model/common.ts`.
pub fn count(reader: &mut BinaryReader, label: &str) -> Result<i64, BinaryError> {
    count_minimum(reader, label, 1)
}

pub fn count_minimum(
    reader: &mut BinaryReader,
    label: &str,
    minimum: i64,
) -> Result<i64, BinaryError> {
    let value = reader.i32()? as i64;
    if value < minimum {
        return Err(fail(reader, format!("{label} {value} is below {minimum}")));
    }
    Ok(value)
}

/// `version` in `formats/q12-model/common.ts`.
pub fn version(reader: &mut BinaryReader, expected: i64) -> Result<(), BinaryError> {
    let actual = reader.i32()? as i64;
    if actual != expected {
        return Err(fail(
            reader,
            format!("version {actual}, expected {expected}"),
        ));
    }
    Ok(())
}

/// `vector` in `formats/q12-model/common.ts`.
pub fn vector(reader: &mut BinaryReader) -> Result<Vec3Out, BinaryError> {
    Ok(Vec3Out {
        x: reader.finite_f32()?,
        y: reader.finite_f32()?,
        z: reader.finite_f32()?,
    })
}

/// `syncType` in `formats/q12-model/common.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SyncType {
    Synchronized,
    Random,
}

pub fn sync_type(reader: &mut BinaryReader) -> Result<SyncType, BinaryError> {
    match reader.i32()? {
        0 => Ok(SyncType::Synchronized),
        1 => Ok(SyncType::Random),
        value => Err(fail(
            reader,
            format!("invalid synchronization type {value}"),
        )),
    }
}

/// `groupType` in `formats/q12-model/common.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GroupType {
    Single,
    Group,
}

pub fn group_type(reader: &mut BinaryReader) -> Result<GroupType, BinaryError> {
    match reader.i32()? {
        0 => Ok(GroupType::Single),
        1 => Ok(GroupType::Group),
        value => Err(fail(reader, format!("invalid frame/skin type {value}"))),
    }
}

/// `intervals` in `formats/q12-model/common.ts`.
pub fn intervals(reader: &mut BinaryReader, frame_count: i64) -> Result<Vec<f64>, BinaryError> {
    let mut result = Vec::new();
    for _ in 0..frame_count {
        let endpoint = reader.finite_f32()? as f64;
        if endpoint <= 0.0 {
            return Err(fail(reader, "group interval must be positive"));
        }
        result.push(endpoint);
    }
    Ok(result)
}

/// `readTimed` in `formats/q12-model/common.ts`.
pub fn read_timed<T>(
    reader: &mut BinaryReader,
    read_frame: &impl Fn(&mut BinaryReader) -> Result<T, BinaryError>,
) -> Result<TimedFrames<T>, BinaryError> {
    match group_type(reader)? {
        GroupType::Single => Ok(TimedFrames::Single {
            frame: read_frame(reader)?,
        }),
        GroupType::Group => {
            let frame_count = count(reader, "group frames")?;
            let endpoints = intervals(reader, frame_count)?;
            let mut frames = Vec::new();
            for interval_seconds in endpoints {
                frames.push(TimedFrame {
                    interval_seconds,
                    frame: read_frame(reader)?,
                });
            }
            Ok(TimedFrames::Group { frames })
        }
    }
}

/// `TimedFrames` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TimedFrames<T> {
    Single { frame: T },
    Group { frames: Vec<TimedFrame<T>> },
}

/// `TimedFrame` list entry in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedFrame<T> {
    pub interval_seconds: f64,
    pub frame: T,
}

/// `expandPosition` in `formats/q12-model/common.ts`.
pub fn expand_position(position: Vec3Out, scale: Vec3Out, translate: Vec3Out) -> Vec3Out {
    Vec3Out {
        x: position.x * scale.x + translate.x,
        y: position.y * scale.y + translate.y,
        z: position.z * scale.z + translate.z,
    }
}

/// `PackedAliasVertex` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackedAliasVertex {
    pub position: [u8; 3],
    pub normal_index: u8,
}

/// `packedVertex` in `formats/q12-model/common.ts`.
pub fn packed_vertex(reader: &mut BinaryReader) -> Result<PackedAliasVertex, BinaryError> {
    Ok(PackedAliasVertex {
        position: [reader.u8()?, reader.u8()?, reader.u8()?],
        normal_index: reader.u8()?,
    })
}

/// `packedPosition` in `formats/q12-model/common.ts`.
pub fn packed_position(vertex: &PackedAliasVertex, scale: Vec3Out, translate: Vec3Out) -> Vec3Out {
    Vec3Out {
        x: (vertex.position[0] as f32 * scale.x + translate.x),
        y: (vertex.position[1] as f32 * scale.y + translate.y),
        z: (vertex.position[2] as f32 * scale.z + translate.z),
    }
}

/// `Bounds` in `contracts/scene.ts` (f64 staged; `BoundsOut` in
/// `quake-contracts` is f32 and would truncate `Math.hypot` hulls).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundsF64 {
    pub min: Vec3f64,
    pub max: Vec3f64,
}

fn widen(point: Vec3Out) -> Vec3f64 {
    Vec3f64 {
        x: point.x as f64,
        y: point.y as f64,
        z: point.z as f64,
    }
}

/// `boundsFromPoints` in `formats/q12-model/common.ts`.
pub fn bounds_from_points(points: &[Vec3f64]) -> Result<BoundsF64, String> {
    let first = points
        .first()
        .ok_or_else(|| "Cannot bound an empty model".to_string())?;
    let mut bounds = BoundsF64 {
        min: *first,
        max: *first,
    };
    for point in points {
        bounds.min.x = bounds.min.x.min(point.x);
        bounds.min.y = bounds.min.y.min(point.y);
        bounds.min.z = bounds.min.z.min(point.z);
        bounds.max.x = bounds.max.x.max(point.x);
        bounds.max.y = bounds.max.y.max(point.y);
        bounds.max.z = bounds.max.z.max(point.z);
    }
    Ok(bounds)
}

/// Point-bounds over widened vertex positions.
pub fn bounds_from_vertices(points: &[Vec3Out]) -> Result<BoundsF64, String> {
    let wide: Vec<Vec3f64> = points.iter().map(|p| widen(*p)).collect();
    bounds_from_points(&wide)
}

/// `unionBounds` in `formats/q12-model/common.ts`.
pub fn union_bounds(bounds: &[BoundsF64]) -> Result<BoundsF64, String> {
    if bounds.is_empty() {
        return Err("Cannot bound an empty model".to_string());
    }
    let points: Vec<Vec3f64> = bounds.iter().flat_map(|b| [b.min, b.max]).collect();
    bounds_from_points(&points)
}

/// `index` in `formats/q12-model/common.ts`.
pub fn index(
    reader: &mut BinaryReader,
    value: i64,
    limit: i64,
    label: &str,
) -> Result<i64, BinaryError> {
    if value < 0 || value >= limit {
        return Err(fail(
            reader,
            format!("{label} index {value} outside 0..{}", limit - 1),
        ));
    }
    Ok(value)
}

/// `at` in `formats/q12-model/common.ts`.
pub fn at<T: Clone>(values: &[T], offset: i64, label: &str) -> Result<T, String> {
    if offset < 0 || (offset as usize) >= values.len() {
        return Err(format!("Missing {label} {offset}"));
    }
    Ok(values[offset as usize].clone())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod extra_tests {
    use super::*;
    use quake_foundation::reader::BinaryReader;

    fn le_i32(value: i32) -> Vec<u8> {
        value.to_le_bytes().to_vec()
    }

    fn le_f32(value: f32) -> Vec<u8> {
        value.to_le_bytes().to_vec()
    }

    fn reader(bytes: &[u8]) -> BinaryReader<'_> {
        BinaryReader::with_source(bytes, "test")
    }

    #[test]
    fn count_and_version_checks() {
        let bytes = le_i32(3);
        assert_eq!(count(&mut reader(&bytes), "group frames").unwrap(), 3);
        let bytes = le_i32(0);
        let error = count(&mut reader(&bytes), "group frames").unwrap_err();
        assert!(error.message.contains("group frames 0 is below 1"));
        assert_eq!(error.offset, 4);
        let bytes = le_i32(5);
        assert_eq!(count_minimum(&mut reader(&bytes), "things", 2).unwrap(), 5);
        let bytes = le_i32(1);
        assert!(count_minimum(&mut reader(&bytes), "things", 2).is_err());
        let bytes = le_i32(8);
        assert!(version(&mut reader(&bytes), 8).is_ok());
        let bytes = le_i32(7);
        let error = version(&mut reader(&bytes), 8).unwrap_err();
        assert!(error.message.contains("version 7, expected 8"));
    }

    #[test]
    fn vector_reads_finite_floats() {
        let mut bytes = Vec::new();
        for component in [1.5f32, -2.5, 3.25] {
            bytes.extend_from_slice(&le_f32(component));
        }
        let value = vector(&mut reader(&bytes)).unwrap();
        assert_eq!((value.x, value.y, value.z), (1.5, -2.5, 3.25));
        let mut bad = Vec::new();
        for component in [1.0f32, f32::NAN, 0.0] {
            bad.extend_from_slice(&le_f32(component));
        }
        assert!(vector(&mut reader(&bad)).is_err());
    }

    #[test]
    fn sync_and_group_type_dispatch() {
        for (raw, expected) in [(0, SyncType::Synchronized), (1, SyncType::Random)] {
            let bytes = le_i32(raw);
            assert_eq!(sync_type(&mut reader(&bytes)).unwrap(), expected);
        }
        let bytes = le_i32(2);
        assert!(sync_type(&mut reader(&bytes)).is_err());
        for (raw, expected) in [(0, GroupType::Single), (1, GroupType::Group)] {
            let bytes = le_i32(raw);
            assert_eq!(group_type(&mut reader(&bytes)).unwrap(), expected);
        }
        let bytes = le_i32(2);
        assert!(group_type(&mut reader(&bytes)).is_err());
    }

    #[test]
    fn intervals_require_positive_endpoints() {
        let mut bytes = Vec::new();
        for endpoint in [0.1f32, 0.2, 0.3] {
            bytes.extend_from_slice(&le_f32(endpoint));
        }
        let values = intervals(&mut reader(&bytes), 3).unwrap();
        assert_eq!(values.len(), 3);
        assert!((values[0] - 0.1f64).abs() < 1e-6);
        let mut bad = Vec::new();
        bad.extend_from_slice(&le_f32(0.1));
        bad.extend_from_slice(&le_f32(0.0));
        assert!(intervals(&mut reader(&bad), 2).is_err());
        let mut short = Vec::new();
        short.extend_from_slice(&le_f32(0.1));
        assert!(intervals(&mut reader(&short), 2).is_err());
    }

    #[test]
    fn read_timed_single_and_group() {
        let mut bytes = le_i32(0);
        bytes.push(42);
        let single = read_timed(&mut reader(&bytes), &|reader: &mut BinaryReader| reader.u8()).unwrap();
        assert!(matches!(single, TimedFrames::Single { frame: 42 }));
        let mut bytes = le_i32(1);
        bytes.extend_from_slice(&le_i32(2));
        for endpoint in [0.1f32, 0.2] {
            bytes.extend_from_slice(&le_f32(endpoint));
        }
        bytes.extend_from_slice(&[7, 9]);
        let group = read_timed(&mut reader(&bytes), &|reader: &mut BinaryReader| reader.u8()).unwrap();
        match group {
            TimedFrames::Group { frames } => {
                assert_eq!(frames.len(), 2);
                assert_eq!(frames[0].frame, 7);
                assert_eq!(frames[1].frame, 9);
            }
            TimedFrames::Single { .. } => panic!("expected group"),
        }
    }

    #[test]
    fn expand_and_packed_positions() {
        let position = Vec3Out { x: 10.0, y: 20.0, z: 30.0 };
        let scale = Vec3Out { x: 0.5, y: 2.0, z: 1.0 };
        let translate = Vec3Out { x: 1.0, y: -1.0, z: 0.5 };
        let expanded = expand_position(position, scale, translate);
        assert_eq!((expanded.x, expanded.y, expanded.z), (6.0, 39.0, 30.5));
        let vertex = packed_vertex(&mut reader(&[10, 20, 30, 5])).unwrap();
        assert_eq!(vertex.position, [10, 20, 30]);
        assert_eq!(vertex.normal_index, 5);
        let at = packed_position(&vertex, scale, translate);
        assert_eq!((at.x, at.y, at.z), (6.0, 39.0, 30.5));
    }

    #[test]
    fn bounds_helpers_cover_points() {
        assert_eq!(bounds_from_points(&[]).unwrap_err(), "Cannot bound an empty model");
        assert_eq!(union_bounds(&[]).unwrap_err(), "Cannot bound an empty model");
        let points = [
            Vec3f64 { x: 1.0, y: 5.0, z: -2.0 },
            Vec3f64 { x: -3.0, y: 0.0, z: 4.0 },
        ];
        let bounds = bounds_from_points(&points).unwrap();
        assert_eq!((bounds.min.x, bounds.min.y, bounds.min.z), (-3.0, 0.0, -2.0));
        assert_eq!((bounds.max.x, bounds.max.y, bounds.max.z), (1.0, 5.0, 4.0));
        let vertices = [
            Vec3Out { x: 2.0, y: 1.0, z: -1.0 },
            Vec3Out { x: -4.0, y: 3.0, z: 1.0 },
        ];
        let from_vertices = bounds_from_vertices(&vertices).unwrap();
        assert_eq!((from_vertices.min.x, from_vertices.max.x), (-4.0, 2.0));
        let union = union_bounds(&[bounds, from_vertices]).unwrap();
        assert_eq!((union.min.x, union.max.y), (-4.0, 5.0));
    }

    #[test]
    fn index_and_at_bounds() {
        let bytes = le_i32(0);
        assert_eq!(index(&mut reader(&bytes), 1, 4, "texture").unwrap(), 1);
        let bytes = le_i32(0);
        let error = index(&mut reader(&bytes), 4, 4, "texture").unwrap_err();
        assert!(error.message.contains("texture index 4 outside 0..3"));
        let bytes = le_i32(0);
        assert!(index(&mut reader(&bytes), -1, 4, "texture").is_err());
        assert_eq!(at(&[10, 20], 1, "frame").unwrap(), 20);
        assert!(at(&[10, 20], 2, "frame").is_err());
    }
}
