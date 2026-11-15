// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified frame presentation readers.
//! Ports of the pure readers in
//! `src/app/bootstrap/network/unified-frame-codec.ts` (`readPose`,
//! `readLight`, `readParticle`, `readStyle`, `readKey`); the async
//! resources/model resolution and snapshot framing stay host-side.

use crate::save_value::{namespaced, SaveFormatError, SaveReader};
use quake_contracts::scene::{
    Color, ModelPose, ModelPoseJoint, SceneLight, SceneLightCone, SceneLightProfile, SceneLightShadow,
    SceneLightStyle, SceneParticle, Vector,
};

/// `vector`.
fn vector(reader: &SaveReader<'_>) -> Result<Vector, SaveFormatError> {
    Ok(Vector {
        x: reader.field("x")?.finite()?,
        y: reader.field("y")?.finite()?,
        z: reader.field("z")?.finite()?,
    })
}

/// `color`.
fn color(reader: &SaveReader<'_>) -> Result<Color, SaveFormatError> {
    let value = vector(reader)?;
    Ok(Color { x: value.x, y: value.y, z: value.z, w: reader.field("w")?.finite()? })
}

/// `readPose`.
pub fn read_pose(reader: &SaveReader<'_>) -> Result<ModelPose, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["frame", "skeleton"])?;
    if kind == "frame" {
        Ok(ModelPose::Frame {
            frame: reader.field("frame")?.integer(i64::MIN)? as i32,
            previous_frame: reader.field("previousFrame")?.integer(i64::MIN)? as i32,
            back_lerp: reader.field("backLerp")?.finite()?,
        })
    } else {
        Ok(ModelPose::Skeleton {
            joints: reader.field("joints")?.list(|entry| {
                Ok(ModelPoseJoint {
                    position: vector(&entry.field("position")?)?,
                    orientation: color(&entry.field("orientation")?)?,
                    scale: entry.field("scale")?.finite()?,
                })
            })?,
        })
    }
}

/// `readLight`.
pub fn read_light(reader: &SaveReader<'_>) -> Result<SceneLight, SaveFormatError> {
    let profile = reader.field("profile")?;
    let kind = profile.field("kind")?.choice(&["q1", "q2", "q3"])?;
    let base = || -> Result<(Vector, Vector, f64, bool), SaveFormatError> {
        Ok((
            vector(&reader.field("origin")?)?,
            vector(&reader.field("color")?)?,
            reader.field("radius")?.finite()?,
            reader.field("additive")?.boolean()?,
        ))
    };
    let (origin, color, radius, additive) = base()?;
    let profile = if kind != "q2" {
        if kind == "q1" {
            SceneLightProfile::Q1
        } else {
            SceneLightProfile::Q3
        }
    } else {
        let shadow = profile.field("shadow")?;
        let kind = shadow.field("kind")?.choice(&["none", "cast"])?;
        SceneLightProfile::Q2 {
            scale: profile.field("scale")?.finite()?,
            cone: profile.field("cone")?.nullable(|entry| {
                Ok(SceneLightCone {
                    direction: vector(&entry.field("direction")?)?,
                    cos_half_angle: entry.field("cosHalfAngle")?.finite()?,
                })
            })?,
            shadow: if kind == "none" {
                SceneLightShadow::Empty
            } else {
                SceneLightShadow::Cast { resolution: shadow.field("resolution")?.integer(1)? as i32 }
            },
        }
    };
    Ok(SceneLight { origin, color, radius, additive, profile })
}

/// `readParticle`.
pub fn read_particle(reader: &SaveReader<'_>) -> Result<SceneParticle, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["indexed", "rgba"])?;
    let origin = vector(&reader.field("origin")?)?;
    let size = reader.field("size")?.finite()?;
    if kind == "indexed" {
        Ok(SceneParticle::Indexed {
            origin,
            size,
            palette_index: reader.field("paletteIndex")?.integer(0)? as i32,
            alpha: reader.field("alpha")?.finite()?,
        })
    } else {
        Ok(SceneParticle::Rgba {
            origin,
            size,
            color: color(&reader.field("color")?)?,
            rotation: reader.field("rotation")?.finite()?,
        })
    }
}

