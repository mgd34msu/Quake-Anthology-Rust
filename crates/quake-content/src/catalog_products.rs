// SPDX-License-Identifier: GPL-2.0-or-later
//! Catalog product expectations and source-program selection.
//! Port of `src/content/catalog/source-program.ts` and the
//! `expectedProducts` table in `src/content/catalog/products.ts`.

/// `Q1_WEAPON_PROVIDERS` in `src/content/catalog/weapons.ts`.
pub const Q1_WEAPON_PROVIDERS: [(&str, &str); 2] = [
    ("classic", "q1:weapons/classic/id1"),
    ("rerelease", "q1:weapons/rerelease/id1"),
];

/// `Q1_HIPNOTIC_WEAPON_PROVIDERS` in `src/content/catalog/weapons.ts`.
pub const Q1_HIPNOTIC_WEAPON_PROVIDERS: [(&str, &str); 2] = [
    ("classic", "q1:weapons/classic/hipnotic"),
    ("rerelease", "q1:weapons/rerelease/hipnotic"),
];

/// `Q2_WEAPON_PROVIDERS` in `src/content/catalog/weapons.ts`.
pub const Q2_WEAPON_PROVIDERS: [(&str, &str); 2] = [
    ("classic", "q2:weapons/classic/baseq2"),
    ("rerelease", "q2:weapons/rerelease/baseq2"),
];

/// Lookup for `Q1_WEAPON_PROVIDERS` by edition.
pub fn q1_weapon_provider(edition: &str) -> Option<&'static str> {
    Q1_WEAPON_PROVIDERS.iter().find(|(key, _)| *key == edition).map(|(_, value)| *value)
}

/// Lookup for `Q1_HIPNOTIC_WEAPON_PROVIDERS` by edition.
pub fn q1_hipnotic_weapon_provider(edition: &str) -> Option<&'static str> {
    Q1_HIPNOTIC_WEAPON_PROVIDERS.iter().find(|(key, _)| *key == edition).map(|(_, value)| *value)
}

/// Lookup for `Q2_WEAPON_PROVIDERS` by edition.
pub fn q2_weapon_provider(edition: &str) -> Option<&'static str> {
    Q2_WEAPON_PROVIDERS.iter().find(|(key, _)| *key == edition).map(|(_, value)| *value)
}

/// All weapon admission providers (Q1 + Q1-Hipnotic + Q2) for `selectedSourceIds`.
pub fn all_weapon_providers() -> Vec<&'static str> {
    Q1_WEAPON_PROVIDERS.iter().chain(Q1_HIPNOTIC_WEAPON_PROVIDERS.iter()).chain(Q2_WEAPON_PROVIDERS.iter()).map(|(_, provider)| *provider).collect()
}

/// `supportsSelectedWeaponProduct` in `src/content/catalog/weapons.ts`.
pub fn supports_selected_weapon_product(product: &ProductExpectation) -> bool {
    supports_selected_weapon_product_fields(product.family, product.edition, product.campaign)
}

/// `supportsSelectedWeaponProduct` over installed-catalog fields.
fn supports_selected_weapon_product_fields(family: &str, edition: &str, campaign: &str) -> bool {
    if family == "q3" {
        return campaign == "baseq3" || campaign == "missionpack";
    }
    if edition != "classic" && edition != "rerelease" {
        return false;
    }
    if family == "q1" {
        return ["id1", "hipnotic", "rogue"].contains(&campaign)
            || (edition == "rerelease" && ["dopa", "mg1", "mg3"].contains(&campaign));
    }
    family == "q2"
        && (["baseq2", "xatrix", "rogue"].contains(&campaign)
            || (edition == "rerelease" && campaign == "mg2"))
}

