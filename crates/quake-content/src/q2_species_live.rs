// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease/missionpack species live spawns. Port of the spawn
//! factories and power-armor/proboscis data in
//! `src/content/q2/rerelease/monsters/base-variants/proboscis.ts`
//! (`createProboscis`), `src/content/q2/missionpacks/monsters/
//! power-armor.ts` (`monsterPowerArmor`, `restoreMonsterPowerArmor`),
//! and the `initialize`/`restore` hooks of `boss5.ts`/`gladb.ts`,
//! shaped as [`crate::q2_foundation::Q2MonsterDefinition`] rows for
//! [`crate::q2_runtime::Q2Foundation`] registration (read-only there;
//! this module only supplies the data).
//!
//! Proboscis projectile behavior (trace, sound, damage, owner/segment
//! linking) stays host-bound; this module owns the exact spawn data and
//! the `start` offsets below.

use crate::q2_foundation::{monster_definition, Q2MonsterDefinition};
use crate::q2_missionpack_species::power_armor;

// ---------------------------------------------------------------------------
// Proboscis (`base-variants/proboscis.ts`).
// ---------------------------------------------------------------------------

/// Tip classname (`parasite_proboscis`).
pub const PROBOSCIS_TIP_CLASSNAME: &str = "parasite_proboscis";
/// Segment classname (`parasite_proboscis_segment`).
pub const PROBOSCIS_SEGMENT_CLASSNAME: &str = "parasite_proboscis_segment";
/// Tip model.
pub const PROBOSCIS_TIP_MODEL: &str = "models/monsters/parasite/tip/tris.md2";
/// Segment model.
pub const PROBOSCIS_SEGMENT_MODEL: &str = "models/monsters/parasite/segment/tris.md2";
/// Projectile speed (`tip.speed = 1250`).
pub const PROBOSCIS_SPEED: f64 = 1250.0;
/// Tip clip mask (`3 | 0x2000000 | 0x40000000`).
pub const PROBOSCIS_CLIP_MASK: i32 = 3 | 0x2000000 | 0x40000000;
/// Tip damage on impact (`game.damage(..., 5, ...)`).
pub const PROBOSCIS_HIT_DAMAGE: f64 = 5.0;
/// Drain damage per tick (`game.damage(..., 2, ...)`).
pub const PROBOSCIS_DRAIN_DAMAGE: f64 = 2.0;
/// Drain heal per tick (`health + 2`, capped at max).
pub const PROBOSCIS_DRAIN_HEAL: f64 = 2.0;
/// Drain tick interval (`tip.timestamp = now + 0.1`).
pub const PROBOSCIS_DRAIN_INTERVAL: f64 = 0.1;
/// Attach backtrack (`scale(normalize(...), 12)`).
pub const PROBOSCIS_ATTACH_BACKTRACK: f64 = 12.0;
/// Segment backtrack from the tip (`scale(normalize(...), 8)`).
pub const PROBOSCIS_SEGMENT_BACKTRACK: f64 = 8.0;
/// Tip render flag on attach (`tip.renderFlags |= 32`).
pub const PROBOSCIS_ATTACH_RENDER_FLAGS: i32 = 32;
/// Segment render flags (`segment.renderFlags = 128`).
pub const PROBOSCIS_SEGMENT_RENDER_FLAGS: i32 = 128;
/// Touch-damage flag bit (`(serverFlags & 2) != 0`).
pub const PROBOSCIS_TOUCH_DAMAGE_FLAG: i32 = 2;
/// Tip flag added on fire (`tip.flags |= 8`).
pub const PROBOSCIS_TIP_FLAGS: i32 = 8;
/// Die-means gate (`cause.meansOfDeath === 20`).
pub const PROBOSCIS_DIE_MEANS_OF_DEATH: i32 = 20;
/// Hit sound (`parasite/paratck2.wav`).
pub const PROBOSCIS_HIT_SOUND: &str = "parasite/paratck2.wav";
/// Attach sound (`parasite/paratck3.wav`).
pub const PROBOSCIS_ATTACH_SOUND: &str = "parasite/paratck3.wav";
/// Client-visible callback names (`proboscis.callbacks`).
pub const PROBOSCIS_RESET_CALLBACK: &str = "rerelease.parasite.proboscis_reset";
pub const PROBOSCIS_THINK_CALLBACK: &str = "rerelease.parasite.proboscis_think";
pub const PROBOSCIS_TOUCH_CALLBACK: &str = "rerelease.parasite.proboscis_touch";
pub const PROBOSCIS_DIE_CALLBACK: &str = "rerelease.parasite.proboscis_die";
pub const PROBOSCIS_SEGMENT_DRAW_CALLBACK: &str = "rerelease.parasite.proboscis_segment_draw";

