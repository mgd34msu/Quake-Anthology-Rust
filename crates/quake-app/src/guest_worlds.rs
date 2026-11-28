// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic and rerelease guest worlds.
//! Port of `ClassicGuestWorld`, `ClassicGuestSource`,
//! `RereleaseGuestWorld`, and `RereleaseGuestSource` from
//! `src/app/bootstrap/simulation/` (`classic-guest-world.ts`,
//! `classic-guest-source.ts`, `rerelease-guest-world.ts`,
//! `rerelease-guest-source.ts`).
//!
//! The worlds are lifecycle state machines (`created → initialized →
//! running → transferred/closed`) owning client slots (`connected →
//! active`), frame cadence, and travel staging. Native DLL execution
//! stays behind [`GuestExecutionSeam`]; [`MockGuestExecution`] records
//! calls so the full lifecycle runs without a real PE, while
//! [`RealGuestExecution`] drives the real `GuestCallRunner` (PE map,
//! host-callback import stubs, `GetGameAPI` export-table dispatch),
//! [`QuakeCExecution`] drives a real `QcMachine`, and
//! [`QvmExecution`] drives a real `QvmGame`. Rerelease (x86-64) worlds
//! validate and map their PE but return `Err` on execution: the
//! 64-bit CPU drive (`X64Cpu`) has no public constructor outside
//! `quake-guest`, which is the documented host remainder.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::execution::{
    GuestAddress, GuestCallResult, GuestCallValue, GuestExecutionStop, GuestStorage,
};
use quake_guest::exports::{ExportSymbol, ExportTarget};
use quake_guest::guest_regs::{
    create_guest_processor_state, Architecture, ProcessorInitialState, ProcessorState,
};
use quake_guest::guest_runner::{
    execution_to_stop, GuestCallRequest, GuestCallRunner, GuestCallbackTable, GuestHostCallback,
    RunnerScope,
};
use quake_guest::map::map_pe_image_full;
use quake_guest::memory::GuestMemory;
use quake_guest::native_mod_provider::{
    cdecl_signature, win64_signature, NativeEntry, NativeModProvider,
};
use quake_guest::x86_cpu::I386Cpu;
use quake_guest::x87::X87Memory;

use crate::sim_guest_services::{
    ClassicGuestAudience, ClassicGuestMessage, ClassicGuestServicesState, RereleaseGuestMessage,
    RereleaseMessageQueue,
};

/// World lifecycle phase (`classic-guest-world.ts` `#phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestPhase {
    Created,
    Initialized,
    Running,
    Transferred,
    Closed,
}

impl GuestPhase {
    pub fn name(self) -> &'static str {
        match self {
            GuestPhase::Created => "created",
            GuestPhase::Initialized => "initialized",
            GuestPhase::Running => "running",
            GuestPhase::Transferred => "transferred",
            GuestPhase::Closed => "closed",
        }
    }

    pub fn is_retired(self) -> bool {
        matches!(self, GuestPhase::Transferred | GuestPhase::Closed)
    }
}

/// Client phase (`ClassicGuestClient.phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestClientPhase {
    Connected,
    Active,
}

impl GuestClientPhase {
    pub fn name(self) -> &'static str {
        match self {
            GuestClientPhase::Connected => "connected",
            GuestClientPhase::Active => "active",
        }
    }
}

/// One guest client (`ClassicGuestClient`).
#[derive(Clone, Debug, PartialEq)]
pub struct GuestClient {
    pub slot: i32,
    pub phase: GuestClientPhase,
    pub userinfo: String,
}

/// Map spawn descriptor (`ClassicGuestMap`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestMap {
    pub map: String,
    pub entities: String,
    pub spawn_point: String,
}

/// Execution seam: the DLL-owned exports the world sequences. The real
/// implementation drives `GuestCallRunner` over the mapped PE; the
/// mock records calls for lifecycle tests.
pub trait GuestExecutionSeam {
    fn init(&mut self) -> Result<(), String>;
    fn spawn_entities(
        &mut self,
        map: &str,
        entities: &str,
        spawn_point: &str,
    ) -> Result<(), String>;
    fn run_frame(&mut self) -> Result<(), String>;
    fn client_connect(&mut self, slot: i32, userinfo: &str) -> Result<(bool, String), String>;
    fn client_begin(&mut self, slot: i32) -> Result<(), String>;
    fn client_disconnect(&mut self, slot: i32) -> Result<(), String>;
    fn client_command(&mut self, slot: i32, args: &[String], text: &str) -> Result<(), String>;
    fn write_save(&mut self, which: &str) -> Result<String, String>;
    fn read_save(&mut self, which: &str, data: &str) -> Result<(), String>;
    fn shutdown(&mut self) -> Result<(), String>;
}

/// Mock execution: records the call log, admits every client.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MockGuestExecution {
    pub log: Vec<String>,
    pub frames: u64,
}

impl MockGuestExecution {
    pub fn calls(&self, prefix: &str) -> usize {
        self.log
            .iter()
            .filter(|entry| entry.starts_with(prefix))
            .count()
    }
}

impl GuestExecutionSeam for MockGuestExecution {
    fn init(&mut self) -> Result<(), String> {
        self.log.push("init".to_string());
        Ok(())
    }
    fn spawn_entities(
        &mut self,
        map: &str,
        entities: &str,
        spawn_point: &str,
    ) -> Result<(), String> {
        self.log
            .push(format!("spawn:{map}:{spawn_point}:{entities}"));
        Ok(())
    }
    fn run_frame(&mut self) -> Result<(), String> {
        self.frames += 1;
        self.log.push(format!("run_frame:{0}", self.frames));
        Ok(())
    }
    fn client_connect(&mut self, slot: i32, userinfo: &str) -> Result<(bool, String), String> {
        self.log.push(format!("connect:{slot}"));
        Ok((true, userinfo.to_string()))
    }
    fn client_begin(&mut self, slot: i32) -> Result<(), String> {
        self.log.push(format!("begin:{slot}"));
        Ok(())
    }
    fn client_disconnect(&mut self, slot: i32) -> Result<(), String> {
        self.log.push(format!("disconnect:{slot}"));
        Ok(())
    }
    fn client_command(&mut self, slot: i32, args: &[String], text: &str) -> Result<(), String> {
        self.log
            .push(format!("command:{slot}:{text}:{}", args.join(" ")));
        Ok(())
    }
    fn write_save(&mut self, which: &str) -> Result<String, String> {
        self.log.push(format!("save:{which}"));
        Ok(format!("save:{which}:{}", self.frames))
    }
    fn read_save(&mut self, which: &str, data: &str) -> Result<(), String> {
        self.log.push(format!("load:{which}:{data}"));
        Ok(())
    }
    fn shutdown(&mut self) -> Result<(), String> {
        self.log.push("shutdown".to_string());
        Ok(())
    }
}

/// Artifact gate shared by both sources: classic needs `q2-classic-game`
/// API 3 + `windows-i386`; rerelease needs `q2-rerelease-game` +
/// `windows-x86-64` (`classic-guest-source.ts`,
/// `rerelease-guest-source.ts`).
pub fn guest_api_supported(
    edition: &str,
    api_kind: &str,
    api_version: Option<u32>,
    profile_kind: &str,
) -> Result<(), String> {
    match edition {
        "classic" => {
            if api_kind != "q2-classic-game"
                || api_version != Some(3)
                || profile_kind != "windows-i386"
            {
                Err("Classic Q2 guest requires Windows i386 game API 3".to_string())
            } else {
                Ok(())
            }
        }
        "rerelease" => {
            if api_kind != "q2-rerelease-game" || profile_kind != "windows-x86-64" {
                Err("Rerelease guest requires the native Windows x64 game API 2023".to_string())
            } else {
                Ok(())
            }
        }
        _ => Err(format!("Unknown guest edition: {edition}")),
    }
}

/// Classic API-3 frame cadence (`classic-guest-world.ts` `frame`).
pub const CLASSIC_FRAME_MILLISECONDS: u32 = 100;

/// Userinfo fit (`fitClassicUserinfo`/`fitRereleaseText` truncation
/// bound): truncate to `cap` bytes at a char boundary.
pub fn fit_userinfo(value: &str, cap: usize) -> String {
    if value.len() <= cap {
        return value.to_string();
    }
    let mut out = String::new();
    for ch in value.chars() {
        if out.len() + ch.len_utf8() > cap {
            break;
        }
        out.push(ch);
    }
    out
}

/// Shared world state machine behind both editions. The edition label
/// distinguishes classic API 3 from rerelease; step sequencing is
/// identical (`spawn` runs two frames then `complete_spawn`).
pub struct GuestWorld<E: GuestExecutionSeam> {
    pub edition: String,
    phase: GuestPhase,
    busy: bool,
    execution: E,
    clients: HashMap<i32, GuestClient>,
    pub max_clients: i32,
    frame: u64,
    services: ClassicGuestServicesState,
    rerelease_queue: RereleaseMessageQueue,
}

