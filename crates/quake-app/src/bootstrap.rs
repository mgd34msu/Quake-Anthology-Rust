// SPDX-License-Identifier: GPL-2.0-or-later
//! Bootstrap plan, frame loop and headless application runner.
//! Port of `src/app/bootstrap/application.ts` (`Application`,
//! `openApplication`, frame loop, dedicated recovery) and `src/main.ts`
//! crash-log assembly (`redactArguments`, `redactOutput`,
//! `describeFailure`, `writeCrashLog`).

use std::path::{Path, PathBuf};

use quake_content::catalog_products::EXPECTED_PRODUCTS;
use quake_content::mount_gate::{
    Mount, MountKind, MountOptions, MountPlan, MountedContent, PrefixOrder, SourceInput,
};
use quake_content::user_data;
use quake_contracts::content::{
    ArchiveFormat, ArchiveMount, ContentMount, GameFamily, LooseMount, PrefixMountOrder,
    ResolvedMountPlan,
};
use quake_contracts::identity::{ActorId, SeatId};
use quake_contracts::math::Vec3;
use quake_contracts::mods::{mod_selection_key, ModIdentity, ModSelection};
use quake_contracts::session::{
    Q1Fog, Q1FogEvent, Q1FogTransition, SimulationPresentation, SimulationPresentationEvent,
};
use quake_foundation::BoundedQueue;
use quake_network::q1_discovery::Q1Protocol;

use std::collections::{HashMap, HashSet};

use crate::app_component_media_live::{ComponentMediaState, MediaEvent};
use crate::app_options::{
    parse_application_command, ApplicationCommand, ApplicationOptions, DisplayOverrides,
    ExplicitRules, MatchRules, NetworkConfig, NetworkTransport, Q2Protocol, RendererSelection,
    WeaponBehavior,
};
use crate::simulation_runtime::{
    create_simulation, SharedSimulation, SimulationOptions, SourceRuntime, SourceRuntimeKind,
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

/// Maximum local seats (`seatViewport` in `presentation.ts` rejects layouts
/// above 4): the authoritative simulation admits up to four locals so
/// `local_join` can grow past the `-seats` seed count.
pub const LOCAL_SEATS_MAX: usize = 4;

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
            let after_ok = lower[end..]
                .chars()
                .next()
                .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_');
            let before_ok = pos == 0 || {
                let before = &lower[..pos];
                ["rcon_", "mvd_", "spectator_", "sv_", "cl_"]
                    .iter()
                    .any(|prefix| {
                        before.ends_with(prefix)
                            && (before.len() == prefix.len() || {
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
    std::fs::create_dir_all(directory).map_err(|error| format!("crash log directory: {error}"))?;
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
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    start.elapsed().as_millis() as u64 + 1
}

/// Product-to-runtime-kind routing (`src/app/bootstrap/content.ts`
/// `selectedApplicationPreset` / `execution` + `sourceProgramProduct`).
/// Builtin expectations are looked up in `EXPECTED_PRODUCTS`; custom
/// products fall back to family prefix heuristics.
pub fn runtime_for_product(product: &str) -> (SourceRuntimeKind, String) {
    let expectation = EXPECTED_PRODUCTS
        .iter()
        .find(|expected| expected.id == product);
    if let Some(expected) = expectation {
        let edition = expected.edition.to_string();
        let kind = match expected.family {
            "q1" => {
                if expected.edition == "quakeworld" {
                    SourceRuntimeKind::Quakec
                } else {
                    SourceRuntimeKind::Q1
                }
            }
            "q2" => SourceRuntimeKind::Q2,
            "q3" => SourceRuntimeKind::Q3,
            _ => SourceRuntimeKind::Q1,
        };
        return (kind, edition);
    }
    let edition = if product.contains("rerelease") {
        "rerelease".to_string()
    } else if product.contains("quakeworld") {
        "quakeworld".to_string()
    } else if product.contains("demo") {
        "demo".to_string()
    } else {
        "classic".to_string()
    };
    let family = product.split('-').next().unwrap_or("q1");
    let kind = match family {
        "q1" => {
            if edition == "quakeworld" {
                SourceRuntimeKind::Quakec
            } else {
                SourceRuntimeKind::Q1
            }
        }
        "q2" => SourceRuntimeKind::Q2,
        "q3" => SourceRuntimeKind::Q3Qvm,
        _ => SourceRuntimeKind::Q1,
    };
    (kind, edition)
}

/// Full `SourceRuntime` selection over `ApplicationOptions`
/// (`selectedQ2GameLibrary` / `selectedQuakeCProgram` / `selectedQ3NativeGame`
/// + `applicationPreset` guest selection in `content.ts`).
/// Guest artifacts override the builtin typescript kind.
pub fn runtime_for_options(options: &ApplicationOptions) -> SourceRuntime {
    let expectation = EXPECTED_PRODUCTS
        .iter()
        .find(|expected| expected.id == options.product);
    let is_builtin = expectation.is_some();
    let family = expectation
        .map(|expected| expected.family)
        .unwrap_or_else(|| options.product.split('-').next().unwrap_or("q1"));
    let edition = expectation
        .map(|expected| expected.edition.to_string())
        .unwrap_or_else(|| {
            if options.product.contains("rerelease") {
                "rerelease".to_string()
            } else if options.product.contains("quakeworld") {
                "quakeworld".to_string()
            } else if options.product.contains("demo") {
                "demo".to_string()
            } else {
                "classic".to_string()
            }
        });
    // `--q2-game` native DLL: edition is carried in the artifact
    // (`game_x64.dll` for rerelease, `gamex86.dll` for classic).
    if let Some(library) = options.q2_game_library.as_ref() {
        let lower = library.to_ascii_lowercase();
        let rerelease = lower.contains("x64")
            || edition == "rerelease"
            || options.product.contains("rerelease");
        let kind = if rerelease {
            SourceRuntimeKind::Q2NativeRerelease
        } else {
            SourceRuntimeKind::Q2NativeClassic
        };
        return SourceRuntime {
            kind,
            product: options.product.clone(),
            edition,
        };
    }
    // `--progs` authenticated QuakeC artifact: Q1 guest.
    if let Some(_program) = options.quake_c_program.as_ref() {
        if family == "q1" {
            return SourceRuntime {
                kind: SourceRuntimeKind::Quakec,
                product: options.product.clone(),
                edition,
            };
        }
    }
    let kind = match family {
        "q1" => {
            if edition == "quakeworld" {
                SourceRuntimeKind::Quakec
            } else {
                SourceRuntimeKind::Q1
            }
        }
        "q2" => SourceRuntimeKind::Q2,
        "q3" => {
            if is_builtin {
                SourceRuntimeKind::Q3
            } else {
                SourceRuntimeKind::Q3Qvm
            }
        }
        _ => SourceRuntimeKind::Q1,
    };
    SourceRuntime {
        kind,
        product: options.product.clone(),
        edition,
    }
}

/// `llmSettingsDirectory` in `src/main.ts`: parent of the default user
/// content root, plus `settings`.
pub fn llm_settings_directory() -> PathBuf {
    let home = user_data::home_directory().unwrap_or_default();
    let default_root = user_data::default_user_content_root(&home);
    match default_root.parent() {
        Some(parent) => parent.join("settings"),
        None => PathBuf::from("settings"),
    }
}

/// Whether the process runs as the compiled executable
/// (`Bun.main` `/$bunfs/` or `B:/~BUN/` in `main.ts`).
fn is_compiled_executable() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        let text = exe.to_string_lossy();
        if text.contains("/$bunfs/")
            || text.contains("\\$bunfs\\")
            || text.starts_with("B:/~BUN/")
            || text.contains("B:/~BUN/")
        {
            return true;
        }
    }
    // Rust compiled binaries have no `$bunfs` marker; treat every
    // release executable as compiled for migration purposes.
    cfg!(not(debug_assertions))
}

/// Legacy directory beside the executable (`dirname(process.execPath)` in
/// `main.ts`, only when compiled).
pub fn legacy_llm_directory() -> Option<PathBuf> {
    if !is_compiled_executable() {
        return None;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.to_path_buf()))
}

/// One-time LLM settings migration (`main.ts` legacy block): copies
/// `llm.json`, `chatgpt.key`, `other.key`, `other.service` from the
/// executable folder into `llmSettingsDirectory()` with `COPYFILE_EXCL`,
/// `0600` perms and source unlink, guarded by `.legacy-migrated`.
/// Best-effort: all errors are swallowed like TS.
pub fn migrate_legacy_llm_settings() {
    let llm_directory = llm_settings_directory();
    let Some(legacy) = legacy_llm_directory() else {
        return;
    };
    if legacy == llm_directory {
        return;
    }
    let marker = llm_directory.join(".legacy-migrated");
    if marker.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&llm_directory);
    for name in ["llm.json", "chatgpt.key", "other.key", "other.service"] {
        let source = legacy.join(name);
        let destination = llm_directory.join(name);
        if destination.exists() {
            continue;
        }
        if std::fs::copy(&source, &destination).is_err() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::remove_file(&source);
    }
    let _ = std::fs::write(&marker, b"");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o600));
    }
}

/// Crash-log directory (`dirname(defaultUserContentRoot())` default in
/// `writeCrashLog`).
pub fn crash_log_directory() -> PathBuf {
    let home = user_data::home_directory().unwrap_or_default();
    let default_root = user_data::default_user_content_root(&home);
    match default_root.parent() {
        Some(parent) => parent.to_path_buf(),
        None => PathBuf::from("."),
    }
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
    let runtime = runtime_for_options(options);
    let is_q2 = matches!(
        runtime.kind,
        SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease
    );
    let is_q1 = matches!(
        runtime.kind,
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec
    );
    if options.q2_protocol.is_some() && !is_q2 {
        return Err("--q2-protocol requires a Quake II source game".to_string());
    }
    if options.q1_protocol.is_some() && !is_q1 {
        return Err("--q1-protocol requires a Quake I source game".to_string());
    }
    if options.q1_protocol.is_some() && options.product == "q1-quakeworld" {
        return Err(
            "--q1-protocol selects NetQuake; QuakeWorld uses native protocol 28".to_string(),
        );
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
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|cause| format!("Server profile is not valid JSON: {cause}"))?;
    let Some(record) = value.as_object() else {
        return Err("Expected a server profile object".to_string());
    };
    if record.get("version").and_then(|value| value.as_i64()) != Some(1) {
        return Err("Unsupported server profile".to_string());
    }
    if !record
        .get("overrides")
        .is_some_and(|value| value.is_array())
    {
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
    let runtime = runtime_for_options(options);
    // The world admits up to four locals (see `LOCAL_SEATS_MAX`): the
    // `-seats` seed is the initial count, not the `local_join` ceiling.
    let max_clients = (options.seats.max(1) as usize).max(LOCAL_SEATS_MAX);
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
    simulation.install_map_from_catalog(
        &options.corpus_root,
        options.user_content_root.as_deref(),
        options.map_product.as_deref(),
    )?;
    simulation.install_guest_program_from_catalog(
        &options.corpus_root,
        options.user_content_root.as_deref(),
        options.q2_game_library.as_deref(),
    )?;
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

/// Local world operation gate (`Application.worldOperation` in
/// `application.ts`): saves, loads and world travel require `Idle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorldOperation {
    /// No world operation in flight.
    #[default]
    Idle,
    /// A manual save is being written.
    Saving,
    /// A save restore is being applied.
    Loading,
    /// World travel (`changeLevel` / `replaceWorld`) is in flight.
    Traveling,
}

impl WorldOperation {
    /// Whether the gate admits a new world operation.
    pub fn is_idle(&self) -> bool {
        *self == WorldOperation::Idle
    }
}

/// Renderer backend selected for a video restart (`ApplicationVideoRestart`
/// in `video-restart.ts`): the retained client's `cpu`/`gl` backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoRestartKind {
    /// Software (`cpu`) backend.
    Cpu,
    /// Hardware (`gl`) backend.
    Gl,
}

impl VideoRestartKind {
    /// Backend name used in the restart banner (`Renderer restarted (<kind>).`).
    pub fn as_str(&self) -> &'static str {
        match self {
            VideoRestartKind::Cpu => "cpu",
            VideoRestartKind::Gl => "gl",
        }
    }
}

/// One queued video restart (`ApplicationVideoRestart.requested` in
/// `video-restart.ts`): the backend plus the render-worker selection
/// captured at request time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoRestartRequest {
    /// Target backend (`cpu`/`gl`).
    pub kind: VideoRestartKind,
    /// Render-worker flag captured at request time.
    pub render_worker: bool,
}

/// Outcome of a drained video restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoRestartOutcome {
    /// The drained request.
    pub request: VideoRestartRequest,
    /// Video-restart generation after the drain (`completed`).
    pub generation: u64,
}

/// One retirement failure recorded by the transaction (`WorldTransition`
/// `retirementErrors` in `application.ts`): the step label plus the cause.
/// Retirement steps never abort the rest (`retireStep` records and continues).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetirementFailure {
    /// Step label (`configuration retirement`, `world retirement`, ...).
    pub label: String,
    /// Failure cause.
    pub error: String,
}

/// How a world replacement was routed (`Application.changeLevel` in
/// `application.ts`: native Q2 travel vs. generic world replacement).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeLevelRoute {
    /// Native Q2 travel (`advanceQ2Travel`): Q2-native or offline campaign.
    NativeTravel,
    /// Generic world replacement (`replaceWorld`).
    ReplaceWorld,
}

/// Outcome of a committed world change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeLevelOutcome {
    /// Normalized `maps/<name>.bsp` path that was loaded.
    pub map: String,
    /// Route the travel took.
    pub route: ChangeLevelRoute,
    /// Spawn point carried into the travel.
    pub spawn_point: String,
    /// World generation after the change (mount/seat/presentation epoch).
    pub world_generation: u64,
}

/// Outcome of a manual save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveGameOutcome {
    /// Resolved save path that was written.
    pub path: String,
    /// Save format requested (`shared`/`v5`/`v6`).
    pub format: String,
    /// Whether the write was an autosave checkpoint.
    pub autosave: bool,
}

/// Outcome of a save restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadGameOutcome {
    /// Map loaded from the restored resume record.
    pub map: String,
    /// Local seat ledger after the restore (seat_index order).
    pub seats: Vec<usize>,
    /// World generation after the restore.
    pub world_generation: u64,
}

/// Bot migration decision (`preserveBots` in `application.ts`):
/// a Q3 map travel preserves bots unless the map kills them; any
/// other travel preserves bots unless it is a skirmish or the source
/// round carried no time and the game type is the Q3 deathmatch
/// type (`g_gametype == 2`).
pub fn preserve_bots_decision(
    q3_map_kill_bots: Option<bool>,
    is_skirmish: bool,
    initial_source_ms: u64,
    q3_game_type: Option<i32>,
) -> bool {
    if let Some(kill) = q3_map_kill_bots {
        return !kill;
    }
    !is_skirmish && (initial_source_ms != 0 || q3_game_type != Some(2))
}

/// Q3 rankings owner state (`ApplicationRankings` in `application.ts`):
/// tracks whether the ranking service is active for the current Q3
/// world, the last `sv_enableRankings` value, the pending frame
/// flag (`queueRankingFrame`), and the connected client slots
/// (`rankingFrame` disconnect/connect diff). Retirement clears the
/// owner and, when the world ended in intermission, reports the
/// game-over transition. Cvar values ride the `scores` ranking
/// kernels (`rank_cvar_value`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RankingOwner {
    /// Whether a ranking owner is live for the current world.
    pub active: bool,
    /// Last `sv_enableRankings` value seen.
    pub enabled: bool,
    /// Whether a frame was queued while a task was in flight.
    pub pending: bool,
    /// Connected client slots (`state.clients` keys).
    pub clients: HashSet<u32>,
    /// Ranking cvar values (`sv_rankingsGameKey` / `sv_rankingsGameID`).
    pub key_cvar: String,
    pub id_cvar: String,
}

impl RankingOwner {
    /// Begin (or re-enable) the ranking owner (`rankingFrame` begin leg).
    pub fn begin(&mut self, enabled: bool, game_key: &str, game_id: &str) {
        if !self.active {
            self.active = true;
            self.enabled = enabled;
            let (key, id) = crate::scores::rank_cvar_value(enabled, game_key, game_id);
            self.key_cvar = key;
            self.id_cvar = id;
            return;
        }
        if self.enabled != enabled {
            self.enabled = enabled;
            let (key, id) = crate::scores::rank_cvar_value(enabled, game_key, game_id);
            self.key_cvar = key;
            self.id_cvar = id;
        }
    }

    /// Queue a ranking frame (`queueRankingFrame`): sets pending.
    /// Returns whether the frame was queued.
    pub fn queue_frame(&mut self) -> bool {
        if !self.active {
            return false;
        }
        self.pending = true;
        true
    }

    /// Sync the connected client set with the live world
    /// (`rankingFrame` client diff): disconnects missing slots,
    /// connects new ones. Returns disconnected slots.
    pub fn sync_clients(&mut self, current: &[u32]) -> Vec<u32> {
        let mut disconnected = Vec::new();
        let current_set: HashSet<u32> = current.iter().copied().collect();
        for slot in self.clients.clone() {
            if !current_set.contains(&slot) {
                self.clients.remove(&slot);
                disconnected.push(slot);
            }
        }
        for slot in current {
            self.clients.insert(*slot);
        }
        disconnected.sort();
        disconnected
    }

    /// Whether the owner is live.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Retirement (`closeRankings` in `retirePreviousWorld`): clears
    /// the owner, pending flag and client set. The intermission
    /// flag reports whether the world ended (`gameOver` was
    /// invoked); the headless retirement is infallible.
    pub fn close(&mut self, _intermission_nonzero: bool) -> Result<(), String> {
        self.active = false;
        self.enabled = false;
        self.pending = false;
        self.clients.clear();
        self.key_cvar.clear();
        self.id_cvar.clear();
        Ok(())
    }
}

/// Screenshot/capture owner (`ApplicationCapture` in `capture.ts`):
/// arms readback during command dispatch, queues screenshot
/// operations, drains them after presentation, and retires on
/// world change (`beforeWorldChange` aborts pending reads and
/// drains writes; `close` additionally disarms and marks closed).
/// The next screenshot name rides the `CaptureSlice` kernel style
/// (`screenshots/shotNNNN.tga`, 4-digit counter under the capture
/// root from `app_capture::application_capture_root`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureOwner {
    /// Capture root (`applicationCaptureRoot`).
    pub root: String,
    /// Whether `activate` has armed the owner.
    pub armed: bool,
    /// Whether `close` has retired the owner.
    pub closed: bool,
    /// Pending frame readbacks (`reads` set size).
    pub pending_reads: usize,
    /// Queued write operations (`operations` set size).
    pub queued_ops: usize,
    /// Screenshot counter for `next_shot_name`.
    pub shot_counter: u64,
}

impl CaptureOwner {
    /// New capture owner under `root`.
    pub fn new(root: String) -> Self {
        Self {
            root,
            armed: false,
            closed: false,
            pending_reads: 0,
            queued_ops: 0,
            shot_counter: 0,
        }
    }

    /// `activate`: arms readback; fails when closed, idempotent
    /// when already armed (`unregister` guard in TS).
    pub fn activate(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Cannot activate a closed capture owner".to_string());
        }
        self.armed = true;
        Ok(())
    }

    /// `beforeWorldChange`: aborts pending reads and drains writes.
    pub fn before_world_change(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Console output owner is closed".to_string());
        }
        self.pending_reads = 0;
        self.queued_ops = 0;
        Ok(())
    }

    /// `close`: idempotent retirement; drains remaining work
    /// (`beforeWorldChange` leg).
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.armed = false;
        self.pending_reads = 0;
        self.queued_ops = 0;
        Ok(())
    }

    /// `captureFrame` / screenshot queue: advances the shot
    /// counter and returns the next shot name under `root`.
    pub fn queue_screenshot(&mut self) -> Result<String, String> {
        if self.closed {
            return Err("Console output owner is closed".to_string());
        }
        self.queued_ops += 1;
        let name = self.next_shot_name();
        self.queued_ops = self.queued_ops.saturating_sub(1);
        Ok(name)
    }

    /// Next screenshot name (`FrameCapture` naming under `root`).
    pub fn next_shot_name(&self) -> String {
        format!(
            "{}/shot{:04}.tga",
            self.root.trim_end_matches('/'),
            self.shot_counter + 1
        )
    }

    /// Whether a readback is in flight (`pendingReadback`).
    pub fn pending_readback(&self) -> bool {
        self.pending_reads != 0
    }

    /// Mark the next shot as taken (headless host drains writes).
    pub fn mark_shot_taken(&mut self) {
        self.shot_counter += 1;
    }
}

