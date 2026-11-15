// SPDX-License-Identifier: GPL-2.0-or-later
//! Component body materials.
//! Port of `src/app/bootstrap/component-bodies.ts` (`bodyMaterials`,
//! `bodyBaseVisible`).

use std::collections::{HashMap, HashSet};

/// One material pass.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyMaterial {
    pub custom_shader: Option<String>,
    pub custom_skin_surfaces: Option<Vec<String>>,
    pub shader_rgba: [f64; 4],
    pub shader_tex_coord: [f64; 2],
    pub shader_time: f64,
    pub render_flags: i64,
    pub lighting_origin: [f64; 3],
    pub shadow_plane: bool,
    pub non_normalized_axes: bool,
}

/// One body part of a component body.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyPart {
    pub part: String,
    pub base: bool,
    pub passes: Vec<BodyMaterial>,
}

/// A component body.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentBody {
    pub actor: String,
    pub parts: Vec<BodyPart>,
}

/// `materialKey`: an explicit shader replaces skin lookup; inactive
/// body-part skin maps do not create extra passes.
fn material_key(pass: &BodyMaterial) -> String {
    let shader = pass.custom_shader.as_deref();
    let skin = if pass.custom_shader.is_none() {
        pass.custom_skin_surfaces.as_deref()
    } else {
        None
    };
    format!(
        "{:?}|{:?}|{}|{}|{}|{}|{}|{:?}",
        shader,
        pass.shader_rgba,
        pass.shader_time,
        pass.render_flags,
        pass.lighting_origin.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(","),
        pass.shadow_plane,
        pass.non_normalized_axes,
        skin,
    )
}

/// `bodyMaterials`: equal passes from distinct source parts collapse;
/// repetitions inside one helper remain.
pub fn body_materials(body: &ComponentBody, part: &str) -> Vec<BodyMaterial> {
    let mut result: Vec<BodyMaterial> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for source in &body.parts {
        if part != "body" && source.part != "body" && source.part != part {
            continue;
        }
        let mut occurrences: HashMap<String, usize> = HashMap::new();
        for pass in &source.passes {
            let key = material_key(pass);
            let ordinal = occurrences.get(&key).copied().unwrap_or(0);
            occurrences.insert(key.clone(), ordinal + 1);
            let occurrence = format!("{key}/{ordinal}");
            if !seen.contains(&occurrence) {
                result.push(pass.clone());
                seen.insert(occurrence);
            }
        }
    }
    result
}

/// `bodyBaseVisible`: every body of the actor has parts, all base.
pub fn body_base_visible(bodies: &[ComponentBody], actor: &str, part: &str) -> bool {
    bodies
        .iter()
        .filter(|body| body.actor == actor)
        .all(|body| {
            !body.parts.is_empty()
                && body
                    .parts
                    .iter()
                    .filter(|source| part == "body" || source.part == "body" || source.part == part)
                    .all(|source| source.base)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(seed: f64) -> BodyMaterial {
        BodyMaterial {
            custom_shader: None,
            custom_skin_surfaces: Some(vec!["skin0".to_string()]),
            shader_rgba: [seed, 0.0, 0.0, 1.0],
            shader_tex_coord: [0.0, 0.0],
            shader_time: 0.0,
            render_flags: 0,
            lighting_origin: [0.0, 0.0, 0.0],
            shadow_plane: false,
            non_normalized_axes: false,
        }
    }

    #[test]
    fn collapses_equal_passes_across_helpers() {
        let body = ComponentBody {
            actor: "a".to_string(),
            parts: vec![
                BodyPart { part: "body".to_string(), base: true, passes: vec![pass(1.0)] },
                BodyPart { part: "legs".to_string(), base: true, passes: vec![pass(1.0), pass(2.0)] },
            ],
        };
        assert_eq!(body_materials(&body, "body").len(), 2);
    }

    #[test]
    fn repetitions_within_one_helper_remain() {
        let body = ComponentBody {
            actor: "a".to_string(),
            parts: vec![BodyPart { part: "body".to_string(), base: true, passes: vec![pass(1.0), pass(1.0)] }],
        };
        assert_eq!(body_materials(&body, "body").len(), 2);
    }

    #[test]
    fn part_filter_selects_helpers() {
        let body = ComponentBody {
            actor: "a".to_string(),
            parts: vec![
                BodyPart { part: "body".to_string(), base: true, passes: vec![pass(1.0)] },
                BodyPart { part: "head".to_string(), base: true, passes: vec![pass(2.0)] },
            ],
        };
        assert_eq!(body_materials(&body, "legs").len(), 1);
        assert_eq!(body_materials(&body, "body").len(), 2);
    }

    #[test]
    fn explicit_shader_replaces_skin_in_key() {
        let mut with_skin = pass(1.0);
        with_skin.custom_skin_surfaces = Some(vec!["a".to_string()]);
        let mut with_shader = pass(1.0);
        with_shader.custom_skin_surfaces = Some(vec!["b".to_string()]);
        with_shader.custom_shader = Some("shader".to_string());
        assert_ne!(material_key(&with_skin), material_key(&with_shader));
    }

    #[test]
    fn base_visibility() {
        let bodies = vec![ComponentBody {
            actor: "a".to_string(),
            parts: vec![BodyPart { part: "body".to_string(), base: true, passes: vec![] }],
        }];
        assert!(body_base_visible(&bodies, "a", "body"));
        assert!(body_base_visible(&bodies, "missing", "body"));
        let non_base = vec![ComponentBody {
            actor: "a".to_string(),
            parts: vec![BodyPart { part: "body".to_string(), base: false, passes: vec![] }],
        }];
        assert!(!body_base_visible(&non_base, "a", "body"));
        let empty = vec![ComponentBody { actor: "a".to_string(), parts: vec![] }];
        assert!(!body_base_visible(&empty, "a", "body"));
    }
}