/// `canonicalWeaponSource` in `src/content/catalog/weapons.ts`.
pub fn canonical_weapon_source(
    map: &crate::equipment_timing::ProviderReference,
    weapon: &crate::equipment_timing::ProviderReference,
    catalog: &InstalledCatalog,
) -> Result<crate::equipment_timing::ProviderReference, String> {
    use crate::equipment_timing::ProviderReference;
    use crate::q_catalog_addons::EQUIPMENT_PROVIDERS;
    if EQUIPMENT_PROVIDERS.iter().any(|(_, provider)| *provider == weapon.provider) {
        return Ok(weapon.clone());
    }
    if weapon.provider.starts_with("q3:") {
        let product = catalog.require(&weapon.content)?;
        if product.family != "q3"
            || !supports_selected_weapon_product_fields(&product.family, &product.edition, &product.campaign)
        {
            return Ok(weapon.clone());
        }
        let provider = format!("q3:weapons/{}/{}", product.edition, product.campaign);
        if weapon.provider != "q3:official" && weapon.provider != provider {
            return Err(format!("Selected Q3 weapon role does not match {}", weapon.content));
        }
        if weapon.content == map.content && map.provider == "q3:official" {
            return Ok(map.clone());
        }
        if product.campaign == "baseq3" && !map.provider.starts_with("q3:") && weapon.provider == "q3:official" {
            return Ok(weapon.clone());
        }
        return Ok(ProviderReference { provider, content: weapon.content.clone() });
    }
    let family = if weapon.provider.starts_with("q1:") {
        "q1"
    } else if weapon.provider.starts_with("q2:") {
        "q2"
    } else {
        return Ok(weapon.clone());
    };
    let role = weapon.provider.starts_with(&format!("{family}:weapons/"));
    if !role && weapon.provider != format!("{family}:official") {
        return Err(format!("Unsupported {} weapon provider {}", family.to_uppercase(), weapon.provider));
    }
    let product = catalog.require(&weapon.content)?;
    let supported = product.family == family
        && supports_selected_weapon_product_fields(&product.family, &product.edition, &product.campaign);
    if !supported {
        if role || weapon.content != map.content || product.family != family {
            return Err(format!("Selected {} arsenal has no source adapter: {}", family.to_uppercase(), weapon.content));
        }
        return Ok(weapon.clone());
    }
    let provider = format!("{family}:weapons/{}/{}", product.edition, product.campaign);
    if role && weapon.provider != provider {
        return Err(format!("Selected weapon role {} does not match {}", weapon.provider, weapon.content));
    }
    if weapon.content == map.content && map.provider == format!("{family}:official") {
        Ok(map.clone())
    } else {
        Ok(ProviderReference { provider, content: weapon.content.clone() })
    }
}

/// Client-facing product expectation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductExpectation {
    pub id: &'static str,
    pub family: &'static str,
    pub edition: &'static str,
    pub campaign: &'static str,
    pub title: &'static str,
    pub content_directory: &'static str,
    pub base_product: Option<&'static str>,
    pub required_programs: &'static [&'static str],
    pub native_programs: &'static [&'static str],
}

