// NEEDS-LIB-REGISTRATION: add `pub mod sim_q3_index;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 barrel (`simulation/q3/index.ts`): the public surface of the
//! Q3 source composition.
//!
//! TS re-exports `Q3SourceRuntime` from `./runtime.ts`,
//! `createQ3SourceHost` from `./host.ts`, the player-state converters
//! from `./player-state.ts`, and `applyQ3CommandPolicy` from
//! `./command-policy.ts`. Rust keeps the runtime in
//! `q3_source_runtime.rs`, the converters in `q3_player_state.rs`,
//! and the policy in `q3_command_policy.rs`; this module re-exports
//! them so `crate::sim_q3_index::Q3SourceRuntime` matches the TS
//! barrel shape for the Wire step.

use quake_contracts::identity::SessionId;
use quake_contracts::protocol::Q3UserCommand;
use quake_contracts::session::ActorCommand;
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_syscall_host::QvmSyscallHost;

pub use crate::q3_command_policy::apply_q3_command_policy;
pub use crate::q3_player_state::{
    read_q3_arsenal_runtime, read_q3_movement_environment, read_q3_movement_state,
    write_q3_arsenal_runtime, write_q3_character_animation, write_q3_movement_state,
};
pub use crate::q3_presentation::{q3_pool_presentation_state, Q3SourcePresentationState};
pub use crate::q3_server_game::Q3SourceOptions;
pub use crate::q3_source_host::{Q3HostSettings, Q3SourceEvent, Q3SourceHost};
pub use crate::q3_source_runtime::{Q3GuestRecords, Q3SourceRuntime, Q3SourceSessionCarry, Q3SourceSessionClient};
pub use quake_content::q3_presentation_live::{ClientMovementOptions, ClientMovementResult};

/// Concrete QVM syscall host for the live Q3 runtime
/// ([`Q3LiveRuntime`]). Mirrors the `SimulationHost` kernel in
/// `simulation_runtime.rs` / `Q3TestHost` in `q3_server_game.rs`:
/// traps are recorded for tick evidence and `G_MILLISECONDS` (2)
/// returns the stored host time, every other trap returns 0.
/// Synthetic QVM execution in tests only exercises the interpreter
/// core, so no engine services are required.
#[derive(Clone, Debug, Default)]
pub struct Q3LiveSyscallHost {
    pub traps: Vec<i32>,
    pub milliseconds: i32,
}

impl QvmSyscallHost for Q3LiveSyscallHost {
    fn handle_syscall(
        &mut self,
        _role: QvmRole,
        _abi_profile: AbiProfile,
        _classified: Option<i32>,
        raw_trap: i32,
        _words: &[u8],
        _memory: &mut QvmMemory,
        _command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        self.traps.push(raw_trap);
        let result = if raw_trap == 2 { self.milliseconds } else { 0 };
        Ok(Some(result))
    }
}

/// Concrete alias wiring the generic [`Q3SourceRuntime`] to the live
/// QVM host ([`Q3LiveSyscallHost`]), so `crate::sim_q3_index`
/// offers a non-generic runtime for the Wire step (TS
/// `Q3SourceRuntime` is not generic).
pub type Q3LiveRuntime = Q3SourceRuntime<Q3LiveSyscallHost>;

/// `Q3HostOperations` from `./host.ts`: the host operations the
/// factory takes (session plus the four closures the Rust host
/// carries: event emit, client-number lookup, source-command
/// translation, and the millisecond clock). TS additionally carries
/// the movement-host surface, `bots`, and entity/connection
/// ownership; those owners live with the composition host and are
/// not part of the Rust `Q3SourceHost` factory.
pub struct Q3HostOperations<Emit, ClientNumber, SourceCommand, Now> {
    pub session: SessionId,
    pub emit: Emit,
    pub client_number: ClientNumber,
    pub source_command: SourceCommand,
    pub now: Now,
}

