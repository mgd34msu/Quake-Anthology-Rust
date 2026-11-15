
// ---------------------------------------------------------------------------
// Equipment selection
// ---------------------------------------------------------------------------
//
// Port of `grappleForProduct`/`grappleStyles`/`offhandGrenadeSource`/
// `nativeEquipment` (`content/catalog/equipment.ts`).

use crate::catalog_products::{CatalogProduct, InstalledCatalog};
use crate::equipment_timing::{EquipmentSelection, GrappleSelection, HandGrenadeSelection, ProviderReference};

/// Grapple selection for one product (None when not a ctf/lmctf product).
pub fn grapple_for_product(product: &CatalogProduct) -> Option<GrappleSelection> {
    let family = product.family.as_str();
    let edition = product.edition.as_str();
    let campaign = product.campaign.as_str();
    let source = ProviderReference {
        provider: match (family, campaign) {
            ("q1", "ctf") => "q1:equipment/threewave-grapple".to_string(),
            ("q2", "ctf") => "q2:equipment/ctf-grapple".to_string(),
            _ => "q2:equipment/lmctf-grapple".to_string(),
        },
        content: product.id.clone(),
    };
    match (family, campaign, edition) {
        ("q1", "ctf", "classic" | "rerelease") => Some(GrappleSelection::Enabled {
            source,
            binding: "slot".to_string(),
            mechanic: "q1-threewave".to_string(),
            edition: edition.to_string(),
            module_artifact_path: None,
            presentation: Vec::new(),
            cable_models: Vec::new(),
            sounds: Vec::new(),
        }),
        ("q2", "ctf", "classic" | "rerelease") => Some(GrappleSelection::Enabled {
            source,
            binding: "slot".to_string(),
            mechanic: "q2-ctf".to_string(),
            edition: edition.to_string(),
            module_artifact_path: None,
            presentation: Vec::new(),
            cable_models: Vec::new(),
            sounds: Vec::new(),
        }),
        ("q2", "lmctf", "classic") => Some(GrappleSelection::Enabled {
            source,
            binding: "offhand".to_string(),
            mechanic: "q2-lmctf".to_string(),
            edition: edition.to_string(),
            module_artifact_path: None,
            presentation: Vec::new(),
            cable_models: Vec::new(),
            sounds: Vec::new(),
        }),
        _ => None,
    }
}

/// A grapple style entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleStyle {
    pub id: String,
    pub title: String,
    pub selection: GrappleSelection,
    pub unavailable: bool,
}

/// `grappleStyles`: installed-first, preferred-edition-first ctf/lmctf styles.
pub fn grapple_styles(catalog: &InstalledCatalog, preferred: &CatalogProduct) -> Vec<GrappleStyle> {
    let mut sources: Vec<&CatalogProduct> = catalog
        .products
        .iter()
        .filter(|product| product.campaign == "ctf" || product.campaign == "lmctf")
        .collect();
    sources.sort_by(|a, b| {
        let installed = |product: &&CatalogProduct| product.installed as i64;
        let preferred_match = |product: &&CatalogProduct| (product.edition == preferred.edition) as i64;
        preferred_match(b)
            .cmp(&preferred_match(a))
            .then_with(|| installed(b).cmp(&installed(a)))
    });
    let preferred_edition = preferred.edition.clone();
    let _ = preferred_edition;
    let mut styles: Vec<GrappleStyle> = Vec::new();
    for product in sources {
        let Some(selection) = grapple_for_product(product) else { continue };
        let (mechanic, edition) = match &selection {
            GrappleSelection::Enabled { mechanic, edition, .. } => (mechanic.clone(), edition.clone()),
            _ => continue,
        };
        if mechanic == "q1-threewave" && edition != "classic" {
            continue;
        }
        if styles.iter().any(|style| style.id == mechanic) {
            continue;
        }
        let title = match mechanic.as_str() {
            "q1-threewave" => "Threewave CTF (Quake 1)",
            "q2-ctf" => "Threewave CTF (Quake 2)",
            _ => "LMCTF (Quake 2)",
        };
        styles.push(GrappleStyle {
            id: mechanic,
            title: title.to_string(),
            selection,
            unavailable: !product.installed,
        });
    }
    styles
}

/// `offhandGrenadeSource`: installed baseq2 with preferred edition first.
pub fn offhand_grenade_source<'a>(
    catalog: &'a InstalledCatalog,
    preferred: &CatalogProduct,
) -> Option<&'a CatalogProduct> {
    let mut sources: Vec<&CatalogProduct> = catalog
        .products
        .iter()
        .filter(|product| {
            product.family == "q2"
                && product.campaign == "baseq2"
                && product.installed
                && (product.edition == "classic" || product.edition == "rerelease")
        })
        .collect();
    sources.sort_by(|a, b| {
        let match_b = (b.edition == preferred.edition) as i64;
        let match_a = (a.edition == preferred.edition) as i64;
        match_b.cmp(&match_a)
    });
    sources.into_iter().next()
}

/// `nativeEquipment`: threewave product short-circuits; otherwise the
/// rules product supplies the grapple.
pub fn native_equipment(
    catalog: &InstalledCatalog,
    map: &ProviderReference,
    match_: &ProviderReference,
) -> Result<EquipmentSelection, String> {
    let product = catalog.require(&map.content)?;
    let rules = catalog.require(&match_.content)?;
    let native = grapple_for_product(product);
    if let Some(GrappleSelection::Enabled { mechanic, .. }) = &native {
        if mechanic == "q1-threewave" {
            return Ok(EquipmentSelection {
                grapple: native.unwrap(),
                hand_grenades: HandGrenadeSelection::Disabled,
            });
        }
    }
    let source = if match_.provider == "q2:ctf" || match_.provider == "q2:lmctf" {
        rules
    } else {
        product
    };
    Ok(EquipmentSelection {
        grapple: grapple_for_product(source).unwrap_or(GrappleSelection::Disabled),
        hand_grenades: HandGrenadeSelection::Disabled,
    })
}

