// SPDX-License-Identifier: GPL-2.0-or-later
//! Model replacement policy.
//! Port of the policy half of
//! `src/render/scene/models/replacements.ts`
//! (`loadModelReplacement`, `selectModelEntity` distance
//! gating): Q1 enhanced and Q2 load/use/distance cutoffs.
//! The entity swap itself needs scene models and is staged out.

/// Model replacement policy.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelReplacementPolicy {
    pub q1_enhanced: bool,
    pub q2_load: bool,
    pub q2_use: bool,
    pub q2_distance: f32,
    /// Source distance, or a fixed radius.
    pub distance: Option<f32>,
}

/// Default policy.
pub const DEFAULT_MODEL_REPLACEMENT_POLICY: ModelReplacementPolicy = ModelReplacementPolicy {
    q1_enhanced: true,
    q2_load: true,
    q2_use: true,
    q2_distance: 2048.0,
    distance: None,
};

impl ModelReplacementPolicy {
    pub fn for_game(_family: &str) -> Self {
        DEFAULT_MODEL_REPLACEMENT_POLICY.clone()
    }
}

/// `loadModelReplacement`.
pub fn load_model_replacement(family: &str, policy: &ModelReplacementPolicy) -> bool {
    match family {
        "q1" => policy.q1_enhanced,
        "q2" => policy.q2_load,
        _ => false,
    }
}

/// Distance used by `selectModelEntity` for one model kind.
pub fn replacement_distance(policy: &ModelReplacementPolicy, kind: &str) -> f32 {
    match policy.distance {
        Some(distance) => distance,
        None => {
            if kind == "q2-md2" {
                policy.q2_distance
            } else {
                0.0
            }
        }
    }
}

/// Whether the replacement admits loading for this family.
pub fn admits_loading(family: &str, policy: &ModelReplacementPolicy, kind: &str) -> bool {
    if kind == "q1-mdl" {
        policy.q1_enhanced
    } else if kind == "q2-md2" {
        policy.q2_load && policy.q2_use
    } else {
        false
    }
}

fn distance3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let x = a[0] - b[0];
    let y = a[1] - b[1];
    let z = a[2] - b[2];
    (x * x + y * y + z * z).sqrt()
}

/// `selectModelEntity` visibility gate (view purpose only).
pub fn replacement_visible(
    origin: [f32; 3],
    camera: [f32; 3],
    kind: &str,
    policy: &ModelReplacementPolicy,
) -> bool {
    let distance = replacement_distance(policy, kind);
    distance <= 0.0 || distance3(origin, camera) <= distance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_by_family() {
        assert!(load_model_replacement("q1", &DEFAULT_MODEL_REPLACEMENT_POLICY));
        assert!(load_model_replacement("q2", &DEFAULT_MODEL_REPLACEMENT_POLICY));
        assert!(!load_model_replacement("q3", &DEFAULT_MODEL_REPLACEMENT_POLICY));
    }

    #[test]
    fn gates_distance() {
        let policy = DEFAULT_MODEL_REPLACEMENT_POLICY.clone();
        assert!(replacement_visible([0.0, 0.0, 0.0], [100.0, 0.0, 0.0], "q2-md2", &policy));
        assert!(!replacement_visible([0.0, 0.0, 0.0], [3000.0, 0.0, 0.0], "q2-md2", &policy));
        assert!(admits_loading("q1", &policy, "q1-mdl"));
    }
}
