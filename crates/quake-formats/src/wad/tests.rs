// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::collections::HashMap;

mod wad_goldens;
use wad_goldens::OBS;

fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_i32(buf: &mut [u8], offset: usize, value: i32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn mk_miptex(name: &str, width: usize, height: usize, data_len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; data_len];
    buf[..name.len()].copy_from_slice(name.as_bytes());
    put_u32(&mut buf, 16, width as u32);
    put_u32(&mut buf, 20, height as u32);
    put_u32(&mut buf, 24, 40);
    put_u32(&mut buf, 28, 40 + (width * height) as u32);
    put_u32(
        &mut buf,
        32,
        40 + (width * height + (width / 2) * (height / 2)) as u32,
    );
    put_u32(
        &mut buf,
        36,
        40 + (width * height + (width / 2) * (height / 2) + (width / 4) * (height / 4)) as u32,
    );
    for (index, byte) in buf.iter_mut().enumerate().skip(40) {
        *byte = index as u8;
    }
    buf
}

fn mk_qpic(width: usize, height: usize) -> Vec<u8> {
    let mut buf = vec![0u8; 8 + width * height];
    put_i32(&mut buf, 0, width as i32);
    put_i32(&mut buf, 4, height as i32);
    for (index, byte) in buf.iter_mut().enumerate().skip(8) {
        *byte = (index * 11 % 256) as u8;
    }
    buf
}

struct LumpSpec {
    name: String,
    kind: u8,
    compression: u8,
    data: Vec<u8>,
}

fn mk_wad(kind: &str, lumps: &[LumpSpec]) -> Vec<u8> {
    let header = 12 + lumps.len() * 32;
    let mut data_offset = header;
    let mut entries: Vec<Vec<u8>> = Vec::new();
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for lump in lumps {
        let mut entry = vec![0u8; 32];
        put_i32(&mut entry, 0, data_offset as i32);
        put_i32(&mut entry, 4, lump.data.len() as i32);
        put_i32(&mut entry, 8, lump.data.len() as i32);
        entry[12] = lump.kind;
        entry[13] = lump.compression;
        entry[16..16 + lump.name.len()].copy_from_slice(lump.name.as_bytes());
        entries.push(entry);
        parts.push(lump.data.clone());
        data_offset += lump.data.len();
    }
    let mut header_buf = vec![0u8; 12];
    header_buf[..kind.len()].copy_from_slice(kind.as_bytes());
    put_i32(&mut header_buf, 4, lumps.len() as i32);
    put_i32(&mut header_buf, 8, 12);
    let mut out = header_buf;
    for entry in &entries {
        out.extend_from_slice(entry);
    }
    for part in &parts {
        out.extend_from_slice(part);
    }
    out
}

fn sum(values: &[u8]) -> u64 {
    values.iter().map(|byte| *byte as u64).sum()
}

fn err_text(error: String) -> String {
    error
}

