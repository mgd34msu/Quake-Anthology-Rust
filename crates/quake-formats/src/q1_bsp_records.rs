// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 BSP lump records.
//! Port of `src/formats/q1-map/records.ts` (`readPlanes`,
//! `readNodes`, `readClipnodes`, `readLeaves`, `readEdges`,
//! `readFaces`, `readTextureInfo`, `readModels`): binary lump
//! decoding adapted from the reference port and Ironwail
//! `gl_model.c`. GPL-2.0-or-later.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: Vec3,
    pub distance: f32,
}

/// Q1 BSP record format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1BspFormat {
    Bsp29,
    Bsp2,
    TwoPsb,
}

/// One encoded record stride.
#[derive(Clone, Debug)]
pub struct LumpReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> LumpReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn remaining(&self) -> usize {
        self.len() - self.offset
    }

    pub fn i32(&mut self) -> i32 {
        let value = i32::from_le_bytes(self.bytes[self.offset..self.offset + 4].try_into().unwrap());
        self.offset += 4;
        value
    }

    pub fn u32(&mut self) -> u32 {
        let value = u32::from_le_bytes(self.bytes[self.offset..self.offset + 4].try_into().unwrap());
        self.offset += 4;
        value
    }

    pub fn u16(&mut self) -> u16 {
        let value = u16::from_le_bytes(self.bytes[self.offset..self.offset + 2].try_into().unwrap());
        self.offset += 2;
        value
    }

    pub fn i16(&mut self) -> i16 {
        let value = i16::from_le_bytes(self.bytes[self.offset..self.offset + 2].try_into().unwrap());
        self.offset += 2;
        value
    }

    pub fn u8(&mut self) -> u8 {
        let value = self.bytes[self.offset];
        self.offset += 1;
        value
    }

    pub fn f32(&mut self) -> f32 {
        let value = f32::from_le_bytes(self.bytes[self.offset..self.offset + 4].try_into().unwrap());
        self.offset += 4;
        value
    }

    pub fn vec3(&mut self) -> Vec3 {
        Vec3 {
            x: self.f32(),
            y: self.f32(),
            z: self.f32(),
        }
    }

    pub fn vec4(&mut self) -> Vec4 {
        Vec4 {
            x: self.f32(),
            y: self.f32(),
            z: self.f32(),
            w: self.f32(),
        }
    }

    pub fn bounds(&mut self, floats: bool) -> Bounds {
        let read = |reader: &mut Self| {
            if floats {
                reader.vec3()
            } else {
                Vec3 {
                    x: reader.i16() as f32,
                    y: reader.i16() as f32,
                    z: reader.i16() as f32,
                }
            }
        };
        Bounds {
            min: read(self),
            max: read(self),
        }
    }

}

/// Index range (first, count).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexRange {
    pub first: i32,
    pub count: i32,
}

pub fn check_index(value: i64, count: usize) -> Result<(), String> {
    if value < 0 || value as usize >= count {
        return Err(format!("index {value} outside {count} records"));
    }
    Ok(())
}

pub fn check_range(first: i64, count: i64, total: usize) -> Result<(), String> {
    if first < 0 || count < 0 || first as usize > total.saturating_sub(count as usize) {
        return Err(format!("range {first}+{count} outside {total} records"));
    }
    Ok(())
}

pub fn optional_offset(value: i32) -> Option<i32> {
    if value == -1 || value == -1 {
        None
    } else {
        Some(value)
    }
}

fn records<T>(reader: &mut LumpReader<'_>, stride: usize, read: &mut dyn FnMut(&mut LumpReader<'_>) -> T) -> Vec<T> {
    let count = reader.len() / stride;
    (0..count).map(|_| read(reader)).collect()
}

/// `readPlanes`.
pub struct BspPlane {
    pub plane: Plane,
    pub plane_type: i32,
    pub signbits: i32,
}

