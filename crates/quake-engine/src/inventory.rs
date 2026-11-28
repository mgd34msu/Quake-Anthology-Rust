// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified unbounded inventory, multi-pool ammo, stackable armor layers, and
//! timed / persistent / holdable buffs.
//!
//! Zero game-family switches: a single actor can simultaneously carry weapons,
//! ammo pools, stacked armor layers (e.g. Power Screen + Red Armor + decaying
//! shards), timed powerups (Quad, Pentagram, Double, Haste, Empathy Shields,
//! Wetsuit, Breather, Anti-Grav Belt), persistent runes/techs (Scout, Guard,
//! Doubler, AmmoRegen, Tech1..4, Threewave, LMCTF), and holdables (Medkit,
//! PersonalTeleporter, Kamikaze, Portal, InvulnerabilitySphere, Q2 storable
//! powerups).

use std::collections::{BTreeMap, BTreeSet};

use quake_core::math::dot3;

use crate::contracts::{AmmoPoolId, ArmorLayer, DamageFlags, Vec3};

/// Well-known ammo pool identifiers (extensible to arbitrary custom IDs >= 1000).
pub mod ammo_pools {
    use crate::contracts::AmmoPoolId;

    pub const SHELLS: AmmoPoolId = AmmoPoolId(1);
    pub const NAILS: AmmoPoolId = AmmoPoolId(2);
    pub const ROCKETS: AmmoPoolId = AmmoPoolId(3);
    pub const CELLS: AmmoPoolId = AmmoPoolId(4);
    pub const LAVA_NAILS: AmmoPoolId = AmmoPoolId(5);
    pub const MULTI_ROCKETS: AmmoPoolId = AmmoPoolId(6);
    pub const PLASMA: AmmoPoolId = AmmoPoolId(7);
    pub const BULLETS: AmmoPoolId = AmmoPoolId(8);
    pub const GRENADES: AmmoPoolId = AmmoPoolId(9);
    pub const SLUGS: AmmoPoolId = AmmoPoolId(10);
    pub const MAG_SLUGS: AmmoPoolId = AmmoPoolId(11);
    pub const TRAP: AmmoPoolId = AmmoPoolId(12);
    pub const FLECHETTES: AmmoPoolId = AmmoPoolId(13);
    pub const TESLA: AmmoPoolId = AmmoPoolId(14);
    pub const PROX: AmmoPoolId = AmmoPoolId(15);
    pub const DISRUPTOR: AmmoPoolId = AmmoPoolId(16);
    pub const LIGHTNING: AmmoPoolId = AmmoPoolId(17);
    pub const BFG: AmmoPoolId = AmmoPoolId(18);
    pub const BELT: AmmoPoolId = AmmoPoolId(19);
    pub const HOOK: AmmoPoolId = AmmoPoolId(20);
    pub const Q3_NAILS: AmmoPoolId = AmmoPoolId(21);
    pub const Q3_PROX: AmmoPoolId = AmmoPoolId(22);
    pub const CUSTOM_BASE: u16 = 1000;

    #[inline]
    pub const fn custom(offset: u16) -> AmmoPoolId {
        AmmoPoolId(CUSTOM_BASE + offset)
    }
}

/// Additional damage-flag bits layered cleanly on top of [`DamageFlags`] for
/// specialized armor/power-armor interactions.
pub mod extra_damage_flags {
    use crate::contracts::DamageFlags;

    /// Bypasses Power Screen / Power Shield (Rogue Disruptor `DAMAGE_NO_POWER_ARMOR`).
    pub const NO_POWER_ARMOR: DamageFlags = DamageFlags(0x0001_0000);
    /// Bypasses regular armor & drains 2x Power Armor cells (Rogue ETF `DAMAGE_NO_REG_ARMOR`).
    pub const NO_REG_ARMOR: DamageFlags = DamageFlags(0x0002_0000);
    /// Destroys regular armor at 2x rate (Rogue Chainfist `DAMAGE_DESTROY_ARMOR`).
    pub const DESTROY_ARMOR: DamageFlags = DamageFlags(0x0004_0000);
    /// Halves regular armor absorption ratio (Rogue Super Lava Nailgun).
    pub const HALF_ARMOR_RATIO: DamageFlags = DamageFlags(0x0008_0000);
}

/// Stable identifier for any weapon in an unbounded multi-arsenal inventory.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WeaponId(pub String);

impl WeaponId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for WeaponId {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

/// Per-pool ammo count, cap, and infinite-ammo override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmmoPoolState {
    pub count: u32,
    pub max_cap: u32,
    pub infinite: bool,
}

impl AmmoPoolState {
    pub const fn new(count: u32, max_cap: u32) -> Self {
        Self {
            count,
            max_cap,
            infinite: false,
        }
    }
}

/// Declarative ammo capacity + grant modifier (Bandolier, AmmoPack, Backpack).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmmoCapModifier {
    pub name: &'static str,
    /// `(pool, target_min_cap)` pairs applied via `max(cur_cap, target_min_cap)`.
    pub cap_floors: Vec<(AmmoPoolId, u32)>,
    /// `(pool, grant_amount)` pairs added up to the updated cap.
    pub grants: Vec<(AmmoPoolId, u32)>,
}

impl AmmoCapModifier {
    /// Classic Q2 + Xatrix + Rogue `Pickup_Bandolier` (`g_items.c:221-252`).
    pub fn bandolier_classic() -> Self {
        Self {
            name: "Bandolier",
            cap_floors: vec![
                (ammo_pools::BULLETS, 250),
                (ammo_pools::SHELLS, 150),
                (ammo_pools::ROCKETS, 50),
                (ammo_pools::GRENADES, 50),
                (ammo_pools::CELLS, 250),
                (ammo_pools::SLUGS, 75),
                (ammo_pools::MAG_SLUGS, 75),
                (ammo_pools::FLECHETTES, 250),
                (ammo_pools::DISRUPTOR, 150),
            ],
            grants: vec![(ammo_pools::BULLETS, 50), (ammo_pools::SHELLS, 10)],
        }
    }

    /// Rerelease Q2 `Pickup_Bandolier` (`rerelease/g_items.cpp:364-376`).
    pub fn bandolier_rerelease() -> Self {
        let mut m = Self::bandolier_classic();
        for (pool, cap) in &mut m.cap_floors {
            if *pool == ammo_pools::DISRUPTOR {
                *cap = 21;
            }
        }
        m
    }

    /// Classic Q2 + Xatrix + Rogue `Pickup_Pack` (`g_items.c:260-335`, `original/rogue/g_items.c:365`).
    pub fn ammo_pack_classic() -> Self {
        Self {
            name: "Ammo Pack",
            cap_floors: vec![
                (ammo_pools::BULLETS, 300),
                (ammo_pools::SHELLS, 200),
                (ammo_pools::ROCKETS, 100),
                (ammo_pools::GRENADES, 100),
                (ammo_pools::CELLS, 300),
                (ammo_pools::SLUGS, 100),
                (ammo_pools::MAG_SLUGS, 100),
                (ammo_pools::FLECHETTES, 200),
                (ammo_pools::DISRUPTOR, 200),
            ],
            grants: vec![
                (ammo_pools::BULLETS, 50),
                (ammo_pools::SHELLS, 10),
                (ammo_pools::CELLS, 50),
                (ammo_pools::GRENADES, 5),
                (ammo_pools::ROCKETS, 5),
                (ammo_pools::SLUGS, 10),
                (ammo_pools::MAG_SLUGS, 10),
                (ammo_pools::FLECHETTES, 50),
                (ammo_pools::DISRUPTOR, 15),
            ],
        }
    }

    /// Rerelease Q2 `Pickup_Pack` (`rerelease/g_items.cpp:383-410`).
    pub fn ammo_pack_rerelease() -> Self {
        let mut m = Self::ammo_pack_classic();
        for (pool, cap) in &mut m.cap_floors {
            if *pool == ammo_pools::FLECHETTES {
                *cap = 300;
            } else if *pool == ammo_pools::DISRUPTOR {
                *cap = 30;
            }
        }
        for (pool, grant) in &mut m.grants {
            if *pool == ammo_pools::DISRUPTOR {
                *grant = 3;
            }
        }
        m
    }

    /// Generic Backpack drop granting arbitrary pools without altering caps.
    pub fn backpack(grants: Vec<(AmmoPoolId, u32)>) -> Self {
        Self {
            name: "Backpack",
            cap_floors: Vec::new(),
            grants,
        }
    }
}

