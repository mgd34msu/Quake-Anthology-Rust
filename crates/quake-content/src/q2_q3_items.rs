// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 foreign item rules for Q2.
//! Pure numeric core of `src/content/composition/q2-q3-items.ts`:
//! Q3-authored items as Q2 definitions (respawn, capacity, armor
//! protection). Pickup closures stay host-side.

/// Health respawn (seconds).
pub const HEALTH_RESPAWN: i32 = 35;
/// Shard/armor respawn.
pub const ARMOR_RESPAWN: i32 = 25;
/// Ammo respawn.
pub const AMMO_RESPAWN: i32 = 40;
/// Weapon respawn.
pub const WEAPON_RESPAWN: i32 = 30;
/// Powerup respawn (persistent powerups never respawn).
pub const POWERUP_RESPAWN: i32 = 120;
/// Holdable respawn.
pub const HOLDABLE_RESPAWN: i32 = 60;
/// Ammo capacity.
pub const AMMO_CAPACITY: i32 = 200;
/// Weapon/powerup/holdable/team capacity.
pub const CUSTOM_CAPACITY: i32 = 32767;
/// Armor maximum points.
pub const ARMOR_MAXIMUM: i32 = 200;
/// Armor energy protection.
pub const ARMOR_ENERGY: f64 = 0.3;
/// Persistent powerup duration (seconds).
pub const PERSISTENT_DURATION: i64 = 3600;
/// Powerup duration (seconds).
pub const POWERUP_DURATION: i64 = 30;
/// Guard powerup health floor.
pub const GUARD_HEALTH: i64 = 100;
/// Ammo-regen grant per ammo type.
pub const AMMOREGEN_AMOUNT: i32 = 999;

/// Whether a health class ignores the health maximum.
pub fn health_ignore_maximum(classname: &str) -> bool {
    classname == "item_health_mega" || classname == "item_health_small"
}

/// Whether a health class is timed.
pub fn health_timed(classname: &str) -> bool {
    classname == "item_health_mega"
}

/// Armor normal protection: 0.8 at 100+ points, else 0.6.
pub fn armor_normal(quantity: i32) -> f64 {
    if quantity >= 100 {
        0.8
    } else {
        0.6
    }
}

/// Powerup duration: persistent 3600, else 30.
pub fn powerup_duration(persistent: bool) -> i64 {
    if persistent {
        PERSISTENT_DURATION
    } else {
        POWERUP_DURATION
    }
}

/// Medkit refill gate: dead or full health refuses.
pub fn medkit_refill(health: i64, maximum: i64) -> bool {
    health >= 1 && health < maximum
}

/// Q3-authored item as a Q2 definition. Pure data mirror of the
/// `Q2ItemDefinition` union in `content/q2/foundation/items.ts`; the
/// `pickup`/`use` closures stay host-side.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ForeignItemDefinition {
    pub classname: String,
    pub model: String,
    pub icon: String,
    pub name: String,
    pub sound: String,
    pub rotate: bool,
    pub respawn: i32,
    pub kind: Q2ForeignItemKind,
}

/// Kind payload of a foreign item definition.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ForeignItemKind {
    Health { amount: i32, ignore_maximum: bool, timed: bool },
    Armor { points: i32, maximum: i32, normal: f64, energy: f64 },
    Shard,
    Custom { capacity: i32, quantity: i32, coop_stay: bool, droppable: bool },
}

