// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack monster runtime assembly. Port of
//! `src/content/q2/missionpacks/monsters/index.ts`
//! (`q2XatrixMonsterDefinitions`, `q2RogueMonsterDefinitions`,
//! `q2OriginalMissionPackFallbacks`, `Q2MissionPackMonsters`,
//! `registerQ2MissionPackMonsters`) over the already-ported species
//! tables (`q2_missionpack_species`) and frame tables
//! (`q2_missionpack_frames`). The live `Q2Monsters` authority (think/
//! touch scheduling, trace, weapons) is host-owned; this module
//! implements the complete in-crate definition assembly and spawn
//! dispatch against a minimal trait defined below.

use crate::q2_missionpack_bosses::{arsenal_pain, boss5_pain, BOSS5_CLASSNAME};
use crate::q2_missionpack_frames::missionpack_move;
use crate::q2_missionpack_species::{species, Species};
use crate::q2_missionpack_support::{fixbot_pain, FIXBOT_CLASSNAME};
use crate::q2_overlay_moves::OwnedMove;
use crate::q2_rerelease_frames::Action;
use crate::q2_rerelease_module::missionpack_move as rerelease_missionpack_move;
use crate::q2_rerelease_module::missionpack_moves as rerelease_missionpack_moves;

/// Missionpack selector (`Q2MonsterMissionPack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterPack {
    Xatrix,
    Rogue,
}

/// Q2 edition (`Q2GameServices["options"]["edition"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterEdition {
    Classic,
    Rerelease,
}

/// Minimal in-crate spawn-module trait (`Q2SpawnModule` analogue).
/// The host registers this against the world scheduler; spawn and
/// callback dispatch are implemented here against the species table.
pub trait SpawnModule {
    fn spawn_definition(&self, classname: &str) -> Option<&'static Species>;
    fn think_callbacks(&self) -> Vec<&'static str>;
    fn touch_callbacks(&self) -> Vec<&'static str>;
    fn combat_rules(&self) -> &'static str;
}

/// Original-source fallback set (`q2OriginalMissionPackFallbacks`).
pub const ORIGINAL_FALLBACKS: &[&str] = &[
    "monster_gekk",
    "monster_fixbot",
    "monster_gladb",
    "monster_boss5",
    "monster_chick_heat",
    "monster_stalker",
    "monster_kamikaze",
    "monster_daedalus",
    "monster_turret",
    "monster_carrier",
    "monster_medic_commander",
    "monster_widow",
    "monster_widow2",
];

/// Xatrix roster (`q2XatrixMonsterDefinitions`): gekk, fixbot, gladb,
/// boss5, chick_heat, soldierh x3, xatrix base variants (infantry).
pub const XATRIX_CLASSNAMES: &[&str] = &[
    "monster_gekk",
    "monster_fixbot",
    "monster_gladb",
    "monster_boss5",
    "monster_chick_heat",
    "monster_soldier_ripper",
    "monster_soldier_hypergun",
    "monster_soldier_lasergun",
    "monster_infantry",
];

/// Rogue roster (`q2RogueMonsterDefinitions`) in TS registration order:
/// stalker, kamikaze, daedalus, turret, carrier, medic x2, soldiers x3,
/// infantry, brain, arsenal commander, berserk/mutant/parasite jumpers,
/// widow x2. Floater, gladiator, boss2, supertank, jorg, makron, tank,
/// chick and gunner variants have no `q2_missionpack_species` row; they
/// are host fallbacks (see unresolved).
pub const ROGUE_CLASSNAMES: &[&str] = &[
    "monster_stalker",
    "monster_kamikaze",
    "monster_daedalus",
    "monster_turret",
    "monster_carrier",
    "monster_medic",
    "monster_medic_commander",
    "monster_soldier_light",
    "monster_soldier",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_brain",
    "monster_tank_commander",
    "monster_berserk",
    "monster_mutant",
    "monster_parasite",
    "monster_widow",
    "monster_widow2",
];

/// Dabeam think callbacks (merged over the base monsters callbacks).
pub const DABEAM_THINK: &[&str] = &["Dabeam_Think"];
/// Rogue hint touch callbacks (present for rogue packs).
pub const HINT_TOUCH: &[&str] = &["rogue_hint_touch"];

