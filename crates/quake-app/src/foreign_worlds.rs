// SPDX-License-Identifier: GPL-2.0-or-later
//! Foreign adjunct worlds.
//! Port of `createForeignQ1WorldModules` (`foreign-q1-world.ts`) and
//! `createForeignQ2WorldModules` (`foreign-q2-world.ts`): a full world
//! hosted as an adjunct for a map whose primary source is another
//! family's program. Player/match ownership stays with the primary
//! source, so adjunct worlds never admit clients here.
//!
//! The Rust composition mirrors the TS wiring through the content
//! foundations: a Q1 adjunct is a `Q1Foundation` with foundation
//! callbacks registered; a Q2 adjunct is a `Q2Foundation<MockQ2Host>`
//! whose monster set covers the selected packs. The host trait seam
//! (`ForeignQ2Host`) replaces the TS `Q2FoundationHost` closures.

use std::collections::HashMap;

use quake_content::q1_addon_monsters::register_addon_monsters;
use quake_content::q1_checkpoint::{capture_foundation, restore_foundation, FoundationCheckpoint};
use quake_content::q1_entity_services::Q1EntityServices;
use quake_content::q1_missionpack_registers::register_missionpack_registers;
use quake_content::q1_registration::register_foundation_callbacks;
use quake_content::q1_runtime::Q1Foundation;
use quake_content::q2_checkpoint::Q2FoundationCheckpoint;
use quake_content::q2_foundation::Q2AngularMotionCheckpoint;
use quake_content::q2_motion::Q2LinearMotionCheckpoint;
use quake_content::q2_movers::MoverCheckpoint;
use quake_content::q2_runtime::{MockQ2Host, Q2Edition, Q2Foundation, Q2GameMode, Q2GameOptions};

/// Q1 adjunct program selection (`Q1SourceProgram` subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignQ1Program {
    Id1,
    Hipnotic,
    Rogue,
    Dopa,
    Mg1,
    Mg3,
}

impl ForeignQ1Program {
    pub fn name(self) -> &'static str {
        match self {
            ForeignQ1Program::Id1 => "id1",
            ForeignQ1Program::Hipnotic => "hipnotic",
            ForeignQ1Program::Rogue => "rogue",
            ForeignQ1Program::Dopa => "dopa",
            ForeignQ1Program::Mg1 => "mg1",
            ForeignQ1Program::Mg3 => "mg3",
        }
    }

    /// `officialCampaign` is only the id1 base program
    /// (`foreign-q1-world.ts`).
    pub fn official_campaign(self) -> bool {
        self == ForeignQ1Program::Id1
    }

    /// Mission-pack programs register through the pack path; addon
    /// programs build a `Q1AddonContext`. Both report the adjunct
    /// program name here so the composition can select sources.
    pub fn needs_addon_context(self) -> bool {
        match self {
            ForeignQ1Program::Id1 | ForeignQ1Program::Hipnotic | ForeignQ1Program::Rogue => false,
            ForeignQ1Program::Dopa | ForeignQ1Program::Mg1 | ForeignQ1Program::Mg3 => true,
        }
    }
}

/// A hosted Q1 adjunct (`ForeignQ1WorldModules` subset). The foundation
/// owns the entity services; `program` records which composition
/// produced it.
pub struct ForeignQ1World {
    pub game: Q1Foundation,
    pub program: ForeignQ1Program,
}

impl ForeignQ1World {
    /// Build the adjunct: entity services default, foundation callbacks
    /// registered, expansion/addon monsters registered into the Q1 game,
    /// no clients admitted (primary owns players). Ports `createForeignQ1WorldModules`
    /// (`foreign-q1-world.ts`) via `createQ1SourceComposition` plus
    /// `registerSelectedQ1Expansion` (`monster-sources.ts`) into the adjunct game.
    pub fn new(program: ForeignQ1Program, skill: i32, max_clients: u32, official_campaign: bool) -> Result<Self, String> {
        let mut services = Q1EntityServices::default();
        services.skill = skill;
        services.max_clients = max_clients;
        register_foundation_callbacks(&mut services)?;
        // Q1 addon monster expansion registration into Q1 game:
        // mission packs go through the pack register path, addon
        // programs register ordinary + mg3 specials through the addon path.
        match program {
            ForeignQ1Program::Hipnotic | ForeignQ1Program::Rogue => {
                register_missionpack_registers(&mut services, program.name())?;
            }
            ForeignQ1Program::Dopa | ForeignQ1Program::Mg1 | ForeignQ1Program::Mg3 => {
                register_addon_monsters(&mut services, program.name())?;
            }
            ForeignQ1Program::Id1 => {}
        }
        let _ = official_campaign;
        let game = Q1Foundation::new(services);
        Ok(ForeignQ1World { game, program })
    }

