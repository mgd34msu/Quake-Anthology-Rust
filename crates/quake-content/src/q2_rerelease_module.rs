// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease module assembly. Port of
//! `src/content/q2/rerelease/index.ts` (`createQ2RereleaseModule`,
//! `Q2RereleaseModule` construction: triggers/q64/lights/goals
//! composition, special items, pickup policy, spawn order, callbacks
//! merge) and `src/content/q2/rerelease/monsters/index.ts`
//! (`registerQ2RereleaseOrdinaryMonsters`,
//! `registerQ2RereleaseMonsters`) over the already-ported species
//! tables (`q2_rerelease_species`) and frame tables
//! (`q2_rerelease_frames`). The live player/goal/trigger authorities
//! are host-owned; this module implements the complete in-crate
//! definition assembly and spawn dispatch against minimal traits.

use crate::q2_rerelease_frames::rerelease_move;
use crate::q2_rerelease_species::{species, Species};

/// Minimal spawn-module trait (`Q2SpawnModule` analogue for rerelease).
pub trait SpawnModule {
    fn spawn_definition(&self, classname: &str) -> Option<&'static Species>;
    fn spawn_order(&self, classname: &str) -> SpawnOrder;
}

/// Rerelease spawn order (`Q2RereleaseModule::spawn`): tank stand,
/// then actor targets, then the base monster definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnOrder {
    TankStand,
    ActorTarget,
    Base,
}

/// Module composition flags (`Q2RereleaseModule` sub-modules present).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleComposition {
    pub triggers: bool,
    pub q64: bool,
    pub lights: bool,
    pub goals: bool,
}

/// Sub-modules always composed by `createQ2RereleaseModule`.
pub const COMPOSITION: ModuleComposition = ModuleComposition { triggers: true, q64: true, lights: true, goals: true };

/// Ordinary monster classnames (`ordinaryDefinitions`, 9).
pub const ORDINARY_CLASSNAMES: &[&str] = &[
    "monster_berserk",
    "monster_gunner",
    "monster_flipper",
    "monster_floater",
    "monster_hover",
    "monster_flyer",
    "monster_mutant",
    "monster_parasite",
    "monster_brain",
];

/// Full monster classnames (`registerQ2RereleaseMonsters`), in TS order.
/// `monster_tank_stand` / `target_actor` are spawn modules, not species.
pub const FULL_CLASSNAMES: &[&str] = &[
    "monster_arachnid",
    "monster_berserk",
    "monster_guardian",
    "monster_shambler",
    "monster_guncmdr",
    "monster_gunner",
    "monster_flipper",
    "monster_floater",
    "monster_hover",
    "monster_flyer",
    "monster_chick",
    "monster_chick_heat",
    "monster_mutant",
    "misc_insane",
    "monster_boss2",
    "monster_makron",
    "monster_jorg",
    "monster_brain",
    "monster_parasite",
    "monster_medic",
    "monster_medic_commander",
    "misc_actor",
    "monster_tank",
    "monster_tank_commander",
    "monster_gladiator",
    "monster_gladb",
    "monster_supertank",
    "monster_boss5",
];

/// Ordinary roster: full minus chick_heat/gladb (skipped in TS).
pub fn ordinary_classnames() -> Vec<&'static str> {
    FULL_CLASSNAMES
        .iter()
        .copied()
        .filter(|c| *c != "monster_chick_heat" && *c != "monster_gladb")
        .collect()
}

/// Fallback species for rerelease definitions missing from the generated
/// species table (chick_heat and boss5 are second definitions of chick /
/// supertank in TS `createRereleaseChickDefinitions` /
/// `createRereleaseSupertankDefinitions` and must appear in the full roster).
pub const CHICK_HEAT_SPECIES: Species = Species {
    classname: "monster_chick_heat",
    kind: "chick_heat",
    model: "models/monsters/bitch/tris.md2",
    health: 175.0,
    gib: -70.0,
    mass: 200.0,
    scale: 1.0,
    initial_move: "chick_move_stand",
};
pub const BOSS5_SPECIES: Species = Species {
    classname: "monster_boss5",
    kind: "boss5",
    model: "models/monsters/boss1/tris.md2",
    health: 1500.0,
    gib: -500.0,
    mass: 800.0,
    scale: 1.0,
    initial_move: "supertank_move_stand",
};

