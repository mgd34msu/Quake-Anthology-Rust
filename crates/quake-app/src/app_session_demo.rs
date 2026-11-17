// NEEDS-LIB-REGISTRATION: pub mod app_session_demo; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Session demo playback and recording hosts.
//!
//! Live ports of `src/app/bootstrap/demo-commands.ts` (`ClientDemoCommands`,
//! `localWorldDemoCommands`), `src/app/bootstrap/demo-recording-commands.ts`
//! (`ClientDemoRecording`) and `src/app/bootstrap/demo-local-recording.ts`
//! (`LocalDemoRecording`) over the existing `demo_playback`,
//! `demo_recording`, `demo_library` and `app_hosts_a::DemoRecordingWriter`
//! kernels.
//!
//! Host remainders are trait seams with fail-closed errors: window/world
//! transitions, mounted-file lookup, simulation hosts and the Q1/QW/Q2/Q3
//! wire encoders stay with their owners; this module owns the live state
//! (attract list, completion, busy guard, seed caching, attach/detach)
//! and dispatch. Recording command handlers only stage a
//! `DemoRecordingIntent` on the host (`RecordingHost::stage`, as in TS);
//! `ClientDemoRecording::run_intent` executes a staged intent, mirroring
//! the startup publish step.

use std::collections::HashSet;
use std::path::PathBuf;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_core::command_text::ascii_fold;

use crate::app_hosts_a::{DemoRecordingWriter, RecordingPacket};
use crate::demo_library::{demo_completion_cvar, demo_family_for_dialect};
use crate::demo_playback::{demo_family, DemoFamily};
use crate::demo_recording::{recording_path, DemoRecordingIdentity};

// ---------------------------------------------------------------------------
// demo-commands.ts: DemoRequest / ClientDemoCommands
// ---------------------------------------------------------------------------

/// A demo playback request (`DemoRequest` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoRequest {
    pub family: DemoFamily,
    pub name: String,
    pub timedemo: bool,
}

/// Published client state (`DemoClientState` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoClientState {
    Idle {
        family: DemoFamily,
        explicit_startup: bool,
    },
    Local {
        family: DemoFamily,
    },
    Network {
        family: DemoFamily,
    },
    Demo {
        family: DemoFamily,
        request: DemoRequest,
    },
}

impl DemoClientState {
    pub fn family(&self) -> DemoFamily {
        match self {
            DemoClientState::Idle { family, .. } => *family,
            DemoClientState::Local { family } => *family,
            DemoClientState::Network { family } => *family,
            DemoClientState::Demo { family, .. } => *family,
        }
    }
}

/// Staged intent (`ClientDemoIntent` in TS).
#[derive(Clone, Debug)]
pub enum ClientDemoIntent {
    Start {
        request: DemoRequest,
        source: CommandContext,
    },
    Stop {
        source: CommandContext,
    },
}

/// How a demo finished (`DemoCompletion` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoCompletion {
    Eof,
    Terminator,
    Disconnected,
    Truncated,
    Closed,
}

/// Frontend/client owner seam (`ClientDemoCommandHost` in TS).
pub trait DemoCommandHost {
    fn dedicated(&self) -> bool;
    fn current(&self, source: Option<&CommandContext>) -> DemoClientState;
    /// Stage a start/stop. `Err` mirrors a TS throw (for example the
    /// local-world host, which owns a game and cannot play a demo).
    fn stage(&mut self, intent: ClientDemoIntent) -> Result<(), String>;
    fn print(&mut self, text: &str);
    fn append(&mut self, text: &str, source: CommandContext);
    /// Read and clear nextdemo/nextserver, returning its text.
    fn take_completion_command(&mut self, family: DemoFamily) -> String;
}

/// Family spellings for `takeCompletionCommand` (`demo_completion_cvar`).
pub fn demo_family_name(family: DemoFamily) -> &'static str {
    match family {
        DemoFamily::Q1 => "q1",
        DemoFamily::Qw => "qw",
        DemoFamily::Q2 => "q2",
        DemoFamily::Q3 => "q3",
    }
}

fn is_local(source: &CommandContext) -> bool {
    !matches!(source.origin, CommandOrigin::RemoteClient { .. })
}

/// One command registration row for `attach` (summary/usage/examples in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoCommandRegistration {
    pub name: String,
    pub summary: String,
    pub usage: String,
    pub examples: Vec<String>,
}

/// Demo-command example derivation in TS `attach`:
/// `usage.replace("<name>", "demo1").replace("[name ...]", "demo1 demo2 demo3")`
/// (first occurrence each).
fn demo_command_example(usage: &str) -> String {
    usage
        .replacen("<name>", "demo1", 1)
        .replacen("[name ...]", "demo1 demo2 demo3", 1)
}

struct Latest {
    request: DemoRequest,
    handle: u64,
    source: CommandContext,
}

/// `ClientDemoCommands` in TS: keeps the attract list across world/source
/// replacement and applies completion exactly once per published source.
pub struct ClientDemoCommands<H: DemoCommandHost> {
    host: H,
    names: Vec<String>,
    next: i64,
    cycle_source: Option<CommandContext>,
    latest: Option<Latest>,
    completed: HashSet<u64>,
    handles: Vec<u64>,
    next_handle: u64,
    attached: bool,
}