/// Per-pool periodic ammo regeneration rule (e.g. Q3 TA `PW_AMMOREGEN`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmmoRegenEntry {
    pub pool: AmmoPoolId,
    pub interval_secs: f32,
    pub amount: u32,
    pub cap: u32,
}

/// Returns the exact Q3 Team Arena `PW_AMMOREGEN` table (`g_active.c:469-504`).
pub fn ta_ammo_regen_table() -> Vec<AmmoRegenEntry> {
    vec![
        AmmoRegenEntry {
            pool: ammo_pools::BULLETS,
            interval_secs: 1.00,
            amount: 4,
            cap: 50,
        },
        AmmoRegenEntry {
            pool: ammo_pools::BELT,
            interval_secs: 1.00,
            amount: 5,
            cap: 100,
        },
        AmmoRegenEntry {
            pool: ammo_pools::Q3_NAILS,
            interval_secs: 1.25,
            amount: 1,
            cap: 10,
        },
        AmmoRegenEntry {
            pool: ammo_pools::SHELLS,
            interval_secs: 1.50,
            amount: 1,
            cap: 10,
        },
        AmmoRegenEntry {
            pool: ammo_pools::LIGHTNING,
            interval_secs: 1.50,
            amount: 5,
            cap: 50,
        },
        AmmoRegenEntry {
            pool: ammo_pools::CELLS,
            interval_secs: 1.50,
            amount: 5,
            cap: 50,
        },
        AmmoRegenEntry {
            pool: ammo_pools::ROCKETS,
            interval_secs: 1.75,
            amount: 1,
            cap: 10,
        },
        AmmoRegenEntry {
            pool: ammo_pools::SLUGS,
            interval_secs: 1.75,
            amount: 1,
            cap: 10,
        },
        AmmoRegenEntry {
            pool: ammo_pools::GRENADES,
            interval_secs: 2.00,
            amount: 1,
            cap: 10,
        },
        AmmoRegenEntry {
            pool: ammo_pools::Q3_PROX,
            interval_secs: 2.00,
            amount: 1,
            cap: 5,
        },
        AmmoRegenEntry {
            pool: ammo_pools::BFG,
            interval_secs: 4.00,
            amount: 1,
            cap: 10,
        },
    ]
}

/// Unbounded multi-pool ammo bank supporting simultaneous cross-era pools & custom IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AmmoBank {
    pools: BTreeMap<AmmoPoolId, AmmoPoolState>,
}

impl AmmoBank {
    pub fn new() -> Self {
        Self::default()
    }

    /// Initializes standard base caps across all built-in pools (`classic_rogue` selects
    /// `50` Tesla / `100` Disruptor vs Rerelease `5` Tesla / `12` Disruptor; default `ROCKETS` `50`).
    pub fn with_default_caps(classic_rogue: bool) -> Self {
        let mut bank = Self::new();
        let defaults = [
            (ammo_pools::SHELLS, 100),
            (ammo_pools::NAILS, 200),
            (ammo_pools::ROCKETS, 50),
            (ammo_pools::CELLS, 200),
            (ammo_pools::LAVA_NAILS, 200),
            (ammo_pools::MULTI_ROCKETS, 100),
            (ammo_pools::PLASMA, 100),
            (ammo_pools::BULLETS, 200),
            (ammo_pools::GRENADES, 50),
            (ammo_pools::SLUGS, 50),
            (ammo_pools::MAG_SLUGS, 50),
            (ammo_pools::TRAP, 5),
            (ammo_pools::FLECHETTES, 200),
            (ammo_pools::TESLA, if classic_rogue { 50 } else { 5 }),
            (ammo_pools::PROX, 50),
            (ammo_pools::DISRUPTOR, if classic_rogue { 100 } else { 12 }),
            (ammo_pools::LIGHTNING, 200),
            (ammo_pools::BFG, 200),
            (ammo_pools::BELT, 200),
            (ammo_pools::Q3_NAILS, 200),
            (ammo_pools::Q3_PROX, 200),
        ];
        for (pool, cap) in defaults {
            bank.set_cap(pool, cap);
        }
        bank.set_infinite(ammo_pools::HOOK, true);
        bank
    }

    pub fn set_cap(&mut self, pool: AmmoPoolId, max_cap: u32) {
        let entry = self
            .pools
            .entry(pool)
            .or_insert_with(|| AmmoPoolState::new(0, max_cap));
        entry.max_cap = max_cap;
        if entry.count > entry.max_cap {
            entry.count = entry.max_cap;
        }
    }

    pub fn raise_cap(&mut self, pool: AmmoPoolId, min_cap: u32) {
        let entry = self
            .pools
            .entry(pool)
            .or_insert_with(|| AmmoPoolState::new(0, min_cap));
        if min_cap > entry.max_cap {
            entry.max_cap = min_cap;
        }
    }

    pub fn set_infinite(&mut self, pool: AmmoPoolId, infinite: bool) {
        let entry = self
            .pools
            .entry(pool)
            .or_insert_with(|| AmmoPoolState::new(0, u32::MAX));
        entry.infinite = infinite;
    }

    pub fn set_count(&mut self, pool: AmmoPoolId, count: u32) {
        let entry = self
            .pools
            .entry(pool)
            .or_insert_with(|| AmmoPoolState::new(count, count.max(100)));
        entry.count = count.min(entry.max_cap);
    }

    /// Adds `amount` up to `max_cap` (or `custom_cap` when provided), returning actual amount added.
    pub fn add(&mut self, pool: AmmoPoolId, amount: u32) -> u32 {
        let entry = self
            .pools
            .entry(pool)
            .or_insert_with(|| AmmoPoolState::new(0, amount.max(200)));
        let before = entry.count;
        entry.count = entry.count.saturating_add(amount).min(entry.max_cap);
        entry.count - before
    }

    /// Adds up to a soft ceiling (e.g. `PW_AMMOREGEN` cap `50` even if hard cap is `200`).
    pub fn add_up_to(&mut self, pool: AmmoPoolId, amount: u32, soft_cap: u32) -> u32 {
        let entry = self
            .pools
            .entry(pool)
            .or_insert_with(|| AmmoPoolState::new(0, soft_cap.max(200)));
        let ceiling = entry.max_cap.min(soft_cap);
        if entry.count >= ceiling {
            return 0;
        }
        let before = entry.count;
        entry.count = entry.count.saturating_add(amount).min(ceiling);
        entry.count - before
    }

    pub fn count(&self, pool: AmmoPoolId) -> u32 {
        self.pools.get(&pool).map_or(0, |s| s.count)
    }

    pub fn cap(&self, pool: AmmoPoolId) -> u32 {
        self.pools.get(&pool).map_or(0, |s| s.max_cap)
    }

    pub fn is_infinite(&self, pool: AmmoPoolId) -> bool {
        self.pools.get(&pool).is_some_and(|s| s.infinite)
    }

    pub fn has_at_least(&self, pool: AmmoPoolId, amount: u32) -> bool {
        self.pools
            .get(&pool)
            .is_some_and(|s| s.infinite || s.count >= amount)
    }

    /// Consumes `amount` if available (returns `true` on success or infinite pool).
    pub fn consume(&mut self, pool: AmmoPoolId, amount: u32) -> bool {
        let Some(entry) = self.pools.get_mut(&pool) else {
            return amount == 0;
        };
        if entry.infinite {
            return true;
        }
        if entry.count < amount {
            return false;
        }
        entry.count -= amount;
        true
    }

    /// Drains all ammo from `pool`, returning the amount drained (e.g. underwater LG discharge).
    pub fn drain_all(&mut self, pool: AmmoPoolId) -> u32 {
        let Some(entry) = self.pools.get_mut(&pool) else {
            return 0;
        };
        let drained = entry.count;
        entry.count = 0;
        drained
    }

    /// Applies a [`AmmoCapModifier`] (Bandolier, AmmoPack, Backpack).
    pub fn apply_modifier(&mut self, modifier: &AmmoCapModifier) {
        for &(pool, cap) in &modifier.cap_floors {
            self.raise_cap(pool, cap);
        }
        for &(pool, grant) in &modifier.grants {
            self.add(pool, grant);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&AmmoPoolId, &AmmoPoolState)> {
        self.pools.iter()
    }
}

// ---------------------------------------------------------------------------
// Stackable Armor Layers (`ArmorStack`)
// ---------------------------------------------------------------------------

/// Well-known `kind_tag` values for [`ArmorLayer`] layers.
pub mod armor_tags {
    pub const Q1_GREEN: u16 = 1;
    pub const Q1_YELLOW: u16 = 2;
    pub const Q1_RED: u16 = 3;
    pub const Q2_JACKET: u16 = 10;
    pub const Q2_COMBAT: u16 = 11;
    pub const Q2_BODY: u16 = 12;
    pub const Q2_POWER_SCREEN: u16 = 20;
    pub const Q2_POWER_SHIELD: u16 = 21;
    pub const ROGUE_TIMED_SHIELD: u16 = 22;
    pub const Q3_ARMOR: u16 = 30;
}

/// Rounding rule applied when computing absorbed damage on an armor layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorRounding {
    /// `ceil(ratio * damage)` (regular armor in Q1/Q2/Q3).
    Ceil,
    /// Integer truncation `floor(ratio * damage)` (Q2 `CheckPowerArmor`).
    FloorInt,
}

