// SPDX-License-Identifier: GPL-2.0-or-later
//! Held-weapon and grip declarations.
//! Pure core of `src/content/held-weapon.ts`, `src/content/model-attachment.ts`
//! (`readModelGrip`, `readModelAttachment`, `readHeldWeaponDeclaration`):
//! digest-checked model parts and rotation-validated grips.

use serde_json::Value;

use quake_contracts::content::is_content_digest;

use crate::save_value::{SaveFormatError, SaveReader};

/// Vec3 value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Model grip transform (`ModelTransform`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelGrip {
    pub origin: Vec3,
    pub axis: [Vec3; 3],
    pub scale: Vec3,
}

/// Held model subset.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldModelPart {
    pub digests: Vec<String>,
    pub vertices: Vec<i64>,
}

/// Held model.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldModel {
    pub path: String,
    pub reference_frame: i64,
    pub grip: ModelGrip,
    pub digest: Option<String>,
    pub fallback: Option<String>,
    pub part: Option<HeldModelPart>,
}

/// Held-weapon declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum HeldWeapon {
    None,
    Model(HeldModel),
}

fn quality(resource: &str) -> Result<String, String> {
    let normalized = resource.replace('\\', "/");
    let invalid = normalized.is_empty()
        || normalized.contains('\0')
        || normalized.len() >= 2 && normalized.as_bytes()[0].is_ascii_alphabetic() && normalized.as_bytes()[1] == b':'
        || normalized.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return Err(format!("Invalid relative resource path: {resource}"));
    }
    Ok(normalized)
}

fn normalize_resource_path(resource: &str) -> Result<String, String> {
    quality(resource)
}