/// `expectedProducts` in `src/content/catalog/products.ts`.
pub const EXPECTED_PRODUCTS: &[ProductExpectation] = &[
    ProductExpectation { id: "q1-classic-id1", family: "q1", edition: "classic", campaign: "id1", title: "Quake", content_directory: "q1/id1", base_product: None, required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-hipnotic", family: "q1", edition: "classic", campaign: "hipnotic", title: "Scourge of Armagon", content_directory: "q1/hipnotic", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-rogue", family: "q1", edition: "classic", campaign: "rogue", title: "Dissolution of Eternity", content_directory: "q1/rogue", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-ctf", family: "q1", edition: "classic", campaign: "ctf", title: "Threewave Capture the Flag", content_directory: "q1/ctf", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-dopa", family: "q1", edition: "classic", campaign: "dopa", title: "Dimension of the Past", content_directory: "q1/rerelease/dopa", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-mg1", family: "q1", edition: "classic", campaign: "mg1", title: "Dimension of the Machine", content_directory: "q1/rerelease/mg1", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-mg3", family: "q1", edition: "classic", campaign: "mg3", title: "Dawn of the Machine", content_directory: "q1/rerelease/mg3", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-classic-quake64", family: "q1", edition: "classic", campaign: "quake64", title: "Quake 64", content_directory: "q1/rerelease/q64", base_product: Some("q1-classic-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-id1", family: "q1", edition: "rerelease", campaign: "id1", title: "Quake", content_directory: "q1/rerelease/id1", base_product: None, required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-hipnotic", family: "q1", edition: "rerelease", campaign: "hipnotic", title: "Scourge of Armagon", content_directory: "q1/rerelease/hipnotic", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-rogue", family: "q1", edition: "rerelease", campaign: "rogue", title: "Dissolution of Eternity", content_directory: "q1/rerelease/rogue", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-dopa", family: "q1", edition: "rerelease", campaign: "dopa", title: "Dimension of the Past", content_directory: "q1/rerelease/dopa", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-mg1", family: "q1", edition: "rerelease", campaign: "mg1", title: "Dimension of the Machine", content_directory: "q1/rerelease/mg1", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-mg3", family: "q1", edition: "rerelease", campaign: "mg3", title: "Dawn of the Machine", content_directory: "q1/rerelease/mg3", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-ctf", family: "q1", edition: "rerelease", campaign: "ctf", title: "Capture the Flag", content_directory: "q1/rerelease/ctf", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld", family: "q1", edition: "quakeworld", campaign: "id1", title: "QuakeWorld", content_directory: "q1/qw", base_product: Some("q1-classic-id1"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld-hipnotic", family: "q1", edition: "quakeworld", campaign: "hipnotic", title: "Scourge of Armagon (QuakeWorld)", content_directory: "q1/hipnotic", base_product: Some("q1-quakeworld"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld-rogue", family: "q1", edition: "quakeworld", campaign: "rogue", title: "Dissolution of Eternity (QuakeWorld)", content_directory: "q1/rogue", base_product: Some("q1-quakeworld"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld-dopa", family: "q1", edition: "quakeworld", campaign: "dopa", title: "Dimension of the Past (QuakeWorld)", content_directory: "q1/rerelease/dopa", base_product: Some("q1-quakeworld"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld-mg1", family: "q1", edition: "quakeworld", campaign: "mg1", title: "Dimension of the Machine (QuakeWorld)", content_directory: "q1/rerelease/mg1", base_product: Some("q1-quakeworld"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld-mg3", family: "q1", edition: "quakeworld", campaign: "mg3", title: "Dawn of the Machine (QuakeWorld)", content_directory: "q1/rerelease/mg3", base_product: Some("q1-quakeworld"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-quakeworld-quake64", family: "q1", edition: "quakeworld", campaign: "quake64", title: "Quake 64 (QuakeWorld)", content_directory: "q1/rerelease/q64", base_product: Some("q1-quakeworld"), required_programs: &["qwprogs.dat"], native_programs: &[] },
    ProductExpectation { id: "q1-rerelease-quake64", family: "q1", edition: "rerelease", campaign: "quake64", title: "Quake 64", content_directory: "q1/rerelease/q64", base_product: Some("q1-rerelease-id1"), required_programs: &["progs.dat"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-baseq2", family: "q2", edition: "classic", campaign: "baseq2", title: "Quake II", content_directory: "q2/baseq2", base_product: None, required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-xatrix", family: "q2", edition: "classic", campaign: "xatrix", title: "The Reckoning", content_directory: "q2/xatrix", base_product: Some("q2-classic-baseq2"), required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-rogue", family: "q2", edition: "classic", campaign: "rogue", title: "Ground Zero", content_directory: "q2/rogue", base_product: Some("q2-classic-baseq2"), required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-ctf", family: "q2", edition: "classic", campaign: "ctf", title: "Capture the Flag", content_directory: "q2/ctf", base_product: Some("q2-classic-baseq2"), required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-lmctf", family: "q2", edition: "classic", campaign: "lmctf", title: "Loki's Minions CTF", content_directory: "q2/lmctf", base_product: Some("q2-classic-baseq2"), required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-mg2", family: "q2", edition: "classic", campaign: "mg2", title: "Call of the Machine", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-classic-baseq2"), required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-classic-n64", family: "q2", edition: "classic", campaign: "n64", title: "Quake II 64", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-classic-baseq2"), required_programs: &["gamex86.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-lmctf", family: "q2", edition: "rerelease", campaign: "lmctf", title: "Loki's Minions CTF", content_directory: "q2/lmctf", base_product: Some("q2-rerelease-baseq2"), required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-baseq2", family: "q2", edition: "rerelease", campaign: "baseq2", title: "Quake II", content_directory: "q2/rerelease/baseq2", base_product: None, required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-xatrix", family: "q2", edition: "rerelease", campaign: "xatrix", title: "The Reckoning", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-rerelease-baseq2"), required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-rogue", family: "q2", edition: "rerelease", campaign: "rogue", title: "Ground Zero", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-rerelease-baseq2"), required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-ctf", family: "q2", edition: "rerelease", campaign: "ctf", title: "Capture the Flag", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-rerelease-baseq2"), required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-mg2", family: "q2", edition: "rerelease", campaign: "mg2", title: "Call of the Machine", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-rerelease-baseq2"), required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q2-rerelease-n64", family: "q2", edition: "rerelease", campaign: "n64", title: "Quake II 64", content_directory: "q2/rerelease/baseq2", base_product: Some("q2-rerelease-baseq2"), required_programs: &["game_x64.dll"], native_programs: &[] },
    ProductExpectation { id: "q3-baseq3", family: "q3", edition: "classic", campaign: "baseq3", title: "Quake III Arena", content_directory: "q3a/baseq3", base_product: None, required_programs: &["vm/qagame.qvm", "vm/cgame.qvm", "vm/ui.qvm"], native_programs: &[] },
    ProductExpectation { id: "q3-missionpack", family: "q3", edition: "classic", campaign: "missionpack", title: "Team Arena", content_directory: "q3a/missionpack", base_product: Some("q3-baseq3"), required_programs: &["vm/qagame.qvm", "vm/cgame.qvm", "vm/ui.qvm"], native_programs: &[] },
    ProductExpectation { id: "q3-demota", family: "q3", edition: "demo", campaign: "demota", title: "Quake III restricted demo content", content_directory: "q3a/demota", base_product: None, required_programs: &["vm/qagame.qvm", "vm/cgame.qvm", "vm/ui.qvm"], native_programs: &[] },
];

/// An installed-catalog product view (the `CatalogProduct` fields the
/// source-program walk reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogProduct {
    pub id: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub base_product: Option<String>,
    pub required_programs: Vec<String>,
    pub native_programs: Vec<String>,
    pub installed: bool,
}

