// Registered in crates/quake-app/src/lib.rs as `pub mod app_startup_config;`.
// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup script ordering live layer.
//! Port of `src/app/bootstrap/startup-config.ts`: `startupScripts`
//! per dialect, script-depth walking, the `StartupConfig` live
//! machine (`ownsSource`, `restrictSharedConfiguration`,
//! `readScript`, `onScriptComplete`, `executeFrame`/`advanceFrame`
//! with the dedicated-QuakeWorld pre-apply, Q3 safe-mode skip, and
//! cached failure), and `createStartupScriptReader` root selection.
//! The kernels (`startup_scripts`, `StartupStages`) stay for hosts
//! without live owners; [`StartupConfig`] is the live port.
//!
//! Two host adaptations: TS reads and frame drains are async, here
//! they are synchronous (`std::fs` / [`CommandBuffer::execute_pending`]),
//! and the Rust contracts `CommandOrigin::Script` has no caller edge,
//! so depth-sensitive paths run over the chain-carrying
//! [`StartupOrigin`] (same seam as `ConsoleOrigin` in
//! `app_config_scripts`).

use quake_content::paths::find_content_path;
use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::{ClientId, SeatId, SessionId};
use quake_core::command_buffer::CommandBuffer;

/// `StartupScriptScope` in TS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupScriptScope {
    Mounted,
    User,
    BaseLoose,
    GameLoose,
    Loose,
    Seat,
}

/// One startup script entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupScript {
    pub name: String,
    pub scope: StartupScriptScope,
}

impl StartupScriptScope {
    /// TS label (`"mounted" | "user" | "base-loose" | ...`).
    pub fn as_str(self) -> &'static str {
        match self {
            StartupScriptScope::Mounted => "mounted",
            StartupScriptScope::User => "user",
            StartupScriptScope::BaseLoose => "base-loose",
            StartupScriptScope::GameLoose => "game-loose",
            StartupScriptScope::Loose => "loose",
            StartupScriptScope::Seat => "seat",
        }
    }
}

/// Command dialects that order startup scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupDialect {
    Q1Netquake,
    Q1Quakeworld,
    Q3,
    Q2Classic,
    Q2Rerelease,
}

impl StartupDialect {
    /// TS label (`CommandDialect` in `contracts/common.ts`).
    pub fn label(self) -> &'static str {
        match self {
            StartupDialect::Q1Netquake => "q1-netquake",
            StartupDialect::Q1Quakeworld => "q1-quakeworld",
            StartupDialect::Q3 => "q3",
            StartupDialect::Q2Classic => "q2-classic",
            StartupDialect::Q2Rerelease => "q2-rerelease",
        }
    }

    /// Contracts dialect for this startup dialect.
    pub fn to_command_dialect(self) -> CommandDialect {
        match self {
            StartupDialect::Q1Netquake => CommandDialect::Q1Netquake,
            StartupDialect::Q1Quakeworld => CommandDialect::Q1Quakeworld,
            StartupDialect::Q3 => CommandDialect::Q3,
            StartupDialect::Q2Classic => CommandDialect::Q2Classic,
            StartupDialect::Q2Rerelease => CommandDialect::Q2Rerelease,
        }
    }

    /// Startup dialect for a contracts dialect.
    pub fn from_command_dialect(dialect: CommandDialect) -> Self {
        match dialect {
            CommandDialect::Q1Netquake => StartupDialect::Q1Netquake,
            CommandDialect::Q1Quakeworld => StartupDialect::Q1Quakeworld,
            CommandDialect::Q3 => StartupDialect::Q3,
            CommandDialect::Q2Classic => StartupDialect::Q2Classic,
            CommandDialect::Q2Rerelease => StartupDialect::Q2Rerelease,
        }
    }
}

impl From<CommandDialect> for StartupDialect {
    fn from(dialect: CommandDialect) -> Self {
        StartupDialect::from_command_dialect(dialect)
    }
}

/// Startup scope (`StartupConfigOptions.scope` in TS, default source).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartupScope {
    #[default]
    Source,
    Seat,
}

