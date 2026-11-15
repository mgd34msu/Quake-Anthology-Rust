// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server game shell.
//! Port of `src/app/bootstrap/simulation/q3/guest-runtime.ts`
//! (`Q3ServerGame`, `Q3GuestModule`). VM execution fails closed.

use quake_contracts::identity::SessionId;

use crate::q3_server_state::Q3ServerState;

/// `Q3GuestModule`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3GuestModule {
    Qvm { artifact: String },
    Native { image: String },
}

/// `Q3GuestInitialization`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3GuestInit {
    New,
    MapChange { clients: usize },
    MapRestart { clients: usize },
}

/// Q3 source options validation from `q3/types.ts`.
#[derive(Clone, Debug)]
pub struct Q3SourceOptions {
    pub product: String,
    pub entities: String,
    pub foreign_world: bool,
    pub seed: i64,
    pub max_clients: i64,
    pub build_date: String,
}

/// Q3 source options gate: known product, bounded clients.
pub fn q3_source_options_valid(options: &Q3SourceOptions) -> Result<(), String> {
    if options.product != "baseq3" && options.product != "missionpack" {
        return Err("Q3 source product is unknown".to_string());
    }
    if options.max_clients <= 0 {
        return Err("Q3 source max clients is invalid".to_string());
    }
    if options.seed < 0 {
        return Err("Q3 source seed is invalid".to_string());
    }
    Ok(())
}

/// Q3 session carry: kind gate.
pub fn q3_session_carry_kind(kind: &str) -> bool {
    kind == "q3"
}

/// Q3 session carry client gate: slot within client range.
pub fn q3_session_carry_slot(slot: i64, max_clients: i64) -> bool {
    slot >= 0 && slot < max_clients
}

/// `Q3ServerGame` shell: server state plus lifecycle.
pub struct Q3ServerGame {
    pub state: Q3ServerState,
    pub module: Q3GuestModule,
    lifecycle: String,
    vm_bytes: Vec<u8>,
}

