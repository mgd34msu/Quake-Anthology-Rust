// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the patch LOD port.

use super::*;
use quake_contracts::math::{Vec2, Vec3, Vec4};
#[path = "tests/patch_lod_goldens.rs"]
mod patch_lod_goldens;

fn f(x: f64) -> f32 {
    x as f32
}

fn vertex(x: f64, y: f64, z: f64) -> BspVertex {
    BspVertex {
        position: Vec3 {
            x: f(x),
            y: f(y),
            z: f(z),
        },
        tex_coord: Vec2 {
            x: f(x * 0.01),
            y: f(y * 0.01),
        },
        lightmap_coord: Vec2 {
            x: f(x * 0.02),
            y: f(y * 0.02),
        },
        normal: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
    }
}

fn make_mesh(width: i64, height: i64, point_at: impl Fn(i64, i64) -> BspVertex) -> PatchMesh {
    let mut vertices = Vec::new();
    for y in 0..height {
        for x in 0..width {
            vertices.push(point_at(x, y));
        }
    }
    let mut indices = Vec::new();
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let a = y * width + x;
            let b = a + width;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    PatchMesh {
        width,
        height,
        vertices,
        indices,
        width_lod_error: vec![0.0; width as usize],
        height_lod_error: vec![0.0; height as usize],
        is_temporary: false,
    }
}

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

fn vec_text(p: Vec3) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| js_num(f64::from(*c)))
        .collect::<Vec<_>>()
        .join(",")
}

fn mesh_text(mesh: &PatchMesh) -> String {
    format!(
        "{}x{}|{}|{}|{}|{}",
        mesh.width,
        mesh.height,
        mesh.vertices
            .iter()
            .map(|vertex| vec_text(vertex.position))
            .collect::<Vec<_>>()
            .join(";"),
        mesh.indices
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(","),
        mesh.width_lod_error
            .iter()
            .map(|e| js_num(*e))
            .collect::<Vec<_>>()
            .join(","),
        mesh.height_lod_error
            .iter()
            .map(|e| js_num(*e))
            .collect::<Vec<_>>()
            .join(","),
    )
}

fn err(result: Result<PatchMesh, String>) -> String {
    match result {
        Ok(_) => "ok".to_string(),
        Err(error) => format!("RangeError:{error}"),
    }
}

