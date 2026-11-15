// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod bmp_goldens;
use bmp_goldens::OBS;

fn put_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn bmp(width: i32, height: i32, depth: u16, pixels: &[u8]) -> Vec<u8> {
    let stride = ((width.max(0) as usize * depth as usize + 31) / 32) * 4;
    let mut data = vec![0u8; 54 + stride * height.max(0) as usize + 4];
    data[..2].copy_from_slice(b"BM");
    put_u32(&mut data, 10, 54);
    put_u32(&mut data, 14, 40);
    put_i32(&mut data, 18, width);
    put_i32(&mut data, 22, height);
    put_u16(&mut data, 26, 1);
    put_u16(&mut data, 28, depth);
    data[54..54 + pixels.len().min(stride * height.max(0) as usize)]
        .copy_from_slice(&pixels[..pixels.len().min(stride * height.max(0) as usize)]);
    data
}

fn bmp8() -> Vec<u8> {
    let mut data = bmp(3, 2, 8, &[]);
    data.resize(54 + 256 * 4 + 4 * 2, 0);
    put_u32(&mut data, 10, 54 + 256 * 4);
    put_u32(&mut data, 46, 256);
    for i in 0..256usize {
        let offset = 54 + i * 4;
        data[offset] = i as u8;
        data[offset + 1] = ((i * 2) % 256) as u8;
        data[offset + 2] = ((i * 3) % 256) as u8;
    }
    data[54 + 256 * 4..54 + 256 * 4 + 8].copy_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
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

#[test]
fn bmp_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "bmp-24" => {
                let data = bmp(
                    3,
                    2,
                    24,
                    &[
                        40, 30, 20, 70, 60, 50, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170,
                        180, 190,
                    ],
                );
                let image = decode_bmp(&data, "<bmp>").unwrap();
                assert_eq!(
                    format!(
                        "{}x{}:{}|{}|{}",
                        image.width,
                        image.height,
                        sum(&image.pixels),
                        bytes(&image.pixels[..4]),
                        image.indexed.is_none()
                    ),
                    *expected,
                    "{key}"
                );
            }
            "bmp-8" => {
                let image = decode_bmp(&bmp8(), "<bmp>").unwrap();
                let indexed = image.indexed.unwrap();
                assert_eq!(
                    format!(
                        "{}x{}:{}|{},{}",
                        image.width,
                        image.height,
                        sum(&image.pixels),
                        bytes(&indexed.indices),
                        indexed.palette.len()
                    ),
                    *expected,
                    "{key}"
                );
            }
            "bmp-bad" => assert_eq!(
                err_text(&decode_bmp(&bmp(-1, 2, 24, &[]), "<bmp>").unwrap_err()),
                *expected,
                "{key}"
            ),
            _ => {}
        }
    }
}