/// Lookup that also covers the second definitions missing from the table.
fn species_or_fallback(classname: &str) -> Option<&'static Species> {
    if let Some(found) = species(classname) {
        return Some(found);
    }
    match classname {
        "monster_chick_heat" => Some(&CHICK_HEAT_SPECIES),
        "monster_boss5" => Some(&BOSS5_SPECIES),
        _ => None,
    }
}

/// Ordinary definitions (species rows only), TS order.
pub fn ordinary_definitions() -> Vec<&'static Species> {
    ORDINARY_CLASSNAMES.iter().filter_map(|c| species_or_fallback(c)).collect()
}

/// Full definitions (species rows only), TS order.
pub fn full_definitions() -> Vec<&'static Species> {
    FULL_CLASSNAMES.iter().filter_map(|c| species_or_fallback(c)).collect()
}

/// Tank-stand classname (`rereleaseTankStandModule`).
pub const TANK_STAND_CLASSNAME: &str = "monster_tank_stand";
/// Actor-target classname (`createRereleaseActorModule` targets).
pub const ACTOR_TARGET_CLASSNAME: &str = "target_actor";
/// Tank-stand think callback.
pub const TANK_STAND_THINK: &str = "rerelease.tank_stand.Think_TankStand";
/// Tank-stand use callback.
pub const TANK_STAND_USE: &str = "rerelease.tank_stand.Use_Boss3";
/// Actor-target touch callback.
pub const ACTOR_TOUCH: &str = "rerelease.actor.target_actor_touch";

/// Tank-stand spawn outcome: removed in deathmatch, else spawned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TankStandOutcome {
    Removed,
    Spawned,
}

/// Tank-stand spawn (`rereleaseTankStandModule::spawn`): non-tank-stand
/// classnames are rejected; deathmatch removes the entity.
pub fn tank_stand_spawn(classname: &str, deathmatch: bool) -> Option<TankStandOutcome> {
    if classname != TANK_STAND_CLASSNAME {
        return None;
    }
    Some(if deathmatch { TankStandOutcome::Removed } else { TankStandOutcome::Spawned })
}

/// Tank-stand default scale when no spawnfield scale is given.
pub const TANK_STAND_SCALE: f64 = 1.5;
/// Tank-stand model.
pub const TANK_STAND_MODEL: &str = "models/monsters/tank/tris.md2";
/// Tank-stand skin.
pub const TANK_STAND_SKIN: i32 = 2;

/// Spawn order for a classname.
pub fn spawn_order(classname: &str) -> SpawnOrder {
    if classname == TANK_STAND_CLASSNAME {
        SpawnOrder::TankStand
    } else if classname == ACTOR_TARGET_CLASSNAME {
        SpawnOrder::ActorTarget
    } else {
        SpawnOrder::Base
    }
}

/// Whether module spawn handles a classname (species + stand + target).
pub fn module_spawn(classname: &str, deathmatch: bool) -> bool {
    match spawn_order(classname) {
        SpawnOrder::TankStand => tank_stand_spawn(classname, deathmatch).is_some(),
        SpawnOrder::ActorTarget => true,
        SpawnOrder::Base => species(classname).is_some(),
    }
}

/// Special items registered by `Q2RereleaseModule` (3, TS order).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpecialItem {
    pub classname: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
}

/// Rerelease special items: invisibility, flashlight, compass.
pub const SPECIAL_ITEMS: &[SpecialItem] = &[
    SpecialItem { classname: "item_invisibility", model: "models/items/cloaker/tris.md2", icon: "p_cloaker", name: "Invisibility" },
    SpecialItem { classname: "item_flashlight", model: "models/items/flashlight/tris.md2", icon: "p_torch", name: "Flashlight" },
    SpecialItem { classname: "item_compass", model: "", icon: "p_compass", name: "Compass" },
];

