// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 VID_SetPalette/Check_Gamma and Q2 GL_Upload8/GL_InitImages adapted
//! palette helpers, plus the Q3 output-gamma wrapper.
//! Port of `src/formats/images/palette.ts` and `src/render/output-gamma.ts`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaletteTransparency {
    Opaque,
    PaletteIndex { index: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageLevel {
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IndexedImage {
    pub levels: Vec<ImageLevel>,
    pub pixels: Vec<Vec<u8>>,
    pub palette: Vec<u8>,
    pub transparency: PaletteTransparency,
    pub fullbright: Option<(u8, u8)>,
    pub translation: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaletteLayer {
    Combined,
    Ordinary,
    Fullbright,
}

fn range_error(message: &'static str) -> PaletteError {
    PaletteError::Range { message }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaletteError {
    Range { message: &'static str },
}

pub fn decode_palette(bytes: &[u8]) -> Result<Vec<u8>, PaletteError> {
    if bytes.len() != 768 {
        return Err(range_error("A Quake palette requires 256 RGB entries"));
    }
    Ok(bytes.to_vec())
}

pub fn decode_q1_colormap(bytes: &[u8]) -> Result<(Vec<u8>, (u16, u8)), PaletteError> {
    if bytes.len() < 16385 {
        return Err(range_error(
            "Q1 colormap requires 64 lighting rows and a fullbright count",
        ));
    }
    let levels = bytes[..16384].to_vec();
    let count = bytes[16384];
    Ok((levels, (256u16 - count as u16, 255)))
}

pub fn indexed_image(
    levels: &[(usize, usize, Vec<u8>)],
    palette: &[u8],
    transparency: PaletteTransparency,
    fullbright: Option<(u8, u8)>,
    translation: Option<&[u8]>,
) -> Result<IndexedImage, PaletteError> {
    if palette.len() != 768 {
        return Err(range_error("A Quake palette requires 256 RGB entries"));
    }
    if let Some(translation) = translation {
        if translation.len() != 256 {
            return Err(range_error("Palette translation requires 256 entries"));
        }
    }
    for (width, height, pixels) in levels {
        if *width == 0 || *height == 0 || pixels.len() != *width * *height {
            return Err(range_error(
                "Indexed image dimensions do not match its indices",
            ));
        }
    }
    Ok(IndexedImage {
        levels: levels
            .iter()
            .map(|(width, height, _)| ImageLevel {
                width: *width,
                height: *height,
            })
            .collect(),
        pixels: levels.iter().map(|(_, _, pixels)| pixels.clone()).collect(),
        palette: palette.to_vec(),
        transparency,
        fullbright,
        translation: translation.map(|t| t.to_vec()),
    })
}

pub fn q1_player_translation(top_color: i64, bottom_color: i64) -> Result<Vec<u8>, PaletteError> {
    if !(0..=13).contains(&top_color) || !(0..=13).contains(&bottom_color) {
        return Err(range_error("Q1 player colors must be in 0..13"));
    }
    let mut translation = (0u32..256).map(|index| index as u8).collect::<Vec<u8>>();
    for index in 0..16 {
        let top = top_color * 16;
        let bottom = bottom_color * 16;
        translation[16 + index] = if top < 128 {
            (top + index as i64) as u8
        } else {
            (top + 15 - index as i64) as u8
        };
        translation[96 + index] = if bottom < 128 {
            (bottom + index as i64) as u8
        } else {
            (bottom + 15 - index as i64) as u8
        };
    }
    Ok(translation)
}

pub fn expand_indexed_image(
    image: &IndexedImage,
    level: usize,
    layer: PaletteLayer,
) -> Result<(usize, usize, Vec<u8>), PaletteError> {
    let indexed = image
        .pixels
        .get(level)
        .ok_or(range_error("Missing image mip"))?;
    let colors = &image.palette;
    let mut pixels = vec![0u8; indexed.len() * 4];
    if indexed.is_empty() && image.levels[level].width > 0 && image.levels[level].height > 0 {
        return Err(range_error(
            "Indexed image dimensions do not match its indices",
        ));
    }
    for (offset, &original) in indexed.iter().enumerate() {
        let index = match &image.translation {
            None => original,
            Some(translation) => *translation
                .get(original as usize)
                .ok_or(range_error("Incomplete palette translation"))?,
        };
        let transparent = image.transparency != PaletteTransparency::Opaque
            && matches!(image.transparency, PaletteTransparency::PaletteIndex { index } if index == original);
        let fullbright = image
            .fullbright
            .map(|(first, last)| {
                (index as usize) >= first as usize && (index as usize) <= last as usize
            })
            .unwrap_or(false);
        let visible = !transparent
            && (layer == PaletteLayer::Combined
                || (layer == PaletteLayer::Fullbright) == fullbright);
        pixels[offset * 4] = colors[index as usize * 3];
        pixels[offset * 4 + 1] = colors[index as usize * 3 + 1];
        pixels[offset * 4 + 2] = colors[index as usize * 3 + 2];
        pixels[offset * 4 + 3] = if visible { 255 } else { 0 };
    }
    Ok((
        image.levels[level].width,
        image.levels[level].height,
        pixels,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GammaProfile {
    Q1Gl {
        gamma: f64,
    },
    Q2Gl {
        gamma: f64,
        intensity: f64,
        only_gamma: bool,
    },
    Q3 {
        gamma: f64,
        intensity: f64,
        overbright_bits: i64,
        only_gamma: bool,
    },
}

pub fn build_gamma_table(profile: GammaProfile) -> Result<Vec<u8>, PaletteError> {
    let gamma = match profile {
        GammaProfile::Q1Gl { gamma } => gamma,
        GammaProfile::Q2Gl { gamma, .. } => gamma,
        GammaProfile::Q3 { gamma, .. } => gamma,
    };
    if !gamma.is_finite() || gamma <= 0.0 {
        return Err(range_error("Gamma must be positive and finite"));
    }
    let overbright_bits = match profile {
        GammaProfile::Q3 {
            overbright_bits, ..
        } => overbright_bits,
        _ => 0,
    };
    if matches!(profile, GammaProfile::Q3 { .. }) && !(0..=2).contains(&overbright_bits) {
        return Err(range_error("Q3 overbright bits must be in 0..2"));
    }
    let mut table = vec![0u8; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let index_f = index as f64;
        let raw: f64 = match profile {
            GammaProfile::Q1Gl { gamma } => {
                let gamma_f = gamma as f32 as f64;

                (((index_f + 1.0) / 256.0).powf(gamma_f).fround() * 255.0).fround() + 0.5
            }
            _ if gamma == 1.0 => index_f,
            GammaProfile::Q3 { gamma, .. } => {
                let gamma_f = gamma as f32 as f64;
                255.0 * (index_f / 255.0).fround().powf((1.0 / gamma_f).fround()) + 0.5
            }
            _ => {
                let gamma_f = gamma as f32 as f64;
                (255.0 * ((index_f + 0.5) / 255.5).powf(gamma_f) + 0.5).fround()
            }
        };
        let value = if matches!(profile, GammaProfile::Q3 { .. }) {
            raw.trunc() * 2f64.powi(overbright_bits as i32)
        } else {
            raw
        };
        *slot = (value.trunc() as i64).clamp(0, 255) as u8;
    }
    Ok(table)
}

trait Fround {
    fn fround(&self) -> f64;
}

impl Fround for f64 {
    fn fround(&self) -> f64 {
        (*self as f32) as f64
    }
}

pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

pub fn apply_image_gamma(
    level: &RgbaImage,
    profile: GammaProfile,
) -> Result<RgbaImage, PaletteError> {
    if level.pixels.len() != level.width * level.height * 4 {
        return Err(range_error("Gamma input must be RGBA8"));
    }
    let table = build_gamma_table(profile)?;
    let intensity = match profile {
        GammaProfile::Q1Gl { .. } => 1.0,
        GammaProfile::Q2Gl {
            intensity,
            only_gamma,
            ..
        } => {
            if only_gamma {
                1.0
            } else {
                intensity.max(1.0)
            }
        }
        GammaProfile::Q3 {
            intensity,
            only_gamma,
            ..
        } => {
            if only_gamma {
                1.0
            } else {
                intensity.max(1.0)
            }
        }
    };
    if !intensity.is_finite() {
        return Err(range_error("Intensity must be finite"));
    }
    let intensity_f = (intensity as f32) as f64;
    let mut composed = vec![0u8; 256];
    let mut identity = true;
    for value in 0..256 {
        let corrected = table[((value as f64 * intensity_f).fround().trunc() as usize).min(255)];
        composed[value] = corrected;
        if corrected != value as u8 {
            identity = false;
        }
    }
    let mut pixels = level.pixels.clone();
    if !identity {
        for offset in (0..pixels.len()).step_by(4) {
            pixels[offset] = composed[pixels[offset] as usize];
            pixels[offset + 1] = composed[pixels[offset + 1] as usize];
            pixels[offset + 2] = composed[pixels[offset + 2] as usize];
        }
    }
    Ok(RgbaImage {
        width: level.width,
        height: level.height,
        pixels,
    })
}

pub fn output_gamma_table(gamma: f64) -> Result<Option<Vec<u8>>, PaletteError> {
    if !gamma.is_finite() || gamma < 0.5 || gamma > 3.0 {
        return Err(range_error("Output gamma must be between 0.5 and 3"));
    }
    if gamma == 1.0 {
        return Ok(None);
    }
    build_gamma_table(GammaProfile::Q3 {
        gamma,
        intensity: 1.0,
        overbright_bits: 0,
        only_gamma: true,
    })
    .map(Some)
}
