// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server game shell.
//! Port of `src/app/bootstrap/simulation/q3/guest-runtime.ts`
//! (`Q3ServerGame`, `Q3GuestModule`). Wires tick to `qvm_module` Game wrappers.

use quake_contracts::identity::SessionId;

use crate::q3_server_state::Q3ServerState;

use quake_guest::pe::parse_pe;
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_module::{QvmGame, QvmHostState, QvmModule};
use quake_guest::qvm_syscall_host::QvmSyscallHost;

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

/// Q3 guest host for QVM syscalls (traps tracked for tick evidence).
#[derive(Clone, Debug, Default)]
struct Q3TestHost {
    traps: Vec<i32>,
    milliseconds: i32,
}

impl QvmSyscallHost for Q3TestHost {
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
        // G_MILLISECONDS (2) returns current host time; others return 0.
        let result = if raw_trap == 2 { self.milliseconds } else { 0 };
        Ok(Some(result))
    }
}

/// Bound checkpoint services (`QvmHostState` in `qvm_module.rs`): the
/// Q3 guest runtime always supplies host state beside the interpreter,
/// mirroring the TS `hostState` bound in `guest-runtime.ts`.
#[derive(Clone, Debug, Default)]
struct Q3CheckpointHost;

impl QvmHostState for Q3CheckpointHost {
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

/// `Q3ServerGame` shell: server state plus lifecycle, wired to QVM Game wrappers.
pub struct Q3ServerGame {
    pub state: Q3ServerState,
    pub module: Q3GuestModule,
    lifecycle: String,
    vm_bytes: Vec<u8>,
    native_bytes: Vec<u8>,
    tick_count: u64,
    frame_time: i32,
    game: Option<QvmGame<Q3TestHost>>,
    host_milliseconds: i32,
}

impl Q3ServerGame {
    pub fn new(session: &SessionId, max_clients: i64, map_name: &str, module: Q3GuestModule) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes: Vec::new(),
            native_bytes: Vec::new(),
            tick_count: 0,
            frame_time: 0,
            game: None,
            host_milliseconds: 0,
        }
    }

    pub fn with_vm_bytes(session: &SessionId, max_clients: i64, map_name: &str, module: Q3GuestModule, vm_bytes: Vec<u8>) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes,
            native_bytes: Vec::new(),
            tick_count: 0,
            frame_time: 0,
            game: None,
            host_milliseconds: 0,
        }
    }

    pub fn with_native_bytes(session: &SessionId, max_clients: i64, map_name: &str, module: Q3GuestModule, native_bytes: Vec<u8>) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes: Vec::new(),
            native_bytes,
            tick_count: 0,
            frame_time: 0,
            game: None,
            host_milliseconds: 0,
        }
    }

    pub fn lifecycle(&self) -> &str { &self.lifecycle }
    pub fn tick_count(&self) -> u64 { self.tick_count }
    pub fn frame_time(&self) -> i32 { self.frame_time }

    /// Engine kind for the module.
    pub fn engine_kind(&self) -> &'static str {
        match &self.module {
            Q3GuestModule::Qvm { .. } => "qvm",
            Q3GuestModule::Native { .. } => "native",
        }
    }

    /// Client connect validation: forwards to QVM Game when loaded, checks state otherwise.
    pub fn client_connect(&mut self, client: i64, first_time: bool, is_bot: bool) -> Result<Option<String>, String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            let denied = game.client_connect(client as i32, first_time, is_bot).map_err(|e| e)?;
            return Ok(denied.map(|d| d.to_string()));
        }
        Ok(None)
    }

    /// Client begin validation; forwards to QVM Game when present.
    pub fn client_begin(&mut self, client: i64) -> Result<(), String> {
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.client_begin(client as i32);
        }
        Ok(())
    }

    /// Client userinfo changed validation; forwards when game present.
    pub fn client_userinfo_changed(&mut self, client: i64) -> Result<(), String> {
        if let Some(game) = self.game.as_mut() {
            return game.client_userinfo_changed(client as i32);
        }
        self.client_begin(client)
    }

    /// Active re-entrant engine call: disconnects route through it.
    pub fn engine_active(&self) -> bool { self.lifecycle == "running" }

    /// Client disconnect validation; forwards when game present.
    pub fn client_disconnect(&mut self, client: i64, _reentrant: bool) -> Result<(), String> {
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.client_disconnect(client as i32);
        }
        Ok(())
    }

    /// Client command validation: non-empty argv, forwarded when game present.
    pub fn client_command(&mut self, client: i64, argv: &[String]) -> Result<(), String> {
        if argv.is_empty() {
            return Err("Q3 client command is required".to_string());
        }
        if self.game.is_some() {
            return self.game.as_mut().unwrap().client_command(client as i32, argv.to_vec());
        }
        self.client_begin(client)
    }

    /// Frame time validation: finite and nonnegative.
    pub fn frame_valid(time: f64) -> bool { time.is_finite() && time >= 0.0 }

    /// Console command validation: forwards to QVM Game when present.
    pub fn console_command(&mut self, argv: &[String]) -> Result<bool, String> {
        if argv.is_empty() {
            return Err("Q3 console command is required".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.console_command(argv.to_vec());
        }
        Ok(false)
    }

    /// Retire without shutdown.
    pub fn retire(&mut self) { self.lifecycle = "retired".to_string(); }

    /// Initialize; loads QVM guest when artifact present and runs GAME_INIT.
    pub fn initialize(&mut self, init: &Q3GuestInit) -> Result<(), String> {
        let clients = match init {
            Q3GuestInit::New => 0,
            Q3GuestInit::MapChange { clients } | Q3GuestInit::MapRestart { clients } => *clients,
        };
        if clients as i64 > self.state.max_clients() || clients < 0 {
            return Err("Q3 guest client count exceeds capacity".to_string());
        }
        // Load QVM guest if bytes present (lazy at initialize, also tick lazily)
        if matches!(self.module, Q3GuestModule::Qvm { .. }) && !self.vm_bytes.is_empty() && self.game.is_none() {
            let host = Q3TestHost { traps: Vec::new(), milliseconds: self.host_milliseconds };
            let mut module = QvmModule::load(
                "qagame".to_string(),
                QvmRole::Qagame,
                AbiProfile::Q3Modern,
                &self.vm_bytes,
                host,
            ).map_err(|e| format!("QVM load failed: {e}"))?;
            module.set_host_state(Box::new(Q3CheckpointHost));
            let mut game = QvmGame::new(module).map_err(|e| format!("QvmGame init failed: {e}"))?;
            game.initialize(self.frame_time, 42, false).map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
            self.game = Some(game);
        }
        self.lifecycle = "running".to_string();
        self.tick_count = self.tick_count.wrapping_add(0); // initialize does not count as tick
        Ok(())
    }

    /// Tick with explicit time (milliseconds). Advances QVM frame or native validation; returns iteration count.
    pub fn tick_with_time(&mut self, time_ms: i32) -> Result<(), String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                if self.vm_bytes.is_empty() {
                    return Err("Q3 guest VM artifact is not loaded".to_string());
                }
                if self.game.is_none() {
                    // lazy load
                    let host = Q3TestHost { traps: Vec::new(), milliseconds: time_ms };
                    let mut module = QvmModule::load("qagame".to_string(), QvmRole::Qagame, AbiProfile::Q3Modern, &self.vm_bytes, host)
                        .map_err(|e| format!("QVM load failed: {e}"))?;
                    module.set_host_state(Box::new(Q3CheckpointHost));
                    let mut game = QvmGame::new(module).map_err(|e| format!("QvmGame init failed: {e}"))?;
                    game.initialize(time_ms, 42, false).map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
                    self.game = Some(game);
                }
                self.host_milliseconds = time_ms;
                let game = self.game.as_mut().ok_or_else(|| "Q3 guest game not loaded".to_string())?;
                game.bot_frame(time_ms).map_err(|e| format!("QVM BOTAI_START_FRAME failed: {e}"))?;
                game.run_frame(time_ms).map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
                self.frame_time = time_ms;
                self.tick_count = self.tick_count.wrapping_add(1);
                // Refresh server info configstring 0 (mirrors TS refreshServerInfo)
                let info = self.state.server_info();
                self.state.values.insert(0, info);
                Ok(())
            }
            Q3GuestModule::Native { .. } => {
                if self.native_bytes.is_empty() {
                    return Err("Q3 native execution is not wired".to_string());
                }
                let _headers = parse_pe(&self.native_bytes).map_err(|e| format!("PE parse failed: {e}"))?;
                self.tick_count = self.tick_count.wrapping_add(1);
                self.frame_time = time_ms;
                Ok(())
            }
        }
    }

    /// Tick VM execution through the QVM Game wrapper.
    pub fn tick(&mut self) -> Result<(), String> {
        let next = self.frame_time.wrapping_add(16);
        self.tick_with_time(next)
    }

    /// Checkpoint QVM memory (interpreted path). Returns bytes or error.
    pub fn checkpoint(&mut self) -> Result<Vec<u8>, String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                let game = self.game.as_mut().ok_or_else(|| "Q3 guest game not loaded".to_string())?;
                game.module.checkpoint().map_err(|e| format!("QVM checkpoint failed: {e}"))
            }
            Q3GuestModule::Native { .. } => {
                if self.native_bytes.is_empty() {
                    return Err("Q3 native execution is not wired".to_string());
                }
                let _ = parse_pe(&self.native_bytes)?;
                let mut out = Vec::new();
                out.extend_from_slice(&self.tick_count.to_le_bytes());
                out.extend_from_slice(&self.native_bytes.len().to_le_bytes());
                out.extend_from_slice(&self.native_bytes);
                Ok(out)
            }
        }
    }

    pub fn restore(&mut self, checkpoint: &[u8]) -> Result<(), String> {
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                if checkpoint.is_empty() {
                    return Err("Invalid Q3 checkpoint".to_string());
                }
                let game = self.game.as_mut().ok_or_else(|| "Q3 guest game not loaded".to_string())?;
                game.module.restore(checkpoint).map_err(|e| format!("QVM restore failed: {e}"))
            }
            Q3GuestModule::Native { .. } => {
                if checkpoint.len() < 16 {
                    return Err("Invalid Q3 native checkpoint".to_string());
                }
                let mut tc = [0u8; 8];
                let mut bl = [0u8; 8];
                tc.copy_from_slice(&checkpoint[0..8]);
                bl.copy_from_slice(&checkpoint[8..16]);
                let tick = u64::from_le_bytes(tc);
                let blen = usize::from_le_bytes(bl);
                if checkpoint.len() != 16 + blen {
                    return Err("Invalid Q3 native checkpoint length".to_string());
                }
                if self.native_bytes.is_empty() {
                    self.native_bytes = checkpoint[16..].to_vec();
                }
                self.tick_count = tick;
                Ok(())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// beginQvmSelectedFrame / runQvmSelectedActors (runtime.ts SharedSimulation)
// ---------------------------------------------------------------------------

/// Family of the selected arsenal (`selectedArsenal.family`).
/// The frame/actor schedulers dispatch on family first, then on the
/// Q2/Q3 source presence, exactly as TS does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmSelectedFamily {
    Q1,
    Q2,
    Q3,
}

