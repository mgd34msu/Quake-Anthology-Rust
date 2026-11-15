// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the Theora pure-core port.

use super::*;
#[path = "tests/theora_goldens.rs"]
mod theora_goldens;

fn pp(b: &[u8]) -> String {
    b.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn ee<T>(r: Result<T, String>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:Error:{m}"),
    }
}

fn info(patch: impl FnOnce(&mut TheoraInfo)) -> TheoraInfo {
    let mut base = TheoraInfo {
        frame_width: 640,
        frame_height: 480,
        width: 640,
        height: 480,
        crop_x: 0,
        crop_y: 0,
        numerator: 30,
        denominator: 1,
        pixel_format: 2,
    };
    patch(&mut base);
    base
}

fn plane(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> TheoraPlane {
    let mut bytes = Vec::new();
    for y in 0..h {
        for x in 0..w {
            bytes.push(f(x, y));
        }
    }
    TheoraPlane {
        bytes,
        width: w,
        height: h,
        stride: w,
    }
}

#[test]
fn theora_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let pkt = |len: u64, ptr: u64, first: bool, last: bool, granule: i64, index: i64| {
        pp(&native_packet_bytes(len, ptr, first, last, granule, index))
    };
    got.push((
        "packet-typical".into(),
        pkt(100, 0xdeadbeef, true, false, -1, 7),
    ));
    got.push(("packet-empty".into(), pkt(0, 12345, false, true, 0, 0)));
    got.push((
        "packet-max".into(),
        pkt(4294967295, 1, true, true, 9007199254740991, -5),
    ));

    let ms = |i: &TheoraInfo| match validate_theora_info(i) {
        Ok(v) => format!("{}", v.frame_milliseconds),
        Err(m) => format!("ERR:Error:{m}"),
    };
    got.push(("info-ok".into(), ms(&info(|_| {}))));
    got.push(("info-ok3".into(), ms(&info(|i| i.pixel_format = 3))));
    got.push(("info-ok0".into(), ms(&info(|i| i.pixel_format = 0))));
    got.push((
        "info-rate".into(),
        ms(&info(|i| {
            i.numerator = 30000;
            i.denominator = 1001;
        })),
    ));
    got.push(("info-err-w0".into(), ms(&info(|i| i.width = 0))));
    got.push(("info-err-h0".into(), ms(&info(|i| i.height = 0))));
    got.push((
        "info-err-big".into(),
        ms(&info(|i| {
            i.frame_width = 4097;
            i.frame_height = 4096;
            i.width = 4097;
            i.height = 4096;
        })),
    ));
    got.push((
        "info-ok-cap".into(),
        ms(&info(|i| {
            i.frame_width = 4096;
            i.frame_height = 4096;
            i.width = 4096;
            i.height = 4096;
        })),
    ));
    got.push(("info-err-cropx".into(), ms(&info(|i| i.crop_x = 1))));
    got.push(("info-err-cropy".into(), ms(&info(|i| i.crop_y = 1))));
    got.push(("info-err-num0".into(), ms(&info(|i| i.numerator = 0))));
    got.push(("info-err-den0".into(), ms(&info(|i| i.denominator = 0))));
    got.push(("info-err-fmt1".into(), ms(&info(|i| i.pixel_format = 1))));
    got.push(("info-err-fmt4".into(), ms(&info(|i| i.pixel_format = 4))));
    got.push((
        "info-err-slow".into(),
        ms(&info(|i| {
            i.numerator = 1;
            i.denominator = 11;
        })),
    ));
    got.push((
        "info-err-fast".into(),
        ms(&info(|i| {
            i.numerator = 1001;
            i.denominator = 1;
        })),
    ));

    let conv = |y: &TheoraPlane,
                cb: &TheoraPlane,
                cr: &TheoraPlane,
                w: u32,
                h: u32,
                cx: u32,
                cy: u32,
                fmt: i32| {
        match convert_theora_planes(y, cb, cr, w, h, cx, cy, fmt) {
            Ok(v) => pp(&v),
            Err(m) => format!("ERR:Error:{m}"),
        }
    };
    got.push((
        "conv-gray".into(),
        conv(
            &plane(2, 2, |_, _| 16),
            &plane(1, 1, |_, _| 128),
            &plane(1, 1, |_, _| 128),
            2,
            2,
            0,
            0,
            2,
        ),
    ));
    got.push((
        "conv-mid".into(),
        conv(
            &plane(1, 1, |_, _| 128),
            &plane(1, 1, |_, _| 128),
            &plane(1, 1, |_, _| 128),
            1,
            1,
            0,
            0,
            2,
        ),
    ));
    got.push((
        "conv-saturated".into(),
        conv(
            &plane(2, 1, |x, _| if x == 0 { 235 } else { 16 }),
            &plane(1, 1, |_, _| 255),
            &plane(1, 1, |_, _| 0),
            2,
            1,
            0,
            0,
            2,
        ),
    ));
    got.push((
        "conv-crop".into(),
        conv(
            &plane(4, 4, |x, y| (x + y * 4) as u8),
            &plane(2, 2, |_, _| 128),
            &plane(2, 2, |_, _| 128),
            2,
            2,
            1,
            1,
            2,
        ),
    ));
    got.push((
        "conv-fmt3".into(),
        conv(
            &plane(3, 2, |x, y| (16 + x + 3 * y) as u8),
            &plane(3, 2, |_, _| 128),
            &plane(3, 2, |_, _| 128),
            3,
            2,
            0,
            0,
            3,
        ),
    ));
    got.push((
        "conv-fmt0".into(),
        conv(
            &plane(2, 2, |x, y| (16 + x + 2 * y) as u8),
            &plane(1, 1, |_, _| 200),
            &plane(1, 1, |_, _| 30),
            2,
            2,
            0,
            0,
            0,
        ),
    ));
    got.push((
        "conv-stride".into(),
        conv(
            &TheoraPlane {
                bytes: vec![16, 128, 77, 235, 16, 0],
                width: 2,
                height: 2,
                stride: 3,
            },
            &TheoraPlane {
                bytes: vec![128, 90],
                width: 1,
                height: 1,
                stride: 2,
            },
            &TheoraPlane {
                bytes: vec![128, 30],
                width: 1,
                height: 1,
                stride: 2,
            },
            2,
            2,
            0,
            0,
            0,
        ),
    ));
    got.push((
        "conv-err-crop".into(),
        conv(
            &plane(1, 1, |_, _| 0),
            &plane(1, 1, |_, _| 0),
            &plane(1, 1, |_, _| 0),
            2,
            1,
            0,
            0,
            2,
        ),
    ));
    got.push((
        "conv-err-chroma".into(),
        conv(
            &plane(2, 2, |_, _| 16),
            &plane(2, 1, |_, _| 128),
            &plane(1, 2, |_, _| 128),
            2,
            2,
            0,
            0,
            2,
        ),
    ));
    got.push((
        "conv-err-oob".into(),
        conv(
            &TheoraPlane {
                bytes: vec![16],
                width: 2,
                height: 1,
                stride: 2,
            },
            &plane(1, 1, |_, _| 128),
            &plane(1, 1, |_, _| 128),
            2,
            1,
            0,
            0,
            3,
        ),
    ));
    let _ = ee::<()>(Ok(()));

    let want: Vec<(String, String)> = theora_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
