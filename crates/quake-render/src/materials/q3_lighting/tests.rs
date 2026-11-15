// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_contracts::math::{Bounds, Vec3};
use std::panic::{catch_unwind, AssertUnwindSafe};

mod qlight_goldens;
use qlight_goldens::OBS;

fn fmt15(value: f64) -> String {
    // Number.prototype.toPrecision(15): exactly 15 significant digits.
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let text = format!("{value:.14e}"); // d.dddddddddddddd e exp
    let (mant, exp) = text.split_once('e').expect("scientific");
    let exponent: i32 = exp.parse().expect("exponent");
    let negative = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let point = exponent + 1;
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

fn vec(v: Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn err<T, F: FnOnce() -> T>(f: F) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => "ok".to_string(),
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                text.to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            format!(
                "RangeError:{}",
                message.trim().split('\n').next().unwrap_or("")
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pt<T: Into<f64>>(ax: T, dx: T, ay: T, dy: T, az: T, dz: T, lx: T, ly: T) -> Q3LightGridPoint {
    let (ax, dx, ay, dy, az, dz, lx, ly) = (
        ax.into(),
        dx.into(),
        ay.into(),
        dy.into(),
        az.into(),
        dz.into(),
        lx.into(),
        ly.into(),
    );
    Q3LightGridPoint {
        ambient: Vec3f64 {
            x: ax,
            y: ay,
            z: az,
        },
        directed: Vec3f64 {
            x: dx,
            y: dy,
            z: dz,
        },
        lat_long: Vec2f64 { x: lx, y: ly },
    }
}

fn bounds() -> Bounds {
    Bounds {
        min: Vec3 {
            x: -64.0,
            y: -64.0,
            z: -128.0,
        },
        max: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    }
}

fn mkmap(points: Vec<Q3LightGridPoint>, entities: Vec<Vec<(String, String)>>) -> LightingMap {
    LightingMap {
        light_grid: points,
        models: vec![bounds()],
        entity_records: entities,
    }
}

fn empty_entities() -> Vec<Vec<(String, String)>> {
    vec![Vec::new()]
}

fn grid1() -> Vec<Q3LightGridPoint> {
    vec![
        pt(100, 40, 50, 20, 30, 10, 10, 20),
        pt(120, 44, 60, 22, 36, 12, 30, 40),
        pt(110, 42, 55, 21, 33, 11, 50, 60),
        pt(130, 46, 65, 23, 39, 13, 70, 80),
        pt(90, 38, 45, 18, 27, 9, 90, 100),
        pt(140, 48, 70, 24, 42, 14, 110, 120),
        pt(95, 39, 48, 19, 29, 10, 130, 140),
        pt(125, 45, 63, 23, 38, 13, 150, 160),
    ]
}

fn test_grid() -> LightGrid {
    prepare_light_grid(&mkmap(grid1(), empty_entities()), 0.0, 0.0)
        .0
        .expect("valid grid")
}

fn scales(ambient: f64, directed: f64) -> LightingScales {
    LightingScales {
        ambient_scale: ambient,
        directed_scale: directed,
    }
}

fn ids_axis() -> [Vec3f64; 3] {
    [
        Vec3f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3f64 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    ]
}

fn entity(render_flags: i32) -> LightingEntity {
    LightingEntity {
        origin: Vec3f64 {
            x: -32.0,
            y: -32.0,
            z: -64.0,
        },
        lighting_origin: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: ids_axis(),
        render_flags,
    }
}

fn state() -> EntityLightingState {
    EntityLightingState {
        ambient_scale: 1.0,
        directed_scale: 1.0,
        grid: Some(test_grid()),
        no_world_model: false,
        identity_light: 1.0,
        identity_light_byte: 255.0,
        sun_direction: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        dynamic_lights: Vec::new(),
    }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    // prep0
    {
        let (grid, diagnostics) = prepare_light_grid(&mkmap(grid1(), empty_entities()), 0.0, 0.0);
        let grid = grid.expect("prep0 grid");
        let samples = grid
            .samples
            .iter()
            .map(|s| {
                format!(
                    "{}/{}/{},{}",
                    vec(s.ambient),
                    vec(s.directed),
                    fmt15(s.lat_long.x),
                    fmt15(s.lat_long.y)
                )
            })
            .collect::<Vec<_>>()
            .join(";");
        got.push(format!(
            "prep0|{}|{}|{}|{}|{}|{}",
            vec(grid.origin),
            vec(grid.size),
            vec(grid.inverse_size),
            vec(grid.bounds),
            samples,
            diagnostics.join(",")
        ));
    }
    // prep-shift-mismatch
    {
        let (_, diagnostics) = prepare_light_grid(
            &mkmap(vec![pt(200, 100, 10, 5, 3, 2, 1, 2)], empty_entities()),
            1.0,
            0.0,
        );
        got.push(format!("prep-shift-mismatch|{diagnostics:?}"));
    }
    // prep1
    {
        let big = vec![
            pt(200, 100, 10, 5, 3, 2, 1, 2),
            pt(4, 8, 16, 32, 64, 128, 0, 0),
            pt(1, 1, 1, 1, 1, 1, 0, 0),
            pt(2, 2, 2, 2, 2, 2, 0, 0),
            pt(3, 3, 3, 3, 3, 3, 0, 0),
            pt(5, 5, 5, 5, 5, 5, 0, 0),
            pt(6, 6, 6, 6, 6, 6, 0, 0),
            pt(7, 7, 7, 7, 7, 7, 0, 0),
        ];
        let (grid, _) = prepare_light_grid(&mkmap(big, empty_entities()), 1.0, 0.0);
        let grid = grid.expect("prep1 grid");
        got.push(format!(
            "prep1|{}",
            grid.samples
                .iter()
                .map(|s| format!("{}/{}", vec(s.ambient), vec(s.directed)))
                .collect::<Vec<_>>()
                .join(";")
        ));
    }
    // prep errors
    got.push(format!(
        "prep-badshift|{}",
        err(|| prepare_light_grid(&mkmap(grid1(), empty_entities()), 16.0, 0.0))
    ));
    got.push(format!(
        "prep-nonint|{}",
        err(|| prepare_light_grid(&mkmap(grid1(), empty_entities()), 0.5, 0.0))
    ));
    got.push(format!(
        "prep-nomodel|{}",
        err(|| prepare_light_grid(
            &LightingMap {
                light_grid: Vec::new(),
                models: Vec::new(),
                entity_records: empty_entities()
            },
            0.0,
            0.0
        ))
    ));
    {
        let (_, diagnostics) = prepare_light_grid(
            &mkmap(
                grid1(),
                vec![vec![("gridsize".to_string(), "0 64 128".to_string())]],
            ),
            0.0,
            0.0,
        );
        got.push(format!("prep-zero|{diagnostics:?}"));
    }
    // prep-hex
    {
        let pts = vec![pt(10, 5, 10, 5, 10, 5, 0, 0); 8];
        let ents = vec![vec![
            ("gridsize".to_string(), "0x20 0x18 96".to_string()),
            ("GRIDSIZE".to_string(), "64 64".to_string()),
        ]];
        let (grid, diagnostics) = prepare_light_grid(&mkmap(pts, ents), 0.0, 0.0);
        match grid {
            Some(grid) => got.push(format!(
                "prep-hex|{}|{}|{}|{}",
                vec(grid.size),
                vec(grid.bounds),
                vec(grid.origin),
                diagnostics.join(",")
            )),
            None => got.push(format!("prep-hex|null|{}", diagnostics.join(","))),
        }
    }
    // prep-hexp
    {
        let pts = vec![pt(10, 5, 10, 5, 10, 5, 0, 0); 1870];
        let ents = vec![vec![(
            "gridsize".to_string(),
            "0x1.8p1 0x10 0x8".to_string(),
        )]];
        let (grid, diagnostics) = prepare_light_grid(&mkmap(pts, ents), 0.0, 0.0);
        match grid {
            Some(grid) => got.push(format!(
                "prep-hexp|{}|{}|{}|{}",
                vec(grid.size),
                vec(grid.bounds),
                vec(grid.origin),
                diagnostics.join(",")
            )),
            None => got.push(format!("prep-hexp|null|{}", diagnostics.join(","))),
        }
    }
    // prep-inv
    {
        let map = LightingMap {
            light_grid: Vec::new(),
            models: vec![Bounds {
                min: Vec3 {
                    x: 32.0,
                    y: -64.0,
                    z: -128.0,
                },
                max: Vec3 {
                    x: -64.0,
                    y: 0.0,
                    z: 0.0,
                },
            }],
            entity_records: empty_entities(),
        };
        let (_, diagnostics) = prepare_light_grid(&map, 0.0, 0.0);
        got.push(format!("prep-inv|{diagnostics:?}"));
    }
    let grid = test_grid();
    // lfp-mid
    {
        let s = light_for_point(
            Some(&grid),
            Vec3f64 {
                x: -32.0,
                y: -32.0,
                z: -64.0,
            },
            &scales(1.0, 1.0),
        )
        .expect("sample");
        got.push(format!(
            "lfp-mid|{}|{}|{}",
            vec(s.ambient_light),
            vec(s.directed_light),
            vec(s.light_dir)
        ));
    }
    // lfp-scales
    {
        let s = light_for_point(
            Some(&grid),
            Vec3f64 {
                x: -80.5,
                y: -17.75,
                z: -88.0,
            },
            &scales(0.5, 2.0),
        )
        .expect("sample");
        got.push(format!(
            "lfp-scales|{}|{}|{}",
            vec(s.ambient_light),
            vec(s.directed_light),
            vec(s.light_dir)
        ));
    }
    // lfp-far / lfp-edge
    for (key, x, y, z) in [
        ("lfp-far", 500.0, 500.0, 500.0),
        ("lfp-edge", 33.0, 0.0, 0.0),
    ] {
        let s =
            light_for_point(Some(&grid), Vec3f64 { x, y, z }, &scales(1.0, 1.0)).expect("sample");
        got.push(format!(
            "{key}|{}|{}|{}",
            vec(s.ambient_light),
            vec(s.directed_light),
            vec(s.light_dir)
        ));
    }
    // lfp-rescale
    {
        let mut sparse = vec![pt(0, 0, 0, 0, 0, 0, 10, 20); 8];
        sparse[1] = pt(100, 40, 50, 20, 30, 10, 30, 40);
        let g = prepare_light_grid(&mkmap(sparse, empty_entities()), 0.0, 0.0)
            .0
            .expect("grid");
        let s = light_for_point(
            Some(&g),
            Vec3f64 {
                x: -32.0,
                y: -32.0,
                z: -64.0,
            },
            &scales(1.0, 1.0),
        )
        .expect("sample");
        got.push(format!(
            "lfp-rescale|{}|{}|{}",
            vec(s.ambient_light),
            vec(s.directed_light),
            vec(s.light_dir)
        ));
    }
    // lfp-zero
    {
        let zero = vec![pt(0, 0, 0, 0, 0, 0, 10, 20); 8];
        let g = prepare_light_grid(&mkmap(zero, empty_entities()), 0.0, 0.0)
            .0
            .expect("grid");
        let s = light_for_point(
            Some(&g),
            Vec3f64 {
                x: -32.0,
                y: -32.0,
                z: -64.0,
            },
            &scales(1.0, 1.0),
        )
        .expect("sample");
        got.push(format!(
            "lfp-zero|{}|{}|{}",
            vec(s.ambient_light),
            vec(s.directed_light),
            vec(s.light_dir)
        ));
    }
    got.push(format!(
        "lfp-null|{}",
        match light_for_point(None, Vec3f64::default(), &scales(1.0, 1.0)) {
            Some(_) => "sample",
            None => "null",
        }
    ));
    got.push(format!(
        "lfp-nan|{}",
        err(|| light_for_point(
            Some(&grid),
            Vec3f64 {
                x: f64::NAN,
                y: 0.0,
                z: 0.0
            },
            &scales(1.0, 1.0)
        ))
    ));
    // setupEntityLighting observations
    {
        let st = state();
        let r = setup_entity_lighting(&entity(0), &st, None, None);
        got.push(format!(
            "sel-basic|{}|{}|{}|{:x}",
            vec(r.ambient_light),
            vec(r.directed_light),
            vec(r.light_dir),
            r.ambient_light_int
        ));
        let r = setup_entity_lighting(&entity(128), &st, None, None);
        got.push(format!(
            "sel-origin|{}|{}|{}|{:x}",
            vec(r.ambient_light),
            vec(r.directed_light),
            vec(r.light_dir),
            r.ambient_light_int
        ));
        let mut clamped = state();
        clamped.identity_light_byte = 30.0;
        let r = setup_entity_lighting(&entity(0), &clamped, None, None);
        got.push(format!(
            "sel-clamp|{}|{:x}",
            vec(r.ambient_light),
            r.ambient_light_int
        ));
        let mut fallback = state();
        fallback.no_world_model = true;
        fallback.identity_light = 0.75;
        let r = setup_entity_lighting(&entity(0), &fallback, None, None);
        got.push(format!(
            "sel-fallback|{}|{}|{}|{:x}",
            vec(r.ambient_light),
            vec(r.directed_light),
            vec(r.light_dir),
            r.ambient_light_int
        ));
        let mut dlight = state();
        dlight.dynamic_lights = vec![DynamicLight {
            origin: Vec3f64 {
                x: -32.0,
                y: -32.0,
                z: 36.0,
            },
            radius: 100.0,
            color: Vec3f64 {
                x: 200.0,
                y: 100.0,
                z: 50.0,
            },
            additive: false,
        }];
        let r = setup_entity_lighting(&entity(0), &dlight, None, None);
        got.push(format!(
            "sel-dlight|{}|{}|{}|{:x}",
            vec(r.ambient_light),
            vec(r.directed_light),
            vec(r.light_dir),
            r.ambient_light_int
        ));
        let yaw = entity(0);
        let yaw = LightingEntity {
            axis: [
                Vec3f64 {
                    x: 0.0,
                    y: -1.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            ],
            ..yaw
        };
        let r = setup_entity_lighting(&yaw, &st, None, None);
        got.push(format!(
            "sel-axis|{}|{:x}",
            vec(r.light_dir),
            r.ambient_light_int
        ));
        let mut logs: Vec<String> = Vec::new();
        {
            let mut diag = |text: String| logs.push(text);
            let r = setup_entity_lighting(&entity(4), &st, None, Some(&mut diag));
            got.push(format!("sel-diag|{logs:?}|{:x}", r.ambient_light_int));
        }
        let mut logs2: Vec<String> = Vec::new();
        {
            let mut diag = |text: String| logs2.push(text);
            // disabled diagnostics: no call
            let _ = setup_entity_lighting(&entity(4), &st, None, None);
            let _ = &mut diag;
        }
        got.push(format!("sel-diagoff|{logs2:?}"));
        let mut noworld = state();
        noworld.no_world_model = true;
        let r = setup_entity_lighting(&entity(0), &noworld, None, None);
        got.push(format!(
            "sel-nf|{}|{:x}",
            err(|| light_for_point(
                Some(&grid),
                Vec3f64 {
                    x: f64::INFINITY,
                    y: 0.0,
                    z: 0.0
                },
                &scales(1.0, 1.0)
            )),
            r.ambient_light_int
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