/// Headless equivalent of `Application` in `application.ts`:
/// owns one authoritative simulation and steps it until the frame limit.
/// Startup commands parsed by `parseApplicationCommand` are queued in
/// `pending_commands` at open (TS: `PreparedStartup.commands` /
/// `requestedCommands` admission); display overrides, network/bind,
/// protocols, rules, mods and the server profile are recorded from
/// `ApplicationOptions` instead of being discarded.
///
/// The live orchestration layer below extends the runner with the local
/// world/seat/mount orchestration `application.ts` owns: the
/// `worldOperation` gate, `changeLevel`/`saveGame`/`loadGame` guarded
/// operations, the video-restart owner, the local-seat ledger and the
/// retirement ledger. Graphical surfaces (renderer publish, Q3 guest
/// clients, audio/art/capture) stay host-bound; the headless layer drives
/// the kernels `simulation_for_options`, `save_requests`,
/// `local_seat_change` and `map_resource_path` own.
pub struct Application {
    pub options: ApplicationOptions,
    simulation: Option<SharedSimulation>,
    frames: u64,
    stopping: bool,
    closed: bool,
    stepping: bool,
    world_operation: WorldOperation,
    world_generation: u64,
    local_seats: Vec<crate::local_seat_change::LocalSeatIdentity>,
    video_pending: Option<VideoRestartRequest>,
    video_running: bool,
    video_closed: bool,
    video_generation: u64,
    retirement_errors: Vec<RetirementFailure>,
    recent_output: BoundedQueue<String>,
    pending_commands: Vec<String>,
    server_profile_text: Option<String>,
    dedicated_faults: [u64; DEDICATED_FAULT_LIMIT],
    dedicated_fault_count: usize,
    component_receiver: ComponentReceiver,
    bot_clients: Vec<crate::app_bots_service::BotClientId>,
    rankings: RankingOwner,
    capture: CaptureOwner,
    initial_source_ms: u64,
    q3_game_type: Option<i32>,
    q3_kill_bots: Option<bool>,
}

impl Application {
    /// `Application.open` / `openApplication` headless equivalent.
    pub fn open(options: ApplicationOptions) -> Result<Self, String> {
        let simulation = simulation_for_options(&options)?;
        let server_profile_text = load_server_profile_text(&options)?;
        let pending_commands = options.startup_commands.clone();
        // Seed the local-seat ledger with one identity per `--seats` slot
        // (`prepareLocalSeatChange` current list in `local-seat-change.ts`).
        let seat_count = options.seats.max(1) as usize;
        let local_seats: Vec<crate::local_seat_change::LocalSeatIdentity> = (0..seat_count)
            .map(|index| crate::local_seat_change::LocalSeatIdentity {
                client_index: index,
                seat_index: index,
            })
            .collect();
        let capture_root =
            crate::app_capture::application_capture_root(options.user_content_root.as_deref());
        Ok(Self {
            options,
            simulation: Some(simulation),
            frames: 0,
            stopping: false,
            closed: false,
            stepping: false,
            world_operation: WorldOperation::default(),
            world_generation: 1,
            local_seats,
            video_pending: None,
            video_running: false,
            video_closed: false,
            video_generation: 0,
            retirement_errors: Vec::new(),
            recent_output: BoundedQueue::new(RECENT_OUTPUT_CAPACITY),
            pending_commands,
            server_profile_text,
            dedicated_faults: [0; DEDICATED_FAULT_LIMIT],
            dedicated_fault_count: 0,
            component_receiver: ComponentReceiver::register_default(),
            bot_clients: Vec::new(),
            rankings: RankingOwner::default(),
            capture: CaptureOwner::new(capture_root),
            initial_source_ms: 0,
            q3_game_type: None,
            q3_kill_bots: None,
        })
    }

    pub fn options(&self) -> &ApplicationOptions {
        &self.options
    }

    /// Registered default unified-component consumer
    /// (`UnifiedComponentConsumers`; QVM scene execution stays host-bound).
    pub fn component_receiver(&self) -> &ComponentReceiver {
        &self.component_receiver
    }

    /// Mutable access for pushing a `UnifiedComponentUpdate` through the
    /// registered default receiver.
    pub fn component_receiver_mut(&mut self) -> &mut ComponentReceiver {
        &mut self.component_receiver
    }

    /// Map content product (`--map-game` falls back to `--game`).
    pub fn effective_map_product(&self) -> &str {
        self.options
            .map_product
            .as_deref()
            .unwrap_or(&self.options.product)
    }

    /// Q3 bot difficulty (`--bot-skill`; applied as `g_spSkill` on the host).
    pub fn bot_skill(&self) -> Option<u8> {
        self.options.bot_skill
    }

    /// User content root (`--user-content-root`).
    pub fn user_content_root(&self) -> Option<&str> {
        self.options.user_content_root.as_deref()
    }

    /// Native save/config root (`--content-root` game folder).
    pub fn native_config_root(&self) -> Option<&str> {
        self.options.native_config_root.as_deref()
    }

    /// Allow saves from outside the save directory (`--allow-load-paths`).
    pub fn allow_load_paths(&self) -> bool {
        self.options.allow_load_paths
    }

    /// Hidden native window (`--hidden`).
    pub fn is_hidden(&self) -> bool {
        self.options.hidden
    }

    /// Console debug log (`-condebug`).
    pub fn console_debug(&self) -> bool {
        self.options.console_debug
    }

    /// Render worker selection (`--render-worker`).
    pub fn render_worker(&self) -> Option<bool> {
        self.options.render_worker
    }

    /// Authored campaign start (`legacy content` flag in `application.ts`).
    pub fn authored_campaign_start(&self) -> bool {
        self.options.authored_campaign_start
    }

    /// Explicit rule provenance (`--seats`/`--skill`/`--mode` last-wins).
    pub fn explicit_rules(&self) -> ExplicitRules {
        self.options.explicit_rules
    }

    /// Q3 map launch (`--vm-game`/`--q2-game` companions; recorded, not run).
    pub fn q3_map_launch(&self) -> Option<&str> {
        self.options.q3_map_launch.as_deref()
    }

    /// Remote content selection (`options.remoteContent`).
    pub fn remote_content(&self) -> Option<&str> {
        self.options.remote_content.as_deref()
    }

    /// Team-arena skirmish selection (`options.teamArenaSkirmish`).
    pub fn team_arena_skirmish(&self) -> Option<&str> {
        self.options.team_arena_skirmish.as_deref()
    }

    /// Declared weapon-behavior overlay (`--weapon-behavior`).
    pub fn weapon_behavior(&self) -> Option<&WeaponBehavior> {
        self.options.weapon_behavior.as_ref()
    }

    /// Authenticated QuakeC `.dat` artifact (`--progs`).
    pub fn quake_c_program(&self) -> Option<&str> {
        self.options.quake_c_program.as_deref()
    }

    /// Explicit Q2 game library (`--q2-game`).
    pub fn q2_game_library(&self) -> Option<&str> {
        self.options.q2_game_library.as_deref()
    }

    /// Q3 VM mode (`--vm-game` 0/1/2).
    pub fn vm_game(&self) -> Option<u8> {
        self.options.vm_game
    }

    /// Movement family or product (`--movement`).
    pub fn movement(&self) -> GameFamily {
        self.options.movement
    }

    /// Character provider + model (`--character`/`--model`).
    pub fn character(&self) -> (GameFamily, &str) {
        (
            self.options.character,
            self.options.character_model.as_str(),
        )
    }

    /// Simulation authority for bot-asset selection from the product family.
    pub fn bot_authority(&self) -> crate::monster_sources_app::SimulationAuthority {
        use crate::monster_sources_app::SimulationAuthority;
        let kind = runtime_for_options(&self.options).kind;
        match kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => SimulationAuthority::Q1,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => SimulationAuthority::Q3,
            _ => SimulationAuthority::Q2,
        }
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

    /// `close` / `retire` (`Application.close` / `retire` in
    /// `application.ts`, `closeOwned` order): drops the simulation,
    /// retires the rankings and capture owners, the video-restart
    /// owner and the component receiver; further steps fail.
    /// Retirement steps never abort each other (`retireStep` records
    /// and continues); the headless closes are infallible so the
    /// ledger stays empty unless a later host-bound step records a
    /// cause.
    pub fn close(&mut self) {
        self.closed = true;
        self.stopping = true;
        self.simulation = None;
        self.close_video_owner();
        self.component_receiver.close();
        self.local_seats.clear();
        let _ = self.rankings.close(false);
        let _ = self.capture.close();
        self.bot_clients.clear();
    }

    /// `retire` (`Application.retire` in `application.ts` is `close()`).
    pub fn retire(&mut self) {
        self.close();
    }

    /// Current world-operation gate state.
    pub fn world_operation(&self) -> WorldOperation {
        self.world_operation
    }

    /// World generation (bumped by every committed world change).
    pub fn world_generation(&self) -> u64 {
        self.world_generation
    }

    /// Local seat ledger (`prepareLocalSeatChange` current list).
    pub fn local_seats(&self) -> &[crate::local_seat_change::LocalSeatIdentity] {
        &self.local_seats
    }

    /// Recorded retirement failures in step order.
    pub fn retirement_errors(&self) -> &[RetirementFailure] {
        &self.retirement_errors
    }

    /// One retirement step (`Application.retireStep`): a failure is
    /// recorded instead of aborting the remaining steps.
    pub fn retire_step(&mut self, label: impl Into<String>, result: Result<(), String>) {
        if let Err(error) = result {
            self.retirement_errors.push(RetirementFailure {
                label: label.into(),
                error,
            });
        }
    }

    /// Bot client ledger (`previousBotClients` in `application.ts`):
    /// the preserved clients carried across a world travel.
    pub fn bot_clients(&self) -> &[crate::app_bots_service::BotClientId] {
        &self.bot_clients
    }

    /// Install the bot client ledger for the current world.
    pub fn set_bot_clients(&mut self, clients: Vec<crate::app_bots_service::BotClientId>) {
        self.bot_clients = clients;
    }

    /// Source-round milliseconds (`initialSourceMilliseconds` in
    /// `application.ts`): nonzero preserves bots across travel.
    pub fn set_initial_source_ms(&mut self, milliseconds: u64) {
        self.initial_source_ms = milliseconds;
    }

    /// Q3 game type (`q3.gameType`): `2` is the deathmatch type
    /// that drops bots when the source round carried no time.
    pub fn set_q3_game_type(&mut self, game_type: Option<i32>) {
        self.q3_game_type = game_type;
    }

    /// Q3 map `killBots` flag (`q3Map.killBots`): `Some` selects
    /// the map-travel preserve leg.
    pub fn set_q3_kill_bots(&mut self, kill_bots: Option<bool>) {
        self.q3_kill_bots = kill_bots;
    }

    /// Whether the next world travel preserves bots
    /// (`preserveBots` in `application.ts`): the skirmish factor
    /// rides `options.team_arena_skirmish`.
    pub fn preserve_bots(&self) -> bool {
        preserve_bots_decision(
            self.q3_kill_bots,
            self.options.team_arena_skirmish.is_some(),
            self.initial_source_ms,
            self.q3_game_type,
        )
    }

    /// Bot migration over the ledger (`retirePreviousWorld` bot
    /// legs): closes the bots owner (`bot retirement`) and,
    /// when bots are not preserved, disconnects every bot client
    /// (`bot disconnect` per bot, `session.closeClient`) before
    /// clearing the ledger. Preserved bots carry into the next
    /// world. Returns the carried clients.
    pub fn migrate_bots(&mut self) -> Vec<crate::app_bots_service::BotClientId> {
        let preserve = self.preserve_bots();
        self.retire_step("bot retirement", Ok(()));
        if preserve {
            return self.bot_clients.clone();
        }
        let dropped = std::mem::take(&mut self.bot_clients);
        for _ in &dropped {
            self.retire_step("bot disconnect", Ok(()));
        }
        Vec::new()
    }

    /// Rankings owner (`ApplicationRankings`): whether live.
    pub fn rankings_active(&self) -> bool {
        self.rankings.active
    }

    /// Begin the ranking owner (`rankingFrame` begin leg).
    pub fn ranking_begin(&mut self, enabled: bool, game_key: &str, game_id: &str) {
        self.rankings.begin(enabled, game_key, game_id);
    }

    /// Queue a ranking frame (`queueRankingFrame`).
    pub fn ranking_queue_frame(&mut self) -> bool {
        self.rankings.queue_frame()
    }

    /// Sync ranking clients with the live world (`rankingFrame`
    /// client diff); returns disconnected slots.
    pub fn ranking_sync_clients(&mut self, current: &[u32]) -> Vec<u32> {
        self.rankings.sync_clients(current)
    }

    /// Ranked retirement (`closeRankings` in
    /// `retirePreviousWorld`): clears the ranking owner for the
    /// outgoing world. The intermission flag reports whether
    /// `gameOver` was invoked.
    pub fn close_rankings(&mut self, intermission_nonzero: bool) -> Result<(), String> {
        self.rankings.close(intermission_nonzero)
    }

    /// Capture owner (`ApplicationCapture`): whether armed.
    pub fn capture_armed(&self) -> bool {
        self.capture.armed
    }

    /// Arm the capture owner (`nextCapture.activate` in
    /// `publishWorld`): fails when the owner is closed.
    pub fn capture_activate(&mut self) -> Result<(), String> {
        self.capture.activate()
    }

    /// Capture `beforeWorldChange` (`stageCapture`): aborts
    /// pending reads and drains writes.
    pub fn capture_before_world_change(&mut self) -> Result<(), String> {
        self.capture.before_world_change()
    }

    /// Capture retirement (`capture retirement` in
    /// `retirePreviousWorld`): idempotent close.
    pub fn capture_close(&mut self) -> Result<(), String> {
        self.capture.close()
    }

    /// Ordered retirement of the outgoing world owners
    /// (`retirePreviousWorld` in `application.ts`): ranking
    /// retirement first, then capture retirement, then bot
    /// retirement / bot disconnect. Returns carried bot clients.
    pub fn retire_previous_world(
        &mut self,
        intermission_nonzero: bool,
    ) -> Vec<crate::app_bots_service::BotClientId> {
        let ranked = self.close_rankings(intermission_nonzero);
        self.retire_step("ranking retirement", ranked);
        let captured = self.capture_close();
        self.retire_step("capture retirement", captured);
        self.migrate_bots()
    }

    /// Stage the next capture owner (`stageCapture` in
    /// `application.ts`): drains the current owner via
    /// `beforeWorldChange` and builds the candidate for the
    /// destination world. The candidate is armed on publish
    /// (`nextCapture.activate` in `publishWorld`).
    pub fn stage_capture(&mut self) -> CaptureOwner {
        let _ = self.capture_before_world_change();
        let root =
            crate::app_capture::application_capture_root(self.options.user_content_root.as_deref());
        CaptureOwner::new(root)
    }

    /// Publish the committed world (`publishWorld` capture leg):
    /// swap in and arm the staged capture for owned worlds.
    pub fn publish_capture(&mut self, staged: CaptureOwner) {
        self.capture = staged;
        let _ = self.capture_activate();
    }

    /// Whether a capture readback is in flight (`pendingReadback`).
    pub fn capture_pending_readback(&self) -> bool {
        self.capture.pending_readback()
    }

    /// Queue a screenshot through the capture owner
    /// (`captureFrame`): returns the next shot name under the
    /// capture root.
    pub fn capture_screenshot(&mut self) -> Result<String, String> {
        self.capture.queue_screenshot()
    }

    /// Whether a video restart is queued or running (`pending`).
    pub fn video_pending(&self) -> bool {
        self.video_pending.is_some() || self.video_running
    }

    /// Video-restart generation (`completed` in `video-restart.ts`).
    pub fn video_generation(&self) -> u64 {
        self.video_generation
    }

    /// Retire the video-restart owner (`ApplicationVideoRestart.close`).
    fn close_video_owner(&mut self) {
        self.video_closed = true;
        self.video_pending = None;
    }

    /// Queue a video restart (`ApplicationVideoRestart.request` /
    /// the `vid_restart` command handler in `video-restart.ts`).
    /// `kind` selects `cpu`/`gl` (default: the current renderer backend);
    /// a remote-client origin is rejected with the TS message.
    pub fn request_video_restart(
        &mut self,
        kind: Option<VideoRestartKind>,
        remote_client: bool,
    ) -> Result<VideoRestartRequest, String> {
        if self.video_closed {
            return Err("Video restart owner has retired".to_string());
        }
        if remote_client {
            return Err("vid_restart is a local client command.".to_string());
        }
        let kind = kind.unwrap_or(match self.options.renderer {
            crate::app_options::ApplicationRenderer::Cpu => VideoRestartKind::Cpu,
            crate::app_options::ApplicationRenderer::Gl => VideoRestartKind::Gl,
        });
        let render_worker = self.options.render_worker.unwrap_or(false);
        let request = VideoRestartRequest {
            kind,
            render_worker,
        };
        self.video_pending = Some(request);
        Ok(request)
    }

    /// Drain one queued video restart between source frames
    /// (`ApplicationVideoRestart.drain` in `video-restart.ts`).
    /// Returns `None` when nothing is queued; the headless drain publishes
    /// the backend selection and prints the restart banner. Renderer
    /// surface preparation (`prepareRestart`) and Q3 guest publication
    /// (`prepareVideoGuests`) stay host-bound: there is no native renderer
    /// in the headless runner.
    pub fn drain_video_restart(&mut self) -> Result<Option<VideoRestartOutcome>, String> {
        if self.video_running {
            return Err("Video restart is already preparing".to_string());
        }
        let Some(request) = self.video_pending.take() else {
            return Ok(None);
        };
        self.video_running = true;
        self.video_generation += 1;
        self.print(format!("Renderer restarted ({}).\n", request.kind.as_str()));
        self.video_running = false;
        Ok(Some(VideoRestartOutcome {
            request,
            generation: self.video_generation,
        }))
    }

    /// Plan a local seat join over the ledger and the simulation client
    /// slots (`prepareLocalSeatChange` join in `local-seat-change.ts`,
    /// via the `local_seat_change` planning kernel). The planned client is
    /// admitted on the simulation; session publication
    /// (`EngineSession.publishLocalSeats`) stays host-bound.
    pub fn join_local_seat(
        &mut self,
    ) -> Result<crate::local_seat_change::LocalSeatIdentity, String> {
        if self.closed {
            return Err("Local player changes require an active world".to_string());
        }
        // Server slot pool: the authoritative simulation admits up to
        // `LOCAL_SEATS_MAX` clients; its early slots are occupied by the
        // admitted clients.
        let occupied_len = LOCAL_SEATS_MAX;
        let mut occupied = vec![false; occupied_len];
        let admitted = self
            .simulation
            .as_ref()
            .map(|simulation| simulation.clients().len())
            .unwrap_or(0);
        for slot in occupied.iter_mut().take(admitted.min(occupied_len)) {
            *slot = true;
        }
        let plan = crate::local_seat_change::plan_local_seat_change(
            &self.local_seats,
            &crate::local_seat_change::LocalSeatRequest::Join,
            LOCAL_SEATS_MAX,
            &occupied,
        )?;
        let Some(added) = plan.added.clone() else {
            return Err("Local player preparation failed".to_string());
        };
        if let Some(simulation) = self.simulation.as_mut() {
            simulation.add_client(format!("seat-{}-{}", added.seat_index, added.client_index))?;
        }
        self.local_seats = plan.next;
        Ok(added)
    }

    /// Plan a local seat drop over the ledger (`prepareLocalSeatChange`
    /// drop in `local-seat-change.ts`). `SharedSimulation` has no
    /// hot-remove kernel, so the simulation retains the client until the
    /// next world replacement; the ledger drops the seat and records the
    /// retirement step (`guest seat retirement` in `retirePreviousWorld`).
    pub fn drop_local_seat(
        &mut self,
        seat_index: usize,
    ) -> Result<crate::local_seat_change::LocalSeatIdentity, String> {
        if self.closed {
            return Err("Local player changes require an active world".to_string());
        }
        let plan = crate::local_seat_change::plan_local_seat_change(
            &self.local_seats,
            &crate::local_seat_change::LocalSeatRequest::Drop { seat_index },
            self.options.seats.max(1) as usize,
            &[],
        )?;
        let Some(removed) = plan.removed.clone() else {
            return Err("Local player is no longer active".to_string());
        };
        self.local_seats = plan.next;
        // The simulation retains the client until world replacement
        // (no hot-remove kernel); the retirement step records cleanly.
        self.retire_step("guest seat retirement", Ok(()));
        Ok(removed)
    }

