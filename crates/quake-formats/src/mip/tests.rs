// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod mip_goldens;
use mip_goldens::OBS;

fn img(width: usize, height: usize) -> RgbaImage {
    let pixels = (0..(width * height * 4))
        .map(|i| ((i as u32 * 37) % 256) as u8)
        .collect::<Vec<_>>();
    RgbaImage {
        width,
        height,
        pixels,
    }
}

fn sum(image: &RgbaImage) -> String {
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

fn err_text(error: &str) -> String {
    format!("RangeError:{error}")
}

fn chain_sum(levels: &[RgbaImage]) -> String {
    levels
        .iter()
        .map(|level| {
            format!(
                "{}x{}:{}",
                level.width,
                level.height,
                level.pixels.iter().map(|byte| *byte as u64).sum::<u64>()
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

#[test]
fn resample_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "res-q1" => assert_eq!(
                sum(&resample_image(&img(4, 4), 2, 3, ResampleProfile::Q1).unwrap()),
                *expected,
                "{key}"
            ),
            "res-q2" => assert_eq!(
                sum(&resample_image(&img(4, 4), 3, 2, ResampleProfile::Q2).unwrap()),
                *expected,
                "{key}"
            ),
            "res-q3" => assert_eq!(
                sum(&resample_image(&img(8, 2), 4, 4, ResampleProfile::Q3).unwrap()),
                *expected,
                "{key}"
            ),
            "res-up" => assert_eq!(
                sum(&resample_image(&img(2, 2), 6, 5, ResampleProfile::Q2).unwrap()),
                *expected,
                "{key}"
            ),
            "res-odd" => assert_eq!(
                sum(&resample_image(&img(5, 7), 3, 3, ResampleProfile::Q1).unwrap()),
                *expected,
                "{key}"
            ),
            "res-err" => assert_eq!(
                err_text(&resample_image(&img(2, 2), 0, 2, ResampleProfile::Q1).unwrap_err()),
                *expected,
                "{key}"
            ),
            "res-err2" => assert_eq!(
                err_text(
                    &resample_image(
                        &RgbaImage {
                            width: 2,
                            height: 2,
                            pixels: vec![0u8; 10]
                        },
                        1,
                        1,
                        ResampleProfile::Q1
                    )
                    .unwrap_err()
                ),
                *expected,
                "{key}"
            ),
            _ => {}
        }
    }
}

#[test]
fn mip_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "mip-box" => assert_eq!(
                sum(&mip_image(&img(4, 4), MipProfile::Box).unwrap()),
                *expected,
                "{key}"
            ),
            "mip-box-odd" => assert_eq!(
                sum(&mip_image(&img(5, 3), MipProfile::Box).unwrap()),
                *expected,
                "{key}"
            ),
            "mip-box-1" => assert_eq!(
                sum(&mip_image(&img(1, 8), MipProfile::Box).unwrap()),
                *expected,
                "{key}"
            ),
            "mip-1x1" => assert_eq!(
                sum(&mip_image(&img(1, 1), MipProfile::Box).unwrap()),
                *expected,
                "{key}"
            ),
            "mip-q3" => assert_eq!(
                sum(&mip_image(&img(8, 8), MipProfile::Q3Weighted).unwrap()),
                *expected,
                "{key}"
            ),
            "mip-q3-err" => assert_eq!(
                err_text(&mip_image(&img(3, 4), MipProfile::Q3Weighted).unwrap_err()),
                *expected,
                "{key}"
            ),
            "mip-q3-1x" => assert_eq!(
                sum(&mip_image(&img(1, 4), MipProfile::Q3Weighted).unwrap()),
                *expected,
                "{key}"
            ),
            _ => {}
        }
    }
}

#[test]
fn chain_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "chain" => assert_eq!(
                chain_sum(&generate_mip_chain(&img(4, 2), MipProfile::Box).unwrap()),
                *expected,
                "{key}"
            ),
            "chain-1" => assert_eq!(
                generate_mip_chain(&img(1, 1), MipProfile::Box)
                    .unwrap()
                    .iter()
                    .map(|level| format!("{}x{}", level.width, level.height))
                    .collect::<Vec<_>>()
                    .join("|"),
                *expected,
                "{key}"
            ),
            "chain-q3" => assert_eq!(
                generate_mip_chain(&img(4, 4), MipProfile::Q3Weighted)
                    .unwrap()
                    .iter()
                    .map(sum)
                    .collect::<Vec<_>>()
                    .join("|"),
                *expected,
                "{key}"
            ),
            _ => {}
        }
    }
}
