// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game engine over the QVM module.
//! Ports `src/app/bootstrap/simulation/q3/engine.ts` (`Q3GameEngine`,
//! `Q3GuestCheckpoint`) and
//! `src/app/bootstrap/simulation/q3/qvm-engine.ts` (`Q3QvmEngine`).
//! Every GAME_* entry point delegates to the Rust `QvmGame`/`QvmModule`
//! stack in quake-guest, exactly as the TS engine delegates to `QvmGame`.
//!
//! Rust adaptations vs TS:
//! - The TS interface is async (Promise-based traps). Rust is
//!   synchronous: trap dispatch goes through the `QvmSyscallHost` passed
//!   at load, like every other `QvmModule` consumer.
//! - Re-entrant `clientDisconnectAsync` (SV_DropClient from inside a
//!   trap, re-entering the suspended interpreter) has no Rust
//!   equivalent: `QvmModule::call` rejects nested calls while active.
//!   Calling `client_disconnect` while the engine is active therefore
//!   fails with the module's active-call error.
//! - `active` reports `QvmModule::is_active` only. The TS wrapper also
//!   tracks `currentCall` for the trap currently awaiting a host answer
//!   and asserts the owner's session on every trap (`assertCurrent`);
//!   `QvmModule` exposes neither seam.
//! - `QvmModule::checkpoint` requires bound `QvmHostState` services, so
//!   this engine binds the same empty host state `Q3ServerGame` binds:
//!   memory round-trips, host trap state does not.
//! - The native engine kind (`kind: "native"` in engine.ts) has no Rust
//!   implementation: native Q3 modules need the cross-crate guest call
//!   runner. Only the kind and the checkpoint shape are defined here.

use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_module::{QvmGame, QvmHostState, QvmModule};
use quake_guest::qvm_syscall_host::QvmSyscallHost;

/// `Q3GameEngine["kind"]` in engine.ts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3EngineKind {
    Qvm,
    Native,
}

impl Q3EngineKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q3EngineKind::Qvm => "qvm",
            Q3EngineKind::Native => "native",
        }
    }
}

/// `Q3GuestCheckpoint` in engine.ts: a saved qagame, interpreted memory
/// or a native process image. Both carry the server game's host record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3GuestCheckpoint {
    Qvm(Vec<u8>),
    Native(Vec<u8>),
}

impl Q3GuestCheckpoint {
    pub fn kind(&self) -> Q3EngineKind {
        match self {
            Q3GuestCheckpoint::Qvm(_) => Q3EngineKind::Qvm,
            Q3GuestCheckpoint::Native(_) => Q3EngineKind::Native,
        }
    }
}

/// The game module as the Q3 server game drives it: id's GAME_* entry
/// points over whichever execution form the mod ships. Rust collapses the
/// TS `*Async`/`Async` spellings into one synchronous method each.
pub trait Q3GameEngine {
    fn kind(&self) -> Q3EngineKind;
    fn module_identity(&self) -> &str;
    /// True while a call into the module is running.
    fn is_active(&self) -> bool;
    fn initialize(
        &mut self,
        level_time: i32,
        random_seed: i32,
        restart: bool,
    ) -> Result<(), String>;
    fn shutdown(&mut self, restart: bool) -> Result<(), String>;
    /// Denial text when the module refuses the client, else `Ok(None)`.
    fn client_connect(
        &mut self,
        client: i32,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<String>, String>;
    fn client_begin(&mut self, client: i32) -> Result<(), String>;
    fn client_userinfo_changed(&mut self, client: i32) -> Result<(), String>;
    /// From inside a trap this re-enters the module, as SV_DropClient
    /// does in id's engine. `QvmModule` rejects nested calls, so while
    /// [`Q3GameEngine::is_active`] this fails with the module's
    /// active-call error instead of re-entering a suspended interpreter.
    fn client_disconnect(&mut self, client: i32) -> Result<(), String>;
    fn client_command(&mut self, client: i32, argv: &[String]) -> Result<(), String>;
    fn client_think(&mut self, client: i32) -> Result<(), String>;
    fn run_frame(&mut self, time: i32) -> Result<(), String>;
    /// True when the module handled the console command.
    fn console_command(&mut self, argv: &[String]) -> Result<bool, String>;
    fn bot_frame(&mut self, time: i32) -> Result<(), String>;
    fn checkpoint(&mut self) -> Result<Q3GuestCheckpoint, String>;
    fn restore(&mut self, checkpoint: &Q3GuestCheckpoint) -> Result<(), String>;
    /// Releases the module without running its shutdown entry point.
    fn retire(&mut self) -> Result<(), String>;
}

/// Empty `QvmHostState` bound beside the interpreter (see module docs).
#[derive(Clone, Debug, Default)]
struct EmptyHostState;

impl QvmHostState for EmptyHostState {
    fn checkpoint_bytes(&mut self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        (Vec::new(), Vec::new(), Vec::new())
    }
    fn restore_bytes(
        &mut self,
        _host_bytes: &[u8],
        _random_bytes: &[u8],
        _callback_bytes: &[u8],
    ) -> Result<(), String> {
        Ok(())
    }
}

/// An interpreted qagame (`Q3QvmEngine` in qvm-engine.ts): every trap
/// reaches the host passed at load, and the engine drives id's GAME_*
/// entry points over it.
pub struct Q3QvmEngine<H: QvmSyscallHost> {
    game: QvmGame<H>,
}

impl<H: QvmSyscallHost> Q3QvmEngine<H> {
    /// Wrap a loaded module, binding the empty checkpoint host state.
    pub fn new(mut module: QvmModule<H>) -> Result<Self, String> {
        module.set_host_state(Box::new(EmptyHostState));
        Ok(Self {
            game: QvmGame::new(module)?,
        })
    }

