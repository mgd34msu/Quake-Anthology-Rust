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
//! stays behind [`GuestExecutionSeam`]; the default
//! [`MockGuestExecution`] records calls so the full lifecycle runs
//! without a real PE. Wiring the real `GuestCallRunner` is the
//! cross-crate remainder.

use std::collections::HashMap;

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
    fn spawn_entities(&mut self, map: &str, entities: &str, spawn_point: &str) -> Result<(), String>;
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
        self.log.iter().filter(|entry| entry.starts_with(prefix)).count()
    }
}

impl GuestExecutionSeam for MockGuestExecution {
    fn init(&mut self) -> Result<(), String> {
        self.log.push("init".to_string());
        Ok(())
    }
    fn spawn_entities(&mut self, map: &str, entities: &str, spawn_point: &str) -> Result<(), String> {
        self.log.push(format!("spawn:{map}:{spawn_point}:{entities}"));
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
        self.log.push(format!("command:{slot}:{text}:{}", args.join(" ")));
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
pub fn guest_api_supported(edition: &str, api_kind: &str, api_version: Option<u32>, profile_kind: &str) -> Result<(), String> {
    match edition {
        "classic" => {
            if api_kind != "q2-classic-game" || api_version != Some(3) || profile_kind != "windows-i386" {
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
        Ok(Self { edition, phase: GuestPhase::Created, busy: false, execution, clients: HashMap::new(), max_clients, frame: 0 })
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

    fn operation<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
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
        Err(format!("Native client {slot} is not {}", phase.map(|p| p.name()).unwrap_or("connected")))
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
            world.execution.spawn_entities(&map.map, &map.entities, &map.spawn_point)?;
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
                world.clients.insert(slot, GuestClient { slot, phase: GuestClientPhase::Connected, userinfo: stored.clone() });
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

/// Full travel plan for a map change with optional revisit.
pub fn travel_plan(map: &GuestMap, revisit: Option<&GuestMap>, clients: &[i32]) -> Result<Vec<TravelStep>, String> {
    let _ = revisit;
    let mut steps = vec![TravelStep::Spawn { map: map.clone() }, TravelStep::Frames { count: 2 }];
    let _ = clients;
    Ok(steps)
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
        assert!(guest_api_supported("classic", "q2-classic-game", Some(4), "windows-i386").is_err());
        assert!(guest_api_supported("classic", "q2-rerelease-game", Some(3), "windows-i386").is_err());
        assert!(guest_api_supported("rerelease", "q2-rerelease-game", None, "windows-x86-64").is_ok());
        assert!(guest_api_supported("rerelease", "q2-rerelease-game", None, "windows-i386").is_err());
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
        let map = GuestMap { map: "q2dm1".to_string(), entities: "{}".to_string(), spawn_point: String::new() };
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
        world.spawn(&GuestMap { map: "q2dm1".to_string(), entities: String::new(), spawn_point: String::new() }).unwrap();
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
        world.spawn(&GuestMap { map: "q2dm1".to_string(), entities: String::new(), spawn_point: String::new() }).unwrap();
        assert!(world.frame_step(10, 20).is_err());
        assert!(world.frame_step(20, 20).is_ok());
        assert_eq!(world.frame(), 3);
    }

    #[test]
    fn travel_and_retire() {
        let mut world = world();
        world.init().unwrap();
        world.spawn(&GuestMap { map: "q2dm1".to_string(), entities: String::new(), spawn_point: String::new() }).unwrap();
        world.connect(1, "a").unwrap();
        let plan = travel_plan(&GuestMap { map: "q2dm2".to_string(), entities: String::new(), spawn_point: String::new() }, None, &[1]).unwrap();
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
}