/// `startupScripts` in TS (non-dedicated branch).
pub fn startup_scripts(dialect: StartupDialect, has_mod: bool) -> Vec<StartupScript> {
    match dialect {
        StartupDialect::Q1Netquake | StartupDialect::Q1Quakeworld => vec![StartupScript {
            name: "quake.rc".to_string(),
            scope: StartupScriptScope::Mounted,
        }],
        StartupDialect::Q3 => vec![
            StartupScript {
                name: "default.cfg".to_string(),
                scope: StartupScriptScope::Mounted,
            },
            StartupScript {
                name: "q3config.cfg".to_string(),
                scope: StartupScriptScope::User,
            },
            StartupScript {
                name: "autoexec.cfg".to_string(),
                scope: StartupScriptScope::User,
            },
        ],
        StartupDialect::Q2Rerelease => {
            let mut scripts = vec![
                StartupScript {
                    name: "default.cfg".to_string(),
                    scope: StartupScriptScope::Mounted,
                },
                StartupScript {
                    name: "config.cfg".to_string(),
                    scope: StartupScriptScope::Loose,
                },
            ];
            if has_mod {
                scripts.push(StartupScript {
                    name: "autoexec.cfg".to_string(),
                    scope: StartupScriptScope::BaseLoose,
                });
            }
            scripts.push(StartupScript {
                name: "autoexec.cfg".to_string(),
                scope: StartupScriptScope::GameLoose,
            });
            scripts.push(StartupScript {
                name: "postexec.cfg".to_string(),
                scope: StartupScriptScope::Loose,
            });
            scripts
        }
        StartupDialect::Q2Classic => vec![
            StartupScript {
                name: "default.cfg".to_string(),
                scope: StartupScriptScope::Mounted,
            },
            StartupScript {
                name: "config.cfg".to_string(),
                scope: StartupScriptScope::User,
            },
            StartupScript {
                name: "autoexec.cfg".to_string(),
                scope: StartupScriptScope::GameLoose,
            },
        ],
    }
}

/// Dedicated QuakeWorld servers only run `server.cfg`.
pub fn startup_scripts_dedicated(
    dedicated_quakeworld: bool,
    dialect: StartupDialect,
    has_mod: bool,
) -> Vec<StartupScript> {
    if dedicated_quakeworld {
        vec![StartupScript {
            name: "server.cfg".to_string(),
            scope: StartupScriptScope::User,
        }]
    } else {
        startup_scripts(dialect, has_mod)
    }
}

/// Seat-scope scripts (`scope: "seat"` branch in TS).
pub fn seat_startup_scripts(dialect: StartupDialect) -> Vec<StartupScript> {
    vec![
        StartupScript {
            name: if dialect == StartupDialect::Q3 {
                "q3config.cfg".to_string()
            } else {
                "config.cfg".to_string()
            },
            scope: StartupScriptScope::Seat,
        },
        StartupScript {
            name: "autoexec.cfg".to_string(),
            scope: StartupScriptScope::Seat,
        },
    ]
}

/// Depth of nested script origins (caller chain length).
pub fn script_depth(chain: &[bool]) -> usize {
    chain.iter().filter(|nested| **nested).count()
}

/// Direct-read scope: active script names resolve to their own scope,
/// otherwise the reader falls back to user/seat/mounted.
pub fn read_script_scope(
    active_name: Option<&str>,
    requested: &str,
    depth: usize,
    caller_depth: usize,
    q1_child: bool,
) -> StartupScriptScope {
    if let Some(active) = active_name {
        if depth == caller_depth && requested == active {
            return match active {
                "default.cfg" | "quake.rc" => StartupScriptScope::Mounted,
                "config.cfg" | "q3config.cfg" | "autoexec.cfg" if active == "autoexec.cfg" => {
                    StartupScriptScope::User
                }
                _ => StartupScriptScope::User,
            };
        }
    }
    if q1_child && requested == "default.cfg" {
        return StartupScriptScope::Mounted;
    }
    StartupScriptScope::User
}

/// Loose-root order for a scope (game roots precede base roots).
pub fn loose_root_order(scope: StartupScriptScope) -> &'static str {
    match scope {
        StartupScriptScope::BaseLoose => "base",
        StartupScriptScope::GameLoose => "game",
        StartupScriptScope::Loose => "game-then-base",
        _ => "none",
    }
}

/// `StartupConfig` stage flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupStages {
    pub defaults_applied: bool,
    pub archive_applied: bool,
    pub completed: bool,
    pub has_failure: bool,
}

