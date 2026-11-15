// SPDX-License-Identifier: GPL-2.0-or-later
//! Bootstrap plan, frame loop and headless application runner.
//! Port of `src/app/bootstrap/application.ts` (`Application`,
//! `openApplication`, frame loop, dedicated recovery) and `src/main.ts`
//! crash-log assembly (`redactArguments`, `redactOutput`,
//! `describeFailure`, `writeCrashLog`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_contracts::mods::{mod_selection_key, ModSelection};
use quake_foundation::BoundedQueue;
use quake_network::q1_discovery::Q1Protocol;

use crate::app_options::{
    parse_application_command, ApplicationCommand, ApplicationOptions, DisplayOverrides, MatchRules,
    NetworkConfig, NetworkTransport, Q2Protocol,
};
use crate::simulation_runtime::{
    create_simulation, SimulationOptions, SourceRuntime, SourceRuntimeKind, SharedSimulation,
};

/// Crash-log size cap (`CRASH_LOG_LIMIT_BYTES` in `src/main.ts`).
pub const CRASH_LOG_LIMIT_BYTES: usize = 1024 * 1024;
/// Crash-log tail cap (32768 chars in `src/main.ts`).
pub const CRASH_LOG_TAIL_CHARS: usize = 32768;
/// Recent-output ring capacity (`new BoundedQueue(256)` in `src/main.ts`).
pub const RECENT_OUTPUT_CAPACITY: usize = 256;

/// Dedicated fault burst limits (`DEDICATED_FAULT_LIMIT` /
/// `DEDICATED_FAULT_WINDOW_MILLISECONDS` in `application.ts`).
pub const DEDICATED_FAULT_LIMIT: usize = 3;
pub const DEDICATED_FAULT_WINDOW_MILLISECONDS: u64 = 60000;

fn is_secret_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["password", "secret", "token", "apikey", "api_key"]
        .iter()
        .any(|token| lower.contains(token))
}

/// `redactArguments` in `src/main.ts`.
pub fn redact_arguments(argv: &[String]) -> Vec<String> {
    argv.iter()
        .enumerate()
        .map(|(index, value)| {
            let previous = if index == 0 { "" } else { &argv[index - 1] };
            if is_secret_name(previous) {
                "<redacted>".to_string()
            } else {
                value.clone()
            }
        })
        .collect()
}

fn redact_line(line: &str) -> String {
    let lower = line.to_lowercase();
    let mut start: Option<usize> = None;
    for token in ["password", "secret", "token", "apikey", "api_key"] {
        let mut search = 0;
        while let Some(rel) = lower[search..].find(token) {
            let pos = search + rel;
            let end = pos + token.len();
            let after_ok = lower[end..].chars().next().map_or(true, |ch| !ch.is_alphanumeric() && ch != '_');
            let before_ok = pos == 0 || {
                let before = &lower[..pos];
                ["rcon_", "mvd_", "spectator_", "sv_", "cl_"]
                    .iter()
                    .any(|prefix| {
                        before.ends_with(prefix)
                            && (before.len() == prefix.len()
                                || {
                                    let start = before.len() - prefix.len();
                                    let prev = before[..start].chars().last().unwrap();
                                    !prev.is_alphanumeric() && prev != '_'
                                })
                    })
                    || {
                        let prev = before.chars().last().unwrap();
                        !prev.is_alphanumeric() && prev != '_'
                    }
            };
            if after_ok && before_ok {
                if start.is_none() || pos < start.unwrap() {
                    start = Some(pos);
                }
                break;
            }
            search = pos + 1;
            if search >= lower.len() {
                break;
            }
        }
        if search >= lower.len() && start.is_none() {
            continue;
        }
    }
    let Some(name_start) = start else {
        return line.to_string();
    };
    let mut rest = &line[name_start..];
    let name_len = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    rest = &rest[name_len..];
    if let Some(stripped) = rest.strip_prefix('"') {
        rest = stripped;
    }
    rest = rest.trim_start();
    if let Some(stripped) = rest.strip_prefix("is") {
        if stripped.starts_with(|c: char| c.is_whitespace() || c == '=') {
            rest = stripped.trim_start();
        }
    }
    if let Some(stripped) = rest.strip_prefix('=') {
        rest = stripped.trim_start();
    }
    let (masked, tail) = if let Some(quoted) = rest.strip_prefix('"') {
        match quoted.find('"') {
            Some(close) => ("<redacted>", &quoted[close + 1..]),
            None => ("<redacted>", ""),
        }
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        ("<redacted>", &rest[end..])
    };
    let prefix_len = line.len() - rest.len();
    format!("{}{}{}", &line[..prefix_len], masked, tail)
}

