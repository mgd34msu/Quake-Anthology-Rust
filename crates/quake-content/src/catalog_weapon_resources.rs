// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected weapon resource + timing selection.
//! Port of `src/content/catalog/weapons.ts` (`weaponResources`,
//! `selectedWeaponResources`, `selectedWeaponTiming`).

use crate::catalog_products::{InstalledCatalog, ProductExpectation, EXPECTED_PRODUCTS};
use crate::catalog_timing::{native_provider_timing, GameFamily, ProviderTiming};
use crate::equipment_timing::{ProviderReference, ResourceRequest};
use crate::q1_mission_weapons::MISSION_WEAPONS;
use crate::q1_precache::{WORLD_MODELS, WORLD_SOUNDS};
use crate::q2_missionpack_weapons::{ROGUE_WEAPONS, XATRIX_WEAPONS};
use crate::q2_weapon_definitions::Q2_BASE_WEAPONS;
use crate::q3_weapon_items::Q3_WEAPON_ITEMS;
use crate::weapon_hud::{q1_weapon_pictures, weapon_hud_icons, weapon_hud_resources};
use crate::weapon_paths::{q2_registered_weapon_resources, Q2RegisteredWeapon};

// ---------------------------------------------------------------------------
// Live registration dispatch (`q2RegisteredWeaponResources` host leg)
// ---------------------------------------------------------------------------
//
// TS takes `Pick<Q2Weapons, "registeredDefinitions">`: at precache time it
// queries the live weapon set (`q2.weapons.registeredDefinitions()`),
// reflecting every `register()` call made during composition, and only then
// reduces the set to resource paths. The slice kernel
// `q2_registered_weapon_resources` in `weapon_paths` is that reduction; the
// trait below is the seam that supplies the live set, so host-loop dispatch
// never hard-codes the table.

/// Host seam for `weapons.registeredDefinitions()` (`Q2Weapons` in TS):
/// the live, runtime-registered definitions behind the weapon set the host
/// loop owns.
pub trait Q2RegisteredWeaponSource {
    fn registered_definitions(&self) -> Vec<Q2RegisteredWeapon>;
}

/// `q2RegisteredWeaponResources` dispatch: query the live registered set
/// once per call, then run the slice kernel over it.
pub fn q2_registered_weapon_resources_live<W: Q2RegisteredWeaponSource + ?Sized>(
    weapons: &W,
    rerelease: bool,
) -> Vec<String> {
    let definitions = weapons.registered_definitions();
    q2_registered_weapon_resources(&definitions, rerelease)
}

/// The static `Pick` object TS builds inside `weaponResources`
/// (`registeredDefinitions: () => [...base, ...xatrix?, ...rogue?]`).
struct StaticQ2Weapons(Vec<Q2RegisteredWeapon>);

impl Q2RegisteredWeaponSource for StaticQ2Weapons {
    fn registered_definitions(&self) -> Vec<Q2RegisteredWeapon> {
        self.0.clone()
    }
}

/// Live `Q2WeaponsRegistry` seam: resolve each registered name to its
/// definition row, base first then the mission-pack tables, in
/// registration order. Names with no table row (extension-only) are
/// skipped, matching `Q2WeaponsRegistry::registered_definitions`.
impl Q2RegisteredWeaponSource for crate::q2_weapons::Q2WeaponsRegistry {
    fn registered_definitions(&self) -> Vec<Q2RegisteredWeapon> {
        let mut definitions = Vec::new();
        for name in &self.registered {
            if let Some(definition) = Q2_BASE_WEAPONS
                .iter()
                .find(|definition| definition.name == name)
            {
                definitions.push(Q2RegisteredWeapon::from(definition));
            } else if let Some(definition) = XATRIX_WEAPONS
                .iter()
                .find(|definition| definition.name == name)
            {
                definitions.push(Q2RegisteredWeapon::from(definition));
            } else if let Some(definition) = ROGUE_WEAPONS
                .iter()
                .find(|definition| definition.name == name)
            {
                definitions.push(Q2RegisteredWeapon::from(definition));
            }
        }
        definitions
    }
}

/// `q1BaseWeaponPaths` in `src/content/catalog/weapons.ts`: palette plus
/// the weapon/projectile subset of the world precaches.
pub fn q1_base_weapon_paths() -> Vec<String> {
    let mut paths = vec!["gfx/palette.lmp".to_string()];
    for sound in WORLD_SOUNDS.iter() {
        if sound.starts_with("weapons/") || sound.starts_with("player/axhit") {
            paths.push(format!("sound/{sound}"));
        }
    }
    for model in WORLD_MODELS.iter() {
        if model.starts_with("progs/v_")
            || [
                "progs/missile.mdl",
                "progs/grenade.mdl",
                "progs/spike.mdl",
                "progs/s_spike.mdl",
                "progs/bolt2.mdl",
            ]
            .contains(model)
        {
            paths.push(model.to_string());
        }
    }
    paths
}