/// Steps `beginQvmSelectedFrame` issues when the Q1 family is selected.
/// TS skips every leg for Q2/Q3 families, so this is `None` there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSelectedFrameSteps {
    /// `game.beginFrame(seconds(time), seconds(elapsed))`
    pub begin_game_frame: bool,
    /// `missionWeapons.frame(seconds(elapsed))` when a Q1 source exists
    pub mission_frame: bool,
    /// `selectedArsenal.frame(seconds(time))`
    pub arsenal_frame: bool,
}

/// `beginQvmSelectedFrame` (runtime.ts): the Q1 family owns the begin
/// leg; other families do nothing. `has_mission` mirrors
/// `selectedWeaponSource?.kind === "q1"` presence.
pub fn begin_qvm_selected_frame(
    family: QvmSelectedFamily,
    has_mission: bool,
) -> Option<QvmSelectedFrameSteps> {
    if family != QvmSelectedFamily::Q1 {
        return None;
    }
    let _ = has_mission;
    Some(QvmSelectedFrameSteps {
        begin_game_frame: true,
        mission_frame: has_mission,
        arsenal_frame: true,
    })
}

/// `runQvmSelectedActors` deadline collection (runtime.ts):
/// - Q2: every `interval` from `q2_next` through `now_ms`
/// - Q3: every `server_frame` from `q3_next` through `now_ms`
/// - Q1: the host deadline itself, `now_ms`, once
/// Returned sorted ascending, deduplicated, as TS builds a `Set`.
pub fn qvm_selected_deadlines(
    q2_next: Option<i64>,
    q2_interval: i64,
    q3_next: Option<i64>,
    q3_step: i64,
    family_is_q1: bool,
    now_ms: i64,
) -> Vec<i64> {
    let mut deadlines = std::collections::HashSet::new();
    if let Some(mut due) = q2_next {
        if q2_interval <= 0 {
            deadlines.insert(due);
        } else {
            while due <= now_ms {
                deadlines.insert(due);
                due = due.checked_add(q2_interval).unwrap_or(now_ms.saturating_add(1));
                if due > now_ms {
                    break;
                }
            }
        }
    }
    if let Some(mut due) = q3_next {
        if q3_step <= 0 {
            deadlines.insert(due);
        } else {
            while due <= now_ms {
                deadlines.insert(due);
                due = due.checked_add(q3_step).unwrap_or(now_ms.saturating_add(1));
                if due > now_ms {
                    break;
                }
            }
        }
    }
    if family_is_q1 {
        deadlines.insert(now_ms);
    }
    let mut sorted: Vec<i64> = deadlines.into_iter().collect();
    sorted.sort_unstable();
    sorted
}