/// `redactOutput` in `src/main.ts`.
pub fn redact_output(text: &str) -> String {
    text.split('\n')
        .map(redact_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `describeFailure` in `src/main.ts` (message + aggregate flattening).
pub fn describe_failure(message: &str) -> String {
    message.to_string()
}

/// `describeFailure` for `AggregateError` equivalents: chain causes.
pub fn describe_failure_aggregate(failures: &[String]) -> String {
    failures
        .iter()
        .map(|failure| format!("[aggregated] {failure}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Recent-output tail with redaction and 32768-char cap.
pub fn crash_log_tail(recent: &BoundedQueue<String>) -> String {
    let mut tail = String::new();
    recent.for_each(|chunk, _| {
        tail.push_str(chunk);
    });
    if tail.chars().count() > CRASH_LOG_TAIL_CHARS {
        tail = tail
            .chars()
            .rev()
            .take(CRASH_LOG_TAIL_CHARS)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
    }
    redact_output(&tail)
}

/// Pure crash-entry formatting (matches TS `writeCrashLog` body).
pub fn format_crash_entry(
    version: &str,
    timestamp_iso: &str,
    entry: &str,
    argv: &[String],
    failure: &str,
    tail: &str,
) -> String {
    format!(
        "\n=== Quake Anthology {version} crash {timestamp_iso} entry={entry} argv={}\n{failure}\n--- recent output ---\n{tail}\n",
        serde_json::to_string(&redact_arguments(argv)).unwrap_or_else(|_| "\"<redacted>\"".to_string())
    )
}

/// `writeCrashLog` in `src/main.ts`: appends to `crash.log`, rotating once.
pub fn write_crash_log(
    directory: &Path,
    version: &str,
    timestamp_iso: &str,
    entry: &str,
    argv: &[String],
    failure: &str,
    recent: &BoundedQueue<String>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("crash log directory: {error}"))?;
    let path = directory.join("crash.log");
    if let Ok(metadata) = std::fs::metadata(&path) {
        if metadata.len() > CRASH_LOG_LIMIT_BYTES as u64 {
            let rotated = directory.join("crash.log.1");
            std::fs::rename(&path, &rotated)
                .map_err(|error| format!("crash log rotate: {error}"))?;
        }
    }
    let tail = crash_log_tail(recent);
    let body = format_crash_entry(version, timestamp_iso, entry, argv, failure, &tail);
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("crash log open: {error}"))?;
    file.write_all(body.as_bytes())
        .map_err(|error| format!("crash log write: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

fn now_milliseconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn runtime_for_product(product: &str) -> (SourceRuntimeKind, String) {
    let edition = if product.contains("rerelease") {
        "rerelease".to_string()
    } else {
        "classic".to_string()
    };
    let kind = if product.starts_with("q2-") || product == "q2-classic-baseq2" {
        SourceRuntimeKind::Q2
    } else if product.starts_with("q3-") {
        SourceRuntimeKind::Q3
    } else {
        SourceRuntimeKind::Q1
    };
    (kind, edition)
}

/// Bind host/port recorded for a server network config (`--bind` is folded
/// into `NetworkConfig` as `host`; there is no separate bind field on
/// `ApplicationOptions`). `None` for offline and client configs.
fn network_bind_of(network: &NetworkConfig) -> Option<(&str, i64)> {
    match network {
        NetworkConfig::NativeServer { host, port }
        | NetworkConfig::Q2Server { host, port }
        | NetworkConfig::UnifiedServer { host, port } => Some((host.as_str(), *port)),
        _ => None,
    }
}

/// `--q2-protocol` / `--q1-protocol` source-family gates
/// (`application.ts`: "requires a Quake II/ I source game").
fn validate_protocol_gates(options: &ApplicationOptions) -> Result<(), String> {
    let (kind, _) = runtime_for_product(&options.product);
    if options.q2_protocol.is_some() && kind != SourceRuntimeKind::Q2 {
        return Err("--q2-protocol requires a Quake II source game".to_string());
    }
    if options.q1_protocol.is_some() && kind != SourceRuntimeKind::Q1 {
        return Err("--q1-protocol requires a Quake I source game".to_string());
    }
    if options.q1_protocol.is_some() && options.product == "q1-quakeworld" {
        return Err("--q1-protocol selects NetQuake; QuakeWorld uses native protocol 28".to_string());
    }
    Ok(())
}

/// Mod selections are validated even when constructed programmatically
/// (CLI parsing already validates via `read_mod_selection`/`readModSelection`).
fn validate_mods(options: &ApplicationOptions) -> Result<(), String> {
    for selection in &options.mods {
        mod_selection_key(selection)?;
    }
    Ok(())
}

/// Recorded bind for server configs must be bindable: non-empty host and a
/// port in `0..=65535` (CLI parsing already bounds the port).
fn validate_network_bind(options: &ApplicationOptions) -> Result<(), String> {
    if let Some((host, port)) = network_bind_of(&options.network) {
        if host.is_empty() {
            return Err("Network bind requires a host address".to_string());
        }
        if !(0..=65535).contains(&port) {
            return Err("Network bind port must be between 0 and 65535".to_string());
        }
    }
    Ok(())
}

/// Validates a server-profile JSON text shape (`{ version: 1, overrides:
/// [...] }`) without definition lookup: definition owner checks need the
/// recipe's `serverDefinitionsForSelection` (`application.ts`), which the
/// headless bootstrap does not assemble. Returns the raw text on success.
fn validate_server_profile_text(text: &str) -> Result<(), String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|cause| format!("Server profile is not valid JSON: {cause}"))?;
    let Some(record) = value.as_object() else {
        return Err("Expected a server profile object".to_string());
    };
    if record.get("version").and_then(|value| value.as_i64()) != Some(1) {
        return Err("Unsupported server profile".to_string());
    }
    if !record.get("overrides").is_some_and(|value| value.is_array()) {
        return Err("Unsupported server profile".to_string());
    }
    Ok(())
}

/// Reads the server-profile file named by `server_profile_path`
/// (`application.ts`: `JSON.parse(await Bun.file(path).text())`), falling
/// back to the inline `server_profile` text. Path wins when both are set,
/// matching TS. Returns the raw JSON text for the simulation layer to
/// validate with definitions; definition owner checks stay with the
/// recipe-owned `parse_server_profile`.
fn load_server_profile_text(options: &ApplicationOptions) -> Result<Option<String>, String> {
    if let Some(path) = &options.server_profile_path {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("Server profile {path}: {error}"))?;
        validate_server_profile_text(&text)?;
        return Ok(Some(text));
    }
    if let Some(text) = &options.server_profile {
        validate_server_profile_text(text)?;
        return Ok(Some(text.clone()));
    }
    Ok(None)
}

fn simulation_for_options(options: &ApplicationOptions) -> Result<SharedSimulation, String> {
    if options.network.is_client() {
        return Err(
            "Remote clients require RemoteApplication without a local simulation".to_string(),
        );
    }
    validate_protocol_gates(options)?;
    validate_mods(options)?;
    validate_network_bind(options)?;
    let (kind, edition) = runtime_for_product(&options.product);
    let runtime = SourceRuntime {
        kind,
        product: options.product.clone(),
        edition,
    };
    let max_clients = options.seats.max(1) as usize;
    let simulation_options = SimulationOptions {
        recipe: options.product.clone(),
        map: options.map.clone(),
        mode: options.mode.as_str().to_string(),
        skill: options.skill,
        seed: options.seed,
        max_clients,
        dedicated: options.dedicated,
    };
    let mut simulation = create_simulation(simulation_options, runtime)?;
    let seats = options.seats.max(1);
    for seat in 0..seats {
        let name = if seat == 0 {
            "player".to_string()
        } else {
            format!("seat-{seat}")
        };
        simulation.add_client(name)?;
    }
    Ok(simulation)
}

/// Headless equivalent of `Application` in `application.ts`:
/// owns one authoritative simulation and steps it until the frame limit.
/// Startup commands parsed by `parseApplicationCommand` are queued in
/// `pending_commands` at open (TS: `PreparedStartup.commands` /
/// `requestedCommands` admission); display overrides, network/bind,
/// protocols, rules, mods and the server profile are recorded from
/// `ApplicationOptions` instead of being discarded.
pub struct Application {
    pub options: ApplicationOptions,
    simulation: Option<SharedSimulation>,
    frames: u64,
    stopping: bool,
    closed: bool,
    recent_output: BoundedQueue<String>,
    pending_commands: Vec<String>,
    server_profile_text: Option<String>,
    dedicated_faults: [u64; DEDICATED_FAULT_LIMIT],
    dedicated_fault_count: usize,
}

impl Application {
    /// `Application.open` / `openApplication` headless equivalent.
    pub fn open(options: ApplicationOptions) -> Result<Self, String> {
        let simulation = simulation_for_options(&options)?;
        let server_profile_text = load_server_profile_text(&options)?;
        let pending_commands = options.startup_commands.clone();
        Ok(Self {
            options,
            simulation: Some(simulation),
            frames: 0,
            stopping: false,
            closed: false,
            recent_output: BoundedQueue::new(RECENT_OUTPUT_CAPACITY),
            pending_commands,
            server_profile_text,
            dedicated_faults: [0; DEDICATED_FAULT_LIMIT],
            dedicated_fault_count: 0,
        })
    }

    pub fn options(&self) -> &ApplicationOptions {
        &self.options
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    pub fn simulation(&self) -> Option<&SharedSimulation> {
        self.simulation.as_ref()
    }

    pub fn recent_output(&self) -> &BoundedQueue<String> {
        &self.recent_output
    }

    pub fn recent_output_mut(&mut self) -> &mut BoundedQueue<String> {
        &mut self.recent_output
    }

    /// Startup commands queued at open, in argv order.
    pub fn pending_startup_commands(&self) -> &[String] {
        &self.pending_commands
    }

    /// Drains the startup-command queue (TS: `requestedCommands.take`).
    pub fn take_pending_startup_commands(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_commands)
    }

    /// Loaded server-profile JSON text (from `server_profile_path` or the
    /// inline `server_profile`), validated for `{ version: 1, overrides }`
    /// shape. Definition owner checks need the recipe's definitions and
    /// stay with `parse_server_profile`.
    pub fn server_profile_text(&self) -> Option<&str> {
        self.server_profile_text.as_deref()
    }

    /// `--rules` match rules (`--rules stats->mode` resolution is already
    /// applied by `parseApplicationCommand`; recorded here for the
    /// simulation layer, which owns the rule effects).
    pub fn rules(&self) -> Option<MatchRules> {
        self.options.rules
    }

    /// `--mod` selections in argv order.
    pub fn mods(&self) -> &[ModSelection] {
        &self.options.mods
    }

    /// Network selection (`--listen*` / `--connect*` / offline).
    pub fn network(&self) -> &NetworkConfig {
        &self.options.network
    }

    /// IPX transport selection (`--ipx-native` / `--ipx-dosbox`).
    pub fn network_transport(&self) -> &Option<NetworkTransport> {
        &self.options.network_transport
    }

    /// LAN-only peer filtering (`--lan-only`).
    pub fn trusted_networks_only(&self) -> bool {
        self.options.trusted_networks_only
    }

    /// Bind host/port for a dedicated server (`--bind` folded into the
    /// server `NetworkConfig` host). `None` for offline/client configs.
    pub fn network_bind(&self) -> Option<(&str, i64)> {
        network_bind_of(&self.options.network)
    }

    /// `--q1-protocol` NetQuake profile.
    pub fn q1_protocol(&self) -> Option<Q1Protocol> {
        self.options.q1_protocol
    }

    /// `--q2-protocol` Quake II protocol.
    pub fn q2_protocol(&self) -> Option<&Q2Protocol> {
        self.options.q2_protocol.as_ref()
    }

    /// Display overrides (`--width`/`--height`/`--gamma` last-wins).
    pub fn display_overrides(&self) -> &DisplayOverrides {
        &self.options.display_overrides
    }

    /// Server-profile path (`--server-profile`).
    pub fn server_profile_path(&self) -> Option<&str> {
        self.options.server_profile_path.as_deref()
    }

    /// Inline server profile text (programmatic; CLI sets the path).
    pub fn server_profile(&self) -> Option<&str> {
        self.options.server_profile.as_deref()
    }

    /// Host `print`: retains output for the crash log.
    pub fn print(&mut self, text: String) {
        self.recent_output.push(text);
    }

    /// `requestQuit`: stops the frame loop at the next check.
    pub fn request_quit(&mut self) {
        self.stopping = true;
    }

    /// `close`: drops the simulation; further steps fail.
    pub fn close(&mut self) {
        self.closed = true;
        self.simulation = None;
    }

    /// Advance one frame through the live simulation (`step`).
    pub fn step(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Application closed during step".to_string());
        }
        let simulation = self
            .simulation
            .as_mut()
            .ok_or_else(|| "Application closed during step".to_string())?;
        simulation.tick(1)?;
        self.frames += 1;
        Ok(())
    }

    /// `run`: steps until `frameLimit`, `requestQuit`, or a hard fault.
    /// Dedicated servers recover from a frame fault by restarting the map
    /// until the burst limit is exceeded.
    pub fn run(&mut self) -> Result<u64, String> {
        let headless_bound = self.options.frame_limit.unwrap_or(1);
        loop {
            if self.stopping || self.closed {
                break;
            }
            let limit = self.options.frame_limit.unwrap_or(headless_bound);
            if self.frames >= limit {
                break;
            }
            match self.step() {
                Ok(()) => {}
                Err(error) => {
                    if !self.options.dedicated || self.closed || self.stopping {
                        return Err(error);
                    }
                    let now = now_milliseconds();
                    let slot = self.dedicated_fault_count % DEDICATED_FAULT_LIMIT;
                    self.dedicated_faults[slot] = now;
                    self.dedicated_fault_count += 1;
                    let oldest = self
                        .dedicated_faults
                        .iter()
                        .copied()
                        .filter(|value| *value != 0)
                        .min()
                        .unwrap_or(now);
                    if self.dedicated_fault_count > DEDICATED_FAULT_LIMIT
                        && now.saturating_sub(oldest) < DEDICATED_FAULT_WINDOW_MILLISECONDS
                    {
                        return Err(error);
                    }
                    self.print(format!(
                        "Server frame failed; restarting {}: {error}\n",
                        self.options.map
                    ));
                    self.simulation = Some(simulation_for_options(&self.options)?);
                }
            }
        }
        Ok(self.frames)
    }
}

/// `openApplication` in `application.ts` (host is `print` only).
pub fn open_application(options: ApplicationOptions) -> Result<Application, String> {
    Application::open(options)
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartupPlan {
    pub product: Option<String>,
    pub map: Option<String>,
    pub renderer: String,
    pub content_root: Option<String>,
    pub rules: Option<MatchRules>,
    pub mods: Vec<ModSelection>,
    pub network: NetworkConfig,
    pub network_transport: Option<NetworkTransport>,
    pub trusted_networks_only: bool,
    pub q1_protocol: Option<Q1Protocol>,
    pub q2_protocol: Option<Q2Protocol>,
    pub server_profile: Option<String>,
    pub server_profile_path: Option<String>,
    pub display_overrides: DisplayOverrides,
    pub startup_commands: Vec<String>,
    pub options: ApplicationOptions,
}

impl StartupPlan {
    pub fn from_options(options: ApplicationOptions) -> Self {
        let renderer = options.renderer.as_str().to_string();
        let product = Some(options.product.clone());
        let map = Some(options.map.clone());
        let content_root = Some(options.corpus_root.clone());
        let rules = options.rules;
        let mods = options.mods.clone();
        let network = options.network.clone();
        let network_transport = options.network_transport.clone();
        let trusted_networks_only = options.trusted_networks_only;
        let q1_protocol = options.q1_protocol;
        let q2_protocol = options.q2_protocol.clone();
        let server_profile = options.server_profile.clone();
        let server_profile_path = options.server_profile_path.clone();
        let display_overrides = options.display_overrides.clone();
        let startup_commands = options.startup_commands.clone();
        Self {
            product,
            map,
            renderer,
            content_root,
            rules,
            mods,
            network,
            network_transport,
            trusted_networks_only,
            q1_protocol,
            q2_protocol,
            server_profile,
            server_profile_path,
            display_overrides,
            startup_commands,
            options,
        }
    }

    /// Bind host/port recorded for a dedicated server launch.
    pub fn network_bind(&self) -> Option<(&str, i64)> {
        network_bind_of(&self.network)
    }
}

impl Default for StartupPlan {
    fn default() -> Self {
        Self::from_options(ApplicationOptions::default())
    }
}

/// Frame-loop phases in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePhase {
    Entry,
    Simulate,
    Render,
    Exit,
}

pub struct FrameLoop {
    pub phases: Vec<FramePhase>,
    pub frames: u64,
}

impl FrameLoop {
    pub fn new() -> Self {
        Self {
            phases: vec![
                FramePhase::Entry,
                FramePhase::Simulate,
                FramePhase::Render,
                FramePhase::Exit,
            ],
            frames: 0,
        }
    }

    pub fn run(&mut self, frame_count: u64) {
        self.frames += frame_count;
    }
}

impl Default for FrameLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameLoop {
    /// Runs frames through a command dispatch callback.
    pub fn run_with<F: FnMut(u64)>(frame_count: u64, mut dispatch: F) {
        for frame in 0..frame_count {
            dispatch(frame);
        }
    }
}

pub struct Bootstrap;

impl Bootstrap {
    pub fn plan_from_args(args: &[String]) -> Result<StartupPlan, String> {
        match parse_application_command(args)? {
            ApplicationCommand::Run(options) | ApplicationCommand::Menu(options) => {
                Ok(StartupPlan::from_options(options))
            }
            ApplicationCommand::ListContent { corpus_root } => {
                let mut options = ApplicationOptions::default();
                options.corpus_root = corpus_root.clone();
                Ok(StartupPlan::from_options(options))
            }
            ApplicationCommand::Help => Err("Show help".to_string()),
            ApplicationCommand::Version => Err("Show version".to_string()),
            ApplicationCommand::WeaponBehavior(_) => {
                Err("Weapon behavior tool requires its own command".to_string())
            }
        }
    }
}

/// Result of walking a startup plan through the frame loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalkthroughReport {
    pub frames: u64,
    pub commands: Vec<String>,
    pub quit: bool,
}

/// Walks a plan through Entry→Simulate→Render→Exit, dispatching one
/// command per frame (`status`, then `quit` last).
pub fn walkthrough(plan: &StartupPlan, frame_count: u64) -> WalkthroughReport {
    let mut report = WalkthroughReport {
        frames: 0,
        commands: Vec::new(),
        quit: false,
    };
    let _renderer = &plan.renderer;
    FrameLoop::run_with(frame_count, |frame| {
        let command = if frame + 1 == frame_count {
            report.quit = true;
            "quit"
        } else {
            "status"
        };
        report.commands.push(dispatch_command(command));
        report.frames += 1;
    });
    report
}

pub fn dispatch_command(command: &str) -> String {
    // Command dispatch: the session router lives above this layer.
    // Unknown commands succeed silently like Quake: nothing to print.
    match command {
        "quit" => "Quitting".to_string(),
        "" => String::new(),
        other => format!("Unknown command: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_plan() {
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game", "q1-classic-id1", "--renderer", "cpu",
        ]))
        .unwrap();
        assert_eq!(plan.product.as_deref(), Some("q1-classic-id1"));
        assert_eq!(plan.renderer, "cpu");
        assert_eq!(plan.options.product, "q1-classic-id1");
    }

    #[test]
    fn walks_through_frames() {
        let plan = Bootstrap::plan_from_args(&args(&["--game", "q1-classic-id1"])).unwrap();
        let report = walkthrough(&plan, 3);
        assert_eq!(report.frames, 3);
        assert!(report.quit);
        assert_eq!(report.commands.len(), 3);
        assert_eq!(report.commands[2], "Quitting");
    }

    #[test]
    fn rejects_unknown_renderer() {
        assert!(Bootstrap::plan_from_args(&args(&["--renderer", "vulkan"])).is_err());
        assert!(Bootstrap::plan_from_args(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn application_executes_to_first_tick() {
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.map = "maps/start.bsp".to_string();
        options.frame_limit = Some(1);
        let mut application = Application::open(options).unwrap();
        assert_eq!(application.run().unwrap(), 1);
        assert_eq!(application.frames(), 1);
        assert_eq!(application.simulation().unwrap().clock_frame(), 1);
        application.request_quit();
        assert!(application.is_stopping());
        application.close();
        assert!(application.is_closed());
        assert!(application.step().is_err());
    }

    #[test]
    fn application_honors_frame_limit_and_dedicated() {
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.frame_limit = Some(60);
        let mut application = Application::open(options).unwrap();
        assert_eq!(application.run().unwrap(), 60);
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.dedicated = true;
        options.frame_limit = Some(2);
        let mut application = Application::open(options).unwrap();
        assert_eq!(application.run().unwrap(), 2);
    }

    #[test]
    fn plan_records_startup_commands() {
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game", "q1-classic-id1", "+sv_maxspeed", "500", "+say", "hello",
        ]))
        .unwrap();
        assert_eq!(plan.startup_commands.len(), 2);
        assert!(plan.startup_commands[0].starts_with("sv_maxspeed"));
        assert!(plan.startup_commands[1].starts_with("say"));
        // No commands: empty queue, not a default placeholder.
        let plan = Bootstrap::plan_from_args(&args(&["--game", "q1-classic-id1"])).unwrap();
        assert!(plan.startup_commands.is_empty());
    }

    #[test]
    fn application_queues_startup_commands() {
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.startup_commands = vec!["sv_maxspeed 500".to_string(), "map e1m1".to_string()];
        let mut application = Application::open(options).unwrap();
        assert_eq!(
            application.pending_startup_commands().to_vec(),
            vec!["sv_maxspeed 500".to_string(), "map e1m1".to_string()]
        );
        // Options blob still carries the source values.
        assert_eq!(application.options().startup_commands.len(), 2);
        // Draining empties the queue; a second take gives nothing.
        let taken = application.take_pending_startup_commands();
        assert_eq!(taken.len(), 2);
        assert!(application.pending_startup_commands().is_empty());
        assert!(application.take_pending_startup_commands().is_empty());
        // Empty startup commands queue as empty.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        let application = Application::open(options).unwrap();
        assert!(application.pending_startup_commands().is_empty());
    }

    #[test]
    fn plan_records_display_overrides() {
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game",
            "q1-classic-id1",
            "--width",
            "1280",
            "--height",
            "720",
            "--gamma",
            "2",
        ]))
        .unwrap();
        assert_eq!(plan.display_overrides.width, Some(1280));
        assert_eq!(plan.display_overrides.height, Some(720));
        assert_eq!(plan.display_overrides.gamma, Some(2.0));
        assert_eq!(plan.options.width, 1280);
        assert_eq!(plan.options.height, 720);
        assert_eq!(plan.options.gamma, 2.0);
        // Defaults leave overrides empty while effective size stays default.
        let plan = Bootstrap::plan_from_args(&args(&["--game", "q1-classic-id1"])).unwrap();
        assert_eq!(plan.display_overrides.width, None);
        assert_eq!(plan.display_overrides.height, None);
        assert_eq!(plan.display_overrides.gamma, None);
        assert_eq!(plan.options.width, 960);
        // Application exposes the same overrides.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.width = 800;
        options.display_overrides.width = Some(800);
        let application = Application::open(options).unwrap();
        assert_eq!(application.display_overrides().width, Some(800));
    }

    #[test]
    fn plan_and_application_record_network_and_bind() {
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game",
            "q1-classic-id1",
            "--dedicated",
            "--listen",
            "27960",
            "--bind",
            "127.0.0.1",
        ]))
        .unwrap();
        assert!(matches!(
            plan.network,
            NetworkConfig::NativeServer { ref host, ref port }
                if host.as_str() == "127.0.0.1" && *port == 27960
        ));
        assert_eq!(plan.network.kind_str(), "native-server");
        assert_eq!(plan.network_bind(), Some(("127.0.0.1", 27960)));
        assert!(plan.options.dedicated);
        // Dedicated application records the same bind and runs.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.dedicated = true;
        options.network = NetworkConfig::NativeServer {
            host: "127.0.0.1".to_string(),
            port: 27960,
        };
        options.frame_limit = Some(2);
        let mut application = Application::open(options).unwrap();
        assert_eq!(application.network_bind(), Some(("127.0.0.1", 27960)));
        assert_eq!(application.network().kind_str(), "native-server");
        assert_eq!(application.run().unwrap(), 2);
        // Offline has no bind.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        let application = Application::open(options).unwrap();
        assert_eq!(application.network_bind(), None);
        assert!(application.network().is_offline());
        // Unified and Q2 server kinds also record their bind.
        let mut options = ApplicationOptions::default();
        options.product = "q2-classic-baseq2".to_string();
        options.network = NetworkConfig::Q2Server {
            host: "0.0.0.0".to_string(),
            port: 27960,
        };
        let application = Application::open(options).unwrap();
        assert_eq!(application.network_bind(), Some(("0.0.0.0", 27960)));
    }

    #[test]
    fn network_transport_and_trusted_recorded() {
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game",
            "q1-classic-id1",
            "--listen",
            "27960",
            "--ipx-dosbox",
            "relay:213",
            "--lan-only",
        ]))
        .unwrap();
        assert!(matches!(
            plan.network_transport,
            Some(NetworkTransport::IpxDosbox { ref relay }) if relay.as_str() == "relay:213"
        ));
        assert!(plan.trusted_networks_only);
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.network = NetworkConfig::NativeServer {
            host: "0.0.0.0".to_string(),
            port: 27960,
        };
        options.network_transport = Some(NetworkTransport::IpxNative);
        options.trusted_networks_only = true;
        let application = Application::open(options).unwrap();
        assert_eq!(
            application.network_transport(),
            &Some(NetworkTransport::IpxNative)
        );
        assert!(application.trusted_networks_only());
    }

    #[test]
    fn rules_recorded_without_mode_reresolution() {
        let plan = Bootstrap::plan_from_args(&args(&["--game", "q1-classic-id1", "--rules", "ctf"]))
            .unwrap();
        assert_eq!(plan.rules, Some(MatchRules::Ctf));
        // Options parse already resolved mode to deathmatch; bootstrap
        // records rules without re-resolving.
        assert_eq!(plan.options.mode, crate::app_options::GameMode::Deathmatch);
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.rules = Some(MatchRules::Standard);
        let application = Application::open(options).unwrap();
        assert_eq!(application.rules(), Some(MatchRules::Standard));
        // Absent rules record as None (standard singleplayer default).
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        let application = Application::open(options).unwrap();
        assert_eq!(application.rules(), None);
    }

    #[test]
    fn mods_recorded_and_validated() {
        let plan = Bootstrap::plan_from_args(&args(&["--mod", "prod/comp", "--game", "q1-classic-id1"]))
            .unwrap();
        assert_eq!(plan.mods.len(), 1);
        assert_eq!(plan.mods[0].product, "prod");
        assert_eq!(plan.mods[0].id, "comp");
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.mods = vec![ModSelection {
            product: "prod".to_string(),
            id: "comp".to_string(),
        }];
        let application = Application::open(options).unwrap();
        assert_eq!(application.mods().len(), 1);
        assert_eq!(application.mods()[0].id, "comp");
        // Programmatically invalid mod selection fails closed at open.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.mods = vec![ModSelection {
            product: "bad product".to_string(),
            id: "comp".to_string(),
        }];
        assert!(Application::open(options).is_err());
    }

    #[test]
    fn protocols_recorded_and_gated() {
        // Q2 protocol with a Q2 product: recorded and accepted.
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game",
            "q2-classic-baseq2",
            "--listen-q2",
            "27960",
            "--q2-protocol",
            "34",
        ]))
        .unwrap();
        assert_eq!(
            plan.q2_protocol,
            Some(crate::app_options::Q2Protocol::Classic { version: 34 })
        );
        assert_eq!(plan.q1_protocol, None);
        let mut options = ApplicationOptions::default();
        options.product = "q2-classic-baseq2".to_string();
        options.q2_protocol = Some(crate::app_options::Q2Protocol::Classic { version: 34 });
        options.network = NetworkConfig::Q2Server {
            host: "0.0.0.0".to_string(),
            port: 27960,
        };
        let application = Application::open(options).unwrap();
        assert_eq!(application.q2_protocol().map(|protocol| protocol.version()), Some(34));
        // Q2 protocol with a Q1 product fails the source-family gate.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.q2_protocol = Some(crate::app_options::Q2Protocol::Classic { version: 34 });
        options.network = NetworkConfig::Q2Server {
            host: "0.0.0.0".to_string(),
            port: 27960,
        };
        assert_eq!(
            Application::open(options).err().unwrap(),
            "--q2-protocol requires a Quake II source game"
        );
        // Q1 protocol with a Q1 product: recorded and accepted.
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game",
            "q1-classic-id1",
            "--listen",
            "27960",
            "--q1-protocol",
            "666",
        ]))
        .unwrap();
        assert_eq!(plan.q1_protocol, Some(Q1Protocol::FitzQuake));
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.q1_protocol = Some(Q1Protocol::NetQuake);
        options.network = NetworkConfig::NativeServer {
            host: "0.0.0.0".to_string(),
            port: 27960,
        };
        let application = Application::open(options).unwrap();
        assert_eq!(application.q1_protocol(), Some(Q1Protocol::NetQuake));
        // Q1 protocol with a Q2 product fails the source-family gate.
        let mut options = ApplicationOptions::default();
        options.product = "q2-classic-baseq2".to_string();
        options.q1_protocol = Some(Q1Protocol::NetQuake);
        options.network = NetworkConfig::NativeServer {
            host: "0.0.0.0".to_string(),
            port: 27960,
        };
        assert_eq!(
            Application::open(options).err().unwrap(),
            "--q1-protocol requires a Quake I source game"
        );
    }

    #[test]
    fn server_profile_path_loaded() {
        let dir = std::env::temp_dir().join(format!(
            "quake-bootstrap-profile-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profile.json");
        std::fs::write(&path, "{\"version\":1,\"overrides\":[]}").unwrap();
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.server_profile_path = Some(path.to_string_lossy().to_string());
        let application = Application::open(options).unwrap();
        assert_eq!(
            application.server_profile_text(),
            Some("{\"version\":1,\"overrides\":[]}")
        );
        assert_eq!(application.server_profile_path().map(str::to_string), Some(path.to_string_lossy().to_string()));
        // Plan records the path.
        let plan = StartupPlan::from_options(application.options().clone());
        assert_eq!(plan.server_profile_path, Some(path.to_string_lossy().to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
        // Missing file fails closed.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.server_profile_path =
            Some("/quake-missing-server-profile-xyz.json".to_string());
        assert!(Application::open(options).is_err());
        // Invalid JSON fails closed; wrong version fails closed.
        let dir = std::env::temp_dir().join(format!(
            "quake-bootstrap-profile-bad-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.json");
        std::fs::write(&bad, "not json").unwrap();
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.server_profile_path = Some(bad.to_string_lossy().to_string());
        assert!(Application::open(options).is_err());
        std::fs::write(&bad, "{\"version\":2,\"overrides\":[]}").unwrap();
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.server_profile_path = Some(bad.to_string_lossy().to_string());
        assert!(Application::open(options).is_err());
        // Inline profile text is validated the same way.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.server_profile = Some("{\"version\":1,\"overrides\":[]}".to_string());
        let application = Application::open(options).unwrap();
        assert_eq!(
            application.server_profile_text(),
            Some("{\"version\":1,\"overrides\":[]}")
        );
        std::fs::remove_dir_all(&dir).unwrap();
        // Absent profile leaves no text.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        let application = Application::open(options).unwrap();
        assert_eq!(application.server_profile_text(), None);
        assert_eq!(application.server_profile_path(), None);
    }

    #[test]
    fn crash_log_redacts_and_formats() {
        let argv = args(&["run", "--password", "hunter2"]);
        assert_eq!(redact_arguments(&argv)[2], "<redacted>");
        assert_eq!(redact_output("sv_password is hunter2"), "sv_password is <redacted>");
        assert_eq!(redact_output("no secrets here"), "no secrets here");
        assert_eq!(describe_failure("boom"), "boom");
        let mut recent = BoundedQueue::new(RECENT_OUTPUT_CAPACITY);
        recent.push("hello\n".to_string());
        assert_eq!(crash_log_tail(&recent), "hello\n");
        let entry = format_crash_entry(
            "1.2.8-dev",
            "2026-11-15T00:00:00Z",
            "quake-anthology",
            &argv,
            "boom",
            "hello",
        );
        assert!(entry.contains("Quake Anthology 1.2.8-dev"));
        assert!(!entry.contains("hunter2"));
        assert!(entry.contains("--- recent output ---"));
    }
}
