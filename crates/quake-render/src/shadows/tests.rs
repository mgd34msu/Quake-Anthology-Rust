// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::{geometry::Vec3f64, sprites::MaterialGeometry};
use quake_contracts::math::{Mat4, Vec3};

mod shadows_goldens;
use shadows_goldens::OBS;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn f16(values: &[f64; 16]) -> Mat4 {
    std::array::from_fn(|index| values[index] as f32)
}

fn js_num(n: f64) -> String {
    // JS `JSON.stringify` number formatting: shortest round-trip decimal,
    // plain below 1e21 and >= 1e-6, exponential otherwise with signed exp.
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

fn mat_text(values: &[f32]) -> String {
    values
        .iter()
        .map(|value| js_num(f64::from(*value)))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn atlas_resolution_matches_oracle() {
    for (key, expected) in OBS {
        let (requested, cap) = match *key {
            "res-512" => (512.0, 1024.0),
            "res-100" => (100.0, 1024.0),
            "res-0cap" => (5000.0, 0.0),
            "res-neg" => (-1.0, 256.0),
            _ => continue,
        };
        assert_eq!(
            js_num(shadow_map_resolution(requested, cap)),
            *expected,
            "{key}"
        );
    }
}

#[test]
fn pack_atlas_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "pack" => {
                let rects = pack_shadow_atlas(
                    &[(1024.0, 1024.0), (512.0, 512.0), (1024.0, 1024.0)],
                    2048.0,
                );
                let text = format!(
                    "[{}]",
                    rects
                        .iter()
                        .map(|rect| match rect {
                            Some(rect) => format!(
                                "{{\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
                                js_num(rect.x),
                                js_num(rect.y),
                                js_num(rect.width),
                                js_num(rect.height)
                            ),
                            None => "null".to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                );
                assert_eq!(&text, expected, "{key}");
            }
            "pack-over" | "pack-zero" => {
                let extent = if *key == "pack-over" {
                    (4096.0, 100.0)
                } else {
                    (0.0, 100.0)
                };
                assert_eq!(pack_shadow_atlas(&[extent], 2048.0), vec![None], "{key}");
            }
            _ => {}
        }
    }
}

#[test]
fn shadow_matrix_matches_oracle() {
    let a = f16(&[
        2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 1.0,
    ]);
    let b = f16(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 3.0, 4.0, 5.0, 1.0,
    ]);
    for (key, expected) in OBS {
        if *key == "mult" {
            assert_eq!(
                mat_text(&shadow_matrix_multiply(&a, &b)),
                *expected,
                "{key}"
            );
        }
        if *key == "proj" {
            let projected = shadow_project(&a, v(10.0, 20.0, 30.0));
            let text = format!(
                "{{\"x\":{},\"y\":{},\"z\":{},\"w\":{}}}",
                js_num(projected[0]),
                js_num(projected[1]),
                js_num(projected[2]),
                js_num(projected[3])
            );
            assert_eq!(&text, expected, "{key}");
        }
    }
}

