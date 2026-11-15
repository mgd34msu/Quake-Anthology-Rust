// SPDX-License-Identifier: GPL-2.0-or-later
//! Held model part qualification.
//! Port of `src/app/bootstrap/held-weapon.ts`
//! (`ForeignHeldWeapons.model`): model part selection by
//! digest, vertex subset filtering, and path fallback.

/// Held model part.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldModelPart {
    pub digests: Vec<String>,
    pub vertices: Vec<i64>,
}

/// Held model declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldModel {
    pub path: String,
    pub fallback: Option<String>,
    pub part: Option<HeldModelPart>,
}

/// Triangle references for part selection.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldTriangle {
    pub vertices: [i64; 3],
}

/// Model kind for part qualification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldModelKind {
    Mdl,
    Md3,
}

/// `Held model subset is not qualified` unless the digest is
/// listed and the model is Q1 MDL.
pub fn check_model_part(
    part: &HeldModelPart,
    digest: &str,
    kind: HeldModelKind,
) -> Result<(), String> {
    if !part.digests.contains(&digest.to_string()) || kind != HeldModelKind::Mdl {
        return Err(format!(
            "Held model subset is not qualified for {digest}"
        ));
    }
    Ok(())
}

/// Triangle filtering: keep triangles whose vertices are all
/// selected.
pub fn filter_triangles(triangles: &[HeldTriangle], part: &HeldModelPart) -> Result<Vec<HeldTriangle>, String> {
    let selected: Vec<HeldTriangle> = triangles
        .iter()
        .filter(|triangle| triangle.vertices.iter().all(|v| part.vertices.contains(v)))
        .cloned()
        .collect();
    if selected.is_empty() {
        return Err("Held model part has no source triangles".to_string());
    }
    Ok(selected)
}

/// Model path fallback: primary, then fallback, else null.
pub fn model_path(held: &HeldModel, primary_open: bool, fallback_open: bool) -> Option<String> {
    if primary_open {
        Some(held.path.clone())
    } else if let Some(fallback) = &held.fallback {
        if fallback_open {
            Some(fallback.clone())
        } else {
            None
        }
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_parts() {
        let held = HeldModel {
            path: "models/test.mdl".to_string(),
            fallback: Some("models/fallback.mdl".to_string()),
            part: None,
        };
        assert_eq!(model_path(&held, true, false), Some("models/test.mdl".to_string()));
        assert_eq!(
            model_path(&held, false, true),
            Some("models/fallback.mdl".to_string())
        );
        assert_eq!(model_path(&held, false, false), None);
        let part = HeldModelPart {
            digests: vec!["abc".to_string()],
            vertices: vec![0, 1, 2],
        };
        assert!(check_model_part(&part, "abc", HeldModelKind::Mdl).is_ok());
        assert!(check_model_part(&part, "def", HeldModelKind::Mdl).is_err());
        assert!(check_model_part(&part, "abc", HeldModelKind::Md3).is_err());
        let triangles = vec![
            HeldTriangle { vertices: [0, 1, 2] },
            HeldTriangle { vertices: [0, 1, 5] },
        ];
        let kept = filter_triangles(&triangles, &part).unwrap();
        assert_eq!(kept.len(), 1);
    }
}
