// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot director. Port of `bots/behavior/director.ts` orchestration:
//! sequences + admission-ordered output ring, round lifecycle
//! gates, scripted orders, roster resolution, and orchestration
//! checkpoint/restore. The AI/catalog/library group is assembled
//! through the round callbacks (TS `createRound`).

use std::collections::HashMap;

use quake_contracts::identity::OwnedActor;
use quake_contracts::math::Vec3;
use quake_contracts::session::{ActorCommand, SavedActorId};
use quake_foundation::{EventCursor, EventRing};

use crate::behavior::orders::{self, BotGoalStatus, BotOrder};

fn pyts_bot_clear_activate_goal_stack(_director: &mut SourceBotDirector, _client: i32) {}

pub enum RoundPhase {
    Active,
    Detached,
    Bound,
}

/// Round-owned callbacks (AI setup/loadMap/initializeBots/startFrame).
/// The round group (AI/catalog/navigation) owns its pieces in TS;
/// these close over it and need no director borrow.
pub struct DirectorRound {
    pub setup: Box<dyn FnMut() -> Result<(), String>>,
    pub load_map: Box<dyn FnMut() -> Result<(), String>>,
    pub initialize_bots: Box<dyn FnMut(bool)>,
    pub start_frame: Box<dyn FnMut(i32)>,
}

/// Game-side actor admission, snapshot/console/contents queries.
pub struct DirectorHost {
    pub allocate_client: Box<dyn Fn() -> i32>,
    pub actor: Box<dyn Fn(i32) -> Option<OwnedActor>>,
    pub encode_command: Box<
        dyn Fn(
            i32,
            &quake_contracts::protocol::UserCommand,
        ) -> (
            quake_contracts::protocol::UserCommand,
            Option<quake_contracts::gameplay::ArsenalIntent>,
        ),
    >,
    pub snapshot_entity: Box<dyn Fn(i32, u32) -> i32>,
    pub console_message: Box<dyn Fn(i32) -> Option<String>>,
    pub point_contents: Box<dyn Fn(Vec3) -> i32>,
    pub max_clients: usize,
    pub entity_count: usize,
    pub product: &'static str,
    pub provider: quake_contracts::identity::ProviderId,
    pub entity_generation: Box<dyn Fn(i32) -> Option<i64>>,
}

pub struct SourceBotDirector {
    options: DirectorOptions,
    round: DirectorRound,
    round_phase: RoundPhase,
    bsp_entities: crate::behavior::library::bsp_entities::AasBspEntities,
    sequences: HashMap<OwnedActor, u64>,
    generated: EventRing<ActorCommand>,
    generated_cursor: EventCursor,
    loaded: bool,
    closed: bool,
    running: bool,
}

pub struct DirectorOptions {
    pub host: DirectorHost,
    pub library: crate::behavior::q3::library::BotLibrary,
    pub entities: String,
    pub restoring: bool,
    /// Shared AI state store (same cell the runtime owns).
    pub states: std::rc::Rc<std::cell::RefCell<crate::behavior::q3::ai_context::GameAiContext>>,
    /// `library.moveStates.resetAvoidReach(state.ms)` boundary.
    pub reset_avoid_reach: Box<dyn Fn(i32)>,
}

impl SourceBotDirector {
    pub fn new(options: DirectorOptions, round: DirectorRound) -> Self {
        let bsp_text = options.entities.clone();
        let print: std::rc::Rc<dyn Fn(i32, &str)> = std::rc::Rc::new(|_, _| {});
        let mut bsp_entities = crate::behavior::library::bsp_entities::AasBspEntities::new(print);
        if !options.restoring {
            bsp_entities.load(&bsp_text);
        }
        let mut generated = EventRing::new(4096);
        let _ = &options;
        let generated_cursor = generated.open_cursor(false);
        SourceBotDirector {
            options,
            round,
            round_phase: RoundPhase::Active,
            bsp_entities,
            sequences: HashMap::new(),
            generated,
            generated_cursor,
            loaded: false,
            closed: false,
            running: false,
        }
    }

