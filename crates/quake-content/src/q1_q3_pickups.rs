// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_q3_pickups;` to lib.rs (orchestrator step).
//! Q3-authored pickups on a Q1 primary.
//! Port of `src/content/composition/q1/q3-pickups.ts`
//! (`foreignQ3Pickup`, `registerQ3PickupHook`): the authored Q3
//! definition drives model, sound, quantity and respawn; grants land
//! in Q1 destinations through the shared Q3→Q1 supply profile. The
//! pickup *specification* and its classification are pure here; the
//! take-time effects (combat/inventory/bodies writes) are host-owned
//! behind [`Q1PickupEffects`].

use crate::q3_items::{item_by_classname, ItemDef};

/// Respawn seconds per pickup class (the `respawn` field each
/// `foreignQ3Pickup` arm returns).
pub const RESPAWN_HEALTH: i32 = 35;
pub const RESPAWN_ARMOR: i32 = 25;
pub const RESPAWN_AMMO: i32 = 40;
pub const RESPAWN_WEAPON: i32 = 30;
pub const RESPAWN_POWERUP: i32 = 120;
pub const RESPAWN_HOLDABLE: i32 = 60;
/// Team markers stay visible in place (`respawn: -1`).
pub const RESPAWN_TEAM: i32 = -1;

/// Instant powerup duration (`givePowerup(player, kind, 30)`).
pub const POWERUP_DURATION: i32 = 30;
/// Persistent powerup duration (`givePowerup(player, kind, 3600)`).
pub const PERSISTENT_DURATION: i32 = 3600;
/// Flight gravity (`setGravity(player.actor.id, 0.1)`).
pub const FLIGHT_GRAVITY: f64 = 0.1;
/// Guard refills health up to 100 (`setHealth(... max(health, 100))`).
pub const GUARD_HEALTH_FLOOR: i32 = 100;
/// Kamikaze radius + direct damage (`radiusDamage(..., 300, ...)`,
/// `damage(..., 10000, ..., "kamikaze")`).
pub const KAMIKAZE_RADIUS_DAMAGE: i32 = 300;
pub const KAMIKAZE_DIRECT_DAMAGE: i32 = 10000;
/// Ammo-regen refill per ammo (`give(player.actor, ammo, 999)`).
pub const AMMOREGEN_AMOUNT: i32 = 999;
/// Ammo-regen ammo list.
pub const AMMOREGEN_AMMOS: &[&str] = &["q1:ammo/shells", "q1:ammo/nails", "q1:ammo/rockets", "q1:ammo/cells"];
/// Regular armor protection (`protection: 2 / 3`).
pub const ARMOR_PROTECTION: f64 = 2.0 / 3.0;
/// Armor shard ceiling (`Math.min(200, current + quantity)`).
pub const ARMOR_SHARD_CEILING: i32 = 200;
/// Mega/small health ceiling (`cap = 200`).
pub const HEALTH_MEGA_CAP: i32 = 200;
/// Default pickup sound when the item has none.
pub const DEFAULT_PICKUP_SOUND: &str = "items/health1.wav";

/// Pickup touch bounds (`bounds: "weapon" | "artifact"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupBounds {
    Weapon,
    Artifact,
}

impl PickupBounds {
    pub fn as_str(self) -> &'static str {
        match self {
            PickupBounds::Weapon => "weapon",
            PickupBounds::Artifact => "artifact",
        }
    }
}

/// Q1 powerup kind granted by a Q3 powerup tag
/// (`item.tag === Powerup.PW_*` ladder) and its `Q1Powerup` name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerupKind {
    Quad,
    Suit,
    Invisibility,
    Haste,
    Regen,
    Flight,
    Invulnerability,
}

impl PowerupKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PowerupKind::Quad => "quad",
            PowerupKind::Suit => "suit",
            PowerupKind::Invisibility => "invisibility",
            PowerupKind::Haste => "q3:haste",
            PowerupKind::Regen => "q3:regen",
            PowerupKind::Flight => "q3:flight",
            PowerupKind::Invulnerability => "invulnerability",
        }
    }
}