/// A live layer inside an actor's [`ArmorStack`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveArmorLayer {
    pub spec: ArmorLayer,
    /// Current armor durability points (ignored when `resource_pool` is `Some`).
    pub points: f32,
    /// Optional ammo pool backing this layer (e.g. `Some(ammo_pools::CELLS)` for Power Screen/Shield).
    pub resource_pool: Option<AmmoPoolId>,
    /// Whether this layer is currently active/toggled on.
    pub enabled: bool,
    /// Rounding law for absorbed points.
    pub rounding: ArmorRounding,
    /// Damage flags that cause this layer to skip absorption.
    pub bypass_flags: DamageFlags,
    /// Whether `DAMAGE_ENERGY` completely deactivates this layer (in addition to `energy_save_ratio`).
    pub bypass_on_energy: bool,
    /// Optional armor decay threshold (e.g. `Some(100.0)` for Q3 shards decaying above 100).
    pub decay_above: Option<f32>,
    /// Decay rate in points per second when `points > decay_above`.
    pub decay_per_sec: f32,
    /// Optional hard cap for pickups/shards (`Some(200.0)` for Q3/Red/Body).
    pub max_points: Option<f32>,
    /// Optional sound played when a resource-backed layer runs out of cells (`"misc/power2.wav"`).
    pub shutoff_sound: Option<&'static str>,
    /// Optional sound played when this layer absorbs a hit (`"shield/hit.wav"`).
    pub hit_sound: Option<&'static str>,
    /// Q2 Power Screen/Shield `DAMAGE_ENERGY` penalty (`0.5x` effective cell capacity `max(1, save / 2)` & `2x` cell drain).
    pub power_armor_energy_penalty: bool,
    /// Q2 Rerelease Power Screen/Shield `save = max(1, ...)` + `max(damage_per_cell, power_used)` cell floor (`g_combat.cpp:224-252`).
    pub rerelease_min_cell_floor: bool,
}

impl ActiveArmorLayer {
    pub const fn q1_green(points: f32) -> Self {
        Self {
            spec: ArmorLayer {
                kind_tag: armor_tags::Q1_GREEN,
                save_ratio: 0.3,
                energy_save_ratio: 0.3,
                max_absorb: None,
                frontal_cone_dot: None,
                resource_cost_per_point: 1.0,
                depletes_when_invuln: true,
            },
            points,
            resource_pool: None,
            enabled: true,
            rounding: ArmorRounding::Ceil,
            bypass_flags: DamageFlags(
                DamageFlags::NO_ARMOR.0
                    | DamageFlags::PIERCE_PLAYER_ARMOR.0
                    | extra_damage_flags::NO_REG_ARMOR.0,
            ),
            bypass_on_energy: false,
            decay_above: None,
            decay_per_sec: 0.0,
            max_points: Some(100.0),
            shutoff_sound: None,
            hit_sound: None,
            power_armor_energy_penalty: false,
            rerelease_min_cell_floor: false,
        }
    }

    pub const fn q1_yellow(points: f32) -> Self {
        let mut l = Self::q1_green(points);
        l.spec.kind_tag = armor_tags::Q1_YELLOW;
        l.spec.save_ratio = 0.6;
        l.spec.energy_save_ratio = 0.6;
        l.max_points = Some(150.0);
        l
    }

    pub const fn q1_red(points: f32) -> Self {
        let mut l = Self::q1_green(points);
        l.spec.kind_tag = armor_tags::Q1_RED;
        l.spec.save_ratio = 0.8;
        l.spec.energy_save_ratio = 0.8;
        l.max_points = Some(200.0);
        l
    }

    pub const fn q2_jacket(points: f32) -> Self {
        Self {
            spec: ArmorLayer {
                kind_tag: armor_tags::Q2_JACKET,
                save_ratio: 0.3,
                energy_save_ratio: 0.0,
                max_absorb: None,
                frontal_cone_dot: None,
                resource_cost_per_point: 1.0,
                depletes_when_invuln: false,
            },
            points,
            resource_pool: None,
            enabled: true,
            rounding: ArmorRounding::Ceil,
            bypass_flags: DamageFlags(
                DamageFlags::NO_ARMOR.0
                    | DamageFlags::PIERCE_PLAYER_ARMOR.0
                    | extra_damage_flags::NO_REG_ARMOR.0,
            ),
            bypass_on_energy: false,
            decay_above: None,
            decay_per_sec: 0.0,
            max_points: Some(50.0),
            shutoff_sound: None,
            hit_sound: None,
            power_armor_energy_penalty: false,
            rerelease_min_cell_floor: false,
        }
    }

    pub const fn q2_combat(points: f32) -> Self {
        let mut l = Self::q2_jacket(points);
        l.spec.kind_tag = armor_tags::Q2_COMBAT;
        l.spec.save_ratio = 0.6;
        l.spec.energy_save_ratio = 0.3;
        l.max_points = Some(100.0);
        l
    }

    pub const fn q2_body(points: f32) -> Self {
        let mut l = Self::q2_jacket(points);
        l.spec.kind_tag = armor_tags::Q2_BODY;
        l.spec.save_ratio = 0.8;
        l.spec.energy_save_ratio = 0.6;
        l.max_points = Some(200.0);
        l
    }

    /// Q2 Power Screen: 3D frontal cone `dot(to_attacker_3d, forward_3d) > 0.3`,
    /// `save_ratio = 1/3` (`damage / 3`), `1` cell per absorbed point (classic `g_combat.c:226-228`).
    pub const fn q2_power_screen() -> Self {
        Self {
            spec: ArmorLayer {
                kind_tag: armor_tags::Q2_POWER_SCREEN,
                save_ratio: 1.0 / 3.0,
                energy_save_ratio: 1.0 / 3.0,
                max_absorb: None,
                frontal_cone_dot: Some(0.3),
                resource_cost_per_point: 1.0,
                depletes_when_invuln: false,
            },
            points: 0.0,
            resource_pool: Some(ammo_pools::CELLS),
            enabled: true,
            rounding: ArmorRounding::FloorInt,
            bypass_flags: DamageFlags(
                DamageFlags::NO_ARMOR.0 | extra_damage_flags::NO_POWER_ARMOR.0,
            ),
            bypass_on_energy: false,
            decay_above: None,
            decay_per_sec: 0.0,
            max_points: None,
            shutoff_sound: Some("misc/power2.wav"),
            hit_sound: None,
            power_armor_energy_penalty: true,
            rerelease_min_cell_floor: false,
        }
    }

    /// Q2 Rerelease Power Screen (`save = max(1, damage / 3)` + `max(damage_per_cell, power_used)` cell floor).
    pub const fn q2_power_screen_rerelease() -> Self {
        let mut l = Self::q2_power_screen();
        l.rerelease_min_cell_floor = true;
        l
    }

    /// Q2 Power Shield: 360° coverage, `save_ratio = 2/3` (`0.666...`), `0.5` cells/dmg
    /// (`2` dmg/cell in SP/DM) or `1.0` cells/dmg (`1:1` in CTF / Rogue).
    pub const fn q2_power_shield(one_to_one_cells: bool) -> Self {
        Self {
            spec: ArmorLayer {
                kind_tag: armor_tags::Q2_POWER_SHIELD,
                save_ratio: 2.0 / 3.0,
                energy_save_ratio: 2.0 / 3.0,
                max_absorb: None,
                frontal_cone_dot: None,
                resource_cost_per_point: if one_to_one_cells { 1.0 } else { 0.5 },
                depletes_when_invuln: false,
            },
            points: 0.0,
            resource_pool: Some(ammo_pools::CELLS),
            enabled: true,
            rounding: ArmorRounding::FloorInt,
            bypass_flags: DamageFlags(
                DamageFlags::NO_ARMOR.0 | extra_damage_flags::NO_POWER_ARMOR.0,
            ),
            bypass_on_energy: false,
            decay_above: None,
            decay_per_sec: 0.0,
            max_points: None,
            shutoff_sound: Some("misc/power2.wav"),
            hit_sound: None,
            power_armor_energy_penalty: true,
            rerelease_min_cell_floor: false,
        }
    }

