// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::collections::HashMap;

mod lod_goldens;
use lod_goldens::EXPECTED;

fn fixture() -> Vec<u8> {
    fn put_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_i32(buf: &mut Vec<u8>, v: i32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_i16(buf: &mut Vec<u8>, v: i16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_str(buf: &mut Vec<u8>, s: &str, n: usize) {
        let b = s.as_bytes();
        let mut w = b.to_vec();
        w.resize(n, 0);
        buf.extend_from_slice(&w);
    }
    let mut buf = Vec::new();
    put_u32(&mut buf, 0x3350_4449);
    put_u32(&mut buf, 15);
    put_str(&mut buf, "models/test", 64);
    let hdr_pos = buf.len();
    for v in [0, 2, 1, 1, 3, 0, 0, 0, 0] {
        put_i32(&mut buf, v);
    }
    for f in 0..2i32 {
        put_f32(&mut buf, -10.0);
        put_f32(&mut buf, -10.0);
        put_f32(&mut buf, -10.0);
        put_f32(&mut buf, 10.0);
        put_f32(&mut buf, 10.0);
        put_f32(&mut buf, 10.0);
        put_f32(&mut buf, f as f32 * 1.5);
        put_f32(&mut buf, f as f32 * 2.5);
        put_f32(&mut buf, f as f32 * 3.5);
        put_f32(&mut buf, 17.3 + f as f32);
        put_str(&mut buf, if f == 0 { "idle" } else { "walk" }, 16);
    }
    let tags_start = buf.len() as i32;
    for f in 0..2i32 {
        put_str(&mut buf, "tag_torso", 64);
        put_f32(&mut buf, f as f32);
        put_f32(&mut buf, 2.0 * f as f32);
        put_f32(&mut buf, 3.0 * f as f32);
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 1.0);
    }
    let surfaces_start = buf.len() as i32;
    put_u32(&mut buf, 0x3350_4449);
    put_str(&mut buf, "torso", 64);
    put_i32(&mut buf, 8);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 3);
    put_i32(&mut buf, 1);
    let surf_fields_pos = buf.len();
    for _ in 0..5 {
        put_i32(&mut buf, 0);
    }
    buf[surf_fields_pos..surf_fields_pos + 4].copy_from_slice(&176i32.to_le_bytes());
    buf[surf_fields_pos + 4..surf_fields_pos + 8].copy_from_slice(&108i32.to_le_bytes());
    buf[surf_fields_pos + 8..surf_fields_pos + 12].copy_from_slice(&188i32.to_le_bytes());
    buf[surf_fields_pos + 12..surf_fields_pos + 16].copy_from_slice(&212i32.to_le_bytes());
    buf[surf_fields_pos + 16..surf_fields_pos + 20].copy_from_slice(&260i32.to_le_bytes());
    put_str(&mut buf, "textures/weapon", 64);
    put_i32(&mut buf, 3);
    put_i32(&mut buf, 0);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 2);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.25);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 1.0);
    for f in 0..2i32 {
        for v in 0..3i32 {
            put_i16(&mut buf, ((f + 1) * 64) as i16);
            put_i16(&mut buf, ((f + 2) * 32) as i16);
            put_i16(&mut buf, (-(f + 1) * 64) as i16);
            put_u16(&mut buf, (0x1234 + v + f * 3) as u16);
        }
    }
    let model_end = buf.len() as i32;
    buf[hdr_pos + 20..hdr_pos + 24].copy_from_slice(&108i32.to_le_bytes());
    buf[hdr_pos + 24..hdr_pos + 28].copy_from_slice(&tags_start.to_le_bytes());
    buf[hdr_pos + 28..hdr_pos + 32].copy_from_slice(&surfaces_start.to_le_bytes());
    buf[hdr_pos + 32..hdr_pos + 36].copy_from_slice(&model_end.to_le_bytes());
    buf
}

fn slot_kind(slot: &Md3LodSlot) -> &'static str {
    match slot {
        Md3LodSlot::Missing { .. } => "missing",
        Md3LodSlot::Loaded { .. } => "loaded",
        Md3LodSlot::Invalid { .. } => "invalid",
        Md3LodSlot::Alias { .. } => "alias",
    }
}