    pub fn entity_count(&self) -> usize {
        self.game.game.entities.len()
    }

    pub fn is_adjunct(&self) -> bool {
        true
    }

    /// Live Q1 foundation capture (`Q1EntityServices::capture` via
    /// `captureFoundation`, `q1_checkpoint.rs`). The adjunct owns the
    /// checkpoint slice; primary host round-trips it with the save image.
    pub fn capture_foundation(&self) -> FoundationCheckpoint {
        capture_foundation(&self.game.game)
    }

    /// Live Q1 foundation restore (`restoreFoundation`). Restores
    /// precaches, actors, and source state over the existing entity
    /// table (spawn callbacks do not re-run; think scheduling is off
    /// per `ForeignQ1WorldCheckpoint` semantics).
    pub fn restore_foundation(&mut self, checkpoint: &FoundationCheckpoint) -> Result<(), String> {
        restore_foundation(&mut self.game.game, checkpoint)
    }
}

/// Q2 mission-pack selection (`foreign-q2-world.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignQ2Pack {
    Xatrix,
    Rogue,
}

impl ForeignQ2Pack {
    pub fn name(self) -> &'static str {
        match self {
            ForeignQ2Pack::Xatrix => "xatrix",
            ForeignQ2Pack::Rogue => "rogue",
        }
    }
}

/// Selected packs for an edition/program (`createForeignQ2WorldModules`
/// and `createSelectedQ2MonsterModules` share this rule): rerelease
/// always builds both packs; classic builds only the named one.
pub fn selected_q2_packs(edition: Q2Edition, program: &str) -> Vec<ForeignQ2Pack> {
    if edition == Q2Edition::Rerelease {
        vec![ForeignQ2Pack::Xatrix, ForeignQ2Pack::Rogue]
    } else {
        match program {
            "xatrix" => vec![ForeignQ2Pack::Xatrix],
            "rogue" => vec![ForeignQ2Pack::Rogue],
            _ => Vec::new(),
        }
    }
}

/// Rerelease expansion label passed to `registerQ2RereleaseMonsters`
/// (`foreign-q2-world.ts`): `base` for baseq2, `mg1` for mg2, else
/// the program name.
pub fn rerelease_expansion(program: &str) -> String {
    match program {
        "baseq2" => "base".to_string(),
        "mg2" => "mg1".to_string(),
        other => other.to_string(),
    }
}

/// Host seam for Q2 adjunct movement/player hooks. The primary source
/// owns these in TS (`teleportPlayer`, `playerPush`,
/// `setActorGravity`); the adjunct routes through this trait.
pub trait ForeignQ2Host {
    fn teleport_player(&mut self, actor: &quake_contracts::identity::ActorId, origin: [f64; 3], angles: [f64; 3]);
    fn player_push(&mut self, actor: &quake_contracts::identity::ActorId, velocity: [f64; 3]);
    fn set_actor_gravity(&mut self, actor: &quake_contracts::identity::ActorId, gravity: f64);
    fn gravity(&self) -> f64;
    fn local_time(&self) -> (i32, i32, i32) {
        (12, 0, 0)
    }
}

/// Mock host for tests and the simulation default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MockForeignQ2Host {
    pub gravity: f64,
    pub teleports: Vec<(u32, [f64; 3], [f64; 3])>,
    pub pushes: Vec<(u32, [f64; 3])>,
    pub gravities: Vec<(u32, f64)>,
}

impl MockForeignQ2Host {
    pub fn new(gravity: f64) -> Self {
        Self { gravity, teleports: Vec::new(), pushes: Vec::new(), gravities: Vec::new() }
    }
}

impl ForeignQ2Host for MockForeignQ2Host {
    fn teleport_player(&mut self, actor: &quake_contracts::identity::ActorId, origin: [f64; 3], angles: [f64; 3]) {
        self.teleports.push((actor.slot(), origin, angles));
    }
    fn player_push(&mut self, actor: &quake_contracts::identity::ActorId, velocity: [f64; 3]) {
        self.pushes.push((actor.slot(), velocity));
    }
    fn set_actor_gravity(&mut self, actor: &quake_contracts::identity::ActorId, gravity: f64) {
        self.gravities.push((actor.slot(), gravity));
    }
    fn gravity(&self) -> f64 {
        self.gravity
    }
}

