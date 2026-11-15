// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod gif_goldens;
use gif_goldens::OBS;

fn lzw_encode(pixels: &[u8], minimum: u8) -> Vec<u8> {
    let clear = 1usize << minimum;
    let end = clear + 1;
    let mut size = minimum as usize + 1;
    let mut next = end + 1;
    let mut bits: Vec<bool> = Vec::new();
    let mut previous: Option<u8> = None;
    let emit = |code: usize, size: usize, bits: &mut Vec<bool>| {
        for i in 0..size {
            bits.push(((code >> i) & 1) != 0);
        }
    };
    emit(clear, size, &mut bits);
    for &pixel in pixels {
        emit(pixel as usize, size, &mut bits);
        if previous.is_some() && next < 4096 {
            next += 1;
            if next == (1 << size) && size < 12 {
                size += 1;
            }
        }
        previous = Some(pixel);
    }
    emit(end, size, &mut bits);
    let mut bytes = vec![0u8; bits.len().div_ceil(8)];
    for (i, bit) in bits.iter().enumerate() {
        if *bit {
            bytes[i >> 3] |= 1 << (i & 7);
        }
    }
    bytes
}

fn sub_blocks(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let take = (bytes.len() - i).min(255) as u8;
        out.push(take);
        out.extend_from_slice(&bytes[i..i + take as usize]);
        i += take as usize;
    }
    out.push(0);
    out
}

fn gif() -> Vec<u8> {
    let mut data: Vec<u8> = Vec::new();
    data.extend_from_slice(b"GIF89a");
    data.extend_from_slice(&[2, 0, 2, 0, 0x81, 0, 0]);
    data.extend_from_slice(&[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    data.extend_from_slice(&[33, 255, 11]);
    data.extend_from_slice(b"NETSCAPE2.0");
    data.extend_from_slice(&[3, 1, 5, 0, 0]);
    data.extend_from_slice(&[33, 249, 4, 4, 10, 0, 0, 0]);
    data.extend_from_slice(&[44, 0, 0, 0, 0, 2, 0, 2, 0, 0]);
    data.push(2);
    data.extend_from_slice(&sub_blocks(&lzw_encode(&[0, 1, 2, 3], 2)));
    data.push(59);
    data
}

fn err_text(error: &BinaryError) -> String {
    format!("BinaryError:{error}")
}

#[test]
fn gif_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "gif" => {
                let image = decode_gif(&gif(), "<gif>").unwrap();
                let frame = &image.frames[0];
                assert_eq!(format!("{}x{}", image.width, image.height), "2x2", "{key}");
                assert_eq!(
                    format!(
                        "{},{},{},{},{}",
                        frame
                            .image
                            .pixels
                            .iter()
                            .map(|byte| *byte as u64)
                            .sum::<u64>(),
                        frame
                            .indices
                            .iter()
                            .map(|byte| byte.to_string())
                            .collect::<Vec<_>>()
                            .join("-"),
                        frame.delay_centiseconds,
                        frame.disposal,
                        frame.palette.len()
                    ),
                    "1785,0-1-2-3,10,1,12",
                    "{key}"
                );
            }
            "gif-loop" => assert_eq!(
                decode_gif(&gif(), "<gif>")
                    .unwrap()
                    .loop_count
                    .unwrap()
                    .to_string(),
                *expected,
                "{key}"
            ),
            "gif-bg" => assert_eq!(
                decode_gif(&gif(), "<gif>")
                    .unwrap()
                    .background_index
                    .to_string(),
                *expected,
                "{key}"
            ),
            "gif-pal" => assert_eq!(
                decode_gif(&gif(), "<gif>")
                    .unwrap()
                    .global_palette
                    .unwrap()
                    .len()
                    .to_string(),
                *expected,
                "{key}"
            ),
            "gif-bad" => assert_eq!(
                err_text(&decode_gif(b"GIF77a", "<gif>").unwrap_err()),
                *expected,
                "{key}"
            ),
            "gif-noframe" => {
                let mut data: Vec<u8> = Vec::new();
                data.extend_from_slice(b"GIF89a");
                data.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 0, 59]);
                assert_eq!(
                    err_text(&decode_gif(&data, "<gif>").unwrap_err()),
                    *expected,
                    "{key}"
                );
            }
            _ => {}
        }
    }
}
