// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mipmapped upload images (port of `src/render/scene/q2-image.ts`).
//!
//! Q2 GL_Upload32 applies intensity before building mipmaps; UI and sky
//! skip it.

use crate::resources::RenderImage;
use quake_formats::{
    mip::{generate_mip_chain, MipProfile, RgbaImage as MipRgba},
    palette::{
        apply_image_gamma, expand_indexed_image, GammaProfile, IndexedImage, PaletteLayer,
        PaletteTransparency as FormatsTransparency,
    },
};

/// `q2MipmappedImage` in `render/scene/q2-image.ts`. Error kind: RangeError.
pub fn q2_mipmapped_image(content: &RenderImage) -> Result<RenderImage, String> {
    match content {
        RenderImage::Depth32f { .. } => Ok(content.clone()),
        RenderImage::Indexed8 {
            levels,
            palette,
            transparency,
            fullbright,
            translation,
        } => {
            let indexed = IndexedImage {
                levels: levels
                    .iter()
                    .map(|level| quake_formats::palette::ImageLevel {
                        width: level.width,
                        height: level.height,
                    })
                    .collect(),
                pixels: levels.iter().map(|level| level.pixels.clone()).collect(),
                palette: palette.colors.clone(),
                transparency: match transparency {
                    crate::resources::PaletteTransparency::Opaque => FormatsTransparency::Opaque,
                    crate::resources::PaletteTransparency::Index { index } => {
                        FormatsTransparency::PaletteIndex {
                            index: *index as u8,
                        }
                    }
                    crate::resources::PaletteTransparency::Q1Fence { index } => {
                        FormatsTransparency::PaletteIndex { index: *index }
                    }
                },
                fullbright: fullbright.map(|(first, last)| (first as u8, last as u8)),
                translation: translation.clone(),
            };
            let (width, height, pixels) = expand_indexed_image(&indexed, 0, PaletteLayer::Combined)
                .map_err(|error| error_text(&error))?;
            upload_rgba(MipRgba {
                width,
                height,
                pixels,
            })
        }
        RenderImage::Rgba8 { levels, .. } => {
            let first = &levels[0];
            upload_rgba(MipRgba {
                width: first.width,
                height: first.height,
                pixels: first.pixels.clone(),
            })
        }
    }
}

fn upload_rgba(first: MipRgba) -> Result<RenderImage, String> {
    let scaled = apply_image_gamma(
        &quake_formats::palette::RgbaImage {
            width: first.width,
            height: first.height,
            pixels: first.pixels,
        },
        GammaProfile::Q2Gl {
            gamma: 1.0,
            intensity: 2.0,
            only_gamma: false,
        },
    )
    .map_err(|error| error_text(&error))
    .map(|image| MipRgba {
        width: image.width,
        height: image.height,
        pixels: image.pixels,
    })?;
    let levels = generate_mip_chain(&scaled, MipProfile::Box)
        .map_err(|error| format!("RangeError:{error}"))?;
    Ok(RenderImage::Rgba8 {
        levels: levels
            .into_iter()
            .map(|level| crate::resources::ImageLevel {
                width: level.width,
                height: level.height,
                pixels: level.pixels,
            })
            .collect(),
        border_color: quake_contracts::math::Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    })
}

fn error_text(error: &quake_formats::palette::PaletteError) -> String {
    match error {
        quake_formats::palette::PaletteError::Range { message } => format!("RangeError:{message}"),
    }
}

#[cfg(test)]
mod tests;
