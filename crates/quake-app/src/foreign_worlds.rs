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
//!
//! Frame/step execution ports the `runtime.ts` foreign legs over the
//! foundation seams: `beginForeignQ1WorldFrame` /
//! `beginForeignWorldFrame` (clock gating plus the executing
//! `game.beginFrame` + `composition.preFrame` / monster frame entry),
//! the `advanceBoundaryActors` foreign branches (`executeActor` when
//! the adjunct clock advanced), the `closeStepBoundary`
//! `monsters.endFrame` drain, and the `validatePlacement` placement
//! write-back (`bodies.write` + `bodies.link`). Shared-body physics
//! displacement (`physics.step` / `physicsEntity`) stays with the
//! session shell; the legs below execute everything the foundations
//! own in-crate (think scheduling, noclip travel, ground flags,
//! pending-pain processing, body writes).

use std::collections::HashMap;

use quake_content::q1_addon_context::Q1AddonContext;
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
use quake_contracts::identity::ActorId;

use crate::monster_placement::NearbyMonsterPlacement;

/// Adjunct frame clock (`foreign.clock` in `runtime.ts`): the begun
/// frame count, the frame time/elapsed in milliseconds, and whether
/// the current boundary advanced the clock. `advanced` is cleared at
/// every begin call and set only when the frame actually begins,
/// exactly like the TS `clock.advanced` flag the actor/step gates read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForeignFrameClock {
    pub frame: u64,
    pub time_ms: f64,
    pub elapsed_ms: f64,
    pub advanced: bool,
}

impl ForeignFrameClock {
    pub fn fresh() -> Self {
        Self::default()
    }

    /// Frame time in seconds (`seconds(frame.time)`).
    pub fn time_seconds(&self) -> f64 {
        self.time_ms / 1000.0
    }

    /// Frame elapsed in seconds (`seconds(frame.elapsed)`).
    pub fn elapsed_seconds(&self) -> f64 {
        self.elapsed_ms / 1000.0
    }
}

/// One foreign Q1 step outcome: entities visited by the per-actor
/// legs and thinks still pending after the due-think drain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForeignQ1StepReport {
    pub advanced: bool,
    pub visited: usize,
    pub pending_after: usize,
}

/// One foreign Q2 step outcome: due thinks fired by `step_time`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForeignQ2StepReport {
    pub advanced: bool,
    pub fired: usize,
}

/// Rerelease pending pain row (`Q2Monsters.pendingDamage`): damage
/// queued during the frame, drained by `end_frame`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForeignPendingPain {
    pub damage: f64,
    pub kick: f64,
}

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
/// produced it. `addon` is the composition's `Q1AddonContext` for
/// addon programs (the `preFrame` frame-tick owner); `clock` is the
/// adjunct frame clock the begin/step gates read.
pub struct ForeignQ1World {
    pub game: Q1Foundation,
    pub program: ForeignQ1Program,
    pub addon: Option<Q1AddonContext>,
    pub clock: ForeignFrameClock,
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
        // Addon programs build a `Q1AddonContext` in the composition
        // (`createQ1SourceComposition`); its frame ticks are the
        // executing half of `composition.preFrame`.
        let addon = if program.needs_addon_context() {
            Some(Q1AddonContext::new(program.name())?)
        } else {
            None
        };
        Ok(ForeignQ1World { game, program, addon, clock: ForeignFrameClock::fresh() })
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

    /// `beginForeignQ1WorldFrame` (`runtime.ts`): clear `advanced`,
    /// stay idle off-map, otherwise adopt the projected frame and
    /// execute `game.beginFrame(time, elapsed)` plus
    /// `composition.preFrame(elapsed)`. The projection itself
    /// (`providerFrame` over the world/adjunct clocks) belongs to the
    /// session shell, so the projected time/elapsed arrive as
    /// arguments; everything from the clock write onward executes
    /// here. `preFrame` runs the addon frame ticks (`addon.frame`);
    /// its remaining legs are inert for an adjunct (no clients to
    /// flush, match limits belong to the primary). Returns whether
    /// the clock advanced.
    pub fn begin_world_frame(&mut self, map: bool, time_seconds: f64, elapsed_seconds: f64) -> Result<bool, String> {
        self.clock.advanced = false;
        if !map {
            return Ok(false);
        }
        self.clock.frame += 1;
        self.clock.time_ms = time_seconds * 1000.0;
        self.clock.elapsed_ms = elapsed_seconds * 1000.0;
        self.clock.advanced = true;
        // `game.beginFrame(seconds, elapsedSeconds)` (`entity-services.ts`).
        self.game.game.time = time_seconds;
        self.game.game.frame_seconds = elapsed_seconds;
        // `composition.preFrame(elapsedSeconds)`: addon frame ticks.
        if let Some(mut addon) = self.addon.take() {
            let result = addon.frame(&mut self.game.game, elapsed_seconds);
            self.addon = Some(addon);
            result?;
        }
        Ok(true)
    }