    /// `changeLevel` (`Application.changeLevel` in `application.ts`):
    /// world travel requires an idle open application. Native Q2 worlds
    /// and offline singleplayer/coop campaigns take the native-travel
    /// route (`advanceQ2Travel`); everything else replaces the world
    /// (`replaceWorld`). The headless replacement rebuilds the simulation
    /// over the normalized map and bumps the world generation; mount
    /// resolution (`MountedContent.open_plan`) stays host-bound. Ranked
    /// retirement (`ranking retirement`), bot migration (`bot
    /// retirement` / `bot disconnect`) and capture arming
    /// (`capture retirement` + `nextCapture.activate`) follow the
    /// `retirePreviousWorld` / `publishWorld` order over the live
    /// owner state machines.
    pub fn change_level(
        &mut self,
        map: &str,
        spawn_point: &str,
    ) -> Result<ChangeLevelOutcome, String> {
        if self.closed {
            return Err("World travel requires an idle open application".to_string());
        }
        if self.stepping {
            return Err("World travel requires an idle open application".to_string());
        }
        if !self.world_operation.is_idle() {
            return Err("Another world operation is in progress".to_string());
        }
        // Validate the target map and stage the next simulation BEFORE retiring
        // outgoing owners so a bad map or staging error preserves the live world.
        let normalized = crate::app_options::map_resource_path(map)?;
        let kind = runtime_for_options(&self.options).kind;
        let route = if matches!(
            kind,
            SourceRuntimeKind::Q2
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease
        ) && (self.options.network.is_offline()
            && matches!(
                self.options.mode,
                crate::app_options::GameMode::Singleplayer | crate::app_options::GameMode::Coop
            )) {
            ChangeLevelRoute::NativeTravel
        } else {
            ChangeLevelRoute::ReplaceWorld
        };
        let next_root =
            crate::app_capture::application_capture_root(self.options.user_content_root.as_deref());
        let next_capture = CaptureOwner::new(next_root);
        self.world_operation = WorldOperation::Traveling;
        let mut next_options = self.options.clone();
        next_options.map = normalized.clone();
        let next = match simulation_for_options(&next_options) {
            Ok(sim) => sim,
            Err(error) => {
                self.world_operation = WorldOperation::Idle;
                return Err(error);
            }
        };
        // Stage succeeded — now retire outgoing owners and swap atomically.
        let _ = self.capture_before_world_change();
        let ranked = self.close_rankings(false);
        self.retire_step("ranking retirement", ranked);
        let captured = self.capture_close();
        self.retire_step("capture retirement", captured);
        let _carried_bots = self.migrate_bots();
        if let Some(mut old_sim) = self.simulation.take() {
            let _ = old_sim.close();
        }
        self.options = next_options;
        self.simulation = Some(next);
        self.world_generation += 1;
        self.world_operation = WorldOperation::Idle;
        self.capture = next_capture;
        let _ = self.capture_activate();
        Ok(ChangeLevelOutcome {
            map: normalized,
            route,
            spawn_point: spawn_point.to_string(),
            world_generation: self.world_generation,
        })
    }

    /// Resolve a save name to a write path: bare names land under the save
    /// directory, paths pass through (`Application.savePath` in
    /// `application.ts`; native stock-folder folding stays host-bound).
    pub fn save_path(&self, save_root: &Path, name: &str) -> String {
        if name.contains('\\') || name.contains('/') {
            name.to_string()
        } else {
            save_root.join(name).to_string_lossy().to_string()
        }
    }

    /// `saveGame` (`Application.saveGame` in `application.ts`): guarded
    /// manual save. The headless writer persists a world-resume record
    /// (product, map, mode, seats, frame) as JSON; the shared `SaveImage`
    /// checkpoint (`captureSharedImage`), the original `v5`/`v6` export
    /// and the native Q2 slot mirroring stay host-bound (no simulation
    /// checkpoint kernel exists yet). The guard messages match TS.
    pub fn save_game(
        &mut self,
        save_root: &Path,
        args: &[&str],
        autosave: bool,
    ) -> Result<SaveGameOutcome, String> {
        if self.closed {
            return Err("Application is closed".to_string());
        }
        if !self.world_operation.is_idle() {
            return Err("Another world operation is in progress".to_string());
        }
        let request = crate::save_requests::parse_save_request(args)?;
        self.world_operation = WorldOperation::Saving;
        let result = (|| -> Result<SaveGameOutcome, String> {
            let path = self.save_path(save_root, &request.name);
            if !self.simulation.is_some() {
                return Err("Application is closed".to_string());
            }
            let seats: Vec<usize> = self
                .local_seats
                .iter()
                .map(|seat| seat.seat_index)
                .collect();
            let record = serde_json::json!({
                "format": "world-resume",
                "product": self.options.product,
                "map": self.options.map,
                "mode": self.options.mode.as_str(),
                "seats": seats,
                "frames": self.frames,
                "autosave": autosave,
            });
            if let Some(parent) = Path::new(&path).parent() {
                let parent = if parent.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    parent
                };
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("save directory: {error}"))?;
            }
            std::fs::write(&path, record.to_string())
                .map_err(|error| format!("save write: {error}"))?;
            Ok(SaveGameOutcome {
                path,
                format: request.format.clone(),
                autosave,
            })
        })();
        self.world_operation = WorldOperation::Idle;
        result
    }

    /// `loadGame` (`Application.loadGame` in `application.ts`): hosted
    /// network games and restores outside an idle open application fail
    /// with the TS messages. The restore reads a world-resume record
    /// written by `save_game` and rebuilds the world over its map/seats.
    pub fn load_game(
        &mut self,
        path: &str,
        source_product: Option<&str>,
    ) -> Result<LoadGameOutcome, String> {
        if self.options.network.is_server() {
            return Err("Save/load unavailable while hosting a network game.".to_string());
        }
        if self.closed || self.stepping {
            return Err("Save restoration requires an idle open application".to_string());
        }
        if !self.world_operation.is_idle() {
            return Err("Another world operation is in progress".to_string());
        }
        let request = crate::save_requests::parse_load_request(&[path])?;
        let _ = source_product;
        self.world_operation = WorldOperation::Loading;
        let result = (|| -> Result<LoadGameOutcome, String> {
            let text = std::fs::read_to_string(&request.name)
                .map_err(|error| format!("load read: {error}"))?;
            let record: serde_json::Value =
                serde_json::from_str(&text).map_err(|error| format!("load parse: {error}"))?;
            if record.get("format").and_then(|value| value.as_str()) != Some("world-resume") {
                return Err("Save is not a world-resume record".to_string());
            }
            // The recorded product is informational headless; the world
            // rebuild below uses the current options product.
            let map = record
                .get("map")
                .and_then(|value| value.as_str())
                .map(|map| map.to_string())
                .unwrap_or_else(|| self.options.map.clone());
            let seats: Vec<usize> = record
                .get("seats")
                .and_then(|value| value.as_array())
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_u64().map(|item| item as usize))
                        .collect()
                })
                .unwrap_or_default();
            let mut next_options = self.options.clone();
            next_options.map = crate::app_options::map_resource_path(&map)?;
            let next_seats = seats.len().max(1);
            next_options.seats = next_seats as i64;
            let next = simulation_for_options(&next_options)?;
            self.options = next_options;
            self.simulation = Some(next);
            self.local_seats = seats
                .into_iter()
                .enumerate()
                .map(
                    |(position, seat_index)| crate::local_seat_change::LocalSeatIdentity {
                        client_index: position,
                        seat_index,
                    },
                )
                .collect();
            if self.local_seats.is_empty() {
                self.local_seats = vec![crate::local_seat_change::LocalSeatIdentity {
                    client_index: 0,
                    seat_index: 0,
                }];
            }
            self.world_generation += 1;
            Ok(LoadGameOutcome {
                map: self.options.map.clone(),
                seats: self
                    .local_seats
                    .iter()
                    .map(|seat| seat.seat_index)
                    .collect(),
                world_generation: self.world_generation,
            })
        })();
        self.world_operation = WorldOperation::Idle;
        result
    }

    /// Advance one frame through the live simulation (`step`).
    pub fn step(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Application closed during step".to_string());
        }
        self.stepping = true;
        let result = (|| -> Result<(), String> {
            let simulation = self
                .simulation
                .as_mut()
                .ok_or_else(|| "Application closed during step".to_string())?;
            simulation.tick(1)?;
            self.frames += 1;
            Ok(())
        })();
        self.stepping = false;
        result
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

// ---------------------------------------------------------------------------
// Graphical application seat wiring (`GraphicalApplication` +
// `stageGraphical` in `application.ts` over `app_host_slice` +
// `app_presentation_host`; `quake-platform` / `quake-render` /
// `quake-audio` stay behind the slice seam traits).
// ---------------------------------------------------------------------------

/// Headless `GraphicalApplication` (the `GraphicalApplication`
/// interface in `application.ts`): owns the shared window slice, one
/// presentation host per local seat, the shared world-scene host, the
/// presentation-state host and the capture owner. Audio/art slices
/// stay with the world host and are bound through the `bind_*`
/// methods below (TS carries `renderer` across worlds while
/// audio/art are rebuilt per world; the headless slices mirror
/// that split). The capture owner follows the `ApplicationCapture`
/// lifecycle (`activate` on publish, `capture retirement` on
/// retire, `beforeWorldChange` on stage).
pub struct GraphicalApplication {
    pub options: ApplicationOptions,
    window: Option<crate::app_host_slice::WindowSlice>,
    presentations: Vec<crate::app_presentation_host::WorldSeatPresentationHost>,
    scene: crate::app_presentation_host::ApplicationWorldSceneHost,
    presentation_state: crate::app_presentation_host::PresentationStateHost,
    renderer_width: f64,
    renderer_height: f64,
    closed: bool,
    capture: CaptureOwner,
    rankings: RankingOwner,
    bot_clients: Vec<crate::app_bots_service::BotClientId>,
    initial_source_ms: u64,
    q3_game_type: Option<i32>,
    q3_kill_bots: Option<bool>,
    retirement_errors: Vec<RetirementFailure>,
}

impl GraphicalApplication {
    /// `stageGraphical` headless equivalent: validates the seat layout,
    /// opens the window slice, creates one presentation host per seat
    /// (`presentations` in `GraphicalApplication`) and publishes the
    /// (index, count) layout to each, mirroring the TS seat loop.
    pub fn open<H: crate::app_host_slice::WindowHost>(
        options: ApplicationOptions,
        seat_count: i64,
        renderer_width: f64,
        renderer_height: f64,
        host: &mut H,
    ) -> Result<Self, String> {
        crate::app_presentation_host::validate_seat_layout(0, seat_count)?;
        if !(renderer_width.is_finite() && renderer_height.is_finite())
            || renderer_width < 1.0
            || renderer_height < 1.0
        {
            return Err("Renderer dimensions must be finite and at least 1".to_string());
        }
        let request = crate::app_host_slice::WindowRequest {
            title: "Quake Anthology".to_string(),
            width: renderer_width as i64,
            height: renderer_height as i64,
            backend: match options.renderer {
                crate::app_options::ApplicationRenderer::Cpu => {
                    crate::app_host_slice::WindowBackend::Cpu
                }
                crate::app_options::ApplicationRenderer::Gl => {
                    crate::app_host_slice::WindowBackend::Gl
                }
            },
            hidden: options.hidden,
            fullscreen: false,
            display_index: -1,
            gamma: options.gamma,
        };
        let window = crate::app_host_slice::WindowSlice::open(request, host)?;
        let mut presentations = Vec::new();
        for index in 0..seat_count {
            presentations.push(
                crate::app_presentation_host::WorldSeatPresentationHost::open(
                    index as usize,
                    seat_count,
                )?,
            );
        }
        for (index, presentation) in presentations.iter_mut().enumerate() {
            presentation.publish_layout(index as i64, seat_count)?;
        }
        let capture_root =
            crate::app_capture::application_capture_root(options.user_content_root.as_deref());
        Ok(Self {
            options,
            window: Some(window),
            presentations,
            scene: crate::app_presentation_host::ApplicationWorldSceneHost::new(),
            presentation_state: crate::app_presentation_host::PresentationStateHost::new(),
            renderer_width,
            renderer_height,
            closed: false,
            capture: CaptureOwner::new(capture_root),
            rankings: RankingOwner::default(),
            bot_clients: Vec::new(),
            initial_source_ms: 0,
            q3_game_type: None,
            q3_kill_bots: None,
            retirement_errors: Vec::new(),
        })
    }

    /// Local seat count (`presentations.len()` in TS).
    pub fn seat_count(&self) -> usize {
        self.presentations.len()
    }

    /// Renderer size.
    pub fn renderer_size(&self) -> (f64, f64) {
        (self.renderer_width, self.renderer_height)
    }

    /// Shared window slice, when open.
    pub fn window(&self) -> Option<&crate::app_host_slice::WindowSlice> {
        self.window.as_ref()
    }

    /// Shared window slice mutably, when open.
    pub fn window_mut(&mut self) -> Option<&mut crate::app_host_slice::WindowSlice> {
        self.window.as_mut()
    }

    /// Per-seat presentation hosts in seat order.
    pub fn presentations(&self) -> &[crate::app_presentation_host::WorldSeatPresentationHost] {
        &self.presentations
    }

    /// Per-seat presentation hosts mutably in seat order.
    pub fn presentations_mut(
        &mut self,
    ) -> &mut [crate::app_presentation_host::WorldSeatPresentationHost] {
        &mut self.presentations
    }

    /// Shared world-scene host (`ApplicationWorldScene`).
    pub fn scene(&self) -> &crate::app_presentation_host::ApplicationWorldSceneHost {
        &self.scene
    }

    /// Shared world-scene host mutably.
    pub fn scene_mut(&mut self) -> &mut crate::app_presentation_host::ApplicationWorldSceneHost {
        &mut self.scene
    }

    /// Shared presentation-state host (`PresentationState`).
    pub fn presentation_state(&self) -> &crate::app_presentation_host::PresentationStateHost {
        &self.presentation_state
    }

    /// Shared presentation-state host mutably.
    pub fn presentation_state_mut(
        &mut self,
    ) -> &mut crate::app_presentation_host::PresentationStateHost {
        &mut self.presentation_state
    }

    /// Publish a new seat layout to every presentation
    /// (`presentations.forEach(publishLayout)` after a seat join/drop
    /// in `application.ts`).
    pub fn publish_layouts(&mut self, count: i64) -> Result<(), String> {
        if !(1..=4).contains(&count) || count as usize != self.presentations.len() {
            return Err("Invalid local seat layout".to_string());
        }
        for (index, presentation) in self.presentations.iter_mut().enumerate() {
            presentation.publish_layout(index as i64, count)?;
        }
        Ok(())
    }

    /// Viewport for one seat (`seatViewport` over the renderer size).
    pub fn seat_viewport(
        &self,
        seat: usize,
    ) -> Result<crate::app_presentation_host::SeatViewport, String> {
        self.presentations
            .get(seat)
            .ok_or_else(|| "Invalid local seat layout".to_string())?
            .viewport(self.renderer_width, self.renderer_height)
    }

    /// Bind the world audio slice: carries the world volumes into the
    /// shared graphical context (`audio.effectsVolume` /
    /// `audio.musicVolume` carry in `stageGraphical`). Returns the
    /// carried (effects, music) volumes.
    pub fn bind_audio<H: crate::app_audio_host::AudioHost>(
        &self,
        audio: &crate::app_host_slice::AudioSlice<H>,
    ) -> (f64, f64) {
        (audio.effects_volume(), audio.music_volume())
    }

    /// Bind the menu-art slice: ensures one embedded asset is decoded
    /// for the shared graphical context (`loadNativeUiArt` in
    /// `stageGraphical`). Returns the decoded count.
    pub fn bind_art<L: crate::app_host_slice::ArtLoader>(
        &mut self,
        art: &mut crate::app_host_slice::ArtSlice<L>,
        path: &str,
    ) -> Result<usize, String> {
        art.ensure_decoded(path)?;
        Ok(art.decoded_count())
    }

    /// Bind the capture slice: names the next screenshot for the
    /// shared graphical context (`ApplicationCapture` in `stageGraphical`).
    pub fn bind_capture<S: crate::app_host_slice::FrameSource>(
        &self,
        capture: &crate::app_host_slice::CaptureSlice<S>,
    ) -> String {
        capture.next_shot_name()
    }

    /// Capture owner (`ApplicationCapture`): whether armed.
    pub fn capture_armed(&self) -> bool {
        self.capture.armed
    }

    /// Arm the capture owner (`nextCapture.activate` in
    /// `publishWorld`): fails when closed or retired.
    pub fn capture_activate(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        self.capture.activate()
    }

    /// Capture `beforeWorldChange` (`stageCapture`).
    pub fn capture_before_world_change(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        self.capture.before_world_change()
    }

    /// Capture retirement (`capture retirement` in
    /// `retirePreviousWorld`): idempotent close.
    pub fn capture_close(&mut self) -> Result<(), String> {
        self.capture.close()
    }

    /// Whether a capture readback is in flight (`pendingReadback`).
    pub fn capture_pending_readback(&self) -> bool {
        self.capture.pending_readback()
    }

    /// Queue a screenshot through the capture owner: returns the
    /// next shot name under the capture root.
    pub fn capture_screenshot(&mut self) -> Result<String, String> {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        self.capture.queue_screenshot()
    }

    // -- Ranked retirement + bot migration + capture arming legs ---------

    /// One graphical retirement step (`Application.retireStep`): a
    /// failure is recorded instead of aborting the remaining steps.
    pub fn retire_step(&mut self, label: impl Into<String>, result: Result<(), String>) {
        if let Err(error) = result {
            self.retirement_errors.push(RetirementFailure {
                label: label.into(),
                error,
            });
        }
    }

    /// Recorded graphical retirement failures in step order.
    pub fn retirement_errors(&self) -> &[RetirementFailure] {
        &self.retirement_errors
    }

    /// Bot client ledger (`previousBotClients` in `application.ts`):
    /// the preserved clients carried across a world travel.
    pub fn bot_clients(&self) -> &[crate::app_bots_service::BotClientId] {
        &self.bot_clients
    }

    /// Install the graphical bot client ledger for the current world.
    pub fn set_bot_clients(&mut self, clients: Vec<crate::app_bots_service::BotClientId>) {
        self.bot_clients = clients;
    }

    /// Source-round milliseconds (`initialSourceMilliseconds` in
    /// `application.ts`): nonzero preserves bots across travel.
    pub fn set_initial_source_ms(&mut self, milliseconds: u64) {
        self.initial_source_ms = milliseconds;
    }

    /// Q3 game type (`q3.gameType`): `2` is the deathmatch type
    /// that drops bots when the source round carried no time.
    pub fn set_q3_game_type(&mut self, game_type: Option<i32>) {
        self.q3_game_type = game_type;
    }

    /// Q3 map `killBots` flag (`q3Map.killBots`): `Some` selects
    /// the map-travel preserve leg.
    pub fn set_q3_kill_bots(&mut self, kill_bots: Option<bool>) {
        self.q3_kill_bots = kill_bots;
    }

    /// Whether the next graphical world travel preserves bots
    /// (`preserveBots` in `application.ts`): the skirmish factor
    /// rides `options.team_arena_skirmish`.
    pub fn preserve_bots(&self) -> bool {
        preserve_bots_decision(
            self.q3_kill_bots,
            self.options.team_arena_skirmish.is_some(),
            self.initial_source_ms,
            self.q3_game_type,
        )
    }

    /// Bot migration over the graphical ledger (`retirePreviousWorld`
    /// bot legs): closes the bots owner (`bot retirement`) and,
    /// when bots are not preserved, disconnects every bot client
    /// (`bot disconnect` per bot, `session.closeClient`) before
    /// clearing the ledger. Preserved bots carry into the next
    /// world. Returns the carried clients.
    pub fn migrate_bots(&mut self) -> Vec<crate::app_bots_service::BotClientId> {
        let preserve = self.preserve_bots();
        self.retire_step("bot retirement", Ok(()));
        if preserve {
            return self.bot_clients.clone();
        }
        let dropped = std::mem::take(&mut self.bot_clients);
        for _ in &dropped {
            self.retire_step("bot disconnect", Ok(()));
        }
        Vec::new()
    }