impl<H: DemoCommandHost> ClientDemoCommands<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            names: Vec::new(),
            next: 0,
            cycle_source: None,
            latest: None,
            completed: HashSet::new(),
            handles: Vec::new(),
            next_handle: 0,
            attached: false,
        }
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// Attract-list names (clamped to 8 entries, 15 chars, like TS).
    pub fn attract_names(&self) -> &[String] {
        &self.names
    }

    /// Commands owned while attached (attaching twice replaces the set).
    pub fn attach(&mut self) -> Vec<DemoCommandRegistration> {
        self.attached = true;
        self.handles.clear();
        let row = |name: &str, summary: &str, usage: &str| DemoCommandRegistration {
            name: name.to_string(),
            summary: summary.to_string(),
            usage: usage.to_string(),
            examples: vec![demo_command_example(usage)],
        };
        let mut rows = vec![
            row(
                "playdemo",
                "Play a recording; its file extension selects the game.",
                "playdemo <name>",
            ),
            row("demo", "Play a Quake III recording.", "demo <name>"),
            row("demomap", "Play a Quake II recording.", "demomap <name>"),
            row(
                "startdemos",
                "Set the Quake attract-mode recording list.",
                "startdemos [name ...]",
            ),
            row("demos", "Resume the saved Quake attract list.", "demos"),
            row(
                "stopdemo",
                "Stop the active recording and return to the menu.",
                "stopdemo",
            ),
        ];
        if self.timedemo_available() {
            rows.push(row(
                "timedemo",
                "Benchmark a Quake recording.",
                "timedemo <name>",
            ));
        }
        self.handles = rows
            .iter()
            .map(|_| {
                self.next_handle += 1;
                self.next_handle
            })
            .collect();
        rows
    }

    /// Release the owned commands; `handle` returns `false` afterwards.
    pub fn release(&mut self) {
        self.attached = false;
        self.handles.clear();
    }

    pub fn is_attached(&self) -> bool {
        self.attached
    }

    /// Re-evaluate the family-gated `timedemo` owner at the world boundary.
    pub fn refresh(&mut self) {
        if self.attached {
            let _ = self.attach();
        }
    }

    /// Whether `timedemo` is currently owned (Q1/QW worlds only).
    pub fn timedemo_available(&self) -> bool {
        let family = self.host.current(None).family();
        family == DemoFamily::Q1 || family == DemoFamily::Qw
    }

    /// `handle` in TS: `false` for unknown names (and gated `timedemo`),
    /// `true` once a command was accepted. `Err` mirrors a TS throw from
    /// the host's `stage`.
    pub fn handle(
        &mut self,
        name_input: &str,
        args: &[String],
        source: CommandContext,
    ) -> Result<bool, String> {
        let name = ascii_fold(name_input);
        match name.as_str() {
            "playdemo" | "demo" | "demomap" | "startdemos" | "demos" | "stopdemo" => {}
            "timedemo" => {
                let family = self.host.current(None).family();
                if family != DemoFamily::Q1 && family != DemoFamily::Qw {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
        if !self.attached {
            return Ok(false);
        }
        if !is_local(&source) {
            self.host
                .print(&format!("{name} is a local client command.\n"));
            return Ok(true);
        }
        match name.as_str() {
            "playdemo" => self.play(&name, args, source, None, false)?,
            "demo" => self.play(&name, args, source, Some(DemoFamily::Q3), false)?,
            "demomap" => self.play(&name, args, source, Some(DemoFamily::Q2), false)?,
            "timedemo" => self.play(&name, args, source, None, true)?,
            "startdemos" => self.start_demos(args, &source)?,
            "demos" => {
                if !self.host.dedicated() {
                    if self.next < 0 {
                        self.next = 1;
                    }
                    self.cycle_source = Some(source);
                    self.next_demo()?;
                }
            }
            "stopdemo" => {
                if !self.host.dedicated()
                    && matches!(self.host.current(None), DemoClientState::Demo { .. })
                {
                    self.next = -1;
                    self.latest = None;
                    self.host.stage(ClientDemoIntent::Stop { source })?;
                }
            }
            _ => unreachable!(),
        }
        Ok(true)
    }

    fn play(
        &mut self,
        name: &str,
        args: &[String],
        source: CommandContext,
        selected: Option<DemoFamily>,
        timedemo: bool,
    ) -> Result<(), String> {
        if self.host.dedicated() && selected != Some(DemoFamily::Q2) {
            return Ok(());
        }
        let Some(name_arg) = args.first() else {
            self.host.print(&format!("Usage: {name} <name>\n"));
            return Ok(());
        };
        if args.len() != 1 {
            self.host.print(&format!("Usage: {name} <name>\n"));
            return Ok(());
        }
        self.next = -1;
        let family =
            selected.unwrap_or_else(|| demo_family(name_arg, self.host.current(None).family()));
        self.start(
            DemoRequest {
                family,
                name: name_arg.clone(),
                timedemo,
            },
            source,
        )
    }

    fn start(&mut self, request: DemoRequest, source: CommandContext) -> Result<(), String> {
        self.next_handle += 1;
        let handle = self.next_handle;
        let stage_source = source.clone();
        self.latest = Some(Latest {
            request: request.clone(),
            handle,
            source,
        });
        self.host.stage(ClientDemoIntent::Start {
            request,
            source: stage_source,
        })
    }

    fn start_demos(&mut self, args: &[String], source: &CommandContext) -> Result<(), String> {
        let current = self.host.current(Some(source));
        if self.host.dedicated() {
            if let DemoClientState::Idle {
                explicit_startup, ..
            } = current
            {
                if !explicit_startup {
                    self.host.append("map start\n", source.clone());
                }
            }
            return Ok(());
        }
        if args.len() > 8 {
            self.host.print("Max 8 demos in demoloop\n");
        }
        self.names = args
            .iter()
            .take(8)
            .map(|name| name.chars().take(15).collect())
            .collect();
        self.host
            .print(&format!("{} demo(s) in loop\n", self.names.len()));
        self.cycle_source = Some(source.clone());
        let idle = matches!(current, DemoClientState::Idle { .. });
        let explicit = matches!(
            current,
            DemoClientState::Idle {
                explicit_startup: true,
                ..
            }
        );
        if idle && !explicit && self.next != -1 {
            self.next = 0;
            self.next_demo()?;
        } else {
            self.next = -1;
        }
        Ok(())
    }

    fn next_demo(&mut self) -> Result<(), String> {
        let Some(source) = self.cycle_source.clone() else {
            return Ok(());
        };
        if self.next < 0 {
            return Ok(());
        }
        let index = self.next as usize;
        let empty = match self.names.get(index) {
            None => true,
            Some(name) => name.is_empty(),
        };
        if self.next as usize >= self.names.len() || empty {
            self.next = 0;
        }
        let Some(name) = self.names.get(self.next as usize).cloned() else {
            self.next = -1;
            self.host.print("No demos listed with startdemos\n");
            return Ok(());
        };
        if name.is_empty() {
            self.next = -1;
            self.host.print("No demos listed with startdemos\n");
            return Ok(());
        }
        self.next += 1;
        self.start(
            DemoRequest {
                family: demo_family(&name, DemoFamily::Q1),
                name,
                timedemo: false,
            },
            source,
        )
    }

    /// Completion applies only to the published source, once, including
    /// callback reentry (TS `complete`).
    pub fn complete(&mut self, handle: u64, reason: DemoCompletion) -> Result<(), String> {
        let current = self.host.current(None);
        // TS: `current.kind !== "demo" || current.request !== request ||
        // this.latestRequest !== request || completed.has(request)`.
        let DemoClientState::Demo {
            request: published, ..
        } = &current
        else {
            return Ok(());
        };
        let Some(latest) = &self.latest else {
            return Ok(());
        };
        if latest.handle != handle
            || *published != latest.request
            || self.completed.contains(&handle)
        {
            return Ok(());
        }
        let family = latest.request.family;
        let source = latest.source.clone();
        self.completed.insert(handle);
        if reason == DemoCompletion::Closed || reason == DemoCompletion::Truncated {
            self.next = -1;
            return Ok(());
        }
        if family == DemoFamily::Q1 || family == DemoFamily::Qw {
            return self.next_demo();
        }
        if reason == DemoCompletion::Disconnected {
            return Ok(());
        }
        let text = self.host.take_completion_command(family);
        if !text.is_empty() {
            self.host.append(&format!("{text}\n"), source);
        }
        Ok(())
    }

    /// `failed` in TS: retire the request and stop the cycle.
    pub fn failed(&mut self, handle: u64) {
        self.completed.insert(handle);
        if self
            .latest
            .as_ref()
            .is_some_and(|latest| latest.handle == handle)
        {
            self.next = -1;
        }
    }

    /// `manualGame` in TS: drop the attract cycle and the latest request.
    pub fn manual_game(&mut self) {
        self.next = -1;
        self.latest = None;
    }

    /// Handle of the latest staged request (published-source identity).
    pub fn latest_handle(&self) -> Option<u64> {
        self.latest.as_ref().map(|latest| latest.handle)
    }
}

/// Cvar/buffer seam for `localWorldDemoCommands` (TS `host.source()`).
pub trait LocalWorldDemoSeam {
    fn dedicated(&self) -> bool;
    fn dialect(&self) -> CommandDialect;
    fn print(&mut self, text: &str);
    fn append(&mut self, text: &str, source: CommandContext);
    fn variable_string(&self, name: &str) -> String;
    fn set_variable(&mut self, name: &str, value: &str);
}

pub struct LocalWorldDemoHost<S: LocalWorldDemoSeam> {
    seam: S,
}

impl<S: LocalWorldDemoSeam> DemoCommandHost for LocalWorldDemoHost<S> {
    fn dedicated(&self) -> bool {
        self.seam.dedicated()
    }

    fn current(&self, _source: Option<&CommandContext>) -> DemoClientState {
        let family = match self.seam.dialect() {
            CommandDialect::Q1Netquake => DemoFamily::Q1,
            CommandDialect::Q1Quakeworld => DemoFamily::Qw,
            CommandDialect::Q3 => DemoFamily::Q3,
            _ => DemoFamily::Q2,
        };
        DemoClientState::Local { family }
    }

    fn stage(&mut self, intent: ClientDemoIntent) -> Result<(), String> {
        // Direct Application owners retain a local server; the frontend
        // owns recording playback. Fail closed instead of playing.
        if self.seam.dedicated() {
            self.seam
                .print("Demo playback is not available on a dedicated server.\n");
            return Ok(());
        }
        Err(match intent {
            ClientDemoIntent::Start { request, .. } => format!(
                "Demo playback ({}) requires the graphical launcher; this application owns a local game.",
                request.name
            ),
            ClientDemoIntent::Stop { .. } => {
                "Stopping demo playback requires its retained client owner.".to_string()
            }
        })
    }

    fn print(&mut self, text: &str) {
        self.seam.print(text);
    }

    fn append(&mut self, text: &str, source: CommandContext) {
        self.seam.append(text, source);
    }

    fn take_completion_command(&mut self, family: DemoFamily) -> String {
        let cvar = demo_completion_cvar(demo_family_name(family));
        let text = self.seam.variable_string(cvar);
        self.seam.set_variable(cvar, "");
        text
    }
}

/// `localWorldDemoCommands` in TS: the frontend keeps the cycle, the
/// local-world host refuses to play (or stops, dedicated only).
pub fn local_world_demo_commands<S: LocalWorldDemoSeam>(
    seam: S,
) -> ClientDemoCommands<LocalWorldDemoHost<S>> {
    ClientDemoCommands::new(LocalWorldDemoHost { seam })
}

// ---------------------------------------------------------------------------
// demo-recording-commands.ts: ClientDemoRecording
// ---------------------------------------------------------------------------

/// Host remainder doc: signon/gamestate packet construction stays with
/// the simulation/network hosts; this module owns orchestration only.
#[derive(Clone, Debug)]
pub struct RecordingSeed {
    pub identity_kind: String,
    pub packets: Vec<RecordingPacket>,
    pub bodies: Vec<Vec<u8>>,
}

/// Owner seam (`DemoRecordingHost` in TS).
pub trait RecordingHost {
    fn root(&self) -> String;
    fn seed(&mut self, source: CommandContext) -> Result<RecordingSeed, String>;
    fn attach(&mut self, recording_path: String) -> Result<u64, String>;
    fn detach(&mut self, token: u64);
    fn reconnect_recording(
        &mut self,
        source: CommandContext,
        recording_path: String,
    ) -> Result<u64, String>;
    fn server_feed(&mut self, source: CommandContext) -> Result<RecordingSeed, String> {
        let _ = source;
        Err("serverrecord requires a hosted classic Quake II source".to_string())
    }
    fn server_attach(&mut self, recording_path: String) -> Result<u64, String> {
        let _ = recording_path;
        Err("serverrecord requires a hosted classic Quake II source".to_string())
    }
    fn server_detach(&mut self, token: u64) {
        let _ = token;
    }
    fn mvd_feed(&mut self, source: CommandContext) -> Result<RecordingSeed, String> {
        let _ = source;
        Err("mvdrecord requires a hosted Quake II multiview source".to_string())
    }
    fn mvd_attach(&mut self, recording_path: String) -> Result<u64, String> {
        let _ = recording_path;
        Err("mvdrecord requires a hosted Quake II multiview source".to_string())
    }
    fn mvd_detach(&mut self, token: u64) {
        let _ = token;
    }
    fn print(&mut self, text: &str);
    /// Stage a recording intent for the owner's publish step (`stage`
    /// in TS). The command handlers never execute directly.
    fn stage(&mut self, intent: DemoRecordingIntent);
}

/// Staged recording intent (`DemoRecordingIntent` in TS).
#[derive(Clone, Debug)]
pub enum DemoRecordingIntent {
    Record {
        name: Option<String>,
        source: CommandContext,
    },
    ServerRecord {
        name: String,
        source: CommandContext,
    },
    ServerStop {
        source: CommandContext,
    },
    MvdRecord {
        name: String,
        source: CommandContext,
    },
    Rerecord {
        name: String,
        source: CommandContext,
    },
    MvdStop {
        source: CommandContext,
    },
    Stop {
        source: CommandContext,
    },
}

fn identity_for(kind: &str) -> Result<DemoRecordingIdentity, String> {
    match kind {
        "mvd" => Ok(DemoRecordingIdentity { kind: "mvd" }),
        "q1" => Ok(DemoRecordingIdentity { kind: "q1" }),
        "qw" => Ok(DemoRecordingIdentity { kind: "qw" }),
        "q2" => Ok(DemoRecordingIdentity { kind: "q2" }),
        "q2-server" => Ok(DemoRecordingIdentity { kind: "q2-server" }),
        "q3" => Ok(DemoRecordingIdentity { kind: "q3" }),
        other => Err(format!("Unsupported recording identity: {other}")),
    }
}

struct ActiveRecording {
    recording: DemoRecordingWriter,
    token: u64,
    /// `recording.identity.kind` in TS (drives `stopMvd`).
    identity_kind: String,
}

/// `ClientDemoRecording` in TS: lives on the retained client; its feed is
/// detached before source retirement.
pub struct ClientDemoRecording<H: RecordingHost> {
    host: H,
    current: Option<ActiveRecording>,
    current_server: Option<ActiveRecording>,
    busy: bool,
    attached: bool,
}

impl<H: RecordingHost> ClientDemoRecording<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            current: None,
            current_server: None,
            busy: false,
            attached: false,
        }
    }

    pub fn path(&self) -> Option<&str> {
        self.current.as_ref().map(|active| active.recording.path())
    }

    pub fn server_path(&self) -> Option<&str> {
        self.current_server
            .as_ref()
            .map(|active| active.recording.path())
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    /// Registration rows for `attach` (TS summary/usage/examples).
    pub fn attach(&mut self) -> Vec<DemoCommandRegistration> {
        self.attached = true;
        [
            "record",
            "rerecord",
            "stop",
            "stoprecord",
            "mvdrecord",
            "mvdstop",
            "serverrecord",
            "serverstop",
        ]
        .iter()
        .map(|name| {
            let starts = matches!(*name, "record" | "rerecord" | "mvdrecord" | "serverrecord");
            DemoCommandRegistration {
                name: name.to_string(),
                summary: match *name {
                    "serverrecord" => "Record native Quake II server entity footage.",
                    "mvdrecord" => "Record the hosted Quake II world as a native multiview demo.",
                    "rerecord" => "Reconnect to the QuakeWorld server and record its signon.",
                    "record" => "Record the current session to a demo.",
                    _ => "Finish the current demo recording.",
                }
                .to_string(),
                usage: if *name == "record" {
                    "record [name]".to_string()
                } else if starts {
                    format!("{name} <name>")
                } else {
                    name.to_string()
                },
                examples: vec![if starts {
                    format!("{name} session1")
                } else {
                    name.to_string()
                }],
            }
        })
        .collect()
    }

    pub fn release(&mut self) {
        self.attached = false;
    }

    /// The `attach` command closures in TS: remote-client origins are
    /// printed and ignored; argument errors print usage; anything else
    /// is only staged on the host (`stage`), never executed here.
    pub fn handle(
        &mut self,
        name: &str,
        args: &[String],
        source: CommandContext,
    ) -> Result<(), String> {
        if !self.attached {
            return Ok(());
        }
        if matches!(source.origin, CommandOrigin::RemoteClient { .. }) {
            self.host
                .print(&format!("{name} is a local recording command.\n"));
            return Ok(());
        }
        match name {
            "record" => {
                if args.len() > 1 {
                    self.host.print("Usage: record [name]\n");
                    return Ok(());
                }
                self.host.stage(DemoRecordingIntent::Record {
                    name: args.first().cloned(),
                    source,
                });
            }
            "rerecord" | "mvdrecord" | "serverrecord" => {
                let Some(filename) = args.first().filter(|_| args.len() == 1) else {
                    self.host.print(&format!("Usage: {name} <name>\n"));
                    return Ok(());
                };
                let filename = filename.clone();
                self.host.stage(match name {
                    "rerecord" => DemoRecordingIntent::Rerecord {
                        name: filename,
                        source,
                    },
                    "mvdrecord" => DemoRecordingIntent::MvdRecord {
                        name: filename,
                        source,
                    },
                    _ => DemoRecordingIntent::ServerRecord {
                        name: filename,
                        source,
                    },
                });
            }
            "stop" | "stoprecord" | "mvdstop" | "serverstop" => {
                if !args.is_empty() {
                    self.host.print(&format!("Usage: {name}\n"));
                    return Ok(());
                }
                self.host.stage(match name {
                    "serverstop" => DemoRecordingIntent::ServerStop { source },
                    "mvdstop" => DemoRecordingIntent::MvdStop { source },
                    _ => DemoRecordingIntent::Stop { source },
                });
            }
            // Unregistered names never reach the TS closures.
            _ => {}
        }
        Ok(())
    }

    /// Execute one staged intent, mirroring the owner's publish-step
    /// dispatch in TS (`publishPendingSource`).
    pub fn run_intent(&mut self, intent: DemoRecordingIntent) -> Result<(), String> {
        match intent {
            DemoRecordingIntent::Record { name, source } => self.start(name, source),
            DemoRecordingIntent::Rerecord { name, source } => self.rerecord(name, source),
            DemoRecordingIntent::MvdRecord { name, source } => self.start_mvd(name, source),
            DemoRecordingIntent::ServerRecord { name, source } => self.start_server(name, source),
            DemoRecordingIntent::ServerStop { .. } => self.stop_server(),
            DemoRecordingIntent::MvdStop { .. } => self.stop_mvd(),
            DemoRecordingIntent::Stop { .. } => self.stop(),
        }
    }

    fn open(
        &self,
        name: Option<String>,
        seed: &RecordingSeed,
    ) -> Result<DemoRecordingWriter, String> {
        let identity = identity_for(&seed.identity_kind)?;
        if let Some(name) = name {
            return DemoRecordingWriter::open(
                &self.host.root(),
                &name,
                &identity,
                &seed.packets,
                &seed.bodies,
                true,
            );
        }
        // Generated names must not collide: TS retries only on the
        // filesystem's EEXIST from the exclusive create; a seed
        // failure unlinks its file, so an existing candidate after
        // a failed open is the collision case.
        for index in 0..10000_u32 {
            let candidate = format!("demo{index:04}");
            match DemoRecordingWriter::open(
                &self.host.root(),
                &candidate,
                &identity,
                &seed.packets,
                &seed.bodies,
                false,
            ) {
                Ok(recording) => return Ok(recording),
                Err(error) => {
                    let path = recording_path(&self.host.root(), &candidate, &identity)?;
                    if !PathBuf::from(&path).exists() {
                        return Err(error);
                    }
                }
            }
        }
        Err("No unused demo0000–demo9999 recording name remains".to_string())
    }

    fn finish(&mut self) -> Result<(), String> {
        let Some(active) = self.current.take() else {
            return Ok(());
        };
        let path = active.recording.path().to_string();
        // Detach the feed first (TS `detach` precedes `stop`).
        let token = active.token;
        self.host.detach(token);
        let recording = active.recording;
        recording.stop().map(|_| ())?;
        self.host.print(&format!("Completed demo {path}\n"));
        Ok(())
    }

    /// Append one packet to the main recording, running the TS sink
    /// failure path (detach + abort + print) on write failure.
    pub fn append_to_current(
        &mut self,
        packet: &RecordingPacket,
        body: &[u8],
    ) -> Result<(), String> {
        let Some(mut active) = self.current.take() else {
            return Ok(());
        };
        match active.recording.append_packet(packet, body, false) {
            Ok(()) => {
                self.current = Some(active);
                Ok(())
            }
            Err(error) => {
                let token = active.token;
                active.recording.abort();
                self.host.detach(token);
                self.host
                    .print(&format!("Demo recording failed: {error}\n"));
                Err(error)
            }
        }
    }

    /// `start` in TS.
    pub fn start(&mut self, name: Option<String>, source: CommandContext) -> Result<(), String> {
        if self.busy {
            return Err("Recording operation is already in progress".to_string());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            let seed = self.host.seed(source)?;
            if name.is_none() && seed.identity_kind != "q3" {
                return Err("Usage: record <name>".to_string());
            }
            let identity_kind = seed.identity_kind.clone();
            self.finish()?;
            let recording = self.open(name, &seed)?;
            let path = recording.path().to_string();
            let token = match self.host.attach(path.clone()) {
                Ok(token) => token,
                Err(error) => {
                    recording.abort();
                    return Err(error);
                }
            };
            self.current = Some(ActiveRecording {
                recording,
                token,
                identity_kind,
            });
            self.host.print(&format!("Recording {path}\n"));
            Ok(())
        })();
        self.busy = false;
        result
    }

    /// `startMvd` in TS.
    pub fn start_mvd(&mut self, name: String, source: CommandContext) -> Result<(), String> {
        if self.busy {
            return Err("Recording operation is already in progress".to_string());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            let seed = self.host.mvd_feed(source)?;
            if seed.identity_kind != "mvd" {
                return Err("Multiview source supplied a different recording format".to_string());
            }
            self.finish()?;
            let recording = self.open(Some(name), &seed)?;
            let path = recording.path().to_string();
            let token = match self.host.mvd_attach(path.clone()) {
                Ok(token) => token,
                Err(error) => {
                    recording.abort();
                    return Err(error);
                }
            };
            self.current = Some(ActiveRecording {
                recording,
                token,
                identity_kind: seed.identity_kind.clone(),
            });
            self.host.print(&format!("Recording {path}\n"));
            Ok(())
        })();
        self.busy = false;
        result
    }

    /// `startServer` in TS.
    pub fn start_server(&mut self, name: String, source: CommandContext) -> Result<(), String> {
        if self.busy {
            return Err("Recording operation is already in progress".to_string());
        }
        if self.current_server.is_some() {
            return Err("Already doing a serverrecord".to_string());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            let seed = self.host.server_feed(source)?;
            if seed.identity_kind != "q2-server" {
                return Err("Server source supplied a different recording format".to_string());
            }
            let recording = self.open(Some(name), &seed)?;
            let path = recording.path().to_string();
            let token = match self.host.server_attach(path.clone()) {
                Ok(token) => token,
                Err(error) => {
                    recording.abort();
                    return Err(error);
                }
            };
            self.current_server = Some(ActiveRecording {
                recording,
                token,
                identity_kind: seed.identity_kind.clone(),
            });
            self.host
                .print(&format!("Recording server footage {path}\n"));
            Ok(())
        })();
        self.busy = false;
        result
    }

    /// `stopServer` in TS.
    pub fn stop_server(&mut self) -> Result<(), String> {
        if self.busy {
            return Err("Recording operation is already in progress".to_string());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            let Some(active) = self.current_server.take() else {
                self.host.print("Not doing a serverrecord.\n");
                return Ok(());
            };
            let path = active.recording.path().to_string();
            let token = active.token;
            self.host.server_detach(token);
            active.recording.stop().map(|_| ())?;
            self.host
                .print(&format!("Completed server footage {path}\n"));
            Ok(())
        })();
        self.busy = false;
        result
    }

    /// `stopAll` in TS.
    pub fn stop_all(&mut self) -> Result<(), String> {
        let result = self.stop();
        if self.current_server.is_some() {
            if let Err(error) = self.stop_server() {
                return Err(error);
            }
        }
        result
    }

    /// `rerecord` in TS: reconnect to a QW server and record its signon.
    pub fn rerecord(&mut self, name: String, source: CommandContext) -> Result<(), String> {
        if self.busy {
            return Err("Recording operation is already in progress".to_string());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            let seed = self.host.seed(source.clone())?;
            if seed.identity_kind != "qw" {
                return Err("rerecord requires a QuakeWorld server".to_string());
            }
            self.finish()?;
            let identity = identity_for("qw")?;
            let sequences = RecordingPacket {
                kind: "qw",
                sequence: 0,
            };
            let recording = DemoRecordingWriter::open(
                &self.host.root(),
                &name,
                &identity,
                &[sequences],
                &[Vec::new()],
                true,
            )?;
            let path = recording.path().to_string();
            let token = match self.host.reconnect_recording(source, path.clone()) {
                Ok(token) => token,
                Err(error) => {
                    recording.abort();
                    return Err(error);
                }
            };
            self.current = Some(ActiveRecording {
                recording,
                token,
                identity_kind: seed.identity_kind.clone(),
            });
            self.host.print(&format!("Recording {path}\n"));
            Ok(())
        })();
        self.busy = false;
        result
    }

    /// `stopMvd` in TS (`recording.identity.kind !== "mvd"` guard).
    pub fn stop_mvd(&mut self) -> Result<(), String> {
        let is_mvd = self
            .current
            .as_ref()
            .is_some_and(|active| active.identity_kind == "mvd");
        if !is_mvd {
            self.host.print("Not recording a multiview demo.\n");
            return Ok(());
        }
        self.stop()
    }

    /// `stop` in TS.
    pub fn stop(&mut self) -> Result<(), String> {
        if self.busy {
            return Err("Recording operation is already in progress".to_string());
        }
        self.busy = true;
        let result = self.finish();
        self.busy = false;
        result
    }
}