/// `readPlanes`.
pub fn read_planes(reader: &mut LumpReader<'_>) -> Vec<BspPlane> {
    records(reader, 20, &mut |reader| {
        let normal = reader.vec3();
        let distance = reader.f32();
        let plane_type = reader.i32();
        let signbits = (if normal.x < 0.0 { 1 } else { 0 })
            | (if normal.y < 0.0 { 2 } else { 0 })
            | (if normal.z < 0.0 { 4 } else { 0 });
        BspPlane {
            plane: Plane {
                normal,
                distance,
            },
            plane_type,
            signbits,
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BspChild {
    Node { index: u32 },
    Leaf { index: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BspNode {
    pub plane: i32,
    pub children: [BspChild; 2],
    pub bounds: Bounds,
    pub faces: IndexRange,
}

fn node_child(reader: &mut LumpReader<'_>, format: Q1BspFormat, node_count: usize) -> BspChild {
    if format == Q1BspFormat::Bsp29 {
        let value = reader.u16() as u32;
        if value < node_count as u32 {
            BspChild::Node { index: value }
        } else {
            BspChild::Leaf {
                index: 65535 - value,
            }
        }
    } else {
        let value = reader.i32();
        if value >= 0 {
            BspChild::Node {
                index: value as u32,
            }
        } else {
            BspChild::Leaf {
                index: (-1 - value) as u32,
            }
        }
    }
}

/// `readNodes`.
pub fn read_nodes(reader: &mut LumpReader<'_>, format: Q1BspFormat) -> Vec<BspNode> {
    let stride = match format {
        Q1BspFormat::Bsp29 => 24,
        Q1BspFormat::TwoPsb => 32,
        Q1BspFormat::Bsp2 => 44,
    };
    let count = reader.len() / stride;
    records(reader, stride, &mut |reader| {
        let plane = reader.i32();
        let children = [
            node_child(reader, format, count),
            node_child(reader, format, count),
        ];
        let bounds = reader.bounds(format == Q1BspFormat::Bsp2);
        let faces = match format {
            Q1BspFormat::Bsp29 => IndexRange {
                first: reader.u16() as i32,
                count: reader.u16() as i32,
            },
            _ => IndexRange {
                first: reader.u32() as i32,
                count: reader.u32() as i32,
            },
        };
        BspNode {
            plane,
            children,
            bounds,
            faces,
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ClipChild {
    ClipNode { index: u32 },
    Contents { value: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClipNode {
    pub plane: i32,
    pub children: [Q1ClipChild; 2],
}

fn clip_child(reader: &mut LumpReader<'_>, format: Q1BspFormat, count: usize) -> Q1ClipChild {
    let mut value = if format == Q1BspFormat::Bsp29 {
        reader.u16() as i32
    } else {
        reader.i32()
    };
    if format == Q1BspFormat::Bsp29 && value as usize >= count {
        value -= 65536;
    }
    if value < 0 {
        Q1ClipChild::Contents { value }
    } else {
        Q1ClipChild::ClipNode {
            index: value as u32,
        }
    }
}

/// `readClipnodes`.
pub fn read_clipnodes(reader: &mut LumpReader<'_>, format: Q1BspFormat) -> Vec<Q1ClipNode> {
    let stride = if format == Q1BspFormat::Bsp29 { 8 } else { 12 };
    let count = reader.len() / stride;
    records(reader, stride, &mut |reader| Q1ClipNode {
        plane: reader.i32(),
        children: [
            clip_child(reader, format, count),
            clip_child(reader, format, count),
        ],
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1Leaf {
    pub contents: i32,
    pub visibility_offset: Option<i32>,
    pub bounds: Bounds,
    pub faces: IndexRange,
    pub ambient_sound: [u8; 4],
}

/// `readLeaves`.
pub fn read_leaves(reader: &mut LumpReader<'_>, format: Q1BspFormat) -> Vec<Q1Leaf> {
    let stride = match format {
        Q1BspFormat::Bsp29 => 28,
        Q1BspFormat::TwoPsb => 32,
        Q1BspFormat::Bsp2 => 44,
    };
    records(reader, stride, &mut |reader| {
        let contents = reader.i32();
        let visibility_offset = optional_offset(reader.i32());
        let bounds = reader.bounds(format == Q1BspFormat::Bsp2);
        let faces = match format {
            Q1BspFormat::Bsp29 => IndexRange {
                first: reader.u16() as i32,
                count: reader.u16() as i32,
            },
            _ => IndexRange {
                first: reader.u32() as i32,
                count: reader.u32() as i32,
            },
        };
        Q1Leaf {
            contents,
            visibility_offset,
            bounds,
            faces,
            ambient_sound: [reader.u8(), reader.u8(), reader.u8(), reader.u8()],
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BspEdge {
    pub vertices: [u32; 2],
}

/// `readEdges`.
pub fn read_edges(reader: &mut LumpReader<'_>, format: Q1BspFormat) -> Vec<BspEdge> {
    let stride = if format == Q1BspFormat::Bsp29 { 4 } else { 8 };
    records(reader, stride, &mut |reader| {
        if format == Q1BspFormat::Bsp29 {
            BspEdge {
                vertices: [reader.u16() as u32, reader.u16() as u32],
            }
        } else {
            BspEdge {
                vertices: [reader.u32(), reader.u32()],
            }
        }
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BspFace {
    pub plane: u32,
    pub back: bool,
    pub edges: IndexRange,
    pub texture_info: u32,
    pub styles: [u8; 4],
    pub lighting_offset: Option<i32>,
}

/// `readFaces`.
pub fn read_faces(reader: &mut LumpReader<'_>, format: Q1BspFormat) -> Vec<BspFace> {
    let stride = if format == Q1BspFormat::Bsp29 { 20 } else { 28 };
    records(reader, stride, &mut |reader| {
        let plane = if format == Q1BspFormat::Bsp29 {
            reader.u16() as u32
        } else {
            reader.u32()
        };
        let side: u32 = if format == Q1BspFormat::Bsp29 {
            reader.u16() as u32
        } else {
            reader.u32()
        };
        let first = reader.i32();
        let count = if format == Q1BspFormat::Bsp29 {
            reader.u16() as i32
        } else {
            reader.u32() as i32
        };
        let texture_info = if format == Q1BspFormat::Bsp29 {
            reader.u16() as u32
        } else {
            reader.u32()
        };
        BspFace {
            plane,
            back: side == 1,
            edges: IndexRange { first, count },
            texture_info,
            styles: [reader.u8(), reader.u8(), reader.u8(), reader.u8()],
            lighting_offset: optional_offset(reader.i32()),
        }
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1TextureInfo {
    pub s: Vec4,
    pub t: Vec4,
    pub texture: i32,
    pub flags: i32,
}

/// `readTextureInfo`.
pub fn read_texture_info(reader: &mut LumpReader<'_>) -> Vec<Q1TextureInfo> {
    records(reader, 40, &mut |reader| {
        let s = reader.vec4();
        let t = reader.vec4();
        Q1TextureInfo {
            s,
            t,
            texture: reader.i32(),
            flags: reader.i32(),
        }
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1WorldModel {
    pub bounds: Bounds,
    pub origin: Vec3,
    pub headnodes: [i32; 4],
    pub visible_leaves: i32,
    pub faces: IndexRange,
}

/// `readModels`.
pub fn read_models(reader: &mut LumpReader<'_>) -> Vec<Q1WorldModel> {
    records(reader, 64, &mut |reader| {
        let bounds = reader.bounds(true);
        let origin = reader.vec3();
        let headnodes = [reader.i32(), reader.i32(), reader.i32(), reader.i32()];
        let visible_leaves = reader.i32();
        let faces = IndexRange {
            first: reader.i32(),
            count: reader.i32(),
        };
        Q1WorldModel {
            bounds,
            origin,
            headnodes,
            visible_leaves,
            faces,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_planes() {
        let mut data = Vec::new();
        data.extend_from_slice(&1.0f32.to_le_bytes());
        data.extend_from_slice(&0.0f32.to_le_bytes());
        data.extend_from_slice(&0.0f32.to_le_bytes());
        data.extend_from_slice(&64.0f32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes());
        let mut reader = LumpReader::new(&data);
        let planes = read_planes(&mut reader);
        assert_eq!(planes.len(), 1);
        assert_eq!(planes[0].signbits, 0);
    }

    #[test]
    fn checks_ranges() {
        assert!(check_index(1, 2).is_ok());
        assert!(check_index(5, 2).is_err());
    }
}
