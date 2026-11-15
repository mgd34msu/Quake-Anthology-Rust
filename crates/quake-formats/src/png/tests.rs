// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod png_goldens;
use png_goldens::*;

fn fixture(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn sum(image: &PngImage) -> String {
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

fn err_text(error: &BinaryError) -> String {
    format!("BinaryError:{error}")
}

#[test]
fn crc32_matches_oracle() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn inflate_stored_round_trip() {
    let data: Vec<u8> = (0u32..70000).map(|i| (i % 251) as u8).collect();
    let compressed = deflate_stored(&data);
    assert_eq!(inflate(&compressed).unwrap(), data);
}

#[test]
fn png_decode_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "png-rgba" => {
                let image = decode_png(&fixture(FX_RGBA), "<png>").unwrap();
                assert_eq!(
                    format!(
                        "{},{}",
                        sum(&image),
                        format!("{},{}", image.bit_depth, image.color_type)
                    ),
                    *expected,
                    "{key}"
                );
            }
            "png-gray" => {
                let image = decode_png(&fixture(FX_GRAY), "<png>").unwrap();
                assert_eq!(sum(&image), *expected, "{key}");
            }
            "png-pal" => {
                let image = decode_png(&fixture(FX_PAL), "<png>").unwrap();
                let indexed = image.indexed.clone().unwrap();
                assert_eq!(
                    format!(
                        "{}|{},{}",
                        sum(&image),
                        indexed
                            .indices
                            .iter()
                            .map(|byte| byte.to_string())
                            .collect::<Vec<_>>()
                            .join("-"),
                        indexed
                            .alpha
                            .iter()
                            .map(|byte| byte.to_string())
                            .collect::<Vec<_>>()
                            .join("-")
                    ),
                    *expected,
                    "{key}"
                );
            }
            "png-gama" => {
                let image = decode_png(&fixture(FX_GAMA), "<png>").unwrap();
                assert_eq!(
                    format!(
                        "{},{}|{}",
                        image.gamma.unwrap(),
                        image.srgb_intent.unwrap(),
                        sum(&image)
                    ),
                    *expected,
                    "{key}"
                );
            }
            "png-enc" => {
                let encoded = encode_png(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
                let decoded = decode_png(&encoded, "<png>").unwrap();
                // Stored-block deflate differs in byte length from zlib's
                // compressed output; the pixels must match.
                assert_eq!(sum(&decoded), "2x1:36:1-2-3-4", "{key}");
            }
            "png-bad" => assert_eq!(
                err_text(&decode_png(&[1, 2, 3], "<png>").unwrap_err()),
                *expected,
                "{key}"
            ),
            "png-badcrc" => {
                let mut data = fixture(FX_RGBA);
                data[20] ^= 0xff;
                assert_eq!(
                    err_text(&decode_png(&data, "<png>").unwrap_err()),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}
