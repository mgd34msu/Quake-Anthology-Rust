// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod indexed_goldens;
use indexed_goldens::OBS;

fn put_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn miptex(width: u32, height: u32) -> Vec<u8> {
    let mut data = vec![0u8; 400];
    data[..9].copy_from_slice(b"testname\0");
    put_u32(&mut data, 16, width);
    put_u32(&mut data, 20, height);
    let w = width as usize;
    let h = height as usize;
    put_u32(&mut data, 24, 40);
    put_u32(&mut data, 28, (40 + w * h) as u32);
    put_u32(&mut data, 32, (40 + w * h + w / 2 * h / 2) as u32);
    put_u32(
        &mut data,
        36,
        (40 + w * h + w / 2 * h / 2 + w / 4 * h / 4) as u32,
    );
    for i in 40..data.len() {
        data[i] = (i % 256) as u8;
    }
    data
}

fn wal() -> Vec<u8> {
    let mut data = vec![0u8; 520];
    data[..5].copy_from_slice(b"wall\0");
    put_u32(&mut data, 32, 16);
    put_u32(&mut data, 36, 16);
    put_u32(&mut data, 40, 100);
    put_u32(&mut data, 44, 100 + 256);
    put_u32(&mut data, 48, 100 + 256 + 64);
    put_u32(&mut data, 52, 100 + 256 + 64 + 16);
    data[56..62].copy_from_slice(b"\0anim\0");
    put_i32(&mut data, 88, 7);
    put_i32(&mut data, 92, -1);
    put_i32(&mut data, 96, 3);
    for (i, byte) in data.iter_mut().enumerate().skip(100) {
        *byte = ((i * 3) % 256) as u8;
    }
    data
}

fn err_text(error: &BinaryError) -> String {
    format!("BinaryError:{error}")
}