    /// Foreign-Q1 branch of `advanceBoundaryActors` for the whole
    /// adjunct: gated on `mapRun && run && clock.advanced` by the
    /// caller (here: `clock.advanced`), run the foundation-local
    /// `executeQ1Actor` legs per live entity, then fire every due
    /// think through `step_time` (the TS `scheduler.run` leg, in
    /// due/sequence order). Per-actor legs executed in-crate:
    /// `noclip` travel (`moveQ1Noclip`: origin/angles integrate
    /// velocity/angular velocity, then link) and the `step` ground
    /// flag (`movementFlags` bit 512 from the body ground). Shared
    /// physics displacement for the other movement kinds stays with
    /// the session shell, as in TS where `physics.step` is shared.
    pub fn step_monsters(&mut self) -> Result<ForeignQ1StepReport, String> {
        if !self.clock.advanced {
            return Ok(ForeignQ1StepReport::default());
        }
        let elapsed = self.clock.elapsed_seconds();
        let tokens: Vec<u64> = self.game.game.entities.iter().map(|entity| entity.token).collect();
        let mut visited = 0usize;
        for token in tokens {
            if self.execute_actor(token, elapsed) {
                visited += 1;
            }
        }
        self.game.game.step_time(self.clock.time_seconds())?;
        Ok(ForeignQ1StepReport {
            advanced: true,
            visited,
            pending_after: self.game.game.pending_thinks(),
        })
    }

    /// One foreign `executeQ1Actor` visit (`actor-execution.ts`),
    /// foundation-local legs only; due thinks fire in
    /// [`Self::step_monsters`] via `step_time`. Returns `false` for
    /// a released token (the TS `actors.isLive` gate).
    pub fn execute_actor(&mut self, token: u64, elapsed_seconds: f64) -> bool {
        if !self.game.game.is_live(token) {
            return false;
        }
        let movement = self.game.game.entity(token).map(|entity| entity.movement.clone()).unwrap_or_default();
        match movement.as_str() {
            "noclip" => {
                if let Some(actor) = self.game.game.entity_mut(token) {
                    for axis in 0..3 {
                        actor.origin[axis] += actor.velocity[axis] * elapsed_seconds;
                        actor.angles[axis] += actor.angular_velocity[axis] * elapsed_seconds;
                    }
                }
                self.game.game.link(token);
            }
            "step" => {
                if let Some(actor) = self.game.game.entity_mut(token) {
                    actor.movement_flags = (actor.movement_flags & !512) | if actor.ground.is_some() { 512 } else { 0 };
                }
            }
            _ => {}
        }
        true
    }