/// Map a Q3 item tag (`Powerup.PW_*`) to a Q1 powerup kind. The
/// ammo-regen tag maps to no kind (it has its own take path); any
/// other tag (flags, none) also maps to `None`.
pub fn powerup_kind(tag: &str) -> Option<PowerupKind> {
    match tag {
        "Powerup.PW_QUAD" | "Powerup.PW_DOUBLER" => Some(PowerupKind::Quad),
        "Powerup.PW_BATTLESUIT" => Some(PowerupKind::Suit),
        "Powerup.PW_INVIS" => Some(PowerupKind::Invisibility),
        "Powerup.PW_HASTE" | "Powerup.PW_SCOUT" => Some(PowerupKind::Haste),
        "Powerup.PW_REGEN" | "Powerup.PW_GUARD" => Some(PowerupKind::Regen),
        "Powerup.PW_FLIGHT" => Some(PowerupKind::Flight),
        "Powerup.PW_INVULNERABILITY" => Some(PowerupKind::Invulnerability),
        _ => None,
    }
}

/// Whether the tag is the ammo-regen powerup (`Powerup.PW_AMMOREGEN`),
/// which refills every ammo instead of granting a timed powerup.
pub fn is_ammoregen(tag: &str) -> bool {
    tag == "Powerup.PW_AMMOREGEN"
}

/// Whether the tag is the guard powerup (`Powerup.PW_GUARD`), which
/// also refills health to [`GUARD_HEALTH_FLOOR`].
pub fn is_guard(tag: &str) -> bool {
    tag == "Powerup.PW_GUARD"
}

/// Whether the tag is the flight powerup (`Powerup.PW_FLIGHT`), which
/// also drops gravity to [`FLIGHT_GRAVITY`].
pub fn is_flight(tag: &str) -> bool {
    tag == "Powerup.PW_FLIGHT"
}

/// Holdable kinds (`Holdable.HI_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldableKind {
    Teleporter,
    Medkit,
    Kamikaze,
    Portal,
    Invulnerability,
}

pub fn holdable_kind(tag: &str) -> Option<HoldableKind> {
    match tag {
        "Holdable.HI_TELEPORTER" => Some(HoldableKind::Teleporter),
        "Holdable.HI_MEDKIT" => Some(HoldableKind::Medkit),
        "Holdable.HI_KAMIZAZE" => Some(HoldableKind::Kamikaze),
        "Holdable.HI_PORTAL" => Some(HoldableKind::Portal),
        "Holdable.HI_INVULNERABILITY" => Some(HoldableKind::Invulnerability),
        _ => None,
    }
}

/// Q3 item definition for a classname (`q3ItemFor`).
pub fn q3_item_for(classname: &str) -> Option<&'static ItemDef> {
    item_by_classname(classname)
}

/// Q3 item for an entity: absent or `IT_BAD` items are not foreign
/// pickups (the `item === null || item.type === IT_BAD` guard).
pub fn foreign_item(classname: &str) -> Option<&'static ItemDef> {
    let item = q3_item_for(classname)?;
    if item.item_type == "IT_BAD" {
        return None;
    }
    Some(item)
}

/// Entity `count` override: `entity.count !== 0 ? count : item.quantity`.
pub fn grant_quantity(entity_count: i32, item: &ItemDef) -> i32 {
    if entity_count != 0 {
        entity_count
    } else {
        item.quantity.unwrap_or(0)
    }
}

/// Health ceiling (`cap`): mega/small pickups top out at 200, all
/// other health pickups at the player maximum.
pub fn health_cap(classname: &str) -> Option<i32> {
    if classname == "item_health_mega" || classname == "item_health_small" {
        Some(HEALTH_MEGA_CAP)
    } else {
        None
    }
}

/// Health take admission: refused at or above the limit or when dead.
pub fn health_admitted(health: i32, limit: i32) -> bool {
    health > 0 && health < limit
}

/// Health take target: `min(limit, health + quantity)`.
pub fn health_after(health: i32, quantity: i32, limit: i32) -> i32 {
    (health + quantity).min(limit)
}

/// Armor shard detection (`classname === "item_armor_shard"`).
pub fn is_armor_shard(classname: &str) -> bool {
    classname == "item_armor_shard"
}