/// Whether a classname is a rerelease special item.
pub fn is_special_item(classname: &str) -> bool {
    SPECIAL_ITEMS.iter().any(|i| i.classname == classname)
}

/// Frame-table stem for a rerelease classname.
pub fn table_stem(classname: &str) -> Option<&'static str> {
    match classname {
        "misc_actor" => Some("actor"),
        "monster_arachnid" => Some("arachnid"),
        "monster_berserk" => Some("berserk"),
        "monster_boss2" => Some("boss2"),
        "monster_brain" => Some("brain"),
        "monster_chick" | "monster_chick_heat" => Some("chick"),
        "monster_flipper" => Some("flipper"),
        "monster_floater" => Some("float"),
        "monster_flyer" => Some("flyer"),
        "monster_gladiator" | "monster_gladb" => Some("gladiator"),
        "monster_guardian" => Some("guardian"),
        "monster_guncmdr" => Some("guncmdr"),
        "monster_gunner" => Some("gunner"),
        "monster_hover" => Some("hover"),
        "misc_insane" => Some("insane"),
        "monster_medic" | "monster_medic_commander" => Some("medic"),
        "monster_mutant" => Some("mutant"),
        "monster_parasite" => Some("parasite"),
        "monster_shambler" => Some("shambler"),
        "monster_supertank" | "monster_boss5" => Some("supertank"),
        "monster_tank" | "monster_tank_commander" => Some("tank"),
        "monster_jorg" => Some("boss31"),
        "monster_makron" => Some("boss32"),
        _ => None,
    }
}

/// Initial move for a classname, falling back to the shared TS factory's
/// stand move when the species row leaves it empty (commanders and the
/// gladiator/supertank variants spread their base definition).
pub fn effective_initial_move(classname: &str) -> Option<&'static str> {
    let def = species(classname)?;
    if !def.initial_move.is_empty() {
        return Some(def.initial_move);
    }
    match classname {
        "monster_medic_commander" => Some("medic_move_stand"),
        "monster_tank_commander" => Some("tank_move_stand"),
        "monster_gladb" => Some("gladiator_move_stand"),
        "monster_boss5" => Some("supertank_move_stand"),
        _ => None,
    }
}

/// Spawned rerelease monster with damage and frame stepping.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseMonsterInstance {
    pub classname: &'static str,
    pub health: f64,
    pub gib_health: f64,
    pub move_name: &'static str,
    pub frame_index: usize,
    pub dead: bool,
    pub gibbed: bool,
}

/// Damage outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageOutcome {
    Alive,
    Dead,
    Gibbed,
}

impl RereleaseMonsterInstance {
    /// Spawn by classname against the rerelease species table.
    pub fn spawn(classname: &str) -> Option<Self> {
        let def = species(classname)?;
        Some(Self {
            classname: def.classname,
            health: def.health,
            gib_health: def.gib,
            move_name: effective_initial_move(classname).unwrap_or(def.initial_move),
            frame_index: 0,
            dead: false,
            gibbed: false,
        })
    }

    /// Initial-move frame count (0 when the move has no table row).
    pub fn move_frames(&self) -> usize {
        if self.move_name.is_empty() {
            return 0;
        }
        table_stem(self.classname)
            .and_then(|stem| rerelease_move(stem, self.move_name))
            .map(|m| m.frames.len())
            .unwrap_or(0)
    }

    /// Apply damage; gib at/below the gib threshold.
    pub fn apply_damage(&mut self, damage: f64) -> DamageOutcome {
        if self.dead {
            return if self.gibbed { DamageOutcome::Gibbed } else { DamageOutcome::Dead };
        }
        self.health -= damage;
        if self.health <= 0.0 {
            self.dead = true;
            if self.gib_health < 0.0 && self.health <= self.gib_health {
                self.gibbed = true;
                DamageOutcome::Gibbed
            } else {
                DamageOutcome::Dead
            }
        } else {
            DamageOutcome::Alive
        }
    }