#[test]
fn miptex_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "miptex" => {
                let texture = decode_q1_mip_texture(&miptex(16, 16), "<miptex>").unwrap();
                match &texture {
                    Q1MipTexture::Embedded {
                        name,
                        width,
                        height,
                        levels,
                    } => {
                        assert_eq!(
                            format!("embedded,{name},{width}x{height}"),
                            "embedded,testname,16x16",
                            "{key}"
                        );
                        assert_eq!(
                            levels
                                .iter()
                                .map(|level| format!(
                                    "{}x{}:{}",
                                    level.width,
                                    level.height,
                                    level.pixels.iter().map(|byte| *byte as u64).sum::<u64>()
                                ))
                                .collect::<Vec<_>>()
                                .join("|"),
                            "16x16:32640|8x8:4576|4x4:1784|2x2:486",
                            "{key}"
                        );
                    }
                    Q1MipTexture::External { .. } => panic!("{key}"),
                }
            }
            "miptex-ext" => {
                let mut data = miptex(16, 16);
                for byte in data.iter_mut().take(40).skip(24) {
                    *byte = 0;
                }
                let texture = decode_q1_mip_texture(&data, "<miptex>").unwrap();
                match &texture {
                    Q1MipTexture::External {
                        name,
                        width,
                        height,
                    } => {
                        assert_eq!(
                            format!("external,{name},{width}x{height}"),
                            "external,testname,16x16",
                            "{key}"
                        );
                    }
                    _ => panic!("{key}"),
                }
            }
            "miptex-bad" => {
                assert_eq!(
                    err_text(&decode_q1_mip_texture(&miptex(8, 16), "<miptex>").unwrap_err()),
                    *expected,
                    "{key}"
                );
            }
            "miptex-overlap" => {
                let mut data = miptex(16, 16);
                put_u32(&mut data, 24, 10);
                assert_eq!(
                    err_text(&decode_q1_mip_texture(&data, "<miptex>").unwrap_err()),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn wal_matches_oracle() {
    for (key, expected) in OBS {
        if *key == "wal" {
            let image = decode_wal(&wal(), "<wal>").unwrap();
            assert_eq!(
                format!(
                    "{},{}x{},{},{},{},{}",
                    image.name,
                    image.width,
                    image.height,
                    image.animation,
                    image.flags,
                    image.contents,
                    image.value
                ),
                "wall,16x16,,7,-1,3",
                "{key}"
            );
            assert_eq!(
                image
                    .levels
                    .iter()
                    .map(|level| level
                        .pixels
                        .iter()
                        .map(|byte| *byte as u64)
                        .sum::<u64>()
                        .to_string())
                    .collect::<Vec<_>>()
                    .join("|"),
                "32640|8864|1832|130",
                "{key}"
            );
        }
    }
}

#[test]
fn qpic_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "qpic" => {
                let mut data = vec![0u8; 20];
                put_i32(&mut data, 0, 3);
                put_i32(&mut data, 4, 4);
                for (i, byte) in data.iter_mut().enumerate().skip(8) {
                    *byte = ((i * 11) % 256) as u8;
                }
                let image = decode_qpic(&data, "<qpic>").unwrap();
                assert_eq!(
                    format!(
                        "{}x{}:{}",
                        image.width,
                        image.height,
                        image.indices.iter().map(|byte| *byte as u64).sum::<u64>()
                    ),
                    *expected,
                    "{key}"
                );
            }
            "qpic-neg" => {
                let mut data = vec![0u8; 8];
                put_i32(&mut data, 0, -3);
                put_i32(&mut data, 4, 4);
                assert_eq!(
                    err_text(&decode_qpic(&data, "<qpic>").unwrap_err()),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn pcx_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "pcx-enc" => {
                let image = IndexedImage {
                    width: 3,
                    height: 2,
                    indices: vec![1, 200, 3, 4, 5, 250],
                };
                let palette: Vec<u8> = (0u32..768).map(|i| (i % 256) as u8).collect();
                let encoded = encode_pcx(&image, &palette).unwrap();
                assert_eq!(
                    format!(
                        "{}:{}:{},{}",
                        encoded.len(),
                        encoded.iter().map(|byte| *byte as u64).sum::<u64>(),
                        encoded[64],
                        encoded[66]
                    ),
                    *expected,
                    "{key}"
                );
            }
            "pcx-dec" => {
                let image = IndexedImage {
                    width: 3,
                    height: 2,
                    indices: vec![1, 200, 3, 4, 5, 250],
                };
                let palette: Vec<u8> = (0u32..768).map(|i| (i % 256) as u8).collect();
                let encoded = encode_pcx(&image, &palette).unwrap();
                let decoded = decode_pcx(&encoded, "<pcx>").unwrap();
                assert_eq!(
                    format!(
                        "{}x{}|{}|{}:{}",
                        decoded.width,
                        decoded.height,
                        decoded
                            .indices
                            .iter()
                            .map(|byte| byte.to_string())
                            .collect::<Vec<_>>()
                            .join("-"),
                        decoded.palette.as_ref().unwrap().len(),
                        decoded
                            .palette
                            .unwrap()
                            .iter()
                            .map(|byte| *byte as u64)
                            .sum::<u64>()
                    ),
                    *expected,
                    "{key}"
                );
            }
            "pcx-bad" => {
                let image = IndexedImage {
                    width: 3,
                    height: 2,
                    indices: vec![1, 200, 3, 4, 5, 250],
                };
                let palette: Vec<u8> = (0u32..768).map(|i| (i % 256) as u8).collect();
                let mut encoded = encode_pcx(&image, &palette).unwrap();
                encoded[0] = 1;
                assert_eq!(
                    err_text(&decode_pcx(&encoded, "<pcx>").unwrap_err()),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn lit_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "lit" => {
                let mut data = vec![0u8; 14];
                data[..4].copy_from_slice(b"QLIT");
                put_i32(&mut data, 4, 1);
                for (i, byte) in data.iter_mut().enumerate().skip(8) {
                    *byte = (i - 8) as u8;
                }
                assert_eq!(
                    decode_lit(&data, None, "<lit>").unwrap().len().to_string(),
                    *expected,
                    "{key}"
                );
            }
            "lit-bad" => {
                assert_eq!(
                    err_text(
                        &decode_lit(&[82, 76, 73, 84, 1, 0, 0, 0, 1], None, "<lit>").unwrap_err()
                    ),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}