/// First break frame (`parasiteFrame.break01`).
pub const PROBOSCIS_FRAME_BREAK01: i32 = 0;
/// First drain frame (`parasiteFrame.drain01`).
pub const PROBOSCIS_FRAME_DRAIN01: i32 = 39;
/// Attach frame (`parasiteFrame.drain06`).
pub const PROBOSCIS_FRAME_DRAIN06: i32 = 44;
/// Retract frame (`parasiteFrame.drain12`).
pub const PROBOSCIS_FRAME_DRAIN12: i32 = 50;

/// Drain offsets, indexed `frame - drain01` (`drainOffsets`).
pub const PROBOSCIS_DRAIN_OFFSETS: [[f64; 3]; 13] = [
    [-1.7, 0.0, 1.2],
    [-2.2, 0.0, -0.6],
    [7.7, 0.0, 7.2],
    [7.2, 0.0, 5.7],
    [6.2, 0.0, 7.8],
    [4.7, 0.0, 6.7],
    [5.0, 0.0, 9.0],
    [5.0, 0.0, 7.0],
    [5.0, 0.0, 10.5],
    [4.5, 0.0, 9.7],
    [1.5, 0.0, 12.0],
    [2.9, 0.0, 11.0],
    [2.1, 0.0, 7.6],
];
/// Break offsets, indexed `frame - break01`, 20 entries (`breakOffsets`).
pub const PROBOSCIS_BREAK: [[f64; 3]; 20] = [
    [7.0, 0.0, 7.0],
    [6.3, 14.5, 4.0],
    [8.5, 0.0, 5.6],
    [5.0, -15.25, 4.0],
    [9.5, -1.8, 5.9],
    [6.2, 14.0, 4.0],
    [12.25, 7.5, 1.4],
    [13.8, 0.0, -2.4],
    [13.8, 0.0, -4.0],
    [0.1, 0.0, -0.7],
    [5.0, 0.0, 3.7],
    [11.0, 0.0, 4.0],
    [13.5, 0.0, -4.0],
    [13.5, 0.0, -4.0],
    [0.2, 0.0, -0.7],
    [3.9, 0.0, 3.6],
    [8.5, 0.0, 5.0],
    [14.0, 0.0, -4.0],
    [14.0, 0.0, -4.0],
    [0.1, 0.0, -0.5],
];
/// Fallback mouth offset (`{ x: 8, y: 0, z: 6 }`).
pub const PROBOSCIS_FALLBACK_OFFSET: [f64; 3] = [8.0, 0.0, 6.0];

/// `start()`: mouth offset for the owner's current frame. Frames
/// 0-19 (`break01`..`break20`) and 39-51 (`drain01`..`drain13`) select
/// from the two offset tables; every other frame falls back.
pub fn proboscis_start_offset(frame: i32) -> [f64; 3] {
    let break_index = frame - PROBOSCIS_FRAME_BREAK01;
    if (0..20).contains(&break_index) {
        return PROBOSCIS_BREAK[break_index as usize];
    }
    let drain_index = frame - PROBOSCIS_FRAME_DRAIN01;
    if (0..13).contains(&drain_index) {
        return PROBOSCIS_DRAIN_OFFSETS[drain_index as usize];
    }
    PROBOSCIS_FALLBACK_OFFSET
}

/// Static spawn data for the proboscis tip (`fire` factory body).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisSpawn {
    pub classname: &'static str,
    pub kind: &'static str,
    pub model: &'static str,
    pub clip_mask: i32,
    pub speed: f64,
    pub projectile: bool,
    pub render_flags: i32,
    pub flags: i32,
    pub health: f64,
    pub mass: f64,
    pub motion: &'static str,
    pub solid: &'static str,
    pub think: &'static str,
    pub touch: &'static str,
    pub die: &'static str,
}