    /// Step one frame, wrapping through the end move.
    pub fn step_frame(&mut self) {
        let frames = self.move_frames();
        if frames == 0 {
            return;
        }
        self.frame_index += 1;
        if self.frame_index >= frames {
            self.frame_index = 0;
        }
    }

    /// Step by elapsed seconds at 0.1s per frame.
    pub fn step(&mut self, seconds: f64) {
        let steps = (seconds / 0.1).floor().max(0.0) as usize;
        for _ in 0..steps {
            self.step_frame();
        }
    }
}

// ---------------------------------------------------------------------------
// Missionpack move-table transform (`rereleaseMissionPackMoves`,
// `rereleaseMissionPackCallbacks`, `rereleaseMissionPackReplacements` from
// `src/content/q2/rerelease/monsters/tables/missionpack.ts`): real
// move-table transformation through `q2_overlay_moves` (rerelease DLL
// per-frame callback substitution plus the gekk swim frame replacements),
// superseding boolean gating. Callers fetch the transformed moves here
// instead of branching on a flag.
// ---------------------------------------------------------------------------

pub use crate::q2_overlay_moves::{
    has_overlay, overlay_moves_for, overlay_table, rerelease_missionpack_moves, rerelease_move_for,
    OwnedFrame, OwnedMove,
};

/// Transformed missionpack moves for a classname (`None` when the classname
/// has no overlay or no classic table). The returned owned moves carry the
/// DLL callbacks / gekk swim frames; the classic tables stay untouched.
pub fn missionpack_moves(classname: &str) -> Option<Vec<OwnedMove>> {
    overlay_moves_for(classname)
}

/// Single transformed missionpack move (`None` when unresolved).
pub fn missionpack_move(classname: &str, move_name: &str) -> Option<OwnedMove> {
    rerelease_move_for(classname, move_name)
}

/// Frame count of the transformed missionpack move (0 when unresolved).
pub fn missionpack_move_frames(classname: &str, move_name: &str) -> usize {
    missionpack_move(classname, move_name).map(|m| m.frames.len()).unwrap_or(0)
}

/// Pickup policy: can a player pick this entity up under instanced coop?
pub fn can_pickup(instanced: bool, picked_slots: &[i32], slot: i32) -> bool {
    !instanced || !picked_slots.contains(&slot)
}

/// Keep an entity after pickup under instanced coop (unless spawnflags 0x20000).
pub fn keep_after_pickup(instanced: bool, spawnflags: i32) -> bool {
    instanced && (spawnflags & 0x20000) == 0
}

/// Merged think callbacks: base roster moves + tank stand.
pub fn think_callbacks() -> Vec<&'static str> {
    vec!["stand", "walk", "run", "attack", TANK_STAND_THINK]
}

/// Merged use callbacks: tank stand.
pub fn use_callbacks() -> Vec<&'static str> {
    vec![TANK_STAND_USE]
}

/// Merged touch callbacks: actor targets.
pub fn touch_callbacks() -> Vec<&'static str> {
    vec![ACTOR_TOUCH]
}

// ---------------------------------------------------------------------------
// Q2RereleaseModule assembly (`src/content/q2/rerelease/index.ts`):
// entities/triggers/goals/lights/q64 spawn dispatch, callback merges,
// pickup policy, powerups, compass/POI, admitted/spawned hooks and
// capture/restore shape. Pure decision kernels over the existing seams
// (`q2_rerelease_entities`, `q2_rerelease_triggers`,
// `q2_rerelease_campaign`); the host owns entity mutation and emission.
// ---------------------------------------------------------------------------

/// `Q2RereleaseModule::spawn` dispatch order: q64, lights, goals,
/// triggers, then entities (super). First claimant wins.
pub const SPAWN_DISPATCH_ORDER: &[&str] = &["q64", "lights", "goals", "triggers", "entities"];