impl StartupStages {
    pub fn new(seat_scope: bool) -> Self {
        Self {
            defaults_applied: seat_scope,
            archive_applied: false,
            completed: false,
            has_failure: false,
        }
    }

    /// Q3 safe mode skips `q3config.cfg` (marks the archive stage
    /// applied without running it, as in TS `advanceFrame`).
    pub fn skip_script(safe_mode: bool, dialect: StartupDialect, name: &str) -> bool {
        safe_mode && dialect == StartupDialect::Q3 && name == "q3config.cfg"
    }

    /// Script completion stages: defaults on `default.cfg`, archive on
    /// `config.cfg`/`q3config.cfg`, launch options at completion.
    pub fn on_script_complete(&mut self, name: &str, direct: bool) -> Vec<&'static str> {
        let mut fired = Vec::new();
        if name == "default.cfg" && !self.defaults_applied {
            self.defaults_applied = true;
            fired.push("defaults");
        }
        if (name == "config.cfg" || name == "q3config.cfg") && !self.archive_applied {
            self.archive_applied = true;
            fired.push("archive");
        }
        if direct {
            fired.push("script-done");
        }
        fired
    }

    pub fn ready_to_complete(&self) -> bool {
        self.defaults_applied && self.archive_applied
    }
}

/// Chain-carrying command origin (`CommandOrigin` in TS
/// `contracts/common.ts`). `Script` nests its caller exactly as TS;
/// the Rust contracts origin drops that edge, so hosts that retain
/// the chain pass it through this type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupOrigin {
    LocalConsole,
    ServerConsole,
    LocalSeat {
        seat: SeatId,
        client: ClientId,
    },
    RemoteClient {
        client: ClientId,
    },
    Script {
        name: String,
        caller: Box<StartupOrigin>,
    },
}

impl StartupOrigin {
    /// Script origin wrapping `caller` (`{ kind: "script", name, caller }`).
    pub fn script(name: &str, caller: StartupOrigin) -> Self {
        StartupOrigin::Script {
            name: name.to_string(),
            caller: Box::new(caller),
        }
    }

    /// Base origin under any script chain (`while (origin.kind ===
    /// "script") origin = origin.caller` in TS).
    pub fn base(&self) -> &StartupOrigin {
        let mut origin = self;
        while let StartupOrigin::Script { caller, .. } = origin {
            origin = caller;
        }
        origin
    }

    /// Nested script count (`scriptDepth` in TS).
    pub fn script_depth(&self) -> usize {
        let mut depth = 0;
        let mut origin = self;
        while let StartupOrigin::Script { caller, .. } = origin {
            depth += 1;
            origin = caller;
        }
        depth
    }

    /// Script name when this origin is a script frame.
    pub fn script_name(&self) -> Option<&str> {
        match self {
            StartupOrigin::Script { name, .. } => Some(name),
            _ => None,
        }
    }

    /// Caller origin when this origin is a script frame.
    pub fn caller(&self) -> Option<&StartupOrigin> {
        match self {
            StartupOrigin::Script { caller, .. } => Some(caller),
            _ => None,
        }
    }

    /// Invoking seat index when the base origin is a local seat.
    pub fn seat_index(&self) -> Option<u32> {
        match self.base() {
            StartupOrigin::LocalSeat { seat, .. } => Some(seat.index()),
            _ => None,
        }
    }

    /// Best-effort lift of a contracts origin. The contracts
    /// `Script` carries no caller, so it wraps a local-console base;
    /// depth-sensitive hosts should build [`StartupOrigin`] directly.
    pub fn from_contract(origin: &CommandOrigin) -> Self {
        match origin {
            CommandOrigin::LocalConsole => StartupOrigin::LocalConsole,
            CommandOrigin::ServerConsole => StartupOrigin::ServerConsole,
            CommandOrigin::LocalSeat { seat, client } => StartupOrigin::LocalSeat {
                seat: seat.clone(),
                client: client.clone(),
            },
            CommandOrigin::RemoteClient { client } => StartupOrigin::RemoteClient {
                client: client.clone(),
            },
            CommandOrigin::Script { name } => {
                StartupOrigin::script(name, StartupOrigin::LocalConsole)
            }
        }
    }
}