/// Tip spawn spec (`base-variants/proboscis.ts` `fire`).
pub fn proboscis_tip_spawn() -> ProboscisSpawn {
    ProboscisSpawn {
        classname: PROBOSCIS_TIP_CLASSNAME,
        kind: "proboscis",
        model: PROBOSCIS_TIP_MODEL,
        clip_mask: PROBOSCIS_CLIP_MASK,
        speed: PROBOSCIS_SPEED,
        projectile: true,
        render_flags: 0,
        flags: PROBOSCIS_TIP_FLAGS,
        health: 0.0,
        mass: 0.0,
        motion: "fly-missile",
        solid: "box",
        think: PROBOSCIS_THINK_CALLBACK,
        touch: PROBOSCIS_TOUCH_CALLBACK,
        die: PROBOSCIS_DIE_CALLBACK,
    }
}

/// Segment spawn spec (`fire`'s `parasite_proboscis_segment`,
/// `renderFlags = 128`, `postthink = draw`).
pub fn proboscis_segment_spawn() -> ProboscisSpawn {
    ProboscisSpawn {
        classname: PROBOSCIS_SEGMENT_CLASSNAME,
        kind: "proboscis_segment",
        model: PROBOSCIS_SEGMENT_MODEL,
        clip_mask: 0,
        speed: 0.0,
        projectile: false,
        render_flags: PROBOSCIS_SEGMENT_RENDER_FLAGS,
        flags: 0,
        health: 0.0,
        mass: 0.0,
        motion: "stationary",
        solid: "none",
        think: PROBOSCIS_SEGMENT_DRAW_CALLBACK,
        touch: "",
        die: "",
    }
}

// ---------------------------------------------------------------------------
// Power armor (`missionpacks/monsters/power-armor.ts`).
// ---------------------------------------------------------------------------

/// Shared monster-power inventory item (`q2:monster-power`).
pub use crate::q2_missionpack_species::MONSTER_POWER_ITEM;

/// Monster power-armor grant (`monsterPowerArmor` result).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterPowerArmor {
    pub kind: &'static str,
    pub cells: i32,
}

/// Power armor for a classname (`initialize` hooks).
pub fn power_armor_for(classname: &str) -> Option<MonsterPowerArmor> {
    power_armor(classname).map(|(kind, cells)| MonsterPowerArmor { kind, cells })
}

/// Bound-actor key for the restore guard (`WeakSet<OwnedActor>`).
/// Actors are per-spawn-instance; use the runtime actor slot once the
/// host wires it.
pub const POWER_ARMOR_BINDING_RESTORE_NAME: &str = "restoreMonsterPowerArmor";

// ---------------------------------------------------------------------------
// Power-armor inventory binding (`power-armor.ts` host seam).
// The inventory/combat host is genuinely host-shaped (SharedInventoryTable
// + combat authority), so this is a trait seam; the store below is a real
// in-memory implementation that preserves the TS semantics: create once if
// missing, configure cells, bind once per actor (WeakSet), writes preserve
// the capacity captured at bind time, and a missing entry is an error.
// ---------------------------------------------------------------------------

use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::identity::{ActorId, OwnedActor};
use std::collections::{HashMap, HashSet};

/// Minimal host seam for monster power armor.
pub trait PowerArmorHost: Sized {
    fn has_inventory(&self, actor: &ActorId) -> bool;
    fn create_inventory(
        &mut self,
        actor: OwnedActor,
        entries: Vec<InventoryEntry>,
    );
    fn configure_inventory(&mut self, actor: OwnedActor, entry: InventoryEntry);
    fn inventory_entries(&self, actor: &ActorId) -> Vec<InventoryEntry>;
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i32;
    fn set_powered_protection(&mut self, actor: ActorId, kind: &str, cells: i32);
    fn powered_protection(&self, actor: &ActorId) -> Option<(String, i32)>;
    fn bind_power_armor_cells(&mut self, actor: OwnedActor);
    fn is_power_armor_bound(&self, actor: &ActorId) -> bool;
    fn read_power_armor_cells(&self, actor: &ActorId) -> i32;
    fn write_power_armor_cells(&mut self, actor: OwnedActor, count: i32);
}

/// In-memory PowerArmorHost that mirrors the TS `WeakSet` guard and the
/// shared-cell write semantics.
#[derive(Debug, Default, Clone)]
pub struct PowerArmorStore {
    inventory: HashMap<OwnedActor, Vec<InventoryEntry>>,
    powered: HashMap<ActorId, (String, i32)>,
    bindings: HashSet<OwnedActor>,
    /// Capacity captured at first bind (write closure in TS).
    bound_capacity: HashMap<ActorId, i32>,
}