#[test]
fn cone_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "fov-1" => assert_eq!(js_num(shadow_cone_fov(1.0)), *expected, "{key}"),
            "fov-05" => assert_eq!(js_num(shadow_cone_fov(0.5)), *expected, "{key}"),
            "cone" => {
                let light = Q2FragmentLight {
                    origin: v(10.0, 20.0, 30.0),
                    radius: 500.0,
                    scale: 1.0,
                    shadow: Q2ShadowKind::None,
                    cone: Some(LightCone {
                        direction: v(0.0, 0.0, -1.0),
                        cos_half_angle: 0.8,
                    }),
                };
                let matrix = shadow_cone_matrix(&light).unwrap();
                assert_eq!(mat_text(&matrix), *expected, "{key}");
            }
            "cone-null" => {
                let light = Q2FragmentLight {
                    origin: v(0.0, 0.0, 0.0),
                    radius: 100.0,
                    scale: 1.0,
                    cone: None,
                    shadow: Q2ShadowKind::None,
                };
                assert_eq!(
                    shadow_cone_matrix(&light).unwrap_err(),
                    "A cone projection requires a spotlight direction",
                    "{key}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn caster_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "caster" => {
                let caster = shadow_caster(
                    v(0.0, 0.0, 0.0),
                    vec![ShadowMesh {
                        positions: vec![v(3.0, 4.0, 0.0), v(-5.0, 0.0, 0.0)],
                        indices: vec![0, 1],
                    }],
                );
                assert_eq!(js_num(caster.radius), "5", "{key}");
                assert_eq!(caster.meshes.len(), 1, "{key}");
            }
            "caster-zero" => {
                let caster = shadow_caster(v(0.0, 0.0, 0.0), vec![]);
                assert_eq!(js_num(caster.radius), *expected, "{key}");
            }
            "mesh" => {
                let mesh = shadow_mesh(&MaterialGeometry {
                    vertices: vec![crate::sprites::MaterialVertex {
                        position: v(1.0, 2.0, 3.0),
                        normal: v(0.0, 0.0, 1.0),
                        tex_coord: quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                        lightmap_coord: quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                        color: quake_contracts::math::Vec4 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                            w: 0.0,
                        },
                    }],
                    indices: vec![0],
                });
                assert_eq!(mesh.positions.len(), 1, "{key}");
                assert_eq!(mesh.indices, vec![0], "{key}");
            }
            _ => {}
        }
    }
}

#[test]
fn filter_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "filter-in" | "filter-out" | "filter-none" | "filter-bad" => {
                let filter = match *key {
                    "filter-none" => shadow_body_filter(&[]),
                    "filter-bad" => shadow_body_filter(&[Q2SceneLight {
                        origin: v(0.0, 0.0, 0.0),
                        radius: 100.0,
                        shadow_cast: false,
                        cone: None,
                    }]),
                    _ => shadow_body_filter(&[Q2SceneLight {
                        origin: v(0.0, 0.0, 0.0),
                        radius: 100.0,
                        shadow_cast: true,
                        cone: None,
                    }]),
                };
                let sphere = match *key {
                    "filter-in" => ShadowSphere {
                        origin: v(10.0, 0.0, 0.0),
                        radius: 20.0,
                    },
                    "filter-out" => ShadowSphere {
                        origin: v(200.0, 0.0, 0.0),
                        radius: 20.0,
                    },
                    _ => ShadowSphere {
                        origin: v(0.0, 0.0, 0.0),
                        radius: 20.0,
                    },
                };
                assert_eq!(filter(sphere).to_string(), *expected, "{key}");
            }
            "faces" => {
                let text = Q2_SHADOW_CUBE_FACES
                    .iter()
                    .map(|face| {
                        format!(
                            "{},{},{}",
                            js_num(f64::from(face.forward.x)),
                            js_num(f64::from(face.forward.y)),
                            js_num(f64::from(face.forward.z))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                assert_eq!(&text, expected, "{key}");
            }
            _ => {}
        }
    }
}