    /// Load a qagame artifact and wrap it, mirroring the
    /// `SharedSimulation::install_qvm_artifact` install path
    /// (`QvmModule::load` as the qagame role with the modern ABI).
    pub fn load(module_name: String, bytes: &[u8], host: H) -> Result<Self, String> {
        let module = QvmModule::load(
            module_name,
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            bytes,
            host,
        )
        .map_err(|e| format!("QVM load failed: {e}"))?;
        Self::new(module)
    }

    /// Located game-data client count (`QvmGameData::num_clients`).
    pub fn data_num_clients(&self) -> usize {
        self.game.module.game_data().num_clients()
    }

    /// Located game-data entity count (`QvmGameData::num_entities`).
    pub fn data_num_entities(&self) -> usize {
        self.game.module.game_data().num_entities()
    }

    /// The wrapped `QvmGame`, for consumers that drive private calls.
    pub fn game(&self) -> &QvmGame<H> {
        &self.game
    }
}

impl<H: QvmSyscallHost> Q3GameEngine for Q3QvmEngine<H> {
    fn kind(&self) -> Q3EngineKind {
        Q3EngineKind::Qvm
    }

    fn module_identity(&self) -> &str {
        self.game.module.module_identity()
    }

    fn is_active(&self) -> bool {
        self.game.module.is_active()
    }

    fn initialize(
        &mut self,
        level_time: i32,
        random_seed: i32,
        restart: bool,
    ) -> Result<(), String> {
        self.game.initialize(level_time, random_seed, restart)
    }

    fn shutdown(&mut self, restart: bool) -> Result<(), String> {
        self.game.shutdown(restart)
    }

    fn client_connect(
        &mut self,
        client: i32,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<String>, String> {
        self.game
            .client_connect(client, first_time, is_bot)
            .map(|denied| denied.map(|code| code.to_string()))
    }

    fn client_begin(&mut self, client: i32) -> Result<(), String> {
        self.game.client_begin(client)
    }

    fn client_userinfo_changed(&mut self, client: i32) -> Result<(), String> {
        self.game.client_userinfo_changed(client)
    }

    fn client_disconnect(&mut self, client: i32) -> Result<(), String> {
        self.game.client_disconnect(client)
    }

    fn client_command(&mut self, client: i32, argv: &[String]) -> Result<(), String> {
        self.game.client_command(client, argv.to_vec())
    }

    fn client_think(&mut self, client: i32) -> Result<(), String> {
        self.game.client_think(client)
    }

    fn run_frame(&mut self, time: i32) -> Result<(), String> {
        self.game.run_frame(time)
    }

    fn console_command(&mut self, argv: &[String]) -> Result<bool, String> {
        self.game.console_command(argv.to_vec())
    }

    fn bot_frame(&mut self, time: i32) -> Result<(), String> {
        self.game.bot_frame(time)
    }

    fn checkpoint(&mut self) -> Result<Q3GuestCheckpoint, String> {
        self.game.module.checkpoint().map(Q3GuestCheckpoint::Qvm)
    }

    fn restore(&mut self, checkpoint: &Q3GuestCheckpoint) -> Result<(), String> {
        match checkpoint {
            Q3GuestCheckpoint::Qvm(bytes) => self.game.module.restore(bytes),
            Q3GuestCheckpoint::Native(_) => {
                Err("Interpreted Q3 restore requires a qvm checkpoint".to_string())
            }
        }
    }

    fn retire(&mut self) -> Result<(), String> {
        self.game.retire()
    }
}
