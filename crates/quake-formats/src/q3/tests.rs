// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod q3_goldens;
use q3_goldens::OBS;

fn put_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn pcx() -> Vec<u8> {
    let mut data = vec![0u8; 128 + 12 + 768];
    data[0] = 10;
    data[1] = 5;
    data[2] = 1;
    data[3] = 8;
    put_u16(&mut data, 8, 1);
    put_u16(&mut data, 10, 1);
    data[128] = 0xc1;
    data[129] = 100;
    data[130] = 0xc3;
    data[131] = 200;
    for i in 0..768 {
        data[140 + i] = (i % 256) as u8;
    }
    data
}

fn sum(data: &[u8]) -> u64 {
    data.iter().map(|byte| *byte as u64).sum()
}

fn bytes(data: &[u8]) -> String {
    data.iter()
        .map(|byte| byte.to_string())
        .collect::<Vec<_>>()
        .join("-")
}

fn tga_sum(image: &TgaData) -> String {
    format!("{}x{}:{}", image.width, image.height, sum(&image.pixels))
}

fn bmp(width: i32, height: i32, depth: u16, pixels: &[u8], palette: bool) -> Vec<u8> {
    let palette_bytes = if palette { 1024 } else { 0 };
    let mut data = vec![0u8; 54 + palette_bytes + pixels.len()];
    data[0] = 66;
    data[1] = 77;
    put_u32(&mut data, 2, (54 + palette_bytes + pixels.len()) as u32);
    put_u32(&mut data, 14, 40);
    put_i32(&mut data, 18, width);
    put_i32(&mut data, 22, height);
    put_u16(&mut data, 26, 1);
    put_u16(&mut data, 28, depth);
    if palette {
        for i in 0..256usize {
            let offset = 54 + i * 4;
            data[offset] = i as u8;
            data[offset + 1] = ((i * 2) % 256) as u8;
            data[offset + 2] = ((i * 3) % 256) as u8;
        }
    }
    data[54 + palette_bytes..54 + palette_bytes + pixels.len()].copy_from_slice(pixels);
    data
}

fn drop_text(error: &BmpError) -> String {
    match error {
        BmpError::Drop(error) => format!("BmpDropError:{}", error.message),
        BmpError::Binary(error) => format!("BinaryError:{error}"),
    }
}

#[test]
fn q3_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "pcx-indexed" => {
                let image = decode_pcx_indexed(&pcx(), "<buffer>").unwrap().unwrap();
                assert_eq!(
                    format!(
                        "{}x{}:{}|{}|{}",
                        image.width,
                        image.height,
                        sum(&image.indices),
                        bytes(&image.indices),
                        image.palette.len()
                    ),
                    *expected,
                    "{key}"
                );
            }
            "pcx-expand" => {
                let image = decode_pcx_indexed(&pcx(), "<buffer>").unwrap().unwrap();
                let expanded = expand_pcx(&image);
                assert_eq!(
                    format!("{}|{}", tga_sum(&expanded), bytes(&expanded.pixels[..4])),
                    *expected,
                    "{key}"
                );
            }
            "pcx-rgb" => {
                let image = decode_pcx(&pcx(), "<buffer>").unwrap().unwrap();
                assert_eq!(tga_sum(&image), *expected, "{key}");
            }
            "pcx-reject" => {
                let rejected = decode_pcx_indexed(&vec![0u8; 128 + 768], "<buffer>")
                    .unwrap()
                    .unwrap_err();
                assert!(rejected.message.starts_with("Bad pcx file"), "{key}");
            }
            "pcx-short" => {
                let error = decode_pcx_indexed(&vec![0u8; 10], "<buffer>").unwrap_err();
                assert_eq!(format!("BinaryError:{error}"), *expected, "{key}");
            }
            "q3bmp-32" => {
                let data = bmp(
                    2,
                    2,
                    32,
                    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                    false,
                );
                let image = decode_bmp(&data, "<buffer>").unwrap();
                assert_eq!(
                    format!("{}|{}", tga_sum(&image), bytes(&image.pixels[..4])),
                    *expected,
                    "{key}"
                );
            }
            "q3bmp-neg" => {
                let data = bmp(
                    2,
                    -2,
                    32,
                    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                    false,
                );
                let image = decode_bmp(&data, "<buffer>").unwrap();
                assert_eq!(tga_sum(&image), *expected, "{key}");
            }
            "q3bmp-8" => {
                let data = bmp(2, 1, 8, &[1, 2], true);
                let image = decode_bmp(&data, "<buffer>").unwrap();
                assert_eq!(
                    format!("{}|{}", tga_sum(&image), bytes(&image.pixels)),
                    *expected,
                    "{key}"
                );
            }
            "q3bmp-id" => assert_eq!(
                drop_text(&decode_bmp(&vec![0u8; 54], "<buffer>").unwrap_err()),
                *expected,
                "{key}"
            ),
            "q3bmp-size" => {
                let mut data = vec![0u8; 54];
                data[0] = 66;
                data[1] = 77;
                let text = drop_text(&decode_bmp(&data, "<buffer>").unwrap_err());
                assert!(text.starts_with("BmpDropError"), "{key}");
            }
            _ => {}
        }
    }
}