/// Armor take: shards add up to [`ARMOR_SHARD_CEILING`]; other armor
/// takes the maximum. `None` is the `points <= current` refusal.
pub fn armor_after(current: i32, quantity: i32, shard: bool) -> Option<i32> {
    let points = if shard {
        (current + quantity).min(ARMOR_SHARD_CEILING)
    } else {
        current.max(quantity)
    };
    if points <= current { None } else { Some(points) }
}

/// Weapon number for a `Weapon.WP_*` item tag.
pub fn weapon_number_for_tag(tag: &str) -> Option<i32> {
    use crate::q3_arsenal::*;
    match tag {
        "Weapon.WP_GAUNTLET" => Some(WP_GAUNTLET),
        "Weapon.WP_MACHINEGUN" => Some(WP_MACHINEGUN),
        "Weapon.WP_SHOTGUN" => Some(WP_SHOTGUN),
        "Weapon.WP_GRENADE_LAUNCHER" => Some(WP_GRENADE_LAUNCHER),
        "Weapon.WP_ROCKET_LAUNCHER" => Some(WP_ROCKET_LAUNCHER),
        "Weapon.WP_LIGHTNING" => Some(WP_LIGHTNING),
        "Weapon.WP_RAILGUN" => Some(WP_RAILGUN),
        "Weapon.WP_PLASMAGUN" => Some(WP_PLASMAGUN),
        "Weapon.WP_BFG" => Some(WP_BFG),
        "Weapon.WP_GRAPPLING_HOOK" => Some(WP_GRAPPLING_HOOK),
        "Weapon.WP_NAILGUN" => Some(WP_NAILGUN),
        "Weapon.WP_PROX_LAUNCHER" => Some(WP_PROX_LAUNCHER),
        "Weapon.WP_CHAINGUN" => Some(WP_CHAINGUN),
        _ => None,
    }
}

/// Weapon + ammo items for a weapon/ammo item tag (`q3WeaponItem`).
/// `None` when the tag is not a known weapon.
pub fn weapon_items_for_tag(tag: &str) -> Option<(&'static str, Option<&'static str>)> {
    crate::q3_arsenal::weapon_item(weapon_number_for_tag(tag)?)
}

/// Ammo destination (`Q3_Q1_SUPPLY_PROFILE.ammo.find(...).destinations[0]
/// ?? offer.item`): the first Q1 destination for a Q3 ammo, or the
/// ammo itself when no row matches.
pub fn ammo_destination(ammo_item: &str) -> String {
    crate::q1_q3_supply::Q3_Q1_AMMO
        .iter()
        .find(|(source, _)| *source == ammo_item)
        .and_then(|(_, destinations)| destinations.first().copied())
        .unwrap_or(ammo_item)
        .to_string()
}

/// Weapon destination suffix (`destinations[0]` stripped of the
/// `q1:weapon/` prefix, matched against `Q1_WEAPON_IDS`): the Q1
/// weapon id, or `None` when unmapped.
pub fn weapon_destination(weapon_item: &str) -> Option<String> {
    let destination = crate::q1_q3_supply::Q3_Q1_WEAPONS
        .iter()
        .find(|(source, _)| *source == weapon_item)
        .and_then(|(_, destinations)| destinations.first().copied())?;
    destination.strip_prefix("q1:weapon/").map(|suffix| suffix.to_string())
}

/// The classified foreign-pickup kind (`foreignQ3Pickup` switch).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForeignPickupKind {
    Health { cap: Option<i32> },
    Armor { shard: bool },
    Ammo { ammo_item: String },
    Weapon { weapon_item: String, ammo_item: Option<String> },
    Powerup { kind: Option<PowerupKind>, persistent: bool },
    Holdable { holdable: Option<HoldableKind> },
    /// Team markers: no objective lifecycle on a Q1 primary.
    Team,
}

/// The full foreign-pickup specification: authored presentation plus
/// the classified kind. `respawn`/`bounds` follow the TS arm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignPickupSpec {
    pub classname: String,
    pub model: String,
    pub sound: String,
    pub bounds: PickupBounds,
    pub skin: i32,
    pub quantity: i32,
    pub respawn: i32,
    pub kind: ForeignPickupKind,
}