/// `validateEquipment`: sources must supply the declared provider
/// family/campaign/edition; hand-grenade ammunition must be whole numbers
/// within capacity.
pub fn validate_equipment(equipment: &EquipmentSelection, catalog: &InstalledCatalog) -> Result<(), String> {
    fn check(
        catalog: &InstalledCatalog,
        source: &ProviderReference,
        provider: &str,
        family: &str,
        campaign: &str,
        edition: &str,
    ) -> Result<(), String> {
        let product = catalog.require(&source.content)?;
        if source.provider != provider
            || product.family != family
            || product.campaign != campaign
            || product.edition != edition
        {
            return Err(format!(
                "Equipment source {}/{} does not supply {provider} {edition}",
                source.provider, source.content
            ));
        }
        Ok(())
    }
    match &equipment.grapple {
        GrappleSelection::Enabled { source, mechanic, edition, .. } => match mechanic.as_str() {
            "q1-threewave" => check(catalog, source, "q1:equipment/threewave-grapple", "q1", "ctf", edition)?,
            "q2-ctf" => check(catalog, source, "q2:equipment/ctf-grapple", "q2", "ctf", edition)?,
            "q2-lmctf" => check(catalog, source, "q2:equipment/lmctf-grapple", "q2", "lmctf", edition)?,
            "q3-qvm" => {
                let product = catalog.require(&source.content)?;
                if product.family != "q3" {
                    return Err("QVM hook source differs from its declared executable".to_string());
                }
            }
            _ => return Err(format!("Unknown grapple mechanic {mechanic}")),
        },
        GrappleSelection::Disabled => {}
    }
    match &equipment.hand_grenades {
        HandGrenadeSelection::Enabled { source, edition, initial_ammo, capacity, .. } => {
            check(catalog, source, "q2:equipment/hand-grenades", "q2", "baseq2", edition)?;
            if *initial_ammo < 0 || *capacity < *initial_ammo {
                return Err("Equipment hand grenade allowance must be whole ammunition within capacity".to_string());
            }
        }
        HandGrenadeSelection::Disabled => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests_eq {
    use super::*;
    fn product(id: &'static str, family: &'static str, edition: &'static str, campaign: &'static str, installed: bool) -> CatalogProduct {
        CatalogProduct {
            id: id.to_string(),
            family: family.to_string(),
            edition: edition.to_string(),
            campaign: campaign.to_string(),
            base_product: None,
            required_programs: Vec::new(),
            native_programs: Vec::new(),
            installed,
        }
    }

    #[test]
    fn styles() {
        let catalog = InstalledCatalog {
            products: vec![
                product("q2-ctf-classic", "q2", "classic", "ctf", true),
                product("q2-ctf-rerelease", "q2", "rerelease", "ctf", false),
                product("q1-ctf-rerelease", "q1", "rerelease", "ctf", true),
                product("q1-ctf-classic", "q1", "classic", "ctf", true),
            ],
        };
        let preferred = catalog.products[0].clone();
        let styles = grapple_styles(&catalog, &preferred);
        // q1 rerelease threewave is skipped; q2 ctf rerelease skipped by dedupe.
        assert!(styles.iter().any(|style| style.id == "q1-threewave"));
        assert!(styles.iter().any(|style| style.id == "q2-ctf"));
        assert_eq!(styles.len(), 2);
    }

    #[test]
    fn grenade_source() {
        let catalog = InstalledCatalog {
            products: vec![
                product("q2-base-classic", "q2", "classic", "baseq2", true),
                product("q2-base-rerelease", "q2", "rerelease", "baseq2", true),
            ],
        };
        let preferred = catalog.products[1].clone();
        assert_eq!(offhand_grenade_source(&catalog, &preferred).map(|p| p.id.as_str()), Some("q2-base-rerelease"));
    }

    #[test]
    fn validate() {
        let catalog = InstalledCatalog {
            products: vec![
                product("q1-ctf-classic", "q1", "classic", "ctf", true),
                product("q2-base-classic", "q2", "classic", "baseq2", true),
            ],
        };
        let selection = native_equipment(
            &catalog,
            &ProviderReference { provider: "q1:base".into(), content: "q1-ctf-classic".into() },
            &ProviderReference { provider: "q2:base".into(), content: "q2-base-classic".into() },
        )
        .unwrap();
        assert!(validate_equipment(&selection, &catalog).is_ok());
        let mut bad = selection.clone();
        if let GrappleSelection::Enabled { edition, .. } = &mut bad.grapple {
            *edition = "rerelease".to_string();
        }
        assert!(validate_equipment(&bad, &catalog).is_err());
    }

    #[test]
    fn native() {
        let catalog = InstalledCatalog {
            products: vec![
                product("q1-ctf-classic", "q1", "classic", "ctf", true),
                product("q2-base-classic", "q2", "classic", "baseq2", true),
            ],
        };
        let selection = native_equipment(
            &catalog,
            &ProviderReference { provider: "q1:base".into(), content: "q1-ctf-classic".into() },
            &ProviderReference { provider: "q2:base".into(), content: "q2-base-classic".into() },
        )
        .unwrap();
        assert!(matches!(selection.grapple, GrappleSelection::Enabled { ref mechanic, .. } if mechanic == "q1-threewave"));
    }
}
