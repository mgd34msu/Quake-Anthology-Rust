// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::shadows::{LightCone, Q2FragmentLight, Q2ShadowKind};
use quake_contracts::math::Vec3;

// q3Lightmap: 128x128 RGB with shift, max-capping normalize.
#[test]
fn q3_lightmap_packing() {
    let bytes = vec![100u8; 128 * 128 * 3];
    let pixels = q3_lightmap(&bytes, 0).expect("pack");
    assert_eq!(pixels.len(), 128 * 128 * 4);
    assert_eq!(pixels[0], 100);
    assert_eq!(pixels[1], 100);
    assert_eq!(pixels[2], 100);
    assert_eq!(pixels[3], 255);
    // Empty input errors.
    assert_eq!(
        q3_lightmap(&[0u8; 4], 0),
        Err("Q3 lightmap must contain 128x128 RGB samples".to_string())
    );
    // Shift scales: 1<<2 with cap at 255.
    let bytes = vec![255u8; 128 * 128 * 3];
    let pixels = q3_lightmap(&bytes, 2).expect("cap");
    assert_eq!(pixels[0], 255, "1020 capped to 255 by max normalize");
    let bytes = vec![8u8; 128 * 128 * 3];
    let pixels = q3_lightmap(&bytes, 4).expect("shift");
    assert_eq!(pixels[0], 128);
}

#[test]
fn default_styles() {
    let q1 = q1_default_styles();
    assert_eq!(q1.len(), 256);
    assert_eq!(q1[0], 256.0);
    assert_eq!(q1[255], 256.0);
    let q2 = q2_default_styles();
    assert_eq!(q2.len(), 256);
    assert_eq!((q2[0].rgb.x, q2[0].rgb.y, q2[0].rgb.z), (1.0, 1.0, 1.0));
    assert_eq!(q2[0].white, 3.0);
}

#[test]
fn fragment_lights_filter_modulate() {
    let lights = vec![
        Q2FragmentLight {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 100.0,
            scale: 2.0,
            cone: None,
            shadow: Q2ShadowKind::None,
        },
        Q2FragmentLight {
            origin: Vec3 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 100.0,
            scale: 0.5,
            cone: Some(LightCone {
                direction: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -1.0,
                },
                cos_half_angle: 0.5,
            }),
            shadow: Q2ShadowKind::None,
        },
        Q2FragmentLight {
            origin: Vec3 {
                x: 20.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 100.0,
            scale: 3.0,
            cone: None,
            shadow: Q2ShadowKind::Project,
        },
    ];
    let all: Vec<f64> = fragment_lights(&lights, 2.5, false)
        .iter()
        .map(|l| l.scale)
        .collect();
    assert_eq!(all, vec![5.0, 1.25, 7.5]);
    let shaded: Vec<f64> = fragment_lights(&lights, 2.5, true)
        .iter()
        .map(|l| l.scale)
        .collect();
    assert_eq!(shaded, vec![1.25, 7.5]);
    // q2LightModulate undefined defaults to 1.
    let plain: Vec<f64> = fragment_lights(&lights, 1.0, false)
        .iter()
        .map(|l| l.scale)
        .collect();
    assert_eq!(plain, vec![2.0, 0.5, 3.0]);
}

#[test]
fn surface_admission_empty() {
    let admission = create_world_surface_admission();
    assert!(admission.view_is_source_order);
    assert!(admission.world_operations.is_empty());
    assert!(admission.submitted_surfaces.is_empty());
    assert_eq!(admission.world_visibility_empty_count, 0);
}

#[test]
fn world_index_error() {
    let values = vec![1, 2, 3];
    assert_eq!(world_at(&values, 1), Ok(&2));
    assert_eq!(
        world_at(&values, 3),
        Err("Scene world index 3 outside 3".to_string())
    );
}

fn test_camera() -> SceneCamera {
    SceneCamera {
        origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        axis: quake_contracts::math::Axis {
            forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
        },
        projection: crate::view::perspective_projection(90.0, 90.0, 2000.0, None)
            .expect("projection"),
        clip: crate::view::ClipKind::None,
    }
}