    /// Q2 Rerelease Power Shield (`save = max(1, (2 * damage) / 3)` + `max(damage_per_cell, power_used)` cell floor).
    pub const fn q2_power_shield_rerelease(one_to_one_cells: bool) -> Self {
        let mut l = Self::q2_power_shield(one_to_one_cells);
        l.rerelease_min_cell_floor = true;
        l
    }

    /// Builder toggle for Rerelease minimum cell floor (`g_combat.cpp:224-252`).
    pub const fn with_rerelease_min_cell_floor(mut self, enabled: bool) -> Self {
        self.rerelease_min_cell_floor = enabled;
        self
    }

    /// Q1 Rogue 30s timed Power Shield (`shield.qc:54-110`): frontal ±90° (`dot > 0.0`),
    /// `0.70` normal / `0.30` energy/lava, zero cell drain.
    pub const fn rogue_timed_power_shield() -> Self {
        Self {
            spec: ArmorLayer {
                kind_tag: armor_tags::ROGUE_TIMED_SHIELD,
                save_ratio: 0.70,
                energy_save_ratio: 0.30,
                max_absorb: None,
                frontal_cone_dot: Some(0.0),
                resource_cost_per_point: 0.0,
                depletes_when_invuln: false,
            },
            points: f32::INFINITY,
            resource_pool: None,
            enabled: true,
            rounding: ArmorRounding::Ceil,
            bypass_flags: DamageFlags(
                DamageFlags::NO_ARMOR.0 | extra_damage_flags::NO_POWER_ARMOR.0,
            ),
            bypass_on_energy: false,
            decay_above: None,
            decay_per_sec: 0.0,
            max_points: None,
            shutoff_sound: Some("shield/fadeout.wav"),
            hit_sound: Some("shield/hit.wav"),
            power_armor_energy_penalty: false,
            rerelease_min_cell_floor: false,
        }
    }

    /// Q3 Armor (`0.66` save ratio, decays above `100.0` at `1.0/sec`, max `200.0`).
    pub const fn q3_armor(points: f32) -> Self {
        Self {
            spec: ArmorLayer {
                kind_tag: armor_tags::Q3_ARMOR,
                save_ratio: 0.66,
                energy_save_ratio: 0.66,
                max_absorb: None,
                frontal_cone_dot: None,
                resource_cost_per_point: 1.0,
                depletes_when_invuln: false,
            },
            points,
            resource_pool: None,
            enabled: true,
            rounding: ArmorRounding::Ceil,
            bypass_flags: DamageFlags(
                DamageFlags::NO_ARMOR.0
                    | DamageFlags::PIERCE_PLAYER_ARMOR.0
                    | extra_damage_flags::NO_REG_ARMOR.0,
            ),
            bypass_on_energy: false,
            decay_above: Some(100.0),
            decay_per_sec: 1.0,
            max_points: Some(200.0),
            shutoff_sound: None,
            hit_sound: None,
            power_armor_energy_penalty: false,
            rerelease_min_cell_floor: false,
        }
    }
}

/// Summary of ordered armor absorption across an [`ArmorStack`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmorAbsorptionResult {
    pub total_saved: f32,
    pub power_armor_saved: f32,
    pub regular_armor_saved: f32,
    pub remaining_damage: f32,
    pub sounds: Vec<&'static str>,
}

/// Ordered stack of arbitrary armor layers evaluated sequentially per hit.
///
/// Supports pure single-era armor AND simultaneous cross-era stacks (e.g.
/// Q2 Power Screen + Q1 Red Armor + Q3 decaying shards on the same actor).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmorStack {
    layers: Vec<ActiveArmorLayer>,
}