/// `readStyle`.
pub fn read_style(reader: &SaveReader<'_>) -> Result<SceneLightStyle, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["q1", "q2"])?;
    let style = reader.field("style")?.integer(0)? as i32;
    if kind == "q1" {
        Ok(SceneLightStyle::Q1 { style, value: reader.field("value")?.finite()? })
    } else {
        Ok(SceneLightStyle::Q2 {
            style,
            rgb: vector(&reader.field("rgb")?)?,
            white: reader.field("white")?.finite()?,
        })
    }
}

/// `readKey`: validate a unified resource key path.
pub fn read_key_path(path: &str) -> Result<String, SaveFormatError> {
    let bad = path.is_empty()
        || path.contains('\\')
        || path.starts_with('/')
        || path.contains('\0')
        || path.split('/').any(|part| part == ".." || part == "." || part.is_empty())
        || path.len() > 2 && path.as_bytes()[1] == b':' && path.as_bytes()[0].is_ascii_alphabetic();
    if bad {
        return Err(SaveFormatError { path: "path".to_string(), message: "invalid relative resource path".to_string() });
    }
    Ok(path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reader(value: &serde_json::Value) -> SaveReader<'_> {
        SaveReader::with_path(value, "frame")
    }

    #[test]
    fn reads_light_particle_style() {
        let light = json!({
            "origin": {"x": 1.0, "y": 2.0, "z": 3.0},
            "color": {"x": 1.0, "y": 1.0, "z": 1.0},
            "radius": 100.0,
            "additive": true,
            "profile": {"kind": "q2", "scale": 1.0, "cone": {"direction": {"x": 0.0, "y": 1.0, "z": 0.0}, "cosHalfAngle": 0.5}, "shadow": {"kind": "cast", "resolution": 256}},
        });
        let light = read_light(&reader(&light)).unwrap();
        assert_eq!(light.radius, 100.0);
        match light.profile {
            SceneLightProfile::Q2 { scale, cone, shadow } => {
                assert_eq!(scale, 1.0);
                assert!(cone.is_some());
                assert_eq!(shadow, SceneLightShadow::Cast { resolution: 256 });
            }
            _ => panic!("expected q2 profile"),
        }
        let plain = json!({
            "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
            "color": {"x": 1.0, "y": 1.0, "z": 1.0},
            "radius": 10.0,
            "additive": false,
            "profile": {"kind": "q3"},
        });
        assert_eq!(
            read_light(&reader(&plain)).unwrap().profile,
            SceneLightProfile::Q3
        );
        let particle = json!({
            "kind": "indexed",
            "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
            "size": 2.0,
            "paletteIndex": 3,
            "alpha": 0.5,
        });
        assert_eq!(
            read_particle(&reader(&particle)).unwrap(),
            SceneParticle::Indexed {
                origin: Vector { x: 0.0, y: 0.0, z: 0.0 },
                size: 2.0,
                palette_index: 3,
                alpha: 0.5,
            }
        );
        let style = json!({"kind": "q2", "style": 4, "rgb": {"x": 1.0, "y": 0.0, "z": 0.0}, "white": 1.0});
        assert_eq!(
            read_style(&reader(&style)).unwrap(),
            SceneLightStyle::Q2 { style: 4, rgb: Vector { x: 1.0, y: 0.0, z: 0.0 }, white: 1.0 }
        );
        // Pose frame + skeleton kernels.
        let frame = json!({"kind": "frame", "frame": 3, "previousFrame": 1, "backLerp": 0.25});
        assert_eq!(
            read_pose(&reader(&frame)).unwrap(),
            ModelPose::Frame { frame: 3, previous_frame: 1, back_lerp: 0.25 }
        );
        // Resource paths.
        assert_eq!(read_key_path("models/foo.md2").unwrap(), "models/foo.md2");
        assert!(read_key_path("../escape").is_err());
        assert!(read_key_path("c:/windows").is_err());
        assert!(read_key_path("/abs").is_err());
    }
}