impl Q3ServerGame {
    pub fn new(session: &SessionId, max_clients: i64, map_name: &str, module: Q3GuestModule) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes: Vec::new(),
        }
    }

    pub fn with_vm_bytes(session: &SessionId, max_clients: i64, map_name: &str, module: Q3GuestModule, vm_bytes: Vec<u8>) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes,
        }
    }

    pub fn lifecycle(&self) -> &str {
        &self.lifecycle
    }

    /// Engine kind for the module.
    pub fn engine_kind(&self) -> &'static str {
        match &self.module {
            Q3GuestModule::Qvm { .. } => "qvm",
            Q3GuestModule::Native { .. } => "native",
        }
    }

    /// Client connect validation: client must exist in state.
    pub fn client_connect(&self, client: i64, first_time: bool, is_bot: bool) -> Result<Option<String>, String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        let _ = (first_time, is_bot);
        Ok(None)
    }

    /// Client begin validation.
    pub fn client_begin(&self, client: i64) -> Result<(), String> {
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        Ok(())
    }

    /// Client userinfo changed validation.
    pub fn client_userinfo_changed(&self, client: i64) -> Result<(), String> {
        self.client_begin(client)
    }

    /// Active re-entrant engine call: disconnects route through it.
    pub fn engine_active(&self) -> bool {
        self.lifecycle == "running"
    }

    /// Client disconnect validation.
    pub fn client_disconnect(&self, client: i64, reentrant: bool) -> Result<(), String> {
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        let _ = reentrant;
        Ok(())
    }

    /// Client command validation: non-empty argv.
    pub fn client_command(&self, client: i64, argv: &[String]) -> Result<(), String> {
        if argv.is_empty() {
            return Err("Q3 client command is required".to_string());
        }
        self.client_begin(client)
    }

    /// Frame time validation: finite and nonnegative.
    pub fn frame_valid(time: f64) -> bool {
        time.is_finite() && time >= 0.0
    }

    /// Console command validation: non-empty argv.
    pub fn console_command(argv: &[String]) -> Result<bool, String> {
        if argv.is_empty() {
            return Err("Q3 console command is required".to_string());
        }
        Ok(false)
    }

    /// Retire without shutdown.
    pub fn retire(&mut self) {
        self.lifecycle = "retired".to_string();
    }

    /// Initialize; clients must stay within the max-client cap.
    pub fn initialize(&mut self, init: &Q3GuestInit) -> Result<(), String> {
        let clients = match init {
            Q3GuestInit::New => 0,
            Q3GuestInit::MapChange { clients } | Q3GuestInit::MapRestart { clients } => *clients,
        };
        if clients < 0 || clients as i64 > self.state.max_clients() {
            return Err("Q3 guest client count exceeds capacity".to_string());
        }
        self.lifecycle = "running".to_string();
        Ok(())
    }

    /// Tick VM execution through the QVM machine.
    pub fn tick(&mut self) -> Result<(), String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                if self.vm_bytes.is_empty() {
                    return Err("Q3 guest VM artifact is not loaded".to_string());
                }
                let header = quake_guest::opcode::parse_qvm_header(&self.vm_bytes)?;
                let data_len = header.data_length as usize;
                let start = header.data_offset as usize;
                let end = start + data_len.min(self.vm_bytes.len().saturating_sub(start));
                let mut data = self.vm_bytes[start..end].to_vec();
                data.resize(data.len() + 4096, 0);
                let mut machine = quake_guest::qvm_exec::QvmExec::load(&self.vm_bytes, data)?;
                machine.run(0, 10_000)?;
                Ok(())
            }
            Q3GuestModule::Native { .. } => Err("Q3 native execution is not wired".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_and_tick_gate() {
        let owner = quake_contracts::identity::create_identity_owner("test-session");
        let session = owner.session().clone();
        let mut game = Q3ServerGame::new(
            &session,
            8,
            "q3dm1",
            Q3GuestModule::Qvm {
                artifact: "qagame.qvm".to_string(),
            },
        );
        assert_eq!(game.lifecycle(), "created");
        assert!(game.initialize(&Q3GuestInit::New).is_ok());
        assert_eq!(game.lifecycle(), "running");
        assert_eq!(game.engine_kind(), "qvm");
        assert!(game.client_connect(0, true, false).is_ok());
        assert!(game.client_connect(99, true, false).is_err());
        assert!(game.client_begin(0).is_ok());
        assert!(game.client_begin(99).is_err());
        assert!(game.client_command(0, &["say".to_string()]).is_ok());
        assert!(game.client_command(0, &[]).is_err());
        assert!(Q3ServerGame::frame_valid(1.5));
        assert!(!Q3ServerGame::frame_valid(-1.0));
        assert!(game.engine_active());
        assert!(game.client_disconnect(0, true).is_ok());
        assert!(game.client_disconnect(0, false).is_ok());
        assert!(game.client_disconnect(99, false).is_err());
        game.retire();
        assert_eq!(game.lifecycle(), "retired");
        assert!(game.tick().is_err());
        let mut wired = Q3ServerGame::with_vm_bytes(
            &session,
            8,
            "q3dm1",
            Q3GuestModule::Qvm {
                artifact: "qagame.qvm".to_string(),
            },
            Vec::new(),
        );
        wired.initialize(&Q3GuestInit::New).unwrap();
        assert!(wired.tick().is_err());
        assert!(game
            .initialize(&Q3GuestInit::MapChange { clients: 99 })
            .is_err());
        let options = Q3SourceOptions {
            product: "baseq3".to_string(),
            entities: "e".to_string(),
            foreign_world: false,
            seed: 1,
            max_clients: 8,
            build_date: "d".to_string(),
        };
        assert!(q3_source_options_valid(&options).is_ok());
        assert!(q3_source_options_valid(&Q3SourceOptions { product: "x".to_string(), ..options.clone() }).is_err());
        assert!(q3_source_options_valid(&Q3SourceOptions { max_clients: 0, ..options.clone() }).is_err());
        assert!(q3_session_carry_kind("q3"));
        assert!(!q3_session_carry_kind("q1"));
        assert!(q3_session_carry_slot(0, 8));
        assert!(!q3_session_carry_slot(8, 8));
    }
}