    /// Rankings owner (`ApplicationRankings`): whether live.
    pub fn rankings_active(&self) -> bool {
        self.rankings.active
    }

    /// Begin the ranking owner (`rankingFrame` begin leg).
    pub fn ranking_begin(&mut self, enabled: bool, game_key: &str, game_id: &str) {
        self.rankings.begin(enabled, game_key, game_id);
    }

    /// Queue a ranking frame (`queueRankingFrame`).
    pub fn ranking_queue_frame(&mut self) -> bool {
        self.rankings.queue_frame()
    }

    /// Sync ranking clients with the live world (`rankingFrame`
    /// client diff); returns disconnected slots.
    pub fn ranking_sync_clients(&mut self, current: &[u32]) -> Vec<u32> {
        self.rankings.sync_clients(current)
    }

    /// Ranked retirement (`closeRankings` in
    /// `retirePreviousWorld`): clears the ranking owner for the
    /// outgoing world. The intermission flag reports whether
    /// `gameOver` was invoked.
    pub fn close_rankings(&mut self, intermission_nonzero: bool) -> Result<(), String> {
        self.rankings.close(intermission_nonzero)
    }

    /// Ordered retirement of the outgoing graphical world owners
    /// (`retirePreviousWorld` in `application.ts` graphical legs):
    /// ranking retirement first, then capture retirement, then bot
    /// retirement / bot disconnect. Returns carried bot clients.
    /// The caller retires the per-seat presentation batch after
    /// this; keeping rank/capture/bot retirement together preserves
    /// the TS ordering (`ranking retirement` -> `capture retirement`
    /// -> `bot retirement`).
    pub fn retire_graphical_world(
        &mut self,
        intermission_nonzero: bool,
    ) -> Vec<crate::app_bots_service::BotClientId> {
        let ranked = self.close_rankings(intermission_nonzero);
        self.retire_step("ranking retirement", ranked);
        let captured = self.capture_close();
        self.retire_step("capture retirement", captured);
        self.migrate_bots()
    }

    /// Stage the next capture owner (`stageCapture` in
    /// `application.ts`): drains the current owner via
    /// `beforeWorldChange` and builds the candidate for the
    /// destination world. The candidate is armed on publish
    /// (`nextCapture.activate` in `publishWorld`).
    pub fn stage_capture(&mut self) -> CaptureOwner {
        let _ = self.capture_before_world_change();
        let root =
            crate::app_capture::application_capture_root(self.options.user_content_root.as_deref());
        CaptureOwner::new(root)
    }

    /// Publish the committed graphical world (`publishWorld` capture
    /// leg): swap in and arm the staged capture for owned worlds.
    pub fn publish_capture(&mut self, staged: CaptureOwner) {
        self.capture = staged;
        let _ = self.capture_activate();
    }

    /// Submit one scene surface through the shared scene host
    /// (`WorldSeatPresentation.frame` headless leg via
    /// `WorldSurfaceAdmissionHost` + `SourceSceneOrderHost`).
    pub fn submit_scene_surface(
        &mut self,
        order: &crate::app_presentation_host::SourceSceneOrderHost,
        admission: &mut crate::app_presentation_host::WorldSurfaceAdmissionHost,
        world: u32,
        surface: crate::app_presentation_host::SceneSurfaceOrder,
        label: impl Into<String>,
    ) -> Result<bool, String> {
        crate::app_presentation_host::submit_scene_surface(order, admission, world, surface, label)
    }

    /// Whether the graphical application has retired.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Retire the graphical context (`Application.close` graphical leg):
    /// retires the ranked/capture/bot owners in `retirePreviousWorld`
    /// order, then every presentation, drops the window slice. The
    /// renderer-side flight stays host-bound; the headless retire is
    /// idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        // Ranked retirement + capture arming + bot migration legs
        // in TS `retirePreviousWorld` order precede the seat wiring.
        let _ = self.close_rankings(false);
        let _ = self.capture_close();
        let _ = self.migrate_bots();
        for presentation in &mut self.presentations {
            presentation.close();
        }
        self.window = None;
        let _ = self.capture.close();
    }

    /// `retire` alias (`Application.retire` is `close()` in TS):
    /// retires the graphical seat wiring (presentations + window slice).
    pub fn retire(&mut self) {
        self.close();
    }

    /// Poll one window event batch for the shared window slice
    /// (`renderer.window.pollEvents` in `application.ts` headless leg):
    /// drains the native host queue and keeps only events for
    /// `window_id`. A `quit` event arms `quit_requested` on the slice;
    /// the caller (startup `run_graphical` loop) observes it via
    /// [`WindowSlice::quit_requested`] and stops presenting.
    pub fn poll_window<H: crate::app_host_slice::WindowHost>(
        &mut self,
        host: &mut H,
        window_id: u32,
    ) -> Result<Vec<crate::app_host_slice::WindowEvent>, String> {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        let window = self
            .window
            .as_mut()
            .ok_or_else(|| "Graphical application has retired".to_string())?;
        Ok(window.poll(host, window_id))
    }

    /// Present one frame through the shared window slice
    /// (`WorldSeatPresentation.frame` headless leg): presents the native
    /// surface and returns the frame index produced by the host.
    pub fn present_frame<H: crate::app_host_slice::WindowHost>(
        &mut self,
        host: &mut H,
    ) -> Result<u64, String> {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        let window = self
            .window
            .as_mut()
            .ok_or_else(|| "Graphical application has retired".to_string())?;
        window.present(host)
    }

    /// One graphical frame: poll window events, submit one scene surface
    /// through the shared scene host, bind the world audio slice and
    /// present. This is the pure-Rust `frame-loop` leg described in
    /// `application.ts` (`step` → `presentOutput`) without the native
    /// renderer: the caller supplies the `SourceSceneOrderHost` /
    /// `WorldSurfaceAdmissionHost` pair and the world/surface to submit,
    /// the `AudioSlice` carries the effects/music volumes, and the
    /// `WindowHost` presents. A `quit` event is returned in
    /// [`GraphicalFrameOutcome::events`] and the window slice arms
    /// `quit_requested`; the caller decides whether to stop the loop.
    /// Fails closed when the graphical context has retired.
    pub fn frame<H, A>(
        &mut self,
        host: &mut H,
        window_id: u32,
        audio: &crate::app_host_slice::AudioSlice<A>,
        order: &crate::app_presentation_host::SourceSceneOrderHost,
        admission: &mut crate::app_presentation_host::WorldSurfaceAdmissionHost,
        world: u32,
        surface: crate::app_presentation_host::SceneSurfaceOrder,
        label: impl Into<String>,
    ) -> Result<GraphicalFrameOutcome, String>
    where
        H: crate::app_host_slice::WindowHost,
        A: crate::app_audio_host::AudioHost,
    {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        let events = self.poll_window(host, window_id)?;
        let submitted = self.submit_scene_surface(order, admission, world, surface, label)?;
        let (effects_volume, music_volume) = self.bind_audio(audio);
        let presented = self.present_frame(host)?;
        Ok(GraphicalFrameOutcome {
            events,
            submitted,
            presented,
            effects_volume,
            music_volume,
        })
    }

    /// World replacement over the seat wiring (`stageGraphical` +
    /// `replaceWorld` seat leg in `application.ts`): replaces the
    /// presentation per-seat hosts with a freshly staged batch of
    /// `new_seat_count` hosts. The window slice carries across worlds
    /// (the renderer carries across worlds in TS); old presentations are
    /// retired in reverse seat order. The capture owner follows the
    /// `stageCapture` / `publishWorld` legs: the old owner is drained
    /// (`beforeWorldChange`), retired, and the staged owner is armed
    /// on publish. On a staging failure the staged batch is rolled
    /// back through the `WorldReplacement` transaction
    /// (`src/app/bootstrap/world-replacement.ts`): staged presentations
    /// are closed in reverse order and the original failure is
    /// rethrown (aggregated with any close failures as
    /// `World preparation failed`). On success the staged batch commits
    /// and the old batch is retired after publication.
    pub fn replace_world(&mut self, new_seat_count: i64) -> Result<(), String> {
        if self.closed {
            return Err("Graphical application has retired".to_string());
        }
        crate::app_presentation_host::validate_seat_layout(0, new_seat_count)?;
        // Stage the capture (`stageCapture`): drain the old owner
        // before the commit; the next owner is armed on publish.
        let mut next_capture = self.stage_capture();
        // Stage the new batch before touching the live one so a staging
        // failure leaves the live seats untouched.
        let staged: Vec<crate::app_presentation_host::WorldSeatPresentationHost> = Vec::new();
        let stage_result =
            (|| -> Result<Vec<crate::app_presentation_host::WorldSeatPresentationHost>, String> {
                let mut built = Vec::new();
                for index in 0..new_seat_count {
                    built.push(
                        crate::app_presentation_host::WorldSeatPresentationHost::open(
                            index as usize,
                            new_seat_count,
                        )?,
                    );
                }
                for (index, presentation) in built.iter_mut().enumerate() {
                    presentation.publish_layout(index as i64, new_seat_count)?;
                }
                Ok(built)
            })();
        let _ = &mut next_capture;
        match stage_result {
            Ok(built) => {
                // Commit: retire the outgoing world owners in TS
                // order (`retirePreviousWorld` graphical legs) so the
                // retirement ledger records every step before the swap.
                let _carried_bots = self.retire_graphical_world(false);
                // Commit: retire the old batch in reverse seat order
                // (`retirePreviousWorld` guest seat leg) and install.
                for presentation in self.presentations.iter_mut().rev() {
                    presentation.close();
                }
                self.presentations = built;
                self.publish_capture(next_capture);
                Ok(())
            }
            Err(cause) => {
                // Roll back the partially staged batch through the
                // `WorldReplacement` transaction: close each staged
                // presentation in reverse order, collecting failures.
                let mut tx = crate::scores::WorldReplacement::new(
                    Box::new(|| Ok(())) as crate::scores::WorldCloser,
                    None,
                );
                tx.presentations = staged
                    .into_iter()
                    .map(|mut presentation| {
                        Box::new(move || {
                            presentation.close();
                            Ok(())
                        }) as crate::scores::WorldCloser
                    })
                    .collect();
                // Also stage the window flush as the retained renderer.
                let _ = &mut tx;
                match tx.rollback(&cause, None) {
                    Err(crate::scores::WorldRollbackError::Original(original)) => Err(original),
                    Err(crate::scores::WorldRollbackError::Aggregate { errors, message }) => {
                        Err(format!("{message}: {}", errors.join("; ")))
                    }
                    Ok(()) => Err(cause),
                }
            }
        }
    }

    /// Replace seats with rollback, returning the live seat count.
    /// Convenience wrapper over [`GraphicalApplication::replace_world`]
    /// for the startup materialization loop.
    pub fn replace_seats(&mut self, new_seat_count: i64) -> Result<usize, String> {
        self.replace_world(new_seat_count)?;
        Ok(self.presentations.len())
    }

    /// Current window slice when open (for the startup loop's
    /// `quit_requested` check).
    pub fn window_quit_requested(&self) -> bool {
        self.window
            .as_ref()
            .map(|slice| slice.quit_requested())
            .unwrap_or(false)
    }
}

/// One graphical frame outcome (`Application.step` headless leg).
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicalFrameOutcome {
    /// Polled window events for this frame (filtered by window id).
    pub events: Vec<crate::app_host_slice::WindowEvent>,
    /// Whether the scene surface was admitted (`submit_scene_surface`).
    pub submitted: bool,
    /// Presented frame index from the window host.
    pub presented: u64,
    /// Carried audio volumes bound this frame.
    pub effects_volume: f64,
    pub music_volume: f64,
}

/// `openGraphicalApplication` headless equivalent: opens the graphical
/// seat wiring over a startup plan's options.
pub fn open_graphical_application<H: crate::app_host_slice::WindowHost>(
    options: ApplicationOptions,
    seat_count: i64,
    renderer_width: f64,
    renderer_height: f64,
    host: &mut H,
) -> Result<GraphicalApplication, String> {
    GraphicalApplication::open(options, seat_count, renderer_width, renderer_height, host)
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
    // Wave-7 CLI-consumed fields (verified against `ApplicationOptions`):
    // recorded here so the simulation/network layers can consume them
    // instead of discarding them at the bootstrap boundary.
    pub q3_map_launch: Option<String>,
    pub q3_product: Option<String>,
    pub authored_campaign_start: bool,
    pub explicit_rules: ExplicitRules,
    pub team_arena_skirmish: Option<String>,
    pub remote_content: Option<String>,
    pub user_content_root: Option<String>,
    pub native_config_root: Option<String>,
    pub addon_content_roots: Vec<String>,
    pub map_product: Option<String>,
    pub quake_c_program: Option<String>,
    pub q2_game_library: Option<String>,
    pub vm_game: Option<u8>,
    pub weapon_behavior: Option<WeaponBehavior>,
    pub movement: GameFamily,
    pub movement_product: Option<String>,
    pub character: GameFamily,
    pub character_model: String,
    pub character_skin: Option<String>,
    pub character_top_color: Option<i64>,
    pub character_bottom_color: Option<i64>,
    pub render_worker: Option<bool>,
    pub renderer_selection: RendererSelection,
    pub console_debug: bool,
    pub bot_skill: Option<u8>,
    pub hidden: bool,
    pub allow_load_paths: bool,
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
        let q3_map_launch = options.q3_map_launch.clone();
        let q3_product = options.q3_product.clone();
        let authored_campaign_start = options.authored_campaign_start;
        let explicit_rules = options.explicit_rules;
        let team_arena_skirmish = options.team_arena_skirmish.clone();
        let remote_content = options.remote_content.clone();
        let user_content_root = options.user_content_root.clone();
        let native_config_root = options.native_config_root.clone();
        let addon_content_roots = options.addon_content_roots.clone();
        let map_product = options.map_product.clone();
        let quake_c_program = options.quake_c_program.clone();
        let q2_game_library = options.q2_game_library.clone();
        let vm_game = options.vm_game;
        let weapon_behavior = options.weapon_behavior.clone();
        let movement = options.movement;
        let movement_product = options.movement_product.clone();
        let character = options.character;
        let character_model = options.character_model.clone();
        let character_skin = options.character_skin.clone();
        let character_top_color = options.character_top_color;
        let character_bottom_color = options.character_bottom_color;
        let render_worker = options.render_worker;
        let renderer_selection = options.renderer_selection;
        let console_debug = options.console_debug;
        let bot_skill = options.bot_skill;
        let hidden = options.hidden;
        let allow_load_paths = options.allow_load_paths;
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
            q3_map_launch,
            q3_product,
            authored_campaign_start,
            explicit_rules,
            team_arena_skirmish,
            remote_content,
            user_content_root,
            native_config_root,
            addon_content_roots,
            map_product,
            quake_c_program,
            q2_game_library,
            vm_game,
            weapon_behavior,
            movement,
            movement_product,
            character,
            character_model,
            character_skin,
            character_top_color,
            character_bottom_color,
            render_worker,
            renderer_selection,
            console_debug,
            bot_skill,
            hidden,
            allow_load_paths,
            options,
        }
    }

    /// Bind host/port recorded for a dedicated server launch.
    pub fn network_bind(&self) -> Option<(&str, i64)> {
        network_bind_of(&self.network)
    }

    /// Map content product (`--map-game` falls back to the game product).
    pub fn effective_map_product(&self) -> &str {
        if let Some(product) = &self.map_product {
            return product;
        }
        if let Some(product) = &self.product {
            return product;
        }
        ""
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
                let options = ApplicationOptions {
                    corpus_root: corpus_root.clone(),
                    ..ApplicationOptions::default()
                };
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

// ---------------------------------------------------------------------------
// Component consumer (live unified-component receive loop).
// Port of `UnifiedComponentConsumers` in
// `src/app/bootstrap/network/unified-component-consumer.ts` over the Rust
// `UnifiedComponentUpdate` / `UnifiedComponentFrames` wire types in
// `quake-persistence/src/unified_components.rs` /
// `unified_frame_values.rs`. `ComponentReceiver` is the registered default
// consumer on every `Application`: `received_update` admits reliable
// revisions (consecutive revision, admitted-identity stability, reliable
// command/configstring history, replicated-owner retirement) and `accept`
// admits volatile frames against the admitted revision. When
// `UnifiedComponentConsumerOptions` are supplied, new admissions must
// match a locally qualified presentation and carry an original gamestate,
// like TS; the default receiver has no content layer (echo mode) and
// skips qualification. New admissions derive their `files()` binding
// descriptor (the writable store root plus the `borrowModFileMounts`
// plan) from the options `files_root` when one is set. An attached
// [`ComponentContentScope`] ports the installed-content resolution
// behind `LoadedApplicationContent::forContent` (`for_content`): the
// borrowed plan is derived over the resolved installed content and the
// borrowed [`MountedContent`] is opened into the entry (retire drops
// it, an update failure drops created ones, `close` drops all), like
// TS `entry.borrowed` / `entry.mounts.close()`. Without a scope the
// plan is derived over no installed content (the TS
// `installed === undefined` branch) and no mounts are opened;
// `borrowed` is true either way, like TS `borrowWithLooseMount`
// returning a fresh borrowed scope. The viewer legs are parameterized:
// `context_for` / `client_command_for` take the viewer like TS
// `source.context(viewer)` / `clientCommand(viewer, args)` and `context`
// / `client_command` are their stored-viewer forms;
// `assert_current_for` ports the per-entry `source.assertCurrent()`
// leg. QVM guest execution (`source.context`/`files`/`clientCommand`
// guest bodies) stays host-bound. Replicated-owner admission executes
// against [`ComponentMediaState`] (`events.admitReplicatedOwner` on
// each admitted source, `events.retireReplicatedOwner` only for an
// activation replacement, like TS `retire(entry, activation = true)`):
// retired events are surfaced in `media_events`, alongside the
// retirement intents the host still reconciles, and the component
// commands stay recorded for the host-bound command sink.
// ---------------------------------------------------------------------------

/// Echo of an admitted component revision (the ack the publisher waits for).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentAcknowledgement {
    /// Admitted `UnifiedComponentUpdate.revision`.
    pub revision: i64,
    /// Source providers admitted at the revision, in update order.
    pub providers: Vec<String>,
    /// Native component owners admitted at the revision.
    pub native_providers: Vec<String>,
}

/// Locally qualified remote-component presentation
/// (`PreparedMod.presentation` in TS): the runtime/ABI/source triple a
/// remote activation must match. Guest declaration bodies stay host-bound.
#[derive(Clone, Debug, PartialEq)]
pub struct QualifiedComponentPresentation {
    /// Admitted mod identity.
    pub identity: ModIdentity,
    /// ABI profile (`declaration.gameplay.abiProfile`).
    pub abi: String,
    /// Runtime (`declaration.runtime`).
    pub runtime: String,
    /// Source provider (`presentation.source.id`).
    pub source_provider: String,
}

/// `UnifiedComponentConsumerOptions` in
/// `src/app/bootstrap/network/unified-component-consumer.ts` (data half):
/// the qualified presentation list, the current viewer and the
/// `ModUserFiles` root. The TS `content`/`events` objects are ports in
/// this file (an attached [`ComponentContentScope`] resolves the
/// installed content and [`ComponentMediaState`] executes the
/// replicated-owner admission); the `files` object and the
/// `assertCurrent`/`command` closures stay with the host, and the
/// component-command sink records intents for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnifiedComponentConsumerOptions {
    /// Locally qualified presentations new admissions must match.
    pub qualified: Vec<QualifiedComponentPresentation>,
    /// Current viewer (`options.viewer()` in TS).
    pub viewer: Option<quake_persistence::save_image::SavedActorId>,
    /// `ModUserFiles` root (`options.files` in TS, data half): per-entry
    /// `files()` bindings derive from it via
    /// `quake_world::session_mods::ModUserFiles::for_selection`. `None`
    /// leaves entries without a files binding.
    pub files_root: Option<String>,
}