    fn require_live(&self) {
        if !self.loaded || self.closed || self.running {
            panic!("Bot commands require a live idle director");
        }
        if matches!(self.round_phase, RoundPhase::Active) {
        } else {
            panic!("Bot commands require a live idle director");
        }
    }

    fn require_idle(&self) {
        if !self.loaded || self.closed || self.running {
            panic!("Bot round restart requires a live idle director");
        }
    }

    fn require_drained(&self) {
        if self.generated.pending(&self.generated_cursor) != 0 {
            panic!("Bot command output from the previous source frame was not drained");
        }
    }

    pub fn load(&mut self, restart: bool) {
        if self.closed || self.loaded {
            panic!("Bot director map lifetime is already loaded or closed");
        }
        (self.round.setup)().expect("Source BotAISetup failed while loading behavior data");
        (self.round.load_map)().expect("Source BotAILoadMap failed while loading map goals");
        (self.round.initialize_bots)(restart);
        self.loaded = true;
    }

    /// Called once by the session's source frame phase; it never runs actor physics itself.
    pub fn frame(&mut self, milliseconds: i32) -> Vec<ActorCommand> {
        self.require_live();
        self.require_drained();
        self.running = true;
        (self.round.start_frame)(milliseconds);
        self.running = false;
        self.drain_commands()
    }

    fn drain_commands(&mut self) -> Vec<ActorCommand> {
        let taken = self.generated.take(&mut self.generated_cursor);
        self.generated.retire();
        taken
    }

    /// Live dispatch composing the director frame with a real
    /// `GameAi`: runs `GameAi.startFrame` through `host` (per-bot
    /// `botDeathmatchAI` thinking — goal selection, AAS route
    /// search/traversal, combat — then `botUpdateInput` emission),
    /// whose user commands the host admits back through
    /// [`admit_bot_command`](Self::admit_bot_command), and drains
    /// the admitted `ActorCommand`s. Mirrors `frame` plus the TS
    /// `createRound` user-command wiring (`ai.startFrame` drives
    /// `userCommand`, which encodes and admits into the ring).
    pub fn frame_with_ai<H>(
        &mut self,
        ai: &mut crate::behavior::q3::ai_main::GameAi,
        host: &mut H,
        milliseconds: i32,
    ) -> Vec<ActorCommand>
    where
        H: crate::behavior::q3::ai_main::AiHost
            + crate::behavior::q3::ai_main::BotFrameHost
            + crate::behavior::q3::ai_main::DeathmatchHost
            + crate::behavior::q3::ai_combat::EventHost
            + crate::behavior::q3::ai_combat::SnapshotHost
            + crate::behavior::q3::ai_combat::PlayerStateHost
            + crate::behavior::q3::ai_navigation::MovementHost
            + crate::behavior::q3::ai_navigation::AlternativeRouteHost
            + crate::behavior::q3::ai_decision::LtgHost
            + crate::behavior::q3::ai_decision::DecisionHost,
    {
        self.require_live();
        self.require_drained();
        self.running = true;
        let _ = ai.start_frame(host, milliseconds);
        self.running = false;
        self.drain_commands()
    }

    /// Live-loop emission: resolve the client to its admitted
    /// actor and admit one movement/attack command into the
    /// output ring. Frame hosts call this from their
    /// `BotFrameHost::send_user_command` seam, mirroring the TS
    /// `createRound` `userCommand` closure (actor resolution,
    /// sequence bump, encode, admit).
    pub fn admit_bot_command(
        &mut self,
        client: i32,
        command: &quake_contracts::protocol::UserCommand,
    ) {
        let Some(actor) = (self.options.host.actor)(client) else {
            panic!(
                "Bot command has no admitted shared actor for client {}",
                client
            );
        };
        if !self.sequences.contains_key(&actor) {
            self.sequences.insert(actor.clone(), 0);
        }
        self.signal_actor_command(&actor, command);
    }

