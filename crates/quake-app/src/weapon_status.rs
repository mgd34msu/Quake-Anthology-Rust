// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon HUD status.
//! Port of `src/app/bootstrap/simulation/arsenal/weapon-status.ts`:
//! display names and Q3 arsenal ammo warnings.

/// `displayName`: underscores/dashes to spaces, capitalized words.
pub fn display_name(name: &str) -> String {
    let spaced = name.replace('_', " ").replace('-', " ");
    let mut out = String::with_capacity(spaced.len());
    let mut capitalize = true;
    for ch in spaced.chars() {
        if capitalize && ch.is_ascii_alphanumeric() {
            out.extend(ch.to_uppercase());
            capitalize = false;
        } else {
            out.push(ch);
            capitalize = ch == ' ';
        }
    }
    out
}

/// Arsenal ammo warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmmoWarning {
    None,
    Low,
    Empty,
}

impl AmmoWarning {
    pub fn name(self) -> &'static str {
        match self {
            AmmoWarning::None => "none",
            AmmoWarning::Low => "low",
            AmmoWarning::Empty => "empty",
        }
    }
}

/// `q3ArsenalWarning`: five-second aggregate estimate.
pub fn q3_arsenal_warning(estimates: &[i32]) -> AmmoWarning {
    let mut total: i32 = 0;
    for estimate in estimates {
        total = total.wrapping_add(*estimate);
        if total >= 5000 {
            return AmmoWarning::None;
        }
    }
    if total == 0 {
        AmmoWarning::Empty
    } else {
        AmmoWarning::Low
    }
}

/// `q3ArsenalWarning`: five-second aggregate estimate from live counts.
pub fn q3_arsenal_warning_full(product: &str, count: &dyn Fn(&str) -> i32) -> AmmoWarning {
    use quake_content::q3_arsenal as arsenal;
    let mut total: i32 = 0;
    for entry in quake_content::q3_weapon_items::Q3_WEAPON_ITEMS.iter() {
        let weapon = entry.weapon;
        if weapon < arsenal::WP_MACHINEGUN || (product == "baseq3" && weapon > 10) || count(entry.item) <= 0 {
            continue;
        }
        let slow = weapon == arsenal::WP_ROCKET_LAUNCHER
            || weapon == arsenal::WP_GRENADE_LAUNCHER
            || weapon == arsenal::WP_RAILGUN
            || weapon == arsenal::WP_SHOTGUN
            || (product == "missionpack" && weapon == arsenal::WP_PROX_LAUNCHER);
        let ammo_count = entry.ammo.map_or(-1, |ammo| count(ammo));
        total = total.wrapping_add(ammo_count.wrapping_mul(if slow { 1000 } else { 200 }));
        if total >= 5000 {
            return AmmoWarning::None;
        }
    }
    if total == 0 {
        AmmoWarning::Empty
    } else {
        AmmoWarning::Low
    }
}

/// Q2 ammo `low` threshold.
pub fn q2_ammo_low(count: i32, warning: i32) -> bool {
    count <= warning
}

/// Q3 ammo `hasAmmoToStart`.
pub fn q3_has_ammo(count: i32) -> bool {
    count > 0
}

/// Q3 ammo unmetered gate.
pub fn q3_unmetered(ammo_present: bool, count: i32) -> bool {
    !ammo_present || count == -1
}

/// `q2WeaponStatus`: HUD content status for a Q2 weapon definition.
pub fn q2_weapon_status(
    definition: Option<&quake_content::q2_weapon_definitions::Q2WeaponDefinition>,
    count: &dyn Fn(&str) -> f64,
    source: quake_persistence::recipe::ProviderReference,
) -> Option<quake_persistence::unified_frame_values::WeaponHudStatus> {
    let definition = definition?;
    let ammo = match definition.ammo {
        None => quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered,
        Some(ammo) => quake_persistence::unified_frame_values::WeaponHudAmmo::Finite {
            count: count(ammo),
            item: ammo.to_string(),
            has_ammo_to_start: count(ammo) >= definition.quantity as f64,
            low: count(ammo) <= definition.warning as f64,
        },
    };
    Some(quake_persistence::unified_frame_values::WeaponHudStatus {
        source,
        item: definition.item.to_string(),
        label: quake_content::weapon_binding_items::q2_base_weapon_display_name(definition.item)
            .map(str::to_string)
            .unwrap_or_else(|| display_name(definition.name)),
        ammo,
    })
}