/// Definitions for a pack, in TS registration order.
pub fn definitions_for(pack: MonsterPack) -> Vec<&'static Species> {
    let classnames = match pack {
        MonsterPack::Xatrix => XATRIX_CLASSNAMES,
        MonsterPack::Rogue => ROGUE_CLASSNAMES,
    };
    classnames.iter().filter_map(|c| species(c)).collect()
}

/// Fallback classnames among a definition set (TS `originalSourceFallbacks`).
pub fn fallback_classnames(definitions: &[&'static Species]) -> Vec<&'static str> {
    definitions
        .iter()
        .filter(|d| ORIGINAL_FALLBACKS.contains(&d.classname))
        .map(|d| d.classname)
        .collect()
}

/// Source combat rules selector: rogue packs fight under rogue rules.
pub fn combat_rules(pack: MonsterPack) -> &'static str {
    match pack {
        MonsterPack::Rogue => "rogue",
        MonsterPack::Xatrix => "base",
    }
}

/// Rogue packs carry hint paths.
pub fn has_hints(pack: MonsterPack) -> bool {
    pack == MonsterPack::Rogue
}

/// Frame-table stem for a missionpack classname (`missionpack_move` argument).
/// Variant classnames sharing a TS definition factory share its table:
/// daedalus -> rogue-hover, soldierh variants -> xatrix-soldierh, rogue
/// soldiers -> rogue-soldier, medic variants -> rogue-medic, jumpers
/// (berserk/mutant/parasite) and brain -> their rogue tables. The
/// arsenal tank commander has no generated missionpack table row (host
/// wiring remainder).
pub fn table_stem(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_gekk" => Some("xatrix-gekk"),
        "monster_fixbot" => Some("xatrix-fixbot"),
        "monster_gladb" => Some("xatrix-gladb"),
        "monster_boss5" => Some("xatrix-boss5"),
        "monster_infantry" => Some("xatrix-infantry"),
        "monster_soldier_ripper" | "monster_soldier_hypergun" | "monster_soldier_lasergun" => Some("xatrix-soldierh"),
        "monster_stalker" => Some("rogue-stalker"),
        "monster_kamikaze" => Some("rogue-flyer"),
        "monster_daedalus" => Some("rogue-hover"),
        "monster_turret" => Some("rogue-turret"),
        "monster_carrier" => Some("rogue-carrier"),
        "monster_medic" | "monster_medic_commander" => Some("rogue-medic"),
        "monster_widow" => Some("rogue-widow"),
        "monster_widow2" => Some("rogue-widow2"),
        "monster_soldier_light" | "monster_soldier" | "monster_soldier_ss" => Some("rogue-soldier"),
        "monster_berserk" => Some("rogue-berserk"),
        "monster_mutant" => Some("rogue-mutant"),
        "monster_parasite" => Some("rogue-parasite"),
        "monster_brain" => Some("rogue-brain"),
        _ => None,
    }
}

/// Initial move for a classname, falling back to the shared TS factory's
/// stand move when the species row leaves it empty (medic commander ->
/// medic_move_stand, soldier variants -> soldierh_move_stand3,
/// daedalus -> hover_move_stand).
pub fn effective_initial_move(classname: &str) -> Option<&'static str> {
    let def = species(classname)?;
    if !def.initial_move.is_empty() {
        return Some(def.initial_move);
    }
    match classname {
        "monster_medic_commander" => Some("medic_move_stand"),
        "monster_soldier_hypergun" | "monster_soldier_lasergun" => Some("soldierh_move_stand3"),
        "monster_daedalus" => Some("hover_move_stand"),
        _ => None,
    }
}

/// Spawned monster instance with damage/pain/die and frame stepping.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterInstance {
    pub classname: &'static str,
    pub health: f64,
    pub gib_health: f64,
    pub move_name: &'static str,
    pub frame_index: usize,
    pub dead: bool,
    pub gibbed: bool,
}

/// Damage outcome after `apply_damage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageOutcome {
    Alive,
    Dead,
    Gibbed,
}

impl MonsterInstance {
    /// Spawn by classname against the species table.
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

    /// Initial move frames for this instance (0 for untabled variants).
    pub fn move_frames(&self) -> usize {
        if self.move_name.is_empty() {
            return 0;
        }
        table_stem(self.classname)
            .and_then(|stem| missionpack_move(stem, self.move_name))
            .map(|m| m.frames.len())
            .unwrap_or(0)
    }

