// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::lighting::Q2LightStyle;

mod lightgrid_goldens;
use lightgrid_goldens::EXPECTED;

fn fmt15(value: f64) -> String {
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let wide = format!("{value:.40e}");
    let (wmant, wexp) = wide.split_once('e').expect("scientific");
    let wexp: i32 = wexp.parse().expect("exponent");
    let negative = wmant.starts_with('-');
    let mut wdigits: Vec<u8> = wmant.bytes().filter(|b| b.is_ascii_digit()).collect();
    let mut exponent = wexp;
    if wdigits.len() > 15 && wdigits[15] >= b'5' {
        let mut i = 14usize;
        loop {
            if wdigits[i] == b'9' {
                wdigits[i] = b'0';
                if i == 0 {
                    wdigits.insert(0, b'1');
                    exponent += 1;
                    break;
                }
                i -= 1;
            } else {
                wdigits[i] += 1;
                break;
            }
        }
    }
    let digits: String = wdigits.iter().take(15).map(|b| *b as char).collect();
    let point = exponent + 1;
    let sci_exp = exponent;
    if sci_exp < -6 || sci_exp >= 15 {
        let sign = if negative { "-" } else { "" };
        let frac = &digits[1..];
        let exp_sign = if sci_exp >= 0 { "+" } else { "-" };
        return format!("{sign}{}.{frac}e{exp_sign}{}", &digits[..1], sci_exp.abs());
    }
    let body = if point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), digits)
    } else if (point as usize) >= digits.len() {
        format!("{}{}", digits, "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{}{}", if negative { "-" } else { "" }, body)
}

fn fmt(color: Option<Vec3>) -> String {
    match color {
        None => "null".to_string(),
        Some(c) => [
            fmt15(f64::from(c.x)),
            fmt15(f64::from(c.y)),
            fmt15(f64::from(c.z)),
        ]
        .join(","),
    }
}

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn fixture() -> Q2Lightgrid {
    let mut samples = Vec::new();
    for i in 0..8 {
        samples.push(Q2LightgridSample {
            style: 0,
            rgb: v((i * 10) as f32, (i * 20) as f32, (i * 30) as f32),
        });
    }
    Q2Lightgrid {
        spacing: v(16.0, 16.0, 16.0),
        scale: v(1.0, 1.0, 1.0),
        min: v(0.0, 0.0, 0.0),
        size: v(2.0, 2.0, 2.0),
        style_count: 1,
        root: Q2LightgridChild::Leaf { index: 0 },
        nodes: Vec::new(),
        leaves: vec![Q2LightgridLeaf {
            min: v(0.0, 0.0, 0.0),
            size: v(2.0, 2.0, 2.0),
            first_sample: 0,
            point_count: 8,
        }],
        samples,
    }
}

fn styles() -> Vec<Q2LightStyle> {
    vec![Q2LightStyle {
        rgb: crate::vmath::Vec3f64 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        white: 3.0,
    }]
}

const DEFAULT_ADJ: Q2LightingAdjustment = Q2LightingAdjustment {
    add: 0.0,
    modulate: 1.0,
    saturation: 1.0,
};

#[test]
fn golden_lightgrid() {
    let grid = fixture();
    let styles = styles();
    let look = |point: Vec3| match lookup_q2_lightgrid(&grid, point) {
        Some(samples) => format!(
            "[{}]",
            samples
                .iter()
                .map(|s| s.style.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        None => "null".to_string(),
    };
    assert_eq!(look(v(0.0, 0.0, 0.0)), EXPECTED[0]);
    assert_eq!(look(v(1.0, 1.0, 1.0)), EXPECTED[1]);
    assert_eq!(look(v(2.0, 0.0, 0.0)), EXPECTED[2]);
    assert_eq!(
        fmt(q2_light_grid_point(
            &grid,
            v(0.5, 0.5, 0.5),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[3]
    );
    assert_eq!(
        fmt(q2_light_grid_point(
            &grid,
            v(0.0, 0.0, 0.0),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[4]
    );
    assert_eq!(
        fmt(q2_light_grid_point(
            &grid,
            v(0.25, 0.5, 0.75),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[5]
    );
    assert_eq!(
        fmt(q2_light_grid_point(
            &grid,
            v(99.0, 99.0, 99.0),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[6]
    );
    assert_eq!(
        fmt(q2_light_grid_point(
            &grid,
            v(0.5, 0.5, 0.5),
            &styles,
            Q2LightingAdjustment {
                add: 10.0,
                modulate: 0.5,
                saturation: 0.5
            }
        )),
        EXPECTED[7]
    );
    assert_eq!(
        fmt(Some(adjust_q2_lighting(
            v(100.0, 50.0, 25.0),
            Q2LightingAdjustment {
                add: 5.0,
                modulate: 2.0,
                saturation: 1.0
            }
        ))),
        EXPECTED[8]
    );
    assert_eq!(
        fmt(Some(adjust_q2_lighting(
            v(100.0, 50.0, 25.0),
            Q2LightingAdjustment {
                add: 5.0,
                modulate: 2.0,
                saturation: 0.5
            }
        ))),
        EXPECTED[9]
    );
    let node_grid = Q2Lightgrid {
        root: Q2LightgridChild::Node { index: 0 },
        nodes: vec![Q2LightgridNode {
            point: v(0.0, 0.0, 0.0),
            children: [
                Q2LightgridChild::Leaf { index: 0 },
                Q2LightgridChild::Occluded,
                Q2LightgridChild::Occluded,
                Q2LightgridChild::Occluded,
                Q2LightgridChild::Occluded,
                Q2LightgridChild::Occluded,
                Q2LightgridChild::Occluded,
                Q2LightgridChild::Occluded,
            ],
        }],
        ..grid.clone()
    };
    assert_eq!(
        fmt(q2_light_grid_point(
            &node_grid,
            v(-1.0, 0.0, 0.0),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[10]
    );
    assert_eq!(
        fmt(q2_light_grid_point(
            &node_grid,
            v(0.0, 0.0, 0.0),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[11]
    );
    let occluded = Q2Lightgrid {
        root: Q2LightgridChild::Occluded,
        ..grid.clone()
    };
    assert_eq!(
        fmt(q2_light_grid_point(
            &occluded,
            v(0.5, 0.5, 0.5),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[12]
    );
    let mut g255 = grid.clone();
    g255.samples[0] = Q2LightgridSample {
        style: 255,
        rgb: v(0.0, 0.0, 0.0),
    };
    assert_eq!(
        fmt(q2_light_grid_point(
            &g255,
            v(0.5, 0.5, 0.5),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[13]
    );
    let mut gstyle = grid.clone();
    gstyle.samples[0] = Q2LightgridSample {
        style: 9,
        rgb: v(0.0, 0.0, 0.0),
    };
    assert_eq!(
        fmt(q2_light_grid_point(
            &gstyle,
            v(0.5, 0.5, 0.5),
            &styles,
            DEFAULT_ADJ
        )),
        EXPECTED[14]
    );
}
