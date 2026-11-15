// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{RendererImage, RendererResourceOwner};
use crate::text_atlas::{classic_charset, TextFontSelection};
use quake_contracts::math::{Mat4, Vec2, Vec4};
use std::rc::Rc;

mod wt_goldens;
use wt_goldens::EXPECTED;

fn fmt15(v: f64) -> String {
    if v == 0.0 {
        return "0.00000000000000".to_string();
    }
    let neg = v < 0.0;
    let a = v.abs();
    let s = format!("{a:.40e}");
    let (mant, exp_s) = s.split_once('e').unwrap();
    let exp: i32 = exp_s.parse().unwrap();
    let digits: Vec<u8> = mant
        .bytes()
        .filter(|b| b.is_ascii_digit())
        .map(|b| b - b'0')
        .collect();
    let keep = 15;
    let mut k: Vec<u8> = digits.iter().take(keep).map(|d| *d).collect();
    let next = digits.get(keep).copied().unwrap_or(0);
    let rest_nonzero = digits.iter().skip(keep + 1).any(|d| *d != 0);
    if next > 5
        || (next == 5 && rest_nonzero)
        || (next == 5 && !rest_nonzero && k.last().map(|l| l % 2 == 0).unwrap_or(false))
    {
        let mut carry = 1i32;
        for p in (0..k.len()).rev() {
            let d = k[p] as i32 + carry;
            k[p] = (d % 10) as u8;
            carry = d / 10;
        }
        if carry > 0 {
            k.insert(0, carry as u8);
        }
    }
    let use_exp = exp >= 15 || exp < -6;
    let mut s2 = String::new();
    if neg {
        s2.push('-');
    }
    if use_exp {
        s2.push(char::from_digit(k[0] as u32, 10).unwrap());
        s2.push('.');
        for d in &k[1..] {
            s2.push(char::from_digit(*d as u32, 10).unwrap());
        }
        s2.push('e');
        s2.push_str(&format!("{}{}", if exp < 0 { "-" } else { "+" }, exp.abs()));
    } else if exp >= 0 {
        let e = exp as usize;
        let int_digits = e + 1;
        for i in 0..int_digits {
            s2.push(if i < k.len() {
                char::from_digit(k[i] as u32, 10).unwrap()
            } else {
                '0'
            });
        }
        s2.push('.');
        for i in 0..(15 - int_digits) {
            s2.push(if int_digits + i < k.len() {
                char::from_digit(k[int_digits + i] as u32, 10).unwrap()
            } else {
                '0'
            });
        }
    } else {
        s2.push_str("0.");
        for _ in 0..(-exp - 1) {
            s2.push('0');
        }
        for d in &k {
            s2.push(char::from_digit(*d as u32, 10).unwrap());
        }
    }
    s2
}

fn n(v: f64) -> String {
    fmt15(v)
}
fn v4(v: Vec4) -> String {
    format!(
        "{},{},{},{}",
        n(v.x as f64),
        n(v.y as f64),
        n(v.z as f64),
        n(v.w as f64)
    )
}
fn v2(v: Vec2) -> String {
    format!("{},{}", n(v.x as f64), n(v.y as f64))
}

fn image(width: usize, height: usize) -> Rc<RendererImage> {
    Rc::new(RendererImage {
        owner: Rc::new(RendererResourceOwner {
            session: quake_contracts::create_identity_owner("world-text-test")
                .session()
                .clone(),
            generation: 0,
        }),
        ordinal: 0,
        source: crate::resources::RendererImageSource::Generated {
            name: "test".to_string(),
        },
        width,
        height,
    })
}

fn camera() -> SceneCamera {
    SceneCamera {
        origin: Default::default(),
        axis: quake_contracts::math::Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: crate::view::ClipKind::None,
    }
}

fn text() -> WorldText {
    WorldText {
        text: "A B\nC".to_string(),
        origin: Vec3 {
            x: 0.0,
            y: 10.0,
            z: 0.0,
        },
        color: Vec4 {
            x: 1.0,
            y: 0.5,
            z: 0.0,
            w: 1.0,
        },
        cell_size: 2.0,
        distance_cull_factor: None,
        orientation: WorldTextOrientation::Billboard,
        depth_test: true,
        font_classic: true,
        content: "q1:a:b:c".to_string(),
    }
}

fn selection() -> TextFontSelection {
    let atlas = Rc::new(classic_charset(image(256, 256), "conchars", true).unwrap());
    TextFontSelection::Classic {
        classic: atlas,
        unicode: None,
    }
}

fn dump_batch(b: &DrawBatch) -> String {
    let BatchTexturing::Single { vertices } = &b.texturing else {
        panic!()
    };
    let _ = &b.state;
    format!(
        "idx={}tex=bind-image:v={}",
        b.indices
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(","),
        vertices
            .iter()
            .map(|v| format!("{}:{}:{}", v4(v.position), v2(v.tex_coord), v4(v.color)))
            .collect::<Vec<_>>()
            .join(";")
    )
}

#[test]
fn golden_prepare() {
    let sel = selection();
    let batches = prepare_world_text(&[text()], &camera(), &|_| sel.clone(), None).unwrap();
    assert_eq!(format!("count|{}", batches.len()), EXPECTED[0]);
    for (i, b) in batches.iter().enumerate() {
        assert_eq!(format!("batch|{}", dump_batch(b)), EXPECTED[1 + i]);
    }
    let fixed_text = WorldText {
        orientation: WorldTextOrientation::Fixed {
            angles: Vec3 {
                x: 0.0,
                y: 90.0,
                z: 0.0,
            },
        },
        ..text()
    };
    let b2 = prepare_world_text(&[fixed_text], &camera(), &|_| sel.clone(), None).unwrap();
    let BatchTexturing::Single { vertices } = &b2[0].texturing else {
        panic!()
    };
    assert_eq!(
        format!("fixed|count={}:v0={}", b2.len(), v4(vertices[0].position)),
        EXPECTED[4]
    );
    let far_text = WorldText {
        origin: Vec3 {
            x: 10000.0,
            y: 0.0,
            z: 0.0,
        },
        distance_cull_factor: Some(0.01),
        ..text()
    };
    assert_eq!(
        format!(
            "far|{}",
            prepare_world_text(&[far_text.clone()], &camera(), &|_| sel.clone(), None)
                .unwrap()
                .len()
        ),
        EXPECTED[5]
    );
    assert_eq!(
        format!(
            "far-override|{}",
            prepare_world_text(&[far_text], &camera(), &|_| sel.clone(), Some(0.0001))
                .unwrap()
                .len()
        ),
        EXPECTED[6]
    );
}

#[test]
fn store_lifetimes() {
    let mut store = WorldTextStore::new();
    store.submit(text(), 100.0, 10.0).unwrap();
    assert_eq!(store.snapshot(105.0, 7).len(), 1);
    assert_eq!(store.snapshot(110.0, 7).len(), 0);
    assert_eq!(store.snapshot(110.5, 7).len(), 0);
    let mut store = WorldTextStore::new();
    store.submit(text(), 100.0, 0.0).unwrap();
    assert_eq!(store.snapshot(100.0, 7).len(), 1);
    assert_eq!(store.snapshot(100.0, 7).len(), 1);
    assert_eq!(store.snapshot(100.0, 8).len(), 0);
    assert!(store
        .submit(
            WorldText {
                cell_size: 0.0,
                ..text()
            },
            100.0,
            1.0
        )
        .is_err());
}