/// Spawn dispatch step for a sub-module name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnStep {
    Q64,
    Lights,
    Goals,
    Triggers,
    Entities,
}
/// Resolve a dispatch name to its step (None when unknown).
pub fn spawn_step(name: &str) -> Option<SpawnStep> {
    match name {
        "q64" => Some(SpawnStep::Q64),
        "lights" => Some(SpawnStep::Lights),
        "goals" => Some(SpawnStep::Goals),
        "triggers" => Some(SpawnStep::Triggers),
        "entities" => Some(SpawnStep::Entities),
        _ => None,
    }
}

/// `Q2RereleaseModule::spawn` skin source fields (`rgba` wins).
pub const SKIN_RGBA: &str = "rgba";
/// Fallback skin field.
pub const SKIN_COLOR: &str = "_color";

/// Callback tables merged by `Q2RereleaseModule::callbacks`. Think and use
/// merge base + triggers + q64 + lights + goals; touch merges base +
/// triggers only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallbackMerge {
    pub think: &'static [&'static str],
    pub touch: &'static [&'static str],
    pub use_: &'static [&'static str],
}
/// Merged module callbacks, preserving TS spread order.
pub const MODULE_CALLBACKS: CallbackMerge = CallbackMerge {
    think: &["base", "triggers", "q64", "lights", "goals"],
    touch: &["base", "triggers"],
    use_: &["base", "triggers", "q64", "lights", "goals"],
};
/// Whether a group merges into the module table.
pub fn callback_group_merged(group: &str, table: &str) -> bool {
    match table {
        "think" => ["base", "triggers", "q64", "lights", "goals"].contains(&group),
        "touch" => ["base", "triggers"].contains(&group),
        "use" => ["base", "triggers", "q64", "lights", "goals"].contains(&group),
        _ => false,
    }
}

/// Rerelease special item specs (`Q2RereleaseModule` constructor).
/// Invisibility, flashlight and compass registration rows in TS order.
pub const INVISIBILITY_MODEL: &str = "models/items/cloaker/tris.md2";
/// Flashlight model.
pub const FLASHLIGHT_MODEL: &str = "models/items/flashlight/tris.md2";
/// Flashlight pickup sound.
pub const FLASHLIGHT_SOUND: &str = "items/pkup.wav";
/// Flashlight capacity.
pub const FLASHLIGHT_CAPACITY: i32 = 1;
/// Flashlight quantity.
pub const FLASHLIGHT_QUANTITY: i32 = 1;
/// Compass icon.
pub const COMPASS_ICON: &str = "p_compass";
/// Compass pickup gate: never picked up as a world item.
pub const COMPASS_PICKUP: bool = false;

/// Invisibility extension (`usePowerup`): extends to `max(until, now) + 30`.
pub const INVISIBILITY_DURATION: f64 = 30.0;
/// Invisibility sound.
pub const INVISIBILITY_SOUND: &str = "items/protect.wav";
/// Adrenaline sound.
pub const ADRENALINE_SOUND: &str = "items/n_health.wav";
/// Invisibility deadline after use.
pub fn invisibility_deadline(until: f64, now: f64) -> f64 {
    until.max(now) + INVISIBILITY_DURATION
}
/// Adrenaline max-health bump: non-deathmatch only (+1).
pub fn adrenaline_max_health(max_health: f64, deathmatch: bool) -> f64 {
    if deathmatch {
        max_health
    } else {
        max_health + 1.0
    }
}

/// Instanced-coop gate (`instanced`): coop + (`coopInstancedItems` or
/// `coopSquadRespawn`).
pub fn is_instanced(coop: bool, coop_instanced_items: bool, coop_squad_respawn: bool) -> bool {
    coop && (coop_instanced_items || coop_squad_respawn)
}

/// `publishItemVisibility`: hide items already picked by this slot.
pub fn visibility_hidden(picked_slots: &[i32], slot: i32) -> bool {
    picked_slots.contains(&slot)
}