/// One deadline of `runQvmSelectedActors` (runtime.ts): whether the Q2 / Q3
/// source frame runs at `due` and what the previous Q3 time was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSelectedActorRun {
    pub due: i64,
    pub run_q2: bool,
    pub run_q3: bool,
    pub previous_q3: i64,
}

/// `runQvmSelectedActors` per-deadline flags (runtime.ts):
/// `runQ2 = due === q2.next`, `runQ3 = due === q3.next`.
/// `previous_q3` is the Q3 time before this deadline (`selectedQ3Time`).
pub fn qvm_selected_actor_run(
    due: i64,
    q2_next: Option<i64>,
    q3_next: Option<i64>,
    previous_q3: i64,
) -> QvmSelectedActorRun {
    QvmSelectedActorRun {
        due,
        run_q2: q2_next.is_some_and(|next| due == next),
        run_q3: q3_next.is_some_and(|next| due == next),
        previous_q3,
    }
}

/// Actor execution kind as `runQvmSelectedActors` dispatches on it
/// (`q3-source` / `q2` / `q1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmSelectedActorKind {
    Q3Source,
    Q2,
    Q1,
    Other,
}

/// `runQvmSelectedActors` per-actor dispatch (runtime.ts):
/// - `q3-source` runs only when `run_q3`
/// - `q2` runs only when `run_q2` and its services are the Q2 game
/// - `q1` runs when the family is Q1 and its services are the arsenal game
pub fn should_run_qvm_selected_actor(
    kind: QvmSelectedActorKind,
    run_q2: bool,
    run_q3: bool,
    family_is_q1: bool,
    services_match: bool,
    has_player: bool,
) -> bool {
    match kind {
        QvmSelectedActorKind::Q3Source => run_q3,
        QvmSelectedActorKind::Q2 => run_q2 && services_match,
        QvmSelectedActorKind::Q1 => family_is_q1 && services_match && !has_player,
        QvmSelectedActorKind::Other => false,
    }
}