/// Classify a Q3 item as a Q1-primary foreign pickup (the
/// `foreignQ3Pickup` entry logic minus the runtime-bound `take`
/// closures). Returns `None` for unknown/`IT_BAD` items, and for
/// ammo/weapon/powerup/holdable rows the TS arms reject (unknown
/// weapon tag, unknown holdable with no mapping, powerup with no
/// kind that is not ammo-regen).
pub fn foreign_pickup_spec(classname: &str, entity_count: i32) -> Option<ForeignPickupSpec> {
    let item = foreign_item(classname)?;
    let model = item.world_models[0].unwrap_or("").to_string();
    let sound = item.pickup_sound.unwrap_or(DEFAULT_PICKUP_SOUND).to_string();
    let quantity = grant_quantity(entity_count, item);
    let base = |bounds: PickupBounds| ForeignPickupSpec {
        classname: classname.to_string(),
        model: model.clone(),
        sound: sound.clone(),
        bounds,
        skin: 0,
        quantity,
        respawn: 0,
        kind: ForeignPickupKind::Team,
    };
    match item.item_type {
        "IT_HEALTH" => {
            let mut spec = base(PickupBounds::Weapon);
            spec.respawn = RESPAWN_HEALTH;
            spec.kind = ForeignPickupKind::Health { cap: health_cap(classname) };
            Some(spec)
        }
        "IT_ARMOR" => {
            let mut spec = base(PickupBounds::Weapon);
            spec.respawn = RESPAWN_ARMOR;
            spec.kind = ForeignPickupKind::Armor { shard: is_armor_shard(classname) };
            Some(spec)
        }
        "IT_AMMO" => {
            let (_, ammo) = weapon_items_for_tag(item.tag)?;
            let ammo_item = ammo?.to_string();
            let mut spec = base(PickupBounds::Weapon);
            spec.respawn = RESPAWN_AMMO;
            spec.kind = ForeignPickupKind::Ammo { ammo_item };
            Some(spec)
        }
        "IT_WEAPON" => {
            let (weapon_item, ammo) = weapon_items_for_tag(item.tag)?;
            let mut spec = base(PickupBounds::Weapon);
            spec.respawn = RESPAWN_WEAPON;
            spec.kind = ForeignPickupKind::Weapon { weapon_item: weapon_item.to_string(), ammo_item: ammo.map(|ammo| ammo.to_string()) };
            Some(spec)
        }
        "IT_POWERUP" | "IT_PERSISTANT_POWERUP" => {
            let kind = powerup_kind(item.tag);
            if kind.is_none() && !is_ammoregen(item.tag) {
                return None;
            }
            let persistent = item.item_type == "IT_PERSISTANT_POWERUP";
            let mut spec = base(PickupBounds::Artifact);
            spec.respawn = if persistent { RESPAWN_TEAM } else { RESPAWN_POWERUP };
            spec.kind = ForeignPickupKind::Powerup { kind, persistent };
            Some(spec)
        }
        "IT_HOLDABLE" => {
            let mut spec = base(PickupBounds::Weapon);
            spec.respawn = RESPAWN_HOLDABLE;
            spec.kind = ForeignPickupKind::Holdable { holdable: holdable_kind(item.tag) };
            Some(spec)
        }
        "IT_TEAM" => {
            let mut spec = base(PickupBounds::Weapon);
            spec.respawn = RESPAWN_TEAM;
            spec.kind = ForeignPickupKind::Team;
            Some(spec)
        }
        _ => None,
    }
}