/// Weapon number for a `Weapon.WP_*` tag.
fn weapon_tag_number(tag: &str) -> Option<i32> {
    Some(match tag {
        "Weapon.WP_GAUNTLET" => crate::q3_arsenal::WP_GAUNTLET,
        "Weapon.WP_MACHINEGUN" => crate::q3_arsenal::WP_MACHINEGUN,
        "Weapon.WP_SHOTGUN" => crate::q3_arsenal::WP_SHOTGUN,
        "Weapon.WP_GRENADE_LAUNCHER" => crate::q3_arsenal::WP_GRENADE_LAUNCHER,
        "Weapon.WP_ROCKET_LAUNCHER" => crate::q3_arsenal::WP_ROCKET_LAUNCHER,
        "Weapon.WP_LIGHTNING" => crate::q3_arsenal::WP_LIGHTNING,
        "Weapon.WP_RAILGUN" => crate::q3_arsenal::WP_RAILGUN,
        "Weapon.WP_PLASMAGUN" => crate::q3_arsenal::WP_PLASMAGUN,
        "Weapon.WP_BFG" => crate::q3_arsenal::WP_BFG,
        "Weapon.WP_GRAPPLING_HOOK" => crate::q3_arsenal::WP_GRAPPLING_HOOK,
        "Weapon.WP_NAILGUN" => crate::q3_arsenal::WP_NAILGUN,
        "Weapon.WP_PROX_LAUNCHER" => crate::q3_arsenal::WP_PROX_LAUNCHER,
        "Weapon.WP_CHAINGUN" => crate::q3_arsenal::WP_CHAINGUN,
        _ => return None,
    })
}

/// `q3ForeignItemDefinitions` in `content/composition/q2-q3-items.ts`.
/// Walks the missionpack Q3 item list; ammo/weapon entries without a
/// known Q3 weapon are skipped.
pub fn q3_foreign_item_definitions() -> Vec<Q2ForeignItemDefinition> {
    let mut definitions = Vec::new();
    for foreign in crate::q3_items::ITEMS.iter() {
        let Some(classname) = foreign.classname else {
            continue;
        };
        if foreign.item_type == "IT_BAD" {
            continue;
        }
        let sound = foreign.pickup_sound.unwrap_or("sound/misc/am_pkup.wav");
        let sound = sound.strip_prefix("sound/").unwrap_or(sound).to_string();
        let visual = |respawn: i32, kind: Q2ForeignItemKind| Q2ForeignItemDefinition {
            classname: classname.to_string(),
            model: foreign.world_models[0].unwrap_or("").to_string(),
            icon: "i_fixme".to_string(),
            name: foreign.pickup_name.unwrap_or(classname).to_string(),
            sound: sound.clone(),
            rotate: true,
            respawn,
            kind,
        };
        let quantity = foreign.quantity.unwrap_or(0);
        match foreign.item_type {
            "IT_HEALTH" => definitions.push(visual(
                HEALTH_RESPAWN,
                Q2ForeignItemKind::Health {
                    amount: quantity,
                    ignore_maximum: health_ignore_maximum(classname),
                    timed: health_timed(classname),
                },
            )),
            "IT_ARMOR" => {
                if classname == "item_armor_shard" {
                    definitions.push(visual(ARMOR_RESPAWN, Q2ForeignItemKind::Shard));
                } else {
                    definitions.push(visual(
                        ARMOR_RESPAWN,
                        Q2ForeignItemKind::Armor {
                            points: quantity,
                            maximum: ARMOR_MAXIMUM,
                            normal: armor_normal(quantity),
                            energy: ARMOR_ENERGY,
                        },
                    ));
                }
            }
            "IT_AMMO" => {
                let Some(number) = weapon_tag_number(foreign.tag) else { continue };
                let Some((_, ammo)) = crate::q3_arsenal::weapon_item(number) else { continue };
                if ammo.is_none() {
                    continue;
                }
                definitions.push(visual(
                    AMMO_RESPAWN,
                    Q2ForeignItemKind::Custom {
                        capacity: AMMO_CAPACITY,
                        quantity,
                        coop_stay: false,
                        droppable: false,
                    },
                ));
            }
            "IT_WEAPON" => {
                let Some(number) = weapon_tag_number(foreign.tag) else { continue };
                if crate::q3_arsenal::weapon_item(number).is_none() {
                    continue;
                }
                definitions.push(visual(
                    WEAPON_RESPAWN,
                    Q2ForeignItemKind::Custom {
                        capacity: CUSTOM_CAPACITY,
                        quantity,
                        coop_stay: true,
                        droppable: false,
                    },
                ));
            }
            "IT_POWERUP" | "IT_PERSISTANT_POWERUP" => definitions.push(visual(
                if foreign.item_type == "IT_PERSISTANT_POWERUP" { 0 } else { POWERUP_RESPAWN },
                Q2ForeignItemKind::Custom {
                    capacity: CUSTOM_CAPACITY,
                    quantity: 1,
                    coop_stay: false,
                    droppable: false,
                },
            )),
            "IT_HOLDABLE" => definitions.push(visual(
                HOLDABLE_RESPAWN,
                Q2ForeignItemKind::Custom {
                    capacity: CUSTOM_CAPACITY,
                    quantity: 1,
                    coop_stay: false,
                    droppable: false,
                },
            )),
            "IT_TEAM" => definitions.push(visual(
                0,
                Q2ForeignItemKind::Custom {
                    capacity: CUSTOM_CAPACITY,
                    quantity: 1,
                    coop_stay: false,
                    droppable: false,
                },
            )),
            _ => {}
        }
    }
    definitions
}

