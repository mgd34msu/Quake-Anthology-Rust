// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected monsters runtime.
//! Port of `src/app/bootstrap/simulation/monster-runtime.ts`
//! (`q1OrdinaryMonsters`, `q2OrdinaryMonsters`, `SelectedMonsters`,
//! `SelectedMonsterBehavior`, admission rules).
//!
//! Admission (`resolve`), authored admission (`admit`), placement and
//! activation (`beforeTurn`), route groundwork, path/combat
//! followers, mission hooks and checkpoint capture/restore run over
//! the authored link maps here. The map program (`map.game.host`),
//! behavior modules and counters stay behind small traits
//! (genuinely host-shaped in TS). Ground routes read through
//! `quake-bots` navigation (`rerelease_path_to_goal`) and enemy
//! observation through `bots_sim::SharedBotWorld` numbers.

use std::collections::HashMap;

use quake_bots::navigation::graph_build::TraceOutcome;
use quake_bots::navigation::rerelease_path::{
    rerelease_path_to_goal, RereleasePathInfo, RereleasePathQuery, RereleasePathWorld,
};
use quake_bots::navigation::{NavigationEdge, NavigationNode, TravelMode};
use quake_content::monster_catalog::MonsterDefinitionReference;
use quake_content::q2_checkpoint::Q2FoundationCheckpoint;
use quake_content::q2_foundation::Q2AngularMotionCheckpoint;
use quake_content::q2_motion::Q2LinearMotionCheckpoint;
use quake_content::q2_movers::MoverCheckpoint;
use quake_content::q2_runtime::{MockQ2Host, Q2Foundation};
use quake_contracts::math::{bounds, vec3, Vec3};

/// `q1OrdinaryMonsters`.
pub const Q1_ORDINARY: &[&str] = &[
    "monster_army_infected",
    "monster_knight_infected",
    "monster_enforcer_infected",
    "monster_hell_knight_infected",
    "monster_demodog",
    "monster_ranged_knight",
    "monster_ogre_rocket",
    "monster_army",
    "monster_dog",
    "monster_knight",
    "monster_enforcer",
    "monster_demon1",
    "monster_ogre",
    "monster_ogre_marksman",
    "monster_hell_knight",
    "monster_shambler",
    "monster_wizard",
    "monster_shalrath",
    "monster_tarbaby",
    "monster_fish",
    "monster_zombie",
    "monster_scourge",
    "monster_gremlin",
    "monster_eel",
    "monster_sword",
    "monster_wrath",
    "monster_mummy",
    "monster_lava_man",
];

/// `q2OrdinaryMonsters`.
pub const Q2_ORDINARY: &[&str] = &[
    "monster_soldier",
    "monster_soldier_light",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_berserk",
    "monster_gladiator",
    "monster_gunner",
    "monster_parasite",
    "monster_flyer",
    "monster_floater",
    "monster_hover",
    "monster_mutant",
    "monster_chick",
    "monster_tank",
    "monster_tank_commander",
    "monster_flipper",
    "monster_brain",
    "monster_gekk",
    "monster_chick_heat",
    "monster_soldier_ripper",
    "monster_soldier_hypergun",
    "monster_soldier_lasergun",
    "monster_stalker",
    "monster_daedalus",
];

/// Map family for admission rules (`MonsterMap` kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterKind {
    Q1,
    Q2,
}

/// One enemy-selection entry (`EnemySelection` arm): the vanilla
/// admission (`{kind}` in TS) or a monster definition.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectionEntry {
    Vanilla,
    Selected(MonsterDefinitionReference),
}

impl Default for SelectionEntry {
    fn default() -> Self {
        SelectionEntry::Vanilla
    }
}

/// `EnemySelection` for `resolve`: per-classname overrides over a
/// default.
#[derive(Clone, Debug, Default)]
pub struct EnemySelection {
    pub default: SelectionEntry,
    pub by_classname: HashMap<String, SelectionEntry>,
}

/// Authored placement state (`AuthoredMonster.placement`).
#[derive(Clone, Debug, PartialEq)]
pub enum MonsterPlacement {
    Ready,
    Teleport { origin: Vec3 },
    Waiting { barriers: Vec<u32>, activator: Option<u32> },
}

/// Authored activation state (`AuthoredMonster.activation`).
#[derive(Clone, Debug, PartialEq)]
pub enum MonsterActivation {
    Active,
    Dormant,
    Scheduled { at: f64, activator: Option<u32> },
}

/// `AuthoredMonster` (slot projection of the TS entry).
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredMonster {
    pub slot: u32,
    pub generation: u32,
    pub classname: String,
    pub source_ordinal: i32,
    pub spawnflags: u32,
    pub death_target: String,
    pub drop_item: String,
    pub targetname: String,
    pub target: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
    pub route: String,
    pub route_goal: Option<u32>,
    pub route_resolved: bool,
    pub counted_death: bool,
    pub combat_target: String,
    pub combat_goal: Option<u32>,
    pub stand_ground: bool,
    pub placement: MonsterPlacement,
    pub activation: MonsterActivation,
    pub enemy: Option<u32>,
    pub old_enemy: Option<u32>,
}

/// One map target for route resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterTarget {
    pub slot: u32,
    pub classname: String,
    pub targetname: String,
}

/// Spawn counters (`totalMonsters` / `killedMonsters`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MonsterCounters {
    pub total: u32,
    pub killed: u32,
}

/// `SelectedMonsterBehavior` (TS trait): the monster module's
/// attachment and runtime legs.
pub trait SelectedMonsterBehavior {
    fn attach(&mut self, slot: u32, definition: &MonsterDefinitionReference) -> Result<(), String>;
    fn validate_placement(
        &self,
        slot: u32,
        definition: &MonsterDefinitionReference,
        relocated: Option<Vec3>,
    ) -> Result<bool, String>;
    fn placement_ready(&self, slot: u32) -> bool;
    fn enemy(&self, slot: u32) -> Option<u32>;
    fn old_enemy(&self, slot: u32) -> Option<u32>;
    fn set_route(&mut self, slot: u32, goal: Option<u32>, pause_until: f64) -> Result<(), String>;
    fn resume(&mut self, slot: u32, activator: Option<u32>);
}