fn dot(a: &Vec3, b: &Vec3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn cross(a: &Vec3, b: &Vec3) -> Vec3 {
    Vec3 {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

fn vector(reader: &SaveReader<'_>) -> Result<Vec3, SaveFormatError> {
    Ok(Vec3 {
        x: reader.field("x")?.finite()?,
        y: reader.field("y")?.finite()?,
        z: reader.field("z")?.finite()?,
    })
}

fn digest(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let text = reader.string()?;
    if !is_content_digest(&text) {
        return reader.fail("held model requires a SHA256 digest");
    }
    Ok(text)
}

/// `readModelGrip`: three orthonormal right-handed axes, invertible scale.
pub fn read_model_grip(reader: &SaveReader<'_>) -> Result<ModelGrip, SaveFormatError> {
    let axes = reader.field("axis")?.list(|entry| vector(&entry))?;
    let [first, second, third] = match &axes[..] {
        [first, second, third] => [*first, *second, *third],
        _ => return reader.fail("Model grip requires three source axes"),
    };
    if axes.iter().any(|axis| (dot(axis, axis) - 1.0).abs() > 0.001)
        || (dot(&first, &second)).abs() > 0.001
        || (dot(&first, &third)).abs() > 0.001
        || (dot(&second, &third)).abs() > 0.001
        || dot(&cross(&first, &second), &third) < 0.999
    {
        return reader.fail("Model grip axes must form a rotation");
    }
    let scale = {
        let field = reader.field("scale")?;
        if field.raw().is_none() {
            Vec3 { x: 1.0, y: 1.0, z: 1.0 }
        } else {
            vector(&field)?
        }
    };
    if scale.x == 0.0 || scale.y == 0.0 || scale.z == 0.0 {
        return reader.fail("Model grip scale must be invertible");
    }
    Ok(ModelGrip {
        origin: vector(&reader.field("origin")?)?,
        axis: [first, second, third],
        scale,
    })
}

fn held_part(reader: &SaveReader<'_>) -> Result<Option<HeldModelPart>, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(None);
    }
    let digests = reader.field("digests")?.list(|entry| digest(&entry))?;
    let vertices = reader.field("vertices")?.list(|entry| entry.integer(0))?;
    let mut unique = vertices.clone();
    unique.sort_unstable();
    unique.dedup();
    if digests.is_empty() || vertices.is_empty() || unique.len() != vertices.len() {
        return reader.fail("held model subset requires source digests and distinct vertices");
    }
    Ok(Some(HeldModelPart { digests, vertices }))
}

/// `readHeldWeaponDeclaration` over a decoded document.
pub fn read_held_weapon_declaration(value: &Value) -> Result<HeldWeapon, SaveFormatError> {
    let root = SaveReader::with_path(value, "held-weapon");
    let kind = root.field("kind")?.choice(&["none", "model"])?;
    if kind == "none" {
        return Ok(HeldWeapon::None);
    }
    let model = root.field("model")?;
    let digest = {
        let field = model.field("digest")?;
        if field.raw().is_none() {
            None
        } else {
            Some(digest(&field)?)
        }
    };
    let fallback = {
        let field = model.field("fallback")?;
        if field.raw().is_none() {
            None
        } else {
            Some(normalize_resource_path(&field.string()?).map_err(|message| SaveFormatError { path: "held-weapon.fallback".to_string(), message })?)
        }
    };
    Ok(HeldWeapon::Model(HeldModel {
        path: normalize_resource_path(&model.field("path")?.string()?).map_err(|message| SaveFormatError { path: "held-weapon.path".to_string(), message })?,
        reference_frame: model.field("referenceFrame")?.integer(0)?,
        grip: read_model_grip(&model.field("grip")?)?,
        digest,
        fallback,
        part: held_part(&model.field("part")?)?,
    }))
}

/// `readHeldWeaponFile`: version-1 JSON document.
pub fn read_held_weapon_file(value: &Value) -> Result<HeldWeapon, SaveFormatError> {
    let root = SaveReader::with_path(value, "held-weapon");
    root.field("version")?.integer(0)?;
    read_held_weapon_declaration(value)
}

#[cfg(test)]
mod held_weapon_decl_tests {
    use super::*;
    use serde_json::json;

    fn grip() -> Value {
        json!({
            "origin": {"x": 1.0, "y": 2.0, "z": 3.0},
            "axis": [
                {"x": 1.0, "y": 0.0, "z": 0.0},
                {"x": 0.0, "y": 1.0, "z": 0.0},
                {"x": 0.0, "y": 0.0, "z": 1.0}
            ]
        })
    }

    #[test]
    fn none_and_model() {
        assert!(matches!(read_held_weapon_declaration(&json!({"kind": "none"})), Ok(HeldWeapon::None)));
        let doc = json!({
            "version": 1,
            "kind": "model",
            "model": {
                "path": "progs/player.mdl",
                "referenceFrame": 12,
                "grip": grip(),
                "part": {"digests": ["sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9"], "vertices": [40, 41]}
            }
        });
        let parsed = read_held_weapon_file(&doc).unwrap();
        match parsed {
            HeldWeapon::Model(model) => {
                assert_eq!(model.reference_frame, 12);
                assert_eq!(model.part.unwrap().vertices, vec![40, 41]);
            }
            HeldWeapon::None => panic!("expected model"),
        }
    }

    #[test]
    fn rejects_bad_grip_and_subset() {
        let bad_grip = json!({
            "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
            "axis": [
                {"x": 2.0, "y": 0.0, "z": 0.0},
                {"x": 0.0, "y": 1.0, "z": 0.0},
                {"x": 0.0, "y": 0.0, "z": 1.0}
            ]
        });
        let root = SaveReader::with_path(&bad_grip, "grip");
        assert!(read_model_grip(&root).is_err());
        let doc = json!({
            "version": 1,
            "kind": "model",
            "model": {
                "path": "progs/player.mdl",
                "referenceFrame": 0,
                "grip": grip(),
                "part": {"digests": ["sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9"], "vertices": [40, 40]}
            }
        });
        assert!(read_held_weapon_file(&doc).is_err());
    }
}
