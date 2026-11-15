// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod jpeg_goldens;
use jpeg_goldens::*;

fn fixture(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn sum(image: &JpegImage) -> String {
    format!(
        "{}x{}:{}:{},{}",
        image.width,
        image.height,
        image.pixels.iter().map(|byte| *byte as u64).sum::<u64>(),
        image.pixels[0],
        image.pixels[image.pixels.len() - 1]
    )
}

fn err_text(error: &JpegError) -> String {
    match error {
        JpegError::Source(error) => format!(
            "JpegSourceError:{}:{}: {}",
            error.source, error.offset, error.message
        ),
        JpegError::Binary(error) => format!("BinaryError:{error}"),
    }
}

#[test]
fn jpeg_decode_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "gray" => {
                let image = decode_jpeg(&fixture(FX_GRAY), "<jpeg>", |_| {}).unwrap();
                assert_eq!(sum(&image), *expected, "{key}");
            }
            "color" => {
                let image = decode_jpeg(&fixture(FX_COLOR), "<jpeg>", |_| {}).unwrap();
                assert_eq!(sum(&image), *expected, "{key}");
            }
            "odd" => {
                let image = decode_jpeg(&fixture(FX_ODD), "<jpeg>", |_| {}).unwrap();
                assert_eq!(sum(&image), *expected, "{key}");
            }
            "min" => {
                let image = decode_jpeg(&fixture(FX_MIN), "<jpeg>", |_| {}).unwrap();
                assert_eq!(
                    format!(
                        "{}x{}:{}:{}",
                        image.width,
                        image.height,
                        image.pixels.iter().map(|byte| *byte as u64).sum::<u64>(),
                        image.pixels[0]
                    ),
                    *expected,
                    "{key}"
                );
            }
            "bad" => assert_eq!(
                err_text(&decode_jpeg(&[1, 2, 3], "<jpeg>", |_| {}).unwrap_err()),
                *expected,
                "{key}"
            ),
            "soi" => assert_eq!(
                err_text(&decode_jpeg(&[255, 216], "<jpeg>", |_| {}).unwrap_err()),
                *expected,
                "{key}"
            ),
            _ => {}
        }
    }
}
