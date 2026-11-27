// NEEDS-LIB-REGISTRATION: pub mod app_q3_source; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 application source transport.
//! Port of `src/app/bootstrap/q3-client/source.ts` (`ApplicationQ3Source`):
//! one seat's local server transport retains the same snapshot and
//! command rings as cgame. Copies the source-pool presentation state
//! into the network snapshot history (`PlayerStateRecord` transport),
//! rebroadcasts configstring deltas as reliable server commands,
//! filters `q3-source` server-command events for the local seat,
//! and appends player commands through the prediction adapter or the
//! native Q3 movement leg.

use std::collections::HashMap;

use quake_content::game_state::UserCommand as ContentUserCommand;
use quake_content::q3_prediction::{ClientCommandHistory, PredCommand};
use quake_content::PlayerStateRecord;
use quake_contracts::common::CommandDialect;
use quake_contracts::identity::ActorId;
use quake_contracts::protocol::{Q3UserCommand, UserCommand as ProtocolUserCommand};
use quake_contracts::session::{
    ActorCommand, Q3SourceEvent, SimulationPresentation, SimulationPresentationEvent,
};
use quake_core::command_text::{tokenize_command, CommandTextMode};
use quake_network::q3_snapshot::Snapshot;
use quake_network::q3_state::{PlayerState as NetworkPlayerState, Product as NetworkProduct};
use quake_network::q3_visibility::VisibleEntities;

use crate::q3_presentation::Q3SourcePresentationState;

/// Configstring storage count (`new Array(1024)`).
pub const CONFIGSTRING_COUNT: usize = 1024;
/// Area mask storage in bytes (`new Uint8Array(32)`).
pub const AREA_MASK_BYTES: usize = 32;
/// Snapshot history retention (`delete number - 32`).
pub const SNAPSHOT_HISTORY_DEPTH: i32 = 32;
/// Reliable command retention (`delete reliable - 64`).
pub const RELIABLE_WINDOW: i32 = 64;
/// Snapshot restart epoch bit (`0 | 4`).
pub const SNAPSHOT_SERVER_BIT_NONE: i32 = 0;
/// Snapshot restart epoch bit (`0 | 4`).
pub const SNAPSHOT_SERVER_BIT_RESTART: i32 = 4;

/// `sourceMode` for the local transport (`"live"`).
pub const SOURCE_MODE: &str = "live";

fn transport_player(source: &PlayerStateRecord) -> NetworkPlayerState {
    let product = if source.product == "missionpack" {
        NetworkProduct::Missionpack
    } else {
        NetworkProduct::Baseq3
    };
    let mut output =
        NetworkPlayerState::zero(product, source.pm_type, source.weapon, source.weapon_state);
    output.command_time = source.command_time;
    output.pm_type = source.pm_type;
    output.bob_cycle = source.bob_cycle;
    output.pm_flags = source.pm_flags;
    output.pm_time = source.pm_time;
    output.origin = source.origin;
    output.velocity = source.velocity;
    output.weapon_time = source.weapon_time;
    output.gravity = source.gravity;
    output.speed = source.speed;
    output.delta_angles = source.delta_angles;
    output.ground_entity_num = source.ground_entity_num;
    output.legs_timer = source.legs_timer;
    output.legs_anim = source.legs_anim;
    output.torso_timer = source.torso_timer;
    output.torso_anim = source.torso_anim;
    output.movement_dir = source.movement_dir;
    output.grapple_point = source.grapple_point;
    output.e_flags = source.e_flags;
    output.event_sequence = source.event_sequence;
    for index in 0..2 {
        output.events.set(index, source.events.get(index));
        output.event_parms.set(index, source.event_parms.get(index));
    }
    output.external_event = source.external_event;
    output.external_event_parm = source.external_event_parm;
    output.external_event_time = source.external_event_time;
    output.client_num = source.client_num;
    output.weapon = source.weapon;
    output.weapon_state = source.weapon_state;
    output.viewangles = source.viewangles;
    output.viewheight = source.viewheight;
    output.damage_event = source.damage_event;
    output.damage_yaw = source.damage_yaw;
    output.damage_pitch = source.damage_pitch;
    output.damage_count = source.damage_count;
    for index in 0..16 {
        output.stats.set(index, source.stats.get(index));
        output.persistant.set(index, source.persistant.get(index));
        output.powerups.set(index, source.powerups.get(index));
        output.ammo.set(index, source.ammo.get(index));
    }
    output.generic1 = source.generic1;
    output.loop_sound = source.loop_sound;
    output.jumppad_ent = source.jumppad_ent;
    output.ping = source.ping;
    output.pmove_framecount = source.pmove_framecount;
    output.jumppad_frame = source.jumppad_frame;
    output.entity_event_sequence = source.entity_event_sequence;
    output.product = product;
    output
}