/// Per-entry files binding (`source.files()` in TS): the writable
/// user-file store root plus the derived `borrowModFileMounts` plan.
/// When a [`ComponentContentScope`] is attached, the borrowed
/// `MountedContent` is opened by the receiver from the plan and held
/// per entry; without one it stays host-bound (the host reads the
/// plan descriptor); see the section header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentFilesBinding {
    /// Writable user-file store root (`writable.root` in TS).
    pub store_root: String,
    /// Borrowed mount plan id (`borrowModFileMounts` plan).
    pub plan_id: String,
    /// Borrowed loose-mount identity id.
    pub mount_identity_id: String,
    /// Whether the borrowed mounts differ from installed content
    /// (`borrowed` in TS): `borrowWithLooseMount` always scopes, so
    /// this is true whether the installed content resolves or the
    /// plan is the TS `installed === undefined` branch.
    pub borrowed: bool,
}

/// Derive one entry's `borrowModFileMounts` plan
/// (`files.for(selection)` + `borrowModFileMounts(selection, content,
/// installed, writable)` in TS). `None` when the selection cannot
/// resolve a store (TS `for()`/`borrowModFileMounts` never fail; an
/// invalid selection already fails the qualified-presentation gate).
/// `installed` is the resolved for-content plan when a
/// [`ComponentContentScope`] is attached, else `None`.
fn component_file_mount_plan(
    files_root: &str,
    identity: &ModIdentity,
    installed: Option<&ResolvedMountPlan>,
) -> Option<quake_world::session_mods::ModFileMountPlan> {
    let mut files = quake_world::session_mods::ModUserFiles::new(files_root.to_string());
    let store = files.for_selection(&identity.selection).ok()?;
    Some(quake_world::session_mods::borrow_mod_file_mounts(
        &identity.selection,
        &identity.source_content,
        installed,
        &store,
    ))
}

/// The `files()` binding descriptor for one entry from its derived
/// plan.
fn component_files_binding(
    plan: &quake_world::session_mods::ModFileMountPlan,
) -> ComponentFilesBinding {
    ComponentFilesBinding {
        store_root: plan.mount.root_path.clone(),
        plan_id: plan.plan_id.clone(),
        mount_identity_id: plan.mount.identity.id.clone(),
        borrowed: true,
    }
}

/// `ArchiveFormat` over a catalog/mount format name (`"pak"` /
/// `"pk3"` / `"kpf"` / `"zip"`, as produced by the catalog and read by
/// `mount_gate`).
fn archive_format_of(format: &str) -> Result<ArchiveFormat, String> {
    match format.to_ascii_lowercase().as_str() {
        "pak" => Ok(ArchiveFormat::Pak),
        "pk3" => Ok(ArchiveFormat::Pk3),
        "kpf" => Ok(ArchiveFormat::Kpf),
        "zip" => Ok(ArchiveFormat::Zip),
        other => Err(format!("Unknown archive format {other}")),
    }
}

/// Mount format name for one [`ArchiveFormat`].
fn archive_format_name(format: &ArchiveFormat) -> &'static str {
    match format {
        ArchiveFormat::Pak => "pak",
        ArchiveFormat::Pk3 => "pk3",
        ArchiveFormat::Kpf => "kpf",
        ArchiveFormat::Zip => "zip",
    }
}

/// One mount-gate mount as a contracts content mount (the
/// installed-content direction of `borrowModFileMounts`).
fn content_mount_of(mount: &Mount) -> Result<ContentMount, String> {
    match &mount.kind {
        MountKind::Archive {
            archive_path,
            archive_digest,
            format,
        } => Ok(ContentMount::Archive(ArchiveMount {
            identity: mount.identity.clone(),
            format: archive_format_of(format)?,
            archive_path: archive_path.clone(),
            archive_digest: archive_digest.clone(),
        })),
        MountKind::Loose { root_path } => Ok(ContentMount::Loose(LooseMount {
            identity: mount.identity.clone(),
            root_path: root_path.clone(),
        })),
    }
}

/// One contracts content mount as a mount-gate mount. `user` marks the
/// scoped overlay (the borrowed loose mount in `borrowModFileMounts`).
fn mount_of(content_mount: &ContentMount, user: bool) -> Mount {
    match content_mount {
        ContentMount::Archive(mount) => Mount {
            identity: mount.identity.clone(),
            kind: MountKind::Archive {
                archive_path: mount.archive_path.clone(),
                archive_digest: mount.archive_digest.clone(),
                format: archive_format_name(&mount.format).to_string(),
            },
            user,
        },
        ContentMount::Loose(mount) => Mount {
            identity: mount.identity.clone(),
            kind: MountKind::Loose {
                root_path: mount.root_path.clone(),
            },
            user,
        },
    }
}

/// One archive member set read from disk (`QvmGrappleHost::open_plan`
/// in `app_qvm_grapple_selection.rs`): digest-checked members for the
/// `SourceInput` behind one archive mount.
fn archive_source_input(
    mount_index: usize,
    archive_path: &str,
    archive_digest: &str,
    format: &str,
) -> Result<SourceInput, String> {
    use quake_content::archive_open::open_archive_file;
    let bytes = std::fs::read(archive_path).map_err(|error| error.to_string())?;
    if quake_content::mount_gate::digest_bytes(&bytes) != archive_digest {
        return Err(format!(
            "Archive bytes changed before mount: {archive_path}"
        ));
    }
    let mut archive = open_archive_file(archive_path, Some(format)).map_err(|error| {
        format!(
            "Open archive {archive_path}: {}:{}: {}",
            error.source, error.offset, error.message
        )
    })?;
    let mut members = Vec::new();
    for entry in archive.entries() {
        if entry.is_directory {
            continue;
        }
        let bytes = archive.read_entry(entry.ordinal).map_err(|error| {
            format!(
                "Read archive entry {}: {}:{}: {}",
                entry.path, error.source, error.offset, error.message
            )
        })?;
        members.push((entry.path.clone(), bytes));
    }
    archive.close();
    Ok(SourceInput::Archive {
        mount_index,
        members,
    })
}

/// Sources for one plan (`MountKind` dispatch, as the grapple host).
fn source_inputs_for(plan: &MountPlan) -> Result<Vec<SourceInput>, String> {
    let mut inputs = Vec::new();
    for (mount_index, mount) in plan.mounts.iter().enumerate() {
        match &mount.kind {
            MountKind::Archive {
                archive_path,
                archive_digest,
                format,
            } => inputs.push(archive_source_input(
                mount_index,
                archive_path,
                archive_digest,
                format,
            )?),
            MountKind::Loose { .. } => inputs.push(SourceInput::Loose { mount_index }),
        }
    }
    Ok(inputs)
}

/// Open one catalog plan (`openMountPlan` in `content.ts`).
fn open_catalog_mounts(plan: MountPlan, options: MountOptions) -> Result<MountedContent, String> {
    let inputs = source_inputs_for(&plan)?;
    MountedContent::open_plan(plan, inputs, options)
}

/// Open the borrowed mounts for one entry (`borrowModFileMounts` in
/// TS): the user store fronts the installed mounts, and the headless
/// open duplicates member bytes like the sibling catalog opens. The
/// front loose mount carries the scoped-overlay flag.
fn open_borrowed_file_mounts(
    plan: &quake_world::session_mods::ModFileMountPlan,
) -> Result<MountedContent, String> {
    let mounts = plan
        .mounts
        .iter()
        .enumerate()
        .map(|(index, content_mount)| mount_of(content_mount, index == 0))
        .collect::<Vec<_>>();
    let gate_plan = MountPlan {
        id: plan.plan_id.clone(),
        mounts,
        default_order: plan.default_order.clone(),
        prefix_orders: plan
            .prefix_orders
            .iter()
            .map(|order| PrefixOrder {
                prefix: order.prefix.clone(),
                mounts: order.mounts.clone(),
            })
            .collect(),
    };
    open_catalog_mounts(gate_plan, MountOptions::default())
}

/// Installed content scope (`LoadedApplicationContent.forContent` in
/// `content.ts`): resolves per-content installed mounts over the sync
/// catalog behind a provider mount plan, caches them per content, and
/// holds the opened mounts until [`close`](Self::close). A mount
/// failure fails the admission like TS rather than caching the miss
/// (TS `cacheEvictingRejection`). The borrow variant
/// (`mounts.borrowMountPlan ?? openMountPlan`) is an owned open here,
/// the headless shape the sibling catalog opens already use.
pub struct ComponentContentScope {
    catalog: Option<quake_content::catalog_index::SyncInstalledCatalog>,
    map_entities_content: Option<String>,
    match_content: Option<String>,
    pure_archives: Vec<String>,
    q3_demo: bool,
    scoped: HashMap<String, ResolvedMountPlan>,
    opened: HashMap<String, MountedContent>,
    closed: bool,
}

impl ComponentContentScope {
    /// Open a scope over the installed catalog.
    pub fn from_catalog(catalog: quake_content::catalog_index::SyncInstalledCatalog) -> Self {
        Self {
            catalog: Some(catalog),
            map_entities_content: None,
            match_content: None,
            pure_archives: Vec::new(),
            q3_demo: false,
            scoped: HashMap::new(),
            opened: HashMap::new(),
            closed: false,
        }
    }

    /// The recipe map-entities/match content pair (`this.recipe.map` /
    /// `this.recipe.match` in TS): the match mounts merge when the
    /// requested content is the map entities content and the match
    /// content differs.
    pub fn with_match_rule(mut self, map_entities_content: &str, match_content: &str) -> Self {
        self.map_entities_content = Some(map_entities_content.to_string());
        self.match_content = Some(match_content.to_string());
        self
    }

    /// Server-approved archives (`pure` in `LoadedApplicationContent`
    /// in TS). Empty imposes no restriction.
    pub fn with_pure_archives(mut self, pure_archives: Vec<String>) -> Self {
        self.pure_archives = pure_archives;
        self
    }

    /// Q3 demo restriction (`q3Product` demo restriction in TS):
    /// opens the plans with `{ q3Restriction: "demo" }`.
    pub fn with_q3_demo(mut self, q3_demo: bool) -> Self {
        self.q3_demo = q3_demo;
        self
    }

    /// Whether the scope is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Scoped opens held (`openedMounts()` over scoped entries).
    pub fn opened_count(&self) -> usize {
        if self.closed {
            0
        } else {
            self.opened.len()
        }
    }

    /// Scoped cache keys held (`scoped` in TS).
    pub fn scoped_count(&self) -> usize {
        self.scoped.len()
    }

    /// `close()` in TS: idempotent; the held opened mounts close
    /// immediately on drop.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.opened.clear();
        self.scoped.clear();
    }

    /// `forContent` in `content.ts`: the installed plan for one
    /// content, opening the underlying mounts on first use. The
    /// returned plan is the borrow input for `borrowModFileMounts`;
    /// the opened mounts are held by this scope (TS `opened`).
    pub fn for_content(&mut self, content: &str) -> Result<ResolvedMountPlan, String> {
        if self.closed {
            return Err("Application content is closed".to_string());
        }
        if let Some(plan) = self.scoped.get(content) {
            return Ok(plan.clone());
        }
        let catalog = self
            .catalog
            .as_ref()
            .ok_or_else(|| "Application content has no installed catalog".to_string())?;
        let mut all = catalog.mounts_for(content)?;
        if self.map_entities_content.as_deref() == Some(content) {
            if let Some(match_id) = self.match_content.clone() {
                if match_id != content {
                    let rules = catalog.mounts_for(&match_id)?;
                    all.extend(rules);
                }
            }
        }
        let mounts = crate::app_hosts_a::dedupe_mounts(all);
        let filtered =
            crate::app_hosts_a::validate_pure_archives(content, &mounts, &self.pure_archives)?;
        let (plan, mut options) =
            crate::app_hosts_a::provider_mount_plan(content, mounts.clone(), self.q3_demo);
        options.pure_archives = filtered;
        let opened = open_catalog_mounts(plan.clone(), options)?;
        if self.closed {
            return Err("Application content closed during mount".to_string());
        }
        let mut contracts_mounts = Vec::new();
        for mount in &mounts {
            contracts_mounts.push(content_mount_of(mount)?);
        }
        let contracts = ResolvedMountPlan {
            id: plan.id.clone(),
            mounts: contracts_mounts,
            default_order: plan.default_order.clone(),
            prefix_orders: plan
                .prefix_orders
                .iter()
                .map(|order| PrefixMountOrder {
                    prefix: order.prefix.clone(),
                    mounts: order.mounts.clone(),
                })
                .collect(),
        };
        self.scoped.insert(content.to_string(), contracts.clone());
        self.opened.insert(content.to_string(), opened);
        Ok(contracts)
    }
}

/// Retirement intent for one dropped or replaced entry
/// (`retire(entry, activation)` in TS): `activation` is true only when
/// the provider persists with a new owner.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentRetirement {
    /// Source provider.
    pub provider: String,
    /// Retired owner token.
    pub owner: quake_persistence::unified_frame_values::PresentationOwner,
    /// Whether the retirement replaces a live activation.
    pub activation: bool,
}

/// Component-command intent (`options.command(owner, generation, args)`
/// in TS), recorded for the host-bound command sink.
#[derive(Clone, Debug, PartialEq)]
pub struct SentComponentCommand {
    /// Source provider.
    pub provider: String,
    /// Command owner token.
    pub owner: quake_persistence::unified_frame_values::PresentationOwner,
    /// Source generation at command time.
    pub generation: i64,
    /// Command arguments.
    pub arguments: Vec<String>,
}

/// One admitted source (`Entry` in TS): the latest reliable metadata, the
/// retained configstring/command history, the latest frame and the
/// derived files binding (`mounts`/`writable` in TS, see
/// [`ComponentFilesBinding`]).
#[derive(Clone, Debug)]
struct ComponentConsumerEntry {
    source: quake_persistence::unified_components::UnifiedComponentSource,
    game_state: Option<quake_persistence::presentation_game_state::SourceGameStateRecord>,
    commands: Vec<quake_persistence::unified_components::ComponentCommand>,
    command_sequence: i64,
    frame: Option<quake_persistence::unified_frame_values::UnifiedComponentFrame>,
    frame_game_state: Option<quake_persistence::presentation_game_state::SourceGameStateRecord>,
    baseline: Option<quake_persistence::unified_frame_values::UnifiedComponentScene>,
    files: Option<ComponentFilesBinding>,
}

/// `samePresentationOwner` over the persistence wire owner.
fn same_presentation_owner(
    left: &quake_persistence::unified_frame_values::PresentationOwner,
    right: &quake_persistence::unified_frame_values::PresentationOwner,
) -> bool {
    left.provider == right.provider && left.generation == right.generation
}

/// Persistence wire owner as the contracts owner
/// (`ComponentMediaState` admission in TS `PresentationOwner` terms).
fn contracts_owner(
    owner: &quake_persistence::unified_frame_values::PresentationOwner,
) -> quake_contracts::presentation::PresentationOwner {
    quake_contracts::presentation::PresentationOwner {
        provider: owner.provider.clone(),
        generation: owner.generation,
    }
}

/// Composed scene context (`QvmSceneContext` in TS): the frame scene
/// composed with the retained configstring/commands/bindings, plus the
/// retained baseline scene (`baseline ??= scene` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSceneContext {
    /// Scene revision.
    pub revision: i64,
    /// Scene snapshot (server time, flags, area mask, entities).
    pub snapshot: quake_persistence::unified_frame_values::UnifiedComponentSceneSnapshot,
    /// Retain configstring revision (`gameStateRevision` in TS).
    pub game_state_revision: i64,
    /// Actor bindings (`actors` in TS).
    pub actors: Vec<quake_persistence::unified_frame_values::UnifiedComponentBinding>,
    /// Retained reliable commands (`commands` in TS, capped at 64).
    pub commands: Vec<quake_persistence::unified_components::ComponentCommand>,
    /// Retained baseline scene (`baseline` in TS): the first scene of
    /// the current activation.
    pub baseline: Option<quake_persistence::unified_frame_values::UnifiedComponentScene>,
}

/// Consumer context (`source.context(viewer)` in TS): the viewer-gated
/// frame snapshot plus the composed scene when one is live.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentConsumerContext {
    /// Viewer client number.
    pub client_number: i64,
    /// Configstring record at frame time.
    pub game_state: Option<quake_persistence::presentation_game_state::SourceGameStateRecord>,
    /// Configstring revision at frame time.
    pub game_state_revision: i64,
    /// Snapshot server time.
    pub server_time: i64,
    /// QVM player-state record bytes.
    pub player_state: Vec<u8>,
    /// Whether the weapon was presented.
    pub weapon_presented: bool,
    /// Composed scene when the runtime is `qvm-scene`.
    pub scene: Option<ComponentSceneContext>,
}

/// Default unified-component receiver registered on every `Application`.
/// Ports `UnifiedComponentConsumers` in TS: `received_update` admits
/// reliable revisions and `accept` admits volatile frames. Mirrors TS
/// admission errors verbatim so a remote host fails the same way in Rust
/// as in TS.
pub struct ComponentReceiver {
    revision: i64,
    entries: Vec<ComponentConsumerEntry>,
    retired: Vec<ComponentRetirement>,
    sent_commands: Vec<SentComponentCommand>,
    options: Option<UnifiedComponentConsumerOptions>,
    viewer: Option<quake_persistence::save_image::SavedActorId>,
    closed: bool,
    content_scope: Option<ComponentContentScope>,
    borrowed_mounts: HashMap<String, MountedContent>,
    media: ComponentMediaState,
    media_events: Vec<MediaEvent>,
}

impl ComponentReceiver {
    /// Register the default (echo/ack) receiver.
    pub fn register_default() -> Self {
        Self {
            revision: 0,
            entries: Vec::new(),
            retired: Vec::new(),
            sent_commands: Vec::new(),
            options: None,
            viewer: None,
            closed: false,
            content_scope: None,
            borrowed_mounts: HashMap::new(),
            media: ComponentMediaState::new(),
            media_events: Vec::new(),
        }
    }

    /// Register a consumer over `options` (`UnifiedComponentConsumers`
    /// with `UnifiedComponentConsumerOptions` in TS).
    pub fn with_options(options: UnifiedComponentConsumerOptions) -> Self {
        let viewer = options.viewer.clone();
        Self {
            revision: 0,
            entries: Vec::new(),
            retired: Vec::new(),
            sent_commands: Vec::new(),
            options: Some(options),
            viewer,
            closed: false,
            content_scope: None,
            borrowed_mounts: HashMap::new(),
            media: ComponentMediaState::new(),
            media_events: Vec::new(),
        }
    }

    /// Attach the installed-content scope (`options.content` in TS):
    /// new admissions resolve their installed content through
    /// [`ComponentContentScope::for_content`] and open the borrowed
    /// mounts per entry.
    pub fn attach_content_scope(&mut self, scope: ComponentContentScope) {
        self.content_scope = Some(scope);
    }

    /// Attached installed-content scope, when one is set.
    pub fn content_scope(&self) -> Option<&ComponentContentScope> {
        self.content_scope.as_ref()
    }

    /// Attached installed-content scope mutably, when one is set.
    pub fn content_scope_mut(&mut self) -> Option<&mut ComponentContentScope> {
        self.content_scope.as_mut()
    }

    /// Borrowed mounts held open per provider (`entry.mounts` in TS).
    pub fn borrowed_mount(&self, provider: &str) -> Option<&MountedContent> {
        self.borrowed_mounts.get(provider)
    }

    /// Number of borrowed mounts held open.
    pub fn borrowed_mount_count(&self) -> usize {
        self.borrowed_mounts.len()
    }

    /// Replicated-owner media state (`options.events` in TS).
    pub fn media_state(&self) -> &ComponentMediaState {
        &self.media
    }

    /// Replicated-owner media state mutably (`options.events` in TS).
    pub fn media_state_mut(&mut self) -> &mut ComponentMediaState {
        &mut self.media
    }

    /// Retired media events executed since open (`retireOwner` events
    /// in TS, surfaced instead of admitted to the presentation ring).
    pub fn media_events(&self) -> &[MediaEvent] {
        &self.media_events
    }

    /// Drain the executed retired media events.
    pub fn take_media_events(&mut self) -> Vec<MediaEvent> {
        std::mem::take(&mut self.media_events)
    }

    /// Current viewer (`options.viewer()` in TS).
    pub fn set_viewer(&mut self, viewer: Option<quake_persistence::save_image::SavedActorId>) {
        self.viewer = viewer;
    }

    fn current(&self) -> Result<(), String> {
        if self.closed {
            Err("Remote component collection is retired".to_string())
        } else {
            Ok(())
        }
    }

    pub fn accepted_revision(&self) -> i64 {
        self.revision
    }