/// Nested script count (`scriptDepth` in TS).
pub fn script_depth_of(origin: &StartupOrigin) -> usize {
    origin.script_depth()
}

/// Command context for startup (`CommandContext` in TS: session plus
/// origin; `producer` is provenance and not carried here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupContext {
    pub session: SessionId,
    pub origin: StartupOrigin,
}

impl StartupContext {
    pub fn new(session: SessionId, origin: StartupOrigin) -> Self {
        Self { session, origin }
    }

    /// Context inside `name` (`copyContext(caller, { kind: "script", ... })`).
    pub fn with_script(&self, name: &str) -> Self {
        Self {
            session: self.session.clone(),
            origin: StartupOrigin::script(name, self.origin.clone()),
        }
    }

    /// Lift a contracts context (see [`StartupOrigin::from_contract`]).
    pub fn from_contract(context: &CommandContext) -> Self {
        Self {
            session: context.session.clone(),
            origin: StartupOrigin::from_contract(&context.origin),
        }
    }
}

/// Script completion result (`ScriptCompletion["result"]` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupCompletionKind {
    Completed,
    Missing,
    Failed(String),
}

/// One script completion (`ScriptCompletion` in TS
/// `core/commands/index.ts`): `source` is the script frame over the
/// caller context, as `scriptCompletion` builds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupScriptCompletion {
    pub name: String,
    pub source: StartupContext,
    pub result: StartupCompletionKind,
}

impl StartupScriptCompletion {
    pub fn new(name: &str, source: StartupContext, result: StartupCompletionKind) -> Self {
        Self {
            name: name.to_string(),
            source,
            result,
        }
    }

    /// Completion as the command buffer reports it: the source
    /// context is `caller` wrapped in the script frame for `name`.
    pub fn for_caller(name: &str, caller: &StartupContext, result: StartupCompletionKind) -> Self {
        Self::new(name, caller.with_script(name), result)
    }
}

/// Scoped script read (`StartupConfigOptions["read"]` in TS). `Err`
/// is the rejected promise (path/IO failure); `Ok(None)` is a miss.
pub type StartupReadFn =
    Box<dyn FnMut(&str, &StartupContext, StartupScriptScope) -> Result<Option<String>, String>>;

/// Stage callback (`applySelectedDefaults` / `applyArchive` /
/// `applyLaunchOptions` / `replayStartupVariables` in TS).
pub type StartupStageFn = Box<dyn FnMut()>;

/// Options for [`StartupConfig`] (`StartupConfigOptions` in TS).
pub struct StartupConfigOptions {
    pub dialect: StartupDialect,
    pub context: StartupContext,
    pub has_mod: bool,
    /// Default [`StartupScope::Source`].
    pub scope: StartupScope,
    /// Default `false` (`safeMode` in TS).
    pub safe_mode: bool,
    pub read: StartupReadFn,
    pub apply_selected_defaults: StartupStageFn,
    pub apply_archive: StartupStageFn,
    pub apply_launch_options: StartupStageFn,
    pub replay_startup_variables: Option<StartupStageFn>,
}

impl StartupConfigOptions {
    /// Source-scope options with safe mode off and no replay hook;
    /// set the remaining fields on the returned value as needed.
    pub fn new(
        dialect: StartupDialect,
        context: StartupContext,
        has_mod: bool,
        read: StartupReadFn,
        apply_selected_defaults: StartupStageFn,
        apply_archive: StartupStageFn,
        apply_launch_options: StartupStageFn,
    ) -> Self {
        Self {
            dialect,
            context,
            has_mod,
            scope: StartupScope::Source,
            safe_mode: false,
            read,
            apply_selected_defaults,
            apply_archive,
            apply_launch_options,
            replay_startup_variables: None,
        }
    }
}

/// Command seam for one startup frame (`Pick<CommandBuffer, "append" |
/// "executeScriptsAsync">` in TS). The Rust drain is synchronous, so
/// `after_dispatch` runs once per drain in the [`CommandBuffer`]
/// impl instead of between dispatches; `should_continue` is still
/// consulted by [`StartupConfig::execute_frame`] after each drain.
pub trait StartupCommands {
    /// Queue `text` under `context` (`append` in TS).
    fn append(&mut self, text: &str, context: &StartupContext);
    /// Drain queued scripts (`executeScriptsAsync` in TS).
    fn execute_scripts(
        &mut self,
        after_dispatch: &mut dyn FnMut(),
        should_continue: Option<&dyn Fn() -> bool>,
    ) -> Result<(), String>;
}