fn content_user_command_to_pred(command: &ContentUserCommand) -> PredCommand {
    PredCommand {
        server_time: command.server_time,
        angles: [
            command.angles.x as f64,
            command.angles.y as f64,
            command.angles.z as f64,
        ],
        buttons: command.buttons,
        weapon: command.weapon,
        forward: command.forwardmove,
        right: command.rightmove,
        up: command.upmove,
    }
}

fn q3_protocol_to_pred(command: &Q3UserCommand) -> PredCommand {
    PredCommand {
        server_time: command.server_time_milliseconds.trunc() as i32,
        angles: [
            command.angle_words[0] as f64,
            command.angle_words[1] as f64,
            command.angle_words[2] as f64,
        ],
        buttons: command.buttons.trunc() as i32,
        weapon: command.weapon.trunc() as i32,
        forward: command.forward_move.trunc() as i32,
        right: command.right_move.trunc() as i32,
        up: command.up_move.trunc() as i32,
    }
}

/// Current snapshot identity (`SnapshotSource::current`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotCurrent {
    pub number: i32,
    pub server_time: i64,
}

/// One seat's local server transport (`ApplicationQ3Source`).
pub struct ApplicationQ3Source<Select, SourceActor, PredictionCommand, LevelShot> {
    current_actor: ActorId,
    select: Select,
    source_actor: SourceActor,
    prediction_command: Option<PredictionCommand>,
    level_shot: Option<LevelShot>,
    /// Prediction command ring (`commands` in TS).
    pub commands: ClientCommandHistory,
    snapshots: HashMap<i32, Snapshot>,
    server_commands: HashMap<i32, Vec<String>>,
    actors: HashMap<i32, ActorId>,
    strings: Vec<String>,
    applied_strings: Vec<String>,
    configstring_scratch: Vec<String>,
    number: i32,
    reliable: i32,
    sequence: i64,
    command_sequence: i64,
    level_shot_sequence: i32,
    snapshot_server_bit: i32,
    pending_round_time: Option<i64>,
    product: String,
    /// World time (`time` in TS).
    pub time: i64,
    /// Source client slot (`clientNumber` in TS).
    pub client_number: i32,
}

impl<Select, SourceActor, PredictionCommand, LevelShot>
    ApplicationQ3Source<Select, SourceActor, PredictionCommand, LevelShot>