fn scenario(label: &str, files: &[(&str, Vec<u8>)], out: &mut Vec<String>) {
    let map: HashMap<String, Vec<u8>> = files
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    let mut read = |path: &str| map.get(path).cloned();
    match load_md3_lods("models/test.md3", &mut read) {
        Ok(None) => out.push(format!("{label}|null")),
        Ok(Some(model)) => {
            out.push(format!(
                "{label}|lod={}:order={}:bytes={}|slots={}|names={}|alias={}",
                model.num_lods,
                model
                    .load_order
                    .iter()
                    .map(|l| l.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                model.byte_length,
                model
                    .slots
                    .iter()
                    .map(slot_kind)
                    .collect::<Vec<_>>()
                    .join(","),
                model
                    .slots
                    .iter()
                    .map(|s| match s {
                        Md3LodSlot::Missing { path }
                        | Md3LodSlot::Loaded { path, .. }
                        | Md3LodSlot::Invalid { path, .. }
                        | Md3LodSlot::Alias { path, .. } => path.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(";"),
                model
                    .slots
                    .iter()
                    .map(|s| if let Md3LodSlot::Alias { source_slot, .. } = s {
                        source_slot.to_string()
                    } else {
                        "-".to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ));
            for lod in 0..=2i64 {
                let m = md3_at_lod(&model, lod).unwrap();
                out.push(format!(
                    "{label}@{lod}|{}",
                    m.map(|m| m.name.clone())
                        .unwrap_or_else(|| "null".to_string())
                ));
            }
        }
        Err(e) => out.push(format!("{label}|err:{e}")),
    }
}

#[test]
fn golden_lod() {
    let good = fixture();
    let bad = good[..400].to_vec();
    let short = good[..2].to_vec();
    let mut wrong = good.clone();
    wrong[0] = 0;
    let mut out: Vec<String> = Vec::new();
    out.push(format!(
        "paths|[\"{}\"]",
        md3_lod_paths("models/test.md3").join("\",\"")
    ));
    out.push(format!(
        "paths-nodot|[\"{}\"]",
        md3_lod_paths("models/test").join("\",\"")
    ));
    scenario(
        "all-good",
        &[
            ("models/test.md3", good.clone()),
            ("models/test_1.md3", good.clone()),
            ("models/test_2.md3", good.clone()),
        ],
        &mut out,
    );
    scenario("only0", &[("models/test.md3", good.clone())], &mut out);
    scenario(
        "good+bad1",
        &[
            ("models/test.md3", good.clone()),
            ("models/test_1.md3", bad.clone()),
        ],
        &mut out,
    );
    scenario("bad0", &[("models/test.md3", bad.clone())], &mut out);
    scenario(
        "short1",
        &[
            ("models/test.md3", good.clone()),
            ("models/test_1.md3", short),
        ],
        &mut out,
    );
    scenario(
        "good2+bad1",
        &[
            ("models/test.md3", good.clone()),
            ("models/test_1.md3", bad.clone()),
            ("models/test_2.md3", good.clone()),
        ],
        &mut out,
    );
    scenario(
        "wrong2",
        &[
            ("models/test.md3", good.clone()),
            ("models/test_1.md3", good.clone()),
            ("models/test_2.md3", wrong),
        ],
        &mut out,
    );
    assert_eq!(out.len(), EXPECTED.len());
    for (i, (a, e)) in out.iter().zip(EXPECTED.iter()).enumerate() {
        assert_eq!(a, e, "line {i}");
    }
}

#[test]
fn lod_range_errors() {
    let good = fixture();
    let map: HashMap<String, Vec<u8>> = [("models/test.md3".to_string(), good)]
        .into_iter()
        .collect();
    let mut read = |path: &str| map.get(path).cloned();
    let model = load_md3_lods("models/test.md3", &mut read)
        .unwrap()
        .unwrap();
    assert_eq!(
        md3_at_lod(&model, 3),
        Err("MD3 LOD must be 0..2".to_string())
    );
    assert_eq!(
        md3_at_lod(&model, -1),
        Err("MD3 LOD must be 0..2".to_string())
    );
    assert_eq!(md3_at_lod(&model, 0).unwrap().unwrap().name, "models/test");
}