    pub fn signal_actor_command(
        &mut self,
        actor: &OwnedActor,
        command: &quake_contracts::protocol::UserCommand,
    ) {
        if self.closed {
            panic!("Bot command has no admitted shared actor");
        }
        if !self.sequences.contains_key(actor) {
            panic!("Bot command has no admitted shared actor");
        }
        let sequence = *self.sequences.get(actor).expect("present");
        self.sequences.insert(actor.clone(), sequence + 1);
        let (encoded, arsenal) = (self.options.host.encode_command)(0, command);
        self.generated.admit(ActorCommand {
            actor: actor.id().clone(),
            source: quake_contracts::session::CommandSource::Bot {
                provider: self.options.host.provider.clone(),
            },
            sequence: sequence as f64,
            angle_space: None,            command: encoded,
            arsenal,
        });
    }

    pub fn checkpoint_orchestration(&self) -> serde_json::Value {
        if !self.loaded || self.closed || self.running {
            panic!("Bot director checkpoint requires a completed frame in a live map");
        }
        self.require_drained();
        let sequences: Vec<serde_json::Value> = self
            .sequences
            .iter()
            .map(|(actor, next)| {
                serde_json::json!({
                    "actor": { "slot": actor.id().slot(), "generation": actor.id().generation() },
                    "owner": actor.owner().to_string(),
                    "next": next,
                })
            })
            .collect();
        serde_json::json!({ "version": 1, "sequences": sequences })
    }

    pub fn restore_orchestration(
        &mut self,
        value: &serde_json::Value,
        resolve: &dyn Fn(&SavedActorId) -> Option<OwnedActor>,
    ) {
        use quake_persistence::save_value::SaveReader;
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let reader = SaveReader::with_path(value, "bot.director.orchestration");
        let version: Result<i64, String> = (|| {
            let cell = reader.field("version").map_err(err.clone())?;
            cell.integer(1).map_err(err.clone())
        })();
        if !self.loaded || self.closed {
            panic!("Restore bot director orchestration only after its child owners are live");
        }
        self.require_drained();
        if version.unwrap_or(0) != 1 {
            panic!("Unsupported bot director orchestration version");
        }
        let entries: Result<Vec<(u32, u32, i64)>, String> = (|| {
            let cell = reader.field("sequences").map_err(err.clone())?;
            cell.list(|entry| {
                let actor_cell = entry.field("actor")?;
                let slot = actor_cell.field("slot")?.integer(0)? as u32;
                let generation = actor_cell.field("generation")?.integer(0)? as u32;
                let next = entry.field("next")?.integer(0)?;
                Ok((slot, generation, next))
            })
            .map_err(err.clone())
        })();
        let mut sequences = HashMap::new();
        for (slot, generation, next) in entries.unwrap_or_default() {
            if next < 0 {
                panic!("Invalid saved bot command sequence");
            }
            let saved = SavedActorId { slot, generation };
            let Some(actor) = resolve(&saved) else {
                panic!("Saved bot sequence has an invalid or duplicate actor");
            };
            if sequences.contains_key(&actor) {
                panic!("Saved bot sequence has an invalid or duplicate actor");
            }
            let mut connected = false;
            for client in 0..self.options.host.max_clients {
                if (self.options.host.actor)(client as i32) == Some(actor.clone()) {
                    connected = true;
                    break;
                }
            }
            if !connected {
                panic!("Saved bot command sequence has no restored transport connection");
            }
            sequences.insert(actor, next as u64);
        }
        self.sequences = sequences;
    }

    pub fn roster(&self) -> Vec<(OwnedActor, i32)> {
        let mut roster = Vec::new();
        for client in 0..self.options.host.max_clients {
            if let Some(actor) = (self.options.host.actor)(client as i32) {
                roster.push((actor, client as i32));
            }
        }
        roster
    }

    fn order_state_ok(&self, client: i32) -> bool {
        self.loaded
            && !self.closed
            && client >= 0
            && (client as usize) < self.options.host.max_clients
            && (self.options.host.actor)(client).is_some()
            && self
                .options
                .states
                .borrow()
                .states
                .get(client as usize)
                .is_some_and(|state| state.inuse)
    }

    pub fn request_move_to_point(&mut self, client: i32, point: Vec3) -> BotGoalStatus {
        if ![point.x, point.y, point.z].iter().all(|v| v.is_finite()) {
            return 0;
        }
        self.set_order(client, orders::BotOrder::Point { point })
    }

