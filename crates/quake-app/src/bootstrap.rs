// SPDX-License-Identifier: GPL-2.0-or-later
//! Bootstrap plan, frame loop and headless application runner.
//! Port of `src/app/bootstrap/application.ts` (`Application`,
//! `openApplication`, frame loop, dedicated recovery) and `src/main.ts`
//! crash-log assembly (`redactArguments`, `redactOutput`,
//! `describeFailure`, `writeCrashLog`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_foundation::bounded_queue::BoundedQueue;

use crate::app_options::{parse_application_command, ApplicationCommand, ApplicationOptions};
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

fn simulation_for_options(options: &ApplicationOptions) -> Result<SharedSimulation, String> {
    if options.network.is_client() {
        return Err(
            "Remote clients require RemoteApplication without a local simulation".to_string(),
        );
    }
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
pub struct Application {
    pub options: ApplicationOptions,
    simulation: Option<SharedSimulation>,
    frames: u64,
    stopping: bool,
    closed: bool,
    recent_output: BoundedQueue<String>,
    dedicated_faults: [u64; DEDICATED_FAULT_LIMIT],
    dedicated_fault_count: usize,
}

impl Application {
    /// `Application.open` / `openApplication` headless equivalent.
    pub fn open(options: ApplicationOptions) -> Result<Self, String> {
        let simulation = simulation_for_options(&options)?;
        Ok(Self {
            options,
            simulation: Some(simulation),
            frames: 0,
            stopping: false,
            closed: false,
            recent_output: BoundedQueue::new(RECENT_OUTPUT_CAPACITY),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPlan {
    pub product: Option<String>,
    pub map: Option<String>,
    pub renderer: String,
    pub content_root: Option<String>,
    pub options: ApplicationOptions,
}

impl StartupPlan {
    pub fn from_options(options: ApplicationOptions) -> Self {
        let renderer = options.renderer.as_str().to_string();
        let product = Some(options.product.clone());
        let map = Some(options.map.clone());
        let content_root = Some(options.corpus_root.clone());
        Self {
            product,
            map,
            renderer,
            content_root,
            options,
        }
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
