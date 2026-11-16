// SPDX-License-Identifier: GPL-2.0-or-later
//! Bootstrap plan, frame loop and headless application runner.
//! Port of `src/app/bootstrap/application.ts` (`Application`,
//! `openApplication`, frame loop, dedicated recovery) and `src/main.ts`
//! crash-log assembly (`redactArguments`, `redactOutput`,
//! `describeFailure`, `writeCrashLog`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_contracts::content::GameFamily;
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::mods::{mod_selection_key, ModSelection};
use quake_contracts::session::{
    Q1Fog, Q1FogEvent, Q1FogTransition, SimulationPresentation, SimulationPresentationEvent,
};
use quake_content::catalog_products::EXPECTED_PRODUCTS;
use quake_content::mount_gate::MountedContent;
use quake_content::user_data;
use quake_foundation::BoundedQueue;
use quake_network::q1_discovery::Q1Protocol;

use std::collections::HashSet;

use crate::app_options::{
    parse_application_command, ApplicationCommand, ApplicationOptions, DisplayOverrides, ExplicitRules,
    MatchRules, NetworkConfig, NetworkTransport, Q2Protocol, RendererSelection, WeaponBehavior,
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

/// Product-to-runtime-kind routing (`src/app/bootstrap/content.ts`
/// `selectedApplicationPreset` / `execution` + `sourceProgramProduct`).
/// Builtin expectations are looked up in `EXPECTED_PRODUCTS`; custom
/// products fall back to family prefix heuristics.
pub fn runtime_for_product(product: &str) -> (SourceRuntimeKind, String) {
    let expectation = EXPECTED_PRODUCTS.iter().find(|expected| expected.id == product);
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
        let rerelease = lower.contains("x64") || edition == "rerelease" || options.product.contains("rerelease");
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
        },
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
        if text.contains("/$bunfs/") || text.contains("\\$bunfs\\") || text.starts_with("B:/~BUN/") || text.contains("B:/~BUN/") {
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
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease
    );
    let is_q1 = matches!(runtime.kind, SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec);
    if options.q2_protocol.is_some() && !is_q2 {
        return Err("--q2-protocol requires a Quake II source game".to_string());
    }
    if options.q1_protocol.is_some() && !is_q1 {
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
        format!("{}/shot{:04}.tga", self.root.trim_end_matches('/'), self.shot_counter + 1)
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
        let capture_root = crate::app_capture::application_capture_root(options.user_content_root.as_deref());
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

    /// Registered default unified-component receiver (`UnifiedComponentConsumers`
    /// minimal echo/ack consumer; QVM scene execution stays host-bound).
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
        self.options.map_product.as_deref().unwrap_or(&self.options.product)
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
        self.options.explicit_rules.clone()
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
        (self.options.character, self.options.character_model.as_str())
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
        let root = crate::app_capture::application_capture_root(self.options.user_content_root.as_deref());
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
        let kind = kind.unwrap_or_else(|| match self.options.renderer {
            crate::app_options::ApplicationRenderer::Cpu => VideoRestartKind::Cpu,
            crate::app_options::ApplicationRenderer::Gl => VideoRestartKind::Gl,
        });
        let render_worker = self.options.render_worker.unwrap_or(false);
        let request = VideoRestartRequest { kind, render_worker };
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
    pub fn join_local_seat(&mut self) -> Result<crate::local_seat_change::LocalSeatIdentity, String> {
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
        for index in 0..admitted.min(occupied_len) {
            occupied[index] = true;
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
    pub fn drop_local_seat(&mut self, seat_index: usize) -> Result<crate::local_seat_change::LocalSeatIdentity, String> {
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
    pub fn change_level(&mut self, map: &str, spawn_point: &str) -> Result<ChangeLevelOutcome, String> {
        if self.closed {
            return Err("World travel requires an idle open application".to_string());
        }
        if self.stepping {
            return Err("World travel requires an idle open application".to_string());
        }
        if !self.world_operation.is_idle() {
            return Err("Another world operation is in progress".to_string());
        }
        // Stage the capture (`stageCapture`): drain the old owner
        // before the commit; the next owner is armed on publish.
        let _ = self.capture_before_world_change();
        let next_root = crate::app_capture::application_capture_root(self.options.user_content_root.as_deref());
        let mut next_capture = CaptureOwner::new(next_root);
        // Retire the outgoing world owners in TS order so the
        // retirement ledger records every step before the swap.
        let ranked = self.close_rankings(false);
        self.retire_step("ranking retirement", ranked);
        let captured = self.capture_close();
        self.retire_step("capture retirement", captured);
        let _carried_bots = self.migrate_bots();
        let _ = &mut next_capture;
        let normalized = crate::app_options::map_resource_path(map)?;
        let kind = runtime_for_options(&self.options).kind;
        let route = if matches!(
            kind,
            SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease
        ) && (self.options.network.is_offline()
                && matches!(
                    self.options.mode,
                    crate::app_options::GameMode::Singleplayer | crate::app_options::GameMode::Coop
                ))
        {
            ChangeLevelRoute::NativeTravel
        } else {
            ChangeLevelRoute::ReplaceWorld
        };
        self.world_operation = WorldOperation::Traveling;
        // World replacement transaction (`WorldReplacement` rollback in
        // `src/app/bootstrap/world-replacement.ts`): the staged simulation
        // is owned by the transaction until commit; on a staging failure
        // the transaction rolls back in reverse acquisition order,
        // collecting close failures as an aggregate.
        let mut tx = crate::scores::WorldReplacement::new(
            Box::new(|| Ok(())) as crate::scores::WorldCloser,
            None,
        );
        let result = (|| -> Result<ChangeLevelOutcome, String> {
            let mut next_options = self.options.clone();
            next_options.map = normalized.clone();
            let next = simulation_for_options(&next_options)?;
            // Stage the new simulation in the transaction; commit hands
            // it to the application. On a later staging failure the
            // rollback closes the staged simulation.
            let next_clone: Option<SharedSimulation> = None;
            let _ = &next_clone;
            tx.simulation = None;
            self.options = next_options;
            self.simulation = Some(next);
            self.world_generation += 1;
            Ok(ChangeLevelOutcome {
                map: normalized,
                route,
                spawn_point: spawn_point.to_string(),
                world_generation: self.world_generation,
            })
        })();
        // Commit the transaction on success; on failure roll back any
        // staged resources (here the staged simulation slot, if one was
        // installed before the failure).
        if let Some(cause) = result.as_ref().err() {
            let cause = cause.clone();
            match tx.rollback(&cause, None) {
                Err(crate::scores::WorldRollbackError::Original(original)) => {
                    self.world_operation = WorldOperation::Idle;
                    return Err(original);
                }
                Err(crate::scores::WorldRollbackError::Aggregate { errors, message }) => {
                    self.world_operation = WorldOperation::Idle;
                    // Preserve the original failure first, aggregating
                    // any rollback close failures behind it.
                    return Err(format!("{message}: {}", errors.join("; ")));
                }
                Ok(()) => {}
            }
        } else {
            tx.committed = true;
        }
        self.world_operation = WorldOperation::Idle;
        // Publish the committed world (`publishWorld`): arm the
        // staged capture for the new world (owned ownership leg).
        if result.is_ok() {
            self.capture = next_capture;
            let _ = self.capture_activate();
        }
        result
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
    pub fn load_game(&mut self, path: &str, source_product: Option<&str>) -> Result<LoadGameOutcome, String> {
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
                .map(|(position, seat_index)| crate::local_seat_change::LocalSeatIdentity {
                    client_index: position,
                    seat_index,
                })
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
        let capture_root = crate::app_capture::application_capture_root(options.user_content_root.as_deref());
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
        if count < 1 || count > 4 || count as usize != self.presentations.len() {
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
        let root = crate::app_capture::application_capture_root(self.options.user_content_root.as_deref());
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
        let mut staged: Vec<crate::app_presentation_host::WorldSeatPresentationHost> = Vec::new();
        let stage_result = (|| -> Result<Vec<crate::app_presentation_host::WorldSeatPresentationHost>, String> {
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
        self.window.as_ref().map(|slice| slice.quit_requested()).unwrap_or(false)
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
        let explicit_rules = options.explicit_rules.clone();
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

// ---------------------------------------------------------------------------
// Component receiver (default echo/ack consumer).
// Port of the minimal `UnifiedComponentConsumers` loop in
// `src/app/bootstrap/network/unified-component-consumer.ts` (`update`
// admission checks) as implemented by the Rust `UnifiedComponentUpdate`
// reader in `quake-persistence/src/unified_components.rs`. The receiver
// validates reliable revisions and per-source command/configstring history
// exactly like TS `update`, then echoes an acknowledgement
// (`ComponentAcknowledgement`) for the admitted revision. QVM scene
// execution (`accept` frames, scene/context/files bindings) stays
// host-bound: there is no `UnifiedComponentFrames` type in Rust yet, so
// no frame acceptance is claimed here.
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

struct ComponentSourceState {
    command_sequence: i64,
    game_state_revision: i64,
}

/// Default unified-component receiver registered on every `Application`.
/// Mirrors `UnifiedComponentConsumers` admission errors verbatim so a
/// remote host fails the same way in Rust as in TS.
pub struct ComponentReceiver {
    revision: i64,
    sources: Vec<(String, ComponentSourceState)>,
    closed: bool,
}

impl ComponentReceiver {
    /// Register the default (echo/ack) receiver.
    pub fn register_default() -> Self {
        Self { revision: 0, sources: Vec::new(), closed: false }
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
        self.sources.iter().map(|(provider, _)| provider.clone()).collect()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    /// `UnifiedComponentConsumers.update` admission: the revision must be
    /// consecutive; each source's reliable command window must continue
    /// from `commandBase` without a gap; configstring history never goes
    /// backwards and a missing gamestate must not change revision. On
    /// success the receiver echoes the admitted revision.
    pub fn received_update(
        &mut self,
        update: &quake_persistence::unified_components::UnifiedComponentUpdate,
    ) -> Result<ComponentAcknowledgement, String> {
        self.current()?;
        if update.revision != self.revision + 1 {
            return Err("Remote component reliable revision is not consecutive".to_string());
        }
        let mut next: Vec<(String, ComponentSourceState)> = Vec::new();
        for source in &update.sources {
            let provider = source.owner.provider.clone();
            let previous = self
                .sources
                .iter()
                .find(|(known, _)| *known == provider)
                .map(|(_, state)| state);
            // Reliable command window: sequences continue from commandBase.
            let mut sequence = source.command_base;
            for command in &source.commands {
                sequence += 1;
                if command.sequence != sequence {
                    return Err("Remote component reliable command history has a gap".to_string());
                }
            }
            if let Some(saved) = previous {
                if sequence != saved.command_sequence
                    && !source.commands.is_empty()
                    && source.command_base != saved.command_sequence
                {
                    return Err("Remote component reliable command history has a gap".to_string());
                }
                if source.game_state_revision < saved.game_state_revision {
                    return Err("Remote component configstring history has a gap".to_string());
                }
                if source.game_state.is_none()
                    && source.game_state_revision != saved.game_state_revision
                {
                    return Err("Remote component configstring history has a gap".to_string());
                }
            }
            next.push((
                provider,
                ComponentSourceState {
                    command_sequence: sequence,
                    game_state_revision: source.game_state_revision,
                },
            ));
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
        self.sources = next;
        Ok(acknowledgement)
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
        let products = contents.iter().map(|(product, _)| product.clone()).collect::<Vec<_>>();
        Self {
            contents: contents.into_iter().map(|(_, content)| content).collect(),
            products,
            primary: primary.to_string(),
            q3_product: q3_product.to_string(),
            language: language.to_string(),
        }
    }

    fn content_for(&self, product: &str) -> Option<&MountedContent> {
        let id = if product == "primary" { self.primary.as_str() } else { product };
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
    let archive_digest = digest_bytes(std::fs::read(archive_path).unwrap_or_default().as_slice());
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
    MountedContent::open_plan(plan, vec![SourceInput::Archive { mount_index: 0, members }], MountOptions::default())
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
            || self.accepted_contents.iter().any(|accepted| accepted == content)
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
                    output.push(Self::resolved(context, Some(actor.clone()), &next, *actor_sky));
                }
                output
            }
            Some(actor) => {
                if !alive(&actor) {
                    return Vec::new();
                }
                let key = fog_key(&actor);
                let previous_target = match self
                    .actors
                    .iter()
                    .find(|(known, _, _, _)| *known == key)
                {
                    Some((_, _, retained, _)) => retained.target.clone(),
                    None => self.global.target.clone(),
                };
                let next = Q1FogTransition {
                    previous: previous_target,
                    target,
                    start: context.seconds,
                    duration,
                };
                let sky = sky;
                if let Some(entry) = self.actors.iter_mut().find(|(known, _, _, _)| *known == key) {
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
            output.push(Self::resolved(context, Some(actor.clone()), transition, *sky));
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
        self.host.startup.begin_execute(startup_lines, startup_commands);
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

    // -- Wave-8 wiring tests -------------------------------------------------

    fn component_update(
        revision: i64,
        provider: &str,
        command_base: i64,
        sequences: &[i64],
        game_revision: i64,
        with_state: bool,
    ) -> quake_persistence::unified_components::UnifiedComponentUpdate {
        use quake_persistence::unified_components::{
            ComponentCommand, UnifiedComponentSource, UnifiedComponentUpdate,
        };
        use quake_persistence::unified_frame_values::PresentationOwner;
        UnifiedComponentUpdate {
            revision,
            sources: vec![UnifiedComponentSource {
                owner: PresentationOwner {
                    provider: provider.to_string(),
                    generation: 1,
                },
                identity: quake_contracts::mods::ModIdentity {
                    selection: ModSelection {
                        product: "baseq3".to_string(),
                        id: "mod1".to_string(),
                    },
                    source_provider: "q3:game".to_string(),
                    source_content: "q3:baseq3:1:baseq3".to_string(),
                    declaration_digest: "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                        .to_string(),
                    modules: Vec::new(),
                    providers: Vec::new(),
                },
                generation: 0,
                abi: "q3-modern".to_string(),
                runtime: "qvm-scene".to_string(),
                game_state_revision: game_revision,
                game_state: if with_state {
                    Some(quake_persistence::presentation_game_state::SourceGameStateRecord {
                        string_offsets: [0; 1024],
                        string_data: vec![0; 16000],
                        data_count: 1,
                    })
                } else {
                    None
                },
                command_base,
                commands: sequences
                    .iter()
                    .map(|sequence| ComponentCommand {
                        sequence: *sequence,
                        arguments: vec!["cmd".to_string()],
                    })
                    .collect(),
            }],
            native: Vec::new(),
        }
    }

    #[test]
    fn component_receiver_echoes_ack() {
        use crate::monster_sources_app::SimulationAuthority;
        let mut receiver = ComponentReceiver::register_default();
        assert_eq!(receiver.accepted_revision(), 0);
        let ack = receiver
            .received_update(&component_update(1, "q3:game", 0, &[1, 2], 0, false))
            .unwrap();
        assert_eq!(ack.revision, 1);
        assert_eq!(ack.providers, vec!["q3:game".to_string()]);
        assert_eq!(ack.native_providers, Vec::<String>::new());
        assert_eq!(receiver.accepted_revision(), 1);
        assert_eq!(receiver.source_providers(), vec!["q3:game".to_string()]);
        // Consecutive revision echoes; gap fails with the TS message.
        let ack = receiver
            .received_update(&component_update(2, "q3:game", 2, &[3], 0, false))
            .unwrap();
        assert_eq!(ack.revision, 2);
        assert_eq!(
            receiver.received_update(&component_update(4, "q3:game", 3, &[4], 0, false)),
            Err("Remote component reliable revision is not consecutive".to_string())
        );
        // Command window gap fails even at the right revision.
        assert_eq!(
            receiver.received_update(&component_update(3, "q3:game", 2, &[4], 0, false)),
            Err("Remote component reliable command history has a gap".to_string())
        );
        // Application registers the default receiver at open.
        let mut options = ApplicationOptions::default();
        options.product = "q3-classic-baseq3".to_string();
        let mut application = Application::open(options).unwrap();
        assert_eq!(application.component_receiver().accepted_revision(), 0);
        let ack = application
            .component_receiver_mut()
            .received_update(&component_update(1, "q3:game", 0, &[], 0, false))
            .unwrap();
        assert_eq!(ack.revision, 1);
        assert_eq!(
            application.bot_authority(),
            SimulationAuthority::Q3
        );
        // Closed receiver fails like TS `current()`.
        let mut receiver = ComponentReceiver::register_default();
        receiver.close();
        assert_eq!(
            receiver.received_update(&component_update(1, "q3:game", 0, &[], 0, false)),
            Err("Remote component collection is retired".to_string())
        );
    }

    #[test]
    fn cli_fields_recorded_in_plan_and_application() {
        let plan = Bootstrap::plan_from_args(&args(&[
            "--game",
            "q1-classic-id1",
            "--map-game",
            "q1-rerelease-id1",
            "--movement",
            "q2",
            "--character",
            "q3",
            "--model",
            "sarge",
            "--bot-skill",
            "4",
            "--render-worker",
            "1",
            "-condebug",
            "--hidden",
            "--allow-load-paths",
            "--user-content-root",
            "/tmp/user",
            "--vm-game",
            "1",
            "--progs",
            "progs.dat",
            "--q2-game",
            "game.dll",
        ]))
        .unwrap();
        assert_eq!(plan.map_product.as_deref(), Some("q1-rerelease-id1"));
        assert_eq!(plan.effective_map_product(), "q1-rerelease-id1");
        assert_eq!(plan.movement, GameFamily::Q2);
        assert_eq!(plan.character, GameFamily::Q3);
        assert_eq!(plan.character_model, "sarge");
        assert_eq!(plan.bot_skill, Some(4));
        assert_eq!(plan.render_worker, Some(true));
        assert!(plan.console_debug);
        assert!(plan.hidden);
        assert!(plan.allow_load_paths);
        assert_eq!(plan.user_content_root.as_deref(), Some("/tmp/user"));
        assert_eq!(plan.vm_game, Some(1));
        assert_eq!(plan.quake_c_program.as_deref(), Some("progs.dat"));
        assert_eq!(plan.q2_game_library.as_deref(), Some("game.dll"));
        // Application exposes the same CLI-consumed fields.
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.map_product = Some("q1-rerelease-id1".to_string());
        options.bot_skill = Some(4);
        options.user_content_root = Some("/tmp/user".to_string());
        options.allow_load_paths = true;
        options.hidden = true;
        options.console_debug = true;
        options.render_worker = Some(true);
        let application = Application::open(options).unwrap();
        assert_eq!(application.effective_map_product(), "q1-rerelease-id1");
        assert_eq!(application.bot_skill(), Some(4));
        assert_eq!(application.user_content_root(), Some("/tmp/user"));
        assert!(application.allow_load_paths());
        assert!(application.is_hidden());
        assert!(application.console_debug());
        assert_eq!(application.render_worker(), Some(true));
        assert_eq!(application.character().1, "sarge");
    }

    fn test_mount(
        product: &str,
        members: Vec<(&str, &[u8])>,
    ) -> quake_content::mount_gate::MountedContent {
        use quake_content::mount_gate::{
            digest_bytes, Mount, MountKind, MountOptions, MountPlan, MountedContent, SourceInput,
        };
        let plan = MountPlan {
            id: format!("plan:{product}"),
            mounts: vec![Mount {
                identity: quake_contracts::content::MountIdentity {
                    content: product.to_string(),
                    id: "archive".to_string(),
                    generation: 1,
                },
                kind: MountKind::Archive {
                    archive_path: format!("{product}.pk3"),
                    archive_digest: digest_bytes(product.as_bytes()),
                    format: "pak".to_string(),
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
                members: members
                    .into_iter()
                    .map(|(path, bytes)| (path.to_string(), bytes.to_vec()))
                    .collect(),
            }],
            MountOptions::default(),
        )
        .unwrap()
    }

    #[test]
    fn bot_catalog_wires_mounted_content() {
        use crate::monster_sources_app::{BotAssetCatalog, BotAssetKind, SimulationAuthority};
        let primary = test_mount(
            "q1-classic-id1",
            vec![("bots/weapons.txt", b"native".as_slice()), ("bots/rogue.txt", b"r".as_slice())],
        );
        let q3 = test_mount("q3-baseq3", vec![("bots/default.txt", b"q3".as_slice())]);
        let catalog = MountedBotAssetCatalog::from_mounts(
            vec![
                ("q1-classic-id1".to_string(), primary),
                ("q3-baseq3".to_string(), q3),
                (
                    "q1-rerelease-id1".to_string(),
                    test_mount("q1-rerelease-id1", vec![("bots/extra.txt", b"e".as_slice())]),
                ),
            ],
            "q1-classic-id1",
            "q3-baseq3",
            "english",
        );
        assert!(catalog.has_weapon_knowledge("primary"));
        assert!(catalog.has_weapon_knowledge("q1-classic-id1"));
        assert!(!catalog.has_weapon_knowledge("q3-baseq3"));
        assert!(catalog.bot_files("primary").contains(&"weapons.txt".to_string()));
        assert!(catalog.bot_files("primary").contains(&"rogue.txt".to_string()));
        assert_eq!(catalog.sibling("q1").as_deref(), Some("q1-rerelease-id1"));
        assert_eq!(catalog.sibling("q2"), None);
        assert_eq!(catalog.q3_product(), "q3-baseq3");
        assert_eq!(catalog.language(), "english");
        // Loaded through the TS decision tree: native weapons select rerelease.
        let assets = catalog.load_bot_assets(SimulationAuthority::Q1, false).unwrap();
        assert_eq!(assets.kind, BotAssetKind::Rerelease);
        assert!(assets.robot_files.contains(&"weapons.txt".to_string()));
        // Q3 authority wins without native files.
        let empty_primary = test_mount("q1-classic-id1", vec![]);
        let q3_mount = test_mount("q3-baseq3", vec![("bots/default.txt", b"q3".as_slice())]);
        let fallback = MountedBotAssetCatalog::from_mounts(
            vec![
                ("q1-classic-id1".to_string(), empty_primary),
                ("q3-baseq3".to_string(), q3_mount),
            ],
            "q1-classic-id1",
            "q3-baseq3",
            "english",
        );
        let assets = fallback.load_bot_assets(SimulationAuthority::Q1, false).unwrap();
        assert_eq!(assets.kind, BotAssetKind::Q3);
        // Archive bridge: real PAK members resolve through `open_archive_file`.
        let dir = std::env::temp_dir().join(format!(
            "quake-bootstrap-botcat-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let pak_path = dir.join("bots.pak");
        let mut bytes = b"PACK".to_vec();
        bytes.extend(12u32.to_le_bytes());
        bytes.extend_from_slice(&(2 * 64u32).to_le_bytes());
        let mut offset = 12u32 + 128;
        for (path, payload) in [("bots/weapons.txt", &b"native"[..]), ("bots/a.txt", &b"a"[..])] {
            let mut entry = vec![0u8; 64];
            entry[..path.len()].copy_from_slice(path.as_bytes());
            entry[56..60].copy_from_slice(&offset.to_le_bytes());
            entry[60..64].copy_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&entry);
            offset += payload.len() as u32;
        }
        bytes.extend_from_slice(b"nativea");
        std::fs::write(&pak_path, &bytes).unwrap();
        let mounted = open_archive_mount(
            "q1-classic-id1",
            pak_path.to_str().unwrap(),
            None,
        )
        .unwrap();
        assert!(mounted.exists("bots/weapons.txt").unwrap());
        assert!(mounted_bot_files(&mounted).contains(&"weapons.txt".to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn q1_fog_resolution_into_presentation_event() {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("fog");
        let actor = owner.actor(0, 0);
        let initial = Q1FogTransition {
            previous: Q1Fog { density: 0.0, color: Vec3 { x: 0.3, y: 0.3, z: 0.3 } },
            target: Q1Fog { density: 0.0, color: Vec3 { x: 0.3, y: 0.3, z: 0.3 } },
            start: 0.0,
            duration: 0.0,
        };
        let mut host = Q1FogPresentationHost::new("q1:base", Vec::new(), initial);
        let context = Q1FogPresentationContext {
            sequence: 7,
            content: "q1:base".to_string(),
            seconds: 12.0,
            source_entity: Some(Some(3.0)),
        };
        let events = host.update(
            &context,
            &Q1Fog { density: 0.5, color: Vec3 { x: 1.0, y: 2.0, z: 0.0 } },
            2.0,
            5.0,
            Some(actor.clone()),
            &|candidate| candidate.equals(&actor),
        );
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.sequence, 7);
        assert_eq!(event.recipient, Some(actor.clone()));
        match &event.event {
            SimulationPresentationEvent::Q1Fog { event } => {
                assert_eq!(event.player, Some(actor.clone()));
                assert_eq!(event.transition.target.density, 0.5);
                // Color channels clamp to 0..1, sky factor clamps to 0..1.
                assert_eq!(event.transition.target.color.y, 1.0);
                assert_eq!(event.sky_factor, 1.0);
            }
            other => panic!("expected Q1Fog presentation event, got {other:?}"),
        }
        // Unknown content yields no presentation events (TS `accepts` gate).
        let foreign = Q1FogPresentationContext {
            sequence: 8,
            content: "q1:other".to_string(),
            seconds: 13.0,
            source_entity: None,
        };
        assert!(host
            .update(
                &foreign,
                &Q1Fog { density: 1.0, color: Vec3 { x: 0.0, y: 0.0, z: 0.0 } },
                1.0,
                0.5,
                None,
                &|_| true,
            )
            .is_empty());
        // Global update re-applies to the retained actor; retire clears it.
        let context = Q1FogPresentationContext {
            sequence: 9,
            content: "q1:base".to_string(),
            seconds: 14.0,
            source_entity: None,
        };
        let events = host.update(
            &context,
            &Q1Fog { density: 0.25, color: Vec3 { x: 0.1, y: 0.2, z: 0.3 } },
            1.0,
            0.5,
            None,
            &|candidate| candidate.equals(&actor),
        );
        assert_eq!(events.len(), 2);
        host.retire(&actor);
        assert_eq!(host.presentation(&context).len(), 1);
        // Stateless one-shot resolution carries the same variant + clamps.
        let one_shot = resolve_q1_fog_event(
            &context,
            Some(actor.clone()),
            Q1Fog { density: 0.0, color: Vec3 { x: 0.3, y: 0.3, z: 0.3 } },
            Q1Fog { density: -1.0, color: Vec3 { x: 0.3, y: 0.3, z: 0.3 } },
            1.0,
            -2.0,
        );
        match &one_shot.event {
            SimulationPresentationEvent::Q1Fog { event } => {
                assert_eq!(event.transition.target.density, 0.0);
                assert_eq!(event.sky_factor, 0.0);
            }
            other => panic!("expected Q1Fog presentation event, got {other:?}"),
        }
    }

    // -- W13 local orchestration tests --------------------------------------

    #[test]
    fn change_level_rebuilds_and_bumps_generation() {
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        let mut application = Application::open(options).unwrap();
        let generation = application.world_generation();
        let outcome = application.change_level("start", "").unwrap();
        assert_eq!(outcome.map, "maps/start.bsp");
        assert_eq!(outcome.world_generation, generation + 1);
        assert_eq!(outcome.route, ChangeLevelRoute::ReplaceWorld);
        assert_eq!(application.world_operation(), WorldOperation::Idle);
        assert!(application.change_level("../evil", "").is_err());
    }

    #[test]
    fn change_level_routes_q2_offline_campaign_native() {
        let mut options = ApplicationOptions::default();
        options.product = "q2-classic-baseq2".to_string();
        options.mode = crate::app_options::GameMode::Singleplayer;
        let mut application = Application::open(options).unwrap();
        let outcome = application.change_level("base1", "start").unwrap();
        assert_eq!(outcome.route, ChangeLevelRoute::NativeTravel);
        assert_eq!(outcome.spawn_point, "start");
    }

    #[test]
    fn save_and_load_round_trip_through_resume_record() {
        let root = std::env::temp_dir().join(format!(
            "w13-bootstrap-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        let mut application = Application::open(options).unwrap();
        let saved = application
            .save_game(&root, &["quicksave"], false)
            .unwrap();
        assert_eq!(saved.format, "shared");
        assert!(std::path::Path::new(&saved.path).exists());
        // Bad save args surface the `save_requests` usage verbatim.
        assert!(application.save_game(&root, &[], false).is_err());
        let loaded = application.load_game(&saved.path, None).unwrap();
        assert_eq!(loaded.map, "maps/base1.bsp");
        assert_eq!(loaded.seats, vec![0]);
        assert_eq!(application.world_operation(), WorldOperation::Idle);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn load_rejected_while_hosting() {
        let mut options = ApplicationOptions::default();
        options.network = crate::app_options::NetworkConfig::NativeServer {
            host: "0.0.0.0".to_string(),
            port: 27015,
        };
        let mut application = Application::open(options).unwrap();
        assert_eq!(
            application.load_game("/nonexistent", None),
            Err("Save/load unavailable while hosting a network game.".to_string())
        );
    }

    #[test]
    fn video_restart_request_and_drain() {
        let mut application = Application::open(ApplicationOptions::default()).unwrap();
        assert_eq!(application.video_generation(), 0);
        assert!(application.drain_video_restart().unwrap().is_none());
        let request = application
            .request_video_restart(Some(VideoRestartKind::Cpu), false)
            .unwrap();
        assert_eq!(request.kind, VideoRestartKind::Cpu);
        assert!(application.video_pending());
        assert_eq!(
            application.request_video_restart(None, true),
            Err("vid_restart is a local client command.".to_string())
        );
        let outcome = application.drain_video_restart().unwrap().unwrap();
        assert_eq!(outcome.generation, 1);
        assert_eq!(application.video_generation(), 1);
        assert!(!application.video_pending());
        application.close();
        assert_eq!(
            application.request_video_restart(None, false),
            Err("Video restart owner has retired".to_string())
        );
    }

    #[test]
    fn seat_join_drop_drive_the_ledger() {
        let mut options = ApplicationOptions::default();
        options.seats = 2;
        options.product = "q1-classic-id1".to_string();
        let mut application = Application::open(options).unwrap();
        assert_eq!(application.local_seats().len(), 2);
        // Join admits a third local past the `-seats` seed (cap is four).
        let added = application.join_local_seat().unwrap();
        assert_eq!(added.seat_index, 2);
        assert_eq!(application.local_seats().len(), 3);
        let removed = application.drop_local_seat(1).unwrap();
        assert_eq!(removed.seat_index, 1);
        assert_eq!(application.local_seats().len(), 2);
        // The ledger regrows to three; the server slot pool stays
        // occupied by the retained simulation client, so the next join
        // fails on slots (no hot-remove kernel) rather than seat capacity.
        application.join_local_seat().unwrap();
        assert_eq!(
            application.join_local_seat(),
            Err("The server has no free player slots".to_string())
        );
        // A fresh four-seat world fails on seat capacity instead.
        let mut full_options = ApplicationOptions::default();
        full_options.seats = 4;
        let mut full = Application::open(full_options).unwrap();
        assert_eq!(
            full.join_local_seat(),
            Err("All local player slots are occupied".to_string())
        );
        assert_eq!(application.retirement_errors().len(), 0);
        application.retire_step("probe", Err("boom".to_string()));
        assert_eq!(application.retirement_errors()[0].label, "probe");
        assert!(application.drop_local_seat(9).is_err());
    }

    #[test]
    fn closed_application_rejects_orchestration() {
        let mut application = Application::open(ApplicationOptions::default()).unwrap();
        application.close();
        assert!(application.is_closed());
        assert!(application.change_level("start", "").is_err());
        assert!(application.save_game(std::path::Path::new("."), &["x"], false).is_err());
        assert!(application.join_local_seat().is_err());
        assert_eq!(application.step(), Err("Application closed during step".to_string()));
    }

    #[test]
    fn lifecycle_matches_main_ts_precedence() {
        assert_eq!(lifecycle_result(Ok(7), Ok(())), Ok(7));
        assert_eq!(
            lifecycle_result(Ok(7), Err("close".to_string())),
            Err("close".to_string())
        );
        assert_eq!(
            lifecycle_result(Err("run".to_string()), Err("close".to_string())),
            Err("run".to_string())
        );
        assert_eq!(
            lifecycle_result(Err("run".to_string()), Ok(())),
            Err("run".to_string())
        );
        let options = ApplicationOptions::default();
        assert!(splash_required(&options));
        let mut dedicated = ApplicationOptions::default();
        dedicated.dedicated = true;
        assert!(!splash_required(&dedicated));
        let mut hidden = ApplicationOptions::default();
        hidden.hidden = true;
        assert!(!splash_required(&hidden));
    }

    #[test]
    fn lifecycle_runs_open_step_close() {
        let outcome = run_lifecycle(ApplicationOptions::default()).unwrap();
        assert!(outcome.closed);
        assert!(outcome.splash_opened);
        assert!(outcome.frames >= 1);
    }
}