#[cfg(test)]
mod q2_q3_items_tests {
    use super::*;

    #[test]
    fn respawns() {
        assert_eq!((HEALTH_RESPAWN, ARMOR_RESPAWN, AMMO_RESPAWN, WEAPON_RESPAWN), (35, 25, 40, 30));
        assert_eq!((POWERUP_RESPAWN, HOLDABLE_RESPAWN), (120, 60));
        assert_eq!((AMMO_CAPACITY, CUSTOM_CAPACITY, ARMOR_MAXIMUM), (200, 32767, 200));
        assert_eq!((PERSISTENT_DURATION, POWERUP_DURATION, GUARD_HEALTH, AMMOREGEN_AMOUNT), (3600, 30, 100, 999));
    }

    #[test]
    fn rules() {
        assert!(health_ignore_maximum("item_health_mega"));
        assert!(health_ignore_maximum("item_health_small"));
        assert!(!health_ignore_maximum("item_health"));
        assert!(health_timed("item_health_mega"));
        assert!(!health_timed("item_health"));
        assert_eq!(armor_normal(100), 0.8);
        assert_eq!(armor_normal(50), 0.6);
        assert_eq!(ARMOR_ENERGY, 0.3);
        assert_eq!(powerup_duration(true), 3600);
        assert_eq!(powerup_duration(false), 30);
        assert!(medkit_refill(50, 100));
        assert!(!medkit_refill(0, 100));
        assert!(!medkit_refill(100, 100));
    }

    #[test]
    fn foreign_definitions_cover_missionpack() {
        let definitions = q3_foreign_item_definitions();
        // 51 missionpack items minus the reserved empty item.
        assert_eq!(definitions.len(), 50);
        for definition in &definitions {
            assert!(definition.icon == "i_fixme");
            assert!(definition.rotate);
            assert!(!definition.sound.starts_with("sound/"));
        }
        let mega = definitions
            .iter()
            .find(|definition| definition.classname == "item_health_mega")
            .unwrap();
        assert_eq!(mega.respawn, HEALTH_RESPAWN);
        match &mega.kind {
            Q2ForeignItemKind::Health { amount: _, ignore_maximum: true, timed: true } => {}
            other => panic!("unexpected mega kind {other:?}"),
        }
        let shard = definitions
            .iter()
            .find(|definition| definition.classname == "item_armor_shard")
            .unwrap();
        assert_eq!(shard.kind, Q2ForeignItemKind::Shard);
        let armor = definitions
            .iter()
            .find(|definition| definition.classname == "item_armor_body")
            .unwrap();
        match &armor.kind {
            Q2ForeignItemKind::Armor { maximum: 200, normal, energy: 0.3, .. } => {
                assert!(normal == &0.8 || normal == &0.6);
            }
            other => panic!("unexpected armor kind {other:?}"),
        }
        // Weapon + ammo entries resolve through the Q3 arsenal.
        assert!(definitions.iter().any(|definition| definition.classname == "weapon_machinegun"));
        assert!(definitions.iter().any(|definition| definition.classname == "ammo_bullets"));
        // Powerups + team flag respawn as the source sets them.
        assert!(definitions.iter().any(|definition| definition.respawn == 0));
        assert!(definitions.iter().any(|definition| definition.respawn == POWERUP_RESPAWN));
        assert!(definitions.iter().any(|definition| definition.respawn == HOLDABLE_RESPAWN));
    }
}