impl ArmorStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_layer(&mut self, layer: ActiveArmorLayer) {
        self.layers.push(layer);
    }

    pub fn layers(&self) -> &[ActiveArmorLayer] {
        &self.layers
    }

    pub fn layers_mut(&mut self) -> &mut [ActiveArmorLayer] {
        &mut self.layers
    }

    pub fn remove_by_tag(&mut self, kind_tag: u16) {
        self.layers.retain(|l| l.spec.kind_tag != kind_tag);
    }

    pub fn total_regular_points(&self) -> f32 {
        self.layers
            .iter()
            .filter(|l| l.enabled && l.resource_pool.is_none() && l.points.is_finite())
            .map(|l| l.points)
            .sum()
    }

    /// Q1 armor pickup rejection & replacement (`items.qc:249-277`):
    /// rejects if `cur_points * cur_ratio >= new_points * new_ratio`.
    pub fn pickup_replace_by_value(&mut self, incoming: ActiveArmorLayer) -> bool {
        let new_effective = incoming.points * incoming.spec.save_ratio;
        if let Some(existing) = self
            .layers
            .iter_mut()
            .find(|l| l.resource_pool.is_none() && l.points.is_finite())
        {
            if existing.points * existing.spec.save_ratio >= new_effective {
                return false;
            }
            *existing = incoming;
            true
        } else {
            self.layers.push(incoming);
            true
        }
    }

    /// Q2 armor salvage merging (`g_items.c:616-678`).
    pub fn pickup_q2_salvage(&mut self, incoming: ActiveArmorLayer) -> bool {
        if let Some(existing) = self
            .layers
            .iter_mut()
            .find(|l| l.resource_pool.is_none() && l.points.is_finite())
        {
            let cap = incoming.max_points.unwrap_or(200.0);
            if existing.spec.kind_tag == incoming.spec.kind_tag {
                let max_c = existing.max_points.unwrap_or(cap);
                if existing.points >= max_c {
                    return false;
                }
                existing.points = (existing.points + incoming.points).min(max_c);
                return true;
            }
            if incoming.spec.save_ratio > existing.spec.save_ratio {
                let salvage =
                    (existing.spec.save_ratio / incoming.spec.save_ratio) * existing.points;
                let total = (salvage.floor() + incoming.points).min(cap);
                *existing = incoming;
                existing.points = total;
                true
            } else {
                let max_c = existing.max_points.unwrap_or(200.0);
                if existing.points >= max_c {
                    return false;
                }
                let salvage =
                    (incoming.spec.save_ratio / existing.spec.save_ratio) * incoming.points;
                existing.points = (existing.points + salvage.floor()).min(max_c);
                true
            }
        } else {
            self.layers.push(incoming);
            true
        }
    }

    /// Adds armor points to an existing layer with `kind_tag` (or inserts `fallback_layer`).
    pub fn add_points_to_tag(
        &mut self,
        kind_tag: u16,
        amount: f32,
        cap_override: Option<f32>,
        fallback_layer: ActiveArmorLayer,
    ) -> f32 {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.spec.kind_tag == kind_tag) {
            let cap = cap_override.or(layer.max_points).unwrap_or(f32::INFINITY);
            let before = layer.points;
            layer.points = (layer.points + amount).min(cap);
            layer.points - before
        } else {
            let mut layer = fallback_layer;
            let cap = cap_override.or(layer.max_points).unwrap_or(f32::INFINITY);
            layer.points = amount.min(cap);
            let added = layer.points;
            self.layers.push(layer);
            added
        }
    }

    /// Evaluates every enabled armor layer in stack order against `damage`.
    pub fn absorb(
        &mut self,
        damage: f32,
        dflags: DamageFlags,
        to_attacker_3d: Option<Vec3>,
        victim_forward_3d: Vec3,
        ammo: &mut AmmoBank,
        victim_is_invuln: bool,
    ) -> ArmorAbsorptionResult {
        self.absorb_damage(
            damage,
            dflags,
            to_attacker_3d,
            victim_forward_3d,
            ammo,
            victim_is_invuln,
            false,
        )
    }

    /// Evaluates every enabled armor layer in stack order against `damage`, supporting
    /// Q2 Power Screen/Shield `DAMAGE_ENERGY` `0.5x` capacity / `2x` cell drain and
    /// Q2 Rerelease `save = max(1, ...)` + `max(damage_per_cell, power_used)` cell floor (`rerelease/g_combat.cpp:207-265`).
    #[allow(clippy::too_many_arguments)]
    pub fn absorb_damage(
        &mut self,
        damage: f32,
        dflags: DamageFlags,
        to_attacker_3d: Option<Vec3>,
        victim_forward_3d: Vec3,
        ammo: &mut AmmoBank,
        victim_is_invuln: bool,
        rerelease_min_cell_floor: bool,
    ) -> ArmorAbsorptionResult {
        let mut out = ArmorAbsorptionResult {
            remaining_damage: damage.max(0.0),
            ..ArmorAbsorptionResult::default()
        };
        if out.remaining_damage <= 0.0 || dflags.contains(DamageFlags::NO_PROTECTION) {
            return out;
        }

        let is_energy = dflags.contains(DamageFlags::ENERGY);
        let half_ratio = dflags.contains(extra_damage_flags::HALF_ARMOR_RATIO);
        let destroy_armor = dflags.contains(extra_damage_flags::DESTROY_ARMOR);
        let no_reg_armor = dflags.contains(extra_damage_flags::NO_REG_ARMOR);

        for layer in &mut self.layers {
            if !layer.enabled || out.remaining_damage <= 0.0 {
                continue;
            }
            if victim_is_invuln && !layer.spec.depletes_when_invuln {
                continue;
            }
            if (dflags.0 & layer.bypass_flags.0) != 0 {
                continue;
            }
            if is_energy && layer.bypass_on_energy {
                continue;
            }

            // 3D frontal cone test (`dot(to_attacker_3d, forward_3d) > threshold`).
            if let Some(min_dot) = layer.spec.frontal_cone_dot {
                let Some(dir) = to_attacker_3d else {
                    continue;
                };
                if dot3(dir, victim_forward_3d) <= min_dot {
                    continue;
                }
            }

            let mut ratio = if is_energy {
                layer.spec.energy_save_ratio
            } else {
                layer.spec.save_ratio
            };
            if half_ratio && layer.resource_pool.is_none() {
                ratio *= 0.5;
            }
            if ratio <= 0.0 {
                continue;
            }

            let use_min_floor = rerelease_min_cell_floor || layer.rerelease_min_cell_floor;
            let mut raw_save = match layer.rounding {
                ArmorRounding::Ceil => (out.remaining_damage * ratio).ceil(),
                ArmorRounding::FloorInt => {
                    let dmg_int = out.remaining_damage.floor() as i32;
                    // Exact integer division matching Q2 `g_combat.c:228,234` / `g_combat.cpp:210,219`.
                    if (ratio - (1.0 / 3.0)).abs() < 1e-4 {
                        (dmg_int / 3) as f32
                    } else if (ratio - (2.0 / 3.0)).abs() < 1e-4 {
                        ((2 * dmg_int) / 3) as f32
                    } else {
                        (out.remaining_damage * ratio).floor()
                    }
                }
            };
            if use_min_floor && layer.resource_pool.is_some() && out.remaining_damage >= 1.0 {
                raw_save = raw_save.max(1.0);
            }
            let desired_save = if let Some(max_a) = layer.spec.max_absorb {
                raw_save.min(max_a)
            } else {
                raw_save
            };
            if desired_save <= 0.0 {
                continue;
            }

            if let Some(pool) = layer.resource_pool {
                // Resource-backed power armor (e.g. Cells).
                let available_cells = ammo.count(pool);
                if available_cells == 0 {
                    continue;
                }
                let cost_per_point = layer.spec.resource_cost_per_point.max(0.0);
                let energy_penalized = (is_energy && layer.power_armor_energy_penalty)
                    || (no_reg_armor && !use_min_floor);

                let (max_savable, damage_per_cell) = if cost_per_point > 0.0 {
                    let dpc = (1.0 / cost_per_point).round().max(1.0) as i32;
                    let mut cap = (available_cells as i32).saturating_mul(dpc);
                    if energy_penalized {
                        cap = (cap / 2).max(1);
                    }
                    (cap as f32, dpc)
                } else {
                    (desired_save, 0)
                };

                let actual_save = desired_save.min(max_savable).min(out.remaining_damage);
                if actual_save <= 0.0 {
                    continue;
                }
                let cells_used = if cost_per_point > 0.0 && damage_per_cell > 0 {
                    let save_int = actual_save.floor() as i32;
                    let mut power_used = if energy_penalized {
                        (save_int / damage_per_cell) * 2
                    } else {
                        save_int / damage_per_cell
                    };
                    if use_min_floor {
                        power_used = power_used.max(1).max(damage_per_cell);
                    }
                    (power_used.max(0) as u32).min(available_cells)
                } else {
                    0
                };
                if cells_used > 0 {
                    ammo.consume(pool, cells_used);
                }
                if ammo.count(pool) == 0 {
                    layer.enabled = false;
                    if let Some(snd) = layer.shutoff_sound {
                        out.sounds.push(snd);
                    }
                }
                if let Some(snd) = layer.hit_sound {
                    out.sounds.push(snd);
                }
                out.total_saved += actual_save;
                out.power_armor_saved += actual_save;
                out.remaining_damage -= actual_save;
            } else {
                // Regular / infinite timed durability armor.
                if layer.points <= 0.0 {
                    continue;
                }
                let actual_save = desired_save.min(layer.points).min(out.remaining_damage);
                if actual_save <= 0.0 {
                    continue;
                }
                if layer.points.is_finite() {
                    let drain = if destroy_armor {
                        actual_save * 2.0
                    } else {
                        actual_save
                    };
                    layer.points = (layer.points - drain).max(0.0);
                }
                if let Some(snd) = layer.hit_sound {
                    out.sounds.push(snd);
                }
                out.total_saved += actual_save;
                if layer.spec.kind_tag == armor_tags::ROGUE_TIMED_SHIELD {
                    out.power_armor_saved += actual_save;
                } else {
                    out.regular_armor_saved += actual_save;
                }
                out.remaining_damage -= actual_save;
            }
        }

        out.remaining_damage = out.remaining_damage.max(0.0);
        out
    }

    /// Decays any armor layers whose `points` exceed `decay_above` (e.g. Q3 armor > 100,
    /// lifted to 200 when `min_floor_override` is `Some(200.0)` for Guard).
    pub fn tick_decay(&mut self, dt: f32, min_floor_override: Option<f32>) {
        if dt <= 0.0 {
            return;
        }
        for layer in &mut self.layers {
            if let Some(base_floor) = layer.decay_above {
                let floor = min_floor_override.unwrap_or(base_floor);
                if layer.points.is_finite() && layer.points > floor && layer.decay_per_sec > 0.0 {
                    layer.points = (layer.points - layer.decay_per_sec * dt).max(floor);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Coexisting Timed, Persistent & Holdable Buffs (`BuffSet`)
// ---------------------------------------------------------------------------

/// Coexisting timed powerups across all Quake eras and expansions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimedBuffKind {
    Quad,
    Pentagram,
    Invulnerability,
    BattleSuit,
    RingOfShadows,
    Invisibility,
    Biosuit,
    EnviroSuit,
    Breather,
    Wetsuit,
    EmpathyShields,
    AntiGravBelt,
    VengeanceSphere,
    RoguePowerShield,
    Double,
    DualFire,
    QuadFire,
    IrGoggles,
    Haste,
    Regen,
    Flight,
    InvulnerabilitySphere,
}

/// Active timer & audio cues for a single timed buff.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedBuffState {
    pub remaining_secs: f32,
    pub scale: f32,
    pub warn_at_secs: f32,
    pub warned: bool,
    pub warn_sound: Option<&'static str>,
    pub loop_interval_secs: f32,
    pub loop_accum_secs: f32,
    pub loop_sound: Option<&'static str>,
}

impl TimedBuffState {
    pub const fn new(duration_secs: f32, scale: f32, warn_sound: Option<&'static str>) -> Self {
        Self {
            remaining_secs: duration_secs,
            scale,
            warn_at_secs: 3.0,
            warned: false,
            warn_sound,
            loop_interval_secs: 0.0,
            loop_accum_secs: 0.0,
            loop_sound: None,
        }
    }

    pub const fn with_loop_sound(mut self, interval_secs: f32, sound: &'static str) -> Self {
        self.loop_interval_secs = interval_secs;
        self.loop_sound = Some(sound);
        self
    }
}

/// Persistent runes & CTF techs that can coexist simultaneously on one actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PersistentBuff {
    // Team Arena persistent powerups
    Scout,
    Guard,
    Doubler,
    AmmoRegen,
    // Q2 CTF Techs 1..4
    Tech1Resistance,
    Tech2Strength,
    Tech3Haste,
    Tech4Regen,
    // Q1 Threewave CTF Runes 1..4
    ThreewaveResistance,
    ThreewaveStrength,
    ThreewaveHaste,
    ThreewaveRegen,
    // LMCTF 6.0 Runes
    LmctfResistance,
    LmctfStrength,
    LmctfHaste,
    LmctfRegen,
    LmctfVampire,
}

/// Activatable holdable items (Q3/TA holdables + Q2 SP storable powerups).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HoldableKind {
    Medkit,
    PersonalTeleporter,
    Kamikaze,
    Portal,
    InvulnerabilitySphere,
    StorablePowerup(TimedBuffKind),
}