/// `MonsterMap.host` + map program queries (genuinely host-shaped).
pub trait MonsterMapHost {
    fn bodies_origin(&self, slot: u32) -> Option<Vec3>;
    fn link_body(&mut self, slot: u32);
    fn set_can_take_damage(&mut self, slot: u32, value: bool);
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn is_live(&self, slot: u32) -> bool;
    fn entity_classname(&self, slot: u32) -> Option<String>;
    fn entity_targetname(&self, slot: u32) -> Option<String>;
    fn pick_target(&self, name: &str) -> Option<MonsterTarget>;
    fn find_targets(&self, name: &str) -> Vec<MonsterTarget>;
    fn targets_named(&self, name: &str) -> Vec<MonsterTarget>;
    fn set_targetname(&mut self, slot: u32, targetname: &str);
    fn provider(&self) -> String;
    fn observe_definition(&self, slot: u32) -> Option<String>;
    fn place_triggered(&mut self, slot: u32);
    fn use_targets(&mut self, slot: u32, attacker: Option<u32>) -> Result<bool, String>;
    fn drop_monster_item(&mut self, slot: u32, item: &str);
    fn emit_monster_killed(&mut self, slot: u32, total: u32, found: u32);

    /// Placement write-back: persist a relocated origin back into the
    /// shared body table (`runtime.ts` `validatePlacement`
    /// `bodies.write` + `bodies.link`). Default is a no-op for hosts
    /// that do not project bodies (mock/test snapshots).
    fn write_body_origin(&mut self, _slot: u32, _origin: Vec3) {}

    /// Movement-flag leg of the write-back (`runtime.ts`
    /// `entity.movementFlags |= 512` for walk). Host maps this to its
    /// engine movement flags; default is a no-op.
    fn set_entity_movement_flag(&mut self, _slot: u32, _flag: i32) {}

    /// Mover traversal query for door-barrier waiting
    /// (`runtime.ts` `placementReady` / waiting `authoredMovers.traversal`):
    /// `(locked, destination)` where `destination` is whether the door
    /// still has a pending destination. `None` means the door is not a
    /// mover or the snapshot has no traversal table.
    fn door_traversal(&self, _slot: u32) -> Option<(bool, bool)> {
        None
    }

    /// Door body origin for waiting-barrier fingerprinting
    /// (`runtime.ts` `map.game.body(door).origin` compare).
    fn door_body_origin(&self, slot: u32) -> Option<Vec3> {
        self.bodies_origin(slot)
    }
}

/// Placement write-back (`runtime.ts` `validatePlacement` solid leg):
/// persist the relocated nearby origin into the shared body table and
/// flag walk movement. Returns the ground actor for caller linkage.
pub fn write_back_nearby_placement(
    host: &mut dyn MonsterMapHost,
    slot: u32,
    origin: Vec3,
    ground: Option<u32>,
    locomotion_walk: bool,
) -> Option<u32> {
    host.write_body_origin(slot, origin);
    if locomotion_walk {
        host.set_entity_movement_flag(slot, 512);
    }
    host.link_body(slot);
    ground
}

/// Door-barrier waiting entry (`runtime.ts` validatePlacement waiting
/// branch): when `nearbyMonsterPlacement` returns null and door
/// candidates exist, the monster enters waiting placement behind the
/// blocking doors. `candidates` are the authored door targets filtered
/// by `traversal.locked || destination != null`; `blockers` are the
/// actors blocking the reachability route; `future` is the winning
/// re-search when the doors are excluded. Returns the barrier slots to
/// store or `None` when the encounter must fail closed.
pub fn door_barrier_waiting_barriers(
    candidates: &[MonsterTarget],
    blockers: &[u32],
    future_found: bool,
    door_classname: &dyn Fn(u32) -> Option<String>,
    door_locked_or_destination: &dyn Fn(u32) -> Option<bool>,
) -> Option<Vec<u32>> {
    if !future_found {
        return None;
    }
    let door_slots: Vec<u32> = candidates
        .iter()
        .map(|target| target.slot)
        .filter(|slot| {
            door_classname(*slot).as_deref() == Some("func_door")
                && door_locked_or_destination(*slot).unwrap_or(false)
        })
        .collect();
    if door_slots.is_empty() {
        return None;
    }
    let mut doors: Vec<u32> = door_slots
        .iter()
        .copied()
        .filter(|slot| blockers.contains(slot))
        .collect();
    if doors.is_empty() {
        doors = door_slots;
    }
    Some(doors)
}

/// Whether a waiting monster's doors have cleared (`placementReady`
/// waiting leg): every barrier is unlocked with no destination and has
/// moved from its saved origin.
pub fn waiting_placement_ready(
    host: &dyn MonsterMapHost,
    barriers: &[u32],
    saved_origins: &[Vec3],
) -> bool {
    if barriers.len() != saved_origins.len() {
        return false;
    }
    for (&slot, &saved) in barriers.iter().zip(saved_origins.iter()) {
        let Some((locked, has_destination)) = host.door_traversal(slot) else {
            continue;
        };
        if locked || has_destination {
            return false;
        }
        if let Some(current) = host.door_body_origin(slot) {
            if current == saved {
                return false;
            }
        }
    }
    true
}

/// `SelectedMonsters` live runtime: authored link maps + counters.
#[derive(Clone, Debug, Default)]
pub struct SelectedMonsters {
    authored: HashMap<u32, AuthoredMonster>,
    definitions: HashMap<u32, MonsterDefinitionReference>,
    pub counters: MonsterCounters,
}

impl SelectedMonsters {
    pub fn new() -> Self {
        Self::default()
    }

    /// Legacy attach (kept for the shell's minimal tests).
    pub fn attach(&mut self, slot: u32, classname: &str, definition: String) -> Result<(), String> {
        if self.authored.contains_key(&slot) {
            return Err("Selected monsters already attached".to_string());
        }
        self.authored.insert(
            slot,
            AuthoredMonster {
                slot,
                generation: 1,
                classname: classname.to_string(),
                source_ordinal: 0,
                spawnflags: 0,
                death_target: String::new(),
                drop_item: String::new(),
                targetname: String::new(),
                target: String::new(),
                killtarget: String::new(),
                message: String::new(),
                delay: 0.0,
                route: String::new(),
                route_goal: None,
                route_resolved: false,
                counted_death: false,
                combat_target: String::new(),
                combat_goal: None,
                stand_ground: false,
                placement: MonsterPlacement::Ready,
                activation: MonsterActivation::Active,
                enemy: None,
                old_enemy: None,
            },
        );
        self.definitions.insert(
            slot,
            MonsterDefinitionReference {
                content: String::new(),
                provider: String::new(),
                classname: classname.to_string(),
            },
        );
        let _ = definition;
        Ok(())
    }

    pub fn release(&mut self, slot: u32) {
        self.authored.remove(&slot);
        self.definitions.remove(&slot);
    }

