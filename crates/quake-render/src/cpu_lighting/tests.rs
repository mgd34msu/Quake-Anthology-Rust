use crate::cpu_lighting::{cull_triangle_lights, shade_q2_fragment, CpuLighting};
use crate::submissions::{BatchLighting, Q2FragmentLight, Q2ShadowProjection, Q2WorldPass};
use crate::triangle_kernel::Sample;
use quake_contracts::math::Vec3;

fn light_at(origin: Vec3, radius: f64) -> Q2FragmentLight {
    Q2FragmentLight {
        origin,
        radius,
        color: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        scale: 1.0,
        cone: None,
        fraction: None,
        shadow: Q2ShadowProjection::None,
    }
}

fn world(lights: Vec<Q2FragmentLight>) -> CpuLighting {
    CpuLighting {
        parameters: BatchLighting::Q2World {
            pass: Q2WorldPass::Texture,
            atlas: None,
            lights: std::rc::Rc::new(lights),
            world_positions: vec![Vec3::default(); 3],
            normals: vec![
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0
                };
                3
            ],
            shade_scale: None,
        },
        depth: None,
    }
}

#[test]
fn cull_keeps_overlapping_light() {
    let positions = [Vec3::default(); 3];
    let kept = cull_triangle_lights(
        &world(vec![light_at(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.5,
            },
            1.0,
        )]),
        &positions,
    )
    .expect("cull");
    let BatchLighting::Q2World { lights, .. } = &kept.parameters else {
        panic!("world");
    };
    assert_eq!(lights.len(), 1);
}

#[test]
fn cull_drops_far_light() {
    let positions = [Vec3::default(); 3];
    let kept = cull_triangle_lights(
        &world(vec![light_at(
            Vec3 {
                x: 1000.0,
                y: 0.0,
                z: 0.5,
            },
            1.0,
        )]),
        &positions,
    )
    .expect("cull");
    let BatchLighting::Q2World { lights, .. } = &kept.parameters else {
        panic!("world");
    };
    assert!(lights.is_empty());
}

#[test]
fn shade_vertex_multiplies_texel() {
    let lighting = CpuLighting {
        parameters: BatchLighting::Vertex,
        depth: None,
    };
    let out = shade_q2_fragment(
        &lighting,
        Vec3::default(),
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        quake_contracts::math::Vec4 {
            x: 0.5,
            y: 0.25,
            z: 0.125,
            w: 1.0,
        },
        &Sample {
            r: 0.5,
            g: 0.25,
            b: 0.125,
            a: 1.0,
        },
    )
    .expect("shade");
    assert_eq!(out.r, 0.25);
    assert_eq!(out.g, 0.0625);
    assert_eq!(out.b, 0.015625);
    assert_eq!(out.a, 1.0);
}

#[test]
fn shade_world_texture_adds_light() {
    let lighting = world(vec![light_at(
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.5,
        },
        1.0,
    )]);
    let out = shade_q2_fragment(
        &lighting,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        quake_contracts::math::Vec4 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
            w: 0.5,
        },
        &Sample {
            r: 0.5,
            g: 0.25,
            b: 0.125,
            a: 1.0,
        },
    )
    .expect("shade");
    assert_eq!(out.r, 0.25);
    assert_eq!(out.g, 0.125);
    assert_eq!(out.b, 0.0625);
    assert_eq!(out.a, 0.5);
}