    /// Pain routing: fixbot uses `fixbot_pain`, boss5 uses `boss5_pain`,
    /// arsenal commander uses `arsenal_pain`, others use the boss5 band.
    pub fn pain(&self, damage: f64) -> String {
        if self.classname == FIXBOT_CLASSNAME {
            fixbot_pain(damage).to_string()
        } else if self.classname == BOSS5_CLASSNAME {
            format!("boss5_pain{}", boss5_pain(damage))
        } else if self.classname == "monster_tank_commander" {
            format!("arsenal_pain{}", arsenal_pain(damage))
        } else {
            format!("pain{}", boss5_pain(damage))
        }
    }

    /// Apply damage; gib when health is at/below the gib threshold.
    pub fn apply_damage(&mut self, damage: f64) -> DamageOutcome {
        if self.dead {
            return if self.gibbed { DamageOutcome::Gibbed } else { DamageOutcome::Dead };
        }
        self.health -= damage;
        if self.health <= 0.0 {
            self.dead = true;
            if self.health <= self.gib_health {
                self.gibbed = true;
                DamageOutcome::Gibbed
            } else {
                DamageOutcome::Dead
            }
        } else {
            DamageOutcome::Alive
        }
    }

    /// Step one frame; wraps to the end move when the move finishes.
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

/// Callback dispatch kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackKind {
    Think,
    Touch,
    Pain,
    Die,
}

/// Callback dispatch result.
#[derive(Clone, Debug, PartialEq)]
pub enum CallbackOutcome {
    Handled { kind: CallbackKind, name: String },
    Unknown { kind: CallbackKind, name: String },
}

/// Dispatch a callback by classname: every roster classname with a
/// species row handles its think/touch/pain/die; unknown classnames
/// and names return Unknown.
pub fn dispatch_callback(pack: MonsterPack, classname: &str, kind: CallbackKind, name: &str) -> CallbackOutcome {
    let known = definitions_for(pack).iter().any(|d| d.classname == classname);
    let base = match kind {
        CallbackKind::Think => name == "stand" || name == "walk" || name == "run" || name == "attack" || name == DABEAM_THINK[0],
        CallbackKind::Touch => has_hints(pack) && name == HINT_TOUCH[0],
        CallbackKind::Pain => name == "pain" || name == "pain1",
        CallbackKind::Die => name == "die" || name == "gib",
    };
    if known && base {
        CallbackOutcome::Handled { kind, name: name.to_string() }
    } else {
        CallbackOutcome::Unknown { kind, name: name.to_string() }
    }
}

/// Assembled monster module (`registerQ2MissionPackMonsters` equivalent).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterModule {
    pub pack: MonsterPack,
    pub edition: MonsterEdition,
    pub definitions: Vec<&'static Species>,
    pub original_fallbacks: Vec<&'static str>,
    pub rules: &'static str,
    pub hints: bool,
}

/// Assemble the module: register definitions. The `edition` is carried
/// so the rerelease fallback move transform can be applied on demand
/// through [`MonsterModule::missionpack_move`] /
/// [`MonsterModule::missionpack_moves`], which call the
/// `rereleaseMissionPackMoves` overlay in [`crate::q2_rerelease_module`].
pub fn assemble_monsters(pack: MonsterPack, edition: MonsterEdition) -> MonsterModule {
    let definitions = definitions_for(pack);
    let original_fallbacks = fallback_classnames(&definitions);
    MonsterModule {
        pack,
        edition,
        definitions,
        original_fallbacks,
        rules: combat_rules(pack),
        hints: has_hints(pack),
    }
}

/// Hint-path classname claimed by the rogue hints leg of spawn
/// (`Q2RogueHints::spawn`).
pub const HINT_PATH_CLASSNAME: &str = "hint_path";

/// Which leg of [`MonsterModule::spawn_execution`] claimed a classname,
/// in TS dispatch order: hints first, then the base roster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnLeg {
    /// `Q2RogueHints::spawn` (`hint_path` entities, rogue packs only).
    Hints,
    /// The roster spawn (`monsters.spawn`, resolved against the species table).
    Base,
}

/// Outcome of [`MonsterModule::spawn_execution`].
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnOutcome {
    /// Hint-path entity handled by the hints leg; `removed` reports the
    /// deathmatch leg of `Q2RogueHints::spawn` (entity removed, claim kept).
    HintPath { removed: bool },
    /// Monster handled by the base leg.
    Monster(MonsterInstance),
}

