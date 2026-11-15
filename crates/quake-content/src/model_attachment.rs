// SPDX-License-Identifier: GPL-2.0-or-later
//! Model attachment declarations.
//! Port of `src/content/model-attachment.ts` (`readModelAttachment`,
//! `readModelGrip`): joint/mesh attachments with a
//! rotation-validated grip transform.

use serde_json::Value;

use quake_contracts::content::is_content_digest;
use quake_contracts::math::Vec3;
use quake_core::math::{cross3, dot3};

/// Grip transform.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelGrip {
    pub origin: Vec3,
    pub axis: [Vec3; 3],
    pub scale: Vec3,
}

/// One attachment definition.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelAttachment {
    Joint { digest: String, grip: ModelGrip, name: String },
    Mesh { digest: String, grip: ModelGrip, reference_frame: i32, vertices: [i32; 3] },
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("model attachment: missing field {name}"))
}

fn vector(value: &Value) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: field(value, "x")?
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or("model grip: expected finite numbers".to_string())? as f32,
        y: field(value, "y")?
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or("model grip: expected finite numbers".to_string())? as f32,
        z: field(value, "z")?
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or("model grip: expected finite numbers".to_string())? as f32,
    })
}

/// `readModelGrip`: the axes must form a rotation.
pub fn read_model_grip(grip: &Value) -> Result<ModelGrip, String> {
    let axis = field(grip, "axis")?
        .as_array()
        .ok_or("model grip: axis must be a list".to_string())?;
    if axis.len() != 3 {
        return Err("Model grip requires three source axes".to_string());
    }
    let axes = [
        vector(&axis[0])?,
        vector(&axis[1])?,
        vector(&axis[2])?,
    ];
    if axes.iter().any(|value| (dot3(*value, *value) - 1.0).abs() > 0.001)
        || (dot3(axes[0], axes[1])).abs() > 0.001
        || (dot3(axes[0], axes[2])).abs() > 0.001
        || (dot3(axes[1], axes[2])).abs() > 0.001
        || dot3(cross3(axes[0], axes[1]), axes[2]) < 0.999
    {
        return Err("Model grip axes must form a rotation".to_string());
    }
    let scale = match grip.get("scale") {
        None | Some(Value::Null) => Vec3 { x: 1.0, y: 1.0, z: 1.0 },
        Some(value) => vector(value)?,
    };
    if scale.x == 0.0 || scale.y == 0.0 || scale.z == 0.0 {
        return Err("Model grip scale must be invertible".to_string());
    }
    Ok(ModelGrip {
        origin: vector(field(grip, "origin")?)?,
        axis: axes,
        scale,
    })
}

/// `readModelAttachment`.
pub fn read_model_attachment(bytes: &[u8]) -> Result<ModelAttachment, String> {
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| "not UTF-8".to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|_| "not JSON".to_string())?;
    if field(&value, "version")?.as_i64() != Some(1) {
        return Err("model attachment: expected version 1".to_string());
    }
    let digest = field(&value, "digest")?
        .as_str()
        .ok_or("model attachment: digest must be a string".to_string())?;
    if !is_content_digest(digest) {
        return Err("Model attachment requires its source digest".to_string());
    }
    let digest = digest.to_string();
    let grip = read_model_grip(field(&value, "grip")?)?;
    match field(&value, "kind")?.as_str().ok_or("model attachment: kind")? {
        "joint" => Ok(ModelAttachment::Joint {
            name: field(&value, "name")?
                .as_str()
                .ok_or("model attachment: name".to_string())?
                .to_string(),
            digest,
            grip,
        }),
        "mesh" => {
            let vertices = field(&value, "vertices")?
                .as_array()
                .ok_or("model attachment: vertices".to_string())?;
            let numbers: Vec<i32> = vertices
                .iter()
                .map(|entry| entry.as_i64().ok_or("model attachment: vertex".to_string()))
                .collect::<Result<Vec<_>, _>>()?
                .iter()
                .map(|entry| *entry as i32)
                .collect();
            if numbers.len() != 3 || {
                let mut sorted = numbers.clone();
                sorted.sort_unstable();
                sorted.dedup();
                sorted.len() != 3
            } {
                return Err(
                    "Model attachment requires three distinct source vertices".to_string(),
                );
            }
            Ok(ModelAttachment::Mesh {
                digest,
                grip,
                reference_frame: field(&value, "referenceFrame")?
                    .as_i64()
                    .ok_or("model attachment: referenceFrame".to_string())? as i32,
                vertices: [numbers[0], numbers[1], numbers[2]],
            })
        }
        _ => Err("model attachment: unknown kind".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn grip() -> Value {
        json!({
            "origin": {"x": 0, "y": 0, "z": 0},
            "axis": [
                {"x": 1, "y": 0, "z": 0},
                {"x": 0, "y": 1, "z": 0},
                {"x": 0, "y": 0, "z": 1}
            ]
        })
    }

    #[test]
    fn reads_joint() {
        let value = json!({
            "version": 1,
            "digest": format!("sha256:{}", "a".repeat(64)),
            "grip": grip(),
            "kind": "joint",
            "name": "spine"
        });
        match read_model_attachment(value.to_string().as_bytes()).unwrap() {
            ModelAttachment::Joint { name, .. } => assert_eq!(name, "spine"),
            _ => panic!("expected joint"),
        }
    }

    #[test]
    fn rejects_reflected_grip() {
        let mut value = grip();
        value["axis"][2] = json!({"x": 0, "y": 0, "z": -1});
        let doc = json!({
            "version": 1,
            "digest": format!("sha256:{}", "a".repeat(64)),
            "grip": value,
            "kind": "joint",
            "name": "spine"
        });
        assert!(read_model_attachment(doc.to_string().as_bytes()).is_err());
    }
}