/// `q1HipnoticWeaponPaths` in `src/content/catalog/weapons.ts`.
pub fn q1_hipnotic_weapon_paths() -> Vec<String> {
    let mut paths = Vec::new();
    for weapon in MISSION_WEAPONS
        .iter()
        .filter(|weapon| weapon.id.starts_with("hipnotic:"))
    {
        paths.push(weapon.model.to_string());
        paths.push(weapon.world_model.to_string());
    }
    paths.push("progs/lasrspik.mdl".to_string());
    paths.push("progs/proxbomb.mdl".to_string());
    for sound in [
        "hipweap/laserg.wav",
        "hipweap/laserric.wav",
        "enforcer/enfstop.wav",
        "hipweap/proxbomb.wav",
        "hipweap/proxwarn.wav",
        "hipweap/mjoltink.wav",
        "knight/sword1.wav",
        "hipweap/mjolslap.wav",
        "hipweap/mjolhit.wav",
    ] {
        paths.push(format!("sound/{sound}"));
    }
    paths
}

/// `q1RogueWeaponPaths` in `src/content/catalog/weapons.ts`.
pub fn q1_rogue_weapon_paths() -> Vec<String> {
    let mut paths = Vec::new();
    for weapon in MISSION_WEAPONS
        .iter()
        .filter(|weapon| weapon.id.starts_with("rogue:"))
    {
        paths.push(weapon.model.to_string());
        paths.push(weapon.world_model.to_string());
    }
    for path in [
        "progs/hook.mdl",
        "progs/v_grpple.mdl",
        "sound/weapons/chain1.wav",
        "sound/pendulum/hit.wav",
        "progs/lspike.mdl",
        "progs/mervup.mdl",
        "progs/rockup.mdl",
        "progs/rockup_d.mdl",
        "progs/plasma.mdl",
        "sound/plasma/flight.wav",
        "sound/plasma/fire.wav",
        "sound/plasma/explode.wav",
        "sound/weapons/spike2.wav",
        "sound/weapons/lhit.wav",
    ] {
        paths.push(path.to_string());
    }
    paths
}

/// `q1Mg3WeaponPaths` in `src/content/catalog/weapons.ts`.
pub fn q1_mg3_weapon_paths() -> Vec<String> {
    let mut paths = vec![
        "progs/lasrspik.mdl".to_string(),
        "progs/v_laserg.mdl".to_string(),
        "progs/v_hammer.mdl".to_string(),
        "progs/v_hammer_glow.mdl".to_string(),
        "progs/v_bloodshot.mdl".to_string(),
        "progs/v_bloodshot2.mdl".to_string(),
    ];
    paths.extend(
        q1_hipnotic_weapon_paths()
            .into_iter()
            .filter(|path| path.starts_with("sound/") && !path.contains("prox")),
    );
    paths
}

fn expectation<'a>(
    catalog: &'a InstalledCatalog,
    content: &str,
) -> Result<&'a ProductExpectation, String> {
    let product = catalog.require(content)?;
    EXPECTED_PRODUCTS
        .iter()
        .find(|entry| entry.id == product.id)
        .ok_or_else(|| format!("Unknown catalog content {}", product.id))
}

fn is_equipment_provider(provider: &str) -> bool {
    crate::q_catalog_addons::EQUIPMENT_PROVIDERS
        .iter()
        .any(|(_, equipment)| *equipment == provider)
}

/// `weaponHudResources` in `content/catalog/weapon-hud.ts`: HUD icon
/// paths across every family item list, tagged with the weapon content.
fn hud_resources(weapon: &ProviderReference, product: &ProductExpectation) -> Vec<ResourceRequest> {
    let hud_product = crate::weapon_hud::ProductExpectation {
        family: product.family.to_string(),
        campaign: product.campaign.to_string(),
        edition: product.edition.to_string(),
    };
    let product = &hud_product;
    let items: Vec<String> = if product.family == "q1" {
        q1_weapon_pictures(&product.campaign)
            .iter()
            .map(|entry| entry.item.clone())
            .collect()
    } else if product.family == "q2" {
        let mut items = Q2_BASE_WEAPONS
            .iter()
            .map(|entry| entry.item.to_string())
            .collect::<Vec<_>>();
        if product.edition == "rerelease" || product.campaign == "xatrix" {
            items.extend(XATRIX_WEAPONS.iter().map(|entry| entry.item.to_string()));
        }
        if product.edition == "rerelease" || product.campaign == "rogue" {
            items.extend(ROGUE_WEAPONS.iter().map(|entry| entry.item.to_string()));
        }
        items
    } else {
        Q3_WEAPON_ITEMS
            .iter()
            .map(|entry| entry.item.to_string())
            .collect()
    };
    let icons = items
        .iter()
        .filter_map(|item| weapon_hud_icons(product, item))
        .collect::<Vec<_>>();
    weapon_hud_resources(product, &icons)
        .into_iter()
        .map(|path| ResourceRequest {
            content: weapon.content.clone(),
            path,
        })
        .collect()
}