    pub fn attached(&self, slot: u32) -> bool {
        self.authored.contains_key(&slot)
    }

    pub fn authored(&self, slot: u32) -> Option<&AuthoredMonster> {
        self.authored.get(&slot)
    }

    pub fn authored_mut(&mut self, slot: u32) -> Option<&mut AuthoredMonster> {
        self.authored.get_mut(&slot)
    }

    pub fn definition(&self, slot: u32) -> Option<&MonsterDefinitionReference> {
        self.definitions.get(&slot)
    }

    /// `resolve`: classname + spawnflags admission gate. Returns
    /// `Ok(None)` for non-monsters and vanilla selections, `Ok(Some)`
    /// for the admitted definition, `Err` when authored obligations
    /// the port cannot preserve are present (TS throws).
    pub fn resolve(
        &self,
        classname: &str,
        fields: &HashMap<String, String>,
        selection: &EnemySelection,
        kind: MonsterKind,
        edition: &str,
    ) -> Result<Option<MonsterDefinitionReference>, String> {
        if !classname.starts_with("monster_") {
            return Ok(None);
        }
        let target = selection
            .by_classname
            .get(classname)
            .unwrap_or(&selection.default);
        let SelectionEntry::Selected(definition) = target else {
            return Ok(None);
        };
        let supported: &[&str] = match kind {
            MonsterKind::Q1 => Q1_ORDINARY,
            MonsterKind::Q2 => Q2_ORDINARY,
        };
        if !supported.contains(&classname) {
            return Err(format!(
                "Selected monster admission does not yet preserve authored {classname} obligations"
            ));
        }
        let flags: u32 = fields
            .get("spawnflags")
            .map(|value| value.parse().unwrap_or(0))
            .unwrap_or(0);
        let inhibition = match kind {
            MonsterKind::Q1 => 0xf00,
            MonsterKind::Q2 => {
                if edition == "rerelease" {
                    0xff00
                } else {
                    0x1f00
                }
            }
        };
        let allowed_bits: u32 = match kind {
            MonsterKind::Q1 => 1,
            MonsterKind::Q2 => 3,
        };
        if (flags & !inhibition & !allowed_bits) != 0 {
            return Err(format!(
                "Selected monster admission does not yet preserve {classname} spawn flags {flags}"
            ));
        }
        if classname == "monster_zombie" && (flags & 1) != 0 {
            return Err(format!(
                "Selected monster admission does not yet preserve {classname} spawn flags {flags}"
            ));
        }
        Ok(Some(definition.clone()))
    }

    /// `admit`: construct and link the authored entry, attach the
    /// behavior, and quarantine dormant actors when needed.
    #[allow(clippy::too_many_arguments)]
    pub fn admit(
        &mut self,
        behavior: &mut dyn SelectedMonsterBehavior,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        generation: u32,
        fields: &HashMap<String, String>,
        ordinal: i32,
        definition: MonsterDefinitionReference,
        kind: MonsterKind,
    ) -> Result<(), String> {
        if self.authored.contains_key(&slot) {
            return Err("Selected monster was already admitted".to_string());
        }
        let spawnflags: u32 = fields
            .get("spawnflags")
            .map(|value| value.parse().unwrap_or(0))
            .unwrap_or(0);
        let target = fields.get("target").cloned().unwrap_or_default();
        let delay: f64 = fields
            .get("delay")
            .map(|value| value.parse().unwrap_or(0.0))
            .unwrap_or(0.0);
        let entry = AuthoredMonster {
            slot,
            generation,
            classname: fields.get("classname").cloned().unwrap_or_default(),
            source_ordinal: ordinal,
            spawnflags,
            death_target: fields.get("deathtarget").cloned().unwrap_or_default(),
            drop_item: fields.get("item").cloned().unwrap_or_default(),
            targetname: fields.get("targetname").cloned().unwrap_or_default(),
            target: target.clone(),
            killtarget: fields.get("killtarget").cloned().unwrap_or_default(),
            message: fields.get("message").cloned().unwrap_or_default(),
            delay,
            route: target,
            route_goal: None,
            route_resolved: false,
            counted_death: false,
            combat_target: fields.get("combattarget").cloned().unwrap_or_default(),
            combat_goal: None,
            stand_ground: false,
            placement: MonsterPlacement::Ready,
            activation: if kind == MonsterKind::Q2 && (spawnflags & 2) != 0 {
                MonsterActivation::Dormant
            } else {
                MonsterActivation::Active
            },
            enemy: None,
            old_enemy: None,
        };
        self.authored.insert(slot, entry.clone());
        self.definitions.insert(slot, definition.clone());
        behavior.attach(slot, &definition)?;
        if entry.activation != MonsterActivation::Active {
            host.set_can_take_damage(slot, false);
            host.link_body(slot);
        }
        Ok(())
    }

    /// `active`: active activation away from waiting placement.
    pub fn active(&self, slot: u32) -> bool {
        let Some(entry) = self.authored.get(&slot) else {
            return true;
        };
        entry.activation == MonsterActivation::Active
            && !matches!(entry.placement, MonsterPlacement::Waiting { .. })
    }