impl PowerArmorStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn monster_power_armor(&mut self, actor: OwnedActor, kind: &str, cells: i32) {
        if !self.has_inventory(actor.id()) {
            self.create_inventory(actor.clone(), Vec::new());
        }
        self.configure_inventory(
            actor.clone(),
            InventoryEntry {
                item: MONSTER_POWER_ITEM.to_string(),
                count: cells,
                capacity: cells,
                count_policy: None,
            },
        );
        let _ = self.restore_monster_power_armor(actor.clone());
        self.set_powered_protection(actor.id().clone(), kind, cells);
    }

    pub fn restore_monster_power_armor(&mut self, actor: OwnedActor) -> Result<(), String> {
        if self.bindings.contains(&actor) {
            return Ok(());
        }
        let entry = self
            .inventory_entries(actor.id())
            .into_iter()
            .find(|e| e.item == MONSTER_POWER_ITEM);
        let entry = entry.ok_or_else(|| {
            "Monster power armor is missing its shared inventory cells".to_string()
        })?;
        // Record the capacity at bind time; later writes preserve it.
        self.bound_capacity.insert(actor.id().clone(), entry.capacity);
        self.bindings.insert(actor.clone());
        self.bind_power_armor_cells(actor);
        Ok(())
    }
}

impl PowerArmorHost for PowerArmorStore {
    fn has_inventory(&self, actor: &ActorId) -> bool {
        self.inventory.keys().any(|owned| owned.id() == actor)
    }
    fn create_inventory(&mut self, actor: OwnedActor, entries: Vec<InventoryEntry>) {
        self.inventory.entry(actor).or_insert(entries);
    }
    fn configure_inventory(&mut self, actor: OwnedActor, entry: InventoryEntry) {
        let vec = self.inventory.entry(actor.clone()).or_default();
        if let Some(pos) = vec.iter().position(|e| e.item == entry.item) {
            vec[pos] = entry;
        } else {
            vec.push(entry);
        }
    }
    fn inventory_entries(&self, actor: &ActorId) -> Vec<InventoryEntry> {
        for (owned, entries) in &self.inventory {
            if owned.id() == actor {
                return entries.clone();
            }
        }
        Vec::new()
    }
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i32 {
        for (owned, entries) in &self.inventory {
            if owned.id() == actor {
                if let Some(e) = entries.iter().find(|e| e.item == item) {
                    return e.count;
                }
            }
        }
        0
    }
    fn set_powered_protection(&mut self, actor: ActorId, kind: &str, cells: i32) {
        self.powered.insert(actor, (kind.to_string(), cells));
    }
    fn powered_protection(&self, actor: &ActorId) -> Option<(String, i32)> {
        self.powered.get(actor).cloned()
    }
    fn bind_power_armor_cells(&mut self, actor: OwnedActor) {
        // Insert the WeakSet mark; restore relies on this via the free
        // function path. Capacity is captured once for writes.
        if !self.bindings.contains(&actor) {
            self.bindings.insert(actor.clone());
            if let Some(e) = self
                .inventory_entries(actor.id())
                .into_iter()
                .find(|e| e.item == MONSTER_POWER_ITEM)
            {
                self.bound_capacity.insert(actor.id().clone(), e.capacity);
            }
        }
    }
    fn is_power_armor_bound(&self, actor: &ActorId) -> bool {
        self.bindings.iter().any(|owned| owned.id() == actor)
    }
    fn read_power_armor_cells(&self, actor: &ActorId) -> i32 {
        self.inventory_count(actor, MONSTER_POWER_ITEM)
    }
    fn write_power_armor_cells(&mut self, actor: OwnedActor, count: i32) {
        let capacity = *self
            .bound_capacity
            .get(actor.id())
            .unwrap_or(&0);
        self.configure_inventory(
            actor,
            InventoryEntry {
                item: MONSTER_POWER_ITEM.to_string(),
                count,
                capacity,
                count_policy: None,
            },
        );
    }
}