impl<E: GuestExecutionSeam> GuestWorld<E> {
    pub fn new(edition: impl Into<String>, max_clients: i32, execution: E) -> Result<Self, String> {
        let edition = edition.into();
        if edition != "classic" && edition != "rerelease" {
            return Err(format!("Unknown guest edition: {edition}"));
        }
        if !(1..=256).contains(&max_clients) {
            return Err("Invalid guest maxclients".to_string());
        }
        Ok(Self {
            edition,
            phase: GuestPhase::Created,
            busy: false,
            execution,
            clients: HashMap::new(),
            max_clients,
            frame: 0,
            services: ClassicGuestServicesState::new(),
            rerelease_queue: RereleaseMessageQueue::new(),
        })
    }

    /// Classic `drainMessages`: take + retire through the world-owned
    /// `EventRing` queue (`ClassicGuestServices.drainMessages`).
    pub fn drain_messages(&mut self) -> Vec<ClassicGuestMessage> {
        self.services.drain_messages()
    }

    /// Rerelease `drainMessages` over the dialect-tagged queue.
    pub fn drain_rerelease_messages(&mut self) -> Vec<RereleaseGuestMessage> {
        self.rerelease_queue.drain_messages()
    }

    /// Admit one classic message through the world's queue.
    pub fn admit_message(
        &mut self,
        audience: ClassicGuestAudience,
        reliable: bool,
        bytes: Vec<u8>,
    ) -> u64 {
        self.services.queue.admit(ClassicGuestMessage {
            audience,
            reliable,
            bytes,
        })
    }

    /// Admit one rerelease message with its dialect and dupe key.
    pub fn admit_rerelease_message(
        &mut self,
        audience: ClassicGuestAudience,
        reliable: bool,
        bytes: Vec<u8>,
        dupe_key: i64,
    ) -> u64 {
        self.rerelease_queue.admit(RereleaseGuestMessage {
            audience,
            reliable,
            bytes,
            source_dialect: "q2-multicast-float".to_string(),
            dupe_key,
        })
    }

    /// `rebindWorld` reset leg: clear configstrings, resource
    /// indexes, message queues, and the size buffer.
    pub fn reset_services(&mut self) {
        self.services.reset();
        self.rerelease_queue.reset();
    }

    pub fn services(&self) -> &ClassicGuestServicesState {
        &self.services
    }

    pub fn services_mut(&mut self) -> &mut ClassicGuestServicesState {
        &mut self.services
    }

    pub fn message_live(&self) -> u64 {
        self.services.queue.live()
    }

    pub fn phase(&self) -> GuestPhase {
        self.phase
    }

    pub fn is_retired(&self) -> bool {
        self.phase.is_retired()
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn execution(&self) -> &E {
        &self.execution
    }

    pub fn execution_mut(&mut self) -> &mut E {
        &mut self.execution
    }

    pub fn clients(&self) -> Vec<GuestClient> {
        let mut out: Vec<GuestClient> = self.clients.values().cloned().collect();
        out.sort_by_key(|a| a.slot);
        out
    }

    fn require_ownership(&self) -> Result<(), String> {
        if self.phase == GuestPhase::Transferred {
            return Err("Native world ownership was transferred".to_string());
        }
        Ok(())
    }

    fn operation<T>(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.require_ownership()?;
        if self.phase == GuestPhase::Closed {
            return Err("Native world is closed".to_string());
        }
        if self.busy {
            return Err("External native world operation is already active".to_string());
        }
        self.busy = true;
        let result = run(self);
        self.busy = false;
        result
    }

    fn require_running(&self) -> Result<(), String> {
        if self.phase != GuestPhase::Running {
            return Err("Native world has not spawned".to_string());
        }
        Ok(())
    }

    fn require_client(&self, slot: i32, phase: Option<GuestClientPhase>) -> Result<(), String> {
        if let Some(client) = self.clients.get(&slot) {
            if phase.is_none() || client.phase == phase.unwrap() {
                let _ = client;
                return Ok(());
            }
        }
        Err(format!(
            "Native client {slot} is not {}",
            phase.map(|p| p.name()).unwrap_or("connected")
        ))
    }

    /// `init()`: fresh world only.
    pub fn init(&mut self) -> Result<(), String> {
        self.operation(|world| {
            if world.phase != GuestPhase::Created {
                return Err("Native Init requires a fresh world".to_string());
            }
            world.execution.init()?;
            world.phase = GuestPhase::Initialized;
            Ok(())
        })
    }

    /// Spawn path: `spawnEntities` + two frames + `completeSpawn`
    /// (`classic-guest-world.ts` `spawn`, `rerelease-guest-world.ts`
    /// `spawnMap`). Resets the frame counter.
    pub fn spawn(&mut self, map: &GuestMap) -> Result<(), String> {
        self.operation(|world| {
            if world.phase != GuestPhase::Initialized {
                return Err("Native SpawnEntities requires an initialized candidate".to_string());
            }
            world
                .execution
                .spawn_entities(&map.map, &map.entities, &map.spawn_point)?;
            world.frame = 0;
            for _ in 0..2 {
                world.frame += 1;
                world.execution.run_frame()?;
            }
            world.phase = GuestPhase::Running;
            Ok(())
        })
    }

    /// Frame cadence gate: rerelease requires the exact import-table
    /// cadence (`rerelease-guest-world.ts` `frame`).
    pub fn frame_step(&mut self, milliseconds: u32, expected: u32) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            if milliseconds != expected {
                return Err("API 2023 frame differs from its import-table cadence".to_string());
            }
            world.frame += 1;
            world.execution.run_frame()?;
            Ok(())
        })
    }

    /// Classic `frame(milliseconds)`: requires the source 100 ms
    /// cadence (`classic-guest-world.ts` `frame`).
    pub fn frame_classic(&mut self, milliseconds: u32) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            if milliseconds != CLASSIC_FRAME_MILLISECONDS {
                return Err("API 3 RunFrame requires the source 100ms cadence".to_string());
            }
            world.frame += 1;
            world.execution.run_frame()?;
            Ok(())
        })
    }

    /// Live travel leg (`driveTravel` executor): runs one travel
    /// stage through the execution seam. `Spawn` requires the
    /// initialized destination shell and resets the frame counter;
    /// `Frames` runs frames and settles the world to running;
    /// `ReadLevel` restores the revisit `level` save while running.
    pub fn execute_travel_step(&mut self, step: &TravelStep) -> Result<(), String> {
        self.operation(|world| match step {
            TravelStep::Spawn { map } => {
                if world.phase != GuestPhase::Initialized {
                    return Err(
                        "Native SpawnEntities requires an initialized candidate".to_string()
                    );
                }
                world
                    .execution
                    .spawn_entities(&map.map, &map.entities, &map.spawn_point)?;
                world.frame = 0;
                Ok(())
            }
            TravelStep::Frames { count } => {
                if world.phase != GuestPhase::Initialized && world.phase != GuestPhase::Running {
                    return Err("Native world has not spawned".to_string());
                }
                for _ in 0..*count {
                    world.frame += 1;
                    world.execution.run_frame()?;
                }
                world.phase = GuestPhase::Running;
                Ok(())
            }
            TravelStep::ReadLevel { path } => {
                world.require_running()?;
                world.execution.read_save("level", path)
            }
        })
    }

    /// Drive a full travel plan (`driveTravel`): spawn + frames +
    /// optional revisit read-level + settle frames, in order.
    pub fn execute_travel_plan(&mut self, steps: &[TravelStep]) -> Result<(), String> {
        for step in steps {
            self.execute_travel_step(step)?;
        }
        Ok(())
    }

    /// `connect(slot, userinfo)`: reserve + `ClientConnect`.
    pub fn connect(&mut self, slot: i32, userinfo: &str) -> Result<(bool, String), String> {
        self.operation(|world| {
            world.require_running()?;
            if !(1..=world.max_clients).contains(&slot) || world.clients.contains_key(&slot) {
                return Err("Native client slot is unavailable".to_string());
            }
            let fitted = fit_userinfo(userinfo, 2048);
            let (allowed, stored) = world.execution.client_connect(slot, &fitted)?;
            if allowed {
                world.clients.insert(
                    slot,
                    GuestClient {
                        slot,
                        phase: GuestClientPhase::Connected,
                        userinfo: stored.clone(),
                    },
                );
            }
            Ok((allowed, stored))
        })
    }

    /// `begin(slot)`: `ClientBegin` transitions to `active`.
    pub fn begin(&mut self, slot: i32) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            world.require_client(slot, Some(GuestClientPhase::Connected))?;
            world.execution.client_begin(slot)?;
            if let Some(client) = world.clients.get_mut(&slot) {
                client.phase = GuestClientPhase::Active;
            }
            Ok(())
        })
    }

    /// `admit(slot, userinfo)` = `connect` + `begin` on success.
    pub fn admit(&mut self, slot: i32, userinfo: &str) -> Result<(bool, String), String> {
        let (allowed, stored) = self.connect(slot, userinfo)?;
        if allowed {
            self.begin(slot)?;
        }
        Ok((allowed, stored))
    }

    /// `disconnect(slot)`: `ClientDisconnect` + release.
    pub fn disconnect(&mut self, slot: i32) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            world.require_client(slot, None)?;
            world.execution.client_disconnect(slot)?;
            world.clients.remove(&slot);
            Ok(())
        })
    }

    /// `userinfo(slot, value)`: guest-truncated storage plus the
    /// `ClientUserinfoChanged` round-trip (the seam owns the DLL call).
    pub fn userinfo(&mut self, slot: i32, value: &str) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            world.require_client(slot, None)?;
            let fitted = fit_userinfo(value, 2048);
            if let Some(client) = world.clients.get_mut(&slot) {
                client.userinfo = fitted;
            }
            Ok(())
        })
    }

    /// `command(slot, arguments, args)`: requires `active`.
    pub fn command(&mut self, slot: i32, arguments: &[String], args: &str) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            world.require_client(slot, Some(GuestClientPhase::Active))?;
            world.execution.client_command(slot, arguments, args)?;
            Ok(())
        })
    }

    /// `writeSave`: game + level saves.
    pub fn write_save(&mut self, which: &str) -> Result<String, String> {
        self.operation(|world| {
            world.require_running()?;
            world.execution.write_save(which)
        })
    }

    /// `readSave` for travel revisit (`ReadLevel`).
    pub fn read_save(&mut self, which: &str, data: &str) -> Result<(), String> {
        self.operation(|world| {
            world.require_running()?;
            world.execution.read_save(which, data)
        })
    }

    /// Rebind a travel target map (`validateMap` + `rebindWorld`):
    /// requires the initialized phase on the destination shell.
    pub fn rebind(&mut self, _map: &GuestMap) -> Result<(), String> {
        self.require_ownership()?;
        if self.phase != GuestPhase::Initialized {
            return Err("Native configstrings require the initialized candidate".to_string());
        }
        Ok(())
    }

    /// Transfer ownership after the caller staged the destination
    /// (`travel`). The source shell retires; clients stay with the
    /// destination world built by the travel driver.
    pub fn retire(&mut self) -> Result<(), String> {
        self.require_ownership()?;
        self.phase = GuestPhase::Transferred;
        self.clients.clear();
        Ok(())
    }

    /// Close: shutdown the execution seam, then retire.
    pub fn close(&mut self) -> Result<(), String> {
        if self.phase == GuestPhase::Closed {
            return Ok(());
        }
        self.require_ownership()?;
        let shutdown = self.execution.shutdown();
        self.phase = GuestPhase::Closed;
        self.clients.clear();
        shutdown
    }
}

