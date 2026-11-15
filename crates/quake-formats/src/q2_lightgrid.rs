// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 BSPX lightgrid octree.
//! Port of `src/formats/q2-map/bspx.ts` (`readQ2Lightgrid`,
//! `lookupQ2Lightgrid`).

use quake_contracts::math::Vec3;
use quake_foundation::reader::BinaryReader;

/// A lightgrid octree child edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightgridChild {
    Occluded,
    Leaf { index: usize },
    Node { index: usize },
}

/// One octree node.
#[derive(Clone, Debug, PartialEq)]
pub struct LightgridNode {
    pub point: Vec3,
    pub children: [LightgridChild; 8],
}

/// One stored grid sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightgridSample {
    pub style: u8,
    pub rgb: Vec3,
}

/// One octree leaf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightgridLeaf {
    pub min: Vec3,
    pub size: Vec3,
    pub first_sample: usize,
    pub point_count: i64,
}

/// The parsed lightgrid octree.
#[derive(Clone, Debug, PartialEq)]
pub struct Lightgrid {
    pub spacing: Vec3,
    pub scale: Vec3,
    pub min: Vec3,
    pub size: Vec3,
    pub style_count: u8,
    pub root: LightgridChild,
    pub nodes: Vec<LightgridNode>,
    pub leaves: Vec<LightgridLeaf>,
    /// Every grid point has style_count entries; style 255 means no sample.
    pub samples: Vec<LightgridSample>,
}

const OCCLUDED_SAMPLE: LightgridSample = LightgridSample {
    style: 255,
    rgb: Vec3 { x: 255.0, y: 255.0, z: 255.0 },
};

fn read_child(reader: &mut BinaryReader<'_>) -> Result<LightgridChild, String> {
    let value = reader.u32().map_err(|e| e.to_string())?;
    if value & 0x4000_0000 != 0 {
        return Ok(LightgridChild::Occluded);
    }
    if value & 0x8000_0000 != 0 {
        return Ok(LightgridChild::Leaf {
            index: (value & 0x7fff_ffff) as usize,
        });
    }
    Ok(LightgridChild::Node { index: value as usize })
}

fn read_vector(reader: &mut BinaryReader<'_>) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: reader.f32().map_err(|e| e.to_string())?,
        y: reader.f32().map_err(|e| e.to_string())?,
        z: reader.f32().map_err(|e| e.to_string())?,
    })
}

fn read_integer_vector(reader: &mut BinaryReader<'_>) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: reader.i32().map_err(|e| e.to_string())? as f32,
        y: reader.i32().map_err(|e| e.to_string())? as f32,
        z: reader.i32().map_err(|e| e.to_string())? as f32,
    })
}

