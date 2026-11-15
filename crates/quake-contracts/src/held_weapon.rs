// SPDX-License-Identifier: GPL-2.0-or-later
//! Held-weapon declaration contracts.
//! Port of `src/contracts/held-weapon.ts`.

use crate::scene::ModelTransform;

/// `HeldWeaponDeclaration` in `src/contracts/held-weapon.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum HeldWeaponDeclaration {
    None,
    Model { model: HeldWeaponModel },
}

/// `HeldWeaponModel` in `src/contracts/held-weapon.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeaponModel {
    pub digest: Option<String>,
    pub path: String,
    pub reference_frame: i64,
    pub grip: ModelTransform,
    pub fallback: Option<String>,
    pub part: Option<HeldWeaponPart>,
}

/// `HeldWeaponModel.part` in `src/contracts/held-weapon.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeaponPart {
    pub digests: Vec<String>,
    pub vertices: Vec<f64>,
}

impl HeldWeaponDeclaration {
    pub fn is_none(&self) -> bool {
        matches!(self, HeldWeaponDeclaration::None)
    }

    pub fn is_model(&self) -> bool {
        matches!(self, HeldWeaponDeclaration::Model { .. })
    }
}

impl HeldWeaponModel {
    /// A held model without a grip transform override is only valid
    /// with a path or a part; both empty is a malformed declaration.
    pub fn is_valid(&self) -> bool {
        !self.path.is_empty() || self.part.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{vec3, vec4};

    fn grip() -> ModelTransform {
        ModelTransform {
            origin: vec3(0.0, 0.0, 0.0),
            axis: crate::math::Axis {
                forward: vec3(1.0, 0.0, 0.0),
                left: vec3(0.0, 1.0, 0.0),
                up: vec3(0.0, 0.0, 1.0),
            },
            scale: vec3(1.0, 1.0, 1.0),
        }
    }

    #[test]
    fn declaration_kinds() {
        assert!(HeldWeaponDeclaration::None.is_none());
        let model = HeldWeaponDeclaration::Model {
            model: HeldWeaponModel {
                digest: None,
                path: "models/weapons.mdl".to_string(),
                reference_frame: 0,
                grip: grip(),
                fallback: None,
                part: None,
            },
        };
        assert!(model.is_model());
        assert!(!model.is_none());
    }

    #[test]
    fn model_validity() {
        let valid = HeldWeaponModel {
            digest: Some("sha256:abc".to_string()),
            path: "models/weapons.mdl".to_string(),
            reference_frame: 3,
            grip: grip(),
            fallback: Some("models/fallback.mdl".to_string()),
            part: Some(HeldWeaponPart { digests: vec!["d".to_string()], vertices: vec![0.0, 1.0] }),
        };
        assert!(valid.is_valid());
        let invalid = HeldWeaponModel {
            digest: None,
            path: String::new(),
            reference_frame: 0,
            grip: grip(),
            fallback: None,
            part: None,
        };
        assert!(!invalid.is_valid());
        let _ = vec4(0.0, 0.0, 0.0, 0.0);
    }
}