impl StartupCommands for CommandBuffer {
    fn append(&mut self, text: &str, _context: &StartupContext) {
        // The Rust buffer keeps no per-chunk context; text only.
        CommandBuffer::append(self, text);
    }

    fn execute_scripts(
        &mut self,
        after_dispatch: &mut dyn FnMut(),
        _should_continue: Option<&dyn Fn() -> bool>,
    ) -> Result<(), String> {
        self.execute_pending()?;
        after_dispatch();
        Ok(())
    }
}

/// Owns initial script ordering; the application supplies live owners
/// and scoped file reads (`StartupConfig` in TS).
pub struct StartupConfig {
    options: StartupConfigOptions,
    scripts: Vec<StartupScript>,
    caller_depth: usize,
    index: usize,
    active: Option<StartupScript>,
    completed: bool,
    failure: Option<String>,
    dedicated_quakeworld: bool,
    defaults_applied: bool,
    archive_applied: bool,
}

impl StartupConfig {
    pub fn new(options: StartupConfigOptions) -> Self {
        let dedicated_quakeworld = options.dialect == StartupDialect::Q1Quakeworld
            && matches!(options.context.origin.base(), StartupOrigin::ServerConsole);
        let scripts = if options.scope == StartupScope::Seat {
            seat_startup_scripts(options.dialect)
        } else {
            startup_scripts_dedicated(dedicated_quakeworld, options.dialect, options.has_mod)
        };
        let caller_depth = options.context.origin.script_depth();
        Self {
            defaults_applied: options.scope == StartupScope::Seat,
            options,
            scripts,
            caller_depth,
            index: 0,
            active: None,
            completed: false,
            failure: None,
            dedicated_quakeworld,
            archive_applied: false,
        }
    }

    /// Ordered startup scripts for this config.
    pub fn scripts(&self) -> &[StartupScript] {
        &self.scripts
    }

    /// Script currently executing, if any.
    pub fn active(&self) -> Option<&StartupScript> {
        self.active.as_ref()
    }

    /// Caller script depth captured at construction.
    pub fn caller_depth(&self) -> usize {
        self.caller_depth
    }

    /// Whether this is a dedicated QuakeWorld server console.
    pub fn dedicated_quakeworld(&self) -> bool {
        self.dedicated_quakeworld
    }

    pub fn defaults_applied(&self) -> bool {
        self.defaults_applied
    }

    pub fn archive_applied(&self) -> bool {
        self.archive_applied
    }

    /// Whether every script drained and launch options ran.
    pub fn completed(&self) -> bool {
        self.completed
    }