#[test]
fn goldens_match() {
    let mut observed: HashMap<String, String> = HashMap::new();
    let wad = decode_wad(
        &mk_wad(
            "WAD2",
            &[
                LumpSpec {
                    name: "CONCH0".to_string(),
                    kind: 66,
                    compression: 0,
                    data: mk_qpic(3, 4),
                },
                LumpSpec {
                    name: "PAL".to_string(),
                    kind: 64,
                    compression: 0,
                    data: (0..768).map(|index| index as u8).collect(),
                },
                LumpSpec {
                    name: "TXT".to_string(),
                    kind: 50,
                    compression: 0,
                    data: vec![1, 2, 3],
                },
            ],
        ),
        "t.wad",
    )
    .expect("wad2");
    observed.insert(
        "wad2".to_string(),
        format!(
            "{}|{}",
            wad.kind,
            wad.lumps
                .iter()
                .map(|lump| format!(
                    "{},{},{},{},{},{},{}",
                    lump.name,
                    lump.kind,
                    lump.compression,
                    lump.offset,
                    lump.disk_size,
                    lump.byte_length,
                    sum(&lump.bytes)
                ))
                .collect::<Vec<_>>()
                .join(";")
        ),
    );
    match decode_wad_image(&wad, &wad.lumps[0], "t.wad").expect("qpic") {
        WadImage::Qpic { image } => {
            observed.insert(
                "qpic".to_string(),
                format!("{}x{}:{}", image.width, image.height, sum(&image.indices)),
            );
        }
        other => panic!("qpic kind: {other:?}"),
    }
    match decode_wad_image(&wad, &wad.lumps[1], "t.wad").expect("palette") {
        WadImage::Palette { colors } => {
            observed.insert("palette".to_string(), sum(&colors).to_string());
        }
        other => panic!("palette kind: {other:?}"),
    }
    match decode_wad_image(&wad, &wad.lumps[2], "t.wad").expect("raw") {
        WadImage::Raw { lump } => {
            observed.insert("raw".to_string(), lump.name.clone());
        }
        other => panic!("raw kind: {other:?}"),
    }
    let mut miptex = mk_miptex("MIRTEX", 16, 16, 40 + 256 + 64 + 16 + 4 + 2 + 768);
    let mip3_end = 40 + 256 + 64 + 16 + 4;
    miptex[mip3_end..mip3_end + 2].copy_from_slice(&256u16.to_le_bytes());
    for index in mip3_end + 2..mip3_end + 2 + 768 {
        miptex[index] = ((index * 5) % 256) as u8;
    }
    let wad3 = decode_wad(
        &mk_wad(
            "WAD3",
            &[LumpSpec {
                name: "MIRTEX".to_string(),
                kind: 67,
                compression: 0,
                data: miptex,
            }],
        ),
        "t.wad",
    )
    .expect("wad3");
    match decode_wad_image(&wad3, &wad3.lumps[0], "t.wad").expect("wad3 mip") {
        WadImage::Miptex { texture, palette } => {
            let palette_sum = palette
                .as_ref()
                .map(|palette| sum(palette).to_string())
                .unwrap_or_else(|| "null".to_string());
            let (kind, width, height, levels) = match &texture {
                Q1MipTexture::Embedded {
                    name,
                    width,
                    height,
                    levels,
                } => {
                    let levels: Vec<String> = levels
                        .iter()
                        .map(|level| sum(&level.pixels).to_string())
                        .collect();
                    (name.clone(), *width, *height, levels.join("|"))
                }
                Q1MipTexture::External { .. } => panic!("embedded expected"),
            };
            let _ = kind;
            observed.insert(
                "wad3-mip".to_string(),
                format!("miptex|embedded|{width}x{height}|{levels}|{palette_sum}"),
            );
        }
        other => panic!("wad3 mip kind: {other:?}"),
    }
    let mut ext = mk_miptex("EXT", 16, 16, 400);
    put_u32(&mut ext, 24, 0);
    put_u32(&mut ext, 28, 0);
    put_u32(&mut ext, 32, 0);
    put_u32(&mut ext, 36, 0);
    let wad3_ext = decode_wad(
        &mk_wad(
            "WAD3",
            &[LumpSpec {
                name: "EXT".to_string(),
                kind: 68,
                compression: 0,
                data: ext,
            }],
        ),
        "t.wad",
    )
    .expect("wad3 ext");
    match decode_wad_image(&wad3_ext, &wad3_ext.lumps[0], "t.wad").expect("wad3 ext") {
        WadImage::Miptex { texture, palette } => {
            let kind = match &texture {
                Q1MipTexture::Embedded { .. } => "embedded",
                Q1MipTexture::External { .. } => "external",
            };
            observed.insert(
                "wad3-ext".to_string(),
                format!(
                    "miptex|{kind}|{}",
                    palette.map(|_| "palette").unwrap_or("null")
                ),
            );
        }
        other => panic!("wad3 ext kind: {other:?}"),
    }
    observed.insert(
        "bad-kind".to_string(),
        err_text(
            decode_wad(b"WAD1\0\0\0\0\0\0\0\0", "t.wad")
                .err()
                .expect("err")
                .to_string(),
        ),
    );
    let wad_compressed = decode_wad(
        &mk_wad(
            "WAD2",
            &[LumpSpec {
                name: "X".to_string(),
                kind: 66,
                compression: 1,
                data: mk_qpic(2, 2),
            }],
        ),
        "t.wad",
    )
    .expect("wad compressed");
    observed.insert(
        "compression".to_string(),
        err_text(
            decode_wad_image(&wad_compressed, &wad_compressed.lumps[0], "t.wad")
                .err()
                .expect("err")
                .to_string(),
        ),
    );
    let mut wad_mismatch = decode_wad(
        &mk_wad(
            "WAD2",
            &[LumpSpec {
                name: "X".to_string(),
                kind: 66,
                compression: 0,
                data: mk_qpic(2, 2),
            }],
        ),
        "t.wad",
    )
    .expect("wad mismatch");
    wad_mismatch.lumps[0].byte_length += 1;
    observed.insert(
        "mismatch".to_string(),
        err_text(
            decode_wad_image(&wad_mismatch, &wad_mismatch.lumps[0], "t.wad")
                .err()
                .expect("err")
                .to_string(),
        ),
    );
    let mut negative = vec![0u8; 12];
    negative[..4].copy_from_slice(b"WAD2");
    put_i32(&mut negative, 4, -1);
    observed.insert(
        "neg-count".to_string(),
        err_text(
            decode_wad(&negative, "t.wad")
                .err()
                .expect("err")
                .to_string(),
        ),
    );
    let wad_bad_palette = decode_wad(
        &mk_wad(
            "WAD3",
            &[LumpSpec {
                name: "M".to_string(),
                kind: 67,
                compression: 0,
                data: mk_miptex("M", 16, 16, 400),
            }],
        ),
        "t.wad",
    )
    .expect("wad bad palette");
    observed.insert(
        "wad3-badpal".to_string(),
        err_text(
            decode_wad_image(&wad_bad_palette, &wad_bad_palette.lumps[0], "t.wad")
                .err()
                .expect("err")
                .to_string(),
        ),
    );
    let wad_upper = decode_wad(
        &mk_wad(
            "WAD2",
            &[LumpSpec {
                name: "UPPER".to_string(),
                kind: 50,
                compression: 0,
                data: vec![9],
            }],
        ),
        "t.wad",
    )
    .expect("wad upper");
    observed.insert("lower".to_string(), wad_upper.lumps[0].name.clone());
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}
