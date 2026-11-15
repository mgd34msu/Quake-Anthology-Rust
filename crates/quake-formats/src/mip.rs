// SPDX-License-Identifier: GPL-2.0-or-later
//! RGBA resample + mipmaps (port of `src/formats/images/mip.ts`, from
//! Q1/Q2 GL_ResampleTexture, GL_MipMap and Q3 R_MipMap2).

/// RGBA8 image level (`ImageLevel` in `contracts/render.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Resample profile in `formats/images/mip.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResampleProfile {
    Q1,
    Q2,
    Q3,
}

/// Mip profile in `formats/images/mip.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MipProfile {
    Box,
    Q3Weighted,
}

fn image_bytes(image: &RgbaImage) -> Result<&[u8], String> {
    if image.width == 0 || image.height == 0 || image.pixels.len() != image.width * image.height * 4
    {
        return Err("Expected a complete RGBA8 image".to_string());
    }
    Ok(&image.pixels)
}

/// `resampleImage` in `formats/images/mip.ts`. Error kind: RangeError.
pub fn resample_image(
    input: &RgbaImage,
    width: usize,
    height: usize,
    profile: ResampleProfile,
) -> Result<RgbaImage, String> {
    let bytes = image_bytes(input)?;
    if width == 0 || height == 0 || width * height * 4 > 0x7fff_ffff {
        return Err("Invalid resampled dimensions".to_string());
    }
    let mut pixels = vec![0u8; width * height * 4];
    let step = ((input.width as u64) * 65536) / (width as u64);
    let input_width = input.width;
    let input_height = input.height;
    for y in 0..height {
        for x in 0..width {
            if profile == ResampleProfile::Q1 {
                let sx = (input_width - 1).min(((step / 2 + x as u64 * step) >> 16) as usize);
                let sy = (y * input_height) / height;
                let out = (y * width + x) * 4;
                let source = (sy * input_width + sx) * 4;
                pixels[out] = bytes[source];
                pixels[out + 1] = bytes[source + 1];
                pixels[out + 2] = bytes[source + 2];
                pixels[out + 3] = bytes[source + 3];
            } else {
                let x1 = ((step / 4 + x as u64 * step) >> 16) as usize;
                let x2 = ((3 * (step / 4) + x as u64 * step) >> 16) as usize;
                let y1 = ((y as f64 + 0.25) * input_height as f64 / height as f64).floor() as usize;
                let y2 = ((y as f64 + 0.75) * input_height as f64 / height as f64).floor() as usize;
                let out = (y * width + x) * 4;
                let s11 = (y1 * input_width + x1) * 4;
                let s12 = (y1 * input_width + x2) * 4;
                let s21 = (y2 * input_width + x1) * 4;
                let s22 = (y2 * input_width + x2) * 4;
                for c in 0..4 {
                    pixels[out + c] = ((bytes[s11 + c] as u32
                        + bytes[s12 + c] as u32
                        + bytes[s21 + c] as u32
                        + bytes[s22 + c] as u32)
                        >> 2) as u8;
                }
            }
        }
    }
    Ok(RgbaImage {
        width,
        height,
        pixels,
    })
}

/// `mipImage` in `formats/images/mip.ts`. Error kind: RangeError.
pub fn mip_image(input: &RgbaImage, profile: MipProfile) -> Result<RgbaImage, String> {
    let bytes = image_bytes(input)?;
    let width = (input.width >> 1).max(1);
    let height = (input.height >> 1).max(1);
    if input.width == 1 && input.height == 1 {
        return Ok(RgbaImage {
            width,
            height,
            pixels: bytes.to_vec(),
        });
    }
    if profile == MipProfile::Q3Weighted {
        if (input.width & (input.width - 1)) != 0 || (input.height & (input.height - 1)) != 0 {
            return Err("Q3 weighted mipmaps require power-of-two dimensions".to_string());
        }
        // R_MipMap2's one-dimensional tail has no temporary pixels to copy back.
        if input.width == 1 || input.height == 1 {
            return Ok(RgbaImage {
                width,
                height,
                pixels: bytes[..width * height * 4].to_vec(),
            });
        }
    }
    let mut pixels = vec![0u8; width * height * 4];
    let input_width = input.width;
    let input_height = input.height;
    if profile == MipProfile::Q3Weighted {
        let wrap_x = input_width - 1;
        let wrap_y = input_height - 1;
        for y in 0..height {
            for x in 0..width {
                let out = (y * width + x) * 4;
                for c in 0..4 {
                    let mut value = 0u32;
                    for dy in -1i64..=2 {
                        for dx in -1i64..=2 {
                            let weight = if dy == -1 || dy == 2 { 1u32 } else { 2 };
                            let weight = weight * if dx == -1 || dx == 2 { 1 } else { 2 };
                            let source = (((y as i64 * 2 + dy) & wrap_y as i64) as usize
                                * input_width
                                + ((x as i64 * 2 + dx) & wrap_x as i64) as usize)
                                * 4
                                + c;
                            value += weight * bytes[source] as u32;
                        }
                    }
                    pixels[out + c] = (value / 36) as u8;
                }
            }
        }
    } else {
        for y in 0..height {
            let row1 = y * 2 * input_width * 4;
            let row2 = ((y * 2 + 1).min(input_height - 1)) * input_width * 4;
            let out_row = y * width * 4;
            for x in 0..width {
                let out = out_row + x * 4;
                let s1 = row1 + x * 8;
                let s2 = row2 + x * 8;
                let step = if x * 2 + 1 < input_width { 4 } else { 0 };
                for c in 0..4 {
                    pixels[out + c] = ((bytes[s1 + c] as u32
                        + bytes[s1 + step + c] as u32
                        + bytes[s2 + c] as u32
                        + bytes[s2 + step + c] as u32)
                        >> 2) as u8;
                }
            }
        }
    }
    Ok(RgbaImage {
        width,
        height,
        pixels,
    })
}

/// `generateMipChain` in `formats/images/mip.ts`. Error kind: RangeError.
pub fn generate_mip_chain(
    input: &RgbaImage,
    profile: MipProfile,
) -> Result<Vec<RgbaImage>, String> {
    let mut levels = vec![input.clone()];
    let mut level = input.clone();
    while level.width > 1 || level.height > 1 {
        level = mip_image(&level, profile)?;
        levels.push(level.clone());
    }
    Ok(levels)
}

#[cfg(test)]
mod tests;