/// Free-function wrappers matching the TS names for host wiring.
pub fn monster_power_armor<H: PowerArmorHost>(
    host: &mut H,
    actor: OwnedActor,
    kind: &str,
    cells: i32,
) {
    if !host.has_inventory(actor.id()) {
        host.create_inventory(actor.clone(), Vec::new());
    }
    host.configure_inventory(
        actor.clone(),
        InventoryEntry {
            item: MONSTER_POWER_ITEM.to_string(),
            count: cells,
            capacity: cells,
            count_policy: None,
        },
    );
    let _ = restore_monster_power_armor(host, actor.clone());
    host.set_powered_protection(actor.id().clone(), kind, cells);
}

pub fn restore_monster_power_armor<H: PowerArmorHost>(
    host: &mut H,
    actor: OwnedActor,
) -> Result<(), String> {
    if host.is_power_armor_bound(actor.id()) {
        return Ok(());
    }
    let entry = host
        .inventory_entries(actor.id())
        .into_iter()
        .find(|e| e.item == MONSTER_POWER_ITEM);
    let entry = entry.ok_or_else(|| {
        "Monster power armor is missing its shared inventory cells".to_string()
    })?;
    // Capture capacity as TS does in the write closure.
    host.bind_power_armor_cells(actor.clone());
    // Re-ensure bound capacity is recorded (store does it on first bind).
    let _ = entry;
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-species spawn factories (Q2Foundation registration shape).
// ---------------------------------------------------------------------------

fn definition(
    classname: &'static str,
    kind: &'static str,
    model: &'static str,
    health: f64,
    gib_health: f64,
    mass: f64,
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    initial_move: &'static str,
    has_melee: bool,
    has_ranged: bool,
    blind_fire: bool,
    expansion: Option<&'static str>,
) -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname,
        kind,
        model,
        health,
        gib_health,
        mass,
        bounds_min,
        bounds_max,
        scale: 1.0,
        initial_move,
        has_melee,
        has_ranged,
        blind_fire,
        skin: 0,
        count: 0,
        expansion,
    }
}

/// Rerelease parasite (`base-variants/parasite.ts` spreads the classic
/// `parasiteDefinition`: 175/-50/250, `parasite_move_stand`).
/// `initialize` sets `yawSpeed = 30`, which is monster-state data, not
/// part of the definition row.
pub fn parasite_rerelease_definition() -> Q2MonsterDefinition {
    definition(
        "monster_parasite",
        "parasite",
        "models/monsters/parasite/tris.md2",
        175.0,
        -50.0,
        250.0,
        [-16.0, -16.0, -24.0],
        [16.0, 16.0, 24.0],
        "parasite_move_stand",
        true,
        false,
        false,
        None,
    )
}

/// Boss5 (`missionpacks/monsters/boss5.ts`): 1500/-500/800,
/// `boss5_move_stand`; `initialize` grants shield power armor.
pub fn boss5_definition() -> Q2MonsterDefinition {
    definition(
        "monster_boss5",
        "boss5",
        "models/monsters/boss5/tris.md2",
        1500.0,
        -500.0,
        800.0,
        [-64.0, -64.0, 0.0],
        [64.0, 64.0, 112.0],
        "boss5_move_stand",
        false,
        true,
        false,
        Some("xatrix"),
    )
}

/// Gladb (`missionpacks/monsters/gladb.ts`): 800/-175/350,
/// `gladb_move_stand`; `initialize` grants shield power armor, melee
/// plus plasma barrages with blind fire.
pub fn gladb_definition() -> Q2MonsterDefinition {
    definition(
        "monster_gladb",
        "gladb",
        "models/monsters/gladb/tris.md2",
        800.0,
        -175.0,
        350.0,
        [-32.0, -32.0, -24.0],
        [32.0, 32.0, 64.0],
        "gladb_move_stand",
        true,
        true,
        true,
        Some("xatrix"),
    )
}

/// Gekk (`missionpacks/monsters/gekk.ts`): 125/-30/300,
/// `gekk_move_stand`.
pub fn gekk_definition() -> Q2MonsterDefinition {
    definition(
        "monster_gekk",
        "gekk",
        "models/monsters/gekk/tris.md2",
        125.0,
        -30.0,
        300.0,
        [-24.0, -24.0, -24.0],
        [24.0, 24.0, 24.0],
        "gekk_move_stand",
        true,
        true,
        false,
        Some("xatrix"),
    )
}

