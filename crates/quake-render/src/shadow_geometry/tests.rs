// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the shadow-geometry port.

use super::*;
#[path = "tests/shadow_geometry_goldens.rs"]
mod shadow_geometry_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let mut text = format!("{n}");
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    let s = format!("{n:e}");
    if let Some(pos) = s.find('e') {
        let (mant, exp) = s.split_at(pos);
        let exp = &exp[1..];
        if exp.starts_with('-') {
            format!("{mant}e{exp}")
        } else {
            format!("{mant}e+{exp}")
        }
    } else {
        s
    }
}

#[test]
fn shadow_geometry_oracle() {
    let flags = |kind: EntityFlagKind, bits: i64| EntityFlags { kind, bits };
    let observed: Vec<(String, String)> = vec![
        (
            "ent-spr".into(),
            entity_casts_shadow(
                EntityModelKind::Q1Sprite,
                flags(EntityFlagKind::Q2, 0),
                1.0,
                false,
            )
            .to_string(),
        ),
        (
            "ent-sp2".into(),
            entity_casts_shadow(
                EntityModelKind::Q2Sprite,
                flags(EntityFlagKind::Q2, 0),
                1.0,
                false,
            )
            .to_string(),
        ),
        (
            "ent-mesh".into(),
            entity_casts_shadow(
                EntityModelKind::Other,
                flags(EntityFlagKind::Q2, 0),
                1.0,
                false,
            )
            .to_string(),
        ),
        (
            "ent-mesh-vm".into(),
            entity_casts_shadow(
                EntityModelKind::Other,
                flags(EntityFlagKind::Q2, 0),
                1.0,
                true,
            )
            .to_string(),
        ),
        (
            "q2-0".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 0), 1.0, false).to_string(),
        ),
        (
            "q2-4".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 4), 1.0, false).to_string(),
        ),
        (
            "q2-16".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 16), 1.0, false).to_string(),
        ),
        (
            "q2-32".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 32), 1.0, false).to_string(),
        ),
        (
            "q2-128".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 128), 1.0, false).to_string(),
        ),
        (
            "q2-8192".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 8192), 1.0, false).to_string(),
        ),
        (
            "q2-2m".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 0x0020_0000), 1.0, false).to_string(),
        ),
        (
            "q2-1".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 1), 1.0, false).to_string(),
        ),
        (
            "q3-0-a1".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q3, 0), 1.0, false).to_string(),
        ),
        (
            "q3-0-a05".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q3, 0), 0.5, false).to_string(),
        ),
        (
            "q3-4".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q3, 4), 1.0, false).to_string(),
        ),
        (
            "q3-8".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q3, 8), 1.0, false).to_string(),
        ),
        (
            "q3-64".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q3, 64), 1.0, false).to_string(),
        ),
        (
            "q3-2".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q3, 2), 1.0, false).to_string(),
        ),
        (
            "q1-a1".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q1, 0), 1.0, false).to_string(),
        ),
        (
            "q1-a05".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q1, 0), 0.5, false).to_string(),
        ),
        (
            "flags-vm".into(),
            scene_flags_cast_shadow(flags(EntityFlagKind::Q2, 0), 1.0, true).to_string(),
        ),
        (
            "quad".into(),
            shadow_finish_quad(&[
                2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 1.0,
            ])
            .iter()
            .map(|c| {
                format!(
                    "{},{},{},{}",
                    js_num(f64::from(c.x)),
                    js_num(f64::from(c.y)),
                    js_num(f64::from(c.z)),
                    js_num(f64::from(c.w))
                )
            })
            .collect::<Vec<_>>()
            .join(";"),
        ),
    ];
    assert_eq!(observed.len(), shadow_geometry_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(shadow_geometry_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