    pub fn request_follow_entity(&mut self, client: i32, entity: i32) -> BotGoalStatus {
        if entity < 0 || entity as usize >= self.options.host.entity_count {
            return 0;
        }
        // presence/generation come from the host world read
        let generation = (self.options.host.entity_generation)(entity);
        if generation.is_none() {
            return 0;
        }
        let generation = generation.unwrap_or(0);
        self.set_order(
            client,
            orders::BotOrder::Follow {
                entity: orders::BotOrderEntity {
                    number: entity,
                    generation,
                },
            },
        )
    }

    pub fn clear_goal(&mut self, client: i32) {
        if !self.order_state_ok(client) {
            return;
        }
        let mut states = self.options.states.borrow_mut();
        let Some(state) = states.states.get_mut(client as usize) else {
            return;
        };
        if state.scripted_order.is_none() {
            return;
        }
        let was_active = orders::bot_order_active(state.scripted_order.as_ref());
        drop(states);
        if was_active {
            self.clear_activate_and_reset(client);
        }
        {
            let mut states = self.options.states.borrow_mut();
            if let Some(state) = states.states.get_mut(client as usize) {
                state.scripted_order = None;
            }
        }
        let ms = self
            .options
            .states
            .borrow()
            .states
            .get(client as usize)
            .map(|state| state.ms)
            .unwrap_or(0);
        (self.options.reset_avoid_reach)(ms);
    }

    fn clear_activate_and_reset(&mut self, client: i32) {
        pyts_bot_clear_activate_goal_stack(self, client);
        let mut states = self.options.states.borrow_mut();
        if let Some(state) = states.states.get_mut(client as usize) {
            if state.ai_node == Some(crate::behavior::q3::ai_state::AiNode::SeekActivateEntity) {
                state.ai_node = Some(crate::behavior::q3::ai_state::AiNode::SeekLtg);
            }
        }
    }

    pub fn goal_status(&mut self, client: i32) -> BotGoalStatus {
        if !self.order_state_ok(client) {
            return 0;
        }
        let order = {
            let states = self.options.states.borrow();
            let Some(state) = states.states.get(client as usize) else {
                return 0;
            };
            state.scripted_order
        };
        let Some(order) = order else {
            return 0;
        };
        if let orders::BotOrder::Follow { entity } = order.order {
            let generation = (self.options.host.entity_generation)(entity.number);
            if generation != Some(entity.generation) {
                let mut states = self.options.states.borrow_mut();
                if let Some(state) = states.states.get_mut(client as usize) {
                    if let Some(active) = &mut state.scripted_order {
                        active.progress = orders::BotOrderProgress::Error;
                    }
                }
            }
        }
        let states = self.options.states.borrow();
        let Some(state) = states.states.get(client as usize) else {
            return 0;
        };
        orders::bot_order_status(state.scripted_order.as_ref())
    }