/// Result of activating a holdable item.
#[derive(Clone, Debug, PartialEq)]
pub struct HoldableActivationResult {
    pub activated: bool,
    pub sound: Option<&'static str>,
    pub healed_to: Option<f32>,
    pub teleport_requested: bool,
    pub kamikaze_triggered: bool,
    pub portal_placed: bool,
    pub activated_buff: Option<TimedBuffKind>,
}

/// Per-tick side effects emitted by [`BuffSet::tick`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuffTickResult {
    pub sounds: Vec<&'static str>,
    pub expired: Vec<TimedBuffKind>,
    pub health_gained: f32,
    pub armor_gained: f32,
}

/// Complete coexisting buff state for a single actor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuffSet {
    pub timed: BTreeMap<TimedBuffKind, TimedBuffState>,
    pub persistent: BTreeSet<PersistentBuff>,
    pub holdables: BTreeMap<HoldableKind, u32>,
    pub silencer_shots: u32,
    regen_accum: f32,
    tech4_accum: f32,
    threewave_regen_accum: f32,
    ammo_regen_accums: BTreeMap<AmmoPoolId, f32>,
}

impl BuffSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant_timed(&mut self, kind: TimedBuffKind, state: TimedBuffState) {
        self.timed
            .entry(kind)
            .and_modify(|cur| {
                cur.remaining_secs = cur.remaining_secs.max(state.remaining_secs);
                cur.scale = state.scale;
                cur.warned = false;
            })
            .or_insert(state);
    }

    /// Convenience preset for standard timed buffs with authentic default durations, scales & audio.
    pub fn grant_timed_default(&mut self, kind: TimedBuffKind, duration_secs: f32) {
        let state = match kind {
            TimedBuffKind::Quad => {
                TimedBuffState::new(duration_secs, 4.0, Some("items/damage2.wav"))
            }
            TimedBuffKind::Pentagram => {
                TimedBuffState::new(duration_secs, 1.0, Some("items/protect2.wav"))
            }
            TimedBuffKind::Invulnerability => {
                TimedBuffState::new(duration_secs, 1.0, Some("items/protect2.wav"))
            }
            TimedBuffKind::BattleSuit => {
                TimedBuffState::new(duration_secs, 0.5, Some("sound/items/wearoff.wav"))
            }
            TimedBuffKind::RingOfShadows => {
                TimedBuffState::new(duration_secs, 1.0, Some("items/inv2.wav"))
                    .with_loop_sound(2.5, "items/inv3.wav")
            }
            TimedBuffKind::Invisibility => {
                TimedBuffState::new(duration_secs, 1.0, Some("sound/items/wearoff.wav"))
            }
            TimedBuffKind::Biosuit => {
                TimedBuffState::new(duration_secs, 1.0, Some("items/suit2.wav"))
            }
            TimedBuffKind::EnviroSuit => {
                TimedBuffState::new(duration_secs, 1.0, Some("items/airout.wav"))
            }
            TimedBuffKind::Breather => {
                TimedBuffState::new(duration_secs, 1.0, Some("items/airout.wav"))
            }
            TimedBuffKind::Wetsuit => {
                TimedBuffState::new(duration_secs, 1.5, Some("items/suit2.wav"))
                    .with_loop_sound(7.0, "misc/wetsuit.wav")
            }
            TimedBuffKind::EmpathyShields => {
                TimedBuffState::new(duration_secs, 0.5, Some("hipitems/empathy.wav"))
            }
            TimedBuffKind::AntiGravBelt => {
                TimedBuffState::new(duration_secs, 0.25, Some("belt/fadeout.wav"))
                    .with_loop_sound(3.0, "belt/use.wav")
            }
            TimedBuffKind::VengeanceSphere => {
                TimedBuffState::new(duration_secs, 1.0, Some("sphere/sphere.wav"))
            }
            TimedBuffKind::RoguePowerShield => {
                TimedBuffState::new(duration_secs, 0.7, Some("shield/fadeout.wav"))
            }
            TimedBuffKind::Double => {
                TimedBuffState::new(duration_secs, 2.0, Some("misc/ddamage2.wav"))
            }
            TimedBuffKind::DualFire | TimedBuffKind::QuadFire => {
                TimedBuffState::new(duration_secs, 2.0, Some("items/quadfire2.wav"))
            }
            TimedBuffKind::IrGoggles => {
                TimedBuffState::new(duration_secs, 1.0, Some("misc/ir_start.wav"))
            }
            TimedBuffKind::Haste => {
                TimedBuffState::new(duration_secs, 1.3, Some("sound/items/wearoff.wav"))
            }
            TimedBuffKind::Regen => {
                TimedBuffState::new(duration_secs, 1.0, Some("sound/items/wearoff.wav"))
            }
            TimedBuffKind::Flight => {
                TimedBuffState::new(duration_secs, 1.0, Some("sound/items/wearoff.wav"))
            }
            TimedBuffKind::InvulnerabilitySphere => {
                TimedBuffState::new(duration_secs, 1.0, Some("sound/items/invul_activate.wav"))
            }
        };
        self.grant_timed(kind, state);
    }

    pub fn has_timed(&self, kind: TimedBuffKind) -> bool {
        self.timed
            .get(&kind)
            .is_some_and(|s| s.remaining_secs > 0.0)
    }

    pub fn timed_remaining(&self, kind: TimedBuffKind) -> f32 {
        self.timed.get(&kind).map_or(0.0, |s| s.remaining_secs)
    }

    pub fn grant_persistent(&mut self, buff: PersistentBuff) {
        self.persistent.insert(buff);
    }

    pub fn remove_persistent(&mut self, buff: PersistentBuff) {
        self.persistent.remove(&buff);
    }

    pub fn has_persistent(&self, buff: PersistentBuff) -> bool {
        self.persistent.contains(&buff)
    }

    /// Adds Q2 Silencer shots (`+30` per pickup in `g_items.c:415`).
    pub fn add_silencer_shots(&mut self, shots: u32) {
        self.silencer_shots = self.silencer_shots.saturating_add(shots);
    }

    /// Consumes 1 Silencer shot (returns `true` if shot was silenced).
    pub fn consume_silencer_shot(&mut self, is_hand_grenade: bool) -> bool {
        if is_hand_grenade || self.silencer_shots == 0 {
            return false;
        }
        self.silencer_shots -= 1;
        true
    }

    /// Stores a holdable item respecting an optional per-item carry cap
    /// (e.g. Q2 SP skill 1 max 2, skill >= 2 max 1; Q3 single holdable max 1).
    pub fn store_holdable(&mut self, kind: HoldableKind, cap: u32) -> bool {
        let entry = self.holdables.entry(kind).or_insert(0);
        if *entry >= cap {
            return false;
        }
        *entry += 1;
        true
    }

    pub fn holdable_count(&self, kind: HoldableKind) -> u32 {
        self.holdables.get(&kind).copied().unwrap_or(0)
    }

    /// Activates a held item or storable Q2 powerup.
    pub fn activate_holdable(
        &mut self,
        kind: HoldableKind,
        health: &mut f32,
        max_health: f32,
    ) -> HoldableActivationResult {
        let count = self.holdable_count(kind);
        if count == 0 {
            return HoldableActivationResult {
                activated: false,
                sound: Some("sound/items/use_nothing.wav"),
                healed_to: None,
                teleport_requested: false,
                kamikaze_triggered: false,
                portal_placed: false,
                activated_buff: None,
            };
        }

        match kind {
            HoldableKind::Medkit => {
                // Q3 `bg_pmove.c:1560-1567` / `g_active.c`: only activates if below `max_health + 25` (or `< max_health`).
                let target = max_health + 25.0;
                if *health >= target {
                    return HoldableActivationResult {
                        activated: false,
                        sound: None,
                        healed_to: None,
                        teleport_requested: false,
                        kamikaze_triggered: false,
                        portal_placed: false,
                        activated_buff: None,
                    };
                }
                self.decrement_holdable(kind);
                *health = target;
                HoldableActivationResult {
                    activated: true,
                    sound: Some("sound/items/use_medkit.wav"),
                    healed_to: Some(target),
                    teleport_requested: false,
                    kamikaze_triggered: false,
                    portal_placed: false,
                    activated_buff: None,
                }
            }
            HoldableKind::PersonalTeleporter => {
                self.decrement_holdable(kind);
                HoldableActivationResult {
                    activated: true,
                    sound: Some("sound/world/telein.wav"),
                    healed_to: None,
                    teleport_requested: true,
                    kamikaze_triggered: false,
                    portal_placed: false,
                    activated_buff: None,
                }
            }
            HoldableKind::Kamikaze => {
                self.decrement_holdable(kind);
                HoldableActivationResult {
                    activated: true,
                    sound: Some("sound/items/kam_explode.wav"),
                    healed_to: None,
                    teleport_requested: false,
                    kamikaze_triggered: true,
                    portal_placed: false,
                    activated_buff: None,
                }
            }
            HoldableKind::Portal => {
                self.decrement_holdable(kind);
                HoldableActivationResult {
                    activated: true,
                    sound: Some("sound/world/telein.wav"),
                    healed_to: None,
                    teleport_requested: false,
                    kamikaze_triggered: false,
                    portal_placed: true,
                    activated_buff: None,
                }
            }
            HoldableKind::InvulnerabilitySphere => {
                self.decrement_holdable(kind);
                self.grant_timed_default(TimedBuffKind::InvulnerabilitySphere, 10.0);
                HoldableActivationResult {
                    activated: true,
                    sound: Some("sound/items/invul_activate.wav"),
                    healed_to: None,
                    teleport_requested: false,
                    kamikaze_triggered: false,
                    portal_placed: false,
                    activated_buff: Some(TimedBuffKind::InvulnerabilitySphere),
                }
            }
            HoldableKind::StorablePowerup(buff_kind) => {
                self.decrement_holdable(kind);
                let dur = match buff_kind {
                    TimedBuffKind::IrGoggles => 60.0,
                    TimedBuffKind::AntiGravBelt => 45.0,
                    _ => 30.0,
                };
                self.grant_timed_default(buff_kind, dur);
                HoldableActivationResult {
                    activated: true,
                    sound: None,
                    healed_to: None,
                    teleport_requested: false,
                    kamikaze_triggered: false,
                    portal_placed: false,
                    activated_buff: Some(buff_kind),
                }
            }
        }
    }

    fn decrement_holdable(&mut self, kind: HoldableKind) {
        if let Some(c) = self.holdables.get_mut(&kind) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                self.holdables.remove(&kind);
            }
        }
    }

    /// Outgoing damage multiplier stacking Quad * Double * Doubler * Strength runes/techs.
    pub fn outgoing_damage_multiplier(&self) -> f32 {
        let mut mult = 1.0f32;
        if let Some(q) = self.timed.get(&TimedBuffKind::Quad) {
            if q.remaining_secs > 0.0 {
                mult *= q.scale;
            }
        }
        if let Some(d) = self.timed.get(&TimedBuffKind::Double) {
            if d.remaining_secs > 0.0 {
                mult *= d.scale;
            }
        }
        if self.has_persistent(PersistentBuff::Doubler) {
            mult *= 2.0;
        }
        if self.has_persistent(PersistentBuff::Tech2Strength) {
            mult *= 2.0;
        }
        if self.has_persistent(PersistentBuff::ThreewaveStrength) {
            mult *= 2.0;
        }
        if self.has_persistent(PersistentBuff::LmctfStrength) {
            mult *= 2.0;
        }
        mult
    }

    /// Incoming damage multiplier from persistent Resistance runes/techs (excluding timed suits/empathy).
    pub fn incoming_resistance_multiplier(&self) -> f32 {
        let mut mult = 1.0f32;
        if self.has_persistent(PersistentBuff::Tech1Resistance) {
            mult *= 0.5;
        }
        if self.has_persistent(PersistentBuff::ThreewaveResistance) {
            mult *= 0.5;
        }
        if self.has_persistent(PersistentBuff::LmctfResistance) {
            mult *= 0.5;
        }
        mult
    }

    /// Weapon fire-rate multiplier.
    ///
    /// Honors the exact Q3/TA non-stacking hierarchy (`Scout 1.5` else `AmmoRegen 1.3` else `Haste 1.3`)
    /// while multiplying any coexisting Q2/CTF fire-rate buffs (`QuadFire`/`DualFire` `2.0`, `Tech3` `2.0`,
    /// `ThreewaveHaste` `2.0`, `LmctfHaste` `2.0`).
    pub fn fire_rate_multiplier(&self) -> f32 {
        let q3_tier = if self.has_persistent(PersistentBuff::Scout) {
            1.5
        } else if self.has_persistent(PersistentBuff::AmmoRegen)
            || self.has_timed(TimedBuffKind::Haste)
        {
            1.3
        } else {
            1.0
        };

        let mut mult = q3_tier;
        if self.has_timed(TimedBuffKind::QuadFire) || self.has_timed(TimedBuffKind::DualFire) {
            mult *= 2.0;
        }
        if self.has_persistent(PersistentBuff::Tech3Haste) {
            mult *= 2.0;
        }
        if self.has_persistent(PersistentBuff::ThreewaveHaste) {
            mult *= 2.0;
        }
        if self.has_persistent(PersistentBuff::LmctfHaste) {
            mult *= 2.0;
        }
        mult
    }

    /// Gravity scale from timed buffs (`0.25` when Anti-Grav Belt is active, `1.0` otherwise).
    pub fn gravity_scale(&self) -> f32 {
        if let Some(belt) = self.timed.get(&TimedBuffKind::AntiGravBelt) {
            if belt.remaining_secs > 0.0 {
                return belt.scale;
            }
        }
        1.0
    }

    /// Effective max health floor (`200.0` with `Guard`, otherwise `base_max_health`).
    pub fn effective_max_health(&self, base_max_health: f32) -> f32 {
        if self.has_persistent(PersistentBuff::Guard) {
            base_max_health.max(200.0)
        } else {
            base_max_health
        }
    }

    /// Advances all timed buffs, emits wear-off / loop audio cues, and executes
    /// `Regen`, `Guard`, `Tech4`, `ThreewaveRegen`, `LmctfRegen`, and `AmmoRegen`.
    pub fn tick(
        &mut self,
        dt: f32,
        health: &mut f32,
        base_max_health: f32,
        armor: &mut ArmorStack,
        ammo: &mut AmmoBank,
        owned_ammo_pools: &BTreeSet<AmmoPoolId>,
    ) -> BuffTickResult {
        let mut out = BuffTickResult::default();
        if dt <= 0.0 {
            return out;
        }

        // 1. Step timed buffs
        let mut to_remove = Vec::new();
        for (&kind, state) in &mut self.timed {
            state.remaining_secs -= dt;
            if state.remaining_secs <= state.warn_at_secs && !state.warned {
                state.warned = true;
                if let Some(snd) = state.warn_sound {
                    out.sounds.push(snd);
                }
            }
            if state.loop_interval_secs > 0.0 && state.remaining_secs > 0.0 {
                state.loop_accum_secs += dt;
                if state.loop_accum_secs >= state.loop_interval_secs {
                    state.loop_accum_secs -= state.loop_interval_secs;
                    if let Some(snd) = state.loop_sound {
                        out.sounds.push(snd);
                    }
                }
            }
            if state.remaining_secs <= 0.0 {
                to_remove.push(kind);
            }
        }
        for kind in to_remove {
            self.timed.remove(&kind);
            out.expired.push(kind);
            if kind == TimedBuffKind::RoguePowerShield {
                armor.remove_by_tag(armor_tags::ROGUE_TIMED_SHIELD);
            }
        }

        // 2. Q3 Regen & TA Guard tiered regeneration (`+15/s` `< 100` capped at `110`, `+5/s` `< 200` capped at `200`).
        let has_regen = self.has_timed(TimedBuffKind::Regen);
        let has_guard = self.has_persistent(PersistentBuff::Guard);
        if has_regen || has_guard {
            self.regen_accum += dt;
            while self.regen_accum + 1e-6 >= 1.0 {
                self.regen_accum -= 1.0;
                let cap = if has_guard {
                    200.0
                } else {
                    (base_max_health * 2.0).max(200.0)
                };
                if *health < cap {
                    let before = *health;
                    if *health < 100.0 {
                        *health = (*health + 15.0).min(110.0).min(cap);
                    } else {
                        *health = (*health + 5.0).min(cap);
                    }
                    let gained = *health - before;
                    if gained > 0.0 {
                        out.health_gained += gained;
                        out.sounds.push(if has_guard && !has_regen {
                            "sound/items/cl_guard.wav"
                        } else {
                            "sound/items/regen.wav"
                        });
                    }
                }
            }
        } else {
            self.regen_accum = 0.0;
        }

        // 3. Q2 CTF Tech4 AutoDoc (`+5` HP & `+5` armor every `0.5s` up to `150`).
        if self.has_persistent(PersistentBuff::Tech4Regen)
            || self.has_persistent(PersistentBuff::LmctfRegen)
        {
            self.tech4_accum += dt;
            while self.tech4_accum + 1e-6 >= 0.5 {
                self.tech4_accum -= 0.5;
                let mut healed = false;
                if *health < 150.0 {
                    let before = *health;
                    *health = (*health + 5.0).min(150.0);
                    out.health_gained += *health - before;
                    healed = true;
                }
                for layer in armor.layers_mut() {
                    if layer.resource_pool.is_none()
                        && layer.points.is_finite()
                        && layer.points > 0.0
                        && layer.points < 150.0
                    {
                        let before = layer.points;
                        layer.points = (layer.points + 5.0).min(150.0);
                        out.armor_gained += layer.points - before;
                        healed = true;
                        break;
                    }
                }
                if healed {
                    out.sounds.push("ctf/tech4.wav");
                }
            }
        } else {
            self.tech4_accum = 0.0;
        }

        // 4. Q1 Threewave Regen Rune (`+5` HP/armor every `1.0s` up to `150`).
        if self.has_persistent(PersistentBuff::ThreewaveRegen) {
            self.threewave_regen_accum += dt;
            while self.threewave_regen_accum + 1e-6 >= 1.0 {
                self.threewave_regen_accum -= 1.0;
                if *health < 150.0 {
                    let before = *health;
                    *health = (*health + 5.0).min(150.0);
                    out.health_gained += *health - before;
                }
            }
        } else {
            self.threewave_regen_accum = 0.0;
        }

        // 5. Q3 TA AmmoRegen rune (per-pool intervals & caps across all owned pools).
        if self.has_persistent(PersistentBuff::AmmoRegen) {
            let mut regened_any = false;
            for entry in ta_ammo_regen_table() {
                if !owned_ammo_pools.contains(&entry.pool) {
                    continue;
                }
                let acc = self.ammo_regen_accums.entry(entry.pool).or_insert(0.0);
                *acc += dt;
                while *acc + 1e-6 >= entry.interval_secs {
                    *acc -= entry.interval_secs;
                    if ammo.add_up_to(entry.pool, entry.amount, entry.cap) > 0 {
                        regened_any = true;
                    }
                }
            }
            if regened_any {
                out.sounds.push("sound/items/cl_ammoregen.wav");
            }
        } else {
            self.ammo_regen_accums.clear();
        }

        out
    }
}