/// `readQ2Lightgrid`: parse a BSPX LIGHTGRID_OCTREE lump.
pub fn read_q2_lightgrid(bytes: &[u8]) -> Result<Lightgrid, String> {
    let mut reader = BinaryReader::new(bytes);
    let spacing = read_vector(&mut reader)?;
    if spacing.x <= 0.0 || spacing.y <= 0.0 || spacing.z <= 0.0 {
        return Err("lightgrid spacing must be positive".to_string());
    }
    let scale = Vec3 {
        x: 1.0 / spacing.x,
        y: 1.0 / spacing.y,
        z: 1.0 / spacing.z,
    };
    let size = read_integer_vector(&mut reader)?;
    let min = read_vector(&mut reader)?;
    let style_count = reader.u8().map_err(|e| e.to_string())?;
    if style_count < 1 || style_count > 4 {
        return Err("invalid lightgrid style count".to_string());
    }
    let root = read_child(&mut reader)?;
    let node_count = reader.u32().map_err(|e| e.to_string())? as usize;
    // Bounds-check the whole node span up front.
    let node_span = node_count
        .checked_mul(44)
        .ok_or("lightgrid node count overflow".to_string())?;
    reader.skip(node_span).map_err(|e| e.to_string())?;
    let mut reader = BinaryReader::new(bytes);
    reader.skip(45).map_err(|e| e.to_string())?;
    let mut nodes: Vec<LightgridNode> = Vec::new();
    for _ in 0..node_count {
        let point = read_integer_vector(&mut reader)?;
        let mut children = [LightgridChild::Occluded; 8];
        for slot in children.iter_mut() {
            *slot = read_child(&mut reader)?;
        }
        nodes.push(LightgridNode { point, children });
    }
    let leaf_count = reader.u32().map_err(|e| e.to_string())? as usize;
    if leaf_count > reader.remaining() / 24 {
        return Err("invalid lightgrid leaf count".to_string());
    }
    let mut leaves: Vec<LightgridLeaf> = Vec::new();
    let mut samples: Vec<LightgridSample> = Vec::new();
    for _ in 0..leaf_count {
        let leaf_min = read_integer_vector(&mut reader)?;
        let leaf_size = read_integer_vector(&mut reader)?;
        let point_count = (leaf_size.x as i64) * (leaf_size.y as i64) * (leaf_size.z as i64);
        if point_count < 0 || point_count as usize > reader.remaining() {
            return Err("invalid lightgrid point count".to_string());
        }
        let first_sample = samples.len();
        for _ in 0..point_count {
            let count = reader.u8().map_err(|e| e.to_string())?;
            if count != 255 && count > style_count {
                return Err("too many sample styles".to_string());
            }
            for style in 0..style_count {
                if count != 255 && style < count {
                    samples.push(LightgridSample {
                        style: reader.u8().map_err(|e| e.to_string())?,
                        rgb: Vec3 {
                            x: reader.u8().map_err(|e| e.to_string())? as f32,
                            y: reader.u8().map_err(|e| e.to_string())? as f32,
                            z: reader.u8().map_err(|e| e.to_string())? as f32,
                        },
                    });
                } else {
                    samples.push(OCCLUDED_SAMPLE);
                }
            }
        }
        leaves.push(LightgridLeaf {
            min: leaf_min,
            size: leaf_size,
            first_sample,
            point_count,
        });
    }
    // Cycle detection runs even for leafless grids.
    let mut pending: Vec<LightgridChild> = vec![root];
    let mut visited: Vec<bool> = vec![false; nodes.len()];
    while let Some(next) = pending.pop() {
        match next {
            LightgridChild::Occluded => continue,
            LightgridChild::Leaf { index } => {
                if !leaves.is_empty() && index >= leaves.len() {
                    return Err("invalid lightgrid leaf reference".to_string());
                }
                continue;
            }
            LightgridChild::Node { index } => {
                let Some(node) = nodes.get(index) else {
                    return Err("invalid or repeated lightgrid node".to_string());
                };
                if visited[index] {
                    return Err("invalid or repeated lightgrid node".to_string());
                }
                visited[index] = true;
                pending.extend(node.children.iter().copied());
            }
        }
    }
    Ok(Lightgrid {
        spacing,
        scale,
        min,
        size,
        style_count,
        root,
        nodes,
        leaves,
        samples,
    })
}