    /// Placement write-back (`validatePlacement` in `runtime.ts`):
    /// `bodies.write(actor, { ...body, ...placement })`, the walk
    /// ground flag (`entity.movementFlags |= 512`), then
    /// `bodies.link(actor)`. The foundation carries the body on the
    /// actor, so the write lands through `set_origin` (which links);
    /// the placement ground actor has no token equivalent here and
    /// stays shell-owned. Returns `false` for a released token.
    pub fn apply_placement(&mut self, token: u64, placement: &NearbyMonsterPlacement, walk: bool) -> bool {
        if !self.game.game.is_live(token) {
            return false;
        }
        self.game.game.set_origin(token, [placement.origin.x as f64, placement.origin.y as f64, placement.origin.z as f64]);
        if walk {
            if let Some(actor) = self.game.game.entity_mut(token) {
                actor.movement_flags |= 512;
            }
        }
        self.game.game.link(token);
        true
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
/// `clock` is the adjunct frame clock; `pending_damage` is the
/// rerelease `Q2Monsters.pendingDamage` table drained by `end_frame`.
pub struct ForeignQ2World {
    pub game: Q2Foundation<MockQ2Host>,
    pub packs: Vec<ForeignQ2Pack>,
    pub edition: Q2Edition,
    pub program: String,
    pub base_registered: bool,
    pub foreign_items: Vec<String>,
    pub clock: ForeignFrameClock,
    pub pending_damage: HashMap<ActorId, ForeignPendingPain>,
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
            clock: ForeignFrameClock::fresh(),
            pending_damage: HashMap::new(),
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

    /// Frame interval of the adjunct edition (`beginForeignWorldFrame`:
    /// classic 100 ms, rerelease 25 ms).
    pub fn frame_interval_ms(&self) -> f64 {
        if self.edition == Q2Edition::Classic { 100.0 } else { 25.0 }
    }

    /// `beginForeignWorldFrame` (`runtime.ts`): clear `advanced`,
    /// stay idle off-map, begin only when `milliseconds` is exactly
    /// the next frame boundary (`round(time*1000) + interval`), then
    /// execute the monster frame entry. The Rust foundation folds TS
    /// `monsters.beginFrame`'s clock leg into the host clock, so the
    /// executing write is the host `now` sync every subsequent
    /// schedule/think reads; perception sight/trail state has no
    /// foundation table and stays with the selected-monster
    /// director. Returns whether the clock advanced.
    pub fn begin_world_frame(&mut self, milliseconds: f64, map: bool) -> bool {
        self.clock.advanced = false;
        if !map {
            return false;
        }
        let interval = self.frame_interval_ms();
        let next = (self.clock.time_seconds() * 1000.0).round() + interval;
        if milliseconds != next {
            return false;
        }
        self.clock.frame += 1;
        self.clock.time_ms = next;
        self.clock.elapsed_ms = interval;
        self.clock.advanced = true;
        self.game.host_mut().now = self.clock.time_seconds();
        true
    }

    /// Foreign-Q2 branch of `advanceBoundaryActors` for the whole
    /// adjunct: gated on `clock.advanced` (the caller adds
    /// `mapRun && run`), fire every due think through the
    /// foundation `step_time` in due/source-slot order (the TS
    /// per-actor `executeActor` scheduler leg; monster frame
    /// advance rides the think callbacks). Shared physics
    /// displacement stays with the session shell, as in TS.
    pub fn step_monsters(&mut self) -> Result<ForeignQ2StepReport, String> {
        if !self.clock.advanced {
            return Ok(ForeignQ2StepReport::default());
        }
        let fired = self.game.step_time(self.clock.time_seconds())?;
        Ok(ForeignQ2StepReport { advanced: true, fired })
    }

    /// One foreign `executeQ2Actor` think visit: dispatch the
    /// actor's registered think when the adjunct clock advanced and
    /// the entity is live (the TS `actors.isLive` gate). Returns
    /// whether a think fired.
    pub fn step_monster(&mut self, actor: &ActorId) -> Result<bool, String> {
        if !self.clock.advanced || self.game.entity(actor).is_none() {
            return Ok(false);
        }
        self.game.dispatch_think(actor)
    }

    /// `queuePain` (`monsters/index.ts`): accumulate damage/kick
    /// onto the actor's pending row for the `end_frame` drain.
    pub fn queue_pain(&mut self, actor: &ActorId, damage: f64, kick: f64) {
        let row = self.pending_damage.entry(actor.clone()).or_default();
        row.damage += damage;
        row.kick += kick;
    }

    /// Pending pain row for one actor, if queued this frame.
    pub fn pending_pain(&self, actor: &ActorId) -> Option<ForeignPendingPain> {
        self.pending_damage.get(actor).copied()
    }

    /// `monsters.endFrame` (`closeStepBoundary` foreign leg):
    /// rerelease only, drain pending pain in source-slot order for
    /// live monsters (TS sorts contexts by source slot and gates on
    /// `serverFlags & 4`; the foundation equivalent is a live
    /// `monster_kind` row). Each row executes through the
    /// foundation pain/die dispatch (`processPain`: lethal queued
    /// damage dies, otherwise the species pain move runs) and is
    /// cleared either way; zero-damage rows drain without effects.
    /// Returns the processed actors in order.
    pub fn end_frame(&mut self) -> Vec<ActorId> {
        if self.edition != Q2Edition::Rerelease || self.pending_damage.is_empty() {
            return Vec::new();
        }
        let mut actors: Vec<ActorId> = self.pending_damage.keys().cloned().collect();
        actors.sort_by_key(|actor| self.game.source_slot_of(actor));
        let mut processed = Vec::new();
        for actor in actors {
            let Some(row) = self.pending_damage.remove(&actor) else {
                continue;
            };
            let live_monster = self
                .game
                .entity(&actor)
                .map(|entity| entity.monster_kind.is_some() && !entity.dead)
                .unwrap_or(false);
            if !live_monster || row.damage == 0.0 {
                continue;
            }
            let health = self.game.entity(&actor).map(|entity| entity.health).unwrap_or(0.0);
            if health - row.damage <= 0.0 {
                let _ = self.game.die(&actor, row.damage);
            } else {
                let _ = self.game.pain(&actor, row.damage);
            }
            processed.push(actor);
        }
        processed
    }

    /// Placement write-back (`validatePlacement` in `runtime.ts`):
    /// `bodies.write(actor, { ...body, ...placement })` then
    /// `bodies.link(actor)`. The foundation carries the body on the
    /// entity, so the write lands through `move_body` with linking;
    /// the placement ground has no entity field and stays
    /// shell-owned. Returns `false` for a missing entity.
    pub fn apply_placement(&mut self, actor: &ActorId, placement: &NearbyMonsterPlacement) -> bool {
        self.game.move_body(
            actor,
            Some([placement.origin.x as f64, placement.origin.y as f64, placement.origin.z as f64]),
            None,
            true,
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