// ---------------------------------------------------------------------------
// Unbounded Multi-Arsenal Inventory (`InventoryState`)
// ---------------------------------------------------------------------------

/// Owned weapon entry inside [`InventoryState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedWeapon {
    pub id: WeaponId,
    /// Optional ammo pool bound to this weapon (used by `AmmoRegen` & `CG_CheckAmmo`).
    pub ammo_pool: Option<AmmoPoolId>,
    /// Minimum ammo required to fire once.
    pub ammo_per_shot: u32,
    /// Auto-switch priority rank (higher = preferred).
    pub priority_rank: i32,
    /// Ammo warning weight (`1000` for RL/GL/RG/SG/Prox, `200` for rapid weapons in Q3 `CG_CheckAmmo`).
    pub ammo_warning_weight: u32,
}

/// Result of `CG_CheckAmmo` style global ammo warning evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmmoWarningLevel {
    Ok,
    LowAmmo,
    OutOfAmmo,
}

/// Complete unbounded multi-arsenal actor inventory.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryState {
    pub weapons: BTreeMap<WeaponId, OwnedWeapon>,
    pub active_weapon: Option<WeaponId>,
    pub pending_weapon: Option<WeaponId>,
    pub ammo: AmmoBank,
    pub armor: ArmorStack,
    pub buffs: BuffSet,
    pub keys: BTreeMap<String, u32>,
    pub overheal_decay_grace: f32,
    pub overheal_decay_per_sec: f32,
}