where
    Select:
        FnMut(&NetworkPlayerState, &Q3SourcePresentationState) -> Result<VisibleEntities, String>,
    SourceActor: Fn(i32) -> Option<ActorId>,
    PredictionCommand: Fn(&ActorCommand, i64) -> ContentUserCommand,
    LevelShot: FnMut(),
{
    /// `new` in `source.ts`: bind the current actor, seed configstrings
    /// and publish the initial snapshot.
    pub fn new(
        current_actor: ActorId,
        initial: Q3SourcePresentationState,
        select: Select,
        source_actor: SourceActor,
        prediction_command: Option<PredictionCommand>,
        level_shot: Option<LevelShot>,
    ) -> Result<Self, String> {
        let client = initial
            .clients
            .iter()
            .find(|client| client.actor.equals(&current_actor))
            .ok_or_else(|| "Q3 presentation seat has no source player".to_string())?;
        let client_number = client.slot;
        let product = initial.product.clone();
        let mut strings = vec![String::new(); CONFIGSTRING_COUNT];
        let mut applied_strings = vec![String::new(); CONFIGSTRING_COUNT];
        for (index, value) in &initial.configstrings {
            let idx = *index as usize;
            if idx < CONFIGSTRING_COUNT {
                strings[idx] = value.clone();
                applied_strings[idx] = value.clone();
            }
        }
        let mut source = Self {
            current_actor,
            select,
            source_actor,
            prediction_command,
            level_shot,
            commands: ClientCommandHistory::new(),
            snapshots: HashMap::new(),
            server_commands: HashMap::new(),
            actors: HashMap::new(),
            strings,
            applied_strings,
            configstring_scratch: vec![String::new(); CONFIGSTRING_COUNT],
            number: 0,
            reliable: 0,
            sequence: -1,
            command_sequence: -1,
            level_shot_sequence: -1,
            snapshot_server_bit: SNAPSHOT_SERVER_BIT_NONE,
            pending_round_time: None,
            product,
            time: 0,
            client_number,
        };
        source.receive(&initial, &[], &[])?;
        Ok(source)
    }

    /// `actor` getter.
    pub fn actor(&self) -> ActorId {
        self.current_actor.clone()
    }

    /// Source mode (`"live"`).
    pub fn source_mode(&self) -> &'static str {
        SOURCE_MODE
    }

    /// `assertCanRestartRound`.
    pub fn assert_can_restart_round(&self) -> Result<(), String> {
        if self.pending_round_time.is_some() {
            return Err("Local Q3 round restart is already pending".to_string());
        }
        Ok(())
    }

    /// `beginRoundRestart`.
    pub fn begin_round_restart(
        &mut self,
        bit: i32,
        source: &Q3SourcePresentationState,
    ) -> Result<(), String> {
        self.assert_can_restart_round()?;
        if bit == self.snapshot_server_bit
            || source.product != self.product
            || source.time < self.time
        {
            return Err("Invalid local Q3 restart epoch".to_string());
        }
        self.configstrings(source);
        self.command(vec!["map_restart".to_string()]);
        self.snapshot_server_bit = bit;
        self.pending_round_time = Some(source.time);
        self.actors.clear();
        Ok(())
    }

    /// `validateRoundActor`.
    pub fn validate_round_actor(
        &self,
        actor: &ActorId,
        source: &Q3SourcePresentationState,
    ) -> Result<(), String> {
        let valid = self.pending_round_time.is_some()
            && actor.same_session(&self.current_actor)
            && !actor.equals(&self.current_actor)
            && source.product == self.product
            && source.time.ge(&self.pending_round_time.unwrap_or(i64::MIN))
            && source
                .clients
                .iter()
                .any(|client| client.slot == self.client_number && client.actor.equals(actor));
        if !valid {
            return Err("Invalid local Q3 round actor binding".to_string());
        }
        Ok(())
    }

    /// `rebindRound`.
    pub fn rebind_round(
        &mut self,
        actor: ActorId,
        source: &Q3SourcePresentationState,
    ) -> Result<(), String> {
        self.validate_round_actor(&actor, source)?;
        self.current_actor = actor;
        self.pending_round_time = None;
        Ok(())
    }

    fn configstrings(&mut self, source: &Q3SourcePresentationState) {
        for value in self.configstring_scratch.iter_mut() {
            value.clear();
        }
        for (index, value) in &source.configstrings {
            let idx = *index as usize;
            if idx < CONFIGSTRING_COUNT {
                self.configstring_scratch[idx] = value.clone();
            }
        }
        for index in 0..CONFIGSTRING_COUNT {
            let value = self.configstring_scratch[index].clone();
            if self.strings[index] == value {
                continue;
            }
            self.strings[index] = value.clone();
            self.command(vec!["cs".to_string(), index.to_string(), value]);
        }
    }

    /// `current`.
    pub fn current(&self) -> SnapshotCurrent {
        SnapshotCurrent {
            number: self.number,
            server_time: self.time,
        }
    }

    /// `read`.
    pub fn read(&self, number: i32) -> Option<Snapshot> {
        self.snapshots.get(&number).cloned()
    }

    /// `getGameState`.
    pub fn get_game_state(&self) -> Vec<String> {
        self.applied_strings.clone()
    }

    /// `getServerCommand`.
    pub fn get_server_command(&mut self, sequence: i32) -> Result<Option<Vec<String>>, String> {
        let command = self.server_commands.get(&sequence).cloned();
        if let Some(command) = &command {
            if command
                .first()
                .is_some_and(|first| first == "clientLevelShot")
                && sequence > self.level_shot_sequence
            {
                self.level_shot_sequence = sequence;
                if let Some(level_shot) = &mut self.level_shot {
                    (level_shot)();
                }
            }
            if command.first().is_some_and(|first| first == "cs") {
                let index_str = command.get(1);
                let value = command.get(2);
                let index_ok = match index_str {
                    Some(text) => text
                        .parse::<i32>()
                        .map(|index| (0..CONFIGSTRING_COUNT as i32).contains(&index))
                        .unwrap_or(false),
                    None => false,
                };
                if !index_ok || value.is_none() {
                    return Err("Invalid local source configstring command".to_string());
                }
                let index = index_str
                    .unwrap()
                    .parse::<i32>()
                    .map_err(|_| "Invalid local source configstring command".to_string())?
                    as usize;
                self.applied_strings[index] = value.unwrap().clone();
            }
        }
        Ok(command)
    }

    /// `actorAt`.
    pub fn actor_at(&self, number: i32) -> Result<ActorId, String> {
        if self.pending_round_time.is_some() {
            return Err("Local Q3 actor binding is suspended for restart".to_string());
        }
        let actor = self
            .actors
            .get(&number)
            .cloned()
            .or_else(|| (self.source_actor)(number));
        match actor {
            Some(actor) => Ok(actor),
            None => Err(format!("Q3 sound entity {number} has no source actor")),
        }
    }

    /// `soundActor`: sound updates for retired entities are dropped.
    pub fn sound_actor(&self, number: i32) -> Option<ActorId> {
        if self.pending_round_time.is_some() {
            return None;
        }
        self.actors
            .get(&number)
            .cloned()
            .or_else(|| (self.source_actor)(number))
    }

    fn command(&mut self, argv: Vec<String>) {
        self.reliable = self.reliable.wrapping_add(1);
        let reliable = self.reliable;
        self.server_commands.insert(reliable, argv);
        self.server_commands
            .remove(&(reliable.wrapping_sub(RELIABLE_WINDOW)));
    }

    /// `receiveEvents`.
    pub fn receive_events(&mut self, events: &[SimulationPresentation]) -> Result<(), String> {
        for event in events {
            if event.sequence <= self.sequence {
                continue;
            }
            self.sequence = event.sequence;
            let SimulationPresentationEvent::Q3Source { event: inner } = &event.event else {
                continue;
            };
            let Q3SourceEvent::ServerCommand { client, text } = inner else {
                continue;
            };
            let client_i32 = client.trunc() as i32;
            if client_i32 < 0 || client_i32 == self.client_number {
                let tokens = tokenize_command(text, CommandDialect::Q3, CommandTextMode::Source);
                self.command(tokens.argv);
            }
        }
        Ok(())
    }

    /// `receive`.
    pub fn receive(
        &mut self,
        source: &Q3SourcePresentationState,
        events: &[SimulationPresentation],
        commands: &[ActorCommand],
    ) -> Result<(), String> {
        if self.pending_round_time.is_some() {
            return Err("Local Q3 restart requires actor rebinding before publication".to_string());
        }
        if source.time < self.time {
            return Err("Q3 presentation world time rewound".to_string());
        }
        let player = source
            .clients
            .iter()
            .find(|client| client.actor.equals(&self.current_actor))
            .ok_or_else(|| "Q3 presentation seat changed source player".to_string())?;
        if player.slot != self.client_number {
            return Err("Q3 presentation seat changed source player".to_string());
        }
        for row in &source.entities {
            self.actors.insert(row.state.number, row.actor.clone());
        }
        for row in &source.clients {
            self.actors.insert(row.slot, row.actor.clone());
        }
        self.configstrings(source);
        self.receive_events(events)?;
        for input in commands {
            if !input.actor.equals(&self.current_actor) {
                continue;
            }
            let sequence = input.sequence.trunc() as i64;
            if sequence <= self.command_sequence {
                continue;
            }
            self.command_sequence = sequence;
            if let Some(prediction) = &mut self.prediction_command {
                let content = (prediction)(input, source.time);
                self.commands.append(content_user_command_to_pred(&content));
            } else {
                match &input.command {
                    ProtocolUserCommand::Q3(command) => {
                        self.commands.append(q3_protocol_to_pred(command));
                    }
                    _ => {
                        return Err("Selected foreign movement requires its private cgame prediction command adapter".to_string());
                    }
                }
            }
        }
        if self.number > 0 && source.time == self.time {
            return Ok(());
        }
        self.time = source.time;
        let player_state = transport_player(&player.state);
        let visible = (self.select)(&player_state, source)?;
        let mut area_mask = vec![0u8; AREA_MASK_BYTES];
        let copy_len = visible.area_mask.len().min(AREA_MASK_BYTES);
        area_mask[..copy_len].copy_from_slice(&visible.area_mask[..copy_len]);
        let previous = self.number;
        self.number = self.number.wrapping_add(1);
        let snapshot = Snapshot {
            message_number: self.number,
            server_time: source.time as i32,
            delta_number: if previous == 0 { -1 } else { previous },
            flags: self.snapshot_server_bit,
            server_command_number: self.reliable,
            parse_entities_number: 0,
            area_mask,
            player_state,
            entities: visible.entities,
        };
        self.snapshots.insert(self.number, snapshot);
        self.snapshots
            .remove(&self.number.wrapping_sub(SNAPSHOT_HISTORY_DEPTH));
        Ok(())
    }
}