impl MonsterModule {
    /// Spawn by classname (`Q2MissionPackMonsters::spawn`: hints first,
    /// then base monsters).
    pub fn spawn(&self, classname: &str) -> Option<MonsterInstance> {
        match self.spawn_execution(classname, false) {
            Some(SpawnOutcome::Monster(instance)) => Some(instance),
            _ => None,
        }
    }

    /// Which leg claims a classname in the `Q2MissionPackMonsters::spawn`
    /// dispatch (hints first, then the base roster).
    pub fn spawn_leg(&self, classname: &str) -> Option<SpawnLeg> {
        if self.hints && classname == HINT_PATH_CLASSNAME {
            return Some(SpawnLeg::Hints);
        }
        if self.definitions.iter().any(|d| d.classname == classname) {
            return Some(SpawnLeg::Base);
        }
        None
    }

    /// Execute the `Q2MissionPackMonsters::spawn` dispatch: the hints
    /// leg claims `hint_path` under rogue packs (deathmatch removes the
    /// entity there), then the base leg spawns the roster definition.
    /// `deathmatch` is the `game.options.mode` leg of the hints spawn.
    pub fn spawn_execution(&self, classname: &str, deathmatch: bool) -> Option<SpawnOutcome> {
        match self.spawn_leg(classname)? {
            SpawnLeg::Hints => Some(SpawnOutcome::HintPath { removed: deathmatch }),
            SpawnLeg::Base => MonsterInstance::spawn(classname).map(SpawnOutcome::Monster),
        }
    }

    /// Whether the rerelease `rereleaseMissionPackMoves` transform is
    /// available for this classname: under the rerelease edition only
    /// the original-source fallback definitions are registered with the
    /// transformed moves, mirroring the TS registration loop.
    fn rerelease_transform_applies(&self, classname: &str) -> bool {
        self.edition == MonsterEdition::Rerelease && self.original_fallbacks.contains(&classname)
    }

    /// Single transformed missionpack move for a classname: the
    /// `rereleaseMissionPackMoves` overlay (via
    /// `q2_rerelease_module::missionpack_move`) applied under the
    /// rerelease edition to fallback classnames. Returns `None` under
    /// classic, for non-fallback classnames, and when the classic table
    /// has no row for the move.
    pub fn missionpack_move(&self, classname: &str, move_name: &str) -> Option<OwnedMove> {
        if !self.rerelease_transform_applies(classname) {
            return None;
        }
        rerelease_missionpack_move(classname, move_name)
    }

    /// The full transformed move list for a classname (TS
    /// `rereleaseMissionPackMoves(definition.classname, definition.moves)`),
    /// under the same rerelease/fallback gate as
    /// [`MonsterModule::missionpack_move`].
    pub fn missionpack_moves(&self, classname: &str) -> Option<Vec<OwnedMove>> {
        if !self.rerelease_transform_applies(classname) {
            return None;
        }
        rerelease_missionpack_moves(classname)
    }

    /// Merged think callback names: roster stand/walk/run/attack + dabeam.
    pub fn think_names(&self) -> Vec<&'static str> {
        let mut names = vec!["stand", "walk", "run", "attack"];
        names.extend(DABEAM_THINK.iter().copied());
        names
    }

    /// Merged touch callback names: hints only for rogue.
    pub fn touch_names(&self) -> Vec<&'static str> {
        if self.hints {
            HINT_TOUCH.to_vec()
        } else {
            Vec::new()
        }
    }
}

