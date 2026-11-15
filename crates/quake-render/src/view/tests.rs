// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the view port.

use super::*;
use quake_core::math::vec3;
#[path = "tests/view_goldens.rs"]
mod view_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let v: f64 = format!("{n:.11e}").parse().unwrap_or(n);
        let mut text = if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        };
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    format!("{n:e}")
}

fn v3(p: Vec3) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| js_num(f64::from(*c)))
        .collect::<Vec<_>>()
        .join(",")
}

fn ee<T>(r: &Result<T, String>, kind: &str) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:{kind}:{m}"),
    }
}

#[test]
fn view_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let model = ViewModelTransform {
        origin: vec3(10.0, 20.0, 30.0),
        axis: Axis {
            forward: vec3(1.0, 0.0, 0.0),
            left: vec3(0.0, 1.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        scale: Some(2.0),
    };
    let model_no_scale = ViewModelTransform {
        origin: vec3(10.0, 20.0, 30.0),
        axis: model.axis.clone(),
        scale: None,
    };
    let model_rot = ViewModelTransform {
        origin: vec3(0.0, 0.0, 0.0),
        axis: Axis {
            forward: vec3(0.0, 1.0, 0.0),
            left: vec3(-1.0, 0.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        scale: Some(0.5),
    };
    got.push((
        "scale-default".into(),
        model_scale(&model_no_scale)
            .map(|v| v.to_string())
            .unwrap_or_else(|m| format!("ERR:RangeError:{m}")),
    ));
    got.push((
        "scale-set".into(),
        model_scale(&model)
            .map(|v| v.to_string())
            .unwrap_or_else(|m| format!("ERR:RangeError:{m}")),
    ));
    got.push((
        "scale-zero".into(),
        ee(
            &ViewModelTransform {
                scale: Some(0.0),
                ..model_no_scale.clone()
            }
            .then_scale(),
            "RangeError",
        ),
    ));
    got.push((
        "scale-nan".into(),
        ee(
            &ViewModelTransform {
                scale: Some(f32::NAN),
                ..model_no_scale.clone()
            }
            .then_scale(),
            "RangeError",
        ),
    ));
    got.push((
        "scale-inf".into(),
        ee(
            &ViewModelTransform {
                scale: Some(f32::INFINITY),
                ..model_no_scale.clone()
            }
            .then_scale(),
            "RangeError",
        ),
    ));
    got.push((
        "scale-neg".into(),
        ViewModelTransform {
            scale: Some(-2.0),
            ..model_no_scale.clone()
        }
        .then_scale()
        .unwrap_or_else(|m| format!("ERR:RangeError:{m}")),
    ));
    // Fractional scale 0.5 is exact in f32; TS fround of 0.5 is 0.5.
    got.push((
        "local-vector".into(),
        v3(local_vector(vec3(3.0, 4.0, 5.0), &model).unwrap()),
    ));
    got.push((
        "local-vector-norescale".into(),
        v3(local_vector(vec3(3.0, 4.0, 5.0), &model_no_scale).unwrap()),
    ));
    got.push((
        "local-point".into(),
        v3(local_point(vec3(12.0, 21.0, 32.0), &model).unwrap()),
    ));
    got.push((
        "local-point-rot".into(),
        v3(local_point(vec3(0.0, 5.0, 0.0), &model_rot).unwrap()),
    ));
    got.push((
        "world-vector".into(),
        v3(world_vector(vec3(1.0, 2.0, 3.0), &model).unwrap()),
    ));
    got.push((
        "world-vector-rot".into(),
        v3(world_vector(vec3(4.0, -3.0, 2.0), &model_rot).unwrap()),
    ));
    got.push((
        "world-point".into(),
        v3(world_point(vec3(1.0, 1.0, 1.0), &model).unwrap()),
    ));
    got.push((
        "world-point-rot".into(),
        v3(world_point(vec3(4.0, -3.0, 2.0), &model_rot).unwrap()),
    ));

    let mat = |m: Mat4| {
        m.iter()
            .map(|c| js_num(f64::from(*c)))
            .collect::<Vec<_>>()
            .join(",")
    };
    let persp =
        |x: f64, y: f64, far: f64, near: Option<f64>| perspective_projection(x, y, far, near);
    got.push((
        "persp-typical".into(),
        mat(persp(90.0, 60.0, 4096.0, None).unwrap()),
    ));
    got.push((
        "persp-typical-f".into(),
        mat(persp(90.0, 60.0, 4096.0, Some(4.0)).unwrap()),
    ));
    got.push((
        "persp-small".into(),
        mat(persp(30.0, 30.0, 100.0, None).unwrap()),
    ));
    got.push((
        "persp-fov0".into(),
        ee(&persp(0.0, 60.0, 4096.0, None), "RangeError"),
    ));
    got.push((
        "persp-fov180".into(),
        ee(&persp(180.0, 60.0, 4096.0, None), "RangeError"),
    ));
    got.push((
        "persp-fov181".into(),
        ee(&persp(181.0, 60.0, 4096.0, None), "RangeError"),
    ));
    got.push((
        "persp-fov-nan".into(),
        ee(&persp(f64::NAN, 60.0, 4096.0, None), "RangeError"),
    ));
    got.push((
        "persp-fov-inf".into(),
        ee(&persp(f64::INFINITY, 60.0, 4096.0, None), "RangeError"),
    ));
    got.push((
        "persp-far-eq".into(),
        ee(&persp(90.0, 60.0, 4.0, None), "RangeError"),
    ));
    got.push((
        "persp-far-lt".into(),
        ee(&persp(90.0, 60.0, 3.0, None), "RangeError"),
    ));
    got.push((
        "persp-near0".into(),
        ee(&persp(90.0, 60.0, 4096.0, Some(0.0)), "RangeError"),
    ));
    got.push((
        "persp-near-neg".into(),
        ee(&persp(90.0, 60.0, 4096.0, Some(-1.0)), "RangeError"),
    ));
    got.push((
        "persp-far-inf".into(),
        ee(&persp(90.0, 60.0, f64::INFINITY, None), "RangeError"),
    ));
    got.push((
        "persp-near-inf".into(),
        ee(
            &persp(90.0, 60.0, 4096.0, Some(f64::INFINITY)),
            "RangeError",
        ),
    ));

    let camera = SceneCamera {
        origin: vec3(100.0, 200.0, 50.0),
        axis: Axis {
            forward: vec3(0.75, 0.5, 0.0),
            left: vec3(-0.5, 0.75, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        projection: perspective_projection(90.0, 60.0, 4096.0, None).unwrap(),
        clip: ClipKind::None,
    };
    let matrix = view_projection_matrix(&camera);
    got.push((
        "project-1".into(),
        v4(project_point(&matrix, vec3(0.0, 0.0, 0.0))),
    ));
    got.push((
        "project-2".into(),
        v4(project_point(&matrix, vec3(500.0, 300.0, 100.0))),
    ));
    let eye = SceneCamera {
        origin: vec3(0.0, 0.0, 0.0),
        axis: Axis {
            forward: vec3(1.0, 0.0, 0.0),
            left: vec3(0.0, 1.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: ClipKind::None,
    };
    got.push((
        "project-identity".into(),
        v4(project_point(
            &view_projection_matrix(&eye),
            vec3(3.0, 4.0, 5.0),
        )),
    ));

    let planes = camera_frustum(&camera);
    got.push(("frustum-count".into(), planes.len().to_string()));
    got.push((
        "frustum-0".into(),
        format!(
            "{}|{}",
            v3(planes[0].normal),
            js_num(f64::from(planes[0].distance))
        ),
    ));
    got.push((
        "frustum-3".into(),
        format!(
            "{}|{}",
            v3(planes[3].normal),
            js_num(f64::from(planes[3].distance))
        ),
    ));
    let portal_camera = SceneCamera {
        clip: ClipKind::Portal {
            mirror: false,
            plane: Plane {
                normal: vec3(0.0, 0.0, 1.0),
                distance: 10.0,
            },
        },
        ..camera.clone()
    };
    let frustum = camera_frustum(&portal_camera);
    got.push(("frustum-portal-count".into(), frustum.len().to_string()));
    got.push((
        "frustum-portal-last".into(),
        format!(
            "{}|{}",
            v3(frustum[4].normal),
            js_num(f64::from(frustum[4].distance))
        ),
    ));

    got.push((
        "bounds-inside".into(),
        bounds_in_frustum(
            &Bounds {
                min: vec3(-1.0, -1.0, -1.0),
                max: vec3(1.0, 1.0, 1.0),
            },
            &planes,
        )
        .to_string(),
    ));
    got.push((
        "bounds-behind".into(),
        bounds_in_frustum(
            &Bounds {
                min: vec3(-1000.0, -1000.0, -1000.0),
                max: vec3(-500.0, -500.0, -500.0),
            },
            &planes,
        )
        .to_string(),
    ));
    got.push((
        "bounds-tiny-none".into(),
        bounds_in_frustum(
            &Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(0.0, 0.0, 0.0),
            },
            &planes,
        )
        .to_string(),
    ));
    got.push((
        "bounds-empty-planes".into(),
        bounds_in_frustum(
            &Bounds {
                min: vec3(1.0, 1.0, 1.0),
                max: vec3(2.0, 2.0, 2.0),
            },
            &[],
        )
        .to_string(),
    ));

    got.push((
        "farclip".into(),
        js_num(f64::from(far_clip(
            vec3(0.0, 0.0, 0.0),
            &Bounds {
                min: vec3(-3.0, -4.0, 0.0),
                max: vec3(3.0, 4.0, 0.0),
            },
        ))),
    ));
    got.push((
        "farclip-off".into(),
        js_num(f64::from(far_clip(
            vec3(10.0, 10.0, 10.0),
            &Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(1.0, 1.0, 1.0),
            },
        ))),
    ));
    got.push((
        "farclip-point".into(),
        js_num(f64::from(far_clip(
            vec3(2.0, 2.0, 2.0),
            &Bounds {
                min: vec3(2.0, 2.0, 2.0),
                max: vec3(2.0, 2.0, 2.0),
            },
        ))),
    ));

    got.push((
        "clipplane-none".into(),
        match portal_clip_plane(&camera) {
            None => "null".to_string(),
            Some(p) => v4f(p),
        },
    ));
    let portal_plane_cam = SceneCamera {
        clip: ClipKind::Portal {
            mirror: true,
            plane: Plane {
                normal: vec3(0.0, 0.0, 1.0),
                distance: 10.0,
            },
        },
        ..camera.clone()
    };
    got.push((
        "clipplane".into(),
        v4f(portal_clip_plane(&portal_plane_cam).unwrap()),
    ));
    let sign_cam = SceneCamera {
        clip: ClipKind::Portal {
            mirror: false,
            plane: Plane {
                normal: vec3(1.0, 0.0, 0.0),
                distance: -5.0,
            },
        },
        ..camera.clone()
    };
    got.push((
        "clipplane-sign".into(),
        v4f(portal_clip_plane(&sign_cam).unwrap()),
    ));

    let want: Vec<(String, String)> = view_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}

fn v4(p: Vec4) -> String {
    [p.x, p.y, p.z, p.w]
        .iter()
        .map(|c| js_num(f64::from(*c)))
        .collect::<Vec<_>>()
        .join(",")
}

fn v4f(p: crate::vmath::Vec4f64) -> String {
    [p.x, p.y, p.z, p.w]
        .iter()
        .map(|c| js_num(*c))
        .collect::<Vec<_>>()
        .join(",")
}

trait ThenScale {
    fn then_scale(&self) -> Result<String, String>;
}

impl ThenScale for ViewModelTransform {
    fn then_scale(&self) -> Result<String, String> {
        model_scale(self).map(|value| value.to_string())
    }
}