/// A collection of installed products with `require` lookup.
#[derive(Clone, Debug, Default)]
pub struct InstalledCatalog {
    pub products: Vec<CatalogProduct>,
}

impl InstalledCatalog {
    /// `InstalledCatalog.require`
    pub fn require(&self, id: &str) -> Result<&CatalogProduct, String> {
        self.products
            .iter()
            .find(|product| product.id == id)
            .ok_or_else(|| format!("Unknown catalog content {id}"))
    }
}

/// `sourceProgramProduct`
pub fn source_program_product<'a>(catalog: &'a InstalledCatalog, content: &str) -> Result<&'a CatalogProduct, String> {
    let mut product = catalog.require(content)?;
    let mut visited = std::collections::HashSet::new();
    loop {
        let expectation_known = EXPECTED_PRODUCTS.iter().any(|expected| expected.id == product.id);
        if expectation_known
            || !product.required_programs.is_empty()
            || !product.native_programs.is_empty()
            || product.base_product.is_none()
        {
            return Ok(product);
        }
        if !visited.insert(product.id.clone()) {
            return Err("Cyclic source program dependency".to_string());
        }
        let base = catalog.require(product.base_product.as_deref().unwrap())?;
        if base.family != product.family || base.edition != product.edition {
            return Err("Source program dependency changes game family or edition".to_string());
        }
        product = base;
    }
}

/// `sourceProgramImplementation`
pub fn source_program_implementation(product: &ProductExpectation) -> String {
    format!("{}:source/{}/{}", product.family, product.edition, product.campaign)
}

/// Execution module view for `selectedSourceProgram`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionModuleView {
    pub role: String,
    pub kind: String,
    pub provider: String,
    pub content: String,
    pub implementation: String,
}

/// Map owner view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapOwnerView {
    pub provider: String,
    pub content: String,
}