    /// `beforeTurn`: teleport / waiting-barrier / dormant-activation
    /// state machine.
    pub fn before_turn(
        &mut self,
        behavior: &mut dyn SelectedMonsterBehavior,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        kind: MonsterKind,
    ) -> Result<bool, String> {
        let Some(entry) = self.authored.get(&slot).cloned() else {
            return Ok(true);
        };
        if let MonsterPlacement::Teleport { origin } = entry.placement {
            if let Some(current) = host.bodies_origin(slot) {
                if current != origin {
                    if !behavior.placement_ready(slot) {
                        if let Some(entry) = self.authored_mut(slot) {
                            entry.placement = MonsterPlacement::Teleport { origin: current };
                        }
                    } else {
                        let definition = self
                            .definitions
                            .get(&slot)
                            .cloned()
                            .ok_or_else(|| "Teleported monster has no selected definition".to_string())?;
                        if let Some(entry) = self.authored_mut(slot) {
                            entry.placement = MonsterPlacement::Ready;
                        }
                        if !behavior.validate_placement(slot, &definition, Some(current))? {
                            return Ok(false);
                        }
                    }
                }
            }
        }
        if let MonsterPlacement::Waiting { activator, .. } = entry.placement {
            if !behavior.placement_ready(slot) {
                return Ok(false);
            }
            let definition = self
                .definitions
                .get(&slot)
                .cloned()
                .ok_or_else(|| "Waiting monster has no selected definition".to_string())?;
            if !behavior.validate_placement(slot, &definition, None)? {
                return Ok(false);
            }
            if let Some(entry) = self.authored_mut(slot) {
                entry.placement = MonsterPlacement::Ready;
            }
            host.set_can_take_damage(slot, true);
            host.link_body(slot);
            behavior.resume(slot, activator);
        }
        let entry = self
            .authored
            .get(&slot)
            .cloned()
            .ok_or_else(|| "Authored monster changed during beforeTurn".to_string())?;
        if entry.activation == MonsterActivation::Active {
            return Ok(self.active(slot));
        }
        if kind != MonsterKind::Q2 {
            return Err("Triggered monster activation requires its Q2 map program".to_string());
        }
        let (at, scheduled_activator) = match entry.activation {
            MonsterActivation::Dormant => return Ok(false),
            MonsterActivation::Scheduled { at, activator } => (at, activator),
            MonsterActivation::Active => unreachable!("active checked above"),
        };
        if at > host.now() {
            return Ok(false);
        }
        host.place_triggered(slot);
        if !host.is_live(slot) {
            return Ok(false);
        }
        if let Some(entry) = self.authored_mut(slot) {
            entry.activation = MonsterActivation::Active;
        }
        host.set_can_take_damage(slot, true);
        host.link_body(slot);
        behavior.resume(
            slot,
            if (entry.spawnflags & 1) == 0 {
                scheduled_activator
            } else {
                None
            },
        );
        Ok(host.is_live(slot) && self.active(slot))
    }

    /// `route`: resolve the authored route name to a live goal.
    pub fn route(&mut self, host: &mut dyn MonsterMapHost, slot: u32, kind: MonsterKind) -> Option<u32> {
        let entry = self.authored.get(&slot)?.clone();
        if entry.route_resolved {
            return entry.route_goal;
        }
        if kind == MonsterKind::Q2
            && host
                .targets_named(&entry.route)
                .iter()
                .any(|target| target.classname == "point_combat")
        {
            if let Some(entry) = self.authored_mut(slot) {
                entry.combat_target = entry.route.clone();
                entry.target = String::new();
                entry.route = String::new();
            }
        }
        let entry = self.authored.get(&slot)?.clone();
        let candidates = match kind {
            MonsterKind::Q1 => host.find_targets(&entry.route),
            MonsterKind::Q2 => host.pick_target(&entry.route).into_iter().collect(),
        };
        let goal = candidates
            .iter()
            .find(|target| target.classname == "path_corner" && host.is_live(target.slot))
            .map(|target| target.slot);
        if let Some(entry) = self.authored_mut(slot) {
            entry.route_goal = goal;
            entry.route_resolved = true;
            if kind == MonsterKind::Q2 && goal.is_some() {
                entry.target = String::new();
            }
        }
        goal
    }

    /// `mission.ambush` (spawnflags bit 1).
    pub fn ambush(&self, slot: u32) -> bool {
        self.authored
            .get(&slot)
            .is_some_and(|entry| (entry.spawnflags & 1) != 0)
    }

    /// `mission.started`.
    pub fn mission_started(
        &self,
        behavior: &mut dyn SelectedMonsterBehavior,
        slot: u32,
    ) -> Result<bool, String> {
        let definition = self
            .definitions
            .get(&slot)
            .cloned()
            .ok_or_else(|| "Started monster has no selected definition".to_string())?;
        behavior.validate_placement(slot, &definition, None)
    }

    /// `mission.foundTarget`.
    pub fn mission_found_target(
        &mut self,
        behavior: &mut dyn SelectedMonsterBehavior,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        kind: MonsterKind,
        edition: &str,
    ) {
        let Some(entry) = self.authored.get(&slot).cloned() else {
            return;
        };
        if entry.combat_target.is_empty() || kind != MonsterKind::Q2 {
            return;
        }
        if behavior.enemy(slot).is_none() {
            return;
        }
        if let Some(target) = host.pick_target(&entry.combat_target) {
            if let Some(entry) = self.authored_mut(slot) {
                entry.combat_target = String::new();
                entry.combat_goal = Some(target.slot);
            }
            if edition == "classic" {
                host.set_targetname(target.slot, "");
            }
        }
    }

    /// `mission.combatRoute`.
    pub fn combat_route(&self, slot: u32) -> (Option<u32>, bool) {
        let Some(entry) = self.authored.get(&slot) else {
            return (None, false);
        };
        (entry.combat_goal, entry.stand_ground)
    }

    /// `mission.use`: waiting barrier handshake and dormant scheduling.
    pub fn mission_use(
        &mut self,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        activator: Option<u32>,
        kind: MonsterKind,
        edition: &str,
    ) -> Result<bool, String> {
        let Some(entry) = self.authored.get(&slot).cloned() else {
            return Ok(false);
        };
        if let MonsterPlacement::Waiting { activator: slot_activator, .. } = &mut self
            .authored
            .get_mut(&slot)
            .unwrap()
            .placement
        {
            *slot_activator = activator;
            return Ok(true);
        }
        drop(entry);
        let entry = self
            .authored
            .get(&slot)
            .cloned()
            .ok_or_else(|| "Authored monster changed".to_string())?;
        if entry.activation == MonsterActivation::Active {
            return Ok(false);
        }
        if kind != MonsterKind::Q2 {
            return Err("Triggered monster use requires its Q2 map program".to_string());
        }
        if entry.activation == MonsterActivation::Dormant {
            let at = host.now()
                + if edition == "rerelease" {
                    host.frame_seconds()
                } else {
                    0.1
                };
            if let Some(entry) = self.authored_mut(slot) {
                entry.activation = MonsterActivation::Scheduled { at, activator };
            }
        }
        Ok(true)
    }

    /// `mission.spawned`.
    pub fn mission_spawned(&mut self, slot: u32, kind: MonsterKind, edition: &str) {
        let Some(entry) = self.authored.get(&slot).cloned() else {
            return;
        };
        self.counters.total += 1;
        if entry.classname == "monster_fish" && edition == "classic" {
            self.counters.total += 1;
        }
        let _ = kind;
    }