    fn set_order(&mut self, client: i32, order: BotOrder) -> BotGoalStatus {
        if !self.order_state_ok(client) {
            return 0;
        }
        {
            let same = {
                let states = self.options.states.borrow();
                states
                    .states
                    .get(client as usize)
                    .and_then(|state| state.scripted_order.as_ref())
                    .is_some_and(|active| orders::same_bot_order(&active.order, &order))
            };
            if same {
                return self.goal_status(client);
            }
        }
        self.clear_activate_and_reset(client);
        {
            let mut states = self.options.states.borrow_mut();
            if let Some(state) = states.states.get_mut(client as usize) {
                state.scripted_order = Some(orders::BotOrderState {
                    order,
                    progress: orders::BotOrderProgress::InProgress,
                });
            }
        }
        let ms = self
            .options
            .states
            .borrow()
            .states
            .get(client as usize)
            .map(|state| state.ms)
            .unwrap_or(0);
        (self.options.reset_avoid_reach)(ms);
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::{create_identity_owner, OwnedActor};

    fn owner_actor(slot: u32, generation: u32) -> OwnedActor {
        let owner = create_identity_owner("director-test");
        owner.owned_actor(owner.actor(slot, generation), "prov".to_string())
    }

    fn script_host(actor_map: Vec<Option<OwnedActor>>) -> DirectorHost {
        let engine = create_identity_owner("x");
        let _ = engine;
        DirectorHost {
            allocate_client: Box::new(|| 0),
            actor: Box::new(move |client: i32| {
                actor_map.get(client as usize).cloned().unwrap_or(None)
            }),
            encode_command: Box::new(|_, command| (command.clone(), None)),
            snapshot_entity: Box::new(|_, _| 0),
            console_message: Box::new(|_| None),
            point_contents: Box::new(|_| 0),
            entity_generation: Box::new(|_| Some(1)),
            max_clients: 4,
            entity_count: 1024,
            product: "baseq3",
            provider: "prov".to_string(),
        }
    }

    fn round(setup_ok: bool) -> DirectorRound {
        DirectorRound {
            setup: Box::new(move || {
                if setup_ok {
                    Ok(())
                } else {
                    Err("setup".to_string())
                }
            }),
            load_map: Box::new(|| Ok(())),
            initialize_bots: Box::new(|_| {}),
            start_frame: Box::new(|_| {}),
        }
    }

    struct StubRandom {
        counter: i64,
    }

    impl crate::behavior::library::weights::BotRandom for StubRandom {
        fn next_int(&mut self) -> i64 {
            self.counter = (self.counter + 1) % 32768;
            self.counter
        }
    }

    fn director(actor_map: Vec<Option<OwnedActor>>) -> SourceBotDirector {
        let library = crate::behavior::q3::library::BotLibrary::new(
            crate::behavior::q3::library::SourceBotLibraryOptions {
                files: std::rc::Rc::new(|_: &str| None),
                random: std::rc::Rc::new(std::cell::RefCell::new(StubRandom { counter: 0 })),
                debug: false,
                print: std::rc::Rc::new(|_, _| {}),
                client_command: std::rc::Rc::new(|_, _| {}),
                open_log: std::rc::Rc::new(|_: &str| Err("open fail".to_string())),
                resume_log: None,
            },
        );
        SourceBotDirector::new(
            DirectorOptions {
                host: script_host(actor_map),
                library,
                entities: String::new(),
                restoring: true,
                states: std::rc::Rc::new(std::cell::RefCell::new(
                    crate::behavior::q3::ai_context::GameAiContext::new(),
                )),
                reset_avoid_reach: Box::new(|_| {}),
            },
            round(true),
        )
    }

    #[test]
    fn load_and_orders_gated() {
        let actor = owner_actor(4, 1);
        let mut director = director(vec![Some(actor.clone()), None, None, None]);
        // order before load -> state store has no client -> 0
        assert_eq!(
            director.request_move_to_point(
                0,
                Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0
                }
            ),
            0
        );
        director.load(false);
        assert!(director.loaded);
        // inuse state publishes the order
        let states = director.options.states.clone();
        {
            let mut context = states.borrow_mut();
            let state = context.states.acquire(0);
            state.inuse = true;
            state.client = 0;
        }
        assert_eq!(
            director.request_move_to_point(
                0,
                Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0
                }
            ),
            2
        );
        assert_eq!(director.goal_status(0), 2);
        director.clear_goal(0);
        assert_eq!(director.goal_status(0), 0);
        // NaN point rejected
        assert_eq!(
            director.request_move_to_point(
                0,
                Vec3 {
                    x: f32::NAN,
                    y: 0.0,
                    z: 0.0
                }
            ),
            0
        );
        // follow with bad entity rejected
        assert_eq!(director.request_follow_entity(0, -1), 0);
        // checkpoint sequences roundtrip
        let saved = director.checkpoint_orchestration();
        assert_eq!(saved["version"], 1);
    }

    #[test]
    #[should_panic(expected = "Bot director map lifetime is already loaded or closed")]
    fn double_load_panics() {
        let actor = owner_actor(4, 1);
        let mut director = director(vec![Some(actor), None, None, None]);
        director.load(false);
        director.load(false);
    }
}