/// Stalker (`missionpacks/monsters/stalker.ts`): 250/-50/250,
/// `stalker_move_stand`.
pub fn stalker_definition() -> Q2MonsterDefinition {
    definition(
        "monster_stalker",
        "stalker",
        "models/monsters/stalker/tris.md2",
        250.0,
        -50.0,
        250.0,
        [-28.0, -28.0, -18.0],
        [28.0, 28.0, 18.0],
        "stalker_move_stand",
        true,
        true,
        false,
        Some("rogue"),
    )
}

/// All live species definitions this module supplies. Rerelease
/// editions register the parasite variant plus the missionpack
/// species; classic editions without a missionpack register only the
/// rerelease parasite override data points.
pub fn live_definitions(rerelease: bool) -> Vec<Q2MonsterDefinition> {
    let mut defs = vec![parasite_rerelease_definition()];
    if rerelease {
        defs.extend([
            boss5_definition(),
            gladb_definition(),
            gekk_definition(),
            stalker_definition(),
        ]);
    }
    defs
}

/// Lookup a live definition by classname (`monster_definition`).
pub fn live_definition<'a>(
    defs: &'a [Q2MonsterDefinition],
    classname: &str,
) -> Option<&'a Q2MonsterDefinition> {
    monster_definition(defs, classname)
}

#[cfg(test)]
mod species_live_tests {
    use super::*;

    #[test]
    fn proboscis_offsets() {
        assert_eq!(PROBOSCIS_BREAK.len(), 20);
        assert_eq!(PROBOSCIS_DRAIN_OFFSETS.len(), 13);
        assert_eq!(PROBOSCIS_FRAME_BREAK01, 0);
        assert_eq!(PROBOSCIS_FRAME_DRAIN01, 39);
        assert_eq!(PROBOSCIS_FRAME_DRAIN06, 44);
        assert_eq!(PROBOSCIS_FRAME_DRAIN12, 50);
        assert_eq!(proboscis_start_offset(0), [7.0, 0.0, 7.0]);
        assert_eq!(proboscis_start_offset(19), [0.1, 0.0, -0.5]);
        // Break frames 20-31 have no offset entry and fall back.
        assert_eq!(proboscis_start_offset(20), [8.0, 0.0, 6.0]);
        assert_eq!(proboscis_start_offset(31), [8.0, 0.0, 6.0]);
        assert_eq!(proboscis_start_offset(39), [-1.7, 0.0, 1.2]);
        assert_eq!(proboscis_start_offset(51), [2.1, 0.0, 7.6]);
        // Drain frames 52-56 have no offset entry and fall back.
        assert_eq!(proboscis_start_offset(52), [8.0, 0.0, 6.0]);
        assert_eq!(proboscis_start_offset(56), [8.0, 0.0, 6.0]);
        assert_eq!(proboscis_start_offset(100), [8.0, 0.0, 6.0]);
        assert_eq!(proboscis_start_offset(-1), [8.0, 0.0, 6.0]);
        assert_eq!(PROBOSCIS_CLIP_MASK, 1107296259);
        assert_eq!(PROBOSCIS_SPEED, 1250.0);
    }

    #[test]
    fn proboscis_spawn_specs() {
        let tip = proboscis_tip_spawn();
        assert_eq!(tip.classname, "parasite_proboscis");
        assert_eq!(tip.model, "models/monsters/parasite/tip/tris.md2");
        assert_eq!(tip.clip_mask, 1107296259);
        assert_eq!(tip.speed, 1250.0);
        assert!(tip.projectile);
        assert_eq!(tip.flags, 8);
        assert_eq!(tip.motion, "fly-missile");
        assert_eq!(tip.solid, "box");
        assert_eq!(tip.think, "rerelease.parasite.proboscis_think");
        assert_eq!(tip.touch, "rerelease.parasite.proboscis_touch");
        assert_eq!(tip.die, "rerelease.parasite.proboscis_die");
        assert_eq!(PROBOSCIS_HIT_DAMAGE, 5.0);
        assert_eq!(PROBOSCIS_DRAIN_DAMAGE, 2.0);
        assert_eq!(PROBOSCIS_DRAIN_HEAL, 2.0);
        assert_eq!(PROBOSCIS_DRAIN_INTERVAL, 0.1);
        let segment = proboscis_segment_spawn();
        assert_eq!(segment.classname, "parasite_proboscis_segment");
        assert_eq!(segment.model, "models/monsters/parasite/segment/tris.md2");
        assert_eq!(segment.render_flags, 128);
        assert_eq!(segment.think, "rerelease.parasite.proboscis_segment_draw");
    }