// ---------------------------------------------------------------------------
// demo-local-recording.ts: LocalDemoRecording
// ---------------------------------------------------------------------------

/// Local recording kinds (the `LocalRecordingSource.kind` union in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalRecordingKind {
    Q1,
    Qw,
    Q2,
    Q3,
}

/// The application borrows its actual source host (`read` in TS).
pub struct LocalRecordingSource {
    pub world: String,
    pub kind: LocalRecordingKind,
}

impl LocalRecordingSource {
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            LocalRecordingKind::Q1 => "q1",
            LocalRecordingKind::Qw => "qw",
            LocalRecordingKind::Q2 => "q2",
            LocalRecordingKind::Q3 => "q3",
        }
    }
}

/// Source-host seam: packet construction for the four families.
pub trait LocalRecordingWire {
    fn seed_packets(&mut self, source: &LocalRecordingSource) -> Result<RecordingSeed, String>;
    fn frame_packets(
        &mut self,
        source: &LocalRecordingSource,
        sequence: &mut u64,
    ) -> Result<Vec<(RecordingPacket, Vec<u8>)>, String>;
}

/// Sink seam (`DemoRecordingSink` in TS).
pub trait RecordingSink {
    fn append(&mut self, packet: &RecordingPacket, body: &[u8]) -> Result<(), String>;
}