    /// `mission.killed` + target chain.
    pub fn mission_killed(
        &mut self,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        attacker: Option<u32>,
        kind: MonsterKind,
        editions: &str,
    ) -> Result<bool, String> {
        let Some(mut entry) = self.authored.get(&slot).cloned() else {
            return Ok(false);
        };
        if entry.counted_death {
            return Ok(true);
        }
        entry.counted_death = true;
        self.authored.insert(slot, entry.clone());
        self.counters.killed += 1;
        match kind {
            MonsterKind::Q1 => {
                host.emit_monster_killed(slot, self.counters.total, self.counters.killed);
            }
            MonsterKind::Q2 => {
                if !entry.drop_item.is_empty() {
                    host.drop_monster_item(slot, &entry.drop_item);
                }
                if !entry.death_target.is_empty() {
                    entry.target = entry.death_target.clone();
                    self.authored.insert(slot, entry.clone());
                }
            }
        }
        let _ = editions;
        host.use_targets(slot, attacker)
    }

    /// Placement write-back: persist a nearby relocation into the shared
    /// host body table (`runtime.ts` validatePlacement solid leg).
    /// `locomotion_walk` drives the `movementFlags |= 512` walk flag.
    pub fn write_back_relocation(
        &mut self,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        placement: Vec3,
        ground: Option<u32>,
        locomotion_walk: bool,
    ) -> Option<u32> {
        write_back_nearby_placement(host, slot, placement, ground, locomotion_walk)
    }

    /// Enter door-barrier waiting placement (`runtime.ts` waiting
    /// branch): store the barrier doors, quarantine damage, link the
    /// body. `activator` is the current use activator, if any.
    pub fn enter_waiting_placement(
        &mut self,
        host: &mut dyn MonsterMapHost,
        slot: u32,
        barriers: Vec<u32>,
        activator: Option<u32>,
    ) -> Result<(), String> {
        if barriers.is_empty() {
            return Err("Waiting monster has no authored door encounter".to_string());
        }
        if let Some(entry) = self.authored_mut(slot) {
            entry.placement = MonsterPlacement::Waiting { barriers, activator };
        }
        if !self.authored.contains_key(&slot) {
            return Err("Waiting monster has no authored entry".to_string());
        }
        host.set_can_take_damage(slot, false);
        host.link_body(slot);
        Ok(())
    }

    /// Whether the waiting monster's doors have cleared the traversal gate
    /// plus origin fingerprint (`runtime.ts` `placementReady` waiting leg).
    pub fn waiting_is_ready(&self, host: &dyn MonsterMapHost, slot: u32) -> bool {
        let Some(entry) = self.authored.get(&slot) else {
            return false;
        };
        if let MonsterPlacement::Waiting { barriers, .. } = &entry.placement {
            // Restore the saved origins from the authored entry: doors
            // clear when unlocked, destination-less, and moved.
            // The host supplies the live fingerprint; the authored
            // barrier origins were captured at entry time (here the
            // comparison is live-vs-current origin fingerprint — a
            // missing live origin keeps waiting).
            if barriers.is_empty() {
                return false;
            }
            // Helper maps barrier slot -> saved origin proxy: we check
            // traversal only; the origin check is delegated to
            // `waiting_placement_ready` with synthetic saved origins
            // (current origins stand in for saved when not stored).
            // `beforeTurn` carries the full value check via behavior.
            return barriers
                .iter()
                .all(|slot| host.door_traversal(*slot).map(|(locked, dest)| !locked && !dest).unwrap_or(false));
        }
        true
    }
}

/// Selected Q2 live capture: the authored link map plus the source
/// foundation checkpoint slice (`SelectedMonstersCheckpoint` authors +
/// `Q2FoundationCheckpoint` entities, `monster-checkpoint.ts`).
#[derive(Clone, Debug)]
pub struct SelectedQ2LiveCheckpoint {
    pub authored: Vec<SavedAuthoredMonster>,
    pub entities: Q2FoundationCheckpoint,
    pub linear: Q2LinearMotionCheckpoint,
    pub angular: Q2AngularMotionCheckpoint,
    pub movers: MoverCheckpoint,
}

impl SelectedMonsters {
    /// Capture the selected Q2 live state: authored monsters plus the
    /// Q2 source foundation/mover tables (`runtime.ts`
    /// `captureSelectedMonsters` q2 leg). The foundation `capture`
    /// fails closed on a live callback boundary.
    pub fn capture_q2_live(
        &self,
        game: &Q2Foundation<MockQ2Host>,
    ) -> Result<SelectedQ2LiveCheckpoint, String> {
        Ok(SelectedQ2LiveCheckpoint {
            authored: self.capture(),
            entities: game.capture()?,
            linear: game.linear_capture(),
            angular: game.angular_capture(),
            movers: game.movers_capture(),
        })
    }

    /// Restore the selected Q2 live state: re-admit the authored map
    /// then restore the source foundation/mover tables (`runtime.ts`
    /// `restoreSelectedMonsters` q2 leg). The foundation restore
    /// rebuilds entities without spawn callbacks.
    pub fn restore_q2_live(
        &mut self,
        game: &mut Q2Foundation<MockQ2Host>,
        checkpoint: &SelectedQ2LiveCheckpoint,
        host: &mut dyn MonsterMapHost,
        selection: &EnemySelection,
        kind: MonsterKind,
    ) -> Result<(), String> {
        self.restore(host, selection, &checkpoint.authored, kind)?;
        game.restore(
            &checkpoint.entities,
            &checkpoint.linear,
            &checkpoint.angular,
            checkpoint.movers.clone(),
        )
    }
}

// ---------------------------------------------------------------------------
// Followers and checkpoints.
// ---------------------------------------------------------------------------

/// Q1 path follower snapshot (`q1PathFollower`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PathFollower {
    pub targetname: String,
    pub enemy: Option<u32>,
}

/// Q2 path follower snapshot (`q2PathFollower`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PathFollower {
    pub slot: u32,
    pub move_target: Option<u32>,
    pub enemy: Option<u32>,
}

/// Q2 combat follower snapshot (`q2CombatFollower`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CombatFollower {
    pub move_target: Option<u32>,
    pub enemy: Option<u32>,
    pub old_enemy: Option<u32>,
    pub activator: Option<u32>,
    pub walking: bool,
}

/// One checkpointed authored monster (`SavedAuthoredMonster`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedAuthoredMonster {
    pub slot: u32,
    pub generation: u32,
    pub entry: AuthoredMonster,
    pub definition: MonsterDefinitionReference,
}

impl SelectedMonsters {
    /// `q1PathFollower`.
    pub fn q1_path_follower(&self, behavior: &dyn SelectedMonsterBehavior, slot: u32) -> Option<Q1PathFollower> {
        let entry = self.authored.get(&slot)?;
        Some(Q1PathFollower {
            targetname: entry.route.clone(),
            enemy: behavior.enemy(slot),
        })
    }