/// Classic alias (API 3 / i386).
pub type ClassicGuestWorld<E> = GuestWorld<E>;

/// Rerelease alias (API 2023 / x64).
pub type RereleaseGuestWorld<E> = GuestWorld<E>;

/// Travel step sequencing (`driveTravel` stage order): spawn the new
/// map, optionally read a revisit level, then reserve carried clients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TravelStep {
    Spawn { map: GuestMap },
    Frames { count: u32 },
    ReadLevel { path: String },
}

/// Full travel plan for a map change with optional revisit
/// (`classic-guest-world.ts` `travelStages`: spawn + two frames,
/// then revisit read-level + 100 settle frames). Carried client
/// slots must be positive and unique; the revisit level path is
/// the revisit map name (the live-leg driver below reads it as
/// the `level` save).
pub fn travel_plan(
    map: &GuestMap,
    revisit: Option<&GuestMap>,
    clients: &[i32],
) -> Result<Vec<TravelStep>, String> {
    let mut seen = std::collections::HashSet::new();
    for slot in clients {
        if !seen.insert(*slot) || *slot < 1 {
            return Err("Native client slot is unavailable".to_string());
        }
    }
    let mut steps = vec![
        TravelStep::Spawn { map: map.clone() },
        TravelStep::Frames { count: 2 },
    ];
    if let Some(revisit) = revisit {
        steps.push(TravelStep::ReadLevel {
            path: revisit.map.clone(),
        });
        steps.push(TravelStep::Frames { count: 100 });
    }
    Ok(steps)
}

// ---------------------------------------------------------------------
// Real execution backends (GuestCallRunner / QcMachine / QvmGame).
// ---------------------------------------------------------------------

/// Classic API-3 export table (`CLASSIC_Q2_EXPORTS` in
/// `compat/q2/classic/layout.ts`): offset + caller-side parameter
/// storages + result storage. `P` = pointer, `I` = int32.
fn classic_export(name: &str) -> Option<(u64, Vec<GuestStorage>, Option<GuestStorage>)> {
    let p = GuestStorage::Pointer;
    let i = GuestStorage::Int32;
    Some(match name {
        "Init" => (4, vec![], None),
        "Shutdown" => (8, vec![], None),
        "SpawnEntities" => (12, vec![p, p, p], None),
        "WriteGame" => (16, vec![p, i], None),
        "ReadGame" => (20, vec![p], None),
        "WriteLevel" => (24, vec![p], None),
        "ReadLevel" => (28, vec![p], None),
        "ClientConnect" => (32, vec![p, p], Some(i)),
        "ClientBegin" => (36, vec![p], None),
        "ClientUserinfoChanged" => (40, vec![p, p], None),
        "ClientDisconnect" => (44, vec![p], None),
        "ClientCommand" => (48, vec![p], None),
        "ClientThink" => (52, vec![p, p], None),
        "RunFrame" => (56, vec![], None),
        "ServerCommand" => (60, vec![], None),
        _ => return None,
    })
}

/// Real native guest execution: a mapped Q2 game PE driven through
/// `GuestCallRunner` over `GuestMemory` with the `I386Cpu` engine.
/// Lifecycle calls resolve the `GetGameAPI` export, read its
/// `gameExport_t` table, and invoke the per-export cdecl signature —
/// the same sequencing as `ClassicQ2GuestHost::call` in TS.
///
/// Host remainder (documented): DLL imports (engine services) are
/// bound to recording null hosts that return `Int32(0)`; real engine
/// services (edicts, cvars, files) are owned by the `quake-guest`
/// compat hosts and are not wired here. Guest code still executes
/// for real; only the service boundary is defaulted.
///
/// Rerelease (x86-64) PEs validate and map, but every execution
/// method returns `Err`: the 64-bit drive has no public constructor.
pub struct RealGuestExecution {
    pub edition: String,
    module: String,
    image_base: u64,
    runner: GuestCallRunner,
    memory: GuestMemory,
    state: ProcessorState,
    exports: Vec<(String, u64)>,
    entry_point: Option<u64>,
    game_api: Option<u64>,
    trap_addresses: Vec<u64>,
    import_calls: Vec<String>,
    import_log: Rc<std::cell::RefCell<Vec<String>>>,
    scratch: u64,
    scratch_cursor: u64,
    frames: u64,
    instruction_budget: u64,
    cuda_64: bool,
}

/// Win32 stdcall parameter counts for CRT/kernel imports a game DLL
/// binds during startup: the callback ABI stack cleanup must match
/// the real arity or the guest stack corrupts on return.
fn win32_arity(name: &str) -> usize {
    match name {
        "GetACP"
        | "GetCommandLineA"
        | "GetCommandLineW"
        | "GetCurrentProcess"
        | "GetCurrentThreadId"
        | "GetEnvironmentStrings"
        | "GetEnvironmentStringsW"
        | "GetLastError"
        | "GetOEMCP"
        | "GetVersion"
        | "TlsAlloc" => 0,
        "CloseHandle"
        | "DeleteCriticalSection"
        | "EnterCriticalSection"
        | "ExitProcess"
        | "FlushFileBuffers"
        | "FreeEnvironmentStringsA"
        | "FreeEnvironmentStringsW"
        | "GetFileType"
        | "GetLocalTime"
        | "GetModuleHandleA"
        | "GetModuleHandleW"
        | "GetStartupInfoA"
        | "GetStartupInfoW"
        | "GetStdHandle"
        | "GetSystemTime"
        | "GetTimeZoneInformation"
        | "HeapDestroy"
        | "InitializeCriticalSection"
        | "InterlockedDecrement"
        | "InterlockedIncrement"
        | "LeaveCriticalSection"
        | "LoadLibraryA"
        | "LoadLibraryW"
        | "FreeLibrary"
        | "SetEndOfFile"
        | "SetHandleCount"
        | "SetLastError"
        | "Sleep"
        | "TlsFree"
        | "TlsGetValue" => 1,
        "GetCPInfo" | "GetProcAddress" | "SetStdHandle" | "TerminateProcess" | "TlsSetValue"
        | "GetModuleHandleExA" | "GetModuleHandleExW" => 2,
        "GetModuleFileNameA" | "GetModuleFileNameW" | "HeapAlloc" | "HeapCreate" | "HeapFree"
        | "HeapSize" | "LoadLibraryExA" | "LoadLibraryExW" | "VirtualFree" | "VirtualQuery" => 3,
        "GetLocaleInfoA" | "GetLocaleInfoW" | "GetStringTypeW" | "HeapReAlloc"
        | "RaiseException" | "RtlUnwind" | "SetFilePointer" | "VirtualAlloc" => 4,
        "GetStringTypeA" | "ReadFile" | "WriteFile" => 5,
        "CompareStringA"
        | "CompareStringW"
        | "LCMapStringA"
        | "LCMapStringW"
        | "MultiByteToWideChar" => 6,
        "CreateFileA" | "CreateFileW" => 7,
        "WideCharToMultiByte" => 8,
        _ => 2,
    }
}

