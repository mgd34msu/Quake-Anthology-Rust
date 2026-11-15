// SPDX-License-Identifier: GPL-2.0-or-later
//! SPR/SP2 sprites (port of `formats/q12-model/sprite.ts`).
use crate::q12_common::*;
use quake_core::math::Vec3Out;
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `SpriteFrame` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SpriteFrame {
    pub width: i64,
    pub height: i64,
    pub origin_x: i64,
    pub origin_y: i64,
    pub pixels: Vec<u8>,
}

/// `Q1SpriteModel` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SpriteModel {
    pub bounds: BoundsF64,
    pub orientation: i64,
    pub max_width: i64,
    pub max_height: i64,
    pub bounding_radius: f64,
    pub sync: SyncType,
    pub beam_length: f64,
    pub frames: Vec<TimedFrames<SpriteFrame>>,
}

/// `Q2SpriteModel` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpriteModel {
    pub bounds: BoundsF64,
    pub frames: Vec<Q2SpriteFrame>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpriteFrame {
    pub width: i64,
    pub height: i64,
    pub origin_x: i64,
    pub origin_y: i64,
    pub image: String,
}

fn sprite_frame(reader: &mut BinaryReader) -> Result<SpriteFrame, BinaryError> {
    let origin_x = reader.i32()? as i64;
    let origin_y = reader.i32()? as i64;
    let width = count(reader, "sprite width")?;
    let height = count(reader, "sprite height")?;
    if width * height < 0 {
        return Err(fail(reader, "sprite pixels exceed input"));
    }
    Ok(SpriteFrame {
        origin_x,
        origin_y,
        width,
        height,
        pixels: reader.bytes((width * height) as usize)?.to_vec(),
    })
}

/// `parseSpr` in `formats/q12-model/sprite.ts`.
pub fn parse_spr(data: &[u8], source: &str) -> Result<Q1SpriteModel, BinaryError> {
    let mut reader = BinaryReader::with_source(data, source);
    reader.expect_magic("IDSP")?;
    version(&mut reader, 1)?;
    let type_ = {
        let value = reader.i32()?;
        match value {
            0 | 1 | 2 | 3 | 4 => value as i64,
            _ => return Err(fail(&reader, format!("invalid sprite orientation {value}"))),
        }
    };
    let bounding_radius = reader.finite_f32()? as f64;
    let max_width = count(&mut reader, "sprite maximum width")?;
    let max_height = count(&mut reader, "sprite maximum height")?;
    let frame_count = count(&mut reader, "sprite frames")?;
    let beam_length = reader.finite_f32()? as f64;
    let sync = sync_type(&mut reader)?;
    if bounding_radius < 0.0 {
        return Err(fail(&reader, "negative sprite radius"));
    }
    if (reader.remaining() as i64) < frame_count * 21 {
        return Err(fail(&reader, "sprite frames exceed input"));
    }
    let mut frames = Vec::new();
    for _ in 0..frame_count {
        frames.push(read_timed(&mut reader, &|r: &mut BinaryReader| {
            sprite_frame(r)
        })?);
    }
    Ok(Q1SpriteModel {
        bounds: BoundsF64 {
            min: crate::quaternion::Vec3f64 {
                x: -max_width as f64 / 2.0,
                y: -max_width as f64 / 2.0,
                z: -max_height as f64 / 2.0,
            },
            max: crate::quaternion::Vec3f64 {
                x: max_width as f64 / 2.0,
                y: max_width as f64 / 2.0,
                z: max_height as f64 / 2.0,
            },
        },
        orientation: type_,
        bounding_radius,
        max_width,
        max_height,
        beam_length,
        sync,
        frames,
    })
}

/// `parseSp2` in `formats/q12-model/sprite.ts`.
pub fn parse_sp2(data: &[u8], source: &str) -> Result<Q2SpriteModel, BinaryError> {
    let mut reader = BinaryReader::with_source(data, source);
    reader.expect_magic("IDS2")?;
    version(&mut reader, 2)?;
    let frame_count = count(&mut reader, "sprite frames")?;
    if (reader.remaining() as i64) < frame_count * 80 {
        return Err(fail(&reader, "sprite frames exceed input"));
    }
    let mut frames = Vec::new();
    for _ in 0..frame_count {
        let width = count(&mut reader, "sprite width")?;
        let height = count(&mut reader, "sprite height")?;
        let origin_x = reader.i32()? as i64;
        let origin_y = reader.i32()? as i64;
        let image = reader.fixed_byte_string(64)?;
        frames.push(Q2SpriteFrame {
            width,
            height,
            origin_x,
            origin_y,
            image,
        });
    }
    let hulls: Vec<crate::q12_common::BoundsF64> = frames
        .iter()
        .map(|f| {
            let right = (f.origin_x as f64)
                .abs()
                .max(((f.width - f.origin_x) as f64).abs());
            let up = (f.origin_y as f64)
                .abs()
                .max(((f.height - f.origin_y) as f64).abs());
            let radius = right.hypot(up);
            crate::q12_common::BoundsF64 {
                min: crate::quaternion::Vec3f64 {
                    x: -radius,
                    y: -radius,
                    z: -radius,
                },
                max: crate::quaternion::Vec3f64 {
                    x: radius,
                    y: radius,
                    z: radius,
                },
            }
        })
        .collect();
    let bounds = union_bounds(&hulls).map_err(|e| fail(&reader, e))?;
    Ok(Q2SpriteModel { bounds, frames })
}

#[cfg(test)]
mod tests;
