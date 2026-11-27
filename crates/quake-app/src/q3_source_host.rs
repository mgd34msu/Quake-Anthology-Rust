// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source host adapter.
//! Port of `src/app/bootstrap/simulation/q3/host.ts`
//! (`createQ3SourceHost`): a server state plus engine imports that
//! publish real commands/configuration to the session event consumer.

use quake_contracts::identity::{ActorId, SessionId};
use quake_contracts::protocol::Q3UserCommand;
use quake_contracts::session::ActorCommand;
use quake_network::q3_message::WireUserCommand;

use crate::q3_server_state::Q3ServerState;

/// Q3 source host event.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3SourceEvent {
    Print { text: String },
    Log { text: String },
    ServerCommand { client: i32, text: String },
    ConsoleCommand { execution: String, text: String },
    DropClient { client: i32, reason: String },
    Configstring { index: i32, value: String },
}

/// Q3 host settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3HostSettings {
    pub game_type: i32,
    pub single_player: bool,
    pub max_clients: i64,
    pub map_name: String,
}

/// Q3 source host: server state plus engine imports.
pub struct Q3SourceHost<Emit, ClientNumber, SourceCommand, Now> {
    pub server_state: Q3ServerState,
    emit: Emit,
    client_number: ClientNumber,
    source_command: SourceCommand,
    now: Now,
}

impl<Emit, ClientNumber, SourceCommand, Now> Q3SourceHost<Emit, ClientNumber, SourceCommand, Now>
where
    Emit: FnMut(Q3SourceEvent),
    ClientNumber: FnMut(&ActorId) -> i32,
    SourceCommand: FnMut(&ActorCommand) -> Q3UserCommand,
    Now: FnMut() -> i32,
{
    pub fn new(
        session: &SessionId,
        settings: &Q3HostSettings,
        emit: Emit,
        client_number: ClientNumber,
        source_command: SourceCommand,
        now: Now,
    ) -> Self {
        let mut server_state =
            Q3ServerState::new(session, settings.max_clients, &settings.map_name);
        server_state.cvars.register(
            "g_gametype",
            &settings.game_type.to_string(),
            quake_core::cvars::CvarFlag::None.as_u32(),
        );
        server_state.cvars.register(
            "ui_singlePlayerActive",
            if settings.single_player { "1" } else { "0" },
            quake_core::cvars::CvarFlag::None.as_u32(),
        );
        Q3SourceHost {
            server_state,
            emit,
            client_number,
            source_command,
            now,
        }
    }

    pub fn server_state(&self) -> &Q3ServerState {
        &self.server_state
    }

    pub fn server_state_mut(&mut self) -> &mut Q3ServerState {
        &mut self.server_state
    }

    fn emit(&mut self, event: Q3SourceEvent) {
        (self.emit)(event);
    }

    pub fn print(&mut self, text: &str) {
        self.emit(Q3SourceEvent::Print {
            text: text.to_string(),
        });
    }

    pub fn log(&mut self, text: &str) {
        self.emit(Q3SourceEvent::Log {
            text: text.to_string(),
        });
    }

    pub fn send_server_command(&mut self, client: i32, text: &str) {
        self.emit(Q3SourceEvent::ServerCommand {
            client,
            text: text.to_string(),
        });
    }

    pub fn drop_client(&mut self, client: i32, reason: &str) {
        self.emit(Q3SourceEvent::DropClient {
            client,
            reason: reason.to_string(),
        });
    }

    pub fn append_console_command(&mut self, text: &str) {
        self.emit(Q3SourceEvent::ConsoleCommand {
            execution: "append".to_string(),
            text: text.to_string(),
        });
    }

    pub fn execute_console_now(&mut self, text: &str) {
        self.emit(Q3SourceEvent::ConsoleCommand {
            execution: "now".to_string(),
            text: text.to_string(),
        });
    }

    pub fn get_userinfo(&self, client: i32) -> String {
        self.server_state.get_userinfo(client).map(str::to_string).unwrap_or_else(|| {
            format!("\\name\\Player {}\\ip\\localhost\\handicap\\100\\model\\sarge/default\\team_model\\sarge/default", client + 1)
        })
    }

    pub fn set_userinfo(&mut self, client: i32, value: &str) {
        self.server_state.set_userinfo(client, value);
    }

    pub fn get_user_command(&mut self, client: i32) -> Q3UserCommand {
        let stored = self.server_state.get_user_command(client);
        let now = if stored.is_none() { (self.now)() } else { 0 };
        let command = stored.unwrap_or(WireUserCommand {
            server_time: now,
            angles: [0, 0, 0],
            forwardmove: 0,
            rightmove: 0,
            upmove: 0,
            buttons: 0,
            weapon: 2,
        });
        Q3UserCommand {
            server_time_milliseconds: command.server_time as f64,
            angle_words: command.angles,
            buttons: command.buttons as f64,
            weapon: command.weapon as f64,
            forward_move: command.forwardmove as f64,
            right_move: command.rightmove as f64,
            up_move: command.upmove as f64,
        }
    }

    pub fn source_command(&mut self, input: &ActorCommand) -> Q3UserCommand {
        let command = (self.source_command)(input);
        let slot = (self.client_number)(&input.actor);
        self.server_state.set_user_command(
            slot,
            WireUserCommand {
                server_time: command.server_time_milliseconds as i32,
                angles: command.angle_words,
                forwardmove: command.forward_move as i32,
                rightmove: command.right_move as i32,
                upmove: command.up_move as i32,
                buttons: command.buttons as i32,
                weapon: command.weapon as i32,
            },
        );
        command
    }

    pub fn get_configstring(&self, index: i32) -> Result<String, String> {
        self.server_state.get_configstring(index)
    }

    pub fn set_configstring(&mut self, index: i32, value: &str) -> Result<(), String> {
        if self.server_state.has_configstring(index)
            && self.server_state.get_configstring(index).as_deref() == Ok(value)
        {
            return Ok(());
        }
        self.server_state.set_configstring(index, value)?;
        self.emit(Q3SourceEvent::Configstring {
            index,
            value: value.to_string(),
        });
        Ok(())
    }
}