/// `weaponResources` in `src/content/catalog/weapons.ts`.
pub fn weapon_resources(
    map: &ProviderReference,
    weapons: &[ProviderReference],
    catalog: &InstalledCatalog,
) -> Result<Vec<ResourceRequest>, String> {
    let mut resources = Vec::new();
    for reference in weapons {
        let weapon = crate::catalog_products::canonical_weapon_source(map, reference, catalog)?;
        if is_equipment_provider(&weapon.provider) {
            continue;
        }
        let product = expectation(catalog, &weapon.content)?;
        if weapon.provider.starts_with("q2:")
            && product.family == "q2"
            && ["baseq2", "xatrix", "rogue", "mg2"].contains(&product.campaign)
            && (product.edition == "classic" || product.edition == "rerelease")
        {
            let mut definitions = Q2_BASE_WEAPONS
                .iter()
                .map(Q2RegisteredWeapon::from)
                .collect::<Vec<_>>();
            if product.edition == "rerelease" || product.campaign == "xatrix" {
                definitions.extend(XATRIX_WEAPONS.iter().map(Q2RegisteredWeapon::from));
            }
            if product.edition == "rerelease" || product.campaign == "rogue" {
                definitions.extend(ROGUE_WEAPONS.iter().map(Q2RegisteredWeapon::from));
            }
            resources.extend(
                q2_registered_weapon_resources_live(
                    &StaticQ2Weapons(definitions),
                    product.edition == "rerelease",
                )
                .into_iter()
                .map(|path| ResourceRequest {
                    content: weapon.content.clone(),
                    path,
                }),
            );
            resources.extend(hud_resources(&weapon, product));
            continue;
        }
        if weapon.provider.starts_with("q3:") && product.family == "q3" {
            resources.extend(hud_resources(&weapon, product));
            continue;
        }
        if !weapon.provider.starts_with("q1:")
            || product.family != "q1"
            || !["id1", "hipnotic", "rogue", "dopa", "mg1", "mg3"].contains(&product.campaign)
            || (product.edition != "classic" && product.edition != "rerelease")
        {
            continue;
        }
        let mut paths = q1_base_weapon_paths();
        if product.campaign == "hipnotic" {
            paths.extend(q1_hipnotic_weapon_paths());
        } else if product.campaign == "rogue" {
            paths.extend(q1_rogue_weapon_paths());
        } else if product.campaign == "mg3" {
            paths.extend(q1_mg3_weapon_paths());
        }
        resources.extend(paths.into_iter().map(|path| ResourceRequest {
            content: weapon.content.clone(),
            path,
        }));
        resources.extend(hud_resources(&weapon, product));
    }
    Ok(resources)
}

/// `selectedWeaponResources` in `src/content/catalog/weapons.ts`.
pub fn selected_weapon_resources(
    map: &ProviderReference,
    weapons: &[ProviderReference],
    catalog: &InstalledCatalog,
) -> Result<Vec<ResourceRequest>, String> {
    Ok(weapon_resources(map, weapons, catalog)?
        .into_iter()
        .filter(|resource| resource.content != map.content)
        .collect())
}

/// `selectedWeaponTiming` in `src/content/catalog/weapons.ts`.
pub fn selected_weapon_timing(
    map: &ProviderReference,
    weapons: &[ProviderReference],
    catalog: &InstalledCatalog,
) -> Result<Vec<ProviderTiming>, String> {
    let map_family = expectation(catalog, &map.content)?.family;
    let mut timing = Vec::new();
    let mut providers: Vec<(String, String)> = Vec::new();
    for reference in weapons {
        let weapon = crate::catalog_products::canonical_weapon_source(map, reference, catalog)?;
        if is_equipment_provider(&weapon.provider) {
            continue;
        }
        if weapon.content == map.content {
            continue;
        }
        let product = expectation(catalog, &weapon.content)?;
        let supported = crate::catalog_products::supports_selected_weapon_product(product)
            && weapon.provider.starts_with(&format!("{}:", product.family));
        if !supported {
            continue;
        }
        let prior = providers
            .iter()
            .find(|(provider, _)| *provider == weapon.provider)
            .map(|(_, content)| content.clone());
        if weapon.provider == map.provider
            || (prior.is_some() && prior.as_deref() != Some(weapon.content.as_str()))
        {
            return Err(format!(
                "Selected weapon provider {} has conflicting content",
                weapon.provider
            ));
        }
        if (map_family == product.family
            && !weapon
                .provider
                .starts_with(&format!("{}:weapons/", product.family)))
            || prior.is_some()
        {
            continue;
        }
        providers.push((weapon.provider.clone(), weapon.content.clone()));
        timing.push(native_provider_timing(
            &weapon.provider,
            match product.family {
                "q1" => GameFamily::Q1,
                "q2" => GameFamily::Q2,
                _ => GameFamily::Q3,
            },
            product.edition == "rerelease",
        ));
    }
    Ok(timing)
}