    /// Cached frame failure (`failure` in TS), if any.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn dialect(&self) -> StartupDialect {
        self.options.dialect
    }

    pub fn scope(&self) -> StartupScope {
        self.options.scope
    }

    /// Caller context this config appends under.
    pub fn context(&self) -> &StartupContext {
        &self.options.context
    }

    /// Stage snapshot for kernel hosts ([`StartupStages`]).
    pub fn stages(&self) -> StartupStages {
        StartupStages {
            defaults_applied: self.defaults_applied,
            archive_applied: self.archive_applied,
            completed: self.completed,
            has_failure: self.failure.is_some(),
        }
    }

    /// Whether `source` runs inside the active startup script
    /// (`ownsSource` in TS): same session, script root one frame
    /// below the caller naming the active script, matching caller
    /// chain, and equal base origin (seat/client identity included).
    pub fn owns_source(&self, source: &StartupContext) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        if source.session != self.options.context.session {
            return false;
        }
        let mut root = &source.origin;
        let mut depth = root.script_depth();
        while matches!(root, StartupOrigin::Script { .. }) && depth > self.caller_depth + 1 {
            let Some(caller) = root.caller() else {
                return false;
            };
            root = caller;
            depth -= 1;
        }
        let StartupOrigin::Script {
            name: root_name,
            caller: root_caller,
        } = root
        else {
            return false;
        };
        if depth != self.caller_depth + 1 || *root_name != active.name {
            return false;
        }
        let mut caller: &StartupOrigin = root_caller;
        let mut expected: &StartupOrigin = &self.options.context.origin;
        while let (
            StartupOrigin::Script {
                name: caller_name,
                caller: caller_next,
            },
            StartupOrigin::Script {
                name: expected_name,
                caller: expected_next,
            },
        ) = (caller, expected)
        {
            if caller_name != expected_name {
                return false;
            }
            caller = caller_next;
            expected = expected_next;
        }
        match caller {
            StartupOrigin::LocalConsole => matches!(expected, StartupOrigin::LocalConsole),
            StartupOrigin::ServerConsole => matches!(expected, StartupOrigin::ServerConsole),
            StartupOrigin::LocalSeat { seat, client } => match expected {
                StartupOrigin::LocalSeat {
                    seat: expected_seat,
                    client: expected_client,
                } => seat.equals(expected_seat) && client == expected_client,
                _ => false,
            },
            StartupOrigin::RemoteClient { client } => match expected {
                StartupOrigin::RemoteClient {
                    client: expected_client,
                } => client == expected_client,
                _ => false,
            },
            StartupOrigin::Script { .. } => false,
        }
    }

    /// Seat-scope saved-config gate (`restrictSharedConfiguration`).
    pub fn restrict_shared_configuration(&self) -> bool {
        self.options.scope == StartupScope::Seat
            && matches!(
                self.active.as_ref().map(|script| script.name.as_str()),
                Some("config.cfg" | "q3config.cfg")
            )
    }

    /// Scope a script read resolves under (the scope argument of
    /// `readScript` in TS): the active script's own scope on a
    /// direct read, mounted for `quake.rc`'s `default.cfg` child,
    /// otherwise seat (seat scope) or user.
    pub fn read_script_scope_for(&self, name: &str, source: &StartupContext) -> StartupScriptScope {
        let depth = source.origin.script_depth();
        let active = self.active.as_ref();
        let direct = active.is_some_and(|script| depth == self.caller_depth && name == script.name);
        let q1_default = active.is_some_and(|script| script.name == "quake.rc")
            && depth == self.caller_depth + 1
            && source.origin.script_name() == Some("quake.rc")
            && name == "default.cfg";
        if direct {
            // `direct` implies an active script.
            active
                .map(|script| script.scope)
                .unwrap_or(StartupScriptScope::User)
        } else if q1_default {
            StartupScriptScope::Mounted
        } else if self.options.scope == StartupScope::Seat {
            StartupScriptScope::Seat
        } else {
            StartupScriptScope::User
        }
    }

    /// Read a script through the scoped reader (`readScript` in TS).
    pub fn read_script(
        &mut self,
        name: &str,
        source: &StartupContext,
    ) -> Result<Option<String>, String> {
        let scope = self.read_script_scope_for(name, source);
        (self.options.read)(name, source, scope)
    }

    /// Script completion handler (`onScriptComplete` in TS). A
    /// failed result faults even off the direct path; other
    /// completions act only on the direct script or a `quake.rc`
    /// child. Defaults fire on `default.cfg`, the archive on
    /// `config.cfg`/`q3config.cfg`, and startup variables replay on
    /// Q3 `autoexec.cfg` / Q2 `config.cfg` (direct only). Only a
    /// direct completion clears the active script.
    pub fn on_script_complete(&mut self, event: &StartupScriptCompletion) -> Result<(), String> {
        let Some(active_name) = self.active.as_ref().map(|script| script.name.clone()) else {
            return Ok(());
        };
        let origin = &event.source.origin;
        let depth = origin.script_depth();
        let direct = depth == self.caller_depth + 1 && event.name == active_name;
        let q1_child = active_name == "quake.rc"
            && depth == self.caller_depth + 2
            && origin.script_name().is_some()
            && origin.caller().and_then(|caller| caller.script_name()) == Some("quake.rc");
        if let StartupCompletionKind::Failed(error) = &event.result {
            return Err(error.clone());
        }
        if !direct && !q1_child {
            return Ok(());
        }
        if event.name == "default.cfg" && !self.defaults_applied {
            self.defaults_applied = true;
            (self.options.apply_selected_defaults)();
        }
        if (event.name == "config.cfg" || event.name == "q3config.cfg") && !self.archive_applied {
            self.archive_applied = true;
            (self.options.apply_archive)();
        }
        let replay =
            (self.options.dialect == StartupDialect::Q3 && direct && event.name == "autoexec.cfg")
                || (matches!(
                    self.options.dialect,
                    StartupDialect::Q2Classic | StartupDialect::Q2Rerelease
                ) && direct
                    && event.name == "config.cfg");
        if replay {
            if let Some(replay_startup_variables) = &mut self.options.replay_startup_variables {
                replay_startup_variables();
            }
        }
        if direct {
            self.active = None;
        }
        Ok(())
    }

    /// Use an exclusively owned startup buffer (`executeFrame` in
    /// TS). `Ok(false)` means a native wait left work for another
    /// frame; a failure is cached and rethrown by later calls.
    pub fn execute_frame(
        &mut self,
        commands: &mut dyn StartupCommands,
        after_dispatch: &mut dyn FnMut(),
        should_continue: Option<&dyn Fn() -> bool>,
    ) -> Result<bool, String> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        match self.advance_frame(commands, after_dispatch, should_continue) {
            Ok(done) => Ok(done),
            Err(error) => {
                self.failure = Some(error.clone());
                Err(error)
            }
        }
    }

    fn advance_frame(
        &mut self,
        commands: &mut dyn StartupCommands,
        after_dispatch: &mut dyn FnMut(),
        should_continue: Option<&dyn Fn() -> bool>,
    ) -> Result<bool, String> {
        if self.completed {
            return Ok(true);
        }
        if self.dedicated_quakeworld && !self.archive_applied {
            self.defaults_applied = true;
            (self.options.apply_selected_defaults)();
            self.archive_applied = true;
            (self.options.apply_archive)();
        }
        loop {
            if self.active.is_none() {
                let Some(script) = self.scripts.get(self.index).cloned() else {
                    if !self.defaults_applied || !self.archive_applied {
                        return Err(
                            "Startup script did not reach default and archived configuration stages"
                                .to_string(),
                        );
                    }
                    self.completed = true;
                    (self.options.apply_launch_options)();
                    return Ok(true);
                };
                self.index += 1;
                if self.options.dialect == StartupDialect::Q3
                    && self.options.safe_mode
                    && script.name == "q3config.cfg"
                {
                    self.archive_applied = true;
                    continue;
                }
                let text = format!("exec {}\n", script.name);
                self.active = Some(script);
                commands.append(&text, &self.options.context);
            }
            commands.execute_scripts(after_dispatch, should_continue)?;
            if self.active.is_some() || should_continue.is_some_and(|check| !check()) {
                return Ok(false);
            }
        }
    }
}