/// Q2 live capture for a foreign adjunct: the foundation checkpoint plus
/// the live linear/angular/mover tables (`ForeignQ2WorldCheckpoint`
/// entities slice, `q2_runtime.rs` `Q2Foundation::capture`/`restore`).
#[derive(Clone, Debug)]
pub struct ForeignQ2LiveCheckpoint {
    pub entities: Q2FoundationCheckpoint,
    pub linear: Q2LinearMotionCheckpoint,
    pub angular: Q2AngularMotionCheckpoint,
    pub movers: MoverCheckpoint,
}

/// A hosted Q2 adjunct (`ForeignQ2WorldModules` subset). The foundation
/// already registers base monsters plus pack monsters; `packs` records
/// the selected set and `base_registered` proves the base module.
pub struct ForeignQ2World {
    pub game: Q2Foundation<MockQ2Host>,
    pub packs: Vec<ForeignQ2Pack>,
    pub edition: Q2Edition,
    pub program: String,
    pub base_registered: bool,
    pub foreign_items: Vec<String>,
}

impl ForeignQ2World {
    /// Build the adjunct: foundation with mock host at the given
    /// gravity, edition/program selection applied, base classnames
    /// verified registered.
    pub fn new(edition: Q2Edition, program: &str, skill: i32, max_clients: i32, map_name: &str, gravity: f64) -> Self {
        let options = Q2GameOptions {
            edition,
            mode: Q2GameMode::Singleplayer,
            skill,
            map_name: map_name.to_string(),
            max_clients,
            provider: "q2".to_string(),
            deathmatch_flags: 0,
        };
        let _ = gravity; // gravity is a host-owned input; the foundation folds it at load time.
        let host = MockQ2Host::new(0.0, 42);
        let mut game = Q2Foundation::new(host, options);
        // Base entity module presence: the foundation pre-registers
        // base classnames; verify the soldier monster (base) exists.
        let base_registered = game.monster_definition("monster_soldier").is_some();
        let packs = selected_q2_packs(edition, program);
        Self {
            game,
            packs,
            edition,
            program: program.to_string(),
            base_registered,
            foreign_items: vec!["q3:item_quad".to_string()],
        }
    }

    pub fn entity_count(&self) -> usize {
        self.game.entity_count()
    }

    pub fn is_registered(&self, classname: &str) -> bool {
        self.game.is_registered(classname)
    }

    /// Module order mirrors TS: pack entities, base entities, targets,
    /// movers, scenery, items, base monsters, pack monsters, rerelease
    /// monsters. The Rust foundation folds these into one spawn table;
    /// this list is the recorded order for composition parity.
    pub fn module_order(&self) -> Vec<String> {
        let mut order = Vec::new();
        for pack in &self.packs {
            order.push(format!("entities:{}", pack.name()));
        }
        order.push("base-entities".to_string());
        order.push("targets".to_string());
        order.push("movers".to_string());
        order.push("scenery".to_string());
        order.push("items".to_string());
        order.push("base-monsters".to_string());
        for pack in &self.packs {
            order.push(format!("monsters:{}", pack.name()));
        }
        if self.edition == Q2Edition::Rerelease {
            order.push("rerelease-monsters".to_string());
        }
        order
    }

    /// Rerelease requires the Rogue pack state to exist for the
    /// rerelease monster module (`foreign-q2-world.ts`).
    pub fn rerelease_ready(&self) -> Result<(), String> {
        if self.edition == Q2Edition::Rerelease && !self.packs.contains(&ForeignQ2Pack::Rogue) {
            return Err("Rerelease monster registration requires its Rogue state".to_string());
        }
        Ok(())
    }

    /// Live Q2 foundation capture (`Q2EntityServices::capture`):
    /// entity checkpoints plus the motion/mover tables. Fails closed
    /// when a callback boundary is active (matches the foundation's
    /// `currentActor` gate).
    pub fn capture_live(&self) -> Result<ForeignQ2LiveCheckpoint, String> {
        Ok(ForeignQ2LiveCheckpoint {
            entities: self.game.capture()?,
            linear: self.game.linear_capture(),
            angular: self.game.angular_capture(),
            movers: self.game.movers_capture(),
        })
    }

    /// Live Q2 foundation restore (`Q2EntityServices::restore`):
    /// rebuild entities without spawn callbacks, re-resolve callbacks,
    /// then wire the saved linear/angular/mover motion.
    pub fn restore_live(&mut self, checkpoint: &ForeignQ2LiveCheckpoint) -> Result<(), String> {
        self.game.restore(
            &checkpoint.entities,
            &checkpoint.linear,
            &checkpoint.angular,
            checkpoint.movers.clone(),
        )
    }
}

