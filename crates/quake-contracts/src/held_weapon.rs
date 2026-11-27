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