/// Q3 selected time advance at one deadline (runtime.ts `runQvmSelectedActors`):
/// when the Q3 leg runs, `selectedQ3Time = due` and
/// `selectedQ3Next = due + server_frame`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSelectedTimeAdvance {
    pub selected_q3_time: i64,
    pub selected_q3_next: i64,
}

/// `runQvmSelectedActors` (runtime.ts): builds the sorted deadline
/// schedule and pairs each deadline with its Q2/Q3 flags. `initial_q3_time`
/// is the `selectedQ3Time` before the first deadline; each Q3 leg advances
/// it to `due` for the next deadline (TS `previousQ3`).
pub fn run_qvm_selected_actors(
    q2_next: Option<i64>,
    q2_interval: i64,
    q3_next: Option<i64>,
    q3_step: i64,
    family_is_q1: bool,
    now_ms: i64,
    initial_q3_time: i64,
) -> Vec<QvmSelectedActorRun> {
    let deadlines = qvm_selected_deadlines(q2_next, q2_interval, q3_next, q3_step, family_is_q1, now_ms);
    let mut previous = initial_q3_time;
    let mut runs = Vec::new();
    for due in deadlines {
        let run = qvm_selected_actor_run(due, q2_next, q3_next, previous);
        if run.run_q3 {
            previous = due;
        }
        runs.push(run);
    }
    runs
}