/// `lookupQ2Lightgrid`: walk the octree for an integer grid coordinate.
pub fn lookup_q2_lightgrid(grid: &Lightgrid, point: Vec3) -> Option<Vec<LightgridSample>> {
    if point.x.fract() != 0.0 || point.y.fract() != 0.0 || point.z.fract() != 0.0 {
        return None;
    }
    let mut next = grid.root;
    while let LightgridChild::Node { index } = next {
        let node = grid.nodes.get(index)?;
        let octant = (if point.x >= node.point.x { 4 } else { 0 })
            | (if point.y >= node.point.y { 2 } else { 0 })
            | (if point.z >= node.point.z { 1 } else { 0 });
        next = node.children[octant];
    }
    let LightgridChild::Leaf { index } = next else {
        return None;
    };
    let leaf = grid.leaves.get(index)?;
    let x = (point.x - leaf.min.x) as i64;
    let y = (point.y - leaf.min.y) as i64;
    let z = (point.z - leaf.min.z) as i64;
    let (size_x, size_y, size_z) = (leaf.size.x as i64, leaf.size.y as i64, leaf.size.z as i64);
    if x < 0 || y < 0 || z < 0 || x >= size_x || y >= size_y || z >= size_z {
        return None;
    }
    let first = (leaf.first_sample as i64 + (size_x * (size_y * z + y) + x) * grid.style_count as i64) as usize;
    grid.samples.get(first..first + grid.style_count as usize).map(|s| s.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_vector(bytes: &mut Vec<u8>, value: [f32; 3]) {
        for component in value {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
    }

    fn write_int_vector(bytes: &mut Vec<u8>, value: [i32; 3]) {
        for component in value {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
    }

    #[test]
    fn round_trips_leaf_grid() {
        let mut bytes = Vec::new();
        write_vector(&mut bytes, [32.0, 32.0, 32.0]);
        write_int_vector(&mut bytes, [2, 2, 2]);
        write_vector(&mut bytes, [0.0, 0.0, 0.0]);
        bytes.push(1); // styleCount
        bytes.extend_from_slice(&0x8000_0000u32.to_le_bytes()); // root: leaf 0
        bytes.extend_from_slice(&0u32.to_le_bytes()); // nodeCount
        bytes.extend_from_slice(&1u32.to_le_bytes()); // leafCount
        write_int_vector(&mut bytes, [0, 0, 0]);
        write_int_vector(&mut bytes, [2, 2, 2]);
        for _ in 0..8 {
            bytes.push(255); // occluded point
        }
        let grid = read_q2_lightgrid(&bytes).unwrap();
        assert_eq!(grid.style_count, 1);
        assert_eq!(grid.leaves.len(), 1);
        assert_eq!(grid.samples.len(), 8);
        let samples = lookup_q2_lightgrid(&grid, Vec3 { x: 1.0, y: 1.0, z: 1.0 }).unwrap();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].style, 255);
    }

    #[test]
    fn rejects_bad_spacing_and_styles() {
        let mut bytes = Vec::new();
        write_vector(&mut bytes, [0.0, 32.0, 32.0]);
        assert_eq!(read_q2_lightgrid(&bytes).unwrap_err(), "lightgrid spacing must be positive");
    }

    #[test]
    fn records_styles_per_point() {
        let mut bytes = Vec::new();
        write_vector(&mut bytes, [32.0, 32.0, 32.0]);
        write_int_vector(&mut bytes, [1, 1, 1]);
        write_vector(&mut bytes, [0.0, 0.0, 0.0]);
        bytes.push(2); // styleCount
        bytes.extend_from_slice(&0x8000_0000u32.to_le_bytes()); // root: leaf 0
        bytes.extend_from_slice(&0u32.to_le_bytes()); // nodeCount
        bytes.extend_from_slice(&1u32.to_le_bytes()); // leafCount
        write_int_vector(&mut bytes, [0, 0, 0]);
        write_int_vector(&mut bytes, [1, 1, 1]);
        bytes.push(2); // count 2 styles
        bytes.push(0); // style 0
        bytes.extend_from_slice(&[10, 20, 30]);
        bytes.push(1); // style 1
        bytes.extend_from_slice(&[40, 50, 60]);
        let grid = read_q2_lightgrid(&bytes).unwrap();
        assert_eq!(grid.samples.len(), 2);
        let samples = lookup_q2_lightgrid(&grid, Vec3 { x: 0.0, y: 0.0, z: 0.0 }).unwrap();
        assert_eq!(samples[0].rgb, Vec3 { x: 10.0, y: 20.0, z: 30.0 });
        assert_eq!(samples[1].style, 1);
    }

    #[test]
    fn lookup_rejects_non_integer_points() {
        let mut bytes = Vec::new();
        write_vector(&mut bytes, [32.0, 32.0, 32.0]);
        write_int_vector(&mut bytes, [1, 1, 1]);
        write_vector(&mut bytes, [0.0, 0.0, 0.0]);
        bytes.push(1);
        bytes.extend_from_slice(&0x4000_0000u32.to_le_bytes()); // root: occluded
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        let grid = read_q2_lightgrid(&bytes).unwrap();
        assert!(lookup_q2_lightgrid(&grid, Vec3 { x: 0.5, y: 0.0, z: 0.0 }).is_none());
        assert!(lookup_q2_lightgrid(&grid, Vec3 { x: 0.0, y: 0.0, z: 0.0 }).is_none());
    }
}