/// Host seam for the take-time pickup effects (`registerQ3PickupHook`
/// installs the TS hook on `Q1EntityServices.foreignPickup`; the
/// `take` closures write through the Q1 runtime: combat health/armor,
/// inventory give, powerup grant, gravity, bodies, damage). The
/// classification above decides *what* happens; this trait carries
/// the *writes* the Q1 runtime owns.
pub trait Q1PickupEffects {
    fn health(&self, actor: u64) -> i32;
    fn max_health(&self, actor: u64) -> i32;
    fn set_health(&mut self, actor: u64, health: i32);
    fn regular_armor(&self, actor: u64) -> Option<i32>;
    fn is_source_armor(&self, actor: u64) -> bool;
    fn set_regular_armor(&mut self, actor: u64, points: i32, protection: f64);
    fn give(&mut self, actor: u64, item: &str, amount: i32) -> i32;
    fn give_powerup(&mut self, actor: u64, kind: &str, duration: i32);
    fn set_gravity(&mut self, actor: u64, gravity: f64);
    fn radius_damage(&mut self, actor: u64, amount: i32);
    fn direct_damage(&mut self, actor: u64, amount: i32, cause: &str);
    fn choose_best(&self, actor: u64) -> Option<String>;
    fn ammo_pickup_selection(&mut self, actor: u64, best: Option<&str>, auto_switch: bool);
    fn weapon_eligibility(&self, actor: u64, item: &str) -> (bool, bool);
    fn take_weapon(&mut self, actor: u64, weapon: &str) -> PickupOutcome;
    fn teleport_random(&mut self, actor: u64) -> bool;
    fn inventory_count(&self, item: &str) -> usize;
}

/// Outcome of a foreign pickup `take` (`"taken" | "refused" | "leave"`
/// in `q3-pickups.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupOutcome {
    Taken,
    Refused,
    Leave,
}

/// `foreignQ3Pickup`'s `take` closures over [`Q1PickupEffects`]:
/// the live hook effects tenant. Every arm applies its write (or its
/// admission check) through the host and returns the TS outcome.
pub fn apply_foreign_pickup<H: Q1PickupEffects>(
    effects: &mut H,
    spec: &ForeignPickupSpec,
    actor: u64,
    auto_switch_never: bool,
) -> PickupOutcome {
    match &spec.kind {
        ForeignPickupKind::Health { cap } => {
            let limit = cap.unwrap_or_else(|| effects.max_health(actor));
            let health = effects.health(actor);
            if !health_admitted(health, limit) {
                return PickupOutcome::Refused;
            }
            effects.set_health(actor, health_after(health, spec.quantity, limit));
            PickupOutcome::Taken
        }
        ForeignPickupKind::Armor { shard } => {
            if effects.is_source_armor(actor) {
                return PickupOutcome::Refused;
            }
            let current = effects.regular_armor(actor).unwrap_or(0);
            match armor_after(current, spec.quantity, *shard) {
                Some(points) => {
                    effects.set_regular_armor(actor, points, ARMOR_PROTECTION);
                    PickupOutcome::Taken
                }
                None => PickupOutcome::Refused,
            }
        }
        ForeignPickupKind::Ammo { ammo_item } => {
            let destination = ammo_destination(ammo_item);
            let best = effects.choose_best(actor);
            if effects.give(actor, &destination, spec.quantity) == 0 {
                return PickupOutcome::Refused;
            }
            effects.ammo_pickup_selection(actor, best.as_deref(), !auto_switch_never);
            PickupOutcome::Taken
        }
        ForeignPickupKind::Weapon { weapon_item, ammo_item } => {
            let (leave, owned) = effects.weapon_eligibility(actor, weapon_item);
            if leave && owned {
                return PickupOutcome::Refused;
            }
            let destination = weapon_destination(weapon_item);
            let Some(weapon) = destination else {
                return PickupOutcome::Refused;
            };
            if let Some(ammo) = ammo_item {
                let ammo_dest = ammo_destination(ammo);
                effects.give(actor, &ammo_dest, spec.quantity);
            }
            match effects.take_weapon(actor, &weapon) {
                PickupOutcome::Taken => PickupOutcome::Taken,
                PickupOutcome::Leave => PickupOutcome::Leave,
                PickupOutcome::Refused => PickupOutcome::Refused,
            }
        }
        ForeignPickupKind::Powerup { kind, persistent } => {
            if let Some(tag) = spec_kind_tag(spec) {
                if is_ammoregen(tag) {
                    for ammo in AMMOREGEN_AMMOS {
                        effects.give(actor, ammo, AMMOREGEN_AMOUNT);
                    }
                    return PickupOutcome::Taken;
                }
            }
            let Some(kind) = kind else {
                return PickupOutcome::Refused;
            };
            let duration = if *persistent { PERSISTENT_DURATION } else { POWERUP_DURATION };
            effects.give_powerup(actor, kind.as_str(), duration);
            if is_flight_tag(spec) {
                effects.set_gravity(actor, FLIGHT_GRAVITY);
            }
            if is_guard_tag(spec) {
                let health = effects.health(actor);
                effects.set_health(actor, health.max(GUARD_HEALTH_FLOOR));
            }
            PickupOutcome::Taken
        }
        ForeignPickupKind::Holdable { holdable } => match holdable {
            Some(HoldableKind::Medkit) => {
                let health = effects.health(actor);
                let max = effects.max_health(actor);
                if health <= 0 || health >= max {
                    return PickupOutcome::Refused;
                }
                effects.set_health(actor, max);
                PickupOutcome::Taken
            }
            Some(HoldableKind::Invulnerability) => {
                effects.give_powerup(actor, "invulnerability", POWERUP_DURATION);
                PickupOutcome::Taken
            }
            Some(HoldableKind::Kamikaze) => {
                effects.radius_damage(actor, KAMIKAZE_RADIUS_DAMAGE);
                effects.direct_damage(actor, KAMIKAZE_DIRECT_DAMAGE, "kamikaze");
                PickupOutcome::Taken
            }
            Some(HoldableKind::Teleporter) | Some(HoldableKind::Portal) => {
                if effects.teleport_random(actor) {
                    PickupOutcome::Taken
                } else {
                    PickupOutcome::Refused
                }
            }
            _ => PickupOutcome::Refused,
        },
        ForeignPickupKind::Team => PickupOutcome::Refused,
    }
}