/// Ordered loose roots for a scope (the `roots` selection in TS
/// `createStartupScriptReader`): base only, game only, or game
/// then base for loose; empty for non-loose scopes.
pub fn loose_roots(
    scope: StartupScriptScope,
    base_loose_roots: &[String],
    game_loose_roots: &[String],
) -> Vec<String> {
    match scope {
        StartupScriptScope::BaseLoose => base_loose_roots.to_vec(),
        StartupScriptScope::GameLoose => game_loose_roots.to_vec(),
        StartupScriptScope::Loose => {
            let mut roots = game_loose_roots.to_vec();
            roots.extend(base_loose_roots.iter().cloned());
            roots
        }
        _ => Vec::new(),
    }
}

/// Seat settings-relative script path (`settings/seat-<index>/<name>`).
pub fn seat_script_path(seat_index: u32, name: &str) -> String {
    format!("settings/seat-{seat_index}/{name}")
}

/// Latin1 text for bytes (`Buffer.toString("latin1")` in TS).
fn latin1_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| byte as char).collect()
}

fn read_latin1_file(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    Ok(latin1_string(&bytes))
}

/// Mounted-bytes read (`StartupScriptReaderOptions.mounted` in TS).
pub type StartupMountedFn = Box<dyn FnMut(&str) -> Option<Vec<u8>>>;

/// User-script read (`StartupScriptReaderOptions.user` in TS).
pub type StartupUserFn = Box<dyn FnMut(&str, &StartupContext) -> Option<String>>;