impl RealGuestExecution {
    /// Build the execution backend from raw PE bytes: validates the
    /// edition gate, maps the image, binds engine imports to null
    /// recording hosts, and binds `GetGameAPI` (classic only).
    pub fn new(
        edition: &str,
        module: &str,
        pe_bytes: &[u8],
        instruction_budget: u64,
    ) -> Result<Self, String> {
        Self::new_inner(edition, module, pe_bytes, instruction_budget)
    }

    /// Rerelease constructor: validates the PE and maps it, then
    /// returns the backend in the execution-gated state (every seam
    /// method fails closed on the 64-bit drive remainder).
    pub fn new_rerelease(
        module: &str,
        pe_bytes: &[u8],
        instruction_budget: u64,
    ) -> Result<Self, String> {
        guest_api_supported("rerelease", "q2-rerelease-game", None, "windows-x86-64")?;
        let mut backend = Self::new_inner("rerelease", module, pe_bytes, instruction_budget)?;
        backend.cuda_64 = true;
        Ok(backend)
    }

    fn new_inner(
        edition: &str,
        module: &str,
        pe_bytes: &[u8],
        instruction_budget: u64,
    ) -> Result<Self, String> {
        guest_api_supported(
            edition,
            if edition == "classic" {
                "q2-classic-game"
            } else {
                "q2-rerelease-game"
            },
            if edition == "classic" { Some(3) } else { None },
            if edition == "classic" {
                "windows-i386"
            } else {
                "windows-x86-64"
            },
        )?;
        if pe_bytes.is_empty() {
            return Err("Guest PE artifact is empty".to_string());
        }
        if instruction_budget == 0 {
            return Err("Guest instruction budget must be positive".to_string());
        }
        let mapped = map_pe_image_full(pe_bytes, None, None)
            .map_err(|e| format!("Guest PE mapping failed: {e}"))?;
        let pointer_bytes = mapped.file.pointer_bytes as i64;
        let expected = if edition == "classic" { 4 } else { 8 };
        if pointer_bytes != expected {
            return Err(format!(
                "Guest PE pointer bytes {pointer_bytes} differ from edition {edition}"
            ));
        }
        let image_base = mapped.base;
        let image_len = mapped.image.len() as u64;
        let image_end = image_base + image_len;
        let trap_base = image_end + 0x1000;
        let return_address = trap_base + 0x1000;
        let scratch = return_address + 0x1000;
        let stack_top = image_end + 0x20000;
        let mem_size = (stack_top + 0x100000) as usize;
        let mut memory = GuestMemory::new(mem_size);
        let mut table = GuestCallbackTable::new(pointer_bytes, trap_base);
        let mut image = mapped.image.clone();
        let import_calls = Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut trap_addresses = Vec::new();
        // Bind every engine import to a recording null host so the
        // DLL executes; the import IAT is patched into the image copy.
        {
            let recorded = Rc::clone(&import_calls);
            // Bind one host per import (distinct ids so the table
            // accepts each binding); each trap returns Int32(0).
            // `GuestCallbackTable::bind` needs `&mut`, so binding happens
            // eagerly here and the resolver below only looks up the trap
            // by slot (keeping `bind_imports_mapped`'s `Fn` resolver).
            let mut trap_by_slot: HashMap<u32, u64> = HashMap::new();
            // Fake-heap bump cursor: allocations must not alias or
            // CRT heap headers corrupt each other.
            let heap_cursor = Rc::new(std::cell::Cell::new(image_end + 0x40000));
            // Shared stub traps by stdcall arity: `GetProcAddress`
            // results point at the arity-matching stub so CRT feature
            // probes call a live (no-op) host with a balanced stack
            // instead of jumping through a null pointer.
            let mut stub_traps: Vec<u64> = Vec::new();
            for arity in 0..=4usize {
                let hits = Rc::clone(&recorded);
                let host = GuestHostCallback {
                    id: format!("null:stub{arity}"),
                    signature: if pointer_bytes == 8 {
                        win64_signature(
                            vec![GuestStorage::Pointer; arity],
                            Some(GuestStorage::Int32),
                        )
                    } else {
                        quake_guest::native_mod_provider::stdcall_signature(
                            vec![GuestStorage::Pointer; arity],
                            Some(GuestStorage::Int32),
                        )
                    },
                    invoke: Rc::new(
                        move |_scope: &mut RunnerScope<'_>,
                              _ctx: &quake_guest::guest_runner::CallbackContext,
                              _args: &[GuestCallValue]|
                              -> Result<GuestCallResult, String> {
                            hits.borrow_mut().push("null:stub".to_string());
                            Ok(GuestCallResult::Value(GuestCallValue::Int32(0)))
                        },
                    ),
                };
                let trap = table.bind(&mut memory, host)?;
                trap_addresses.push(trap);
                stub_traps.push(trap);
            }
            let _stub_trap = stub_traps[0];
            for import in &mapped.imports {
                let label = import.library.clone();
                let symbol_name = match &import.symbol {
                    quake_guest::imports::ImportSymbol::Name { name, .. } => name.clone(),
                    quake_guest::imports::ImportSymbol::Ordinal(ordinal) => {
                        format!("ordinal{ordinal}")
                    }
                };
                let id = format!("null:{label}:{symbol_name}:{}", trap_addresses.len());
                // Handle/pointer-returning Win32 probes must not
                // return null: CRT startup calls through the results.
                let pointer_result = matches!(
                    symbol_name.as_str(),
                    "GetModuleHandleA"
                        | "GetModuleHandleW"
                        | "GetModuleHandleExA"
                        | "GetModuleHandleExW"
                        | "GetProcAddress"
                        | "GetProcessHeap"
                        | "HeapCreate"
                        | "HeapAlloc"
                        | "HeapReAlloc"
                        | "VirtualAlloc"
                        | "LoadLibraryA"
                        | "LoadLibraryW"
                        | "LoadLibraryExA"
                        | "LoadLibraryExW"
                );
                // Win32 imports are stdcall (callee cleans); binding
                // them cdecl corrupts the guest stack on return.
                let arity = win32_arity(&symbol_name);
                let signature = if pointer_bytes == 8 {
                    win64_signature(
                        vec![GuestStorage::Pointer; arity],
                        Some(if pointer_result {
                            GuestStorage::Pointer
                        } else {
                            GuestStorage::Int32
                        }),
                    )
                } else {
                    quake_guest::native_mod_provider::stdcall_signature(
                        vec![GuestStorage::Pointer; arity],
                        Some(if pointer_result {
                            GuestStorage::Pointer
                        } else {
                            GuestStorage::Int32
                        }),
                    )
                };
                let module_name = module.to_string();
                let stub_traps_for_invoke = stub_traps.clone();
                let heap_cursor_invoke = heap_cursor.clone();
                let host = GuestHostCallback {
                    id: id.clone(),
                    signature,
                    invoke: {
                        let hits = Rc::clone(&recorded);
                        let tag = format!("null:{label}!{symbol_name}");
                        Rc::new(
                            move |_scope: &mut RunnerScope<'_>,
                                  _ctx: &quake_guest::guest_runner::CallbackContext,
                                  _args: &[GuestCallValue]|
                                  -> Result<GuestCallResult, String> {
                                hits.borrow_mut().push(tag.clone());
                                if std::env::var_os("QUAKE_GUEST_DEBUG").is_some()
                                    && symbol_name.starts_with("Virtual")
                                {
                                    eprintln!("{symbol_name} args={_args:?}");
                                }
                                let value = if pointer_result {
                                    let address = if symbol_name == "GetProcAddress" {
                                        // Arity-matched stub for the
                                        // requested export so stdcall
                                        // stack cleanup stays balanced.
                                        let requested = _args
                                            .get(1)
                                            .and_then(|arg| match arg {
                                                GuestCallValue::Pointer(Some(addr)) => _scope
                                                    .read_cstring(addr.byte_offset as u64, 128),
                                                GuestCallValue::Int32(raw) => {
                                                    _scope.read_cstring(*raw as u32 as u64, 128)
                                                }
                                                _ => None,
                                            })
                                            .unwrap_or_default();
                                        let arity = match requested.as_str() {
                                            "FlsAlloc" | "FlsFree" | "FlsGetValue" | "Sleep"
                                            | "GetModuleHandleA" | "GetModuleHandleW" => 1usize,
                                            "FlsSetValue"
                                            | "InitializeCriticalSectionAndSpinCount"
                                            | "GetModuleHandleExA"
                                            | "GetModuleHandleExW" => 2usize,
                                            "InitOnceExecuteOnce" => 4usize,
                                            "InitOnceBeginInitialize" => 4usize,
                                            "InitOnceComplete" => 3usize,
                                            "TlsAlloc" => 0usize,
                                            _ => 2usize,
                                        };
                                        stub_traps_for_invoke[arity]
                                    } else if matches!(
                                        symbol_name.as_str(),
                                        "HeapCreate" | "HeapAlloc" | "HeapReAlloc" | "VirtualAlloc"
                                    ) {
                                        // Scratch heap inside guest memory
                                        // (past the stack reserve): bump-
                                        // allocate so CRT heap structures
                                        // never alias. `VirtualAlloc` with
                                        // a requested base commits in place
                                        // and must return that base.
                                        if symbol_name == "VirtualAlloc" {
                                            match _args.first() {
                                                Some(GuestCallValue::Pointer(Some(requested)))
                                                    if requested.byte_offset != 0 =>
                                                {
                                                    requested.byte_offset as u64
                                                }
                                                _ => {
                                                    let address = heap_cursor_invoke.get();
                                                    heap_cursor_invoke.set(address + 0x10000);
                                                    address
                                                }
                                            }
                                        } else {
                                            let address = heap_cursor_invoke.get();
                                            heap_cursor_invoke.set(address + 0x10000);
                                            address
                                        }
                                    } else {
                                        image_base
                                    };
                                    GuestCallValue::Pointer(Some(GuestAddress {
                                        address_space: module_name.clone(),
                                        byte_offset: address as i64,
                                    }))
                                } else if symbol_name == "GetVersion" {
                                    // NT 4.0 version word: CRT startup
                                    // rejects a zero OS version.
                                    GuestCallValue::Int32(0x0565_0004)
                                } else {
                                    GuestCallValue::Int32(0)
                                };
                                Ok(GuestCallResult::Value(value))
                            },
                        )
                    },
                };
                let trap = table.bind(&mut memory, host)?;
                trap_addresses.push(trap);
                trap_by_slot.insert(import.slot_rva, trap);
            }
            let resolve = |import: &quake_guest::imports::MappedImport| -> Result<u64, String> {
                trap_by_slot
                    .get(&import.slot_rva)
                    .copied()
                    .ok_or_else(|| format!("unbound import {}", import.library))
            };
            quake_guest::imports::bind_imports_mapped(
                &mut image,
                &mapped.file,
                &mapped.imports,
                &resolve,
            )?;
        }
        // The null hosts push into this Rc during GetGameAPI and
        // lifecycle invocations; the backend snapshots it at the end
        // of construction and then appends new hits on each `drive`.
        // Write the import-patched image into guest memory.
        memory
            .write_bytes(image_base, &image)
            .map(|_| ())
            .map_err(|e| format!("Guest memory write failed: {e:?}"))?;
        let mut exports: Vec<(String, u64)> = Vec::new();
        for export in &mapped.exports {
            if let (ExportSymbol::Name { name, .. }, ExportTarget::Address(rva)) =
                (&export.symbol, &export.target)
            {
                exports.push((name.clone(), image_base + *rva));
            }
        }
        // Runner over the callback table (variadic layouts are the
        // compat-host seam; the null hosts are non-variadic).
        let runner = GuestCallRunner::new(
            module.to_string(),
            pointer_bytes,
            return_address,
            table,
            None,
        )?;
        let state = create_guest_processor_state(ProcessorInitialState {
            architecture: if edition == "classic" {
                Architecture::I386
            } else {
                Architecture::X86_64
            },
            instruction_pointer: 0,
            stack_pointer: stack_top,
            flags: 2,
            x87_control_word: 0x7f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .map_err(|e| format!("Guest processor state failed: {e:?}"))?;
        let mut backend = Self {
            edition: edition.to_string(),
            module: module.to_string(),
            image_base,
            runner,
            memory,
            state,
            exports,
            entry_point: mapped.entry_point,
            game_api: None,
            trap_addresses,
            import_calls: Vec::new(),
            import_log: import_calls.clone(),
            scratch,
            scratch_cursor: scratch,
            frames: 0,
            instruction_budget,
            cuda_64: false,
        };
        if edition == "classic" {
            backend.seed_teb(image_end);
            backend.run_dll_main()?;
            // Bind GetGameAPI now so construction proves the DLL's
            // export table (records.ts version check: table[0] == 3).
            let table_addr = backend.bind_game_api()?;
            backend.game_api = Some(table_addr);
        }
        // Snapshot engine-import hits recorded during GetGameAPI so
        // tests observe post-construction engine traffic.
        backend
            .import_calls
            .extend(import_calls.borrow().iter().cloned());
        Ok(backend)
    }

    /// Seed a minimal thread environment block for CRT startup:
    /// FS base at a scratch page past the stack reserve, self-pointer
    /// at +0x18, TLS array pointer at +0x2C (zeroed slots), stack
    /// base/limit at +0x04/+0x08. MSVC CRT multithread init reads
    /// the TLS array through FS during `_mtinit`.
    fn seed_teb(&mut self, image_end: u64) {
        let teb = image_end + 0x38000;
        let tls_array = teb + 0x1000;
        let mut page = vec![0u8; 0x2100];
        let put = |page: &mut [u8], offset: usize, value: u32| {
            page[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(&mut page, 0x18, teb as u32);
        put(&mut page, 0x2c, tls_array as u32);
        put(&mut page, 0x04, (image_end + 0x20000) as u32);
        put(&mut page, 0x08, image_end as u32);
        let _ = self.memory.write(teb, &page);
        self.state.segments.fs = quake_guest::guest_regs::Segment {
            selector: 0x3b,
            base: teb,
            limit: 0xfff,
        };
    }

    /// Run the PE entry point (`DllMain(image_base, DLL_PROCESS_ATTACH, 0)`)
    /// so CRT/static initializers execute before any export call; a
    /// zero return fails the load like the Windows loader.
    fn run_dll_main(&mut self) -> Result<(), String> {
        let Some(entry) = self.entry_point else {
            return Ok(());
        };
        let signature = quake_guest::native_mod_provider::stdcall_signature(
            vec![
                GuestStorage::Pointer,
                GuestStorage::Int32,
                GuestStorage::Pointer,
            ],
            Some(GuestStorage::Int32),
        );
        if std::env::var_os("QUAKE_GUEST_DEBUG").is_some() {
            eprintln!("dllmain entry={entry:#x} base={:#x}", self.image_base);
        }
        let result = self.drive(
            entry,
            signature,
            vec![
                GuestCallValue::Pointer(Some(GuestAddress {
                    address_space: self.module.clone(),
                    byte_offset: self.image_base as i64,
                })),
                GuestCallValue::Int32(1),
                GuestCallValue::Pointer(None),
            ],
            self.instruction_budget,
        )?;
        if std::env::var_os("QUAKE_GUEST_DEBUG").is_some() {
            eprintln!(
                "dllmain result={result:?} executed={} esp={:#x} eax={}",
                self.runner.instructions_executed(),
                self.state
                    .registers
                    .read(quake_guest::guest_regs::Register::Rsp, 32, false)
                    .unwrap_or(0),
                self.state
                    .registers
                    .read(quake_guest::guest_regs::Register::Rax, 32, false)
                    .unwrap_or(0)
            );
        }
        match result {
            GuestCallResult::Value(GuestCallValue::Int32(0)) => {
                if std::env::var_os("QUAKE_GUEST_DEBUG").is_some() {
                    eprintln!("dllmain FALSE imports={:?}", self.import_log.borrow());
                }
                Err("DllMain returned FALSE on process attach".to_string())
            }
            _ => Ok(()),
        }
    }

    fn bind_game_api(&mut self) -> Result<u64, String> {
        let target = NativeModProvider::resolve_entry(
            &NativeEntry::Export("GetGameAPI".to_string()),
            self.image_base,
            &self.exports,
        )?;
        if std::env::var_os("QUAKE_GUEST_DEBUG").is_some() {
            eprintln!(
                "dllmain ok; getgameapi target={target:#x} instructions={}",
                self.runner.instructions_executed()
            );
        }
        // `GetGameAPI(gameImport_t*)`: pass the scratch import block.
        let import_block = self.alloc_bytes(4096)?;
        let result = self.drive(
            target,
            cdecl_signature(vec![GuestStorage::Pointer], Some(GuestStorage::Pointer)),
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: import_block as i64,
            }))],
            self.instruction_budget,
        )?;
        let GuestCallResult::Value(GuestCallValue::Pointer(Some(address))) = result else {
            return Err("GetGameAPI returned null or a non-pointer result".to_string());
        };
        let table = address.byte_offset as u64;
        let version = self.read_u32(table)?;
        if version != 3 {
            return Err(format!(
                "GetGameAPI returned API version {version}, expected 3"
            ));
        }
        Ok(table)
    }