/// `q3WeaponStatus`: HUD content status for a Q3 weapon item.
pub fn q3_weapon_status(
    item: Option<&str>,
    product: &str,
    count: &dyn Fn(&str) -> f64,
    source: quake_persistence::recipe::ProviderReference,
) -> Option<quake_persistence::unified_frame_values::WeaponHudStatus> {
    let item = item?;
    let definition = quake_content::q3_weapon_items::Q3_WEAPON_ITEMS
        .iter()
        .find(|entry| entry.item == item && (product == "missionpack" || entry.weapon <= 10))?;
    let ammo = match definition.ammo {
        None => quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered,
        Some(ammo) if count(ammo) == -1.0 => quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered,
        Some(ammo) => quake_persistence::unified_frame_values::WeaponHudAmmo::Finite {
            count: count(ammo),
            item: ammo.to_string(),
            has_ammo_to_start: count(ammo) > 0.0,
            low: false,
        },
    };
    let label = quake_content::item_list(product)
        .iter()
        .find(|entry| entry.item_type == quake_content::ItemType::Weapon && entry.tag == definition.weapon)
        .and_then(|entry| entry.pickup_name)
        .map(str::to_string)
        .unwrap_or_else(|| display_name(definition.item.strip_prefix("q3:weapon/").unwrap_or(definition.item)));
    Some(quake_persistence::unified_frame_values::WeaponHudStatus {
        source,
        item: definition.item.to_string(),
        label,
        ammo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_status() {
        assert_eq!(display_name("rocket_launcher"), "Rocket Launcher");
        assert_eq!(display_name("q3:weapon/shotgun"), "Q3:weapon/shotgun");
        assert_eq!(q3_arsenal_warning(&[1000, 200]), AmmoWarning::Low);
        assert_eq!(q3_arsenal_warning(&[5000]), AmmoWarning::None);
        assert_eq!(q3_arsenal_warning(&[]), AmmoWarning::Empty);
        assert!(q2_ammo_low(2, 2));
        assert!(!q2_ammo_low(3, 2));
        assert!(q3_has_ammo(1));
        assert!(!q3_has_ammo(0));
        assert!(q3_unmetered(false, 5));
        assert!(q3_unmetered(true, -1));
        assert_eq!(AmmoWarning::Empty.name(), "empty");
    }

    #[test]
    fn arsenal_warning_full() {
        let empty = |_: &str| 0;
        assert_eq!(q3_arsenal_warning_full("baseq3", &empty), AmmoWarning::Empty);
        let machinegun = |item: &str| match item {
            "q3:weapon/machinegun" => 1,
            "q3:ammo/machinegun" => 1,
            _ => 0,
        };
        assert_eq!(q3_arsenal_warning_full("baseq3", &machinegun), AmmoWarning::Low);
        let rocket = |item: &str| match item {
            "q3:weapon/rocketlauncher" => 1,
            "q3:ammo/rocketlauncher" => 5,
            _ => 0,
        };
        assert_eq!(q3_arsenal_warning_full("baseq3", &rocket), AmmoWarning::None);
        let nailgun = |item: &str| match item {
            "q3:weapon/nailgun" => 1,
            "q3:ammo/nailgun" => 100,
            _ => 0,
        };
        assert_eq!(q3_arsenal_warning_full("baseq3", &nailgun), AmmoWarning::Empty);
        assert_eq!(q3_arsenal_warning_full("missionpack", &nailgun), AmmoWarning::None);
        let prox = |item: &str| match item {
            "q3:weapon/proxlauncher" => 1,
            "q3:ammo/proxlauncher" => 5,
            _ => 0,
        };
        assert_eq!(q3_arsenal_warning_full("baseq3", &prox), AmmoWarning::Empty);
        assert_eq!(q3_arsenal_warning_full("missionpack", &prox), AmmoWarning::None);
        let shotgun = |item: &str| match item {
            "q3:weapon/shotgun" => 1,
            "q3:ammo/shotgun" => 1,
            _ => 0,
        };
        assert_eq!(q3_arsenal_warning_full("baseq3", &shotgun), AmmoWarning::Low);
        let grapple = |item: &str| match item {
            "q3:weapon/grapple" => 1,
            _ => 0,
        };
        assert_eq!(q3_arsenal_warning_full("baseq3", &grapple), AmmoWarning::Low);
    }

    #[test]
    fn q2_and_q3_status() {
        use quake_content::q2_weapon_definitions::q2_weapon_definition;
        use quake_persistence::recipe::ProviderReference;
        use quake_persistence::unified_frame_values::WeaponHudAmmo;
        let source = ProviderReference {
            provider: "p".to_string(),
            content: "c".to_string(),
        };
        let shotgun = q2_weapon_definition("shotgun").unwrap();
        let status = q2_weapon_status(Some(shotgun), &|_| 80.0, source.clone()).unwrap();
        assert_eq!(status.label, "Shotgun");
        assert!(matches!(status.ammo, WeaponHudAmmo::Finite { count: 80.0, .. }));
        assert!(q2_weapon_status(Some(q2_weapon_definition("blaster").unwrap()), &|_| 0.0, source.clone()).is_some());
        assert!(q2_weapon_status(None, &|_| 0.0, source.clone()).is_none());

        let q3 = q3_weapon_status(Some("q3:weapon/rocketlauncher"), "baseq3", &|_| 42.0, source.clone()).unwrap();
        assert_eq!(q3.label, "Rocket Launcher");
        assert!(matches!(q3.ammo, WeaponHudAmmo::Finite { count: 42.0, .. }));
        let q3 = q3_weapon_status(Some("q3:weapon/nailgun"), "baseq3", &|_| 42.0, source.clone());
        assert!(q3.is_none());
        let q3 = q3_weapon_status(Some("q3:weapon/nailgun"), "missionpack", &|_| -1.0, source).unwrap();
        assert!(matches!(q3.ammo, WeaponHudAmmo::Unmetered));
    }
}