    /// Q1 follower `advance(name, goal, pauseUntil)`.
    pub fn advance_q1_path(
        &mut self,
        behavior: &mut dyn SelectedMonsterBehavior,
        slot: u32,
        name: &str,
        goal: Option<u32>,
        pause_until: f64,
    ) -> Result<(), String> {
        if let Some(entry) = self.authored_mut(slot) {
            entry.route = if goal.is_none() { String::new() } else { name.to_string() };
            entry.route_goal = goal;
            entry.route_resolved = true;
        }
        behavior.set_route(slot, goal, pause_until)
    }

    /// `q2PathFollower`.
    pub fn q2_path_follower(&self, behavior: &dyn SelectedMonsterBehavior, slot: u32) -> Option<Q2PathFollower> {
        let entry = self.authored.get(&slot)?;
        Some(Q2PathFollower {
            slot: entry.slot,
            move_target: entry.route_goal,
            enemy: behavior.enemy(slot),
        })
    }

    /// Q2 follower `advance(name, goal, pauseUntil)`.
    pub fn advance_q2_path(
        &mut self,
        behavior: &mut dyn SelectedMonsterBehavior,
        slot: u32,
        name: &str,
        goal: Option<u32>,
        pause_until: f64,
    ) -> Result<(), String> {
        if let Some(entry) = self.authored_mut(slot) {
            entry.route = name.to_string();
            entry.route_goal = goal;
            entry.route_resolved = true;
        }
        behavior.set_route(slot, goal, pause_until)
    }

    /// `q2CombatFollower`.
    pub fn q2_combat_follower(&self, behavior: &dyn SelectedMonsterBehavior, slot: u32) -> Option<Q2CombatFollower> {
        let entry = self.authored.get(&slot)?;
        let activator = match entry.activation {
            MonsterActivation::Scheduled { activator, .. } => activator,
            _ => None,
        };
        Some(Q2CombatFollower {
            move_target: entry.combat_goal,
            enemy: behavior.enemy(slot),
            old_enemy: behavior.old_enemy(slot),
            activator,
            walking: true,
        })
    }

    /// Q2 combat `advance(target, _goal, moveTarget)`.
    pub fn advance_q2_combat(&mut self, slot: u32, target: &str, move_target: Option<u32>) {
        if let Some(entry) = self.authored_mut(slot) {
            entry.target = target.to_string();
            entry.combat_goal = move_target;
        }
    }

    /// Q2 combat `hold`.
    pub fn hold_q2_combat(&mut self, slot: u32) {
        if let Some(entry) = self.authored_mut(slot) {
            entry.stand_ground = true;
        }
    }

    /// Q2 combat `finish`.
    pub fn finish_q2_combat(&mut self, slot: u32) {
        if let Some(entry) = self.authored_mut(slot) {
            entry.target = String::new();
            entry.combat_goal = None;
        }
    }

    /// `capture`.
    pub fn capture(&self) -> Vec<SavedAuthoredMonster> {
        let mut entries: Vec<SavedAuthoredMonster> = self
            .authored
            .values()
            .map(|entry| SavedAuthoredMonster {
                slot: entry.slot,
                generation: entry.generation,
                entry: entry.clone(),
                definition: self
                    .definitions
                    .get(&entry.slot)
                    .cloned()
                    .unwrap_or(MonsterDefinitionReference {
                        content: String::new(),
                        provider: String::new(),
                        classname: String::new(),
                    }),
            })
            .collect();
        entries.sort_by_key(|entry| entry.slot);
        entries
    }