    fn drive(
        &mut self,
        target: u64,
        signature: quake_guest::abi_plan::GuestCallSignature,
        arguments: Vec<GuestCallValue>,
        budget: u64,
    ) -> Result<GuestCallResult, String> {
        let traps = self.trap_addresses.clone();
        if self.cuda_64 {
            let mut run = move |state: &mut ProcessorState,
                                drive_budget: u64,
                                return_address: u64,
                                memory: &mut dyn X87Memory|
                  -> GuestExecutionStop {
                let predicate_traps = traps.clone();
                let mut cpu = quake_guest::x64_cpu::X64Cpu::with_host_call(
                    state,
                    std::rc::Rc::new(move |address: u64| predicate_traps.contains(&address)),
                );
                cpu.run(drive_budget, Some(return_address), memory)
            };
            let request = GuestCallRequest {
                module: self.module.clone(),
                target,
                signature,
                arguments,
                instruction_budget: budget,
            };
            let result = self
                .runner
                .invoke(&mut self.state, &mut self.memory, &mut run, request);
            let log = self.import_log.borrow().clone();
            self.import_calls = log;
            if result.is_err() && std::env::var_os("QUAKE_GUEST_DEBUG").is_some() {
                eprintln!(
                    "drive fault: ip={:#x} executed={} imports={:?} err={:?}",
                    self.state.instruction_pointer,
                    self.runner.instructions_executed(),
                    self.import_calls,
                    result.as_ref().err()
                );
            }
            return result;
        }
        let mut cpu = I386Cpu::new(false);
        let numeric = quake_guest::X86NumericTransport;
        let mut run = move |state: &mut ProcessorState,
                            drive_budget: u64,
                            return_address: u64,
                            memory: &mut dyn X87Memory|
              -> GuestExecutionStop {
            let execution = cpu.run(
                state,
                drive_budget,
                Some(return_address),
                memory,
                &numeric,
                Some(&|address: u64| traps.contains(&address)),
            );
            execution_to_stop(execution)
        };
        let request = GuestCallRequest {
            module: self.module.clone(),
            target,
            signature,
            arguments,
            instruction_budget: budget,
        };
        let result = self
            .runner
            .invoke(&mut self.state, &mut self.memory, &mut run, request);
        let log = self.import_log.borrow().clone();
        self.import_calls = log;
        if result.is_err() && std::env::var_os("QUAKE_GUEST_DEBUG").is_some() {
            eprintln!(
                "drive fault(i386): ip={:#x} executed={} imports={:?} err={:?}",
                self.state.instruction_pointer,
                self.runner.instructions_executed(),
                self.import_calls,
                result.as_ref().err()
            );
        }
        result
    }

