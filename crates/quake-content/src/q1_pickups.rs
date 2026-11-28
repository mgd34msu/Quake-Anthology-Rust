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

/// Weapon-take outcome (`"refused" | "taken" | "leave"` in `pickups.ts`):
/// the canonical foreign-pickup outcome in [`crate::q1_q3_pickups`]
/// (`PickupOutcome`) carries the same variants; aliased here so the Q1
/// name is kept.
pub type TakeOutcome = crate::q1_q3_pickups::PickupOutcome;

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

/// Weapon leave rule: coop or deathmatch 2/3/5. Delegates to the
/// canonical `crate::q1_pickups2::leave_rule`, which is identical.
pub fn weapon_leave(coop: bool, deathmatch: i32) -> bool {
    crate::q1_pickups2::leave_rule(coop, deathmatch)
}

/// Health pickup message amount: big 15, mega 100, else 25. The
/// amounts are the canonical `crate::q1_pickups2` health constants.
pub fn health_message_amount(spawnflags: i32) -> i64 {
    if spawnflags & 1 != 0 {
        crate::q1_pickups2::HEALTH_BIG as i64
    } else if spawnflags & 2 != 0 {
        crate::q1_pickups2::HEALTH_MEGA as i64
    } else {
        crate::q1_pickups2::HEALTH_NORMAL as i64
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
/// Item place height lift: canonical constant in
/// [`crate::q1_pickups2::PLACE_LIFT`], re-exported here.
pub use crate::q1_pickups2::PLACE_LIFT;

// ---- Supply overview (`foundation/pickups.ts`: observeQ1Supply / previewQ1Supply) ----

/// Supply availability (`PickupSupplyObservation.availability`): the
/// canonical contract type is `PickupSupplyAvailability` in
/// `quake-contracts` (identical variants); aliased here so the Q1
/// name is kept.
pub type PickupAvailability = quake_contracts::pickups::PickupSupplyAvailability;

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

/// Native weapon supply (`pickupDefinition` weapon leg + `weaponOffer`
/// in `pickups.ts`: base weapons except axe/shotgun).
fn native_weapon_supply_offer(classname: &str) -> Option<PickupSupplyOffer> {
    let weapon = match classname {
        "weapon_supershotgun" => "supershotgun",
        "weapon_nailgun" => "nailgun",
        "weapon_supernailgun" => "supernailgun",
        "weapon_grenadelauncher" => "grenadelauncher",
        "weapon_rocketlauncher" => "rocketlauncher",
        "weapon_lightning" => "lightning",
        _ => return None,
    };
    let ammo_item = crate::q1_entity_services::ammo_item(weapon).map(str::to_string);
    let ammo_amount = if ammo_item.is_some() {
        crate::q1_pickups2::weapon_offer_amount(weapon) as i64
    } else {
        0
    };
    Some(PickupSupplyOffer {
        kind: "weapon".to_string(),
        item: crate::q1_types::weapon_item(weapon),
        ammo_item,
        ammo_amount,
    })
}

/// Native ammo supply (`pickupDefinition` ammo leg in `pickups.ts`).
/// `None` covers non-ammo classnames and `item_weapon` without a
/// supply bit.
fn native_ammo_supply_offer(classname: &str, spawnflags: i32) -> Option<PickupSupplyOffer> {
    let big = if classname == "item_weapon" {
        (spawnflags & 8) != 0
    } else {
        (spawnflags & 1) != 0
    };
    let (kind, item) = match classname {
        "item_weapon" => {
            if (spawnflags & 2) != 0 {
                ("rockets", "q1:ammo/rockets")
            } else if (spawnflags & 4) != 0 {
                ("nails", "q1:ammo/nails")
            } else if (spawnflags & 1) != 0 {
                ("shells", "q1:ammo/shells")
            } else {
                return None;
            }
        }
        "item_shells" => ("shells", "q1:ammo/shells"),
        "item_spikes" => ("nails", "q1:ammo/nails"),
        "item_rockets" => ("rockets", "q1:ammo/rockets"),
        "item_cells" => ("cells", "q1:ammo/cells"),
        _ => return None,
    };
    let amount = crate::q1_pickups2::ammo_amount(kind, big, false)?;
    Some(PickupSupplyOffer {
        kind: "ammo".to_string(),
        item: item.to_string(),
        ammo_item: None,
        ammo_amount: amount as i64,
    })
}

/// Foreign supply (`supply` leg of the foreign pickup,
/// `q3-pickups.ts` `foreignQ3Pickup`): only ammo/weapon items
/// carry supply; health/armor/powerup/holdable/team do not, so
/// they report no observation.
fn foreign_supply_offer(
    spec: &crate::q1_q3_pickups::ForeignPickupSpec,
) -> Option<PickupSupplyOffer> {
    match &spec.kind {
        crate::q1_q3_pickups::ForeignPickupKind::Ammo { ammo_item } => Some(PickupSupplyOffer {
            kind: "ammo".to_string(),
            item: ammo_item.clone(),
            ammo_item: None,
            ammo_amount: spec.quantity as i64,
        }),
        crate::q1_q3_pickups::ForeignPickupKind::Weapon {
            weapon_item,
            ammo_item,
        } => {
            let ammo_amount = if ammo_item.is_some() {
                spec.quantity as i64
            } else {
                0
            };
            Some(PickupSupplyOffer {
                kind: "weapon".to_string(),
                item: weapon_item.clone(),
                ammo_item: ammo_item.clone(),
                ammo_amount,
            })
        }
        _ => None,
    }
}

/// `pickupDefinition(game, entity)?.supply` (`pickups.ts`):
/// foundation weapon/ammo first, then the registered foreign
/// hook (`foreign_pickup_definition`, mirroring
/// `q1_live::spawn_pickup` and `give_pickup`); `None` when
/// neither supplies.
fn supply_offer(
    game: &crate::q1_entity_services::Q1EntityServices,
    pickup: u64,
    entity: &crate::q1_entity::Q1Actor,
) -> Option<PickupSupplyOffer> {
    // Known foundation pickups (health/armor/keys/powerups carry no
    // supply) never reach the foreign hook.
    if crate::q1_live::pickup_definition(&entity.classname, entity.spawnflags as i32).is_some() {
        if let Some(offer) = native_weapon_supply_offer(&entity.classname) {
            return Some(offer);
        }
        return native_ammo_supply_offer(&entity.classname, entity.spawnflags as i32);
    }
    let spec = game.foreign_pickup_definition(pickup)?;
    foreign_supply_offer(&spec)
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
    let offer = supply_offer(game, pickup, entity)?;
    if entity.solid == "trigger" {
        let eligible = !game.host.is_player(other) || game.host.health_of(other) > 0.0;
        return Some(PickupSupplyObservation {
            actor: pickup,
            offer,
            availability: PickupAvailability::Ready { eligible },
        });
    }
    // Non-trigger: regenerating under `SUB_regen` else inactive.
    let regenerating = entity.think.as_deref() == Some("SUB_regen") && entity.next_think >= 0.0;
    Some(PickupSupplyObservation {
        actor: pickup,
        offer,
        availability: if regenerating {
            PickupAvailability::Respawning {
                at_seconds: entity.next_think,
            }
        } else {
            PickupAvailability::Inactive
        },
    })
}

/// `previewQ1Supply(game, pickup, recipient)`: preview over the recipient
/// inventory. `previewPickupGrants` stays a pure inventory check; this wrapper
/// delegates to the observation (which consults the foreign hook) and
/// previews the offered grant.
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
    Some(PickupSupplyPreview {
        item: offer.item.clone(),
        amount: 1,
        ammo_item: offer.ammo_item.clone(),
        ammo_amount: offer.ammo_amount,
    })
}