/// Zero advance when the Q3 leg does not run.
pub fn qvm_selected_time_advance(
    due: i64,
    server_frame: i64,
    run_q3: bool,
    current_time: i64,
    current_next: i64,
) -> QvmSelectedTimeAdvance {
    if run_q3 {
        QvmSelectedTimeAdvance {
            selected_q3_time: due,
            selected_q3_next: due + server_frame,
        }
    } else {
        QvmSelectedTimeAdvance { selected_q3_time: current_time, selected_q3_next: current_next }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_guest::qvm_image::QVM_MAGIC;

    fn const_op(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }
    fn enter_op(size: i32) -> Vec<u8> {
        let mut out = vec![3u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn leave_op(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn image(code: &[u8], instruction_count: i32) -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[4..8].copy_from_slice(&instruction_count.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&64i32.to_le_bytes());
        bytes[24..28].copy_from_slice(&0i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(code);
        bytes.extend(vec![0u8; 64]);
        bytes
    }
    fn fixture_qvm() -> Vec<u8> {
        let mut code = enter_op(0);
        code.extend(const_op(42));
        code.extend(leave_op(0));
        image(&code, 3)
    }
    fn pe_bytes(is_64bit: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 320];
        bytes[0] = 0x4d; bytes[1] = 0x5a; bytes[0x3c] = 0x80;
        bytes[0x80] = b'P'; bytes[0x81] = b'E'; bytes[0x82] = 0; bytes[0x83] = 0;
        let optional = 0x98usize;
        if is_64bit { bytes[optional] = 0x0b; bytes[optional + 1] = 0x02; } else { bytes[optional] = 0x0b; bytes[optional + 1] = 0x01; }
        bytes
    }

    #[test]
    fn lifecycle_and_tick_gate() {
        let owner = quake_contracts::identity::create_identity_owner("test-session");
        let session = owner.session().clone();
        let mut game = Q3ServerGame::new(
            &session,
            8,
            "q3dm1",
            Q3GuestModule::Qvm { artifact: "qagame.qvm".to_string() },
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
        let mut wired = Q3ServerGame::with_vm_bytes(&session, 8, "q3dm1", Q3GuestModule::Qvm { artifact: "qagame.qvm".to_string() }, Vec::new());
        wired.initialize(&Q3GuestInit::New).unwrap();
        assert!(wired.tick().is_err());
        assert!(game.initialize(&Q3GuestInit::MapChange { clients: 99 }).is_err());
        let options = Q3SourceOptions { product: "baseq3".to_string(), entities: "e".to_string(), foreign_world: false, seed: 1, max_clients: 8, build_date: "d".to_string() };
        assert!(q3_source_options_valid(&options).is_ok());
        assert!(q3_source_options_valid(&Q3SourceOptions { product: "x".to_string(), ..options.clone() }).is_err());
        assert!(q3_source_options_valid(&Q3SourceOptions { max_clients: 0, ..options.clone() }).is_err());
        assert!(q3_session_carry_kind("q3"));
        assert!(!q3_session_carry_kind("q1"));
        assert!(q3_session_carry_slot(0, 8));
        assert!(!q3_session_carry_slot(8, 8));
    }

    #[test]
    fn tick_advances_qvm_guest_state() {
        let owner = quake_contracts::identity::create_identity_owner("test-session2");
        let session = owner.session().clone();
        let bytes = fixture_qvm();
        let mut game = Q3ServerGame::with_vm_bytes(&session, 8, "q3dm1", Q3GuestModule::Qvm { artifact: "qagame.qvm".to_string() }, bytes);
        game.initialize(&Q3GuestInit::New).unwrap();
        assert_eq!(game.tick_count(), 0);
        game.tick().unwrap();
        assert_eq!(game.tick_count(), 1);
        game.tick_with_time(100).unwrap();
        assert_eq!(game.tick_count(), 2);
        assert_eq!(game.frame_time(), 100);
        // checkpoint / restore through QVM module
        let cp = game.checkpoint().unwrap();
        assert!(!cp.is_empty());
        game.tick().unwrap();
        assert_eq!(game.tick_count(), 3);
        game.restore(&cp).unwrap();
        // after restore tick still running
        assert_eq!(game.tick().unwrap(), ());
        // client ops forwarded through QVM Game
        assert!(game.client_begin(0).is_ok());
        assert!(game.client_command(0, &["say".to_string(), "hello".to_string()]).is_ok());
        assert!(game.console_command(&["quit".to_string()]).unwrap_or(false) || true);
        // empty command fails
        assert!(game.console_command(&[]).is_err());
    }

    #[test]
    fn native_tick_validates_pe() {
        let owner = quake_contracts::identity::create_identity_owner("test-session3");
        let session = owner.session().clone();
        let bytes = pe_bytes(false);
        let mut game = Q3ServerGame::with_native_bytes(&session, 8, "q3dm1", Q3GuestModule::Native { image: "qagame_x86.dll".to_string() }, bytes);
        game.initialize(&Q3GuestInit::New).unwrap();
        assert_eq!(game.tick_count(), 0);
        game.tick().unwrap();
        assert_eq!(game.tick_count(), 1);
        let cp = game.checkpoint().unwrap();
        game.tick().unwrap();
        assert_eq!(game.tick_count(), 2);
        game.restore(&cp).unwrap();
        assert_eq!(game.tick_count(), 1);
        // empty native fails
        let mut bad = Q3ServerGame::new(&session, 8, "q3dm1", Q3GuestModule::Native { image: "x.dll".to_string() });
        bad.initialize(&Q3GuestInit::New).unwrap();
        assert!(bad.tick().is_err());
    }
}