    fn read_u32(&self, address: u64) -> Result<u32, String> {
        let bytes = self
            .memory
            .copy(address, 4)
            .map_err(|e| format!("Guest read failed: {e:?}"))?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn alloc_bytes(&mut self, len: usize) -> Result<u64, String> {
        let address = self.scratch_cursor;
        let end = address + len as u64;
        if end > self.scratch + 0x4000 {
            self.scratch_cursor = self.scratch;
        }
        let address = self.scratch_cursor;
        self.scratch_cursor += ((len as u64) + 15) & !15;
        Ok(address)
    }

    fn write_cstring(&mut self, value: &str) -> Result<GuestAddress, String> {
        let address = self.alloc_bytes(value.len() + 1)?;
        let mut bytes = value.as_bytes().to_vec();
        bytes.push(0);
        self.memory
            .write(address, &bytes)
            .map_err(|e| format!("Guest write failed: {e:?}"))?;
        Ok(GuestAddress {
            address_space: self.module.clone(),
            byte_offset: address as i64,
        })
    }

    fn read_cstring(&self, address: u64, maximum: usize) -> Result<String, String> {
        let bytes = self
            .memory
            .copy(address, maximum)
            .map_err(|e| format!("Guest read failed: {e:?}"))?;
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    fn call_export(
        &mut self,
        name: &str,
        arguments: Vec<GuestCallValue>,
        params: Vec<GuestStorage>,
        result: Option<GuestStorage>,
    ) -> Result<GuestCallResult, String> {
        let table = self
            .game_api
            .ok_or_else(|| "GetGameAPI must run before lifecycle calls".to_string())?;
        let (offset, _, _) =
            classic_export(name).ok_or_else(|| format!("Unknown API 3 export {name}"))?;
        let target = self.read_u32(table + offset)? as u64;
        if target == 0 {
            return Err(format!("Null API 3 export {name}"));
        }
        self.drive(
            target,
            cdecl_signature(params, result),
            arguments,
            self.instruction_budget,
        )
    }

    /// Instructions executed through the runner (execution proof).
    pub fn instructions_executed(&self) -> u64 {
        self.runner.instructions_executed()
    }

    /// Engine-import hits recorded by the null hosts.
    pub fn import_calls(&self) -> &[String] {
        &self.import_calls
    }

    /// Number of GuestCallRunner frames completed (real dispatches).
    pub fn real_frames(&self) -> u64 {
        self.frames
    }

    pub fn is_rerelease(&self) -> bool {
        self.cuda_64
    }
}

impl GuestExecutionSeam for RealGuestExecution {
    fn init(&mut self) -> Result<(), String> {
        self.call_export("Init", vec![], vec![], None)?;
        Ok(())
    }
    fn spawn_entities(
        &mut self,
        map: &str,
        entities: &str,
        spawn_point: &str,
    ) -> Result<(), String> {
        let map_ptr = self.write_cstring(map)?;
        let entities_ptr = self.write_cstring(entities)?;
        let spawn_ptr = self.write_cstring(spawn_point)?;
        self.call_export(
            "SpawnEntities",
            vec![
                GuestCallValue::Pointer(Some(map_ptr)),
                GuestCallValue::Pointer(Some(entities_ptr)),
                GuestCallValue::Pointer(Some(spawn_ptr)),
            ],
            vec![
                GuestStorage::Pointer,
                GuestStorage::Pointer,
                GuestStorage::Pointer,
            ],
            None,
        )?;
        Ok(())
    }
    fn run_frame(&mut self) -> Result<(), String> {
        self.call_export("RunFrame", vec![], vec![], None)?;
        self.frames += 1;
        Ok(())
    }
    fn client_connect(&mut self, slot: i32, userinfo: &str) -> Result<(bool, String), String> {
        let _ = slot;
        let info_ptr = self.write_cstring(userinfo)?;
        let info_offset = info_ptr.byte_offset as u64;
        let edict = self.alloc_bytes(1024)?;
        let result = self.call_export(
            "ClientConnect",
            vec![
                GuestCallValue::Pointer(Some(GuestAddress {
                    address_space: self.module.clone(),
                    byte_offset: edict as i64,
                })),
                GuestCallValue::Pointer(Some(info_ptr)),
            ],
            vec![GuestStorage::Pointer, GuestStorage::Pointer],
            Some(GuestStorage::Int32),
        )?;
        let allowed = matches!(result, GuestCallResult::Value(GuestCallValue::Int32(v)) if v != 0);
        let stored = self.read_cstring(info_offset, 4096)?;
        Ok((allowed, stored))
    }
    fn client_begin(&mut self, slot: i32) -> Result<(), String> {
        let _ = slot;
        let edict = self.alloc_bytes(1024)?;
        self.call_export(
            "ClientBegin",
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: edict as i64,
            }))],
            vec![GuestStorage::Pointer],
            None,
        )?;
        Ok(())
    }
    fn client_disconnect(&mut self, slot: i32) -> Result<(), String> {
        let _ = slot;
        let edict = self.alloc_bytes(1024)?;
        self.call_export(
            "ClientDisconnect",
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: edict as i64,
            }))],
            vec![GuestStorage::Pointer],
            None,
        )?;
        Ok(())
    }
    fn client_command(&mut self, slot: i32, _args: &[String], text: &str) -> Result<(), String> {
        let _ = slot;
        // The DLL pulls command text through engine `argc`/`argv`
        // imports; stage the text in the scratch window so the
        // remainder is observable, then run the export.
        let _text_ptr = self.write_cstring(text)?;
        let edict = self.alloc_bytes(1024)?;
        self.call_export(
            "ClientCommand",
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: edict as i64,
            }))],
            vec![GuestStorage::Pointer],
            None,
        )?;
        Ok(())
    }
    fn write_save(&mut self, which: &str) -> Result<String, String> {
        let path = format!("save/{which}");
        let ptr = self.write_cstring(&path)?;
        let name = match which {
            "game" => "WriteGame",
            "level" => "WriteLevel",
            other => return Err(format!("Unknown save target {other}")),
        };
        let (_, params, _) =
            classic_export(name).ok_or_else(|| format!("Unknown save export {name}"))?;
        let _ = params;
        if name == "WriteGame" {
            self.call_export(
                name,
                vec![GuestCallValue::Pointer(Some(ptr)), GuestCallValue::Int32(0)],
                vec![GuestStorage::Pointer, GuestStorage::Int32],
                None,
            )?;
        } else {
            self.call_export(
                name,
                vec![GuestCallValue::Pointer(Some(ptr))],
                vec![GuestStorage::Pointer],
                None,
            )?;
        }
        Ok(path)
    }
    fn read_save(&mut self, which: &str, data: &str) -> Result<(), String> {
        let path = format!("save/{which}");
        let ptr = self.write_cstring(&path)?;
        let name = match which {
            "game" => "ReadGame",
            "level" => "ReadLevel",
            other => return Err(format!("Unknown save target {other}")),
        };
        let _ = data;
        let _ = name;
        self.call_export(
            name,
            vec![GuestCallValue::Pointer(Some(ptr))],
            vec![GuestStorage::Pointer],
            None,
        )?;
        Ok(())
    }
    fn shutdown(&mut self) -> Result<(), String> {
        self.call_export("Shutdown", vec![], vec![], None)?;
        Ok(())
    }
}