    #[test]
    fn power_armor_bindings() {
        assert_eq!(
            power_armor_for("monster_boss5"),
            Some(MonsterPowerArmor {
                kind: "shield",
                cells: 400
            })
        );
        assert_eq!(
            power_armor_for("monster_gladb"),
            Some(MonsterPowerArmor {
                kind: "shield",
                cells: 400
            })
        );
        assert_eq!(power_armor_for("monster_gekk"), None);
        assert_eq!(power_armor_for("monster_stalker"), None);
        assert_eq!(MONSTER_POWER_ITEM, "q2:monster-power");
    }

    #[test]
    fn power_armor_inventory_binding() {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("power-test");
        let actor1 = owner.owned_actor(owner.actor(1, 0), "prov".to_string());
        let actor2 = owner.owned_actor(owner.actor(2, 0), "prov".to_string());
        let mut store = PowerArmorStore::new();
        // monsterPowerArmor creates inventory, configures cells, binds, sets protection
        store.monster_power_armor(actor1.clone(), "shield", 400);
        assert!(store.has_inventory(actor1.id()));
        assert_eq!(store.inventory_count(actor1.id(), MONSTER_POWER_ITEM), 400);
        assert_eq!(store.read_power_armor_cells(actor1.id()), 400);
        assert!(store.is_power_armor_bound(actor1.id()));
        assert_eq!(store.powered_protection(actor1.id()), Some(("shield".to_string(), 400)));
        // write preserves capacity captured at bind (400)
        store.write_power_armor_cells(actor1.clone(), 250);
        assert_eq!(store.inventory_count(actor1.id(), MONSTER_POWER_ITEM), 250);
        let entries = store.inventory_entries(actor1.id());
        let entry = entries.iter().find(|e| e.item == MONSTER_POWER_ITEM).unwrap();
        assert_eq!(entry.capacity, 400);
        // restore is idempotent (WeakSet guard)
        assert!(store.restore_monster_power_armor(actor1.clone()).is_ok());
        // missing entry is an error with exact TS message
        let mut empty = PowerArmorStore::new();
        let err = empty.restore_monster_power_armor(actor2.clone()).unwrap_err();
        assert_eq!(err, "Monster power armor is missing its shared inventory cells");
        // free-function wrappers behave the same
        let mut host = PowerArmorStore::new();
        monster_power_armor(&mut host, actor2.clone(), "screen", 100);
        assert!(host.is_power_armor_bound(actor2.id()));
        assert!(restore_monster_power_armor(&mut host, actor2.clone()).is_ok());
    }

    #[test]
    fn live_definition_stats() {
        let parasite = parasite_rerelease_definition();
        assert_eq!(parasite.classname, "monster_parasite");
        assert_eq!(parasite.health, 175.0);
        assert_eq!(parasite.gib_health, -50.0);
        assert_eq!(parasite.mass, 250.0);
        assert_eq!(parasite.initial_move, "parasite_move_stand");
        let boss5 = boss5_definition();
        assert_eq!(boss5.health, 1500.0);
        assert_eq!(boss5.bounds_min, [-64.0, -64.0, 0.0]);
        assert_eq!(boss5.bounds_max, [64.0, 64.0, 112.0]);
        let gladb = gladb_definition();
        assert_eq!(gladb.health, 800.0);
        assert_eq!(gladb.bounds_min, [-32.0, -32.0, -24.0]);
        assert_eq!(gladb.bounds_max, [32.0, 32.0, 64.0]);
        let gekk = gekk_definition();
        assert_eq!(gekk.health, 125.0);
        assert_eq!(gekk.bounds_max, [24.0, 24.0, 24.0]);
        let stalker = stalker_definition();
        assert_eq!(stalker.health, 250.0);
        assert_eq!(stalker.bounds_max, [28.0, 28.0, 18.0]);
        let all = live_definitions(true);
        assert!(live_definition(&all, "monster_boss5").is_some());
        assert!(live_definition(&all, "monster_nope").is_none());
        assert_eq!(live_definitions(false).len(), 1);
    }
}
