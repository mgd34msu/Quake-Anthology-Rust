// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{ImageLevel, Palette, PaletteTransparency, RenderImage};
use std::rc::Rc;

mod q2_image_goldens;
use q2_image_goldens::OBS;

fn palette() -> Palette {
    Palette {
        colors: (0u32..768).map(|i| (i % 256) as u8).collect(),
        source: crate::resources::ResolvedResourceReference {
            id: "test".to_string(),
            requested_path: "test".to_string(),
            provenance: crate::resources::ResourceProvenance::Loose {
                mount: "test".to_string(),
                member_path: "test".to_string(),
            },
            digest: "test".to_string(),
            byte_length: 768,
            resolution: crate::resources::ResourceResolution::DefaultOrder {
                plan: "test".to_string(),
                rank: 0,
            },
        },
    }
}

fn indexed(fullbright: Option<(usize, usize)>, translation: Option<Vec<u8>>) -> RenderImage {
    RenderImage::Indexed8 {
        levels: vec![ImageLevel {
            width: 2,
            height: 2,
            pixels: vec![10, 255, 128, 0],
        }],
        palette: palette(),
        transparency: PaletteTransparency::Index { index: 255 },
        fullbright,
        translation,
    }
}

fn sum(image: &ImageLevel) -> String {
    format!(
        "{}x{}:{}:{}",
        image.width,
        image.height,
        image.pixels.iter().map(|byte| *byte as u64).sum::<u64>(),
        image
            .pixels
            .iter()
            .take(4)
            .map(|byte| byte.to_string())
            .collect::<Vec<_>>()
            .join("-")
    )
}

fn levels_sum(content: &RenderImage) -> String {
    match content {
        RenderImage::Rgba8 { levels, .. } => levels.iter().map(sum).collect::<Vec<_>>().join("|"),
        _ => "other".to_string(),
    }
}

#[test]
fn q2_image_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "q2-indexed" => assert_eq!(
                levels_sum(&q2_mipmapped_image(&indexed(None, None)).unwrap()),
                *expected,
                "{key}"
            ),
            "q2-full" => assert_eq!(
                levels_sum(&q2_mipmapped_image(&indexed(Some((224, 255)), None)).unwrap()),
                *expected,
                "{key}"
            ),
            "q2-rgba" => {
                let content = RenderImage::Rgba8 {
                    levels: vec![ImageLevel {
                        width: 2,
                        height: 1,
                        pixels: vec![100, 150, 200, 255, 50, 60, 70, 80],
                    }],
                    border_color: quake_contracts::math::Vec4 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        w: 0.0,
                    },
                };
                assert_eq!(
                    levels_sum(&q2_mipmapped_image(&content).unwrap()),
                    *expected,
                    "{key}"
                );
            }
            "q2-depth" => {
                let content = RenderImage::Depth32f {
                    levels: vec![crate::resources::DepthImageLevel {
                        width: 1,
                        height: 1,
                        pixels: vec![0.5],
                    }],
                };
                assert_eq!(q2_mipmapped_image(&content).unwrap(), content, "{key}");
            }
            "q2-trans" => {
                let translation = (0u32..256).map(|i| (i ^ 0xff) as u8).collect::<Vec<_>>();
                assert_eq!(
                    levels_sum(&q2_mipmapped_image(&indexed(None, Some(translation))).unwrap()),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn rc_identity_smoke() {
    let _ = Rc::new(());
}