impl Default for InventoryState {
    fn default() -> Self {
        Self::new()
    }
}

impl InventoryState {
    pub fn new() -> Self {
        Self {
            weapons: BTreeMap::new(),
            active_weapon: None,
            pending_weapon: None,
            ammo: AmmoBank::with_default_caps(true),
            armor: ArmorStack::new(),
            buffs: BuffSet::new(),
            keys: BTreeMap::new(),
            overheal_decay_grace: 0.0,
            overheal_decay_per_sec: 1.0,
        }
    }

    pub fn grant_weapon(&mut self, weapon: OwnedWeapon) {
        let id = weapon.id.clone();
        self.weapons.insert(id.clone(), weapon);
        if self.active_weapon.is_none() {
            self.active_weapon = Some(id);
        }
    }

    pub fn has_weapon(&self, id: &WeaponId) -> bool {
        self.weapons.contains_key(id)
    }

    pub fn select_weapon(&mut self, id: &WeaponId) -> bool {
        if self.weapons.contains_key(id) {
            self.active_weapon = Some(id.clone());
            true
        } else {
            false
        }
    }

    pub fn grant_key(&mut self, key_name: impl Into<String>, countable: bool) -> bool {
        let name = key_name.into();
        let entry = self.keys.entry(name).or_insert(0);
        if !countable && *entry > 0 {
            return false;
        }
        *entry += 1;
        true
    }

    pub fn consume_key(&mut self, key_name: &str) -> bool {
        let Some(c) = self.keys.get_mut(key_name) else {
            return false;
        };
        if *c == 0 {
            return false;
        }
        *c -= 1;
        if *c == 0 {
            self.keys.remove(key_name);
        }
        true
    }

    pub fn key_count(&self, key_name: &str) -> u32 {
        self.keys.get(key_name).copied().unwrap_or(0)
    }

    /// Selects the highest-priority owned weapon that has enough ammo to fire.
    pub fn best_available_weapon(&self) -> Option<WeaponId> {
        self.weapons
            .values()
            .filter(|w| match w.ammo_pool {
                Some(pool) => self.ammo.has_at_least(pool, w.ammo_per_shot),
                None => true,
            })
            .max_by_key(|w| w.priority_rank)
            .map(|w| w.id.clone())
    }

    /// Evaluates Q3 `CG_CheckAmmo` (`cg_playerstate.c:37-82`) across all owned weapons:
    /// sums `ammo * weight` (`total == 0` -> `OutOfAmmo`, `total < 5000` -> `LowAmmo`).
    pub fn evaluate_ammo_warning(&self) -> (AmmoWarningLevel, Option<&'static str>) {
        let mut total = 0u64;
        for w in self.weapons.values() {
            if w.ammo_warning_weight == 0 {
                continue;
            }
            if let Some(pool) = w.ammo_pool {
                if self.ammo.is_infinite(pool) {
                    return (AmmoWarningLevel::Ok, None);
                }
                total += (self.ammo.count(pool) as u64) * (w.ammo_warning_weight as u64);
            }
        }
        if total == 0 {
            (
                AmmoWarningLevel::OutOfAmmo,
                Some("sound/weapons/noammo.wav"),
            )
        } else if total < 5000 {
            (AmmoWarningLevel::LowAmmo, Some("sound/weapons/noammo.wav"))
        } else {
            (AmmoWarningLevel::Ok, None)
        }
    }

    /// Steps buffs, armor shard decay, and overheal decay for `dt` seconds.
    pub fn tick(&mut self, dt: f32, health: &mut f32, base_max_health: f32) -> BuffTickResult {
        let owned_pools: BTreeSet<AmmoPoolId> =
            self.weapons.values().filter_map(|w| w.ammo_pool).collect();
        let res = self.buffs.tick(
            dt,
            health,
            base_max_health,
            &mut self.armor,
            &mut self.ammo,
            &owned_pools,
        );

        let guard_floor = if self.buffs.has_persistent(PersistentBuff::Guard) {
            Some(200.0)
        } else {
            None
        };
        self.armor.tick_decay(dt, guard_floor);

        let effective_max = self.buffs.effective_max_health(base_max_health);
        if *health > effective_max {
            if self.overheal_decay_grace > 0.0 {
                self.overheal_decay_grace = (self.overheal_decay_grace - dt).max(0.0);
            } else if self.overheal_decay_per_sec > 0.0 {
                *health = (*health - self.overheal_decay_per_sec * dt).max(effective_max);
            }
        }
        res
    }
}