/// `beforePickup` message stash gate: instanced or deathmatch.
pub fn stash_pickup_message(instanced: bool, deathmatch: bool) -> bool {
    instanced || deathmatch
}

/// `keepAfterPickup`: instanced without the `0x20000` spawnflag.
pub fn keep_after_pickup_full(instanced: bool, spawnflags: i32) -> bool {
    instanced && (spawnflags & 0x20000) == 0
}

/// `beforeTargets` bonus alpha.
pub const PICKUP_BONUS_ALPHA: f64 = 0.25;
/// Compass give item.
pub const COMPASS_ITEM: &str = "q2:item_compass";
/// Compass give gate (`admitted`): Q2 inventory outside deathmatch.
pub fn compass_given(use_q2_inventory: bool, deathmatch: bool) -> bool {
    use_q2_inventory && !deathmatch
}

/// `afterPlayerFrames` level-time advance gate: host (slot 0) connected
/// while playing.
pub fn advance_level_time(playing: bool, host_connected: bool) -> bool {
    playing && host_connected
}

/// `leaveUnit` lives reset: `coopNumLives + 1` when coop-lives is on.
pub fn leave_unit_lives(coop_lives: bool, coop_num_lives: i32) -> Option<i32> {
    if coop_lives {
        Some(coop_num_lives + 1)
    } else {
        None
    }
}

/// POI send spec (`sendPoi`): 10s marker, color 208.
pub const POI_DURATION_MS: i32 = 10000;
/// POI color.
pub const POI_COLOR: i32 = 208;
/// POI marker deadline.
pub fn poi_deadline(now: f64) -> f64 {
    now + 10.0
}

/// Compass path cap (128 points first).
pub const COMPASS_PATH_CAP: usize = 128;
/// Compass advance radius (192 units).
pub const COMPASS_ADVANCE_RANGE: f64 = 192.0;
/// Compass forward-dot gate.
pub const COMPASS_DOT_GATE: f64 = 0.3;
/// Compass trace length.
pub const COMPASS_TRACE_LENGTH: f64 = 64.0;
/// Compass miss banner.
pub const COMPASS_NO_POI: &str = "$no_valid_poi";
/// Compass marker sound.
pub const COMPASS_SOUND: &str = "misc/help_marker.wav";
/// Compass redraw distance gate (4096 units).
pub const COMPASS_REDRAW_RANGE: f64 = 4096.0;
/// Compass redraw delay.
pub const COMPASS_REDRAW_DELAY: f64 = 0.2;

/// Advance the compass index while points stay within range.
pub fn compass_advance(points: usize, index: usize, within_range: impl Fn(usize) -> bool) -> usize {
    let mut i = index;
    while i + 1 < points && within_range(i) {
        i += 1;
    }
    i
}
/// Compass redraw gate: point must be within range and in-PHS.
pub fn compass_redraw_ok(distance: f64, in_phs: bool) -> bool {
    distance <= COMPASS_REDRAW_RANGE && in_phs
}
/// Compass next redraw deadline.
pub fn compass_redraw_deadline(now: f64) -> f64 {
    now + COMPASS_REDRAW_DELAY
}

/// End-of-unit button lead (`resumePresentation`).
pub const END_OF_UNIT_BUTTON_LEAD: f64 = 5.0;
/// End-of-unit button time.
pub fn end_of_unit_button(started: f64) -> f64 {
    started + END_OF_UNIT_BUTTON_LEAD
}