#[test]
fn patch_lod_oracle() {
    let observed: Vec<(String, String)> = vec![
        ("grid".into(), {
            let mesh = make_mesh(3, 3, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0));
            let grid = create_patch_grid(
                mesh,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3 {
                    x: 20.0,
                    y: 20.0,
                    z: 0.0,
                },
            );
            format!(
                "{{\"x\":{},\"y\":{},\"z\":{}}},{}",
                js_num(f64::from(grid.lod_origin.x)),
                js_num(f64::from(grid.lod_origin.y)),
                js_num(f64::from(grid.lod_origin.z)),
                js_num(grid.lod_radius)
            )
        }),
        (
            "insert-width".into(),
            mesh_text(
                &insert_patch_strip(
                    &make_mesh(3, 3, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0)),
                    Direction::Width,
                    1,
                    0,
                    Vec3 {
                        x: 15.0,
                        y: 5.0,
                        z: 1.0,
                    },
                    0.5,
                )
                .unwrap(),
            ),
        ),
        (
            "insert-height".into(),
            mesh_text(
                &insert_patch_strip(
                    &make_mesh(3, 3, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0)),
                    Direction::Height,
                    2,
                    1,
                    Vec3 {
                        x: 5.0,
                        y: 15.0,
                        z: 1.0,
                    },
                    0.25,
                )
                .unwrap(),
            ),
        ),
        (
            "insert-err".into(),
            err(insert_patch_strip(
                &make_mesh(3, 3, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0)),
                Direction::Width,
                0,
                0,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                0.0,
            )),
        ),
        ("select-full".into(), {
            let mut mesh = make_mesh(4, 4, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0));
            mesh.width_lod_error = vec![0.0, 0.1, 0.2, 0.0];
            mesh.height_lod_error = vec![0.0, 0.05, 0.15, 0.0];
            let grid = create_patch_grid(
                mesh,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3 {
                    x: 30.0,
                    y: 30.0,
                    z: 0.0,
                },
            );
            let selected = select_patch_lod(
                &grid,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 100.0,
                },
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -1.0,
                },
                100.0,
            );
            if selected == grid.mesh {
                "same".into()
            } else {
                "new".into()
            }
        }),
        ("select-dec".into(), {
            let mut mesh = make_mesh(4, 4, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0));
            mesh.width_lod_error = vec![0.0, 0.1, 0.2, 0.0];
            mesh.height_lod_error = vec![0.0, 0.05, 0.15, 0.0];
            let grid = create_patch_grid(
                mesh,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3 {
                    x: 30.0,
                    y: 30.0,
                    z: 0.0,
                },
            );
            mesh_text(&select_patch_lod(
                &grid,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 100.0,
                },
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -1.0,
                },
                5.0,
            ))
        }),
        ("prepared-count".into(), {
            let left = make_mesh(3, 5, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0));
            let right = make_mesh(3, 3, |x, y| {
                vertex(20.0 + x as f64 * 10.0, y as f64 * 20.0, 0.0)
            });
            let bounds_min = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let bounds_max = Vec3 {
                x: 20.0,
                y: 40.0,
                z: 0.0,
            };
            let mut count = -1i64;
            let mut on_stitched = |n: i64| count = n;
            let mut on_replaced = |_: usize, _: &PatchGrid| {};
            let grids = prepare_patch_grids(
                vec![
                    create_patch_grid(left, bounds_min, bounds_max),
                    create_patch_grid(right, bounds_min, bounds_max),
                ],
                &mut on_stitched,
                &mut on_replaced,
            );
            let _ = grids;
            count.to_string()
        }),
        ("prepared-0".into(), {
            let left = make_mesh(3, 5, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0));
            let right = make_mesh(3, 3, |x, y| {
                vertex(20.0 + x as f64 * 10.0, y as f64 * 20.0, 0.0)
            });
            let bounds_min = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let bounds_max = Vec3 {
                x: 20.0,
                y: 40.0,
                z: 0.0,
            };
            let mut on_stitched = |_: i64| {};
            let mut on_replaced = |_: usize, _: &PatchGrid| {};
            let grids = prepare_patch_grids(
                vec![
                    create_patch_grid(left, bounds_min, bounds_max),
                    create_patch_grid(right, bounds_min, bounds_max),
                ],
                &mut on_stitched,
                &mut on_replaced,
            );
            mesh_text(&grids[0].mesh)
        }),
        ("prepared-1".into(), {
            let left = make_mesh(3, 5, |x, y| vertex(x as f64 * 10.0, y as f64 * 10.0, 0.0));
            let right = make_mesh(3, 3, |x, y| {
                vertex(20.0 + x as f64 * 10.0, y as f64 * 20.0, 0.0)
            });
            let bounds_min = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let bounds_max = Vec3 {
                x: 20.0,
                y: 40.0,
                z: 0.0,
            };
            let mut on_stitched = |_: i64| {};
            let mut on_replaced = |_: usize, _: &PatchGrid| {};
            let grids = prepare_patch_grids(
                vec![
                    create_patch_grid(left, bounds_min, bounds_max),
                    create_patch_grid(right, bounds_min, bounds_max),
                ],
                &mut on_stitched,
                &mut on_replaced,
            );
            mesh_text(&grids[1].mesh)
        }),
    ];
    assert_eq!(observed.len(), patch_lod_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(patch_lod_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}

#[test]
fn tessellate_flat_grid() {
    let points: Vec<BspVertex> = (0..9)
        .map(|i| vertex((i % 3) as f64, (i / 3) as f64, 0.0))
        .collect();
    let mesh = tessellate_patch(&points, 3, 3, 4.0).unwrap();
    // A flat grid is linear in both axes: the middle column/row drop.
    assert_eq!(mesh.width, 2);
    assert_eq!(mesh.height, 2);
    assert_eq!(mesh.vertices.len(), 4);
    assert_eq!(mesh.indices.len(), 6);
}

#[test]
fn tessellate_rejects() {
    let points: Vec<BspVertex> = (0..9)
        .map(|i| vertex((i % 3) as f64, (i / 3) as f64, 0.0))
        .collect();
    assert!(tessellate_patch(&points, 4, 3, 4.0).is_err());
    assert!(tessellate_patch(&points[..8], 3, 3, 4.0).is_err());
    assert!(tessellate_patch(&points, 3, 3, f64::NAN).is_err());
}