/// `createQ3SourceHost` from `./host.ts`: build the server state
/// plus engine imports and publish real commands/configuration to
/// the session event consumer. Delegates to
/// [`Q3SourceHost::new`] (which registers `g_gametype` /
/// `ui_singlePlayerActive` and wires the stored user commands).
pub fn create_q3_source_host<Emit, ClientNumber, SourceCommand, Now>(
    operations: Q3HostOperations<Emit, ClientNumber, SourceCommand, Now>,
    settings: &Q3HostSettings,
) -> Q3SourceHost<Emit, ClientNumber, SourceCommand, Now>
where
    Emit: FnMut(Q3SourceEvent),
    ClientNumber: FnMut(&quake_contracts::identity::ActorId) -> i32,
    SourceCommand: FnMut(&ActorCommand) -> Q3UserCommand,
    Now: FnMut() -> i32,
{
    Q3SourceHost::new(
        &operations.session,
        settings,
        operations.emit,
        operations.client_number,
        operations.source_command,
        operations.now,
    )
}

/// `Q3SourceEngine` from `./types.ts`: the engine imports the Q3
/// source publishes through. [`Q3SourceHost`] implements it by
/// delegating to its inherent methods.
pub trait Q3SourceEngine {
    fn print(&mut self, text: &str);
    fn log(&mut self, text: &str);
    fn send_server_command(&mut self, client: i32, text: &str);
    fn drop_client(&mut self, client: i32, reason: &str);
    fn get_userinfo(&self, client: i32) -> String;
    fn set_userinfo(&mut self, client: i32, value: &str);
    fn get_user_command(&mut self, client: i32) -> Q3UserCommand;
    fn append_console_command(&mut self, text: &str);
    fn execute_console_now(&mut self, text: &str);
}

impl<Emit, ClientNumber, SourceCommand, Now> Q3SourceEngine for Q3SourceHost<Emit, ClientNumber, SourceCommand, Now>
where
    Emit: FnMut(Q3SourceEvent),
    ClientNumber: FnMut(&quake_contracts::identity::ActorId) -> i32,
    SourceCommand: FnMut(&ActorCommand) -> Q3UserCommand,
    Now: FnMut() -> i32,
{
    fn print(&mut self, text: &str) {
        Q3SourceHost::print(self, text);
    }
    fn log(&mut self, text: &str) {
        Q3SourceHost::log(self, text);
    }
    fn send_server_command(&mut self, client: i32, text: &str) {
        Q3SourceHost::send_server_command(self, client, text);
    }
    fn drop_client(&mut self, client: i32, reason: &str) {
        Q3SourceHost::drop_client(self, client, reason);
    }
    fn get_userinfo(&self, client: i32) -> String {
        Q3SourceHost::get_userinfo(self, client)
    }
    fn set_userinfo(&mut self, client: i32, value: &str) {
        Q3SourceHost::set_userinfo(self, client, value);
    }
    fn get_user_command(&mut self, client: i32) -> Q3UserCommand {
        Q3SourceHost::get_user_command(self, client)
    }
    fn append_console_command(&mut self, text: &str) {
        Q3SourceHost::append_console_command(self, text);
    }
    fn execute_console_now(&mut self, text: &str) {
        Q3SourceHost::execute_console_now(self, text);
    }
}

/// `Q3SourceBots` from `./types.ts` (`ClientBotServices` plus the
/// available/unavailable surface): whether the source bot services
/// are attached. The `available` methods (`connect`,
/// `shutdownClient`, `testAas`, `interbreedEndMatch`,
/// `consoleCommand`) live on the composition host; this enum is
/// the barrel-level presence witness.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3SourceBots {
    Unavailable { reason: String },
    Available,
}

impl Q3SourceBots {
    pub fn unavailable(reason: &str) -> Self {
        Self::Unavailable { reason: reason.to_string() }
    }

    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }
}