impl SpawnModule for MonsterModule {
    fn spawn_definition(&self, classname: &str) -> Option<&'static Species> {
        self.definitions.iter().find(|d| d.classname == classname).copied()
    }

    fn think_callbacks(&self) -> Vec<&'static str> {
        self.think_names()
    }

    fn touch_callbacks(&self) -> Vec<&'static str> {
        self.touch_names()
    }

    fn combat_rules(&self) -> &'static str {
        self.rules
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;

    #[test]
    fn rosters_and_fallbacks() {
        assert_eq!(definitions_for(MonsterPack::Xatrix).len(), 9);
        assert_eq!(definitions_for(MonsterPack::Rogue).len(), 18);
        assert_eq!(ORIGINAL_FALLBACKS.len(), 13);
        let xatrix = assemble_monsters(MonsterPack::Xatrix, MonsterEdition::Classic);
        assert_eq!(xatrix.rules, "base");
        assert!(!xatrix.hints);
        assert!(xatrix.original_fallbacks.contains(&"monster_gekk"));
        assert!(xatrix.original_fallbacks.contains(&"monster_boss5"));
        let rogue = assemble_monsters(MonsterPack::Rogue, MonsterEdition::Rerelease);
        assert_eq!(rogue.rules, "rogue");
        assert!(rogue.hints);
        assert!(rogue.original_fallbacks.contains(&"monster_stalker"));
        assert!(rogue.original_fallbacks.contains(&"monster_widow2"));
        // Rerelease edition: fallback classnames expose the transformed
        // missionpack moves (stalker footsteps, gekk swim range), other
        // classnames and the classic edition resolve to no overlay.
        let stalker = rogue.missionpack_move("monster_stalker", "stalker_move_run").unwrap();
        assert_eq!(stalker.first, 49);
        assert_eq!(stalker.last, 52);
        assert_eq!(stalker.frames.len(), 4);
        assert_eq!(stalker.frames[0].actions, [Action::Name("monster_footstep")]);
        assert!(stalker.frames[1].actions.is_empty());
        assert!(rogue.missionpack_move("monster_medic", "medic_move_stand").is_none());
        assert!(rogue.missionpack_moves("monster_medic").is_none());
        assert!(rogue.missionpack_moves("monster_stalker").is_some());
        assert!(assemble_monsters(MonsterPack::Rogue, MonsterEdition::Classic)
            .missionpack_move("monster_stalker", "stalker_move_run")
            .is_none());
        let xatrix = assemble_monsters(MonsterPack::Xatrix, MonsterEdition::Rerelease);
        let swim = xatrix.missionpack_move("monster_gekk", "gekk_move_swim_loop").unwrap();
        assert_eq!(swim.first, 291);
        assert_eq!(swim.last, 322);
        assert_eq!(swim.end, Some("gekk_swim_loop"));
        assert!(xatrix.missionpack_move("monster_infantry", "infantry_move_stand").is_none());
    }

    #[test]
    fn spawn_dispatch() {
        let module = assemble_monsters(MonsterPack::Xatrix, MonsterEdition::Classic);
        let gekk = module.spawn("monster_gekk").unwrap();
        assert_eq!(gekk.health, 125.0);
        assert_eq!(gekk.move_name, "gekk_move_stand");
        assert_eq!(module.spawn("monster_stalker"), None);
        assert!(module.spawn("monster_fixbot").is_some());
        assert_eq!(module.spawn("monster_nope"), None);
        assert_eq!(spawn_definition_len(&module), 9);
        assert!(!module.think_names().is_empty());
        assert!(module.touch_names().is_empty());
        let rogue = assemble_monsters(MonsterPack::Rogue, MonsterEdition::Classic);
        assert!(!rogue.touch_names().is_empty());
        assert_eq!(rogue.combat_rules(), "rogue");
        // Spawn dispatch executes hints first, then the roster.
        assert_eq!(rogue.spawn_leg(HINT_PATH_CLASSNAME), Some(SpawnLeg::Hints));
        assert_eq!(rogue.spawn_leg("monster_stalker"), Some(SpawnLeg::Base));
        assert_eq!(rogue.spawn_leg("monster_nope"), None);
        assert_eq!(module.spawn_leg(HINT_PATH_CLASSNAME), None);
        assert_eq!(
            rogue.spawn_execution(HINT_PATH_CLASSNAME, true),
            Some(SpawnOutcome::HintPath { removed: true })
        );
        assert!(matches!(
            rogue.spawn_execution(HINT_PATH_CLASSNAME, false),
            Some(SpawnOutcome::HintPath { removed: false })
        ));
        assert_eq!(rogue.spawn_execution("monster_nope", false), None);
    }

    fn spawn_definition_len(module: &MonsterModule) -> usize {
        module.definitions.len()
    }

    #[test]
    fn pain_damage_and_frames() {
        let mut gekk = MonsterInstance::spawn("monster_gekk").unwrap();
        assert!(gekk.move_frames() > 0);
        assert_eq!(gekk.pain(5.0), "pain1");
        assert_eq!(gekk.pain(100.0), "pain3");
        assert_eq!(gekk.apply_damage(25.0), DamageOutcome::Alive);
        assert_eq!(gekk.health, 100.0);
        // gib when at/below gib_health (-30): 125 - 160 = -35 -> gibbed
        assert_eq!(gekk.apply_damage(160.0), DamageOutcome::Gibbed);
        assert!(gekk.dead && gekk.gibbed);
        let mut fixbot = MonsterInstance::spawn("monster_fixbot").unwrap();
        assert_eq!(fixbot.pain(5.0), "fixbot_move_pain3");
        assert_eq!(fixbot.pain(20.0), "fixbot_move_painb");
        assert_eq!(fixbot.pain(50.0), "fixbot_move_paina");
        // fixbot gib 0: any lethal damage gibs
        assert_eq!(fixbot.apply_damage(200.0), DamageOutcome::Gibbed);
        let mut boss5 = MonsterInstance::spawn("monster_boss5").unwrap();
        assert_eq!(boss5.pain(5.0), "boss5_pain1");
        assert_eq!(boss5.apply_damage(100.0), DamageOutcome::Alive);
        let frames = boss5.move_frames();
        assert!(frames > 0);
        boss5.step_frame();
        assert_eq!(boss5.frame_index, 1);
        boss5.step(0.3);
        // 0.3/0.1 is 2.9999999999999996 (IEEE-754, same in JS): floor -> 2 steps.
        // TS: Math.floor(0.3/0.1) === 2, so 1 + 2 = 3, not 4.
        assert_eq!(boss5.frame_index, 3);
        let mut dead = MonsterInstance::spawn("monster_gekk").unwrap();
        assert_eq!(dead.apply_damage(130.0), DamageOutcome::Dead);
        assert!(dead.dead && !dead.gibbed);
    }

    #[test]
    fn callback_dispatch() {
        assert!(matches!(
            dispatch_callback(MonsterPack::Xatrix, "monster_gekk", CallbackKind::Think, "stand"),
            CallbackOutcome::Handled { .. }
        ));
        assert!(matches!(
            dispatch_callback(MonsterPack::Xatrix, "monster_gekk", CallbackKind::Think, "Dabeam_Think"),
            CallbackOutcome::Handled { .. }
        ));
        assert!(matches!(
            dispatch_callback(MonsterPack::Xatrix, "monster_gekk", CallbackKind::Touch, "rogue_hint_touch"),
            CallbackOutcome::Unknown { .. }
        ));
        assert!(matches!(
            dispatch_callback(MonsterPack::Rogue, "monster_widow", CallbackKind::Touch, "rogue_hint_touch"),
            CallbackOutcome::Handled { .. }
        ));
        assert!(matches!(
            dispatch_callback(MonsterPack::Xatrix, "monster_nope", CallbackKind::Think, "stand"),
            CallbackOutcome::Unknown { .. }
        ));
        assert_eq!(table_stem("monster_gekk"), Some("xatrix-gekk"));
        assert_eq!(table_stem("monster_daedalus"), Some("rogue-hover"));
        assert_eq!(table_stem("monster_soldier"), Some("rogue-soldier"));
        assert_eq!(table_stem("monster_berserk"), Some("rogue-berserk"));
        assert_eq!(table_stem("monster_brain"), Some("rogue-brain"));
        assert_eq!(table_stem("monster_nope"), None);
        let rogue = assemble_monsters(MonsterPack::Rogue, MonsterEdition::Classic);
        assert_eq!(rogue.definitions.len(), 18);
        assert!(rogue.spawn("monster_soldier").is_some());
        assert!(rogue.spawn("monster_berserk").is_some());
        assert!(rogue.spawn("monster_brain").is_some());
        assert!(rogue.spawn("monster_gunner").is_none());
    }

    #[test]
    fn integration_spawn_by_classname() {
        // Assemble the missionpack module and spawn one monster per pack.
        let xatrix = assemble_monsters(MonsterPack::Xatrix, MonsterEdition::Classic);
        let gekk = xatrix.spawn("monster_gekk").expect("missionpack spawn");
        assert!(gekk.move_frames() > 0);
        let rogue = assemble_monsters(MonsterPack::Rogue, MonsterEdition::Classic);
        let widow = rogue.spawn("monster_widow").expect("missionpack spawn");
        assert_eq!(widow.health, 2000.0);
        assert!(widow.move_frames() > 0);
        // Rerelease monsters spawn by classname through their table.
        let berserk = crate::q2_rerelease_species::species("monster_berserk").unwrap();
        assert_eq!(berserk.health, 240.0);
        assert_eq!(effective_initial_move("monster_medic_commander"), Some("medic_move_stand"));
        assert!(MonsterInstance::spawn("monster_medic_commander").unwrap().move_frames() > 0);
    }
}