fn test_bounds(min: Vec3, max: Vec3) -> quake_contracts::math::Bounds {
    quake_contracts::math::Bounds { min, max }
}

// Oracle: world.ts `localBoxCulled` — a box ahead of the camera is
// visible, a box behind is culled by the side planes.
#[test]
fn local_box_culled_ahead_behind() {
    let camera = test_camera();
    let ahead = test_bounds(
        Vec3 { x: 10.0, y: -1.0, z: -1.0 },
        Vec3 { x: 12.0, y: 1.0, z: 1.0 },
    );
    let behind = test_bounds(
        Vec3 { x: -12.0, y: -1.0, z: -1.0 },
        Vec3 { x: -10.0, y: 1.0, z: 1.0 },
    );
    let far_side = test_bounds(
        Vec3 { x: 10.0, y: 100.0, z: -1.0 },
        Vec3 { x: 12.0, y: 101.0, z: 1.0 },
    );
    assert!(!local_box_culled(&ahead, &camera, None).expect("ahead"));
    assert!(local_box_culled(&behind, &camera, None).expect("behind"));
    assert!(local_box_culled(&far_side, &camera, None).expect("side"));
}

// Oracle: world.ts `surfaceCulled` planar branch — culls when the
// viewer is more than 8 units past the plane on the culled side; the
// dead zone around the plane culls neither.
#[test]
fn planar_culled_offsets() {
    let plane = quake_contracts::math::Plane {
        normal: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
        distance: 0.0,
    };
    let front_side = Vec3 { x: 20.0, y: 0.0, z: 0.0 };
    assert!(!planar_culled(front_side, &plane, true));
    assert!(planar_culled(front_side, &plane, false));
    let back_side = Vec3 { x: -20.0, y: 0.0, z: 0.0 };
    assert!(planar_culled(back_side, &plane, true));
    assert!(!planar_culled(back_side, &plane, false));
    let dead_zone = Vec3 { x: 5.0, y: 0.0, z: 0.0 };
    assert!(!planar_culled(dead_zone, &plane, true));
    assert!(!planar_culled(dead_zone, &plane, false));
}

// Oracle: world.ts `frontendLightMask` — zero incoming short-circuits,
// flare/skip surfaces drop lights, triangles keep the mask.
#[test]
fn frontend_light_mask_branches() {
    let bounds = test_bounds(
        Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        Vec3 { x: 1.0, y: 1.0, z: 1.0 },
    );
    let lights: Vec<crate::materials::q3_lighting::DynamicLight> = Vec::new();
    assert_eq!(frontend_light_mask(SurfaceLightKind::FlareOrSkip, 7.0, &lights, None, &bounds), 0);
    assert_eq!(frontend_light_mask(SurfaceLightKind::Patch, 0.0, &lights, None, &bounds), 0);
    assert_eq!(frontend_light_mask(SurfaceLightKind::Triangles, 7.0, &lights, None, &bounds), 7);
    let plane = crate::materials::fog::FogPlane {
        normal: crate::vmath::Vec3f64 { x: 1.0, y: 0.0, z: 0.0 },
        distance: 0.0,
    };
    assert_eq!(
        frontend_light_mask(SurfaceLightKind::PlanarOrOther, 3.0, &lights, Some(&plane), &bounds),
        3
    );
}

// Oracle: world.ts `admitSurface` / `sourceSurfaceOrder` — first
// admission wins; fog/dlight fields derive from the Q3 fog index and
// mask.
#[test]
fn admission_and_order_fields() {
    let mut admission = create_world_surface_admission();
    assert!(admit_surface(&mut admission, 1, 4));
    assert!(!admit_surface(&mut admission, 1, 4));
    assert!(admit_surface(&mut admission, 1, 5));
    assert!(admit_surface(&mut admission, 2, 4));
    assert_eq!(source_surface_order_fields(Some(2), 5), (3.0, 1.0));
    assert_eq!(source_surface_order_fields(None, 0), (0.0, 0.0));
    assert_eq!(source_surface_order_fields(None, 9), (0.0, 1.0));
}
