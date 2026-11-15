// SPDX-License-Identifier: GPL-2.0-or-later
//! MD3 LOD registration order from Q3 renderer/tr_model.c.
//! Port of `src/formats/q3-model/lod.ts`.

use crate::md3::{parse_md3, Md3Model};
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `Md3LodSlot` in `formats/q3-model/lod.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Md3LodSlot {
    Missing { path: String },
    Loaded { path: String, model: Md3Model },
    Invalid { path: String, error: String },
    Alias { path: String, source_slot: i64 },
}

/// `Md3LodModel` in `formats/q3-model/lod.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3LodModel {
    pub path: String,
    pub slots: [Md3LodSlot; 3],
    pub load_order: Vec<i64>,
    pub num_lods: i64,
    pub byte_length: i64,
}

/// `md3LodPaths` in `formats/q3-model/lod.ts`.
pub fn md3_lod_paths(path: &str) -> [String; 3] {
    let stem = match path.rfind('.') {
        Some(dot) => &path[..dot],
        None => path,
    };
    [
        path.to_string(),
        format!("{stem}_1.md3"),
        format!("{stem}_2.md3"),
    ]
}

/// `loadMd3Lods` in `formats/q3-model/lod.ts` with a synchronous reader.
/// `RangeError` cases surface as `Err`.
pub fn load_md3_lods(
    path: &str,
    read: &mut impl FnMut(&str) -> Option<Vec<u8>>,
) -> Result<Option<Md3LodModel>, String> {
    let paths = md3_lod_paths(path);
    let mut slots: [Md3LodSlot; 3] = [
        Md3LodSlot::Missing {
            path: paths[0].clone(),
        },
        Md3LodSlot::Missing {
            path: paths[1].clone(),
        },
        Md3LodSlot::Missing {
            path: paths[2].clone(),
        },
    ];
    let mut load_order: Vec<i64> = Vec::new();
    let mut num_lods: i64 = 0;
    let mut byte_length: i64 = 0;
    for lod in (0..=2).rev() {
        let filename = &paths[lod as usize];
        let bytes = match read(filename) {
            Some(bytes) => bytes,
            None => continue,
        };
        load_order.push(lod);
        let magic = BinaryReader::with_source(&bytes, filename).u32();
        match magic {
            Ok(0x3350_4449_u32) => {}
            Ok(_) => return Ok(None),
            Err(e) => {
                if lod == 0 {
                    return Ok(None);
                }
                slots[lod as usize] = Md3LodSlot::Invalid {
                    path: filename.clone(),
                    error: e.message.clone(),
                };
                if num_lods == 0 {
                    return Ok(None);
                }
                for lower in (0..=lod - 1).rev() {
                    slots[lower as usize] = Md3LodSlot::Alias {
                        path: paths[lower as usize].clone(),
                        source_slot: lower + 1,
                    };
                    num_lods += 1;
                }
                break;
            }
        }
        match parse_md3(&bytes, filename) {
            Ok(decoded) => {
                byte_length += decoded.byte_length;
                num_lods += 1;
                slots[lod as usize] = Md3LodSlot::Loaded {
                    path: filename.clone(),
                    model: Md3Model {
                        name: decoded.name,
                        flags: decoded.flags,
                        skin_count: decoded.skin_count,
                        frames: decoded.frames,
                        tags: decoded.tags,
                        surfaces: decoded.surfaces,
                    },
                };
            }
            Err(e) => {
                if lod == 0 {
                    return Ok(None);
                }
                slots[lod as usize] = Md3LodSlot::Invalid {
                    path: filename.clone(),
                    error: e.message.clone(),
                };
                if num_lods == 0 {
                    return Ok(None);
                }
                for lower in (0..=lod - 1).rev() {
                    slots[lower as usize] = Md3LodSlot::Alias {
                        path: paths[lower as usize].clone(),
                        source_slot: lower + 1,
                    };
                    num_lods += 1;
                }
                break;
            }
        }
    }
    if num_lods == 0 {
        return Ok(None);
    }
    Ok(Some(Md3LodModel {
        path: path.to_string(),
        slots,
        load_order,
        num_lods,
        byte_length,
    }))
}

/// `md3AtLod` in `formats/q3-model/lod.ts`.
pub fn md3_at_lod(model: &Md3LodModel, lod: i64) -> Result<Option<&Md3Model>, String> {
    if lod < 0 || lod > 2 {
        return Err("MD3 LOD must be 0..2".to_string());
    }
    let slot = &model.slots[lod as usize];
    match slot {
        Md3LodSlot::Loaded { model, .. } => Ok(Some(model)),
        Md3LodSlot::Alias { source_slot, .. } => md3_at_lod(model, *source_slot),
        Md3LodSlot::Missing { .. } | Md3LodSlot::Invalid { .. } => Ok(None),
    }
}

#[cfg(test)]
mod tests;