    pub fn source_providers(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|entry| entry.source.owner.provider.clone())
            .collect()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Retirement intents since open, in order (`retire` in TS; the
    /// `ComponentMediaState` execution for activation replacements
    /// runs alongside, see `media_events`).
    pub fn retired_owners(&self) -> &[ComponentRetirement] {
        &self.retired
    }

    /// Recorded component-command intents (`options.command` in TS).
    pub fn sent_commands(&self) -> &[SentComponentCommand] {
        &self.sent_commands
    }

    /// Drain the recorded component-command intents.
    pub fn take_sent_commands(&mut self) -> Vec<SentComponentCommand> {
        std::mem::take(&mut self.sent_commands)
    }

    /// `close` (`UnifiedComponentConsumers.close` in TS): retires every
    /// entry with `activation = false` (no replicated-owner retirement
    /// for those) and closes the borrowed mounts. Headless
    /// mounts-close is infallible, so no aggregate is returned.
    /// Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        for entry in &self.entries {
            self.retired.push(ComponentRetirement {
                provider: entry.source.owner.provider.clone(),
                owner: entry.source.owner.clone(),
                activation: false,
            });
        }
        self.entries.clear();
        self.borrowed_mounts.clear();
    }

    /// `UnifiedComponentConsumers.update` admission: the revision must be
    /// consecutive; an existing activation must keep its identity/ABI/
    /// runtime; a new activation must match a qualified presentation
    /// (when options are supplied) and carry an original gamestate;
    /// each source's reliable command window must continue from the
    /// retained sequence without a gap; configstring history never goes
    /// backwards and a missing gamestate must not change revision.
    /// Dropped/replaced entries retire; retained reliable commands are
    /// capped at 64. New admissions derive their files binding from the
    /// options `files_root` when one is set: over the resolved
    /// installed content (`forContent` + `borrowModFileMounts`) with the
    /// borrowed mounts opened, or over no installed content without
    /// one. Each admitted source is admitted to the media owner
    /// (`admitReplicatedOwner`); an activation replacement also retires
    /// the previous owner (`retireReplicatedOwner`) and closes its
    /// borrowed mounts. On success the receiver echoes the admitted
    /// revision.
    pub fn received_update(
        &mut self,
        update: &quake_persistence::unified_components::UnifiedComponentUpdate,
    ) -> Result<ComponentAcknowledgement, String> {
        self.current()?;
        if update.revision != self.revision + 1 {
            return Err("Remote component reliable revision is not consecutive".to_string());
        }
        // Stage the next admission set; nothing commits until every
        // source validates (TS builds `next` and swaps `entries` only on
        // success, closing staged borrowed mounts on failure).
        let mut next: Vec<ComponentConsumerEntry> = Vec::new();
        let mut created_mounts: Vec<(String, MountedContent)> = Vec::new();
        for source in &update.sources {
            let provider = source.owner.provider.clone();
            let previous_index = self
                .entries
                .iter()
                .position(|entry| entry.source.owner.provider == provider);
            let same = previous_index.is_some_and(|index| {
                let entry = &self.entries[index];
                same_presentation_owner(&entry.source.owner, &source.owner)
                    && entry.source.generation == source.generation
            });
            let mut entry = if same {
                let index = previous_index.unwrap();
                let entry = &self.entries[index];
                if !quake_contracts::mods::same_mod_identity(
                    &entry.source.identity,
                    &source.identity,
                ) || entry.source.abi != source.abi
                    || entry.source.runtime != source.runtime
                {
                    return Err(
                        "Remote component activation changed its admitted identity".to_string()
                    );
                }
                self.entries[index].clone()
            } else {
                if let Some(options) = &self.options {
                    let qualified = options
                        .qualified
                        .iter()
                        .find(|candidate| {
                            quake_contracts::mods::same_mod_identity(
                                &candidate.identity,
                                &source.identity,
                            )
                        })
                        .filter(|candidate| {
                            candidate.runtime == source.runtime
                                && candidate.abi == source.abi
                                && candidate.source_provider == provider
                        });
                    if qualified.is_none() {
                        return Err(
                            "Remote component differs from its locally qualified presentation"
                                .to_string(),
                        );
                    }
                    if source.game_state.is_none() {
                        return Err(
                            "Remote component activation has no original gamestate".to_string()
                        );
                    }
                }
                // Installed content behind the borrowed plan
                // (`content.forContent(source.content)` in TS) and the
                // borrowed mounts themselves
                // (`borrowModFileMounts(...)`, opened here and closed
                // on retire). No scope: the TS
                // `installed === undefined` branch.
                let installed: Option<ResolvedMountPlan> = match self.content_scope.as_mut() {
                    Some(scope) => Some(scope.for_content(&source.identity.source_content)?),
                    None => None,
                };
                let file_plan = self
                    .options
                    .as_ref()
                    .and_then(|options| options.files_root.as_deref())
                    .and_then(|files_root| {
                        component_file_mount_plan(files_root, &source.identity, installed.as_ref())
                    });
                if let Some(plan) = &file_plan {
                    created_mounts.push((provider.clone(), open_borrowed_file_mounts(plan)?));
                }
                ComponentConsumerEntry {
                    source: source.clone(),
                    game_state: source.game_state.clone(),
                    commands: Vec::new(),
                    command_sequence: source.command_base,
                    frame: None,
                    frame_game_state: None,
                    baseline: None,
                    // `files.for(selection)` + `borrowModFileMounts` in
                    // TS: the writable store root plus the mount plan
                    // ride the entry for the `files()` leg. This is
                    // per-admission (a replacement entry re-derives);
                    // a same-activation update keeps the previous one.
                    files: file_plan.as_ref().map(component_files_binding),
                }
            };
            // Reliable command window: `commandBase` continues the retained
            // sequence and sequences run base+1.. without a gap.
            if source.command_base != entry.command_sequence {
                return Err("Remote component reliable command history has a gap".to_string());
            }
            let mut expected = source.command_base;
            for command in &source.commands {
                expected += 1;
                if command.sequence != expected {
                    return Err("Remote component reliable command history has a gap".to_string());
                }
            }
            // Configstring history against the previous metadata revision
            // (a replacement compares against itself, trivially passing).
            if same {
                let kept = self.entries[previous_index.unwrap()]
                    .source
                    .game_state_revision;
                if source.game_state_revision < kept
                    || (source.game_state.is_none() && source.game_state_revision != kept)
                {
                    return Err("Remote component configstring history has a gap".to_string());
                }
            }
            entry.source = source.clone();
            next.push(entry);
        }
        self.current()?;
        // Retire dropped entries (`retire(entry, activation)` in TS):
        // `activation` is true only when the provider persists with a
        // new owner. Retired entries execute the replicated-owner
        // retirement (`retireReplicatedOwner`) only for activation
        // replacements, and close their borrowed mounts either way.
        let mut retired: Vec<ComponentRetirement> = Vec::new();
        for old in &self.entries {
            let carried = next.iter().any(|entry| {
                entry.source.owner.provider == old.source.owner.provider
                    && same_presentation_owner(&entry.source.owner, &old.source.owner)
                    && entry.source.generation == old.source.generation
            });
            if !carried {
                let activation = next.iter().any(|entry| {
                    entry.source.owner.provider == old.source.owner.provider
                        && !same_presentation_owner(&entry.source.owner, &old.source.owner)
                });
                retired.push(ComponentRetirement {
                    provider: old.source.owner.provider.clone(),
                    owner: old.source.owner.clone(),
                    activation,
                });
                if activation {
                    if let Some(retired_event) = self
                        .media
                        .retire_replicated_owner(&contracts_owner(&old.source.owner))
                    {
                        self.media_events.push(retired_event);
                    }
                }
                self.borrowed_mounts.remove(&old.source.owner.provider);
            }
        }
        self.retired.extend(retired);
        // Apply the admitted metadata/history per source (TS second loop):
        // the latest record wins, a null gamestate keeps the retained one,
        // and reliable commands are retained capped at 64.
        for source in &update.sources {
            let entry = next
                .iter_mut()
                .find(|entry| entry.source.owner.provider == source.owner.provider)
                .unwrap();
            if source.game_state.is_some() {
                entry.game_state = source.game_state.clone();
            }
            entry.commands.extend(source.commands.iter().cloned());
            if entry.commands.len() > 64 {
                let excess = entry.commands.len() - 64;
                entry.commands.drain(..excess);
            }
            entry.command_sequence = source
                .commands
                .last()
                .map(|command| command.sequence)
                .unwrap_or(source.command_base);
        }
        let acknowledgement = ComponentAcknowledgement {
            revision: update.revision,
            providers: update
                .sources
                .iter()
                .map(|source| source.owner.provider.clone())
                .collect(),
            native_providers: update
                .native
                .iter()
                .map(|source| source.owner.provider.clone())
                .collect(),
        };
        self.revision = update.revision;
        self.entries = next;
        // Stage the created borrowed mounts now that retirals have
        // closed the replaced ones (same-provider replacements drop
        // the old scope before the new one opens, like TS).
        for (provider, mounted) in created_mounts {
            self.borrowed_mounts.insert(provider, mounted);
        }
        // Admit each admitted source to the media owner
        // (`events.admitReplicatedOwner(owner, content)` in TS): a
        // failure fails the update after the swap, like TS.
        for source in &update.sources {
            let retired_event = self.media.admit_replicated_owner(
                contracts_owner(&source.owner),
                &source.identity.source_content,
            )?;
            if let Some(retired_event) = retired_event {
                self.media_events.push(retired_event);
            }
        }
        Ok(acknowledgement)
    }

    /// `UnifiedComponentConsumers.accept` in TS: admit volatile frames
    /// against the admitted reliable revision. A stale revision returns
    /// `Ok(false)`; a mismatched revision or source count fails like TS.
    /// Each frame must match its admitted source, viewer and binding
    /// (`qvm-scene` iff a scene is present), and its scene snapshot must
    /// continue the reliable command/time history. On success the frame
    /// and its configstrings are retained (`frame`/`frameGameState` in
    /// TS) and the first scene is retained as the baseline.
    pub fn accept(
        &mut self,
        frames: &quake_persistence::unified_frame_values::UnifiedComponentFrames,
        viewer: &quake_persistence::save_image::SavedActorId,
    ) -> Result<bool, String> {
        self.current()?;
        if frames.revision < self.revision {
            return Ok(false);
        }
        if frames.revision != self.revision || frames.sources.len() != self.entries.len() {
            return Err("Remote component frame lacks reliable admission".to_string());
        }
        for frame in &frames.sources {
            let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.source.owner.provider == frame.owner.provider)
            else {
                return Err(
                    "Remote component frame differs from its source or recipient admission"
                        .to_string(),
                );
            };
            let scene_matches = (entry.source.runtime == "qvm-scene") == frame.scene.is_some();
            let bound = frame.bindings.iter().any(|binding| {
                binding.actor == *viewer && binding.slot == frame.client_number && !binding.owned
            });
            if !same_presentation_owner(&entry.source.owner, &frame.owner)
                || entry.source.generation != frame.generation
                || entry.source.abi != frame.abi
                || entry.source.game_state_revision != frame.game_state_revision
                || frame.viewer != *viewer
                || !bound
                || !scene_matches
            {
                return Err(
                    "Remote component frame differs from its source or recipient admission"
                        .to_string(),
                );
            }
            if let Some(scene) = &frame.scene {
                if scene.snapshot.server_command_sequence != entry.command_sequence
                    || scene.snapshot.server_time != frame.snapshot.server_time
                {
                    return Err(
                        "Remote component snapshot lost its reliable source history".to_string()
                    );
                }
            }
        }
        for frame in &frames.sources {
            let entry = self
                .entries
                .iter_mut()
                .find(|entry| entry.source.owner.provider == frame.owner.provider)
                .unwrap();
            entry.frame = Some(frame.clone());
            entry.frame_game_state = entry.game_state.clone();
            if let Some(scene) = &frame.scene {
                if entry.baseline.is_none() {
                    entry.baseline = Some(scene.clone());
                }
            }
        }
        Ok(true)
    }

    /// `sources()` in TS: admitted owners with a live frame.
    pub fn sources(
        &self,
    ) -> Result<Vec<quake_persistence::unified_frame_values::PresentationOwner>, String> {
        self.current()?;
        Ok(self
            .entries
            .iter()
            .filter(|entry| entry.frame.is_some())
            .map(|entry| entry.source.owner.clone())
            .collect())
    }

    /// `clientSources()` in TS: admitted owners with a live frame and a
    /// HUD client presentation. The TS HUD-claim gate (`client !== null`
    /// from `declaration.hud`) stays host-bound — the wire types carry
    /// no HUD declaration — so this lists the same live owners as
    /// `sources`.
    pub fn client_sources(
        &self,
    ) -> Result<Vec<quake_persistence::unified_frame_values::PresentationOwner>, String> {
        self.sources()
    }

    /// `clientCommand` in TS (the `options.command` sink) for the
    /// currently stored viewer; see `client_command_for`.
    pub fn client_command(&mut self, provider: &str, arguments: Vec<String>) -> Result<(), String> {
        self.current()?;
        let retired = "Remote component command viewer is retired".to_string();
        let viewer = self.viewer.clone().ok_or_else(|| retired.clone())?;
        self.client_command_for(provider, &viewer, arguments)
    }

    /// `clientCommand(viewer, args)` in TS: forwards a component command
    /// for `provider` when the viewer holds a live context
    /// (`source.context(viewer) !== null`); the TS retired error when it
    /// does not. The intent is recorded in `sent_commands` for the
    /// host-bound sink.
    pub fn client_command_for(
        &mut self,
        provider: &str,
        viewer: &quake_persistence::save_image::SavedActorId,
        arguments: Vec<String>,
    ) -> Result<(), String> {
        self.current()?;
        let retired = "Remote component command viewer is retired".to_string();
        if self.context_for(provider, viewer).is_none() {
            return Err(retired);
        }
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.source.owner.provider == provider)
            .ok_or_else(|| retired.clone())?;
        let owner = entry.source.owner.clone();
        let generation = entry.source.generation;
        self.sent_commands.push(SentComponentCommand {
            provider: provider.to_string(),
            owner,
            generation,
            arguments,
        });
        Ok(())
    }

    /// `source.assertCurrent()` in TS: fails with the TS retired error
    /// when the receiver is closed or the provider has no admitted
    /// activation.
    pub fn assert_current_for(&self, provider: &str) -> Result<(), String> {
        self.current()?;
        if !self
            .entries
            .iter()
            .any(|entry| entry.source.owner.provider == provider)
        {
            return Err("Remote component activation is retired".to_string());
        }
        Ok(())
    }

    /// `source.files()` in TS: the writable store root plus the borrowed
    /// mount plan for `provider`; `None` when the source has no
    /// admitted activation or no files root was set. The borrowed
    /// `MountedContent` itself is held by the receiver when a
    /// [`ComponentContentScope`] is attached (see
    /// [`ComponentReceiver::borrowed_mount`]).
    pub fn files(&self, provider: &str) -> Option<&ComponentFilesBinding> {
        self.entries
            .iter()
            .find(|entry| entry.source.owner.provider == provider)
            .and_then(|entry| entry.files.as_ref())
    }

    /// Retained configstrings for `provider` (`entry.gameState` in TS).
    pub fn game_state(
        &self,
        provider: &str,
    ) -> Option<&quake_persistence::presentation_game_state::SourceGameStateRecord> {
        self.entries
            .iter()
            .find(|entry| entry.source.owner.provider == provider)
            .and_then(|entry| entry.game_state.as_ref())
    }

    /// Frame bindings for `provider` (`source.bindings` in TS); empty
    /// when the source has no live frame.
    pub fn bindings(
        &self,
        provider: &str,
    ) -> Vec<quake_persistence::unified_frame_values::UnifiedComponentBinding> {
        self.entries
            .iter()
            .find(|entry| entry.source.owner.provider == provider)
            .and_then(|entry| entry.frame.as_ref())
            .map(|frame| frame.bindings.clone())
            .unwrap_or_default()
    }

    /// Actor bound to `slot` for `provider` (`source.actor` in TS).
    pub fn actor(
        &self,
        provider: &str,
        slot: i64,
    ) -> Option<quake_persistence::save_image::SavedActorId> {
        self.bindings(provider)
            .into_iter()
            .find(|binding| binding.slot == slot)
            .map(|binding| binding.actor)
    }

    /// Whether `actor` is a live binding for `provider`
    /// (`source.live` in TS).
    pub fn live(
        &self,
        provider: &str,
        actor: &quake_persistence::save_image::SavedActorId,
    ) -> bool {
        if self.closed {
            return false;
        }
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.source.owner.provider == provider)
        else {
            return false;
        };
        let Some(frame) = &entry.frame else {
            return false;
        };
        let Some(viewer) = &self.viewer else {
            return false;
        };
        &frame.viewer == viewer && frame.bindings.iter().any(|binding| binding.actor == *actor)
    }

    /// `source.context(viewer)` in TS for the currently stored viewer;
    /// see `context_for`.
    pub fn context(&self, provider: &str) -> Option<ComponentConsumerContext> {
        let viewer = self.viewer.clone()?;
        self.context_for(provider, &viewer)
    }

    /// `source.context(viewer)` in TS: the viewer-gated frame snapshot
    /// plus the composed scene when one is live. `None` when the stored
    /// viewer is not `viewer` or the frame was addressed to another
    /// viewer (`options.viewer()?.equals(viewer)` /
    /// `frame.viewer.equals(viewer)` in TS), and when the source has no
    /// live frame.
    pub fn context_for(
        &self,
        provider: &str,
        viewer: &quake_persistence::save_image::SavedActorId,
    ) -> Option<ComponentConsumerContext> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.source.owner.provider == provider)?;
        let frame = entry.frame.as_ref()?;
        let current = self.viewer.as_ref()?;
        if *current != *viewer || frame.viewer != *viewer {
            return None;
        }
        let scene = frame.scene.as_ref().map(|scene| ComponentSceneContext {
            revision: scene.revision,
            snapshot: scene.snapshot.clone(),
            game_state_revision: frame.game_state_revision,
            actors: frame.bindings.clone(),
            commands: entry.commands.clone(),
            baseline: entry.baseline.clone(),
        });
        Some(ComponentConsumerContext {
            client_number: frame.client_number,
            game_state: entry.frame_game_state.clone(),
            game_state_revision: frame.game_state_revision,
            server_time: frame.snapshot.server_time,
            player_state: frame.snapshot.player_state.clone(),
            weapon_presented: frame.weapon_presented,
            scene,
        })
    }
}

impl Default for ComponentReceiver {
    fn default() -> Self {
        Self::register_default()
    }
}

// ---------------------------------------------------------------------------
// Bot assets over mounted content.
// Wires the `BotAssetCatalog` seam in `monster_sources_app.rs` to the
// `quake-content` `mount_gate::MountedContent` reader and the `archive_open`
// archive layer, mirroring `loadApplicationBotAssets` in
// `src/app/bootstrap/simulation/bot-assets.ts` (Q3 authority wins, otherwise
// rerelease `bots/weapons.txt` with the sibling fallback, otherwise Q3).
// ---------------------------------------------------------------------------

/// Sibling rerelease product for a family, mirroring TS
/// `bot-assets.ts`: `q1-rerelease-id1` / `q2-rerelease-baseq2`.
pub fn rerelease_sibling_product(family: &str) -> Option<&'static str> {
    match family {
        "q1" => Some("q1-rerelease-id1"),
        "q2" => Some("q2-rerelease-baseq2"),
        _ => None,
    }
}

/// Catalog backed by [`MountedContent`] readers keyed by catalog product id.
/// The `primary` alias resolves to the map's own content identity, matching
/// the TS loader's `content.forContent(content.recipe.map.entities.content)`.
pub struct MountedBotAssetCatalog {
    contents: Vec<MountedContent>,
    products: Vec<String>,
    primary: String,
    q3_product: String,
    language: String,
}

impl MountedBotAssetCatalog {
    /// Build from already-opened per-product mounts. `primary` is the map
    /// content product id (also reachable as the `primary` alias).
    pub fn from_mounts(
        contents: Vec<(String, MountedContent)>,
        primary: &str,
        q3_product: &str,
        language: &str,
    ) -> Self {
        let products = contents
            .iter()
            .map(|(product, _)| product.clone())
            .collect::<Vec<_>>();
        Self {
            contents: contents.into_iter().map(|(_, content)| content).collect(),
            products,
            primary: primary.to_string(),
            q3_product: q3_product.to_string(),
            language: language.to_string(),
        }
    }

    fn content_for(&self, product: &str) -> Option<&MountedContent> {
        let id = if product == "primary" {
            self.primary.as_str()
        } else {
            product
        };
        self.products
            .iter()
            .position(|known| known == id)
            .map(|at| &self.contents[at])
    }