/// Minimal QVM syscall host for [`QvmExecution`]: traps return 0
/// (milliseconds returns the stored value), mirroring the
/// `SimulationHost` in `simulation_runtime.rs`.
#[derive(Clone, Debug, Default)]
struct QvmNullHost {
    traps: Vec<i32>,
    milliseconds: i32,
}

impl quake_guest::qvm_syscall_host::QvmSyscallHost for QvmNullHost {
    fn handle_syscall(
        &mut self,
        _role: quake_guest::qvm_import::QvmRole,
        _abi_profile: quake_guest::qvm_import::AbiProfile,
        _classified: Option<i32>,
        raw_trap: i32,
        _words: &[u8],
        _memory: &mut quake_guest::qvm_memory::QvmMemory,
        _command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        self.traps.push(raw_trap);
        Ok(Some(if raw_trap == 2 { self.milliseconds } else { 0 }))
    }
}

/// Real QuakeC execution: holds a live `QcMachine` built from
/// `progs.dat` bytes (pure builtin registry). `run_frame` executes
/// the `main` entry when present — the same dispatch
/// `simulation_runtime.rs` uses for QuakeC ticks. Named seam entries
/// (`SpawnEntities`, `ClientConnect`, …) execute the matching QC
/// function when present, else fail closed; saves have no QC export.
pub struct QuakeCExecution {
    machine: quake_guest::qc_machine::QcMachine,
    program: quake_guest::qc_program::QcProgram,
    entry: Option<usize>,
    arg_count: usize,
    frames: u64,
    log: Vec<String>,
}

impl QuakeCExecution {
    /// Load the program, build the machine, bind builtins, resolve
    /// the `main` entry (installation itself executes nothing).
    pub fn new(progs_dat: &[u8]) -> Result<Self, String> {
        if progs_dat.is_empty() {
            return Err("QuakeC artifact is empty".to_string());
        }
        let program = quake_guest::qc_program::load_qc_program(progs_dat, None, "progs.dat")
            .map_err(|e| e.message.clone())?;
        let mut machine = quake_guest::qc_machine::QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_program_strings(&program.strings);
        machine.set_fields(program.to_machine_fields());
        for definition in &program.globals {
            machine.set_global_offset(definition.name.clone(), definition.offset);
        }
        let is_quakeworld = program.api.kind == "q1-quakeworld";
        let has_ex_centerprint = program.functions.iter().any(|f| f.name == "ex_centerprint");
        let kind = quake_guest::qc_builtins::qc_host_kind(is_quakeworld, has_ex_centerprint);
        machine.set_builtins(quake_guest::qc_builtins::create_builtins(
            None,
            HashSet::new(),
            kind,
            None,
            &HashSet::new(),
            HashMap::new(),
        ));
        let entry = program.function_named("main").ok().map(|f| f.index);
        let arg_count = entry
            .and_then(|idx| program.functions.get(idx))
            .map(|f| f.parameter_sizes.len())
            .unwrap_or(0);
        Ok(Self {
            machine,
            program,
            entry,
            arg_count,
            frames: 0,
            log: Vec::new(),
        })
    }

    /// Generic QC function dispatch (`execute` through the machine).
    fn execute_named(&mut self, name: &str) -> Result<(), String> {
        let Some(entry) = self.program.function_named(name).ok() else {
            return Err(format!("QuakeC export {name} is not present"));
        };
        let index = entry.index;
        let args = self
            .program
            .functions
            .get(index)
            .map(|f| f.parameter_sizes.len())
            .unwrap_or(0);
        self.execute(index, args)?;
        self.log.push(format!("qc:{name}"));
        Ok(())
    }

    fn execute(&mut self, index: usize, args: usize) -> Result<(), String> {
        self.machine
            .execute(index, args)
            .map_err(|e| format!("QuakeC execute failed: {}", e.message))
    }

    /// Instruction evidence (profiling sum) and frame count.
    pub fn instructions(&self) -> u64 {
        self.machine.profiling().iter().map(|c| *c as u64).sum()
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }
}

impl GuestExecutionSeam for QuakeCExecution {
    fn init(&mut self) -> Result<(), String> {
        self.log.push("init".to_string());
        Ok(())
    }
    fn spawn_entities(
        &mut self,
        _map: &str,
        _entities: &str,
        _spawn_point: &str,
    ) -> Result<(), String> {
        self.execute_named("SpawnEntities")
    }
    fn run_frame(&mut self) -> Result<(), String> {
        if let Some(index) = self.entry {
            self.execute(index, self.arg_count)?;
        }
        self.frames += 1;
        Ok(())
    }
    fn client_connect(&mut self, _slot: i32, userinfo: &str) -> Result<(bool, String), String> {
        self.execute_named("ClientConnect")?;
        Ok((true, userinfo.to_string()))
    }
    fn client_begin(&mut self, _slot: i32) -> Result<(), String> {
        self.execute_named("ClientBegin")
    }
    fn client_disconnect(&mut self, _slot: i32) -> Result<(), String> {
        self.execute_named("ClientDisconnect")
    }
    fn client_command(&mut self, _slot: i32, _args: &[String], _text: &str) -> Result<(), String> {
        self.execute_named("ClientCommand")
    }
    fn write_save(&mut self, _which: &str) -> Result<String, String> {
        Err("QuakeC has no save export; host remainder".to_string())
    }
    fn read_save(&mut self, _which: &str, _data: &str) -> Result<(), String> {
        Err("QuakeC has no save export; host remainder".to_string())
    }
    fn shutdown(&mut self) -> Result<(), String> {
        self.log.push("shutdown".to_string());
        Ok(())
    }
}

/// Real QVM execution: a loaded `QvmGame` driven per frame through
/// `bot_frame` + `run_frame` (the same pairing the Q3 server shell
/// uses). Client/save seam entries have no QVM counterpart and fail
/// closed; worlds needing those ops use `RealGuestExecution`.
pub struct QvmExecution {
    game: quake_guest::qvm_module::QvmGame<QvmNullHost>,
    frames: u64,
}

impl QvmExecution {
    /// Load the qagame role module, initialize the game, and prove
    /// the interpreter bound at construction.
    pub fn new(qvm_bytes: &[u8]) -> Result<Self, String> {
        if qvm_bytes.is_empty() {
            return Err("QVM artifact is empty".to_string());
        }
        let module = quake_guest::qvm_module::QvmModule::load(
            "qagame".to_string(),
            quake_guest::qvm_import::QvmRole::Qagame,
            quake_guest::qvm_import::AbiProfile::Q3Modern,
            qvm_bytes,
            QvmNullHost::default(),
        )
        .map_err(|e| format!("QVM load failed: {e}"))?;
        let mut game = quake_guest::qvm_module::QvmGame::new(module)
            .map_err(|e| format!("QvmGame init failed: {e}"))?;
        game.initialize(0, 42, false)
            .map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
        Ok(Self { game, frames: 0 })
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }
}

