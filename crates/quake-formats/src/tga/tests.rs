// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod tga_goldens;
use tga_goldens::OBS;

fn put_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn tga(
    width: u16,
    height: u16,
    depth: u8,
    descriptor: u8,
    image_type: u8,
    pixels: &[u8],
) -> Vec<u8> {
    let mut data = vec![0u8; 18 + pixels.len()];
    data[2] = image_type;
    put_u16(&mut data, 12, width);
    put_u16(&mut data, 14, height);
    data[16] = depth;
    data[17] = descriptor;
    data[18..].copy_from_slice(pixels);
    data
}

fn sum(pixels: &[u8]) -> u64 {
    pixels.iter().map(|byte| *byte as u64).sum()
}

fn bytes(pixels: &[u8]) -> String {
    pixels
        .iter()
        .map(|byte| byte.to_string())
        .collect::<Vec<_>>()
        .join("-")
}

fn err_text(error: &BinaryError) -> String {
    format!("BinaryError:{error}")
}

const PIX: [u8; 16] = [
    10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
];

#[test]
fn decode_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "tga-raw" | "tga-topdone" | "tga-top" => {
                let descriptor = if *key == "tga-top" { 48 } else { 40 };
                let image = decode_tga(&tga(2, 2, 32, descriptor, 2, &PIX), "<tga>").unwrap();
                if *key == "tga-raw" {
                    assert_eq!(
                        format!(
                            "{}x{}:{}:{}|{}",
                            image.width,
                            image.height,
                            sum(&image.pixels),
                            image.descriptor,
                            bytes(&image.pixels[..4])
                        ),
                        *expected,
                        "{key}"
                    );
                } else {
                    assert_eq!(bytes(&image.pixels[..4]), *expected, "{key}");
                }
            }
            "tga-24" => {
                let image =
                    decode_tga(&tga(2, 1, 24, 32, 2, &[1, 2, 3, 4, 5, 6]), "<tga>").unwrap();
                assert_eq!(
                    format!("{}:{}", sum(&image.pixels), bytes(&image.pixels)),
                    *expected,
                    "{key}"
                );
            }
            "tga-rle" => {
                let mut pixels = vec![0x83, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
                let image = decode_tga(&tga(4, 1, 32, 32, 10, &pixels), "<tga>").unwrap();
                assert_eq!(
                    format!("{}:{}", sum(&image.pixels), bytes(&image.pixels)),
                    *expected,
                    "{key}"
                );
                pixels.clear();
            }
            "tga-gray" => {
                let image = decode_tga(&tga(2, 1, 8, 32, 3, &[100, 200]), "<tga>").unwrap();
                assert_eq!(bytes(&image.pixels), *expected, "{key}");
            }
            "tga-pal" => {
                let mut data = vec![0u8; 18 + 2 * 4 + 2];
                data[2] = 1;
                data[1] = 1;
                put_u16(&mut data, 3, 5);
                put_u16(&mut data, 5, 2);
                data[7] = 32;
                put_u16(&mut data, 12, 2);
                put_u16(&mut data, 14, 1);
                data[16] = 8;
                data[17] = 32;
                data[18..26].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
                data[26..28].copy_from_slice(&[5, 6]);
                let image = decode_tga(&data, "<tga>").unwrap();
                let indexed = image.indexed.unwrap();
                assert_eq!(
                    format!(
                        "{}|{},{},{}",
                        bytes(&image.pixels),
                        bytes(&indexed.indices.iter().map(|i| *i as u8).collect::<Vec<_>>()),
                        indexed.first,
                        indexed.palette_rgba.len()
                    ),
                    *expected,
                    "{key}"
                );
            }
            "tga-enc" => {
                let encoded = encode_tga(2, 1, &[9, 8, 7, 6, 5, 4, 3, 2]).unwrap();
                assert_eq!(
                    format!(
                        "{}:{},{},{}",
                        encoded.len(),
                        sum(&encoded),
                        encoded[16],
                        encoded[17]
                    ),
                    *expected,
                    "{key}"
                );
            }
            "tga-enc-rt" => {
                let encoded = encode_tga(2, 1, &[9, 8, 7, 6, 5, 4, 3, 2]).unwrap();
                let decoded = decode_tga(&encoded, "<tga>").unwrap();
                assert_eq!(sum(&decoded.pixels).to_string(), *expected, "{key}");
            }
            "tga-bad" => assert_eq!(
                err_text(&decode_tga(&tga(2, 2, 32, 192, 2, &PIX), "<tga>").unwrap_err()),
                *expected,
                "{key}"
            ),
            "tga-badtype" => assert_eq!(
                err_text(&decode_tga(&tga(2, 2, 32, 40, 5, &PIX), "<tga>").unwrap_err()),
                *expected,
                "{key}"
            ),
            _ => {}
        }
    }
}

#[test]
fn q3_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "q3" => {
                let mut warnings: Vec<String> = Vec::new();
                let image = decode_q3_tga(&tga(2, 2, 32, 40, 2, &PIX), "<q3>", &mut |warning| {
                    warnings.push(warning)
                })
                .unwrap();
                assert_eq!(
                    format!(
                        "{}x{}:{}|{}",
                        image.width,
                        image.height,
                        sum(&image.pixels),
                        bytes(&image.pixels[..4])
                    ),
                    *expected,
                    "{key}"
                );
            }
            "q3-topwarn" => {
                let mut warnings: Vec<String> = Vec::new();
                let _ = decode_q3_tga(&tga(2, 2, 32, 64, 2, &PIX), "<q3>", &mut |warning| {
                    warnings.push(warning)
                })
                .unwrap();
                assert_eq!(warnings.len().to_string(), *expected, "{key}");
            }
            "q3-bad" => {
                let mut warnings: Vec<String> = Vec::new();
                assert_eq!(
                    err_text(
                        &decode_q3_tga(&tga(2, 2, 16, 40, 2, &PIX), "<q3>", &mut |warning| {
                            warnings.push(warning)
                        })
                        .unwrap_err()
                    ),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}