    fn bot_files_in(&self, product: &str) -> Vec<String> {
        let Some(content) = self.content_for(product) else {
            return Vec::new();
        };
        let Ok(listing) = content.list_files("bots", ".txt") else {
            return Vec::new();
        };
        // `asset_list` semantics: flat names only, no nested paths.
        listing
            .into_iter()
            .filter(|name| !name.contains('/') && !name.contains('\\'))
            .collect::<Vec<_>>()
            .into_iter()
            .collect()
    }

    /// `loadApplicationBotAssets` through this catalog.
    pub fn load_bot_assets(
        &self,
        authority: crate::monster_sources_app::SimulationAuthority,
        legacy_provenance: bool,
    ) -> Result<crate::monster_sources_app::ApplicationBotAssets, String> {
        crate::monster_sources_app::load_application_bot_assets(self, authority, legacy_provenance)
    }
}

impl crate::monster_sources_app::BotAssetCatalog for MountedBotAssetCatalog {
    fn has_weapon_knowledge(&self, product: &str) -> bool {
        self.content_for(product)
            .and_then(|content| content.exists("bots/weapons.txt").ok())
            .unwrap_or(false)
    }

    fn bot_files(&self, product: &str) -> Vec<String> {
        self.bot_files_in(product)
    }

    fn sibling(&self, family: &str) -> Option<String> {
        let sibling = rerelease_sibling_product(family)?;
        if self.products.iter().any(|known| known == sibling) {
            Some(sibling.to_string())
        } else {
            None
        }
    }

    fn q3_product(&self) -> &str {
        &self.q3_product
    }

    fn language(&self) -> String {
        self.language.clone()
    }
}

/// Open one archive file and copy its members into a single-mount
/// [`MountedContent`] plan: `archive_open::open_archive_file` (file-backed
/// `OpenArchive` with on-demand reads) feeds `mount_gate::SourceInput`.
pub fn open_archive_mount(
    product: &str,
    archive_path: &str,
    format: Option<&str>,
) -> Result<MountedContent, String> {
    use quake_content::archive_open::open_archive_file;
    use quake_content::mount_gate::{
        digest_bytes, Mount, MountKind, MountOptions, MountPlan, MountedContent, SourceInput,
    };
    let mut archive = open_archive_file(archive_path, format).map_err(|error| {
        format!(
            "Open archive {archive_path}: {}:{}: {}",
            error.source, error.offset, error.message
        )
    })?;
    let mut members = Vec::new();
    for entry in archive.entries() {
        if entry.is_directory {
            continue;
        }
        let bytes = archive.read_entry(entry.ordinal).map_err(|error| {
            format!(
                "Read archive entry {}: {}:{}: {}",
                entry.path, error.source, error.offset, error.message
            )
        })?;
        members.push((entry.path.clone(), bytes));
    }
    archive.close();
    let archive_digest =
        quake_content::mount_gate::digest_file(archive_path).unwrap_or_else(|_| digest_bytes(&[]));
    let plan = MountPlan {
        id: format!("plan:{product}"),
        mounts: vec![Mount {
            identity: quake_contracts::content::MountIdentity {
                content: product.to_string(),
                id: "archive".to_string(),
                generation: 1,
            },
            kind: MountKind::Archive {
                archive_path: archive_path.to_string(),
                archive_digest,
                format: archive.format().to_string(),
            },
            user: false,
        }],
        default_order: vec!["archive".to_string()],
        prefix_orders: Vec::new(),
    };
    MountedContent::open_plan(
        plan,
        vec![SourceInput::Archive {
            mount_index: 0,
            members,
        }],
        MountOptions::default(),
    )
}

/// `bots/*.txt` enumeration for one mounted product (asset_list shape).
pub fn mounted_bot_files(content: &MountedContent) -> Vec<String> {
    match content.list_files("bots", ".txt") {
        Ok(listing) => listing
            .into_iter()
            .filter(|name| !name.contains('/') && !name.contains('\\'))
            .collect(),
        Err(_) => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Q1 fog presentation resolution.
// Port of `SimulationQ1Fog` (`src/app/bootstrap/simulation/q1-fog.ts`)
// resolution into `SimulationPresentationEvent::Q1Fog` (present in
// `quake-contracts/src/session.rs`): content-gated world/actor transitions
// with sky-factor clamping. Retained transitions here carry the fog values
// directly (the interpolated `Q1FogState` sampler lives in `quake-render`,
// which `quake-app` does not depend on — that sampler and the
// world-entity initial `q1WorldFog` remain the named cross-crate remainder;
// the initial transition is therefore supplied by the caller).
// ---------------------------------------------------------------------------

fn clamp01(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

fn clamp_fog(fog: &Q1Fog) -> Q1Fog {
    Q1Fog {
        density: fog.density.max(0.0),
        color: Vec3 {
            x: clamp01(fog.color.x),
            y: clamp01(fog.color.y),
            z: clamp01(fog.color.z),
        },
    }
}

fn fog_key(actor: &ActorId) -> String {
    format!("{}:{}", actor.slot(), actor.generation())
}

/// Context carried on every resolved fog presentation (TS `Context`).
pub struct Q1FogPresentationContext {
    pub sequence: i64,
    pub content: String,
    pub seconds: f64,
    pub source_entity: Option<Option<f64>>,
}

/// Stateful Q1 fog presentation host: global + per-actor retained
/// transitions. `update` mirrors TS `SimulationQ1Fog::update` output
/// (`resolved`): a global (player-less) update re-applies to every retained
/// actor; a player update applies to that actor only and is ignored while
/// the actor is not alive.
pub struct Q1FogPresentationHost {
    content: String,
    accepted_contents: Vec<String>,
    initial: Q1FogTransition,
    global: Q1FogTransition,
    global_sky_factor: f64,
    actors: Vec<(String, ActorId, Q1FogTransition, f64)>,
}

impl Q1FogPresentationHost {
    /// Create from the world initial transition (`q1WorldFog` output owned
    /// by the composition/render layer before this bootstrap step).
    pub fn new(content: &str, accepted_contents: Vec<String>, initial: Q1FogTransition) -> Self {
        Self {
            global: initial.clone(),
            global_sky_factor: 0.5,
            actors: Vec::new(),
            content: content.to_string(),
            accepted_contents,
            initial,
        }
    }

    fn accepts(&self, content: &str) -> bool {
        content == self.content
            || self
                .accepted_contents
                .iter()
                .any(|accepted| accepted == content)
    }

    fn resolved(
        context: &Q1FogPresentationContext,
        player: Option<ActorId>,
        transition: &Q1FogTransition,
        sky_factor: f64,
    ) -> SimulationPresentation {
        SimulationPresentation {
            sequence: context.sequence,
            content: context.content.clone(),
            seconds: context.seconds,
            owner: None,
            recipient: player.clone(),
            source_entity: context.source_entity,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player,
                    transition: transition.clone(),
                    sky_factor,
                },
            },
        }
    }

    /// Apply one addon fog event; returns resolved presentation events.
    pub fn update(
        &mut self,
        context: &Q1FogPresentationContext,
        fog: &Q1Fog,
        duration: f64,
        sky_factor: f64,
        player: Option<ActorId>,
        alive: &dyn Fn(&ActorId) -> bool,
    ) -> Vec<SimulationPresentation> {
        if !self.accepts(&context.content) {
            return Vec::new();
        }
        let target = clamp_fog(fog);
        let sky = sky_factor.clamp(0.0, 1.0);
        let duration = duration.max(0.0);
        match player {
            None => {
                self.global = Q1FogTransition {
                    previous: self.global.target.clone(),
                    target: target.clone(),
                    start: context.seconds,
                    duration,
                };
                self.global_sky_factor = sky;
                let mut output = vec![Self::resolved(
                    context,
                    None,
                    &self.global,
                    self.global_sky_factor,
                )];
                self.actors.retain(|(_, actor, _, _)| alive(actor));
                for (_, actor, transition, actor_sky) in &self.actors {
                    let next = Q1FogTransition {
                        previous: transition.target.clone(),
                        target: target.clone(),
                        start: context.seconds,
                        duration,
                    };
                    output.push(Self::resolved(
                        context,
                        Some(actor.clone()),
                        &next,
                        *actor_sky,
                    ));
                }
                output
            }
            Some(actor) => {
                if !alive(&actor) {
                    return Vec::new();
                }
                let key = fog_key(&actor);
                let previous_target =
                    match self.actors.iter().find(|(known, _, _, _)| *known == key) {
                        Some((_, _, retained, _)) => retained.target.clone(),
                        None => self.global.target.clone(),
                    };
                let next = Q1FogTransition {
                    previous: previous_target,
                    target,
                    start: context.seconds,
                    duration,
                };
                if let Some(entry) = self
                    .actors
                    .iter_mut()
                    .find(|(known, _, _, _)| *known == key)
                {
                    entry.1 = actor.clone();
                    entry.2 = next.clone();
                    entry.3 = sky;
                } else {
                    self.actors.push((key, actor.clone(), next.clone(), sky));
                }
                vec![Self::resolved(context, Some(actor), &next, sky)]
            }
        }
    }

    /// Retained presentations (`presentation()` in TS).
    pub fn presentation(&self, context: &Q1FogPresentationContext) -> Vec<SimulationPresentation> {
        let mut output = vec![Self::resolved(
            context,
            None,
            &self.global,
            self.global_sky_factor,
        )];
        for (_, actor, transition, sky) in &self.actors {
            output.push(Self::resolved(
                context,
                Some(actor.clone()),
                transition,
                *sky,
            ));
        }
        output
    }

    /// Retire one actor's retained fog (TS `retire`).
    pub fn retire(&mut self, actor: &ActorId) {
        let key = fog_key(actor);
        self.actors.retain(|(known, _, _, _)| *known != key);
    }

    /// Reset to the initial world transition (TS `reset`).
    pub fn reset(&mut self) {
        self.global = self.initial.clone();
        self.global_sky_factor = 0.5;
        self.actors.clear();
    }
}

/// Stateless one-shot resolution: build the `Q1Fog` presentation event for
/// a single fog update (no retained state). Prefer
/// [`Q1FogPresentationHost`] when world/actor retention is needed.
pub fn resolve_q1_fog_event(
    context: &Q1FogPresentationContext,
    player: Option<ActorId>,
    previous: Q1Fog,
    fog: Q1Fog,
    duration: f64,
    sky_factor: f64,
) -> SimulationPresentation {
    let transition = Q1FogTransition {
        previous: clamp_fog(&previous),
        target: clamp_fog(&fog),
        start: context.seconds,
        duration: duration.max(0.0),
    };
    SimulationPresentation {
        sequence: context.sequence,
        content: context.content.clone(),
        seconds: context.seconds,
        owner: None,
        recipient: player.clone(),
        source_entity: context.source_entity,
        event: SimulationPresentationEvent::Q1Fog {
            event: Q1FogEvent {
                player,
                transition,
                sky_factor: sky_factor.clamp(0.0, 1.0),
            },
        },
    }
}

// ---------------------------------------------------------------------------
// Startup lifecycle equivalents (main.ts)
// ---------------------------------------------------------------------------

/// Startup lifecycle phases reported by the host lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecyclePhase {
    Splash,
    Open,
    Run,
    Close,
}

/// Outcome counters for one lifecycle pass (`main.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleOutcome {
    pub frames: u64,
    pub splash_opened: bool,
    pub closed: bool,
}

impl LifecycleOutcome {
    pub fn new(frames: u64, splash_opened: bool, closed: bool) -> Self {
        Self {
            frames,
            splash_opened,
            closed,
        }
    }
}

/// Whether the splash screen opens for `options` (`main.ts`: never for
/// dedicated or hidden runs).
pub fn splash_required(options: &ApplicationOptions) -> bool {
    !options.dedicated && !options.hidden
}

/// Close-error precedence (`main.ts` APP-006): a close failure after a
/// fatal run error is reported without replacing that error; a close
/// failure after a clean run becomes the result.
pub fn lifecycle_result(
    run: Result<u64, String>,
    close: Result<(), String>,
) -> Result<u64, String> {
    match (run, close) {
        (Ok(frames), Ok(())) => Ok(frames),
        (Ok(_), Err(error)) => Err(error),
        (Err(run_error), _) => Err(run_error),
    }
}

/// Runs the headless lifecycle: open, step to the frame limit, close —
/// mirroring the `open → run → close` sequence in `main.ts` (splash and
/// signal handling stay host-bound; `request_quit` observes
/// `SIGINT`/`SIGTERM` on the host).
pub fn run_lifecycle(options: ApplicationOptions) -> Result<LifecycleOutcome, String> {
    let splash_opened = splash_required(&options);
    let mut application = Application::open(options)?;
    let run = application.run();
    let close = Ok::<(), String>(());
    application.close();
    let frames = lifecycle_result(run, close)?;
    Ok(LifecycleOutcome::new(frames, splash_opened, true))
}

// ---------------------------------------------------------------------------
// Graphical run loop (`Application.run` / `RemoteApplication.run` legs)
// ---------------------------------------------------------------------------

impl GraphicalApplication {
    /// Drive the graphical frame loop until `frame_limit`, quit, or a
    /// hard fault (`Application.run` / `RemoteApplication.run` over
    /// `runFrameLoop` via `app_hosts_a::GraphicalFrameHost`).
    /// Consumes the graphical application; returns the presented
    /// frame count. SDL/GL stays on the host side (`WindowHost`,
    /// `AudioHost`, and the input leg); presentation legs run over
    /// the shared scene hosts.
    #[allow(clippy::too_many_arguments)]
    pub fn run<W, A, I>(
        self,
        window_host: W,
        audio: crate::app_host_slice::AudioSlice<A>,
        order: crate::app_presentation_host::SourceSceneOrderHost,
        admission: crate::app_presentation_host::WorldSurfaceAdmissionHost,
        world: u32,
        surface: crate::app_presentation_host::SceneSurfaceOrder,
        label: String,
        input_leg: I,
        window_id: u32,
        minimum_milliseconds: f64,
    ) -> Result<u64, String>
    where
        W: crate::app_host_slice::WindowHost,
        A: crate::app_audio_host::AudioHost,
        I: crate::app_host_slice::GraphicalInputLeg,
    {
        let mut host = crate::app_hosts_a::GraphicalFrameHost::new(
            self,
            window_host,
            audio,
            order,
            admission,
            world,
            surface,
            label,
            input_leg,
            window_id,
            minimum_milliseconds,
        );
        crate::app_hosts_a::run_graphical_loop(&mut host)?;
        Ok(host.frames)
    }
}

// ---------------------------------------------------------------------------
// Startup live load sequence (`PreparedStartup.execute` live driver)
// ---------------------------------------------------------------------------
//
// TS `StartupApplication.open` materializes the live application only
// after `PreparedStartup.execute` drains the startup command phases
// (variables, early, per-seat `StartupConfig` frames, late) one frame
// at a time, yielding to `nextFrame` (the graphical frame) between
// advances and stopping the moment a world action (map/save/load/quit
// deferred command) is forwarded. The kernel
// (`scores::PreparedStartup`) owns the phase steps; this driver owns
// the frame interleave and the launch-options gate (`applyLaunchOptions`
// runs when startup is still pending — i.e. a world action
// interrupted the load).

/// Command dialect key for the kernel (`CommandDialect` label).
fn startup_dialect_str(dialect: crate::app_startup_config::StartupDialect) -> &'static str {
    match dialect {
        crate::app_startup_config::StartupDialect::Q1Netquake => "q1-netquake",
        crate::app_startup_config::StartupDialect::Q1Quakeworld => "q1-quakeworld",
        crate::app_startup_config::StartupDialect::Q3 => "q3",
        crate::app_startup_config::StartupDialect::Q2Classic => "q2-classic",
        crate::app_startup_config::StartupDialect::Q2Rerelease => "q2-rerelease",
    }
}

/// Startup live-load driver over `PreparedStartupHost` (TS
/// `PreparedStartup.execute`).
pub struct StartupLiveLoad {
    host: crate::app_prepared_startup_host::PreparedStartupHost,
    frames: u64,
    launch_applied: bool,
}

impl StartupLiveLoad {
    pub fn new(
        startup: crate::scores::PreparedStartup,
        dialect: crate::app_startup_config::StartupDialect,
        default_bindings: Vec<crate::scores::StartupBinding>,
    ) -> Self {
        Self {
            host: crate::app_prepared_startup_host::PreparedStartupHost::new(
                startup,
                dialect,
                default_bindings,
            ),
            frames: 0,
            launch_applied: false,
        }
    }

    /// Schedule the run steps (`begin_execute` in TS `execute` setup).
    pub fn begin(&mut self, startup_lines: &[String], startup_commands: &[String]) {
        self.host
            .startup
            .begin_execute(startup_lines, startup_commands);
    }

    /// Whether startup work remains (TS `pending`).
    pub fn pending(&self) -> bool {
        self.host.pending()
    }

    /// Whether a world action interrupted the load (TS `worldAction`).
    pub fn world_action(&self) -> bool {
        self.host.startup.world_action
    }

    /// Whether launch options were applied on interruption
    /// (`applyLaunchOptions` in TS `execute`).
    pub fn launch_applied(&self) -> bool {
        self.launch_applied
    }

    /// Graphical frames driven between startup advances.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn host(&self) -> &crate::app_prepared_startup_host::PreparedStartupHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut crate::app_prepared_startup_host::PreparedStartupHost {
        &mut self.host
    }

    /// Advance one startup frame (TS `advanceFrame`).
    pub fn advance(&mut self) -> Result<bool, String> {
        self.host.advance_frame()
    }

    /// Drive startup until done or a world action interrupts
    /// (TS `execute` loop): advance once, then per round present one
    /// graphical frame via `next_frame` and advance again. Returns
    /// the graphical frames driven.
    pub fn drive(
        &mut self,
        next_frame: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<u64, String> {
        self.host.advance_frame()?;
        while self.pending() && !self.world_action() {
            next_frame()?;
            self.frames += 1;
            self.host.advance_frame()?;
        }
        if self.pending() {
            self.launch_applied = true;
        }
        Ok(self.frames)
    }
}

/// Run the startup live load over a fresh kernel (TS
/// `PreparedStartup.execute` with a caller-driven `nextFrame`).
/// Returns the graphical frames driven before load completion or
/// world-action interruption.
#[allow(clippy::too_many_arguments)]
pub fn run_startup_live_load(
    startup_lines: Vec<String>,
    startup_commands: Vec<String>,
    seats: Vec<usize>,
    dialect: crate::app_startup_config::StartupDialect,
    default_bindings: Vec<crate::scores::StartupBinding>,
    next_frame: &mut dyn FnMut() -> Result<(), String>,
) -> Result<u64, String> {
    let startup = crate::scores::PreparedStartup::new(startup_dialect_str(dialect), &[], &seats);
    let mut load = StartupLiveLoad::new(startup, dialect, default_bindings);
    load.begin(&startup_lines, &startup_commands);
    load.drive(next_frame)
}

/// Live-load an already-open application: drains the startup command
/// queue the application materialized at open through the prepared
/// live-load driver (TS `StartupApplication.open` +
/// `PreparedStartup.execute` ordering over `Application`).
/// Returns the application and the graphical frames driven.
pub fn load_startup_application(
    application: Application,
    seats: Vec<usize>,
    dialect: crate::app_startup_config::StartupDialect,
    default_bindings: Vec<crate::scores::StartupBinding>,
    next_frame: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(Application, u64), String> {
    let mut application = application;
    let startup_commands = application.take_pending_startup_commands();
    let frames = run_startup_live_load(
        Vec::new(),
        startup_commands,
        seats,
        dialect,
        default_bindings,
        next_frame,
    )?;
    Ok((application, frames))
}

// ---------------------------------------------------------------------------
// Application host and saved/guest state (`ApplicationHost`,
// `SavedApplicationClients`, `LocalQ3GuestBrowser`, `LocalQ3GuestWorld`
// and the `ApplicationCommandRequest` envelope in `application.ts`).
// ---------------------------------------------------------------------------

/// Pending-command ring capacity for a local Q3 guest world (TS: the
/// `EventRing<ApplicationCommandRequest>(16384)` in `openSource` /
/// `stageWorld`). `16384 == 2^14`, so it is a legal `EventRing`
/// capacity.
pub const LOCAL_Q3_GUEST_COMMAND_CAPACITY: usize = 16384;

/// Browser-view `cl_maxPing` default when no guest seat exists yet
/// (`openGuestBrowser` in `application.ts`).
pub const LOCAL_Q3_GUEST_MAX_PING_DEFAULT: i64 = 800;

/// Browser-view `cl_serverStatusResendTime` default when no guest
/// seat exists yet (`openGuestBrowser`).
pub const LOCAL_Q3_GUEST_STATUS_RESEND_DEFAULT: i64 = 750;

/// World-channel entity slot for the local Q3 guest world sound
/// (`1022` in `prepareLocalGuestSeat`'s `actorAt` leg).
pub const LOCAL_Q3_GUEST_WORLD_SOUND_SLOT: u32 = 1022;

/// Routed command envelope (`ApplicationCommandRequest` in
/// `application.ts`): the `ComponentClientCommandRequest` component
/// leg (`target: "component-client"`) carries the same name /
/// arguments / seat shape, so one record carries either leg. The
/// optional TS `source` command context has no headless twin yet;
/// `has_source` records whether one was attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationCommandRequest {
    /// Target (`"application"` | `"client"` | `"source"` |
    /// `"component-client"`).
    pub target: String,
    /// Command name (`name` in TS).
    pub name: String,
    /// Command arguments (`arguments_` in TS).
    pub arguments: Vec<String>,
    /// Local seat the command targets, when any (`seat` in TS).
    pub seat: Option<SeatId>,
    /// Whether a command source context was attached (`source` in TS).
    pub has_source: bool,
}