/// Goals spawn classnames (`Q2RereleaseGoals::spawn`).
pub const GOAL_CLASSNAMES: &[&str] = &["target_help", "target_secret", "target_goal"];
/// Whether goals handle a classname (worldspawn is observed, not handled).
pub fn goals_spawn(classname: &str) -> bool {
    GOAL_CLASSNAMES.contains(&classname)
}
/// Goals deathmatch removal.
pub fn goals_removed_in_deathmatch(classname: &str) -> bool {
    goals_spawn(classname)
}
/// Goals help message cap.
pub const GOAL_MESSAGE_CAP: usize = 511;
/// Goals note-use sound.
pub const GOAL_SECRET_SOUND: &str = "misc/secret.wav";
/// Goals verify delay.
pub const GOAL_VERIFY_DELAY: f64 = 0.01;
/// Goals help entry delay (`hub_map` worldspawn).
pub const GOAL_HELP_CHANGED_RESET: i32 = 0;

/// Goals notify gate: spawned and entered at least 0.3s ago, not deathmatch.
pub fn goal_notify_gate(deathmatch: bool, spawned: bool, entered_at: f64, now: f64) -> bool {
    !deathmatch && spawned && now - entered_at >= 0.3
}
/// Goals help-chime step delay.
pub const GOAL_HELP_STEP: f64 = 5.0;
/// Goals chime deadline.
pub fn goal_help_deadline(now: f64) -> f64 {
    now + GOAL_HELP_STEP
}

/// Module checkpoint shape version.
pub const CHECKPOINT_VERSION: i32 = 1;

/// Assembled rerelease module (`createQ2RereleaseModule` equivalent).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseModule {
    pub definitions: Vec<&'static Species>,
    pub ordinary: Vec<&'static Species>,
    pub composition: ModuleComposition,
    pub special_items: Vec<SpecialItem>,
}

/// Assemble the module from the rerelease species table.
pub fn assemble_rerelease_module() -> RereleaseModule {
    RereleaseModule {
        definitions: full_definitions(),
        ordinary: ordinary_definitions(),
        composition: COMPOSITION,
        special_items: SPECIAL_ITEMS.to_vec(),
    }
}

impl SpawnModule for RereleaseModule {
    fn spawn_definition(&self, classname: &str) -> Option<&'static Species> {
        self.definitions.iter().find(|d| d.classname == classname).copied()
    }

    fn spawn_order(&self, classname: &str) -> SpawnOrder {
        spawn_order(classname)
    }
}

#[cfg(test)]
mod module_tests {
    use super::*;

    #[test]
    fn ordinary_and_full_rosters() {
        assert_eq!(ORDINARY_CLASSNAMES.len(), 9);
        assert_eq!(FULL_CLASSNAMES.len(), 28);
        let ordinary = ordinary_classnames();
        assert!(!ordinary.contains(&"monster_chick_heat"));
        assert!(!ordinary.contains(&"monster_gladb"));
        assert!(ordinary.contains(&"monster_berserk"));
        assert!(ordinary.contains(&"monster_brain"));
        let full = full_definitions();
        assert!(full.iter().any(|d| d.classname == "monster_chick_heat"));
        assert!(full.iter().any(|d| d.classname == "monster_gladb"));
        assert!(full.iter().any(|d| d.classname == "monster_supertank"));
        assert!(full.iter().any(|d| d.classname == "monster_boss5"));
        assert!(full.iter().any(|d| d.classname == "monster_medic_commander"));
        assert_eq!(ordinary_definitions().len(), 9);
        assert!(COMPOSITION.triggers && COMPOSITION.q64 && COMPOSITION.lights && COMPOSITION.goals);
    }