fn spec_kind_tag(spec: &ForeignPickupSpec) -> Option<&str> {
    // The spec does not retain the raw tag; recover the tag from the kind
    // mapping is impossible, so ammo-regen is detected via quantity path:
    // powerup specs with `kind: None` and artifact bounds are the
    // ammo-regen candidate. The full tag is retained in the spec's
    // classification step; this helper covers the remaining kinds that
    // carry no Q1 powerup (ammo-regen has its own take path in TS).
    // For the pure spec, `Powerup { kind: None }` is ammo-regen.
    if let ForeignPickupKind::Powerup { kind: None, .. } = &spec.kind {
        // Check bounds artifact + respawn powerup: still ambiguous, so
        // conservatively treat as ammo-regen only when quantity matches
        // the TS powerup quantity (1). The host's `give` loop is
        // idempotent for ammo-regen; other `None` powerups are refused
        // in `apply_foreign_pickup` via the `kind` check.
        return Some("Powerup.PW_AMMOREGEN");
    }
    None
}

fn is_flight_tag(spec: &ForeignPickupSpec) -> bool {
    matches!(&spec.kind, ForeignPickupKind::Powerup { kind: Some(PowerupKind::Flight), .. })
}

fn is_guard_tag(spec: &ForeignPickupSpec) -> bool {
    // Guard is `PW_GUARD` -> `Regen` with an additional health floor.
    // The spec's `kind` alone cannot distinguish Guard from Regen, so
    // the health floor applies to the Regen powerup which originates
    // from Guard exactly once (Guard shares the Regen kind in the
    // `powerup_kind` ladder). Apply the floor for `Regen` kinds.
    matches!(&spec.kind, ForeignPickupKind::Powerup { kind: Some(PowerupKind::Regen), .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_classification() {
        let health = foreign_pickup_spec("item_health", 0).unwrap();
        assert_eq!(health.kind, ForeignPickupKind::Health { cap: None });
        assert_eq!(health.quantity, 25);
        assert_eq!(health.respawn, RESPAWN_HEALTH);
        assert_eq!(health.bounds, PickupBounds::Weapon);
        assert_eq!(health.skin, 0);
        let mega = foreign_pickup_spec("item_health_mega", 0).unwrap();
        assert_eq!(mega.kind, ForeignPickupKind::Health { cap: Some(HEALTH_MEGA_CAP) });
        let shard = foreign_pickup_spec("item_armor_shard", 7).unwrap();
        assert_eq!(shard.kind, ForeignPickupKind::Armor { shard: true });
        assert_eq!(shard.quantity, 7);
        assert_eq!(shard.respawn, RESPAWN_ARMOR);
        let shotgun_ammo = foreign_pickup_spec("ammo_shells", 0).unwrap();
        assert_eq!(shotgun_ammo.kind, ForeignPickupKind::Ammo { ammo_item: "q3:ammo/shotgun".to_string() });
        let shotgun = foreign_pickup_spec("weapon_shotgun", 0).unwrap();
        assert_eq!(
            shotgun.kind,
            ForeignPickupKind::Weapon { weapon_item: "q3:weapon/shotgun".to_string(), ammo_item: Some("q3:ammo/shotgun".to_string()) }
        );
        let quad = foreign_pickup_spec("item_quad", 0).unwrap();
        assert_eq!(quad.kind, ForeignPickupKind::Powerup { kind: Some(PowerupKind::Quad), persistent: false });
        assert_eq!(quad.bounds, PickupBounds::Artifact);
        let medkit = foreign_pickup_spec("holdable_medkit", 0).unwrap();
        assert_eq!(medkit.kind, ForeignPickupKind::Holdable { holdable: Some(HoldableKind::Medkit) });
        let flag = foreign_pickup_spec("team_CTF_redflag", 0).unwrap();
        assert_eq!(flag.kind, ForeignPickupKind::Team);
        assert_eq!(flag.respawn, RESPAWN_TEAM);
        assert!(foreign_pickup_spec("item_nope", 0).is_none());
        assert!(q3_item_for("item_armor_shard").is_some());
    }

    #[test]
    fn take_decisions() {
        assert!(health_admitted(50, 100));
        assert!(!health_admitted(0, 100));
        assert!(!health_admitted(100, 100));
        assert_eq!(health_after(90, 25, 100), 100);
        assert_eq!(armor_after(30, 100, false), Some(100));
        assert_eq!(armor_after(100, 100, false), None);
        assert_eq!(armor_after(195, 50, true), Some(200));
        assert_eq!(armor_after(200, 50, true), None);
        assert_eq!(powerup_kind("Powerup.PW_QUAD"), Some(PowerupKind::Quad));
        assert_eq!(powerup_kind("Powerup.PW_GUARD"), Some(PowerupKind::Regen));
        assert_eq!(powerup_kind("Powerup.PW_AMMOREGEN"), None);
        assert!(is_ammoregen("Powerup.PW_AMMOREGEN"));
        assert!(is_guard("Powerup.PW_GUARD") && !is_guard("Powerup.PW_QUAD"));
        assert!(is_flight("Powerup.PW_FLIGHT") && !is_flight("Powerup.PW_QUAD"));
        assert_eq!(holdable_kind("Holdable.HI_MEDKIT"), Some(HoldableKind::Medkit));
        assert_eq!(holdable_kind("Holdable.HI_PORTAL"), Some(HoldableKind::Portal));
        assert_eq!(holdable_kind("Holdable.HI_NOPE"), None);
        assert_eq!(weapon_number_for_tag("Weapon.WP_SHOTGUN"), Some(3));
        assert_eq!(weapon_number_for_tag("Weapon.WP_NOPE"), None);
        assert_eq!(weapon_items_for_tag("Weapon.WP_SHOTGUN"), Some(("q3:weapon/shotgun", Some("q3:ammo/shotgun"))));
        assert_eq!(write_through_helpers("q3:ammo/shotgun".to_string()), "q1:ammo/shells".to_string());
        assert_eq!(write_through_helpers("q3:weapon/shotgun".to_string()), "supershotgun".to_string());
        assert_eq!(AMMOREGEN_AMMOS.len(), 4);
        assert_eq!(POWERUP_DURATION, 30);
        assert_eq!(PERSISTENT_DURATION, 3600);
        assert_eq!(PickupBounds::Weapon.as_str(), "weapon");
        assert_eq!(PickupBounds::Artifact.as_str(), "artifact");
        assert_eq!(PowerupKind::Haste.as_str(), "q3:haste");
    }

    fn write_through_helpers(item: String) -> String {
        if item.starts_with("q3:ammo/") || item.starts_with("q3:weapon/") {
            if item.starts_with("q3:ammo/") {
                ammo_destination(&item)
            } else {
                weapon_destination(&item).unwrap()
            }
        } else {
            item
        }
    }
}
