// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the portal port.

use super::*;
use crate::view::{ClipKind, SceneCamera};
use quake_contracts::math::{Axis, Plane, Vec3};
use quake_core::math::vec3;
#[path = "tests/portal_goldens.rs"]
mod portal_goldens;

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

fn jvec(p: Vec3) -> String {
    format!(
        "{{\"x\":{},\"y\":{},\"z\":{}}}",
        js_num(f64::from(p.x)),
        js_num(f64::from(p.y)),
        js_num(f64::from(p.z))
    )
}

fn jnum(n: f32) -> String {
    js_num(f64::from(n))
}

fn axis_str(axis: &Axis) -> String {
    [axis.forward, axis.left, axis.up]
        .iter()
        .map(mk)
        .collect::<Vec<_>>()
        .join("|")
}

fn mk(p: &Vec3) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| jnum(*c))
        .collect::<Vec<_>>()
        .join(",")
}

fn camera() -> SceneCamera {
    SceneCamera {
        origin: vec3(10.0, 20.0, 30.0),
        axis: Axis {
            forward: vec3(1.0, 0.0, 0.0),
            left: vec3(0.0, 1.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        projection: [
            2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: ClipKind::None,
    }
}

fn entity(
    origin: Vec3,
    old_origin: Vec3,
    axis: Axis,
    frame: f32,
    old_frame: f32,
    skin_num: f32,
) -> PortalEntity {
    PortalEntity {
        origin,
        old_origin,
        axis,
        frame,
        old_frame,
        skin_num,
    }
}

fn mirror_ent() -> PortalEntity {
    entity(
        vec3(1.0, 2.0, 5.0),
        vec3(1.0, 2.0, 5.0),
        Axis {
            forward: vec3(0.0, 0.0, -1.0),
            left: vec3(0.0, -1.0, 0.0),
            up: vec3(1.0, 0.0, 0.0),
        },
        0.0,
        0.0,
        0.0,
    )
}

fn check_portal_short(r: Option<PortalCamera>) -> String {
    match r {
        None => "null".to_string(),
        Some(r) => format!(
            "[{},\"{}\",{}]",
            jvec(r.camera.origin),
            axis_str(&r.camera.axis),
            r.mirror
        ),
    }
}

fn check_portal(r: Option<PortalCamera>) -> String {
    match r {
        None => "null".to_string(),
        Some(r) => {
            let plane = match &r.camera.clip {
                ClipKind::Portal { plane, mirror } => format!(
                    "{{\"kind\":\"portal\",\"mirror\":{},\"plane\":{{\"normal\":{},\"distance\":{}}}}}",
                    mirror,
                    jvec(plane.normal),
                    jnum(plane.distance)
                ),
                other => format!("{other:?}"),
            };
            format!(
                "[{},\"{}\",{},{},{}]",
                jvec(r.camera.origin),
                axis_str(&r.camera.axis),
                plane,
                jvec(r.pvs_origin),
                r.mirror
            )
        }
    }
}

#[test]
fn portal_oracle() {
    let plane = Plane {
        normal: vec3(0.0, 0.0, 1.0),
        distance: 5.0,
    };
    let view = camera();
    let observations: Vec<(&str, String)> = vec![
        (
            "none",
            check_portal(portal_camera(&plane, &[], &view, 1000.0, None).unwrap()),
        ),
        (
            "mirror",
            check_portal(portal_camera(&plane, &[mirror_ent()], &view, 1000.0, None).unwrap()),
        ),
    ];
    let moved = entity(
        vec3(1.0, 2.0, 5.0),
        vec3(9.0, 8.0, 7.0),
        Axis {
            forward: vec3(0.5, -0.5, -0.5),
            left: vec3(0.75, 0.5, -0.25),
            up: vec3(0.25, 0.75, 0.5),
        },
        0.0,
        0.0,
        0.0,
    );
    let mut all = observations;
    all.push((
        "moved",
        check_portal(
            portal_camera(&plane, std::slice::from_ref(&moved), &view, 1000.0, None).unwrap(),
        ),
    ));
    let frame_ent = PortalEntity {
        frame: 2.0,
        old_frame: 1.0,
        ..moved.clone()
    };
    // Oracle serialized frame/skin without clip/pvsOrigin (3 fields).
    all.push((
        "frame",
        check_portal_short(portal_camera(&plane, &[frame_ent], &view, 1000.0, None).unwrap()),
    ));
    let skin_ent = PortalEntity {
        skin_num: 3.0,
        ..moved
    };
    all.push((
        "skin",
        check_portal_short(portal_camera(&plane, &[skin_ent], &view, 1000.0, None).unwrap()),
    ));
    let far_ent = PortalEntity {
        origin: vec3(0.0, 0.0, 70.0),
        ..mirror_ent()
    };
    all.push((
        "far",
        check_portal(portal_camera(&plane, &[far_ent], &view, 1000.0, None).unwrap()),
    ));
    let edge_ent = PortalEntity {
        origin: vec3(0.0, 0.0, 69.0),
        ..mirror_ent()
    };
    all.push((
        "edge",
        match portal_camera(&plane, &[edge_ent], &view, 1000.0, None).unwrap() {
            None => "null".to_string(),
            Some(_) => "hit".to_string(),
        },
    ));

    let mesh_vertices = vec![
        PortalVertex {
            position: vec3(20.0, 20.0, 20.0),
            normal: vec3(0.0, 0.0, 1.0),
        },
        PortalVertex {
            position: vec3(-20.0, 20.0, 20.0),
            normal: vec3(0.0, 0.0, 1.0),
        },
        PortalVertex {
            position: vec3(20.0, -20.0, 20.0),
            normal: vec3(0.0, 0.0, 1.0),
        },
    ];
    let mesh_indices = vec![0, 1, 2];
    all.push((
        "off-1",
        portal_surface_offscreen(&mesh_vertices, &mesh_indices, &view, 100.0, false)
            .unwrap()
            .to_string(),
    ));
    let single = vec![PortalVertex {
        position: vec3(10.0, 10.0, -50.0),
        normal: vec3(0.0, 0.0, 1.0),
    }];
    all.push((
        "off-2",
        portal_surface_offscreen(&single, &[0, 0, 0], &view, 100.0, false)
            .unwrap()
            .to_string(),
    ));
    all.push((
        "off-3",
        portal_surface_offscreen(&mesh_vertices, &mesh_indices, &view, 1e-9, false)
            .unwrap()
            .to_string(),
    ));
    let behind = SceneCamera {
        origin: vec3(0.0, 0.0, 100.0),
        ..camera()
    };
    all.push((
        "off-4",
        portal_surface_offscreen(&mesh_vertices, &mesh_indices, &behind, 100.0, false)
            .unwrap()
            .to_string(),
    ));
    all.push((
        "off-5",
        portal_surface_offscreen(&mesh_vertices, &mesh_indices, &view, 100.0, true)
            .unwrap()
            .to_string(),
    ));

    assert_eq!(all.len(), portal_goldens::OBS.len());
    for (actual, expected) in all.iter().zip(portal_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