/// Names the barrel provides, in TS export order
/// (`src/app/bootstrap/simulation/q3/index.ts`).
pub const Q3_EXPORTS: [&str; 20] = [
    "Q3SourceRuntime",
    "Q3SourceHost",
    "Q3SourceOptions",
    "Q3SourceEngine",
    "Q3SourceBots",
    "Q3SourceSessionCarry",
    "ClientMovementOptions",
    "ClientMovementResult",
    "createQ3SourceHost",
    "Q3HostOperations",
    "Q3HostSettings",
    "Q3SourceEvent",
    "Q3SourcePresentationState",
    "readQ3MovementState",
    "writeQ3MovementState",
    "writeQ3CharacterAnimation",
    "readQ3MovementEnvironment",
    "readQ3ArsenalRuntime",
    "writeQ3ArsenalRuntime",
    "applyQ3CommandPolicy",
];

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn barrel_names_match_ts() {
        assert_eq!(Q3_EXPORTS.len(), 20);
        for name in [
            "Q3SourceRuntime", "Q3SourceHost", "Q3SourceOptions", "Q3SourceEngine",
            "Q3SourceBots", "Q3SourceSessionCarry", "ClientMovementOptions",
            "ClientMovementResult", "createQ3SourceHost", "Q3HostOperations",
            "Q3HostSettings", "Q3SourceEvent", "Q3SourcePresentationState",
            "readQ3MovementState", "writeQ3MovementState", "writeQ3CharacterAnimation",
            "readQ3MovementEnvironment", "readQ3ArsenalRuntime", "writeQ3ArsenalRuntime",
            "applyQ3CommandPolicy",
        ] {
            assert!(Q3_EXPORTS.contains(&name), "missing {name}");
        }
    }

    #[test]
    fn barrel_types_resolve() {
        let _: Option<Q3GuestRecords> = None;
        let _: Option<Q3SourcePresentationState> = None;
        let _: Option<Q3SourceOptions> = None;
        let _: Option<Q3HostSettings> = None;
        let _: Option<Q3SourceEvent> = None;
        let _: Option<Q3SourceSessionCarry> = None;
        let _: Option<ClientMovementOptions> = None;
        let _: Option<ClientMovementResult> = None;
        let _: Option<Q3LiveRuntime> = None;
        let _: Option<Q3SourceBots> = None;
    }

    #[test]
    fn live_runtime_alias_constructs() {
        let owner = create_identity_owner("q3-barrel");
        let session = owner.session().clone();
        let options = Q3SourceOptions {
            product: "baseq3".to_string(),
            entities: "worldspawn".to_string(),
            foreign_world: false,
            seed: 1,
            max_clients: 8,
            build_date: "2026-11-15".to_string(),
        };
        let runtime = Q3LiveRuntime::new(
            &session,
            &options,
            "q3dm1",
            "q3:base".to_string(),
            quake_world::registry::SessionActorRegistry::new(64),
        )
        .unwrap();
        assert_eq!(runtime.product(), "baseq3");
        assert_eq!(runtime.max_clients(), 8);
    }

    #[test]
    fn host_factory_builds_host() {
        let owner = create_identity_owner("q3-host");
        let events = std::cell::RefCell::new(Vec::new());
        let mut host = create_q3_source_host(
            Q3HostOperations {
                session: owner.session().clone(),
                emit: |event: Q3SourceEvent| events.borrow_mut().push(event),
                client_number: |_actor: &quake_contracts::identity::ActorId| 0,
                source_command: |_input: &ActorCommand| Q3UserCommand {
                    server_time_milliseconds: 42.0,
                    angle_words: [1, 2, 3],
                    buttons: 0.0,
                    weapon: 2.0,
                    forward_move: 0.0,
                    right_move: 0.0,
                    up_move: 0.0,
                },
                now: || 77,
            },
            &Q3HostSettings { game_type: 0, single_player: true, max_clients: 8, map_name: "q3dm1".to_string() },
        );
        assert_eq!(host.get_userinfo(0), "\\name\\Player 1\\ip\\localhost\\handicap\\100\\model\\sarge/default\\team_model\\sarge/default");
        assert_eq!(host.get_user_command(0).server_time_milliseconds, 77.0);
        Q3SourceEngine::print(&mut host, "hello");
        assert_eq!(events.borrow().len(), 1);
    }

    #[test]
    fn bots_presence() {
        assert!(!Q3SourceBots::unavailable("no bots").is_available());
        assert!(Q3SourceBots::Available.is_available());
    }
}