/// `selectedSourceProgram`
pub fn selected_source_program(
    execution: &[ExecutionModuleView],
    map_owner: &MapOwnerView,
) -> Result<Option<String>, String> {
    let owner = map_owner;
    if let Some(module) = execution.iter().find(|module| {
        module.role == "server-game" && module.provider == owner.provider && module.content == owner.content
    }) {
        if module.kind != "typescript" || module.implementation == owner.provider {
            return Ok(owner.content.split(':').nth(2).map(str::to_string));
        }
        let mut parts = owner.content.split(':');
        let (family, edition) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let product = EXPECTED_PRODUCTS
            .iter()
            .find(|product| {
                product.family == family
                    && product.edition == edition
                    && source_program_implementation(product) == module.implementation
            })
            .ok_or_else(|| format!("Unsupported source implementation {}", module.implementation))?;
        return Ok(Some(product.campaign.to_string()));
    }
    Ok(owner.content.split(':').nth(2).map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(
        id: &str,
        family: &str,
        edition: &str,
        base_product: Option<&str>,
        required: &[&str],
        native: &[&str],
    ) -> CatalogProduct {
        CatalogProduct {
            id: id.to_string(),
            family: family.to_string(),
            edition: edition.to_string(),
            campaign: family.to_string(),
            base_product: base_product.map(str::to_string),
            required_programs: required.iter().map(|item| item.to_string()).collect(),
            native_programs: native.iter().map(|item| item.to_string()).collect(),
            installed: true,
        }
    }

    #[test]
    fn selected_weapon_products() {
        fn expectation(family: &'static str, edition: &'static str, campaign: &'static str) -> ProductExpectation {
            ProductExpectation {
                id: "test",
                family,
                edition,
                campaign,
                title: "test",
                content_directory: "test",
                base_product: None,
                required_programs: &[],
                native_programs: &[],
            }
        }
        assert!(supports_selected_weapon_product(&expectation("q3", "classic", "baseq3")));
        assert!(supports_selected_weapon_product(&expectation("q3", "classic", "missionpack")));
        assert!(!supports_selected_weapon_product(&expectation("q3", "classic", "team-arena")));
        assert!(supports_selected_weapon_product(&expectation("q1", "classic", "id1")));
        assert!(supports_selected_weapon_product(&expectation("q1", "rerelease", "dopa")));
        assert!(!supports_selected_weapon_product(&expectation("q1", "classic", "dopa")));
        assert!(!supports_selected_weapon_product(&expectation("q1", "quakeworld", "id1")));
        assert!(supports_selected_weapon_product(&expectation("q2", "classic", "baseq2")));
        assert!(supports_selected_weapon_product(&expectation("q2", "rerelease", "mg2")));
        assert!(!supports_selected_weapon_product(&expectation("q2", "classic", "mg2")));
    }

    fn installed(id: &str, family: &str, edition: &str, campaign: &str) -> CatalogProduct {
        CatalogProduct {
            id: id.to_string(),
            family: family.to_string(),
            edition: edition.to_string(),
            campaign: campaign.to_string(),
            base_product: None,
            required_programs: Vec::new(),
            native_programs: Vec::new(),
            installed: true,
        }
    }

    #[test]
    fn canonical_sources() {
        use crate::equipment_timing::ProviderReference;
        let catalog = InstalledCatalog {
            products: vec![
                installed("q1-classic-id1", "q1", "classic", "id1"),
                installed("q1-classic-dopa", "q1", "classic", "dopa"),
                installed("q3-baseq3", "q3", "classic", "baseq3"),
                installed("q3-demota", "q3", "demo", "demota"),
            ],
        };
        let reference = |provider: &str, content: &str| ProviderReference {
            provider: provider.to_string(),
            content: content.to_string(),
        };
        // Equipment providers never canonicalize (and never hit the catalog).
        let equipment = reference("q1:equipment/threewave-grapple", "unknown");
        assert_eq!(canonical_weapon_source(&reference("q1:official", "x"), &equipment, &catalog).unwrap(), equipment);
        // Unknown families pass through.
        let foreign = reference("other:weapons/x", "unknown");
        assert_eq!(canonical_weapon_source(&reference("q1:official", "x"), &foreign, &catalog).unwrap(), foreign);
        // Matching official pairs return the map reference.
        let map = reference("q1:official", "q1-classic-id1");
        assert_eq!(canonical_weapon_source(&map, &map.clone(), &catalog).unwrap(), map);
        // Official weapon on another content gets the campaign role provider.
        let official = reference("q1:official", "q1-classic-id1");
        assert_eq!(
            canonical_weapon_source(&reference("q1:official", "elsewhere"), &official, &catalog).unwrap().provider,
            "q1:weapons/classic/id1"
        );
        // A mismatched weapon role is rejected.
        let rogue_role = reference("q1:weapons/classic/rogue", "q1-classic-id1");
        assert!(canonical_weapon_source(&map, &rogue_role, &catalog).is_err());
        // Unsupported providers are rejected.
        let odd = reference("q1:weapons", "q1-classic-id1");
        assert!(canonical_weapon_source(&map, &odd, &catalog).is_err());
        // Unsupported products are rejected for a foreign map.
        let dopa = reference("q1:official", "q1-classic-dopa");
        assert!(canonical_weapon_source(&reference("q1:official", "elsewhere"), &dopa, &catalog).is_err());
        // Q3 official pair on the same content returns the map.
        let q3_map = reference("q3:official", "q3-baseq3");
        assert_eq!(canonical_weapon_source(&q3_map, &q3_map.clone(), &catalog).unwrap(), q3_map);
        // Q3 official on a foreign map keeps its official provider for baseq3.
        let q3_weapon = reference("q3:official", "q3-baseq3");
        assert_eq!(canonical_weapon_source(&map, &q3_weapon, &catalog).unwrap(), q3_weapon);
        // Q3 role mismatch is rejected.
        let q3_role = reference("q3:weapons/classic/missionpack", "q3-baseq3");
        assert!(canonical_weapon_source(&q3_map, &q3_role, &catalog).is_err());
        // Unsupported Q3 products pass through untouched.
        let demo = reference("q3:official", "q3-demota");
        assert_eq!(canonical_weapon_source(&q3_map, &demo, &catalog).unwrap(), demo);
    }

    #[test]
    fn implementation_names_source() {
        let expected = EXPECTED_PRODUCTS.iter().find(|product| product.id == "q1-classic-id1").unwrap();
        assert_eq!(source_program_implementation(expected), "q1:source/classic/id1");
        assert_eq!(EXPECTED_PRODUCTS.len(), 40);
    }

    #[test]
    fn walk_follows_base_products() {
        let catalog = InstalledCatalog {
            products: vec![
                product("q1-classic-id1", "q1", "classic", None, &["progs.dat"], &[]),
                product("custom-pack", "q1", "classic", Some("q1-classic-id1"), &[], &[]),
            ],
        };
        let found = source_program_product(&catalog, "custom-pack").unwrap();
        assert_eq!(found.id, "q1-classic-id1");
    }

    #[test]
    fn walk_rejects_family_change_and_cycles() {
        let catalog = InstalledCatalog {
            products: vec![
                product("a", "q1", "classic", Some("b"), &[], &[]),
                product("b", "q2", "classic", None, &["progs.dat"], &[]),
            ],
        };
        assert!(source_program_product(&catalog, "a").is_err());
        let cyclic = InstalledCatalog {
            products: vec![
                product("a", "q1", "classic", Some("b"), &[], &[]),
                product("b", "q1", "classic", Some("a"), &[], &[]),
            ],
        };
        assert!(source_program_product(&cyclic, "a").is_err());
    }

    #[test]
    fn selected_program_echoes_owner_content() {
        let execution = [ExecutionModuleView {
            role: "server-game".to_string(),
            kind: "typescript".to_string(),
            provider: "q1-mod".to_string(),
            content: "q1:classic:id1".to_string(),
            implementation: "q1-mod".to_string(),
        }];
        let owner = MapOwnerView { provider: "q1-mod".to_string(), content: "q1:classic:id1".to_string() };
        assert_eq!(selected_source_program(&execution, &owner).unwrap().as_deref(), Some("id1"));
    }
}