impl<H: RecordingHost> RecordingSink for ClientDemoRecording<H> {
    fn append(&mut self, packet: &RecordingPacket, body: &[u8]) -> Result<(), String> {
        self.append_to_current(packet, body)
    }
}

pub struct LocalPrepared {
    pub source_world: String,
    pub kind: LocalRecordingKind,
    pub seed: RecordingSeed,
}

/// `LocalDemoRecording` in TS: borrows the actual source host and
/// publishes after that host's observation. Signon/frame wire encoding
/// (Q1/QW/Q2/Q3) stays with the hosts (`LocalRecordingWire`); this owns
/// the seed/publish control flow, world-change reseeding, and attach
/// identity checks real behaviorally.
pub struct LocalDemoRecording<R, W> {
    read: R,
    wire: W,
    sink: Option<Box<dyn RecordingSink>>,
    sink_id: u64,
    attached_id: u64,
    prepared: Option<LocalPrepared>,
    sequence: u64,
    command_sequence: u64,
}

pub trait RecordingSourceReader {
    fn read_source(&mut self) -> LocalRecordingSource;
}

impl<R: RecordingSourceReader, W: LocalRecordingWire> LocalDemoRecording<R, W> {
    pub fn new(read: R, wire: W) -> Self {
        Self {
            read,
            wire,
            sink: None,
            sink_id: 0,
            attached_id: 0,
            prepared: None,
            sequence: 0,
            command_sequence: 0,
        }
    }