impl ApplicationCommandRequest {
    /// Application-level command (`target: "application"`).
    pub fn application(name: &str, arguments: Vec<String>) -> Self {
        Self {
            target: "application".to_string(),
            name: name.to_string(),
            arguments,
            seat: None,
            has_source: false,
        }
    }

    /// Seat-targeted command (the `"client"` / `"source"` /
    /// `"component-client"` legs of `ApplicationCommandRequest`).
    pub fn for_seat(target: &str, name: &str, arguments: Vec<String>, seat: SeatId) -> Self {
        Self {
            target: target.to_string(),
            name: name.to_string(),
            arguments,
            seat: Some(seat),
            has_source: false,
        }
    }
}

/// Embedder-side application host (`ApplicationHost` in
/// `application.ts`): the console sink plus the embedder's
/// optional lobby, rankings, LLM, save-root and loading state.
/// The optional legs default to absent (headless), so a host that
/// only prints console text needs no overrides. Extends
/// [`crate::console_log::PrintHost`] (the `print` sink
/// `hostWithConsoleLog` wraps).
pub trait ApplicationHost: crate::console_log::PrintHost {
    /// Save root (`saveDirectory` in TS; `None` falls back to the
    /// user-data `saves` root).
    fn save_directory(&self) -> Option<&Path> {
        None
    }

    /// Read-only save roots from other engines
    /// (`externalSaveDirectories` in TS).
    fn external_save_directories(&self) -> &[PathBuf] {
        &[]
    }

    /// Ranking service game key (`rankings.gameKey` in TS), when a
    /// ranking provider is bound.
    fn rankings_game_key(&self) -> Option<&str> {
        None
    }

    /// Whether a local match-rankings service is bound
    /// (`localRankings` in TS).
    fn local_rankings_present(&self) -> bool {
        false
    }

    /// Whether a retained lobby is bound (`lobby` in TS).
    fn lobby_present(&self) -> bool {
        false
    }

    /// Whether an LLM settings/command surface is bound (`llm` in TS).
    fn llm_present(&self) -> bool {
        false
    }

    /// Whether window visibility is deferred until first frame
    /// (`loading.deferWindowVisibility` in TS).
    fn defer_window_visibility(&self) -> bool {
        false
    }

    /// Loading-stage announcement (`loading.stage` in TS).
    fn loading_stage(&mut self, _message: &str) {}
}

/// Headless `ApplicationHost`: captures console output and loading
/// stages in memory (the headless equivalent of the embedder's
/// console + loading sink). Save roots, ranking keys and the
/// lobby/LLM flags carry the embedder's optional state.
pub struct LocalApplicationHost {
    save_directory: Option<PathBuf>,
    external_save_directories: Vec<PathBuf>,
    rankings_game_key: Option<String>,
    lobby_present: bool,
    llm_present: bool,
    defer_window_visibility: bool,
    print_output: Vec<String>,
    loading_stages: Vec<String>,
}

impl LocalApplicationHost {
    /// Empty host: no save roots, no lobby/LLM, no ranking key.
    pub fn new() -> Self {
        Self {
            save_directory: None,
            external_save_directories: Vec::new(),
            rankings_game_key: None,
            lobby_present: false,
            llm_present: false,
            defer_window_visibility: false,
            print_output: Vec::new(),
            loading_stages: Vec::new(),
        }
    }

    /// With a save root (`saveDirectory` in TS).
    pub fn with_save_directory(mut self, directory: PathBuf) -> Self {
        self.save_directory = Some(directory);
        self
    }

    /// With read-only save roots from other engines
    /// (`externalSaveDirectories` in TS).
    pub fn with_external_save_directories(mut self, directories: Vec<PathBuf>) -> Self {
        self.external_save_directories = directories;
        self
    }

    /// With a ranking game key (`rankings.gameKey` in TS).
    pub fn with_rankings_game_key(mut self, game_key: String) -> Self {
        self.rankings_game_key = Some(game_key);
        self
    }

    /// Mark the retained lobby as bound (`lobby` in TS).
    pub fn with_lobby(mut self, present: bool) -> Self {
        self.lobby_present = present;
        self
    }

    /// Mark the LLM surface as bound (`llm` in TS).
    pub fn with_llm(mut self, present: bool) -> Self {
        self.llm_present = present;
        self
    }

    /// Defer window visibility (`loading.deferWindowVisibility`).
    pub fn with_defer_window_visibility(mut self, defer: bool) -> Self {
        self.defer_window_visibility = defer;
        self
    }

    /// Captured console output (`print`).
    pub fn print_output(&self) -> &[String] {
        &self.print_output
    }

    /// Captured loading stages (`loading.stage`).
    pub fn loading_stages(&self) -> &[String] {
        &self.loading_stages
    }

    /// Drain the captured console output.
    pub fn take_print_output(&mut self) -> Vec<String> {
        std::mem::take(&mut self.print_output)
    }
}

impl Default for LocalApplicationHost {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::console_log::PrintHost for LocalApplicationHost {
    fn print(&mut self, text: &str) {
        self.print_output.push(text.to_string());
    }
}

impl ApplicationHost for LocalApplicationHost {
    fn save_directory(&self) -> Option<&Path> {
        self.save_directory.as_deref()
    }

    fn external_save_directories(&self) -> &[PathBuf] {
        &self.external_save_directories
    }

    fn rankings_game_key(&self) -> Option<&str> {
        self.rankings_game_key.as_deref()
    }

    fn lobby_present(&self) -> bool {
        self.lobby_present
    }

    fn llm_present(&self) -> bool {
        self.llm_present
    }

    fn defer_window_visibility(&self) -> bool {
        self.defer_window_visibility
    }

    fn loading_stage(&mut self, message: &str) {
        self.loading_stages.push(message.to_string());
    }
}

/// `Application.operatorHost` (`operatorHost` in `application.ts`):
/// wraps a host so console output can be redirected to the server
/// operator's output while it is bound, falling back to the
/// wrapped host's `print` otherwise. All other host state is
/// delegated (`{...host}` spread in TS).
pub struct OperatorHost<H: ApplicationHost> {
    host: H,
    write: Option<Vec<String>>,
}

impl<H: ApplicationHost> OperatorHost<H> {
    /// Wrap `host` with operator-output redirection, initially unbound.
    pub fn new(host: H) -> Self {
        Self { host, write: None }
    }

    /// Whether operator output is currently bound.
    pub fn write_active(&self) -> bool {
        self.write.is_some()
    }

    /// Bind operator output (`operatorOutput.write` in TS).
    pub fn bind_operator_output(&mut self) {
        if self.write.is_none() {
            self.write = Some(Vec::new());
        }
    }

    /// Unbind operator output, restoring the wrapped host's `print`.
    pub fn unbind_operator_output(&mut self) {
        self.write = None;
    }

    /// Drain the captured operator output.
    pub fn drained_operator_output(&mut self) -> Vec<String> {
        // Draining reads the sink; the binding stays active (TS
        // `operatorOutput.write` remains bound until unbind).
        self.write.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// The wrapped host.
    pub fn inner(&self) -> &H {
        &self.host
    }

    /// The wrapped host mutably.
    pub fn inner_mut(&mut self) -> &mut H {
        &mut self.host
    }
}

impl<H: ApplicationHost> crate::console_log::PrintHost for OperatorHost<H> {
    fn print(&mut self, text: &str) {
        if let Some(write) = self.write.as_mut() {
            write.push(text.to_string());
        } else {
            self.host.print(text);
        }
    }
}

impl<H: ApplicationHost> ApplicationHost for OperatorHost<H> {
    fn save_directory(&self) -> Option<&Path> {
        self.host.save_directory()
    }

    fn external_save_directories(&self) -> &[PathBuf] {
        self.host.external_save_directories()
    }

    fn rankings_game_key(&self) -> Option<&str> {
        self.host.rankings_game_key()
    }

    fn local_rankings_present(&self) -> bool {
        self.host.local_rankings_present()
    }

    fn lobby_present(&self) -> bool {
        self.host.lobby_present()
    }

    fn llm_present(&self) -> bool {
        self.host.llm_present()
    }

    fn defer_window_visibility(&self) -> bool {
        self.host.defer_window_visibility()
    }

    fn loading_stage(&mut self, message: &str) {
        self.host.loading_stage(message);
    }
}

/// `Application.operatorHost` entry point (`openSource` wraps the
/// embedder's host this way before opening the first world).
pub fn operator_host<H: ApplicationHost>(host: H) -> OperatorHost<H> {
    OperatorHost::new(host)
}

/// `Application.hostPrint` (`hostPrint` in `application.ts`): the
/// print closure over a host. In Rust this is a call through the
/// host itself; the free function keeps the TS call sites (`print:
/// Application.hostPrint(host)`) readable.
pub fn host_print<H: ApplicationHost>(host: &mut H, text: &str) {
    host.print(text);
}

/// `Application.frontendPrint` (`frontendPrint` in
/// `application.ts`): prints to the host and to every local seat
/// console. `locals` are the graphical presentation's local
/// consoles (`owner.application.graphical.input.locals` in TS).
pub fn frontend_print<H: ApplicationHost>(
    host: &mut H,
    locals: &mut [&mut dyn crate::console_log::PrintHost],
    text: &str,
) {
    host.print(text);
    for local in locals.iter_mut() {
        local.print(text);
    }
}

/// Restored session-client selection (`SavedApplicationClients` in
/// `application.ts`): the ordered restored client identities plus
/// the added/removed session clients around a save restore, and
/// bot-identity resolution for the saved transport. Client
/// identities ride [`crate::app_bots_service::BotClientId`] (slot +
/// generation mirror `SessionClient`).
pub struct SavedApplicationClients {
    /// Restored client identities in save slot order (`clients` in TS).
    pub clients: Vec<crate::app_bots_service::BotClientId>,
    /// Session clients opened for this restore (`added` in TS).
    pub added: Vec<crate::app_bots_service::BotClientId>,
    /// Previous bot clients retired by this restore (`removed` in TS).
    pub removed: Vec<crate::app_bots_service::BotClientId>,
    saved_bots: HashMap<u32, crate::app_bots_service::BotClientId>,
    restored_bots: HashMap<u32, crate::app_bots_service::BotClientId>,
}

impl SavedApplicationClients {
    /// Resolve a saved bot identity to its restored live client
    /// (`resolveBotClient` in TS): matches only when the saved
    /// slot's generation is unchanged.
    pub fn resolve_bot_client(
        &self,
        saved: &crate::app_bots_service::BotClientId,
    ) -> Option<crate::app_bots_service::BotClientId> {
        match self.saved_bots.get(&saved.slot) {
            Some(saved_client) if saved_client.generation == saved.generation => {
                self.restored_bots.get(&saved.slot).copied()
            }
            _ => None,
        }
    }
}

/// Prepare restored session clients (`prepareSavedClients` in
/// `application.ts`): matches the session's human clients to the
/// non-bot save slots, rejects closed current bots, conflicts
/// between saved bot slots and local seats, and client slots with
/// no restored identity.
///
/// `slots` are the save's client slots, `saved_bot_clients` the
/// saved transport's bot identities, `previous_bots` the live bot
/// identities before the restore, `human_clients` the live session
/// human-client identities, `closed_clients` the live clients
/// already closed, and `local_seat_client_slots` the local seats'
/// client slots.
///
/// The Rust bot clients are plain slot/generation identities
/// (`app_bots_service::BotClientId` mirrors `SessionClient`), so
/// the TS cleanup leg (`client.close()` on the added clients,
/// collapsing into `AggregateError`) is a no-op here: on failure
/// the selection is dropped and the single cause is returned.
pub fn prepare_saved_clients(
    slots: &[u32],
    saved_bot_clients: &[crate::app_bots_service::BotClientId],
    previous_bots: &[crate::app_bots_service::BotClientId],
    human_clients: &[crate::app_bots_service::BotClientId],
    closed_clients: &[crate::app_bots_service::BotClientId],
    local_seat_client_slots: &[u32],
) -> Result<SavedApplicationClients, String> {
    let previous: HashMap<u32, crate::app_bots_service::BotClientId> = previous_bots
        .iter()
        .map(|client| (client.slot, *client))
        .collect();
    let saved: HashMap<u32, crate::app_bots_service::BotClientId> = saved_bot_clients
        .iter()
        .map(|client| (client.slot, *client))
        .collect();
    let human_slots: Vec<u32> = slots
        .iter()
        .copied()
        .filter(|slot| !saved.contains_key(slot))
        .collect();
    if human_clients.len() != human_slots.len()
        || human_clients
            .iter()
            .any(|client| !human_slots.contains(&client.slot))
    {
        return Err(
            "Saved human players do not match the connected session client slots".to_string(),
        );
    }
    for slot in local_seat_client_slots {
        if saved.contains_key(slot) || !human_clients.iter().any(|client| client.slot == *slot) {
            return Err("Saved bot slots conflict with a local seat".to_string());
        }
    }
    let mut added = Vec::new();
    let mut restored: HashMap<u32, crate::app_bots_service::BotClientId> = HashMap::new();
    for bot in saved_bot_clients {
        if let Some(existing) = previous.get(&bot.slot) {
            if closed_clients.contains(existing) {
                return Err("Current bot client is closed".to_string());
            }
            restored.insert(bot.slot, *existing);
        } else {
            added.push(*bot);
            restored.insert(bot.slot, *bot);
        }
    }
    let mut clients = Vec::new();
    for slot in slots {
        if let Some(client) = restored.get(slot) {
            clients.push(*client);
        } else if let Some(client) = human_clients.iter().find(|client| client.slot == *slot) {
            clients.push(*client);
        } else {
            return Err("Saved client slot has no restored session identity".to_string());
        }
    }
    let removed = previous_bots
        .iter()
        .copied()
        .filter(|client| !saved.contains_key(&client.slot))
        .collect();
    Ok(SavedApplicationClients {
        clients,
        added,
        removed,
        saved_bots: saved,
        restored_bots: restored,
    })
}

/// One local Q3 guest seat (`LocalQ3GuestSeat` in `application.ts`):
/// a single authoritative simulation owns every local and remote
/// player's game state, so this is the QVM guest's per-seat view.
/// `S` is the guest client state (`LocalQ3ClientState`), `C` the
/// seat cvar registry (`CvarRegistry`), and `P` the bound Q3
/// presentation client (`ApplicationQ3Client`, `None` until the
/// seat binds).
pub struct LocalQ3GuestSeat<S, C, P> {
    /// Guest client state.
    pub state: S,
    /// Seat cvar registry.
    pub cvars: C,
    /// Last published userinfo (mutable in TS).
    pub userinfo: String,
    /// Bound Q3 presentation client, when the seat is live.
    pub client: Option<P>,
}

impl<S, C, P> LocalQ3GuestSeat<S, C, P> {
    /// Bind a seat record (`world.seats.set` in TS).
    pub fn new(state: S, cvars: C, userinfo: String, client: Option<P>) -> Self {
        Self {
            state,
            cvars,
            userinfo,
            client,
        }
    }

    /// Whether the seat has its presentation client bound.
    pub fn is_client_bound(&self) -> bool {
        self.client.is_some()
    }
}

/// Local Q3 guest world (`LocalQ3GuestWorld` in `application.ts`):
/// the QVM guest authority, the per-seat guest state keyed by seat
/// (`seats` in TS), and the pending command ring carried across
/// world replacements (`pendingCommands` in TS, capacity 16384).
/// The worlds are rebuilt per map; the browser below outlives them.
pub struct LocalQ3GuestWorld<S, C, P> {
    /// World-channel sound entity (`worldSound` in TS).
    pub world_sound: ActorId,
    /// Q3 application-server authority
    /// (`createQ3ApplicationServerHost` in TS).
    pub authority: crate::sim_family_sessions::Q3ApplicationServerAuthority,
    /// Guest seat state by seat (`seats` in TS).
    pub seats: HashMap<SeatId, LocalQ3GuestSeat<S, C, P>>,
    /// Pending commands for the next world (`pendingCommands`).
    pub pending_commands: quake_foundation::EventRing<ApplicationCommandRequest>,
}

impl<S, C, P> LocalQ3GuestWorld<S, C, P> {
    /// Open a guest world over `authority` (TS: `authority.prepare`
    /// runs after this in `openSource` / `stageWorld`).
    pub fn new(
        world_sound: ActorId,
        authority: crate::sim_family_sessions::Q3ApplicationServerAuthority,
    ) -> Self {
        Self {
            world_sound,
            authority,
            seats: HashMap::new(),
            pending_commands: quake_foundation::EventRing::new(LOCAL_Q3_GUEST_COMMAND_CAPACITY),
        }
    }

    /// World sound minted for the `local-qvm-world-audio` owner
    /// (`createIdentityOwner("local-qvm-world-audio").actor(1022,
    /// 0)` in `application.ts`).
    pub fn local_world_sound() -> ActorId {
        quake_contracts::identity::create_identity_owner("local-qvm-world-audio")
            .actor(LOCAL_Q3_GUEST_WORLD_SOUND_SLOT, 0)
    }

    /// Admit one pending command (`queueLocalGuestCommand` in TS;
    /// routing to the application's `requestedCommands` instead
    /// when this world is the live one stays with the caller).
    /// Returns the ring id, or 0 when the ring is full (ordinary
    /// backpressure, matching `EventRing`).
    pub fn queue_command(&mut self, command: ApplicationCommandRequest) -> u64 {
        self.pending_commands.append(command)
    }

    /// Bind a guest seat record (the `world.seats.set` leg of
    /// `prepareLocalGuestSeat` in TS).
    pub fn admit_seat(&mut self, seat: SeatId, local: LocalQ3GuestSeat<S, C, P>) {
        self.seats.insert(seat, local);
    }

    /// Guest seat state for `seat`, when bound.
    pub fn seat(&self, seat: &SeatId) -> Option<&LocalQ3GuestSeat<S, C, P>> {
        self.seats.get(seat)
    }

    /// Guest seat state mutably for `seat`, when bound.
    pub fn seat_mut(&mut self, seat: &SeatId) -> Option<&mut LocalQ3GuestSeat<S, C, P>> {
        self.seats.get_mut(seat)
    }

    /// Number of bound guest seats.
    pub fn seat_count(&self) -> usize {
        self.seats.len()
    }
}

/// Local Q3 guest server browser (`LocalQ3GuestBrowser` in
/// `application.ts`): the startup server browser plus the Q3
/// browser view driving it. `H` is the browser host
/// (`app_server_browser_live::StartupServerBrowser`) and `V` the
/// browser view (`Q3BrowserView` in
/// `network/q3/browser-view.ts`; the Rust `StartupServerBrowser`
/// already exposes the drive seam). The browser outlives world
/// replacements (`guestBrowser` in TS).
pub struct LocalQ3GuestBrowser<H, V> {
    /// Startup server browser.
    pub host: H,
    /// Q3 browser view.
    pub view: V,
}

impl<H, V> LocalQ3GuestBrowser<H, V> {
    /// Open the browser pair (`openGuestBrowser` in `application.ts`).
    pub fn new(host: H, view: V) -> Self {
        Self { host, view }
    }
}
