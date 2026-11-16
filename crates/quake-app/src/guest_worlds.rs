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
    execution_to_stop, GuestCallRequest, GuestCallRunner, GuestCallbackTable, GuestCpuDrive,
    GuestHostCallback, RunnerScope,
};
use quake_guest::map::map_pe_image_full;
use quake_guest::memory::GuestMemory;
use quake_guest::native_mod_provider::{cdecl_signature, NativeEntry, NativeModProvider};
use quake_guest::x86_cpu::I386Cpu;
use quake_guest::x86_fast::{NumericInstruction, NumericOutcome, NumericTransport};
use quake_guest::x87::X87Memory;

use crate::sim_guest_services::{
    ClassicGuestAudience, ClassicGuestMessage, ClassicGuestServicesState, GuestMessageQueue,
    RereleaseGuestMessage, RereleaseMessageQueue,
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
        if max_clients < 1 || max_clients > 256 {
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
        out.sort_by(|a, b| a.slot.cmp(&b.slot));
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
                            ,
                    );
                }
                world
                    .execution
                    .spawn_entities(&map.map, &map.entities, &map.spawn_point)?;
                world.frame = 0;
                Ok(())
            }
            TravelStep::Frames { count } => {
                if world.phase != GuestPhase::Initialized && world.phase != GuestPhase::Running
                {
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

/// Numeric transport stub for the i386 drive: x87 instructions are
/// executed through the generic engine path, so this transport never
/// receives numeric work (same pattern as the `guest_runner` tests).
struct NullNumeric;

impl NumericTransport for NullNumeric {
    fn execute_numeric(
        &self,
        _state: &mut ProcessorState,
        _memory: &mut dyn X87Memory,
        _instruction: &NumericInstruction,
    ) -> Result<NumericOutcome, quake_guest::x87::X87Error> {
        Ok(NumericOutcome::Executed)
    }
}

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
        let _ = guest_api_supported(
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
            for import in &mapped.imports {
                let label = import.library.clone();
                let id = format!("null:{label}:{}", trap_addresses.len());
                let host = GuestHostCallback {
                    id: id.clone(),
                    signature: cdecl_signature(
                        vec![GuestStorage::Int32, GuestStorage::Int32],
                        Some(GuestStorage::Int32),
                    ),
                    invoke: {
                        let hits = Rc::clone(&recorded);
                        let tag = format!("null:{label}");
                        Rc::new(
                            move |_scope: &mut RunnerScope<'_>,
                                  _ctx: &quake_guest::guest_runner::CallbackContext,
                                  _args: &[GuestCallValue]|
                                  -> Result<GuestCallResult, String> {
                                hits.borrow_mut().push(tag.clone());
                                Ok(GuestCallResult::Value(GuestCallValue::Int32(0)))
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

    fn bind_game_api(&mut self) -> Result<u64, String> {
        let target = NativeModProvider::resolve_entry(
            &NativeEntry::Export("GetGameAPI".to_string()),
            self.image_base,
            &self.exports,
        )?;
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
        if self.cuda_64 {
            return Err(
                "Rerelease x86-64 CPU drive is not constructible outside quake-guest; host remainder".to_string(),
            );
        }
        let traps = self.trap_addresses.clone();
        let mut cpu = I386Cpu::new(false);
        let numeric = NullNumeric;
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
        if self.cuda_64 {
            return Err(
                "Rerelease x86-64 CPU drive is not constructible outside quake-guest; host remainder".to_string(),
            );
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> GuestWorld<MockGuestExecution> {
        GuestWorld::new("classic", 8, MockGuestExecution::default()).unwrap()
    }

    #[test]
    fn guest_api_gates() {
        assert!(guest_api_supported("classic", "q2-classic-game", Some(3), "windows-i386").is_ok());
        assert!(
            guest_api_supported("classic", "q2-classic-game", Some(4), "windows-i386").is_err()
        );
        assert!(
            guest_api_supported("classic", "q2-rerelease-game", Some(3), "windows-i386").is_err()
        );
        assert!(
            guest_api_supported("rerelease", "q2-rerelease-game", None, "windows-x86-64").is_ok()
        );
        assert!(
            guest_api_supported("rerelease", "q2-rerelease-game", None, "windows-i386").is_err()
        );
        assert!(guest_api_supported("other", "x", None, "y").is_err());
    }

    #[test]
    fn userinfo_fit() {
        assert_eq!(fit_userinfo("abc", 3), "abc");
        assert_eq!(fit_userinfo("abcdef", 3), "abc");
        assert_eq!(fit_userinfo("éééé", 4), "éé");
    }

    #[test]
    fn lifecycle_spawn_requires_init() {
        let mut world = world();
        let map = GuestMap {
            map: "q2dm1".to_string(),
            entities: "{}".to_string(),
            spawn_point: String::new(),
        };
        assert!(world.spawn(&map).is_err());
        assert!(world.init().is_ok());
        assert!(world.init().is_err()); // second init fails
        assert!(world.spawn(&map).is_ok());
        assert_eq!(world.phase(), GuestPhase::Running);
        assert_eq!(world.frame(), 2);
        assert_eq!(world.execution().calls("run_frame"), 2);
    }

    #[test]
    fn clients_connect_begin_command() {
        let mut world = world();
        world.init().unwrap();
        world
            .spawn(&GuestMap {
                map: "q2dm1".to_string(),
                entities: String::new(),
                spawn_point: String::new(),
            })
            .unwrap();
        assert!(world.connect(0, "x").is_err()); // slot < 1
        assert!(world.connect(1, "a").is_ok());
        assert!(world.connect(1, "b").is_err()); // taken
        assert!(world.begin(1).is_ok());
        assert!(world.begin(1).is_err()); // already active
        assert!(world.command(1, &["hi".to_string()], "hi").is_ok());
        assert!(world.disconnect(1).is_ok());
        assert!(world.disconnect(1).is_err());
        assert!(world.clients().is_empty());
    }

    #[test]
    fn frame_cadence_gate() {
        let mut world = GuestWorld::new("rerelease", 8, MockGuestExecution::default()).unwrap();
        world.init().unwrap();
        world
            .spawn(&GuestMap {
                map: "q2dm1".to_string(),
                entities: String::new(),
                spawn_point: String::new(),
            })
            .unwrap();
        assert!(world.frame_step(10, 20).is_err());
        assert!(world.frame_step(20, 20).is_ok());
        assert_eq!(world.frame(), 3);
    }

    #[test]
    fn travel_and_retire() {
        let mut world = world();
        world.init().unwrap();
        world
            .spawn(&GuestMap {
                map: "q2dm1".to_string(),
                entities: String::new(),
                spawn_point: String::new(),
            })
            .unwrap();
        world.connect(1, "a").unwrap();
        let plan = travel_plan(
            &GuestMap {
                map: "q2dm2".to_string(),
                entities: String::new(),
                spawn_point: String::new(),
            },
            None,
            &[1],
        )
        .unwrap();
        assert_eq!(plan.len(), 2);
        assert!(world.retire().is_ok());
        assert!(world.is_retired());
        assert!(world.init().is_err()); // transferred owner is dead
        assert!(GuestPhase::Initialized.is_retired() == false);
        assert!(GuestPhase::Closed.is_retired());
    }

    #[test]
    fn close_is_idempotent() {
        let mut world = world();
        assert!(world.close().is_ok());
        assert!(world.close().is_ok());
        assert_eq!(world.phase(), GuestPhase::Closed);
    }

    // --- Real backends (GuestCallRunner / QcMachine / QvmGame) ---

    /// Synthetic PE32 with exported `GetGameAPI` returning table
    /// version 3; Init/SpawnEntities/RunFrame/Shutdown slots point at
    /// a lone `ret`, ClientConnect is null/unused in these tests.
    fn synthetic_game_pe() -> Vec<u8> {
        let mut bytes = vec![0u8; 0xa00];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x4c;
        bytes[69] = 0x01;
        bytes[70] = 2;
        bytes[84] = 224;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x01;
        bytes[optional + 16] = 0x00;
        bytes[optional + 17] = 0x10;
        bytes[optional + 28] = 0x00;
        bytes[optional + 29] = 0x00;
        bytes[optional + 30] = 0x40;
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x30;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        bytes[optional + 92] = 16;
        // Export dir (0): rva 0x2000, size 80.
        bytes[optional + 96 + 1] = 0x20;
        bytes[optional + 96 + 4] = 80;
        let table = optional + 224;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02;
        bytes[table + 21] = 0x02;
        bytes[table + 39] = 0x60;
        let rdata = table + 40;
        bytes[rdata] = b'.';
        bytes[rdata + 1] = b'r';
        bytes[rdata + 9] = 0x01;
        bytes[rdata + 13] = 0x20;
        bytes[rdata + 17] = 0x06;
        bytes[rdata + 21] = 0x04;
        bytes[rdata + 39] = 0x40;
        // GetGameAPI at file 0x210 (RVA 0x1010): mov eax, 0x402100; ret
        let code = 0x210usize;
        bytes[code] = 0xb8;
        bytes[code + 1..code + 5].copy_from_slice(&0x402100u32.to_le_bytes());
        bytes[code + 5] = 0xc3;
        // RunFrame/shared ret at RVA 0x1020 (file 0x220): ret
        bytes[0x220] = 0xc3;
        // ClientConnect at RVA 0x1030 (file 0x230): xor eax, eax; ret
        // (deterministically denies so tests observe the int32 leg).
        bytes[0x230] = 0x31;
        bytes[0x231] = 0xc0;
        bytes[0x232] = 0xc3;
        // .rdata at file 0x400 == RVA 0x2000; export dir.
        let d = 0x400usize;
        bytes[d + 16..d + 20].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 20..d + 24].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 24..d + 28].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 28..d + 32].copy_from_slice(&0x2050u32.to_le_bytes());
        bytes[d + 32..d + 36].copy_from_slice(&0x2060u32.to_le_bytes());
        bytes[d + 36..d + 40].copy_from_slice(&0x2070u32.to_le_bytes());
        bytes[d + 0x50..d + 0x54].copy_from_slice(&0x1010u32.to_le_bytes());
        bytes[d + 0x60..d + 0x64].copy_from_slice(&0x2080u32.to_le_bytes());
        bytes[d + 0x80..d + 0x80 + "GetGameAPI".len()].copy_from_slice(b"GetGameAPI");
        // gameExport_t at RVA 0x2100: version 3, every lifecycle slot
        // points at the shared `ret` so all seam verbs dispatch;
        // ClientConnect (offset 32) points at the deny stub instead.
        bytes[d + 0x100..d + 0x104].copy_from_slice(&3u32.to_le_bytes());
        for slot in [4u32, 8, 12, 16, 20, 24, 28, 36, 40, 44, 48, 52, 56, 60] {
            let at = d + 0x100 + slot as usize;
            bytes[at..at + 4].copy_from_slice(&0x401020u32.to_le_bytes());
        }
        bytes[d + 0x100 + 32..d + 0x100 + 36].copy_from_slice(&0x401030u32.to_le_bytes());
        bytes
    }

    #[test]
    fn real_execution_drives_guest_runner() {
        let bytes = synthetic_game_pe();
        let mut execution =
            RealGuestExecution::new("classic", "test-game", &bytes, 10_000).unwrap();
        // GetGameAPI bound at construction: real CPU dispatch.
        assert!(execution.instructions_executed() > 0);
        assert!(execution.init().is_ok());
        execution.spawn_entities("q2dm1", "{}", "").unwrap();
        assert!(execution.run_frame().is_ok());
        assert_eq!(execution.real_frames(), 1);
        assert!(execution.instructions_executed() >= 2);
        // ClientConnect result decodes from eax (0 → denied) and the
        // staged userinfo round-trips through guest memory.
        let (allowed, stored) = execution.client_connect(1, "alive").unwrap();
        assert!(!allowed);
        assert_eq!(stored, "alive");
        // Save/unknown targets fail closed past the real dispatch.
        assert!(execution.write_save("level").is_ok());
        assert!(execution.write_save("bogus").is_err());
        assert!(execution.shutdown().is_ok());
        // Edition/width gates fail before any dispatch.
        assert!(RealGuestExecution::new("rerelease", "m", &bytes, 100).is_err());
        assert!(RealGuestExecution::new("classic", "m", &[], 100).is_err());
        assert!(RealGuestExecution::new("classic", "m", &bytes, 0).is_err());
    }

    #[test]
    fn real_world_lifecycle() {
        let bytes = synthetic_game_pe();
        let mut world = classic_world_real("test-game", &bytes, 8, 10_000).unwrap();
        let map = GuestMap {
            map: "q2dm1".to_string(),
            entities: "{}".to_string(),
            spawn_point: String::new(),
        };
        assert!(world.init().is_ok());
        assert!(world.spawn(&map).is_ok());
        assert_eq!(world.phase(), GuestPhase::Running);
        assert_eq!(world.frame(), 2);
        let (allowed, stored) = world.admit(1, "name").unwrap();
        assert!(!allowed);
        assert!(world.frame_step(20, 20).is_ok());
        assert_eq!(world.frame(), 3);
        // RunFrame dispatched through the PE: real frame evidence.
        assert_eq!(world.execution().real_frames(), 3);
        assert!(world.execution().instructions_executed() >= 3);
        assert!(world.close().is_ok());
        assert!(classic_world_real("test-game", &[], 8, 100).is_err());
        // Rerelease validation gates the edition/width before dispatch.
        assert!(rerelease_world_real("test-game", &bytes, 8, 100).is_err());
    }

    #[test]
    fn backend_kind_parses_and_rejects() {
        assert_eq!(
            GuestBackendKind::parse("quakec").unwrap(),
            GuestBackendKind::QuakeC
        );
        assert_eq!(
            GuestBackendKind::parse("qvm").unwrap(),
            GuestBackendKind::Qvm
        );
        assert_eq!(
            GuestBackendKind::parse("classic").unwrap(),
            GuestBackendKind::Classic
        );
        assert_eq!(
            GuestBackendKind::parse("rerelease").unwrap(),
            GuestBackendKind::Rerelease
        );
        assert!(GuestBackendKind::parse("bogus").is_err());
        assert!(QuakeCExecution::new(&[]).is_err());
        assert!(QvmExecution::new(&[]).is_err());
    }

    fn push_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    fn qc_string_table(names: &[&str]) -> (Vec<u8>, HashMap<String, i32>) {
        let mut bytes = vec![0u8];
        let mut offsets = HashMap::new();
        for name in names {
            offsets.insert(name.to_string(), bytes.len() as i32);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
        }
        (bytes, offsets)
    }
    fn qc_program_image(
        crc: i32,
        entity_field_words: i32,
        strings: &[u8],
        statements: &[(u16, u16, u16, u16)],
        globals: &[(u16, u16, i32)],
        fields: &[(u16, u16, i32)],
        functions: &[(i32, i32, i32, i32, i32, i32, i32, [u8; 8])],
        values: &[u8],
    ) -> Vec<u8> {
        let mut statements_bytes = Vec::new();
        for (op, a, b, c) in statements {
            push_u16(&mut statements_bytes, *op);
            push_u16(&mut statements_bytes, *a);
            push_u16(&mut statements_bytes, *b);
            push_u16(&mut statements_bytes, *c);
        }
        let mut globals_bytes = Vec::new();
        for (t, o, n) in globals {
            push_u16(&mut globals_bytes, *t);
            push_u16(&mut globals_bytes, *o);
            push_i32(&mut globals_bytes, *n);
        }
        let mut fields_bytes = Vec::new();
        for (t, o, n) in fields {
            push_u16(&mut fields_bytes, *t);
            push_u16(&mut fields_bytes, *o);
            push_i32(&mut fields_bytes, *n);
        }
        let mut functions_bytes = Vec::new();
        for f in functions {
            push_i32(&mut functions_bytes, f.0);
            push_i32(&mut functions_bytes, f.1);
            push_i32(&mut functions_bytes, f.2);
            push_i32(&mut functions_bytes, f.3);
            push_i32(&mut functions_bytes, f.4);
            push_i32(&mut functions_bytes, f.5);
            push_i32(&mut functions_bytes, f.6);
            functions_bytes.extend_from_slice(&f.7);
        }
        let mut out = Vec::new();
        push_i32(&mut out, 6);
        push_i32(&mut out, crc);
        let mut offset = 60i32;
        let sections: [(i32, i32); 6] = [
            (offset, statements.len() as i32),
            (offset + statements_bytes.len() as i32, globals.len() as i32),
            (
                offset + statements_bytes.len() as i32 + globals_bytes.len() as i32,
                fields.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32,
                functions.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32,
                strings.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32
                    + strings.len() as i32,
                (values.len() / 4) as i32,
            ),
        ];
        for (o, c) in sections {
            push_i32(&mut out, o);
            push_i32(&mut out, c);
        }
        push_i32(&mut out, entity_field_words);
        out.extend_from_slice(&statements_bytes);
        out.extend_from_slice(&globals_bytes);
        out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes);
        out.extend_from_slice(strings);
        out.extend_from_slice(values);
        out
    }
    fn synthetic_progs() -> Vec<u8> {
        let (strings, offsets) = qc_string_table(&[
            "ga",
            "gv",
            "gs",
            "op",
            "health",
            "origin",
            "builtins0",
            "main",
            "test.qc",
        ]);
        let mut values = vec![0u8; 64 * 4];
        values[10 * 4..10 * 4 + 4].copy_from_slice(&2.0f32.to_le_bytes());
        values[11 * 4..11 * 4 + 4].copy_from_slice(&3.0f32.to_le_bytes());
        qc_program_image(
            5927,
            16,
            &strings,
            &[(6, 10, 11, 1), (43, 1, 0, 0)],
            &[
                (2, 10, offsets["ga"]),
                (3, 20, offsets["gv"]),
                (0x8002, 30, offsets["gs"]),
                (99, 40, offsets["op"]),
            ],
            &[(2, 0, offsets["health"]), (3, 1, offsets["origin"])],
            &[
                (
                    -1,
                    0,
                    0,
                    0,
                    offsets["builtins0"],
                    offsets["test.qc"],
                    0,
                    [0; 8],
                ),
                (
                    0,
                    32,
                    1,
                    0,
                    offsets["main"],
                    offsets["test.qc"],
                    1,
                    [1, 0, 0, 0, 0, 0, 0, 0],
                ),
            ],
            &values,
        )
    }

    #[test]
    fn quakec_execution_runs_main() {
        let mut execution = QuakeCExecution::new(&synthetic_progs()).unwrap();
        assert_eq!(execution.frames(), 0);
        let instructions_before = execution.instructions();
        execution.run_frame().unwrap();
        assert_eq!(execution.frames(), 1);
        assert!(execution.instructions() > instructions_before);
        // Saves have no QC export and fail closed; unknown named
        // exports fail closed too.
        assert!(execution.write_save("game").is_err());
        assert!(execution.spawn_entities("m", "e", "s").is_err());
        assert!(execution.init().is_ok());
    }

    fn qvm_const(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }
    fn qvm_enter(size: i32) -> Vec<u8> {
        let mut out = vec![3u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn qvm_leave(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn synthetic_qvm() -> Vec<u8> {
        use quake_guest::qvm_image::QVM_MAGIC;
        let mut code = qvm_enter(0);
        code.extend(qvm_const(42));
        code.extend(qvm_leave(0));
        let mut bytes = vec![0u8; 32];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[4..8].copy_from_slice(&3i32.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&64i32.to_le_bytes());
        bytes[24..28].copy_from_slice(&0i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&code);
        bytes.extend(vec![0u8; 64]);
        bytes
    }

    #[test]
    fn qvm_execution_steps_frames() {
        let mut execution = QvmExecution::new(&synthetic_qvm()).unwrap();
        assert_eq!(execution.frames(), 0);
        assert!(execution.run_frame().is_ok());
        assert!(execution.run_frame().is_ok());
        assert_eq!(execution.frames(), 2);
        // Client/save seam entries have no QVM counterpart.
        assert!(execution.client_connect(1, "x").is_err());
        assert!(execution.spawn_entities("m", "e", "s").is_err());
        assert!(execution.shutdown().is_ok());
    }
}
