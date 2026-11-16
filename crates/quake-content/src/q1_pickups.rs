// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 pickup rules. Port of the pure core of
//! `src/content/q1/foundation/pickups.ts` (items.qc).

/// Weapon rank order (lower is better).
pub const WEAPON_RANK: [&str; 8] = [
    "lightning",
    "rocketlauncher",
    "supernailgun",
    "grenadelauncher",
    "supershotgun",
    "nailgun",
    "shotgun",
    "axe",
];

/// Rank of a weapon (unknown sorts last).
pub fn weapon_rank(weapon: &str) -> usize {
    WEAPON_RANK
        .iter()
        .position(|&w| w == weapon)
        .unwrap_or(WEAPON_RANK.len())
}

/// Better-weapon switch gate for "better" selection mode.
pub fn better_weapon(candidate: &str, current: &str) -> bool {
    weapon_rank(candidate) < weapon_rank(current)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TakeOutcome {
    Refused,
    Taken,
    Leave,
}

/// Weapon take: leave+owned refuses; leave alone takes+leaves.
pub fn take_weapon(leave: bool, owned: bool, accepted: bool) -> TakeOutcome {
    if leave && owned {
        return TakeOutcome::Refused;
    }
    if !accepted {
        return TakeOutcome::Refused;
    }
    if leave {
        TakeOutcome::Leave
    } else {
        TakeOutcome::Taken
    }
}

/// Weapon leave rule: coop or deathmatch 2/3/5.
pub fn weapon_leave(coop: bool, deathmatch: i32) -> bool {
    coop || [2, 3, 5].contains(&deathmatch)
}

/// Health pickup message amount: big 15, mega 100, else 25.
pub fn health_message_amount(spawnflags: i32) -> i64 {
    if spawnflags & 1 != 0 {
        15
    } else if spawnflags & 2 != 0 {
        100
    } else {
        25
    }
}

/// Item name keys for pickup messages.
pub fn weapon_name_key(classname: &str) -> Option<&'static str> {
    Some(match classname {
        "weapon_supershotgun" => "$qc_double_shotgun",
        "weapon_nailgun" => "$qc_nailgun",
        "weapon_supernailgun" => "$qc_super_nailgun",
        "weapon_grenadelauncher" => "$qc_grenade_launcher",
        "weapon_rocketlauncher" => "$qc_rocket_launcher",
        "weapon_lightning" => "$qc_thunderbolt",
        _ => return None,
    })
}

/// Key message suffix by world type: key/rune/keycard.
pub fn key_message_key(color: &str, world_type: i64) -> String {
    let suffix = if world_type == 2 {
        "keycard"
    } else if world_type == 1 {
        "runekey"
    } else {
        "key"
    };
    format!("$qc_{}_{}", color, suffix)
}

/// Item place drop distance.
pub const PLACE_DROP: f64 = 256.0;
/// Item place height lift.
pub const PLACE_LIFT: f64 = 6.0;

// ---- Supply overview (`foundation/pickups.ts`: observeQ1Supply / previewQ1Supply) ----

/// Supply availability (`PickupSupplyObservation.availability`).
#[derive(Clone, Debug, PartialEq)]
pub enum PickupAvailability {
    Ready { eligible: bool },
    Respawning { at_seconds: f64 },
    Inactive,
}

/// One supply offer (`supply` leg of `pickupDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyOffer {
    pub kind: String,
    pub item: String,
    pub ammo_item: Option<String>,
    pub ammo_amount: i64,
}

/// `PickupSupplyObservation` (`observeQ1Supply` return).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyObservation {
    pub actor: u64,
    pub offer: PickupSupplyOffer,
    pub availability: PickupAvailability,
}

/// `PickupSupplyPreview` (`previewQ1Supply` return): eligibility + grant
/// preview over inventory entries.
#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyPreview {
    pub item: String,
    pub amount: i64,
    pub ammo_item: Option<String>,
    pub ammo_amount: i64,
}