    #[test]
    fn spawn_order_dispatch() {
        assert_eq!(spawn_order(TANK_STAND_CLASSNAME), SpawnOrder::TankStand);
        assert_eq!(spawn_order(ACTOR_TARGET_CLASSNAME), SpawnOrder::ActorTarget);
        assert_eq!(spawn_order("monster_berserk"), SpawnOrder::Base);
        assert_eq!(tank_stand_spawn(TANK_STAND_CLASSNAME, true), Some(TankStandOutcome::Removed));
        assert_eq!(tank_stand_spawn(TANK_STAND_CLASSNAME, false), Some(TankStandOutcome::Spawned));
        assert_eq!(tank_stand_spawn("monster_berserk", false), None);
        assert!(module_spawn(TANK_STAND_CLASSNAME, false));
        assert!(module_spawn(ACTOR_TARGET_CLASSNAME, false));
        assert!(module_spawn("monster_berserk", false));
        assert!(!module_spawn("monster_nope", false));
        let module = assemble_rerelease_module();
        assert!(module.spawn_definition("monster_berserk").is_some());
        assert_eq!(module.spawn_order("monster_berserk"), SpawnOrder::Base);
        assert_eq!(SPECIAL_ITEMS.len(), 3);
        assert!(is_special_item("item_compass"));
        assert!(!is_special_item("item_quad"));
        assert_eq!(think_callbacks().last(), Some(&TANK_STAND_THINK));
        assert_eq!(use_callbacks(), vec![TANK_STAND_USE]);
        assert_eq!(touch_callbacks(), vec![ACTOR_TOUCH]);
    }

    #[test]
    fn monster_damage_and_frames() {
        let mut berserk = RereleaseMonsterInstance::spawn("monster_berserk").unwrap();
        assert_eq!(berserk.health, 240.0);
        assert!(berserk.move_frames() > 0);
        assert_eq!(berserk.apply_damage(40.0), DamageOutcome::Alive);
        assert_eq!(berserk.health, 200.0);
        // gib when at/below -60: 240 - 310 = -70 -> gibbed
        assert_eq!(berserk.apply_damage(310.0), DamageOutcome::Gibbed);
        assert!(berserk.dead && berserk.gibbed);
        let mut dead = RereleaseMonsterInstance::spawn("monster_berserk").unwrap();
        assert_eq!(dead.apply_damage(250.0), DamageOutcome::Dead);
        assert!(dead.dead && !dead.gibbed);
        let mut guardian = RereleaseMonsterInstance::spawn("monster_guardian").unwrap();
        assert!(guardian.move_frames() > 0);
        guardian.step_frame();
        assert_eq!(guardian.frame_index, 1);
        guardian.step(0.2);
        assert_eq!(guardian.frame_index, 3);
        assert_eq!(RereleaseMonsterInstance::spawn("monster_nope"), None);
        let mut commander = RereleaseMonsterInstance::spawn("monster_medic_commander").unwrap();
        assert_eq!(commander.health, 600.0);
        assert!(commander.move_frames() > 0);
    }

    #[test]
    fn pickup_policy() {
        assert!(can_pickup(false, &[1, 2], 1));
        assert!(!can_pickup(true, &[1, 2], 1));
        assert!(can_pickup(true, &[1, 2], 3));
        assert!(keep_after_pickup(true, 0));
        assert!(!keep_after_pickup(true, 0x20000));
        assert!(!keep_after_pickup(false, 0));
        assert_eq!(TANK_STAND_SCALE, 1.5);
        assert_eq!(TANK_STAND_MODEL, "models/monsters/tank/tris.md2");
        assert_eq!(TANK_STAND_SKIN, 2);
    }

    #[test]
    fn integration_spawn_by_classname() {
        // Assemble the rerelease module and spawn missionpack + rerelease
        // monsters by classname through their respective tables.
        let module = assemble_rerelease_module();
        let berserk = RereleaseMonsterInstance::spawn("monster_berserk").expect("rerelease spawn");
        assert_eq!(berserk.health, 240.0);
        assert!(berserk.move_frames() > 0);
        let mission = crate::q2_missionpack_species::species("monster_gekk").unwrap();
        assert_eq!(mission.health, 125.0);
        let guardian = RereleaseMonsterInstance::spawn("monster_guardian").unwrap();
        assert!(guardian.move_frames() > 0);
        assert_eq!(effective_initial_move("monster_tank_commander"), Some("tank_move_stand"));
        assert!(RereleaseMonsterInstance::spawn("monster_tank_commander").unwrap().move_frames() > 0);
        assert!(module.spawn_definition("monster_guardian").is_some());
        assert!(module_spawn("monster_berserk", false));
    }
}
