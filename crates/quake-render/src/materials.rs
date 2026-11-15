// SPDX-License-Identifier: GPL-2.0-or-later
//! Material evaluation stack (port of `src/materials/`).

pub mod color;
pub mod compile;
pub mod deform;
pub mod dlight;
pub mod evaluate;
pub mod fog;
pub mod geometry;
pub mod legacy;
pub mod lighting;
pub mod material;
pub mod material_finish;
pub mod material_iterator;
pub mod q2_lightgrid;
pub mod q3_lighting;
pub mod sky;
pub mod source_state;
pub mod turbulence;

use crate::materials::compile::CompiledMaterial;
use crate::materials::legacy::LegacyMaterial;
use crate::submissions::RegisteredSceneMaterial;

/// Material name facet for remap selection (`shaderName` in
/// `render/scene/material-registrations.ts` and `materialName` in
/// `render/scene/world.ts`): extension-stripped, lowercased lookup key.
/// Remaps (`SceneMaterialRegistrations::remap`), `currentRemap`, and
/// `WorldScene::rawRemapBindings` all key by this value; selecting by
/// any other value (notably "all bound materials") attributes a remap
/// to surfaces that do not carry the original name.
pub fn material_name_key(name: &str) -> String {
    material::normalize_shader_name(material::strip_shader_extension(name))
}

/// `sameShaderName` remap-key equality: two names select the same remap
/// when their [`material_name_key`] values are equal.
pub fn material_names_match(first: &str, second: &str) -> bool {
    material_name_key(first) == material_name_key(second)
}

/// `CompiledMaterial.material.name` in `materials/compile.ts` (the name
/// remap selection carries in TS `material.material.name`).
pub fn compiled_material_name(material: &CompiledMaterial) -> &str {
    &material.material.name
}

/// Remap key of a compiled material.
pub fn compiled_material_key(material: &CompiledMaterial) -> String {
    material_name_key(compiled_material_name(material))
}

/// `Q1Material.name` / `Q2Material.name` in `materials/legacy.ts`.
pub fn legacy_material_name(material: &LegacyMaterial) -> &str {
    match material {
        LegacyMaterial::Q1(material) => &material.name,
        LegacyMaterial::Q2(material) => &material.name,
    }
}

/// Remap key of a legacy material.
pub fn legacy_material_key(material: &LegacyMaterial) -> String {
    material_name_key(legacy_material_name(material))
}

/// A staged material carrying its source name. The submission-contract
/// `RegisteredSceneMaterial` facet has no name field, so remap callers
/// (world `rawRemapBindings`, registration `remap`) attach the name
/// here and select by [`NamedMaterial::name_key`] instead of binding
/// identity.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedMaterial {
    pub name: String,
    pub material: RegisteredSceneMaterial,
}

impl NamedMaterial {
    pub fn new(name: impl Into<String>, material: RegisteredSceneMaterial) -> NamedMaterial {
        NamedMaterial {
            name: name.into(),
            material,
        }
    }

    /// Remap key for this entry.
    pub fn name_key(&self) -> String {
        material_name_key(&self.name)
    }

    /// True when this entry is selected by `query`'s remap key.
    pub fn matches_key(&self, query: &str) -> bool {
        self.name_key() == material_name_key(query)
    }
}

/// Indices of the materials in `materials` whose `name_of` value matches
/// `query` by remap key, in order. This is the name-selected original
/// set `remap`/`bindMaterial`/`prepareRemapRefresh` prepare replacement
/// materials for; empty means a default `unlit` binding, never "all".
pub fn select_material_indices_by_name<T>(
    materials: &[T],
    name_of: impl Fn(&T) -> &str,
    query: &str,
) -> Vec<usize> {
    let key = material_name_key(query);
    materials
        .iter()
        .enumerate()
        .filter_map(|(index, material)| {
            if material_name_key(name_of(material)) == key {
                Some(index)
            } else {
                None
            }
        })
        .collect()
}

/// References to the [`NamedMaterial`] entries selected by `query`.
pub fn select_named_by_name<'a>(materials: &'a [NamedMaterial], query: &str) -> Vec<&'a NamedMaterial> {
    let key = material_name_key(query);
    materials
        .iter()
        .filter(|material| material.name_key() == key)
        .collect()
}

#[cfg(test)]
mod name_facet_tests {
    use super::*;

    #[test]
    fn remap_key_strips_extension_and_folds_case() {
        assert_eq!(material_name_key("Textures/WALL.TGA"), "textures/wall");
        assert_eq!(material_name_key("textures/wall"), "textures/wall");
        assert_eq!(material_name_key("ORDERING/WORLD."), "ordering/world");
        assert!(material_names_match("Textures/Wall.tga", "textures/WALL"));
        assert!(!material_names_match("textures/wall", "textures/glass"));
    }

    #[test]
    fn remap_key_truncates_at_nul() {
        assert_eq!(material_name_key("wall\0junk"), "wall");
        assert!(material_names_match("wall\0junk", "wall"));
        assert!(material_names_match("wall", "wall\0junk"));
    }

    #[test]
    fn selector_picks_only_matching_name() {
        let named = vec![
            NamedMaterial::new(
                "textures/wall",
                RegisteredSceneMaterial {
                    registration: crate::submissions::ShaderRegistration {
                        id: 1,
                        provider: std::rc::Rc::new(crate::submissions::ProviderIdentity { owner: 1 }),
                    },
                    finished_sort: 3.0,
                },
            ),
            NamedMaterial::new(
                "textures/glass",
                RegisteredSceneMaterial {
                    registration: crate::submissions::ShaderRegistration {
                        id: 2,
                        provider: std::rc::Rc::new(crate::submissions::ProviderIdentity { owner: 1 }),
                    },
                    finished_sort: 9.0,
                },
            ),
        ];
        assert_eq!(select_named_by_name(&named, "TEXTURES/GLASS.TGA").len(), 1);
        assert_eq!(select_named_by_name(&named, "textures/glass")[0].material.registration.id, 2);
        assert!(select_named_by_name(&named, "textures/lava").is_empty());
        let names: Vec<&str> = named.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(
            select_material_indices_by_name(&names, |name| *name, "textures/wall.tga"),
            vec![0]
        );
        assert!(select_material_indices_by_name(&names, |name| *name, "missing").is_empty());
    }
}