/// Reader roots and seams (`StartupScriptReaderOptions` in TS).
/// Root arrays are already ordered by the selected content owner,
/// highest priority first.
pub struct StartupScriptReaderOptions {
    pub mounted: StartupMountedFn,
    pub user: StartupUserFn,
    pub base_loose_roots: Vec<String>,
    pub game_loose_roots: Vec<String>,
    pub seat_root: Option<String>,
}

/// Build the scoped startup script reader
/// (`createStartupScriptReader` in TS): seat reads resolve under
/// `settings/seat-<index>/` for local-seat bases only, user reads
/// pass through, mounted bytes decode as latin1, and loose reads
/// scan their roots in order. Path/IO failures propagate.
pub fn create_startup_script_reader(mut options: StartupScriptReaderOptions) -> StartupReadFn {
    Box::new(move |name, source, scope| {
        if scope == StartupScriptScope::Seat {
            let Some(seat_index) = source.origin.seat_index() else {
                return Ok(None);
            };
            let Some(seat_root) = &options.seat_root else {
                return Ok(None);
            };
            let relative = seat_script_path(seat_index, name);
            let Some(path) = find_content_path(seat_root, &relative, true)? else {
                return Ok(None);
            };
            return read_latin1_file(&path).map(Some);
        }
        if scope == StartupScriptScope::User {
            return Ok((options.user)(name, source));
        }
        if scope == StartupScriptScope::Mounted {
            return Ok((options.mounted)(name).map(|bytes| latin1_string(&bytes)));
        }
        for root in loose_roots(scope, &options.base_loose_roots, &options.game_loose_roots) {
            if let Some(path) = find_content_path(&root, name, true)? {
                return read_latin1_file(&path).map(Some);
            }
        }
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_ordering_per_dialect() {
        assert_eq!(startup_scripts(StartupDialect::Q3, false).len(), 3);
        assert_eq!(
            startup_scripts(StartupDialect::Q1Netquake, false)[0].name,
            "quake.rc"
        );
        assert_eq!(startup_scripts(StartupDialect::Q2Rerelease, true).len(), 5);
        assert_eq!(startup_scripts(StartupDialect::Q2Rerelease, false).len(), 4);
        assert_eq!(startup_scripts(StartupDialect::Q2Classic, false).len(), 3);
        assert_eq!(
            startup_scripts_dedicated(true, StartupDialect::Q3, false)[0].name,
            "server.cfg"
        );
        assert_eq!(
            seat_startup_scripts(StartupDialect::Q3)[0].name,
            "q3config.cfg"
        );
        assert_eq!(
            seat_startup_scripts(StartupDialect::Q2Classic)[0].name,
            "config.cfg"
        );
    }

    #[test]
    fn depth_and_scope_resolution() {
        assert_eq!(script_depth(&[true, true, false]), 2);
        assert_eq!(
            read_script_scope(Some("quake.rc"), "quake.rc", 0, 0, false),
            StartupScriptScope::Mounted
        );
        assert_eq!(
            read_script_scope(Some("quake.rc"), "default.cfg", 1, 0, true),
            StartupScriptScope::Mounted
        );
        assert_eq!(
            read_script_scope(None, "autoexec.cfg", 2, 0, false),
            StartupScriptScope::User
        );
        assert_eq!(
            loose_root_order(StartupScriptScope::Loose),
            "game-then-base"
        );
    }

    #[test]
    fn stages_fire_once() {
        let mut stages = StartupStages::new(false);
        assert!(!stages.ready_to_complete());
        let fired = stages.on_script_complete("default.cfg", true);
        assert!(fired.contains(&"defaults"));
        let fired = stages.on_script_complete("q3config.cfg", true);
        assert!(fired.contains(&"archive"));
        assert!(stages.ready_to_complete());
        let fired = stages.on_script_complete("autoexec.cfg", true);
        assert_eq!(fired, vec!["script-done"]);
    }

    #[test]
    fn safe_mode_skip() {
        assert!(StartupStages::skip_script(
            true,
            StartupDialect::Q3,
            "q3config.cfg"
        ));
        assert!(!StartupStages::skip_script(
            false,
            StartupDialect::Q3,
            "q3config.cfg"
        ));
        assert!(!StartupStages::skip_script(
            true,
            StartupDialect::Q3,
            "autoexec.cfg"
        ));
    }
}