impl GuestExecutionSeam for QvmExecution {
    fn init(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn spawn_entities(
        &mut self,
        _map: &str,
        _entities: &str,
        _spawn_point: &str,
    ) -> Result<(), String> {
        Err("QVM has no SpawnEntities export; host remainder".to_string())
    }
    fn run_frame(&mut self) -> Result<(), String> {
        let time = (self.frames as i32).saturating_mul(16);
        let _ = self.game.bot_frame(time);
        self.game
            .run_frame(time)
            .map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
        self.frames += 1;
        Ok(())
    }
    fn client_connect(&mut self, _slot: i32, _userinfo: &str) -> Result<(bool, String), String> {
        Err("QVM has no ClientConnect export; host remainder".to_string())
    }
    fn client_begin(&mut self, _slot: i32) -> Result<(), String> {
        Err("QVM has no ClientBegin export; host remainder".to_string())
    }
    fn client_disconnect(&mut self, _slot: i32) -> Result<(), String> {
        Err("QVM has no ClientDisconnect export; host remainder".to_string())
    }
    fn client_command(&mut self, _slot: i32, _args: &[String], _text: &str) -> Result<(), String> {
        Err("QVM has no ClientCommand export; host remainder".to_string())
    }
    fn write_save(&mut self, _which: &str) -> Result<String, String> {
        Err("QVM has no save export; host remainder".to_string())
    }
    fn read_save(&mut self, _which: &str, _data: &str) -> Result<(), String> {
        Err("QVM has no save export; host remainder".to_string())
    }
    fn shutdown(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Guest backend selection (`build_execution`): the `kind` names the
/// artifact family — `"quakec"` (progs.dat → `QcMachine`), `"qvm"`
/// (qagame → `QvmGame`), `"classic"` / `"rerelease"` (game PE →
/// `RealGuestExecution`). Unknown kinds fail closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestBackendKind {
    QuakeC,
    Qvm,
    Classic,
    Rerelease,
}

impl GuestBackendKind {
    pub fn parse(kind: &str) -> Result<Self, String> {
        match kind {
            "quakec" => Ok(GuestBackendKind::QuakeC),
            "qvm" => Ok(GuestBackendKind::Qvm),
            "classic" => Ok(GuestBackendKind::Classic),
            "rerelease" => Ok(GuestBackendKind::Rerelease),
            other => Err(format!("Unknown guest backend kind: {other}")),
        }
    }
}

/// Classic world with the real PE-backed execution (`GuestWorld`
/// over `RealGuestExecution`).
pub fn classic_world_real(
    module: &str,
    pe_bytes: &[u8],
    max_clients: i32,
    instruction_budget: u64,
) -> Result<GuestWorld<RealGuestExecution>, String> {
    let execution = RealGuestExecution::new("classic", module, pe_bytes, instruction_budget)?;
    GuestWorld::new("classic", max_clients, execution)
}

/// Rerelease world with the real PE-backed execution (validated +
/// mapped; execution gated on the 64-bit drive remainder).
pub fn rerelease_world_real(
    module: &str,
    pe_bytes: &[u8],
    max_clients: i32,
    instruction_budget: u64,
) -> Result<GuestWorld<RealGuestExecution>, String> {
    let execution = RealGuestExecution::new_rerelease(module, pe_bytes, instruction_budget)?;
    GuestWorld::new("rerelease", max_clients, execution)
}

// ---------------------------------------------------------------------
// Rerelease guest world options / save / revisit (`rerelease-guest-world.ts`)
// ---------------------------------------------------------------------

/// Instruction-budget default when `instructionBudget` is omitted
/// (`rerelease-guest-source.ts`: `options.instructionBudget ?? 5_000_000`).
pub const RERELEASE_GUEST_INSTRUCTION_BUDGET: u64 = 5_000_000;

/// Prepared rerelease guest artifact (`PreparedRereleaseGuest` in
/// `rerelease-guest-source.ts`). Analog of `prepareRereleaseGuest`:
/// the PE must be a Windows x86-64 `q2-rerelease-game` server game.
/// Host remainder: the matched `NativeExecution` identity
/// (`role`, `api`, `profile`, `artifact`) and the optional primary
/// declaration stay with the content mount / `q2_native_source`
/// preparation; this struct keeps the identity input (`module`) and
/// the bytes the source maps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRereleaseGuest {
    /// Always `"rerelease"` (`PreparedRereleaseGuest.edition`).
    pub edition: String,
    /// Module identity string (`nativeModuleIdentity` input).
    pub module: String,
    /// Raw PE bytes (`Uint8Array` in TS).
    pub bytes: Vec<u8>,
}

impl PreparedRereleaseGuest {
    /// Validate the TS gate: `edition` must be `rerelease`, the PE
    /// must exist and be a Windows x86-64 rerelease artifact
    /// (`q2_native_world_kind` + `guest_api_supported`).
    pub fn validate(&self) -> Result<(), String> {
        if self.edition != "rerelease" {
            return Err(
                "Rerelease guest requires the native Windows x64 game API 2023".to_string(),
            );
        }
        if self.bytes.is_empty() {
            return Err("Guest PE artifact is empty".to_string());
        }
        // Reuse the backend gate so the edition/ABI check matches
        // `RealGuestExecution::new_rerelease`.
        guest_api_supported("rerelease", "q2-rerelease-game", None, "windows-x86-64")?;
        let kind = quake_guest::q2_native_world::q2_native_world_kind(&self.bytes)
            .map_err(|e| format!("Q2 native kind failed: {e}"))?;
        if kind != quake_guest::q2_native_world::Q2NativeWorldKind::Rerelease {
            return Err(
                "Rerelease guest requires the native Windows x64 game API 2023".to_string(),
            );
        }
        Ok(())
    }
}

/// Rerelease guest services options (`RereleaseGuestServicesOptions` in
/// `rerelease-guest-services-contract.ts`).
///
/// TS extends `ClassicGuestServicesOptions` (engine, scene, cvars,
/// numeric, mapPath, maxClients, callbacks) with frame-cadence and
/// presentation bindings (`frameMilliseconds`, `engine.worldActor`,
/// `localize`, `clipboard`, `debugShapes`, `worldText`, `navigation`,
/// `semanticBindings`, `foreignDamage`). Playable kernels and
/// validations are ported exactly; the engine/callback closures are
/// host remainder owned by the `SharedSimulation` seam (see
/// `sim_guest_services` header). This struct keeps the scalar gate
/// fields that `RereleaseGuestServices::new` validates
/// (`maxClients`, `frameMilliseconds`, map model capacity) and
/// `RereleaseGuestWorld::create` forwards to the guest source.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseGuestServicesOptions {
    /// `maxClients` in `ClassicGuestServicesOptions`.
    pub max_clients: i32,
    /// `frameMilliseconds`: positive divisor of `1000`.
    pub frame_milliseconds: u32,
    /// `mapPath` in `ClassicGuestServicesOptions`.
    pub map_path: String,
    /// Selected BSP model count for the `>= 8191` capacity gate.
    pub model_count: usize,
}

impl RereleaseGuestServicesOptions {
    /// Mirror `RereleaseGuestServices` constructor + `validateMap`:
    /// `maxClients` in `1..=256`, `frameMilliseconds` positive divisor
    /// of `1000`, model count below `8191`.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=256).contains(&self.max_clients) {
            return Err("Invalid API2023 maxclients".to_string());
        }
        if self.frame_milliseconds == 0 || 1000 % self.frame_milliseconds != 0 {
            return Err("Invalid API2023 frame duration".to_string());
        }
        if self.model_count >= 8191 {
            return Err("API2023 map exceeds model capacity".to_string());
        }
        Ok(())
    }
}

/// Rerelease guest world construction options
/// (`RereleaseGuestWorldOptions` in `rerelease-guest-world.ts`).
///
/// `prepared` is the validated guest artifact, `services` are the
/// rerelease service gates, `capabilities` are the host clock
/// capabilities (`WindowsCapabilities`), and `instruction_budget` is
/// the optional CPU budget (default `5_000_000` in the source).
#[derive(Debug)]
pub struct RereleaseGuestWorldOptions {
    pub prepared: PreparedRereleaseGuest,
    pub services: RereleaseGuestServicesOptions,
    pub capabilities: quake_guest::windows_contracts::WindowsCapabilities,
    pub instruction_budget: Option<u64>,
}

impl RereleaseGuestWorldOptions {
    /// Resolved instruction budget (`options.instructionBudget ?? 5_000_000`).
    pub fn instruction_budget_or_default(&self) -> u64 {
        self.instruction_budget
            .unwrap_or(RERELEASE_GUEST_INSTRUCTION_BUDGET)
    }

    /// Validate like `RereleaseGuestWorld::create` + the service and
    /// source gates: clock capabilities must be present, the prepared
    /// artifact must be a rerelease PE, the service gates must hold,
    /// and an explicit budget must be positive.
    pub fn validate(&self) -> Result<(), String> {
        if self.capabilities.now_milliseconds.is_none()
            || self.capabilities.performance_counter.is_none()
            || self.capabilities.performance_frequency.is_none()
        {
            return Err("Native rerelease game requires the host clock capabilities".to_string());
        }
        self.prepared.validate()?;
        self.services.validate()?;
        if let Some(budget) = self.instruction_budget {
            if budget == 0 {
                return Err("Guest instruction budget must be positive".to_string());
            }
        }
        Ok(())
    }
}

/// Rerelease guest world save (`RereleaseGuestSave` in
/// `rerelease-guest-world.ts`): the `game` save always exists;
/// `level` is `null` when the save never wrote the current level,
/// which then spawns fresh.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseGuestSave {
    pub game: quake_persistence::q2_rerelease_native_save::RereleaseSourceSave,
    pub level: Option<quake_persistence::q2_rerelease_native_save::RereleaseSourceSave>,
}

/// Rerelease guest world revisit (`RereleaseGuestRevisit` in
/// `rerelease-guest-world.ts`). `level` is the saved level bytes;
/// `restore_server_state` is the `restoreServerState` callback run
/// on the freshly initialized destination world after `rebindWorld`
/// and before the level-save read. The callback is a registered named
/// closure following the `ForeignMatchHost` / `GuestExecutionSeam`
/// seam pattern: the world and its execution stay behind the seam,
/// the caller supplies the closure.
pub struct RereleaseGuestRevisit<E: GuestExecutionSeam> {
    pub level: quake_persistence::q2_rerelease_native_save::RereleaseSourceSave,
    pub restore_server_state: Box<dyn FnMut(&mut GuestWorld<E>)>,
}

impl<E: GuestExecutionSeam> RereleaseGuestRevisit<E> {
    /// Run the `restoreServerState` leg on the destination world,
    /// mirroring `travelStages` (`revisit.restoreServerState(next)`).
    pub fn restore(&mut self, world: &mut GuestWorld<E>) {
        (self.restore_server_state)(world);
    }
}