    pub fn has_sink(&self) -> bool {
        self.sink.is_some()
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn command_sequence(&self) -> u64 {
        self.command_sequence
    }

    /// `seed` in TS: build the signon packet set and cache the prepared
    /// source so `publish` can detect a world change.
    pub fn seed(&mut self) -> Result<RecordingSeed, String> {
        let source = self.read.read_source();
        let seed = self.wire.seed_packets(&source)?;
        self.prepared = Some(LocalPrepared {
            source_world: source.world.clone(),
            kind: source.kind,
            seed: seed.clone(),
        });
        Ok(seed)
    }

    /// `attach` in TS: requires an unattached, prepared seed. Returns an
    /// identity-checked disposer token.
    pub fn attach(&mut self, sink: Box<dyn RecordingSink>) -> Result<u64, String> {
        if self.sink.is_some() || self.prepared.is_none() {
            return Err("Local recording requires an unattached prepared seed".to_string());
        }
        self.sink_id += 1;
        self.attached_id = self.sink_id;
        self.sink = Some(sink);
        Ok(self.attached_id)
    }

    /// The disposer (`() => { if (sink === ...) sink = null }` in TS).
    pub fn detach(&mut self, token: u64) {
        if self.sink.is_some() && token == self.attached_id {
            self.sink = None;
        }
    }

    /// `publish` in TS: reseed on world change (identity must match),
    /// then stream the frame packets for the live kind.
    pub fn publish(&mut self) -> Result<(), String> {
        if self.sink.is_none() {
            return Ok(());
        }
        let source = self.read.read_source();
        let needs_reseed = match &self.prepared {
            None => return Err("Local recording lost its seed".to_string()),
            Some(prepared) => prepared.source_world != source.world,
        };
        if needs_reseed {
            let identity = self
                .prepared
                .as_ref()
                .map(|prepared| prepared.seed.identity_kind.clone())
                .unwrap_or_default();
            let seed = self.seed()?;
            if seed.identity_kind != identity {
                return Err("Local recording source protocol changed".to_string());
            }
            if let Some(sink) = self.sink.as_mut() {
                for (packet, body) in seed.packets.iter().zip(seed.bodies.iter()) {
                    sink.append(packet, body)?;
                }
            }
        }
        let kind_matches = self
            .prepared
            .as_ref()
            .is_some_and(|prepared| prepared.kind == source.kind);
        if !kind_matches {
            return Err("Local recording source changed without a world boundary".to_string());
        }
        let frame = self.wire.frame_packets(&source, &mut self.sequence)?;
        if let Some(sink) = self.sink.as_mut() {
            for (packet, body) in &frame {
                sink.append(packet, body)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests_demo {
    use super::*;
    use quake_contracts::common::CommandContext;
    use quake_contracts::identity::create_identity_owner;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> String {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir()
            .join(format!("qa-demo-{}-{}-{}.dir", std::process::id(), tag, id))
            .to_string_lossy()
            .to_string()
    }

    fn context() -> CommandContext {
        let owner = create_identity_owner("test");
        let session = owner.session().clone();
        CommandContext {
            session: session.clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        }
    }

    fn remote_context() -> CommandContext {
        let owner = create_identity_owner("test");
        CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::RemoteClient {
                client: owner.client(0, 0),
            },
            producer: None,
        }
    }

    fn q1_seed() -> RecordingSeed {
        RecordingSeed {
            identity_kind: "q1".to_string(),
            packets: vec![RecordingPacket::q1()],
            bodies: vec![vec![1, 2, 3]],
        }
    }

    struct FakeHost {
        state: DemoClientState,
        dedicated: bool,
        staged: Vec<ClientDemoIntent>,
        printed: Vec<String>,
        appended: Vec<String>,
        completion: String,
    }

    impl DemoCommandHost for FakeHost {
        fn dedicated(&self) -> bool {
            self.dedicated
        }
        fn current(&self, _source: Option<&CommandContext>) -> DemoClientState {
            self.state.clone()
        }
        fn stage(&mut self, intent: ClientDemoIntent) -> Result<(), String> {
            self.staged.push(intent);
            Ok(())
        }
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
        fn append(&mut self, text: &str, source: CommandContext) {
            let _ = source;
            self.appended.push(text.to_string());
        }
        fn take_completion_command(&mut self, _family: DemoFamily) -> String {
            std::mem::take(&mut self.completion)
        }
    }

    fn clients(state: DemoClientState) -> ClientDemoCommands<FakeHost> {
        ClientDemoCommands::new(FakeHost {
            state,
            dedicated: false,
            staged: Vec::new(),
            printed: Vec::new(),
            appended: Vec::new(),
            completion: String::new(),
        })
    }

    #[test]
    fn playdemo_stages_with_family() {
        let mut commands = clients(DemoClientState::Local {
            family: DemoFamily::Q1,
        });
        commands.attach();
        let handled = commands
            .handle("playdemo", &["rec.qwd".to_string()], context())
            .unwrap();
        assert!(handled);
        let staged = &commands.host().staged;
        assert_eq!(staged.len(), 1);
        match &staged[0] {
            ClientDemoIntent::Start { request, .. } => {
                assert_eq!(request.family, DemoFamily::Qw);
                assert_eq!(request.name, "rec.qwd");
            }
            ClientDemoIntent::Stop { .. } => panic!("expected start"),
        }
    }

    #[test]
    fn unknown_and_gated_commands() {
        let mut commands = clients(DemoClientState::Local {
            family: DemoFamily::Q3,
        });
        commands.attach();
        assert!(!commands.handle("nope", &[], context()).unwrap());
        assert!(!commands
            .handle("timedemo", &["x".to_string()], context())
            .unwrap());
        assert!(commands.handle("playdemo", &[], context()).unwrap());
        assert_eq!(
            commands.host().printed.last().map(|text| text.as_str()),
            Some("Usage: playdemo <name>\n")
        );
        assert!(commands
            .handle("playdemo", &["x".to_string()], remote_context())
            .unwrap());
        assert_eq!(
            commands.host().printed.last().map(|text| text.as_str()),
            Some("playdemo is a local client command.\n")
        );
    }

    #[test]
    fn attract_cycle_and_completion() {
        let mut commands = clients(DemoClientState::Idle {
            family: DemoFamily::Q1,
            explicit_startup: false,
        });
        commands.attach();
        commands
            .handle(
                "startdemos",
                &["one.dem".to_string(), "two.dem".to_string()],
                context(),
            )
            .unwrap();
        assert_eq!(commands.attract_names().len(), 2);
        assert_eq!(
            commands.host().printed.last().map(|text| text.as_str()),
            Some("2 demo(s) in loop\n")
        );
        let handle = commands.latest_handle().unwrap();
        // TS complete requires the published source to be the demo itself
        commands.host_mut().state = DemoClientState::Demo {
            family: DemoFamily::Q1,
            request: DemoRequest {
                family: DemoFamily::Q1,
                name: "one.dem".to_string(),
                timedemo: false,
            },
        };
        commands.complete(handle, DemoCompletion::Eof).unwrap();
        assert_eq!(commands.host().staged.len(), 2);
        // Second complete for same handle is idempotent (already completed)
        commands.host_mut().state = DemoClientState::Demo {
            family: DemoFamily::Q1,
            request: DemoRequest {
                family: DemoFamily::Q1,
                name: "two.dem".to_string(),
                timedemo: false,
            },
        };
        commands.complete(handle, DemoCompletion::Eof).unwrap();
        assert_eq!(commands.host().staged.len(), 2);
    }

    struct RecordingFakeHost {
        root: String,
        seed: RecordingSeed,
        prints: Vec<String>,
        tokens: Vec<u64>,
        next_token: u64,
        staged: Vec<DemoRecordingIntent>,
    }

    impl RecordingHost for RecordingFakeHost {
        fn root(&self) -> String {
            self.root.clone()
        }
        fn seed(&mut self, _source: CommandContext) -> Result<RecordingSeed, String> {
            Ok(self.seed.clone())
        }
        fn attach(&mut self, _path: String) -> Result<u64, String> {
            self.next_token += 1;
            self.tokens.push(self.next_token);
            Ok(self.next_token)
        }
        fn detach(&mut self, token: u64) {
            self.tokens.retain(|known| *known != token);
        }
        fn reconnect_recording(
            &mut self,
            _source: CommandContext,
            _path: String,
        ) -> Result<u64, String> {
            self.next_token += 1;
            Ok(self.next_token)
        }
        fn print(&mut self, text: &str) {
            self.prints.push(text.to_string());
        }
        fn stage(&mut self, intent: DemoRecordingIntent) {
            self.staged.push(intent);
        }
    }

    #[test]
    fn recording_start_stop_round_trip() {
        let root = temp_root("rec");
        let host = RecordingFakeHost {
            root: root.clone(),
            seed: q1_seed(),
            prints: Vec::new(),
            tokens: Vec::new(),
            next_token: 0,
            staged: Vec::new(),
        };
        let mut recording = ClientDemoRecording::new(host);
        recording.attach();
        recording
            .start(Some("myrec".to_string()), context())
            .unwrap();
        let path = recording.path().unwrap().to_string();
        assert!(PathBuf::from(&path).exists());
        assert_eq!(recording.host().prints.len(), 1);
        recording.stop().unwrap();
        assert!(recording.path().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    struct Reader {
        source: LocalRecordingSource,
    }

    impl RecordingSourceReader for Reader {
        fn read_source(&mut self) -> LocalRecordingSource {
            LocalRecordingSource {
                world: self.source.world.clone(),
                kind: self.source.kind,
            }
        }
    }

    struct Wire;

    impl LocalRecordingWire for Wire {
        fn seed_packets(&mut self, source: &LocalRecordingSource) -> Result<RecordingSeed, String> {
            Ok(RecordingSeed {
                identity_kind: source.kind_name().to_string(),
                packets: vec![RecordingPacket::q1()],
                bodies: vec![vec![9]],
            })
        }
        fn frame_packets(
            &mut self,
            _source: &LocalRecordingSource,
            sequence: &mut u64,
        ) -> Result<Vec<(RecordingPacket, Vec<u8>)>, String> {
            *sequence += 1;
            Ok(vec![(RecordingPacket::q1(), vec![3])])
        }
    }

    struct CollectSink {
        count: usize,
    }

    impl RecordingSink for CollectSink {
        fn append(&mut self, _packet: &RecordingPacket, _body: &[u8]) -> Result<(), String> {
            self.count += 1;
            Ok(())
        }
    }

    #[test]
    fn local_recording_seed_publish() {
        let reader = Reader {
            source: LocalRecordingSource {
                world: "w1".to_string(),
                kind: LocalRecordingKind::Q1,
            },
        };
        let mut local = LocalDemoRecording::new(reader, Wire);
        let seed = local.seed().unwrap();
        assert_eq!(seed.identity_kind, "q1");
        let token = local.attach(Box::new(CollectSink { count: 0 })).unwrap();
        local.publish().unwrap();
        assert!(local.sequence() >= 1);
        local.detach(token);
        local.publish().unwrap();
        assert!(!local.has_sink());
    }
}

// ---------------------------------------------------------------------------
// demo-playback.ts: openDemoResource async read state machine.
// The TS function awaits one candidate read at a time; this machine
// exposes the same sequence as stepped states so the host (or the sync
// driver) feeds each `read()` result back in order.
// ---------------------------------------------------------------------------

/// A resolved demo resource (`DemoResource` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoResource {
    Q1 {
        path: String,
        bytes: Vec<u8>,
    },
    Qw {
        path: String,
        bytes: Vec<u8>,
    },
    Q2 {
        path: String,
        bytes: Vec<u8>,
    },
    Q3 {
        path: String,
        bytes: Vec<u8>,
        protocol: u8,
    },
}

impl DemoResource {
    pub fn path(&self) -> &str {
        match self {
            DemoResource::Q1 { path, .. } => path,
            DemoResource::Qw { path, .. } => path,
            DemoResource::Q2 { path, .. } => path,
            DemoResource::Q3 { path, .. } => path,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        match self {
            DemoResource::Q1 { bytes, .. } => bytes,
            DemoResource::Qw { bytes, .. } => bytes,
            DemoResource::Q2 { bytes, .. } => bytes,
            DemoResource::Q3 { bytes, .. } => bytes,
        }
    }
}

/// One machine step (`DemoReadEvent`): either the next candidate to
/// read, a resolved resource, or the failure closing the open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoReadEvent {
    ReadNext { path: String },
    Resolved(DemoResource),
    Failed(String),
}

/// State of the pending candidate loop.
#[derive(Clone, Debug, PartialEq)]
enum DemoReadState {
    Idle,
    Reading {
        request: DemoRequest,
        plan: crate::demo_playback::DemoOpenPlan,
        next: usize,
    },
    Done,
}

/// `openDemoResource` as a stepped async read machine over the
/// `demo_playback` planning kernels. `feed` delivers the outcome of
/// the awaited `read(path)` call (`None` = missing file).
pub struct DemoReadMachine {
    state: DemoReadState,
    /// Accumulated console prints (`Protocol ... not supported`,
    /// `Not found: ...`).
    prints: Vec<String>,
}

impl DemoReadMachine {
    pub fn new() -> Self {
        Self {
            state: DemoReadState::Idle,
            prints: Vec::new(),
        }
    }

    /// Take the accumulated prints.
    pub fn take_prints(&mut self) -> Vec<String> {
        std::mem::take(&mut self.prints)
    }

    fn candidate_event(
        &mut self,
        request: &DemoRequest,
        plan: crate::demo_playback::DemoOpenPlan,
        next: usize,
    ) -> DemoReadEvent {
        if next >= plan.candidates.len() {
            self.state = DemoReadState::Done;
            // TS: Q3 exhausts report the request name; other families
            // report the candidate path (`Couldn't open demo ${path}`).
            let tail = if request.family == DemoFamily::Q3 {
                request.name.clone()
            } else {
                plan.candidates
                    .last()
                    .map(|candidate| candidate.path.clone())
                    .unwrap_or_else(|| request.name.clone())
            };
            return DemoReadEvent::Failed(format!("Couldn't open demo {tail}"));
        }
        let candidate = plan.candidates[next].clone();
        self.state = DemoReadState::Reading {
            request: request.clone(),
            plan,
            next,
        };
        DemoReadEvent::ReadNext {
            path: candidate.path,
        }
    }

    /// Begin an open (`openDemoResource` start): plan the candidates
    /// and emit the first read (plus the unsupported-protocol print).
    pub fn begin(&mut self, request: DemoRequest) -> Result<DemoReadEvent, String> {
        self.prints.clear();
        let plan = crate::demo_playback::plan_demo_resource(&request.name, request.family)?;
        if let Some(protocol) = plan.unsupported_protocol {
            self.prints
                .push(format!("Protocol {protocol} not supported for demos\n"));
        }
        Ok(self.candidate_event(&request, plan, 0))
    }

    /// Feed the result of the pending read (`None` = file missing).
    pub fn feed(&mut self, bytes: Option<Vec<u8>>) -> DemoReadEvent {
        let DemoReadState::Reading { request, plan, next } = std::mem::replace(
            &mut self.state,
            DemoReadState::Idle,
        ) else {
            self.state = DemoReadState::Done;
            return DemoReadEvent::Failed("Demo read without a pending candidate".to_string());
        };
        let candidate = plan.candidates[next].clone();
        match bytes {
            Some(bytes) => {
                self.state = DemoReadState::Done;
                let resource = match request.family {
                    DemoFamily::Q1 => DemoResource::Q1 {
                        path: candidate.path,
                        bytes,
                    },
                    DemoFamily::Qw => DemoResource::Qw {
                        path: candidate.path,
                        bytes,
                    },
                    DemoFamily::Q2 => DemoResource::Q2 {
                        path: candidate.path,
                        bytes,
                    },
                    DemoFamily::Q3 => {
                        let protocol = candidate.protocol.unwrap_or(0);
                        if !(66..=68).contains(&protocol) {
                            return DemoReadEvent::Failed(
                                "Invalid Quake III demo protocol selection".to_string(),
                            );
                        }
                        DemoResource::Q3 {
                            path: candidate.path,
                            bytes,
                            protocol,
                        }
                    }
                };
                DemoReadEvent::Resolved(resource)
            }
            None => {
                // TS prints `Not found:` on each Q3 miss except a
                // supported-suffix single candidate (silent until the
                // final error); non-Q3 misses throw without printing.
                let silent = request.family == DemoFamily::Q3
                    && plan.candidates.len() == 1
                    && plan.unsupported_protocol.is_none();
                if request.family == DemoFamily::Q3 && !silent {
                    self.prints.push(format!("Not found: {}\n", candidate.path));
                }
                self.candidate_event(&request, plan, next + 1)
            }
        }
    }
}

impl Default for DemoReadMachine {
    fn default() -> Self {
        Self::new()
    }
}

/// Drive the machine to completion with a synchronous `read` closure
/// (`(path: string) => Promise<Uint8Array | undefined>` in TS) and a
/// `print` sink. Resolves exactly like `openDemoResource`.
pub fn open_demo_resource_sync(
    request: DemoRequest,
    read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    print: &mut dyn FnMut(&str),
) -> Result<DemoResource, String> {
    let mut machine = DemoReadMachine::new();
    let mut event = machine.begin(request)?;
    loop {
        match event {
            DemoReadEvent::ReadNext { path } => {
                let bytes = read(&path);
                event = machine.feed(bytes);
            }
            DemoReadEvent::Resolved(resource) => {
                for line in machine.take_prints() {
                    print(&line);
                }
                return Ok(resource);
            }
            DemoReadEvent::Failed(message) => {
                for line in machine.take_prints() {
                    print(&line);
                }
                return Err(message);
            }
        }
    }
}
