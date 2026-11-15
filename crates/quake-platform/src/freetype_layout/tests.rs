// SPDX-License-Identifier: GPL-2.0-or-later
//! Goldens test for the FreeType layout helpers.

use crate::freetype_layout::{
    free_type_bitmap_length, free_type_layout, free_type_metric, normalize_free_type_bitmap_rows,
};

#[path = "tests/ft_goldens.rs"]
mod ft_goldens;

fn layout_json(platform: &str, arch: &str, order: &str) -> String {
    match free_type_layout(platform, arch, order) {
        None => "null".to_string(),
        Some(l) => format!(
            "{{\"longBytes\":{},\"signedLong\":\"{}\",\"unsignedLong\":\"{}\",\"faceGlyph\":{},\"slotFormat\":{},\"slotBitmap\":{},\"slotOutline\":{}}}",
            l.long_bytes,
            match l.signed_long {
                crate::freetype_layout::LongKind::I32 => "i32",
                crate::freetype_layout::LongKind::I64 => "i64",
            },
            match l.unsigned_long {
                crate::freetype_layout::LongKind::I32 => "u32",
                crate::freetype_layout::LongKind::I64 => "u64",
            },
            l.face_glyph,
            l.slot_format,
            l.slot_bitmap,
            l.slot_outline,
        ),
    }
}

fn err_usize(result: Result<usize, String>) -> String {
    match result {
        Ok(_) => "ok".to_string(),
        Err(e) => format!("ERR:RangeError: {e}"),
    }
}

/// Oracle observations from `/tmp/ft_golden.ts` (Bun).
#[test]
fn freetype_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();

    for platform in ["linux", "darwin", "win32", "freebsd", ""] {
        for arch in ["x64", "arm64", "ia32", "arm", ""] {
            for order in ["LE", "BE", ""] {
                got.push((
                    format!(
                        "layout-{}-{}-{}",
                        if platform.is_empty() { "x" } else { platform },
                        if arch.is_empty() { "x" } else { arch },
                        if order.is_empty() { "x" } else { order }
                    ),
                    layout_json(platform, arch, order),
                ));
            }
        }
    }

    let mut buffer = vec![0u8; 24];
    buffer[0..4].copy_from_slice(&(-12345i32).to_le_bytes());
    buffer[4..8].copy_from_slice(&0i32.to_le_bytes());
    buffer[8..12].copy_from_slice(&i32::MAX.to_le_bytes());
    buffer[12..20].copy_from_slice(&(-70000i64).to_le_bytes());
    let llp64 = free_type_layout("win32", "x64", "LE").unwrap();
    let lp64 = free_type_layout("linux", "x64", "LE").unwrap();
    got.push((
        "metric-i32-neg".to_string(),
        free_type_metric(&buffer, 0, &llp64)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| format!("ERR:RangeError: {e}")),
    ));
    got.push((
        "metric-i32-zero".to_string(),
        free_type_metric(&buffer, 4, &llp64)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| format!("ERR:RangeError: {e}")),
    ));
    got.push((
        "metric-i32-max".to_string(),
        free_type_metric(&buffer, 8, &llp64)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| format!("ERR:RangeError: {e}")),
    ));
    got.push((
        "metric-i64".to_string(),
        free_type_metric(&buffer, 12, &lp64)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| format!("ERR:RangeError: {e}")),
    ));
    buffer[16..24].copy_from_slice(&(3000000000i64).to_le_bytes());
    got.push((
        "metric-i64-overflow".to_string(),
        match free_type_metric(&buffer, 16, &lp64) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR:RangeError: {e}"),
        },
    ));
    got.push((
        "metric-oob".to_string(),
        match free_type_metric(&buffer, 24, &llp64) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR:RangeError: {e}"),
        },
    ));

    for (width, height, pitch, mode) in [
        (16, 16, 16, 2),
        (16, 16, 16, 5),
        (16, 16, 16, 6),
        (17, 3, 3, 1),
        (17, 3, 5, 3),
        (17, 3, 9, 4),
        (17, 3, 68, 7),
        (0, 0, 0, 0),
        (4, 4, -4, 2),
        (5, 1, 1, 1),
        (1, 1, 1, 2),
    ] {
        got.push((
            format!("length-{width}-{height}-{pitch}-{mode}"),
            err_usize(free_type_bitmap_length(width, height, pitch, mode)),
        ));
    }
    for (width, height, pitch, mode) in [
        (16, 16, 0, 2),
        (4, 4, 3, 2),
        (-1, 4, 4, 2),
        (4, -2, 4, 2),
        (4, 4, 4, 8),
        (4, 4, 4, 1),
        (2, 2, 2130706432, 2),
        (1, 1, 1, 0),
    ] {
        got.push((
            format!("length-err-{width}-{height}-{pitch}-{mode}"),
            err_usize(free_type_bitmap_length(width, height, pitch, mode)),
        ));
        if let Ok(value) = free_type_bitmap_length(width, height, pitch, mode) {
            got.push((
                format!("length-ok-{width}-{height}-{pitch}-{mode}"),
                value.to_string(),
            ));
        }
    }
    {
        let mut bytes = vec![1u8, 2, 3, 4, 5, 6];
        normalize_free_type_bitmap_rows(&mut bytes, 3, -2).unwrap();
        got.push((
            "rows-flip".to_string(),
            bytes
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        let mut bytes2 = vec![1u8, 2, 3, 4];
        normalize_free_type_bitmap_rows(&mut bytes2, 2, 2).unwrap();
        got.push((
            "rows-positive".to_string(),
            bytes2
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        let mut bytes3 = vec![9u8];
        normalize_free_type_bitmap_rows(&mut bytes3, 1, -1).unwrap();
        got.push((
            "rows-single".to_string(),
            bytes3
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        got.push((
            "rows-mismatch".to_string(),
            match normalize_free_type_bitmap_rows(&mut [1u8, 2], 2, -2) {
                Ok(()) => "ok".to_string(),
                Err(e) => format!("ERR:RangeError: {e}"),
            },
        ));
        got.push((
            "rows-negative-height".to_string(),
            match normalize_free_type_bitmap_rows(&mut [0u8; 4], -2, -2) {
                Ok(()) => "ok".to_string(),
                Err(e) => format!("ERR:RangeError: {e}"),
            },
        ));
    }

    let want: Vec<(String, String)> = ft_goldens::FT_CASES
        .iter()
        .flat_map(|case| {
            case.obs
                .iter()
                .map(|o| (o.key.to_string(), o.value.to_string()))
        })
        .collect();
    assert_eq!(got, want);
}