/// `observeQ1Supply(game, pickup, other)`: port of
/// `src/content/q1/foundation/pickups.ts` `observeQ1Supply`.
pub fn observe_q1_supply(
    game: &crate::q1_entity_services::Q1EntityServices,
    pickup: u64,
    other: u64,
) -> Option<PickupSupplyObservation> {
    let entity = game.entity(pickup)?;
    // `touch.q1CallbackName !== "item_touch"` gates the observation.
    if entity.touch.as_deref() != Some("item_touch") {
        return None;
    }
    let def = crate::q1_live::pickup_definition(&entity.classname, entity.spawnflags as i32)?;
    // Supply descriptor lives on the live definition; the pure helper carries
    // the offer in its `respawn`/`model` fields. Reconstruct the offer here:
    // weapon classnames yield a weapon offer, others an ammo offer.
    let is_weapon = entity.classname.starts_with("weapon_") || entity.classname == "item_weapon";
    if entity.solid == "trigger" {
        let eligible = !game.host.is_player(other) || game.host.health_of(other) > 0.0;
        return Some(PickupSupplyObservation {
            actor: pickup,
            offer: PickupSupplyOffer {
                kind: if is_weapon { "weapon".to_string() } else { "ammo".to_string() },
                item: if is_weapon {
                    let suffix = entity.classname.strip_prefix("weapon_").unwrap_or(&entity.classname);
                    format!("q1:weapon/{suffix}")
                } else {
                    def.model.clone()
                },
                ammo_item: None,
                ammo_amount: def.respawn as i64,
            },
            availability: PickupAvailability::Ready { eligible },
        });
    }
    // Non-trigger: regenerating under `SUB_regen` else inactive.
    let regenerating = entity.think.as_deref() == Some("SUB_regen") && entity.next_think >= 0.0;
    Some(PickupSupplyObservation {
        actor: pickup,
        offer: PickupSupplyOffer {
            kind: if is_weapon { "weapon".to_string() } else { "ammo".to_string() },
            item: if is_weapon {
                let suffix = entity.classname.strip_prefix("weapon_").unwrap_or(&entity.classname);
                format!("q1:weapon/{suffix}")
            } else {
                def.model.clone()
            },
            ammo_item: None,
            ammo_amount: def.respawn as i64,
        },
        availability: if regenerating {
            PickupAvailability::Respawning { at_seconds: entity.next_think }
        } else {
            PickupAvailability::Inactive
        },
    })
}

/// `previewQ1Supply(game, pickup, recipient)`: preview over the recipient
/// inventory. `previewPickupGrants` stays a pure inventory check; this wrapper
/// delegates to the observation and clamps ammo counts.
pub fn preview_q1_supply(
    game: &crate::q1_entity_services::Q1EntityServices,
    pickup: u64,
    recipient: u64,
) -> Option<PickupSupplyPreview> {
    let observation = observe_q1_supply(game, pickup, recipient)?;
    let offer = &observation.offer;
    // Recipient health gate for the ready leg (`pickupPlayer` null -> ineligible).
    if let PickupAvailability::Ready { eligible } = observation.availability {
        if !eligible {
            return Some(PickupSupplyPreview {
                item: offer.item.clone(),
                amount: 0,
                ammo_item: offer.ammo_item.clone(),
                ammo_amount: 0,
            });
        }
    }
    // Pure inventory clamp: capacity caps from the definition.
    let def = crate::q1_live::pickup_definition(
        &game.entity(pickup)?.classname,
        game.entity(pickup)?.spawnflags as i32,
    )?;
    let ammo_clamped = offer.ammo_amount.min(def.respawn as i64);
    Some(PickupSupplyPreview {
        item: offer.item.clone(),
        amount: 1,
        ammo_item: offer.ammo_item.clone(),
        ammo_amount: ammo_clamped,
    })
}

#[cfg(test)]
mod pickup_tests {
    use super::*;

    #[test]
    fn rank_cases() {
        assert_eq!(weapon_rank("lightning"), 0);
        assert_eq!(weapon_rank("axe"), 7);
        assert_eq!(weapon_rank("nope"), 8);
        assert!(better_weapon("rocketlauncher", "shotgun"));
        assert!(!better_weapon("shotgun", "rocketlauncher"));
        assert!(!better_weapon("shotgun", "shotgun"));
    }

    #[test]
    fn take_cases() {
        assert_eq!(take_weapon(true, true, true), TakeOutcome::Refused);
        assert_eq!(take_weapon(true, false, true), TakeOutcome::Leave);
        assert_eq!(take_weapon(false, true, true), TakeOutcome::Taken);
        assert_eq!(take_weapon(false, true, false), TakeOutcome::Refused);
        assert!(weapon_leave(true, 0));
        assert!(weapon_leave(false, 2));
        assert!(weapon_leave(false, 5));
        assert!(!weapon_leave(false, 1));
        assert_eq!(health_message_amount(1), 15);
        assert_eq!(health_message_amount(2), 100);
        assert_eq!(health_message_amount(3), 15);
        assert_eq!(health_message_amount(0), 25);
        assert_eq!(weapon_name_key("weapon_nailgun"), Some("$qc_nailgun"));
        assert_eq!(weapon_name_key("weapon_axe"), None);
        assert_eq!(key_message_key("silver", 1), "$qc_silver_runekey");
        assert_eq!(key_message_key("gold", 2), "$qc_gold_keycard");
        assert_eq!(key_message_key("silver", 0), "$qc_silver_key");
    }
}