#[test]
fn pass_core_matches_oracle() {
    use crate::submissions::Rect;
    use shadows_goldens::PASS_OBS;
    let quad = ShadowMesh {
        positions: vec![
            v(0.0, 0.0, 0.0),
            v(100.0, 0.0, 0.0),
            v(100.0, 100.0, 0.0),
            v(0.0, 100.0, 0.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let light = Q2FragmentLight {
        origin: v(50.0, 50.0, 50.0),
        radius: 100.0,
        scale: 1.0,
        cone: None,
        shadow: Q2ShadowKind::None,
    };
    let caster = ShadowCaster {
        origin: v(50.0, 50.0, 10.0),
        radius: mesh_sphere(&quad).radius,
        meshes: vec![quad.clone()],
    };
    let matrix = view(light.origin, &Q2_SHADOW_CUBE_FACES[0]);
    let projection = shadow_matrix_multiply(&perspective(90.0, light.radius), &matrix);
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: 256.0,
        height: 256.0,
    };
    let world_draws = vec![shadow_draw(&quad, &projection, false)];
    let pass = depth_pass(
        &ShadowCandidate {
            index: 0,
            light,
            face: 256.0,
            casters: vec![caster.clone()],
        },
        viewport,
        &projection,
        world_draws,
        None,
    );
    let candidate = ShadowCandidate {
        index: 0,
        light,
        face: 256.0,
        casters: vec![],
    };
    let fit_out = fit_shadow_candidates(&mut [candidate.clone()]);
    for (key, expected) in PASS_OBS {
        match *key {
            "pass-cube" => {
                let head = pass
                    .draws
                    .iter()
                    .take(2)
                    .map(|draw| {
                        let p = &draw.positions[..4];
                        format!(
                            "{},{},{},{}|{}|{}|{},{}",
                            js_num(p[0]),
                            js_num(p[1]),
                            js_num(p[2]),
                            js_num(p[3]),
                            draw.indices
                                .iter()
                                .map(|i| i.to_string())
                                .collect::<Vec<_>>()
                                .join(","),
                            match draw.cull {
                                crate::submissions::CullMode::None => "none",
                                crate::submissions::CullMode::Back => "back",
                                crate::submissions::CullMode::Front => "front",
                            },
                            js_num(draw.polygon_offset.unwrap().0),
                            js_num(draw.polygon_offset.unwrap().1),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                assert_eq!(
                    format!(
                        "draws={} clear={} head={}",
                        pass.draws.len(),
                        js_num(pass.clear_depth.unwrap_or(f64::NAN)),
                        head
                    ),
                    *expected,
                    "{key}"
                );
            }
            "pass-fit" => {
                let text = fit_out
                    .iter()
                    .map(|slot| match slot {
                        Some(rect) => format!(
                            "{},{},{},{}",
                            js_num(rect.x),
                            js_num(rect.y),
                            js_num(rect.width),
                            js_num(rect.height)
                        ),
                        None => "null".to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                assert_eq!(text, *expected, "{key}");
            }
            _ => {}
        }
    }
}

fn quality_clock() -> crate::resources::MediaClock {
    crate::resources::MediaClock {
        sample: std::rc::Rc::new(|| std::f64::consts::PI),
    }
}

fn test_registry() -> std::rc::Rc<crate::resources::SceneImageRegistry> {
    let session = quake_contracts::create_identity_owner("shadows-test")
        .session()
        .clone();
    crate::resources::SceneImageRegistry::new(
        std::rc::Rc::new(crate::resources::RendererResourceOwner {
            session,
            generation: 1,
        }),
        quality_clock(),
    )
}

fn scene_test_light(cone: Option<LightCone>) -> SceneLight {
    SceneLight {
        origin: v(50.0, 50.0, 50.0),
        color: v(1.0, 1.0, 1.0),
        radius: 100.0,
        additive: false,
        profile: SceneLightProfile::Q2 {
            scale: 1.0,
            cone,
            shadow: Q2SceneShadow::Cast { resolution: 256.0 },
        },
    }
}

fn scene_quad() -> ShadowMesh {
    ShadowMesh {
        positions: vec![
            v(0.0, 0.0, 0.0),
            v(100.0, 0.0, 0.0),
            v(100.0, 100.0, 0.0),
            v(0.0, 100.0, 0.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

#[test]
fn q2_scene_prepare_matches_oracle() {
    use crate::resources::SceneImageRegistry;
    use shadows_goldens::SCENE_OBS;
    let registry = test_registry();
    let mut scene = Q2ShadowScene::new(&registry);
    let quad = scene_quad();
    let casters = vec![ShadowCaster {
        origin: v(50.0, 50.0, 10.0),
        radius: mesh_sphere(&quad).radius,
        meshes: vec![quad.clone()],
    }];
    let enabled = ShadowAtlasOptions {
        enabled: true,
        resolution_cap: None,
    };
    for (key, _expected) in SCENE_OBS {
        match *key {
            "scene-cube" => {
                let prepared = scene
                    .prepare(
                        &registry,
                        &[scene_test_light(None)],
                        &ShadowWorldInput::Meshes(std::slice::from_ref(&quad)),
                        &casters,
                        &enabled,
                    )
                    .unwrap();
                let passes = match &prepared.operations[..] {
                    [crate::submissions::RenderOperation::DepthAtlas { passes, .. }] => {
                        passes.len()
                    }
                    _ => 0,
                };
                assert_eq!(passes, 6, "{key}");
                assert_eq!(prepared.stats.faces_rendered, 6, "{key}");
                assert_eq!(prepared.stats.lights, 1, "{key}");
                assert_eq!(prepared.stats.cached_lights, 0, "{key}");
                assert_eq!(prepared.stats.rebuilt_lights, 1, "{key}");
                assert_eq!(prepared.stats.entity_casters, 1, "{key}");
                assert!(prepared.atlas.is_some(), "{key}");
                assert_eq!(prepared.lights.len(), 1, "{key}");
                assert!(matches!(prepared.lights[0].shadow, Q2ShadowKind::Project));
            }
            "scene-cached" => {
                let prepared = scene
                    .prepare(
                        &registry,
                        &[scene_test_light(None)],
                        &ShadowWorldInput::Meshes(std::slice::from_ref(&quad)),
                        &casters,
                        &enabled,
                    )
                    .unwrap();
                assert_eq!(prepared.operations.len(), 0, "{key}");
                assert_eq!(prepared.stats.cached_lights, 1, "{key}");
                assert_eq!(prepared.stats.rebuilt_lights, 0, "{key}");
                assert_eq!(prepared.stats.faces_rendered, 0, "{key}");
            }
            "scene-cone" => {
                let prepared = scene
                    .prepare(
                        &registry,
                        &[scene_test_light(Some(LightCone {
                            direction: v(0.0, 0.0, -1.0),
                            cos_half_angle: 0.5,
                        }))],
                        &ShadowWorldInput::Meshes(std::slice::from_ref(&quad)),
                        &casters,
                        &enabled,
                    )
                    .unwrap();
                assert_eq!(prepared.stats.faces_rendered, 1, "{key}");
                assert_eq!(prepared.stats.rebuilt_lights, 1, "{key}");
            }
            "scene-off" => {
                let off = ShadowAtlasOptions {
                    enabled: false,
                    resolution_cap: None,
                };
                let prepared = scene
                    .prepare(
                        &registry,
                        &[scene_test_light(None)],
                        &ShadowWorldInput::Meshes(std::slice::from_ref(&quad)),
                        &casters,
                        &off,
                    )
                    .unwrap();
                assert_eq!(prepared.operations.len(), 0, "{key}");
                assert!(prepared.atlas.is_none(), "{key}");
                assert_eq!(prepared.stats.lights, 0, "{key}");
            }
            _ => {}
        }
    }
}

#[test]
fn digest_matches_oracle() {
    use shadows_goldens::DIGEST_OBS;
    let quad = ShadowMesh {
        positions: vec![
            v(0.0, 0.0, 0.0),
            v(100.0, 0.0, 0.0),
            v(100.0, 100.0, 0.0),
            v(0.0, 100.0, 0.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let small = ShadowMesh {
        positions: vec![v(1.0, 2.0, 3.0), v(-0.5, 0.25, 4.0)],
        indices: vec![0, 1],
    };
    for (key, expected) in DIGEST_OBS {
        match *key {
            "digest-quad" => {
                let world = StaticShadowWorld::new(vec![quad.clone()]);
                assert_eq!(world.digest(), *expected, "{key}");
                assert_eq!(world.digest(), *expected, "{key} (cached)");
                assert_eq!(world.meshes().len(), 1, "{key}");
            }
            "digest-empty" => {
                let world = StaticShadowWorld::new(Vec::new());
                assert_eq!(world.digest(), *expected, "{key}");
            }
            "digest-multi" => {
                let world = StaticShadowWorld::new(vec![quad.clone(), small.clone(), quad.clone()]);
                assert_eq!(world.digest(), *expected, "{key}");
            }
            "digest-caster" => {
                let caster = shadow_caster(v(0.0, 0.0, 0.0), vec![small.clone()]);
                assert_eq!(js_num(caster.radius), *expected, "{key}");
            }
            _ => {}
        }
    }
}

#[test]
fn vec3f64_round_trip() {
    let value = Vec3f64::from(v(1.0, 2.0, 3.0));
    assert_eq!(value.x, 1.0);
    assert_eq!(value.y, 2.0);
    assert_eq!(value.z, 3.0);
}
