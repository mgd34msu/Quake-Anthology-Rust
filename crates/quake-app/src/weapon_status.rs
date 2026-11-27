// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon HUD status.
//! Port of `src/app/bootstrap/simulation/arsenal/weapon-status.ts`:
//! display names and Q3 arsenal ammo warnings.

/// `displayName`: underscores/dashes to spaces, capitalized words.
pub fn display_name(name: &str) -> String {
    let spaced = name.replace(['_', '-'], " ");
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
        if weapon < arsenal::WP_MACHINEGUN
            || (product == "baseq3" && weapon > 10)
            || count(entry.item) <= 0
        {
            continue;
        }
        let slow = weapon == arsenal::WP_ROCKET_LAUNCHER
            || weapon == arsenal::WP_GRENADE_LAUNCHER
            || weapon == arsenal::WP_RAILGUN
            || weapon == arsenal::WP_SHOTGUN
            || (product == "missionpack" && weapon == arsenal::WP_PROX_LAUNCHER);
        let ammo_count = entry.ammo.map_or(-1, count);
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
        Some(ammo) if count(ammo) == -1.0 => {
            quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered
        }
        Some(ammo) => quake_persistence::unified_frame_values::WeaponHudAmmo::Finite {
            count: count(ammo),
            item: ammo.to_string(),
            has_ammo_to_start: count(ammo) > 0.0,
            low: false,
        },
    };
    let label = quake_content::item_list(product)
        .iter()
        .find(|entry| {
            entry.item_type == quake_content::ItemType::Weapon && entry.tag == definition.weapon
        })
        .and_then(|entry| entry.pickup_name)
        .map(str::to_string)
        .unwrap_or_else(|| {
            display_name(
                definition
                    .item
                    .strip_prefix("q3:weapon/")
                    .unwrap_or(definition.item),
            )
        });
    Some(quake_persistence::unified_frame_values::WeaponHudStatus {
        source,
        item: definition.item.to_string(),
        label,
        ammo,
    })
}