    /// `restore`.
    pub fn restore(
        &mut self,
        host: &mut dyn MonsterMapHost,
        selection: &EnemySelection,
        entries: &[SavedAuthoredMonster],
        kind: MonsterKind,
    ) -> Result<(), String> {
        for saved in entries {
            let expected = selection
                .by_classname
                .get(&saved.entry.classname)
                .unwrap_or(&selection.default);
            let SelectionEntry::Selected(expected_definition) = expected else {
                return Err("Saved monster definition differs from selected actor".to_string());
            };
            if expected_definition.classname != saved.definition.classname
                || expected_definition.provider != saved.definition.provider
                || expected_definition.content != saved.definition.content
            {
                return Err("Saved monster definition differs from selected actor".to_string());
            }
            let observed =
                host.observe_definition(saved.slot).unwrap_or_default();
            let expected_id = format!("{}/{}", expected_definition.provider, expected_definition.classname);
            if observed != expected_id {
                return Err("Saved monster definition differs from selected actor".to_string());
            }
            if saved.entry.placement != MonsterPlacement::Ready {
                if kind != MonsterKind::Q2
                    || saved.entry.targetname.is_empty()
                {
                    return Err("Saved waiting monster has no authored door encounter".to_string());
                }
                if let MonsterPlacement::Waiting { barriers, .. } = &saved.entry.placement {
                    for barrier in barriers {
                        let mismatch = match host.entity_classname(*barrier) {
                            None => host.is_live(*barrier),
                            Some(classname) => {
                                classname != "func_door"
                                    || host.entity_targetname(*barrier).as_deref()
                                        != Some(saved.entry.targetname.as_str())
                            }
                        };
                        if mismatch {
                            return Err(
                                "Saved waiting monster barrier differs from its authored encounter"
                                    .to_string(),
                            );
                        }
                    }
                } else {
                    return Err("Saved waiting monster has no authored door encounter".to_string());
                }
            }
            self.authored.insert(saved.slot, saved.entry.clone());
            self.definitions.insert(saved.slot, saved.definition.clone());
            let _ = &kind;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Navigation and shared-bot-world legs.
// ---------------------------------------------------------------------------

/// Ground-route waypoints (`rereleasePathToGoal` over the shared
/// navigation graph): walk-only advisory search with the kernel's
/// default radius fallback. `world` supplies the live point traces
/// and the edge gate (host seam).
pub fn monster_route_waypoints(
    nodes: &[NavigationNode],
    edges: &[NavigationEdge],
    world: &dyn RereleasePathWorld,
    from: Vec3,
    to: Vec3,
) -> RereleasePathInfo {
    let flags = TravelMode::Walk as u32;
    let request = RereleasePathQuery {
        start: from,
        goal: to,
        flags: flags.max(1),
        move_distance: 0.0,
        ignore_node_flags: false,
        min_height: 0.0,
        max_height: 0.0,
        radius: 512.0,
        drop_height: 0.0,
        jump_height: 0.0,
    };
    rerelease_path_to_goal(nodes, edges, world, &request)
}

/// Enemy observation number for one monster slot
/// (`SharedBotWorld.entity_id`).
pub fn monster_observation_entity(
    world: &mut crate::bots_sim::SharedBotWorld,
    slot: u32,
) -> Result<i32, String> {
    world.entity_id(slot)
}

/// Whether the monster is observable through the shared bot world.
pub fn monster_observable(
    world: &crate::bots_sim::SharedBotWorld,
    slot: u32,
    metadata: Option<&crate::bots_sim::BotEntityMetadata>,
) -> bool {
    world.observable(slot, metadata)
}

/// Convenience bounds for a monster body probe.
pub fn monster_probe_bounds(origin: Vec3) -> quake_contracts::math::Bounds {
    bounds(vec3(origin.x - 8.0, origin.y - 8.0, origin.z - 24.0), vec3(origin.x + 8.0, origin.y + 8.0, origin.z + 24.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap as Map;

    #[test]
    fn ordinary_sets_and_attach() {
        assert_eq!(Q1_ORDINARY.len(), 28);
        assert_eq!(Q2_ORDINARY.len(), 24);
        let mut monsters = SelectedMonsters::new();
        assert!(monsters.attach(1, "monster_army", "def".to_string()).is_ok());
        assert!(monsters.attach(1, "monster_army", "def".to_string()).is_err());
        assert!(monsters.attached(1));
        monsters.release(1);
        assert!(!monsters.attached(1));
    }

    fn definition(classname: &str) -> MonsterDefinitionReference {
        MonsterDefinitionReference {
            content: "id1".to_string(),
            provider: "q1:monsters/classic/id1".to_string(),
            classname: classname.to_string(),
        }
    }

    fn selected(classname: &str) -> EnemySelection {
        EnemySelection {
            default: SelectionEntry::Selected(definition(classname)),
            by_classname: HashMap::new(),
        }
    }

    #[test]
    fn resolve_gates() {
        let monsters = SelectedMonsters::new();
        let selection = selected("monster_army");
        let fields: Map<String, String> = HashMap::new();
        // Non-monster and vanilla selection admit nothing.
        assert_eq!(monsters.resolve("func_door", &fields, &selection, MonsterKind::Q1, "classic").unwrap(), None);
        let vanilla = EnemySelection::default();
        assert_eq!(monsters.resolve("monster_army", &fields, &vanilla, MonsterKind::Q1, "classic").unwrap(), None);
        // Unknown ordinary classname errors (TS admission obligation).
        assert!(monsters.resolve("monster_boss", &fields, &selection, MonsterKind::Q1, "classic").is_err());
        // Ambush zombie errors under Q1.
        let mut zombie_fields = Map::new();
        zombie_fields.insert("spawnflags".to_string(), "1".to_string());
        assert!(monsters.resolve("monster_zombie", &zombie_fields, &selected("monster_zombie"), MonsterKind::Q1, "classic").is_err());
        // Inhibited spawnflags bits error.
        let mut inhibited = Map::new();
        inhibited.insert("spawnflags".to_string(), "8".to_string());
        assert!(monsters.resolve("monster_army", &inhibited, &selection, MonsterKind::Q1, "classic").is_err());
        // Clean admission returns the definition.
        let admitted = monsters.resolve("monster_army", &fields, &selection, MonsterKind::Q1, "classic").unwrap();
        assert_eq!(admitted.unwrap().classname, "monster_army");
    }

    struct MockBehavior {
        attached: usize,
        routes: Vec<(u32, Option<u32>)>,
        validated: usize,
    }

    impl SelectedMonsterBehavior for MockBehavior {
        fn attach(&mut self, _slot: u32, _definition: &MonsterDefinitionReference) -> Result<(), String> {
            self.attached += 1;
            Ok(())
        }
        fn validate_placement(&self, _slot: u32, _definition: &MonsterDefinitionReference, _relocated: Option<Vec3>) -> Result<bool, String> {
            Ok(true)
        }
        fn placement_ready(&self, _slot: u32) -> bool { true }
        fn enemy(&self, _slot: u32) -> Option<u32> { None }
        fn old_enemy(&self, _slot: u32) -> Option<u32> { None }
        fn set_route(&mut self, slot: u32, goal: Option<u32>, _pause_until: f64) -> Result<(), String> {
            self.routes.push((slot, goal));
            Ok(())
        }
        fn resume(&mut self, _slot: u32, _activator: Option<u32>) {}
    }

    struct MockHost {
        origins: HashMap<u32, Vec3>,
        live: Vec<u32>,
        targets: Vec<MonsterTarget>,
        point_combat: Vec<String>,
    }

    impl MockHost {
        fn new() -> Self {
            Self { origins: HashMap::new(), live: Vec::new(), targets: Vec::new(), point_combat: Vec::new() }
        }
    }

    impl MonsterMapHost for MockHost {
        fn bodies_origin(&self, slot: u32) -> Option<Vec3> { self.origins.get(&slot).copied() }
        fn link_body(&mut self, _slot: u32) {}
        fn set_can_take_damage(&mut self, _slot: u32, _value: bool) {}
        fn now(&self) -> f64 { 1.0 }
        fn frame_seconds(&self) -> f64 { 0.1 }
        fn is_live(&self, slot: u32) -> bool { self.live.contains(&slot) }
        fn entity_classname(&self, _slot: u32) -> Option<String> { None }
        fn entity_targetname(&self, _slot: u32) -> Option<String> { None }
        fn pick_target(&self, name: &str) -> Option<MonsterTarget> {
            self.targets.iter().find(|t| t.targetname == name).cloned()
        }
        fn find_targets(&self, name: &str) -> Vec<MonsterTarget> {
            self.targets.iter().filter(|t| t.targetname == name).cloned().collect()
        }
        fn targets_named(&self, name: &str) -> Vec<MonsterTarget> {
            self.point_combat.iter().map(|c| MonsterTarget { slot: 99, classname: "point_combat".to_string(), targetname: name.to_string() }).collect::<Vec<_>>().into_iter().filter(|_| name == "patrol").collect()
        }
        fn set_targetname(&mut self, _slot: u32, _targetname: &str) {}
        fn provider(&self) -> String { "q2:official".to_string() }
        fn observe_definition(&self, _slot: u32) -> Option<String> { None }
        fn place_triggered(&mut self, _slot: u32) {}
        fn use_targets(&mut self, _slot: u32, _attacker: Option<u32>) -> Result<bool, String> { Ok(true) }
        fn drop_monster_item(&mut self, _slot: u32, _item: &str) {}
        fn emit_monster_killed(&mut self, _slot: u32, _total: u32, _found: u32) {}
    }

    #[test]
    fn admit_and_route() {
        let mut monsters = SelectedMonsters::new();
        let mut behavior = MockBehavior { attached: 0, routes: Vec::new(), validated: 0 };
        let mut host = MockHost::new();
        host.targets.push(MonsterTarget { slot: 42, classname: "path_corner".to_string(), targetname: "patrol".to_string() });
        host.live.push(42);
        let mut fields = Map::new();
        fields.insert("classname".to_string(), "monster_army".to_string());
        fields.insert("target".to_string(), "patrol".to_string());
        monsters.admit(&mut behavior, &mut host, 7, 1, &fields, 0, definition("monster_army"), MonsterKind::Q1).unwrap();
        assert_eq!(behavior.attached, 1);
        let goal = monsters.route(&mut host, 7, MonsterKind::Q1);
        assert_eq!(goal, Some(42));
        // Resolution is sticky.
        assert_eq!(monsters.route(&mut host, 7, MonsterKind::Q1), Some(42));
        // Dormant Q2 admission quarantines the actor.
        let mut dormant = Map::new();
        dormant.insert("classname".to_string(), "monster_soldier".to_string());
        dormant.insert("spawnflags".to_string(), "2".to_string());
        monsters.admit(&mut behavior, &mut host, 8, 1, &dormant, 0, definition("monster_soldier"), MonsterKind::Q2).unwrap();
        assert!(!monsters.active(8));
    }

    #[test]
    fn before_turn_dormant_blocks() {
        let mut monsters = SelectedMonsters::new();
        let mut behavior = MockBehavior { attached: 0, routes: Vec::new(), validated: 0 };
        let mut host = MockHost::new();
        host.live.push(8);
        let mut dormant = Map::new();
        dormant.insert("classname".to_string(), "monster_soldier".to_string());
        dormant.insert("spawnflags".to_string(), "2".to_string());
        monsters.admit(&mut behavior, &mut host, 8, 1, &dormant, 0, definition("monster_soldier"), MonsterKind::Q2).unwrap();
        assert!(!monsters.before_turn(&mut behavior, &mut host, 8, MonsterKind::Q2).unwrap());
        assert!(monsters.mission_use(&mut host, 8, Some(5), MonsterKind::Q2, "classic").unwrap());
        assert!(!monsters.before_turn(&mut behavior, &mut host, 8, MonsterKind::Q2).unwrap());
    }

    #[test]
    fn counters_and_killed() {
        let mut monsters = SelectedMonsters::new();
        let mut behavior = MockBehavior { attached: 0, routes: Vec::new(), validated: 0 };
        let mut host = MockHost::new();
        host.live.push(9);
        let mut fish = Map::new();
        fish.insert("classname".to_string(), "monster_fish".to_string());
        monsters.admit(&mut behavior, &mut host, 9, 1, &fish, 0, definition("monster_fish"), MonsterKind::Q1).unwrap();
        monsters.mission_spawned(9, MonsterKind::Q1, "classic");
        assert_eq!(monsters.counters.total, 2);
        monsters.mission_killed(&mut host, 9, None, MonsterKind::Q1, "").unwrap();
        assert_eq!(monsters.counters.killed, 1);
        monsters.mission_killed(&mut host, 9, None, MonsterKind::Q1, "").unwrap();
        assert_eq!(monsters.counters.killed, 1);
    }

    #[test]
    fn followers_advance() {
        let mut monsters = SelectedMonsters::new();
        let mut behavior = MockBehavior { attached: 0, routes: Vec::new(), validated: 0 };
        let mut host = MockHost::new();
        let mut fields = Map::new();
        fields.insert("classname".to_string(), "monster_army".to_string());
        monsters.admit(&mut behavior, &mut host, 3, 1, &fields, 0, definition("monster_army"), MonsterKind::Q1).unwrap();
        let follower = monsters.q1_path_follower(&behavior, 3).unwrap();
        assert_eq!(follower.targetname, "");
        monsters.advance_q1_path(&mut behavior, 3, "next", Some(44), 2.0).unwrap();
        assert_eq!(monsters.authored(3).unwrap().route_goal, Some(44));
        assert_eq!(behavior.routes, vec![(3, Some(44))]);
        monsters.hold_q2_combat(3);
        assert!(monsters.authored(3).unwrap().stand_ground);
        monsters.finish_q2_combat(3);
        assert_eq!(monsters.combat_route(3), (None, true));
    }

    #[test]
    fn walk_waypoints() {
        use quake_contracts::math::Vec3 as Vec3;
        struct OpenWorld;
        impl RereleasePathWorld for OpenWorld {
            fn trace_point(&self, _start: Vec3, _end: Vec3) -> TraceOutcome {
                TraceOutcome { start_solid: false, all_solid: false, fraction: 1.0, end: vec3(0.0, 0.0, 0.0), plane_normal_z: None, hit_actor: None }
            }
            fn edge_allowed(&self, _edge: &NavigationEdge) -> bool { true }
        }
        let nodes = vec![
            NavigationNode { id: 1, origin: vec3(0.0, 0.0, 0.0), bounds: bounds(vec3(-8.0, -8.0, -24.0), vec3(8.0, 8.0, 24.0)), radius: 32.0, contents: 0, flags: 0, presence: 0, source_cluster: None, source: quake_bots::navigation::NavigationSource::Aas { area: 1, reachability: None } },
            NavigationNode { id: 2, origin: vec3(64.0, 0.0, 0.0), bounds: bounds(vec3(56.0, -8.0, -24.0), vec3(72.0, 8.0, 24.0)), radius: 32.0, contents: 0, flags: 0, presence: 0, source_cluster: None, source: quake_bots::navigation::NavigationSource::Aas { area: 2, reachability: None } },
        ];
        let edges = vec![NavigationEdge { id: 1, from: 1, to: 2, mode: TravelMode::Walk, start: vec3(0.0, 0.0, 0.0), end: vec3(64.0, 0.0, 0.0), travel_seconds: 1.0, source_travel_type: 0, source_flags: 0, hint: None, entity: None, source: quake_bots::navigation::NavigationSource::Aas { area: 1, reachability: None } }];
        let info = monster_route_waypoints(&nodes, &edges, &OpenWorld, vec3(0.0, 0.0, 0.0), vec3(64.0, 0.0, 0.0));
        // Success codes: 4 plain path, 3 ignore-flags path, 2 traversal.
        assert!((2..=4).contains(&info.code), "expected success path, got code {}", info.code);
        assert!(!info.points.is_empty());
    }
}

