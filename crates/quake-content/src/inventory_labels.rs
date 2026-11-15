// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected ammunition labels.
//! Port of `src/app/bootstrap/simulation/arsenal/inventory-labels.ts`
//! (`selectedAmmoLabel`). Q2 resolves the base item pickup name for
//! `item[3..]` first, then `q2MissionWeaponDisplayName` for
//! `item["q2:ammo_".len()..]` (mission weapon display name, then mission
//! ammo name).

/// Game family selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelFamily {
    Q1,
    Q2,
    Q3,
}

/// Q1 ammo labels.
pub fn q1_ammo_label(item: &str) -> Option<&'static str> {
    match item {
        "q1:ammo/shells" => Some("Shells"),
        "q1:ammo/nails" => Some("Nails"),
        "q1:ammo/rockets" => Some("Rockets"),
        "q1:ammo/cells" => Some("Cells"),
        "rogue:ammo/lava-nails" => Some("Lava Nails"),
        "rogue:ammo/multi-rockets" => Some("Multi Rockets"),
        "rogue:ammo/plasma" => Some("Plasma"),
        _ => None,
    }
}

/// Q3 ammo label: find the weapon item using the ammo, then the catalog
/// ammo entry tagged by that weapon.
pub fn q3_ammo_label(item: &str) -> Option<&'static str> {
    let weapon = crate::q3_arsenal::WEAPON_ITEMS
        .iter()
        .find(|(_, _, ammo)| *ammo == Some(item))
        .map(|(number, _, _)| *number)?;
    crate::ITEM_DEFINITIONS
        .iter()
        .find(|definition| definition.item_type == crate::ItemType::Ammo && definition.tag == weapon)
        .and_then(|definition| definition.pickup_name)
}

/// Q2 ammo label: base pickup name for `item[3..]`, then the mission
/// weapon/ammo display name for `item[8..]`.
pub fn q2_ammo_label(item: &str) -> Option<&'static str> {
    let classname = item.get(3..).unwrap_or("");
    if let Some(label) = crate::q2_base_items::ammo_name(classname) {
        return Some(label);
    }
    if let Some(label) = crate::weapon_binding_items::q2_base_weapon_display_name(item) {
        return Some(label);
    }
    let suffix = item.get(8..).unwrap_or("");
    if let Some(label) = crate::q2_missionpack_items::weapon_display_name(suffix) {
        return Some(label);
    }
    crate::q2_missionpack_items::XATRIX_AMMO
        .iter()
        .chain(crate::q2_missionpack_items::ROGUE_AMMO.iter())
        .find(|entry| entry.0.strip_prefix("ammo_") == Some(suffix))
        .map(|entry| entry.1)
}

/// Selected ammunition label for a family and item.
pub fn selected_ammo_label(family: LabelFamily, item: &str) -> Result<String, String> {
    let label = match family {
        LabelFamily::Q1 => q1_ammo_label(item),
        LabelFamily::Q2 => q2_ammo_label(item),
        LabelFamily::Q3 => q3_ammo_label(item),
    };
    label
        .map(str::to_string)
        .ok_or_else(|| format!("Selected ammunition lacks a source catalog label: {item}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q2_base_labels() {
        assert_eq!(q2_ammo_label("q2:ammo_shells"), Some("Shells"));
        assert_eq!(q2_ammo_label("q2:ammo_bullets"), Some("Bullets"));
        assert_eq!(q2_ammo_label("q2:ammo_cells"), Some("Cells"));
        assert_eq!(q2_ammo_label("q2:ammo_rockets"), Some("Rockets"));
        assert_eq!(q2_ammo_label("q2:ammo_slugs"), Some("Slugs"));
        assert_eq!(q2_ammo_label("q2:ammo_grenades"), Some("Grenades"));
        assert_eq!(
            selected_ammo_label(LabelFamily::Q2, "q2:ammo_shells").unwrap(),
            "Shells"
        );
    }

    #[test]
    fn q2_mission_labels() {
        assert_eq!(q2_ammo_label("q2:ammo_magslug"), Some("Mag Slug"));
        assert_eq!(q2_ammo_label("q2:ammo_trap"), Some("Trap"));
        assert_eq!(q2_ammo_label("q2:ammo_flechettes"), Some("Flechettes"));
        assert_eq!(q2_ammo_label("q2:ammo_prox"), Some("Prox"));
        assert_eq!(q2_ammo_label("q2:ammo_tesla"), Some("Tesla"));
        assert_eq!(q2_ammo_label("q2:ammo_disruptor"), Some("Rounds"));
        assert_eq!(
            selected_ammo_label(LabelFamily::Q2, "q2:ammo_flechettes").unwrap(),
            "Flechettes"
        );
    }

    #[test]
    fn q1_labels() {
        assert_eq!(q1_ammo_label("q1:ammo/shells"), Some("Shells"));
        assert_eq!(q1_ammo_label("rogue:ammo/plasma"), Some("Plasma"));
        assert_eq!(q1_ammo_label("q1:ammo/unknown"), None);
        assert_eq!(
            selected_ammo_label(LabelFamily::Q1, "q1:ammo/nails").unwrap(),
            "Nails"
        );
    }

    #[test]
    fn q3_labels() {
        assert_eq!(q3_ammo_label("q3:ammo/shotgun"), Some("Shells"));
        assert_eq!(q3_ammo_label("q3:ammo/machinegun"), Some("Bullets"));
        assert_eq!(q3_ammo_label("q3:ammo/grenadelauncher"), Some("Grenades"));
        assert_eq!(q3_ammo_label("q3:ammo/unknown"), None);
    }

    #[test]
    fn q2_weapon_and_fallback_labels() {
        assert_eq!(q2_ammo_label("q2:weapon_shotgun"), Some("Shotgun"));
        assert_eq!(q2_ammo_label("q2:ammo_ionripper"), Some("Ionripper"));
        assert_eq!(q2_ammo_label("q2:ammo_proxlauncher"), Some("Prox Launcher"));
        assert_eq!(q2_ammo_label("q2:ammo_unknown"), None);
        assert_eq!(q2_ammo_label("q2:ammo_"), None);
        assert_eq!(q2_ammo_label("q2"), None);
        assert_eq!(q2_ammo_label(""), None);
    }

    #[test]
    fn missing_labels_error() {
        assert!(selected_ammo_label(LabelFamily::Q1, "q1:ammo/unknown").is_err());
        assert!(selected_ammo_label(LabelFamily::Q2, "q2:ammo_unknown").is_err());
        assert!(selected_ammo_label(LabelFamily::Q3, "q3:ammo/unknown").is_err());
    }
}