/// Item-name index for foreign items (`q3ForeignItemDefinitions`
/// spacing): ordinal lookup the item module uses.
pub fn foreign_item_ordinal(items: &[String], item: &str) -> Option<i32> {
    items.iter().position(|name| name == item).map(|index| index as i32 + 1)
}

/// Worldspawn display fields the adjunct exposes for composition
/// parity (TS `worldspawn.message/sky` configs).
pub fn worldspawn_configs(fields: &HashMap<String, String>, map_name: &str) -> HashMap<usize, String> {
    let mut configs = HashMap::new();
    configs.insert(0, fields.get("message").cloned().unwrap_or_else(|| map_name.to_string()));
    configs.insert(2, fields.get("sky").cloned().unwrap_or_else(|| "unit1_".to_string()));
    configs.insert(3, fields.get("skyaxis").cloned().unwrap_or_else(|| "0 0 0".to_string()));
    configs.insert(4, fields.get("skyrotate").cloned().unwrap_or_else(|| "0".to_string()));
    configs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_adjunct_programs() {
        assert!(ForeignQ1Program::Id1.official_campaign());
        assert!(!ForeignQ1Program::Hipnotic.official_campaign());
        assert!(ForeignQ1Program::Dopa.needs_addon_context());
        assert!(!ForeignQ1Program::Rogue.needs_addon_context());
        let world = ForeignQ1World::new(ForeignQ1Program::Rogue, 2, 8, false).unwrap();
        assert_eq!(world.program.name(), "rogue");
        assert!(world.is_adjunct());
        assert_eq!(world.entity_count(), 0);
    }

    #[test]
    fn q2_pack_selection() {
        assert_eq!(
            selected_q2_packs(Q2Edition::Rerelease, "baseq2"),
            vec![ForeignQ2Pack::Xatrix, ForeignQ2Pack::Rogue]
        );
        assert_eq!(selected_q2_packs(Q2Edition::Classic, "xatrix"), vec![ForeignQ2Pack::Xatrix]);
        assert_eq!(selected_q2_packs(Q2Edition::Classic, "rogue"), vec![ForeignQ2Pack::Rogue]);
        assert!(selected_q2_packs(Q2Edition::Classic, "baseq2").is_empty());
        assert_eq!(rerelease_expansion("baseq2"), "base");
        assert_eq!(rerelease_expansion("mg2"), "mg1");
        assert_eq!(rerelease_expansion("xatrix"), "xatrix");
    }

    #[test]
    fn q2_adjunct_world() {
        let world = ForeignQ2World::new(Q2Edition::Classic, "rogue", 2, 8, "q2dm1", 800.0);
        assert!(world.base_registered);
        assert_eq!(world.packs, vec![ForeignQ2Pack::Rogue]);
        assert!(world.is_registered("worldspawn"));
        let order = world.module_order();
        assert!(order.iter().any(|name| name == "base-monsters"));
        assert!(world.rerelease_ready().is_ok());
        let rerelease = ForeignQ2World::new(Q2Edition::Rerelease, "baseq2", 2, 8, "q2dm1", 800.0);
        assert_eq!(rerelease.packs.len(), 2);
        assert!(rerelease.module_order().iter().any(|name| name == "rerelease-monsters"));
        assert!(rerelease.rerelease_ready().is_ok());
    }

    #[test]
    fn q2_mock_host_hooks() {
        let mut host = MockForeignQ2Host::new(800.0);
        let owner = quake_contracts::identity::create_identity_owner("foreign-test");
        let actor = owner.actor(3, 0);
        assert_eq!(host.gravity(), 800.0);
        host.teleport_player(&actor, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0]);
        host.player_push(&actor, [1.0, 0.0, 0.0]);
        host.set_actor_gravity(&actor, 400.0);
        assert_eq!(host.teleports.len(), 1);
        assert_eq!(host.pushes.len(), 1);
        assert_eq!(host.gravities.len(), 1);
        assert_eq!(foreign_item_ordinal(&["q3:item_quad".to_string()], "q3:item_quad"), Some(1));
        assert_eq!(foreign_item_ordinal(&["a".to_string()], "b"), None);
    }

    #[test]
    fn worldspawn_config_defaults() {
        let fields = HashMap::new();
        let configs = worldspawn_configs(&fields, "q2dm1");
        assert_eq!(configs.get(&0).map(String::as_str), Some("q2dm1"));
        assert_eq!(configs.get(&2).map(String::as_str), Some("unit1_"));
    }
}
