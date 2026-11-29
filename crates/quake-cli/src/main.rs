// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake Anthology executable (Rust port).
//! Port of `src/main.ts` + `src/app/bootstrap/options.ts`
//! (`parseApplicationCommand` flag surface, help, command kinds).

mod audio_host;
mod gameplay;
mod graphical;
pub mod llm_host;
mod menu_art_assets;
pub mod mod_supervisor_bridge;
pub mod network_host;
mod overlay_ui;
mod player_controller;
mod redact;
mod render_host;
mod ui;
pub mod weapon_tool;

use quake_app::app_options::{
    ApplicationOptions, ApplicationRenderer, DisplayOverrides as AppDisplayOverrides,
    ExplicitRules as AppExplicitRules, GameMode, MatchRules, NetworkConfig, NetworkTransport,
    Q2Protocol as AppQ2Protocol, RendererSelection, WeaponBehavior as AppWeaponBehavior,
};
use quake_app::bootstrap;
use quake_app::splash;
use quake_contracts::content::GameFamily;
use quake_foundation::BoundedQueue;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `stream.on("error", …)` in `src/main.ts`: a closed pipe (`| head`,
/// a stopped log reader) drops further output instead of crashing;
/// other write failures keep the `println!` panic behavior.
fn write_stdout(text: &str) {
    use std::io::Write;
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    if let Err(error) = lock.write_all(text.as_bytes()).and_then(|()| lock.flush()) {
        if error.kind() != std::io::ErrorKind::BrokenPipe {
            panic!("failed printing to stdout: {error}");
        }
    }
}

/// Stderr twin of [`write_stdout`].
fn write_stderr(text: &str) {
    use std::io::Write;
    let stderr = std::io::stderr();
    let mut lock = stderr.lock();
    if let Err(error) = lock.write_all(text.as_bytes()).and_then(|()| lock.flush()) {
        if error.kind() != std::io::ErrorKind::BrokenPipe {
            panic!("failed printing to stderr: {error}");
        }
    }
}

/// `recentOutput` in `src/main.ts`: the last 256 output chunks, kept
/// process-wide so the panic hook's crash log carries the same tail
/// TS writes instead of an empty queue.
static RECENT_OUTPUT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn record_recent(text: String) {
    let mut lines = RECENT_OUTPUT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    lines.push(text);
    let capacity = bootstrap::RECENT_OUTPUT_CAPACITY;
    if lines.len() > capacity {
        let excess = lines.len() - capacity;
        lines.drain(..excess);
    }
}

fn recent_snapshot() -> BoundedQueue<String> {
    let mut queue = BoundedQueue::new(bootstrap::RECENT_OUTPUT_CAPACITY);
    let lines = RECENT_OUTPUT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for line in lines.iter() {
        queue.push(line.clone());
    }
    queue
}

/// `Number.MAX_SAFE_INTEGER`: upper bound for `--frames`.
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// Default simulation cap: the historical 60-frame smoke bound.
const DEFAULT_FRAME_CAP: u64 = 60;

fn print_version() {
    write_stdout(&format!("Quake Anthology {}\n", VERSION));
}

fn print_help() {
    write_stdout(&format!(
        "Quake Anthology {}\n\nUSAGE: quake-anthology [options]\n\nOPTIONS:\n{}\n",
        VERSION, APPLICATION_HELP
    ));
}

fn print_weapon_behavior_help() {
    write_stdout(&format!("{}\n", WEAPON_BEHAVIOR_TOOL_HELP));
}

/// `applicationHelp` in `app/bootstrap/options.ts` (program name adapted).
const APPLICATION_HELP: &str = "  +command [arguments]       Run source startup command (use '+bind x \"+attack\"' as one shell argument)\n  --menu                     Open the startup menu (default without launch selections)\n  --preset q2-q1-q3|q1-q2     Select an initial mixed-game profile\n  --content-root PATH        Game data root (default: search own folder, its parent, then Steam)\n  --steam                    Look only in the default Steam library locations\n  --user-content-root PATH   Writable user content root (default ~/.local/share/quake-typescript/content)\n  --game PRODUCT             Installed catalog product, e.g. q2-classic-baseq2\n  --map-game PRODUCT         Select map content independently from the game module\n  --map NAME                 Map name or maps/path.bsp\n  --progs MOUNTED_PATH       Validated mounted QuakeC .dat artifact\n  --q2-game MOUNTED_PATH     Explicit Quake II game DLL (classic i386 / rerelease x64)\n  --vm-game 0|1|2            id's vm_game: 0 runs a mod's native Quake III qagame (qagamex86.dll / qagamei386.so) when it ships one\n  --weapon-behavior PRODUCT/ID  Overlay a declared projectile trajectory\n  --mod SPEC                 Enable a declared mod component or dir/pak/pk3 (repeat or comma-separate)\n  --playdemo NAME            Play a recorded demo (.dem/.qwd/.mvd/.dm2/.dm_68/.quni)\n  --timedemo NAME            Benchmark a recorded demo and report frames/seconds/FPS\n  --record NAME              Record gameplay to a native demo file\n  --movement q1|q2|q3|qw|PRODUCT  Movement family or exact installed product\n  --character q1|q2|q3       Player character provider\n  --model NAME               Character model (e.g. sarge or male)\n  --renderer cpu|gl          Renderer (default gl)\n  --render-worker 0|1        Execute rendering on a worker (default 0)\n  --gamma N                  Display gamma, 0.5 through 3 (default 1; higher is brighter)\n  --width N --height N       Window dimensions (default 960 by 600)\n  --seats N                  Local seats, 1 through 4\n  --mode singleplayer|coop|deathmatch\n  --server-profile PATH      Load validated shared server settings from JSON\n  --rules standard|ctf|lmctf|tag|deathball|horde Source match rules\n  --skill 0|1|2|3            Quake I/II gameplay difficulty\n  --bot-skill 1|2|3|4|5      Quake III bot difficulty (default 2)\n  --dedicated                Run without a window or local seats\n  -condebug                  Quake: append the console to qconsole.log in the game folder\n  --listen-unified PORT      Host the selected mixed-game recipe\n  --connect-unified ADDRESS  Join a mixed-game server\n  --listen PORT              Host the selected game's native source protocol\n  --q1-protocol 15|666|999    NetQuake host protocol (default 15; RMQ flags 130)\n  --listen-q2 PORT           Host the native Quake II source protocol\n  --bind ADDRESS             Server IP (default 0.0.0.0)\n  --lan-only                 NetQuake and Quake II KEX LAN hosts ignore non-private peers\n  --connect-q1 ADDRESS       Join a native Quake server (id1, protocols 15/666/999)\n  --connect-qw ADDRESS       Join a base QuakeWorld protocol 28 server\n  --connect-q3 ADDRESS       Join a baseq3 protocol 68 server (sv_pure 0)\n  --q2-protocol 34|35[:1904|1905]|36[:revision]|4038|1038|2023 Q2 client/server protocol (35 defaults to 1904; 36 to 1026)\n  --connect-q2 ADDRESS       Join a native Quake II server\n  --ipx-dosbox HOST[:PORT]   Use DOSBox IPXNET relay (default relay port 213)\n  --ipx-native               Require a host AF_IPX socket capability\n  --seed N                   Gameplay random seed\n  --frames N                 Close after N simulation steps\n  --hidden                   Start a hidden native window\n  --allow-load-paths         Let scripts, game modules and remote clients load a save from outside the save directory\n  --list-content             Show installed games and expansions\n  --version                  Show the application version\n  weapon-behavior --help     Inspect and author mounted source behavior declarations\n  -h, --help                 Show these options";

/// `weaponBehaviorToolHelp` in
/// `app/bootstrap/weapon-behavior-tool-options.ts` (program name adapted).
const WEAPON_BEHAVIOR_TOOL_HELP: &str = "Usage:\n  quake-anthology weapon-behavior inspect PRODUCT [options]\n  quake-anthology weapon-behavior declare-qvm PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-anthology weapon-behavior declare-native PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-anthology weapon-behavior declare PRODUCT --id NAMESPACE:ID --role ROLE --fire CALLBACK [options]\n\n  --content PATH        Installed content root\n  --user-content PATH   Writable user content root\n  --artifact PATH       Mounted program (QC descriptor/progs.dat/qwprogs.dat, vm/qagame.qvm, or native game DLL)\n  --profile PATH        Author-written mounted QVM or API2023 Windows x64 native profile with exact digest, entries and entity layout\n  --title TEXT          Display title (defaults to declaration ID)\n  --activate CALLBACK   Optional source activation callback\n  --role ROLE           rocket, grenade, nail, bolt, plasma, energy, grapple\n  --help                Show this help\n\nInspection reports actual bytecode callbacks and think assignments. It does not infer\nprojectile roles or activation gates. Declare only callbacks whose behavior you have\nestablished from the source. Declarations bind the exact current program digest.";

/// `ApplicationCommand` in `app/bootstrap/options.ts`.
#[derive(Clone, Debug, PartialEq)]
enum Command {
    Help,
    Version,
    WeaponBehaviorHelp,
    WeaponBehavior(Box<weapon_tool::WeaponBehaviorCommand>),
    ListContent {
        corpus_root: String,
    },
    VerifySuite {
        corpus_root: String,
        output_dir: String,
        renderer: Option<String>,
    },
    Run(Box<CliOptions>),
}

/// Network selection (`ApplicationOptions.network` in `options.ts`).
#[derive(Clone, Debug, PartialEq, Default)]
enum NetworkSpec {
    #[default]
    Offline,
    Server {
        /// `native-server` | `q2-server` | `unified-server`.
        kind: String,
        host: String,
        port: i64,
    },
    Client {
        /// `q1-client` | `qw-client` | `q2-client` | `q3-client` | `unified-client`.
        kind: String,
        remote: String,
    },
}

/// `Q2ProtocolIdentity` subset (`parseApplicationQ2Protocol`).
#[derive(Clone, Debug, PartialEq)]
struct Q2Protocol {
    kind: String,
    version: i64,
    revision: Option<i64>,
}

/// `ApplicationNetworkTransport` subset.
#[derive(Clone, Debug, PartialEq)]
struct IpxTransport {
    kind: String,
    /// Relay for `ipx-dosbox`; `None` for `ipx-native`.
    relay: Option<String>,
}

/// `ModSelection` in `contracts/mods.ts`.
#[derive(Clone, Debug, PartialEq)]
struct ModSelection {
    product: String,
    id: String,
}

/// `ApplicationOptions.weaponBehavior`: `PRODUCT/DECLARED_ID`.
#[derive(Clone, Debug, PartialEq)]
struct WeaponBehaviorSelection {
    product: String,
    id: String,
}

/// `ApplicationOptions.displayOverrides`: last `--width`/`--height`/`--gamma`.
#[derive(Clone, Debug, Default, PartialEq)]
struct DisplayOverrides {
    width: Option<i64>,
    height: Option<i64>,
    gamma: Option<f64>,
}

/// `ApplicationOptions.explicitRules` flags.
#[derive(Clone, Debug, Default, PartialEq)]
struct ExplicitRules {
    skill: bool,
    mode: bool,
    capacity: bool,
}

/// Parsed launch options. Fields covered by
/// `quake_app::app_options::ApplicationOptions` live in `app`; flags with
/// no app-side field yet are stored CLI-locally (app-side remainder).
#[derive(Clone, Debug, PartialEq)]
struct CliOptions {
    app: ApplicationOptions,
    steam: bool,
    user_content_root: Option<String>,
    map_product: Option<String>,
    mods: Vec<ModSelection>,
    mod_paths: Vec<String>,
    playdemo: Option<String>,
    timedemo: Option<String>,
    record_demo: Option<String>,
    weapon_behavior: Option<WeaponBehaviorSelection>,
    extra_weapon_behaviors: Vec<WeaponBehaviorSelection>,
    quake_c_program: Option<String>,
    extra_quake_c_programs: Vec<String>,
    q2_game_library: Option<String>,
    extra_q2_game_libraries: Vec<String>,
    extra_qvm_programs: Vec<String>,
    vm_game: Option<u8>,
    render_worker: Option<bool>,
    server_profile_path: Option<String>,
    rules: Option<String>,
    bot_skill: Option<i64>,
    network: NetworkSpec,
    bind: String,
    q1_protocol: Option<i64>,
    q2_protocol: Option<Q2Protocol>,
    network_transport: Option<IpxTransport>,
    trusted_networks_only: bool,
    console_debug: bool,
    hidden: bool,
    allow_load_paths: bool,
    startup_commands: Vec<String>,
    display_overrides: DisplayOverrides,
    explicit_rules: ExplicitRules,
    movement_product: Option<String>,
    movement_explicit: bool,
    map_explicit: bool,
    game_explicit: bool,
    character_explicit: bool,
    is_menu: bool,
}

impl Default for CliOptions {
    fn default() -> Self {
        Self {
            app: ApplicationOptions::default(),
            steam: false,
            user_content_root: None,
            map_product: None,
            mods: Vec::new(),
            mod_paths: Vec::new(),
            playdemo: None,
            timedemo: None,
            record_demo: None,
            weapon_behavior: None,
            extra_weapon_behaviors: Vec::new(),
            quake_c_program: None,
            extra_quake_c_programs: Vec::new(),
            q2_game_library: None,
            extra_q2_game_libraries: Vec::new(),
            extra_qvm_programs: Vec::new(),
            vm_game: None,
            render_worker: None,
            server_profile_path: None,
            rules: None,
            bot_skill: None,
            network: NetworkSpec::Offline,
            bind: "0.0.0.0".to_string(),
            q1_protocol: None,
            q2_protocol: None,
            network_transport: None,
            trusted_networks_only: false,
            console_debug: false,
            hidden: false,
            allow_load_paths: false,
            startup_commands: Vec::new(),
            display_overrides: DisplayOverrides::default(),
            explicit_rules: ExplicitRules::default(),
            movement_product: None,
            movement_explicit: false,
            map_explicit: false,
            game_explicit: false,
            character_explicit: false,
            is_menu: true,
        }
    }
}

/// Headless LLM transport for `LlmSettingsService::open` in the CLI.
/// The file-backed half is what `main.ts` needs; network dispatch
/// stays on the host seam and fails closed here.
struct HeadlessLlmTransport;
impl quake_core::llm_session::LlmSettingsTransport for HeadlessLlmTransport {
    fn request_direct(
        &self,
        _provider: quake_core::llm_session::LlmProvider,
        _model: &str,
        _base_url: Option<&str>,
        _effort: Option<&str>,
        _input: &quake_core::llm_client::LlmRequestInput,
        _cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<String, quake_core::llm_client::LlmError> {
        Err(quake_core::llm_client::LlmError::message(
            "LLM transport is not available in headless CLI",
        ))
    }
    fn discover_models(
        &self,
        _provider: quake_core::llm_session::LlmProvider,
        _cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<quake_core::llm_session::LlmModel>, quake_core::llm_client::LlmError> {
        Ok(Vec::new())
    }
}

/// Headless subscription auth for `LlmSettingsService::open`.
struct HeadlessSubscriptionAuth;
impl quake_core::llm_session::SubscriptionAuth for HeadlessSubscriptionAuth {
    fn login(
        &self,
        _cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<quake_core::llm_session::ChatgptCredentials, quake_core::llm_client::LlmError> {
        Err(quake_core::llm_client::LlmError::message(
            "Subscription auth is not available in headless CLI",
        ))
    }
    fn refresh(
        &self,
        _credentials: &quake_core::llm_session::ChatgptCredentials,
        _cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<quake_core::llm_session::ChatgptCredentials, quake_core::llm_client::LlmError> {
        Err(quake_core::llm_client::LlmError::message(
            "Subscription auth is not available in headless CLI",
        ))
    }
}

/// `integer()` in `app/bootstrap/options.ts`.
fn integer(value: &str, label: &str, minimum: i64, maximum: i64) -> Result<i64, String> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("{} must be an integer", label));
    }
    let mut number: i128 = 0;
    for byte in value.bytes() {
        number = number * 10 + i128::from(byte - b'0');
        if number > i128::from(maximum) {
            return Err(format!(
                "{} must be between {} and {}",
                label, minimum, maximum
            ));
        }
    }
    if number < i128::from(minimum) {
        Err(format!(
            "{} must be between {} and {}",
            label, minimum, maximum
        ))
    } else {
        Ok(number as i64)
    }
}

/// `family()` in `options.ts`.
fn family(value: &str) -> Result<GameFamily, String> {
    GameFamily::from_str(value).ok_or_else(|| format!("Unknown game family: {}", value))
}

/// `^[a-zA-Z0-9][a-zA-Z0-9._+-]*$` (product ids in mods/movement).
fn product_id(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-'))
}

/// `^[a-zA-Z0-9][a-zA-Z0-9._+:/-]*$` (mod component ids).
fn mod_component_id(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | ':' | '/' | '-'))
}

/// `readModSelection` in `contracts/mods.ts`.
fn read_mod_selection(value: &str) -> Result<ModSelection, String> {
    let Some(slash) = value.find('/') else {
        return Err("Mod selection must be PRODUCT/COMPONENT_ID".to_string());
    };
    let product = &value[..slash];
    let id = &value[slash + 1..];
    if slash < 1 {
        return Err("Mod selection must be PRODUCT/COMPONENT_ID".to_string());
    }
    // `modSelectionKey` throws its own message on a malformed half.
    if !product_id(product) || !mod_component_id(id) {
        return Err("Mod selection requires a package and an authored component ID".to_string());
    }
    Ok(ModSelection {
        product: product.to_string(),
        id: id.to_string(),
    })
}

/// `mapResourcePath` in `options.ts`.
fn map_resource_path(name: &str) -> Result<String, String> {
    let normalized = name.replace('\\', "/");
    // TS regex `^(?:maps/)?[a-zA-Z0-9_/-]+(?:\.bsp)?$`: the optional
    // prefix uses only run characters, so validity is a non-empty run
    // plus an optional `.bsp` suffix (`maps/` and `maps/.bsp` pass).
    let core = normalized.strip_suffix(".bsp").unwrap_or(&normalized);
    let valid = !core.is_empty()
        && core
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '/' | '-'))
        && !normalized.split('/').any(|part| part == "..");
    if !valid {
        return Err(format!("Invalid map name: {}", name));
    }
    let with_prefix = if normalized.starts_with("maps/") {
        normalized.clone()
    } else {
        format!("maps/{}", normalized)
    };
    if with_prefix.ends_with(".bsp") {
        Ok(with_prefix)
    } else {
        Ok(format!("{}.bsp", with_prefix))
    }
}

/// `normalizeResourcePath` in `content/mounts/paths.ts`.
fn normalize_resource_path(path: &str) -> Result<String, String> {
    let normalized = path.replace('\\', "/");
    let bytes = normalized.as_bytes();
    let invalid = normalized.is_empty()
        || normalized.contains('\0')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        Err(format!("Invalid relative resource path: {}", path))
    } else {
        Ok(normalized)
    }
}

fn q2_protocol_error() -> String {
    "--q2-protocol requires 34, 35:1904/1905, 36:1015/1017..1026, 4038, 1038 or 2023".to_string()
}

/// `parseApplicationQ2Protocol` in `options.ts`.
fn parse_q2_protocol(value: &str) -> Result<Q2Protocol, String> {
    let protocol = match value {
        "34" => Q2Protocol {
            kind: "q2-classic".to_string(),
            version: 34,
            revision: None,
        },
        "35" | "35:1904" => Q2Protocol {
            kind: "q2-r1q2".to_string(),
            version: 35,
            revision: Some(1904),
        },
        "35:1905" => Q2Protocol {
            kind: "q2-r1q2".to_string(),
            version: 35,
            revision: Some(1905),
        },
        "4038" => Q2Protocol {
            kind: "q2-private-classic".to_string(),
            version: 4038,
            revision: None,
        },
        "2023" => Q2Protocol {
            kind: "q2-kex".to_string(),
            version: 2023,
            revision: None,
        },
        "1038" => Q2Protocol {
            kind: "q2-rerelease".to_string(),
            version: 1038,
            revision: None,
        },
        _ => {
            let revision = if value == "36" {
                1026
            } else if let Some(rest) = value.strip_prefix("36:") {
                rest.parse::<i64>().map_err(|_| q2_protocol_error())?
            } else {
                return Err(q2_protocol_error());
            };
            match revision {
                1015 | 1017 | 1018 | 1019 | 1020 | 1021 | 1022 | 1023 | 1024 | 1025 | 1026 => {
                    Q2Protocol {
                        kind: "q2-q2pro".to_string(),
                        version: 36,
                        revision: Some(revision),
                    }
                }
                _ => return Err(q2_protocol_error()),
            }
        }
    };
    Ok(protocol)
}

/// `--gamma`: `Number(value)`, finite 0.5..3.
fn parse_gamma(value: &str) -> Result<f64, String> {
    let gamma = value
        .trim()
        .parse::<f64>()
        .map_err(|_| "Display gamma must be between 0.5 and 3".to_string())?;
    if !gamma.is_finite() || !(0.5..=3.0).contains(&gamma) {
        return Err("Display gamma must be between 0.5 and 3".to_string());
    }
    Ok(gamma)
}

fn ascii_fold(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_ascii_uppercase() {
                let byte = ch as u8 - b'A' + b'a';
                byte as char
            } else {
                ch
            }
        })
        .collect()
}

/// `commandSeparatorOffset` (q3) in `core/commands/text.ts`.
fn command_separator_offset(text: &str) -> usize {
    let mut quoted = false;
    for (index, ch) in text.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if (!quoted && ch == ';') || ch == '\n' || ch == '\r' {
            return index;
        }
    }
    text.len()
}

/// `sourceCommandText` validation in `core/commands/text.ts`: text is
/// truncated at the first NUL and every remaining unit must be a
/// source byte (<= 255).
fn validate_source_bytes(text: &str) -> Result<(), String> {
    let prefix = text.split('\0').next().unwrap_or("");
    if prefix.chars().any(|ch| ch as u32 > 255) {
        return Err("Command text requires source bytes".to_string());
    }
    Ok(())
}

/// `whitespace` (source mode) in `core/commands/text.ts`.
fn command_whitespace(ch: char) -> bool {
    let code = ch as u32;
    code <= 32 || code >= 128
}

fn starts_with_pair(chars: &[char], offset: usize, first: char, second: char) -> bool {
    chars.get(offset) == Some(&first) && chars.get(offset + 1) == Some(&second)
}

/// `parseToken` (q3, source mode) in `core/commands/text.ts`.
/// Returns the token value and the offset just past it.
fn parse_command_token(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut offset = start;
    loop {
        while offset < chars.len() && command_whitespace(chars[offset]) {
            offset += 1;
        }
        if starts_with_pair(chars, offset, '/', '/') {
            return None;
        }
        if starts_with_pair(chars, offset, '/', '*') {
            let mut end = None;
            let mut scan = offset + 2;
            while scan + 1 < chars.len() {
                if chars[scan] == '*' && chars[scan + 1] == '/' {
                    end = Some(scan);
                    break;
                }
                scan += 1;
            }
            offset = match end {
                Some(index) => index + 2,
                None => chars.len(),
            };
            continue;
        }
        break;
    }
    if offset >= chars.len() {
        return None;
    }
    let quoted = chars[offset] == '"';
    if quoted {
        offset += 1;
    }
    let token_start = offset;
    if quoted {
        while offset < chars.len() && chars[offset] != '"' {
            offset += 1;
        }
    } else {
        while offset < chars.len() && !command_whitespace(chars[offset]) {
            if chars[offset] == '"'
                || starts_with_pair(chars, offset, '/', '/')
                || starts_with_pair(chars, offset, '/', '*')
            {
                break;
            }
            offset += 1;
        }
    }
    let value: String = chars[token_start..offset].iter().collect();
    if quoted && offset < chars.len() && chars[offset] == '"' {
        offset += 1;
    }
    Some((value, offset))
}

/// `tokenizeCommand` (q3, source mode) in `core/commands/text.ts`:
/// `argv` only (the CLI checks leading tokens).
fn tokenize_command(text: &str) -> Result<Vec<String>, String> {
    validate_source_bytes(text)?;
    let truncated = text.split('\0').next().unwrap_or("");
    let chars: Vec<char> = truncated.chars().collect();
    let mut argv = Vec::new();
    let mut offset = 0;
    let mut stored_bytes = 0usize;
    while offset < chars.len() {
        while offset < chars.len() && command_whitespace(chars[offset]) {
            offset += 1;
        }
        let Some((value, end)) = parse_command_token(&chars, offset) else {
            break;
        };
        offset = end;
        if argv.len() < 1024 {
            stored_bytes += value.chars().count() + 1;
            if stored_bytes > 9216 {
                return Err("Command tokens overflow source cmd_tokenized".to_string());
            }
            argv.push(value);
        }
        if argv.len() == 1024 {
            break;
        }
    }
    Ok(argv)
}

/// `readStartupCommand` in `app/bootstrap/startup-commands.ts`.
/// Returns the command text and the last consumed argv index.
fn read_startup_command(argv: &[String], index: usize) -> Result<(String, usize), String> {
    let first = &argv[index];
    if !first.starts_with('+') || first.len() == 1 {
        return Err("Expected +command".to_string());
    }
    let mut text = first[1..].to_string();
    let mut end = index;
    while end + 1 < argv.len() {
        let next = argv[end + 1].clone();
        if next.starts_with('+') || next.starts_with("--") {
            break;
        }
        // `operand`: source-byte validation precedes the
        // quote/line-break rejection.
        validate_source_bytes(&next)?;
        if next.contains('"') || next.contains('\r') || next.contains('\n') || next.contains('\0') {
            return Err(
                "Startup argument cannot contain quotes or line breaks; use a quoted +command batch or exec a cfg file."
                    .to_string(),
            );
        }
        text.push(' ');
        text.push('"');
        text.push_str(&next);
        text.push('"');
        end += 1;
    }
    validate_source_bytes(&text)?;
    if text.contains('\r')
        || text.contains('\n')
        || text.contains('\0')
        || command_separator_offset(&text) < text.len()
    {
        return Err("Use a separate +command for each startup command.".to_string());
    }
    let tokens = tokenize_command(&text)?;
    if tokens.is_empty() {
        return Err("Expected +command".to_string());
    }
    let head = ascii_fold(&tokens[0]);
    if head == "connect" {
        return Err(
            "Ordered +connect startup is unsupported; use --connect-q1, --connect-qw, --connect-q2 or --connect-q3."
                .to_string(),
        );
    }
    if head == "set" {
        let second = tokens.get(1).map(|token| ascii_fold(token));
        if [
            "game",
            "fs_game",
            "basedir",
            "cddir",
            "fs_basepath",
            "fs_homepath",
            "fs_cdpath",
        ]
        .contains(&second.as_deref().unwrap_or(""))
        {
            return Err(
                "Filesystem +set selection is unsupported; use --game with an installed catalog product and --content-root or --user-content-root."
                    .to_string(),
            );
        }
    }
    Ok((text, end))
}

/// `startupRequestsWorld` in `startup-commands.ts`.
fn startup_requests_world(commands: &[String]) -> bool {
    commands.iter().any(|line| {
        // Lines already passed `read_startup_command` tokenization, so
        // this cannot newly fail; no tokens means no world request.
        let head = tokenize_command(line)
            .ok()
            .and_then(|tokens| tokens.into_iter().next())
            .map(|token| token.to_lowercase())
            .unwrap_or_default();
        ["map", "devmap", "spmap", "spdevmap"].contains(&head.as_str())
    })
}

/// `parseApplicationCommand` in `app/bootstrap/options.ts`.
fn parse_args(argv: &[String]) -> Result<Command, String> {
    if argv.first().map(String::as_str) == Some("weapon-behavior") {
        if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
            return Ok(Command::WeaponBehaviorHelp);
        }
        return weapon_tool::parse_weapon_behavior_tool(&argv[1..])
            .map(|cmd| Command::WeaponBehavior(Box::new(cmd)));
    }

    let mut options = CliOptions::default();
    let mut content_root: Option<String> = None;
    let mut menu = false;
    let mut list = false;
    let mut verify_suite_dir: Option<String> = None;
    let mut explicit_launch = false;
    let mut listen_kind = "q2-server".to_string();
    let mut listen: Option<i64> = None;
    let mut remote_kind = "q2-client".to_string();
    let mut remote: Option<String> = None;
    let mut bind = "0.0.0.0".to_string();

    let mut index = 0;
    while index < argv.len() {
        let flag = argv[index].clone();
        if flag.starts_with('+') {
            let (text, end) = read_startup_command(argv, index)?;
            options.startup_commands.push(text);
            index = end + 1;
            continue;
        }
        // `--menu`/`--steam` are consumed before the launch-selection
        // test, as in `parseApplicationCommand`.
        if flag == "--menu" {
            menu = true;
            index += 1;
            continue;
        }
        if flag == "--steam" {
            options.steam = true;
            content_root = None;
            index += 1;
            continue;
        }
        if ![
            "--content-root",
            "--steam",
            "--user-content-root",
            "--renderer",
            "--render-worker",
            "--gamma",
            "--width",
            "--height",
            "--hidden",
            "-condebug",
            "--condebug",
            "--list-content",
        ]
        .contains(&flag.as_str())
        {
            explicit_launch = true;
        }
        if flag == "--help" || flag == "-h" {
            return Ok(Command::Help);
        }
        if flag == "--version" {
            return Ok(Command::Version);
        }
        match flag.as_str() {
            "--lan-only" => {
                options.trusted_networks_only = true;
                index += 1;
                continue;
            }
            "--dedicated" => {
                options.app.dedicated = true;
                index += 1;
                continue;
            }
            "-condebug" | "--condebug" => {
                options.console_debug = true;
                index += 1;
                continue;
            }
            "--hidden" => {
                options.hidden = true;
                index += 1;
                continue;
            }
            "--allow-load-paths" => {
                options.allow_load_paths = true;
                index += 1;
                continue;
            }
            "--list-content" => {
                list = true;
                index += 1;
                continue;
            }
            "--verify-suite" => {
                let dir = match argv.get(index + 1) {
                    Some(v) if !v.starts_with("--") => {
                        index += 2;
                        v.clone()
                    }
                    _ => {
                        index += 1;
                        "verify-out".to_string()
                    }
                };
                verify_suite_dir = Some(dir);
                continue;
            }
            "--ipx-native" => {
                if options.network_transport.is_some() {
                    return Err("Choose one IPX transport".to_string());
                }
                options.network_transport = Some(IpxTransport {
                    kind: "ipx-native".to_string(),
                    relay: None,
                });
                index += 1;
                continue;
            }
            _ => {}
        }
        let value = match argv.get(index + 1) {
            Some(value) if !value.starts_with("--") => value.clone(),
            _ => return Err(format!("Missing value for {}", flag)),
        };
        apply_value_flag(
            &mut options,
            &mut content_root,
            &mut listen_kind,
            &mut listen,
            &mut remote_kind,
            &mut remote,
            &mut bind,
            &flag,
            &value,
        )?;
        index += 2;
    }

    if let Some(output_dir) = verify_suite_dir {
        let root = content_root.unwrap_or_else(|| options.app.corpus_root.clone());
        let renderer = match options.app.renderer_selection {
            RendererSelection::Explicit => Some(match options.app.renderer {
                ApplicationRenderer::Gl => "gl".to_string(),
                ApplicationRenderer::Cpu => "cpu".to_string(),
            }),
            RendererSelection::Default => None,
        };
        return Ok(Command::VerifySuite {
            corpus_root: root,
            output_dir,
            renderer,
        });
    }

    finalize_command(
        options,
        content_root,
        menu,
        list,
        explicit_launch,
        listen,
        listen_kind,
        remote,
        remote_kind,
        bind,
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_value_flag(
    options: &mut CliOptions,
    content_root: &mut Option<String>,
    listen_kind: &mut String,
    listen: &mut Option<i64>,
    remote_kind: &mut String,
    remote: &mut Option<String>,
    bind: &mut String,
    flag: &str,
    value: &str,
) -> Result<(), String> {
    match flag {
        "--ipx-dosbox" => {
            if options.network_transport.is_some() {
                return Err("Choose one IPX transport".to_string());
            }
            if value.trim().is_empty() {
                return Err("--ipx-dosbox requires a relay hostname or IPv4 address".to_string());
            }
            options.network_transport = Some(IpxTransport {
                kind: "ipx-dosbox".to_string(),
                relay: Some(value.to_string()),
            });
        }
        "--preset" => {
            options.movement_product = None;
            options.movement_explicit = true;
            options.game_explicit = true;
            options.character_explicit = true;
            match value {
                "q2-q1-q3" => {
                    options.app.product = "q2-classic-baseq2".to_string();
                    options.app.map = "maps/base1.bsp".to_string();
                    options.app.movement = GameFamily::Q1;
                    options.app.character = GameFamily::Q3;
                    options.app.character_model = "sarge".to_string();
                    options.map_explicit = true;
                }
                "q1-q2" => {
                    options.app.product = "q1-rerelease-id1".to_string();
                    options.app.map = "maps/e1m1.bsp".to_string();
                    options.app.movement = GameFamily::Q2;
                    options.app.character = GameFamily::Q2;
                    options.app.character_model = "male".to_string();
                    options.map_explicit = true;
                }
                "q3-q1" => {
                    options.app.product = "q3-baseq3".to_string();
                    options.map_product = Some("q1-classic-id1".to_string());
                    options.app.map = "maps/e1m1.bsp".to_string();
                    options.app.movement = GameFamily::Q3;
                    options.app.character = GameFamily::Q3;
                    options.app.character_model = "sarge".to_string();
                    options.map_explicit = true;
                }
                "q1-mg2" => {
                    options.app.product = "q1-rerelease-id1".to_string();
                    options.map_product = Some("q2-rerelease-mg2".to_string());
                    options.app.map = "maps/mgu1m1.bsp".to_string();
                    options.app.movement = GameFamily::Q1;
                    options.app.character = GameFamily::Q1;
                    options.map_explicit = true;
                }
                "q3-n64" => {
                    options.app.product = "q3-missionpack".to_string();
                    options.map_product = Some("q2-rerelease-n64".to_string());
                    options.app.map = "maps/q64/outpost.bsp".to_string();
                    options.app.movement = GameFamily::Q3;
                    options.app.character = GameFamily::Q3;
                    options.app.character_model = "sarge".to_string();
                    options.map_explicit = true;
                }
                "qw-dopa" => {
                    options.app.product = "q1-quakeworld".to_string();
                    options.map_product = Some("q1-rerelease-dopa".to_string());
                    options.app.map = "maps/e5m1.bsp".to_string();
                    options.app.movement = GameFamily::Q1;
                    options.movement_product = Some("qw".to_string());
                    options.app.character = GameFamily::Q1;
                    options.map_explicit = true;
                }
                _ => return Err(format!("Unknown launch preset: {}", value)),
            }
        }
        "--user-content-root" => {
            options.user_content_root = Some(quake_content::catalog_index::resolve_path(value));
        }
        "--content-root" => {
            options.steam = false;
            *content_root = Some(quake_content::catalog_index::resolve_path(value));
        }
        "--map-game" => options.map_product = Some(value.to_string()),
        "--game" => {
            options.app.product = value.to_string();
            options.game_explicit = true;
        }
        "--mod" => {
            let mut parsed_any = false;
            for item in value.split(',') {
                let trimmed = item.trim();
                if trimmed.is_empty() || trimmed.contains('\0') {
                    return Err(
                        "Mod selection must be PRODUCT/COMPONENT_ID or a mod path/archive"
                            .to_string(),
                    );
                }
                parsed_any = true;
                let lower = trimmed.to_ascii_lowercase();
                let looks_like_file_or_dir = trimmed.starts_with('/')
                    || trimmed.starts_with("./")
                    || trimmed.starts_with("../")
                    || trimmed.starts_with('~')
                    || lower.ends_with(".pak")
                    || lower.ends_with(".pk3")
                    || lower.ends_with(".kpf")
                    || lower.ends_with(".dat")
                    || lower.ends_with(".dll")
                    || lower.ends_with(".so")
                    || lower.ends_with(".dylib")
                    || lower.ends_with(".qvm")
                    || std::path::Path::new(trimmed).exists();
                if !looks_like_file_or_dir {
                    if let Ok(sel) = read_mod_selection(trimmed) {
                        options.mods.push(sel);
                        continue;
                    }
                }
                if looks_like_file_or_dir {
                    if trimmed.split('/').any(|part| part == "..") {
                        return Err(format!("Invalid mod path: {trimmed}"));
                    }
                    options.mod_paths.push(trimmed.to_string());
                } else {
                    return Err(read_mod_selection(trimmed).unwrap_err());
                }
            }
            if !parsed_any {
                return Err("Mod selection must be PRODUCT/COMPONENT_ID".to_string());
            }
        }
        "--playdemo" => {
            if value.trim().is_empty() || value.contains('\0') || value.contains("..") {
                return Err(format!("Invalid demo name: {value}"));
            }
            options.playdemo = Some(value.to_string());
            options
                .startup_commands
                .push(format!("playdemo \"{value}\""));
        }
        "--timedemo" => {
            if value.trim().is_empty() || value.contains('\0') || value.contains("..") {
                return Err(format!("Invalid demo name: {value}"));
            }
            options.timedemo = Some(value.to_string());
            options
                .startup_commands
                .push(format!("timedemo \"{value}\""));
        }
        "--record" => {
            if value.trim().is_empty() || value.contains('\0') || value.contains("..") {
                return Err(format!("Invalid demo name: {value}"));
            }
            options.record_demo = Some(value.to_string());
            options.startup_commands.push(format!("record \"{value}\""));
        }
        "--map" => {
            options.app.map = map_resource_path(value)?;
            options.map_explicit = true;
        }
        "--weapon-behavior" => {
            let slash = value.find('/');
            let valid = match (slash, value.rfind(':')) {
                (Some(index), Some(colon)) => index > 0 && index + 1 < value.len() && colon > index,
                _ => false,
            };
            if !valid || value.chars().any(|ch| ch.is_whitespace()) {
                return Err("Weapon behavior must be PRODUCT/DECLARED_ID".to_string());
            }
            let slash = slash.unwrap();
            let wb = WeaponBehaviorSelection {
                product: value[..slash].to_string(),
                id: value[slash + 1..].to_string(),
            };
            if options.weapon_behavior.is_none() {
                options.weapon_behavior = Some(wb.clone());
            }
            options.extra_weapon_behaviors.push(wb);
        }
        "--q2-game" => {
            let path = normalize_resource_path(value)?;
            if !path.ends_with(".dll") && !path.ends_with(".so") && !path.ends_with(".dylib") {
                return Err(
                    "--q2-game requires a mounted .dll, .so, or .dylib artifact".to_string()
                );
            }
            if options.q2_game_library.is_none() {
                options.q2_game_library = Some(path.clone());
            }
            options.extra_q2_game_libraries.push(path);
        }
        "--qvm" => {
            let path = normalize_resource_path(value)?;
            if !path.ends_with(".qvm") {
                return Err("--qvm requires a mounted .qvm artifact".to_string());
            }
            options.extra_qvm_programs.push(path);
        }
        "--vm-game" => {
            let vm_game = match value {
                "0" => 0,
                "1" => 1,
                "2" => 2,
                _ => {
                    return Err(
                        "--vm-game requires 0 (native module), 1 (interpreted) or 2 (compiled)"
                            .to_string(),
                    )
                }
            };
            options.vm_game = Some(vm_game);
        }
        "--progs" => {
            let path = normalize_resource_path(value)?;
            if !path.ends_with(".dat") {
                return Err("--progs requires a mounted .dat artifact".to_string());
            }
            if options.quake_c_program.is_none() {
                options.quake_c_program = Some(path.clone());
            }
            options.extra_quake_c_programs.push(path);
        }
        "--movement" => {
            options.movement_explicit = true;
            if value == "q1" || value == "q2" || value == "q3" {
                options.app.movement = family(value)?;
                options.movement_product = None;
            } else {
                if !product_id(value) {
                    return Err(format!("Invalid movement product: {}", value));
                }
                options.movement_product = Some(if value == "qw" {
                    "q1-quakeworld".to_string()
                } else {
                    value.to_string()
                });
            }
        }
        "--character" => {
            let selected = family(value)?;
            let model = match selected.as_str() {
                "q3" => "sarge",
                "q2" => "male",
                _ => "player",
            };
            options.app.character = selected;
            options.app.character_model = model.to_string();
            options.character_explicit = true;
        }
        "--model" => {
            let valid = !value.is_empty()
                && value
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
            if !valid {
                return Err(format!("Invalid character model: {}", value));
            }
            options.app.character_model = value.to_string();
        }
        "--render-worker" => {
            if value != "0" && value != "1" {
                return Err("Render worker must be 0 or 1".to_string());
            }
            options.render_worker = Some(value == "1");
        }
        "--renderer" => {
            let renderer = ApplicationRenderer::from_str(value)
                .ok_or_else(|| format!("Unknown renderer: {}", value))?;
            options.app.renderer = renderer;
            options.app.renderer_selection = RendererSelection::Explicit;
        }
        "--width" => {
            let width = integer(value, flag, 64, 16384)?;
            options.app.width = width;
            options.display_overrides.width = Some(width);
        }
        "--gamma" => {
            let gamma = parse_gamma(value)?;
            options.app.gamma = gamma;
            options.display_overrides.gamma = Some(gamma);
        }
        "--height" => {
            let height = integer(value, flag, 64, 16384)?;
            options.app.height = height;
            options.display_overrides.height = Some(height);
        }
        "--seats" => {
            options.app.seats = integer(value, flag, 1, 4)?;
            options.explicit_rules.capacity = true;
        }
        "--seed" => options.app.seed = integer(value, flag, 0, 0xffff_ffff)? as u64,
        "--frames" => {
            options.app.frame_limit = Some(integer(value, flag, 1, MAX_SAFE_INTEGER)? as u64)
        }
        "--listen" | "--listen-q2" | "--listen-unified" => {
            let kind = match flag {
                "--listen-unified" => "unified-server",
                "--listen" => "native-server",
                _ => "q2-server",
            };
            if listen.is_some() && listen_kind.as_str() != kind {
                return Err("Choose one server listener".to_string());
            }
            listen_kind.clone_from(&kind.to_string());
            *listen = Some(integer(value, flag, 0, 65535)?);
        }
        "--q2-protocol" => options.q2_protocol = Some(parse_q2_protocol(value)?),
        "--q1-protocol" => {
            let version = integer(value, flag, 15, 999)?;
            if ![15, 666, 999].contains(&version) {
                return Err(format!("Unsupported NetQuake protocol {}", version));
            }
            options.q1_protocol = Some(version);
        }
        "--connect-qw" | "--connect-q1" | "--connect-q2" | "--connect-q3" | "--connect-unified" => {
            if remote.is_some() {
                return Err("Choose one remote connection".to_string());
            }
            let kind = match flag {
                "--connect-unified" => "unified-client",
                "--connect-qw" => "qw-client",
                "--connect-q1" => "q1-client",
                "--connect-q3" => "q3-client",
                _ => "q2-client",
            };
            remote_kind.clone_from(&kind.to_string());
            *remote = Some(value.to_string());
        }
        "--bind" => {
            let valid = !value.is_empty()
                && value.chars().all(|ch| {
                    ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | ':' | '[' | ']' | '-')
                });
            if !valid {
                return Err(format!("Invalid bind address: {}", value));
            }
            bind.clone_from(&value.to_string());
        }
        "--skill" => {
            options.app.skill = integer(value, flag, 0, 3)? as u8;
            options.explicit_rules.skill = true;
        }
        "--bot-skill" => options.bot_skill = Some(integer(value, flag, 1, 5)?),
        "--server-profile" => {
            options.server_profile_path = Some(quake_content::catalog_index::resolve_path(value));
        }
        "--rules" => {
            if !["standard", "ctf", "lmctf", "tag", "deathball", "horde"].contains(&value) {
                return Err(format!("Unknown match rules: {}", value));
            }
            options.rules = Some(value.to_string());
        }
        "--mode" => {
            let mode =
                GameMode::from_str(value).ok_or_else(|| format!("Unknown game mode: {}", value))?;
            options.app.mode = mode;
            options.explicit_rules.mode = true;
        }
        _ => return Err(format!("Unknown option: {}", flag)),
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn finalize_command(
    mut options: CliOptions,
    content_root: Option<String>,
    menu: bool,
    list: bool,
    mut explicit_launch: bool,
    listen: Option<i64>,
    listen_kind: String,
    remote: Option<String>,
    remote_kind: String,
    bind: String,
) -> Result<Command, String> {
    if options.rules.as_deref() == Some("ctf")
        || options.rules.as_deref() == Some("lmctf")
        || (options.rules.is_none()
            && (options.app.product == "q2-classic-ctf"
                || options.app.product == "q2-classic-lmctf"))
    {
        options.app.mode = GameMode::Deathmatch;
    }
    options.bind = bind.clone();
    options.app.corpus_root = match content_root {
        Some(root) => root,
        None => resolve_cli_content_root(options.steam),
    };
    if let Some(user_root) = options.user_content_root.clone() {
        if quake_content::is_install_root(
            std::path::Path::new(&user_root),
            std::path::Path::new(&options.app.corpus_root),
        ) {
            return Err(format!(
                "--user-content-root {} is a game install; choose a separate writable folder",
                user_root
            ));
        }
    }
    explicit_launch |= startup_requests_world(&options.startup_commands);
    if list {
        return Ok(Command::ListContent {
            corpus_root: options.app.corpus_root.clone(),
        });
    }
    if listen.is_some() && remote.is_some() {
        return Err("Choose a server listener or a remote connection".to_string());
    }
    if let Some(port) = listen {
        options.network = NetworkSpec::Server {
            kind: listen_kind,
            host: bind.clone(),
            port,
        };
    } else if bind != "0.0.0.0" {
        return Err("--bind requires --listen, --listen-q2 or --listen-unified".to_string());
    }
    if let Some(connection) = remote {
        if options.app.dedicated {
            return Err("A dedicated server cannot connect to a remote server".to_string());
        }
        if options.bot_skill.is_some() {
            return Err(
                "--bot-skill sets bot difficulty on the host and cannot be used when joining a server"
                    .to_string(),
            );
        }
        options.network = NetworkSpec::Client {
            kind: remote_kind,
            remote: connection,
        };
    }
    let transport = options.network_transport.clone();
    let network_kind = match &options.network {
        NetworkSpec::Offline => "offline",
        NetworkSpec::Server { kind, .. } => kind.as_str(),
        NetworkSpec::Client { kind, .. } => kind.as_str(),
    };
    if transport.is_some() && (network_kind == "unified-server" || network_kind == "unified-client")
    {
        return Err(
            "Unified networking uses UDP; IPX applies to native game protocols".to_string(),
        );
    }
    if transport.is_some() && network_kind == "offline" {
        return Err(
            "IPX selection requires --listen, --listen-q2 or a native client connection"
                .to_string(),
        );
    }
    if let Some(ipx) = &transport {
        if ipx.kind == "ipx-native" && bind != "0.0.0.0" {
            return Err("--bind selects an IP interface and cannot bind native AF_IPX".to_string());
        }
        if network_kind == "qw-client" {
            return Err("QuakeWorld uses UDP; IPX is not a QuakeWorld transport".to_string());
        }
    }
    if options.q2_protocol.is_some()
        && !["q2-client", "q2-server", "native-server"].contains(&network_kind)
    {
        return Err("--q2-protocol requires --connect-q2, --listen-q2 or --listen".to_string());
    }
    if options.q1_protocol.is_some() && network_kind != "native-server" {
        return Err("--q1-protocol requires --listen for a Quake I host".to_string());
    }
    if options.q1_protocol.is_some() && options.app.product == "q1-quakeworld" {
        return Err(
            "--q1-protocol selects NetQuake; QuakeWorld uses native protocol 28".to_string(),
        );
    }
    if options.explicit_rules.mode
        && options.app.mode == GameMode::Singleplayer
        && (options.app.seats > 1 || network_kind != "offline")
    {
        return Err(
            "--mode singleplayer conflicts with --seats above 1 and with network options"
                .to_string(),
        );
    }
    if network_kind != "offline" && options.app.mode == GameMode::Singleplayer {
        options.app.mode = if (network_kind == "native-server" || network_kind == "unified-server")
            && (options.app.product.starts_with("q3-") || options.app.product == "q1-quakeworld")
        {
            GameMode::Deathmatch
        } else {
            GameMode::Coop
        };
    }
    if options.app.seats > 1 && options.app.mode == GameMode::Singleplayer {
        options.app.mode = GameMode::Coop;
    }
    if ["ctf", "lmctf", "tag", "deathball"].contains(&options.rules.as_deref().unwrap_or("")) {
        options.app.mode = GameMode::Deathmatch;
    }
    if menu && (options.app.dedicated || network_kind != "offline") {
        return Err("--menu requires a local, non-dedicated application".to_string());
    }
    if !options.movement_explicit {
        let prod_lower = options.app.product.to_ascii_lowercase();
        if prod_lower == "q1-quakeworld" {
            options.app.movement = GameFamily::Q1;
            options.movement_product = Some("q1-quakeworld".to_string());
        } else if prod_lower.starts_with("q1-") && prod_lower.ends_with("-ctf") {
            options.app.movement = GameFamily::Q1;
            options.movement_product = Some(options.app.product.clone());
        } else if prod_lower.starts_with("q3") {
            options.app.movement = GameFamily::Q3;
        } else if prod_lower.starts_with("q2-rerelease") || prod_lower.ends_with("-n64") {
            options.app.movement = GameFamily::Q2;
            options.movement_product = Some(options.app.product.clone());
        } else if prod_lower.starts_with("q2") {
            options.app.movement = GameFamily::Q2;
        } else {
            options.app.movement = GameFamily::Q1;
        }
    }
    options.is_menu = menu || !explicit_launch;
    sync_app_options(&mut options)?;
    Ok(Command::Run(Box::new(options)))
}

/// Mirror CLI-local selections into `ApplicationOptions` so the
/// application layer receives every parsed flag (`parseApplicationCommand`
/// writes them directly in TS). The CLI-local fields stay populated
/// for the headless runner and tests.
fn sync_app_options(options: &mut CliOptions) -> Result<(), String> {
    options.app.trusted_networks_only = options.trusted_networks_only;
    options.app.network_transport = options.network_transport.as_ref().map(|transport| {
        if transport.kind == "ipx-native" {
            NetworkTransport::IpxNative
        } else {
            NetworkTransport::IpxDosbox {
                relay: transport.relay.clone().unwrap_or_default(),
            }
        }
    });
    options.app.network = match &options.network {
        NetworkSpec::Offline => NetworkConfig::Offline,
        NetworkSpec::Server { kind, host, port } => match kind.as_str() {
            "native-server" => NetworkConfig::NativeServer {
                host: host.clone(),
                port: *port,
            },
            "unified-server" => NetworkConfig::UnifiedServer {
                host: host.clone(),
                port: *port,
            },
            _ => NetworkConfig::Q2Server {
                host: host.clone(),
                port: *port,
            },
        },
        NetworkSpec::Client { kind, remote } => match kind.as_str() {
            "q1-client" => NetworkConfig::Q1Client {
                remote: remote.clone(),
            },
            "qw-client" => NetworkConfig::QwClient {
                remote: remote.clone(),
            },
            "q3-client" => NetworkConfig::Q3Client {
                remote: remote.clone(),
            },
            "unified-client" => NetworkConfig::UnifiedClient {
                remote: remote.clone(),
            },
            _ => NetworkConfig::Q2Client {
                remote: remote.clone(),
            },
        },
    };
    options.app.q2_protocol = options.q2_protocol.as_ref().map(|protocol| {
        match protocol.kind.as_str() {
            // Revisions are parser invariants for these kinds.
            "q2-r1q2" => AppQ2Protocol::R1Q2 {
                version: protocol.version,
                revision: protocol.revision.unwrap_or(1904),
            },
            "q2-private-classic" => AppQ2Protocol::PrivateClassic {
                version: protocol.version,
            },
            "q2-kex" => AppQ2Protocol::Kex {
                version: protocol.version,
            },
            "q2-rerelease" => AppQ2Protocol::Rerelease {
                version: protocol.version,
            },
            "q2-q2pro" => AppQ2Protocol::Q2Pro {
                version: protocol.version,
                revision: protocol.revision.unwrap_or(1026),
            },
            _ => AppQ2Protocol::Classic {
                version: protocol.version,
            },
        }
    });
    // `Q1Protocol` lives in `quake-network`, which this crate does not
    // depend on directly and `quake-app` does not re-export; recover
    // the `defaultNetQuakeProfile` value through the app parser. The
    // version was already validated, and the probe carries `--listen`
    // so the app parser's host requirement is met.
    if let Some(version) = options.q1_protocol {
        let probe = quake_app::app_options::parse_application_command(&[
            "--listen".to_string(),
            "27015".to_string(),
            "--q1-protocol".to_string(),
            version.to_string(),
        ])?;
        if let Some(probe_options) = probe.options() {
            options.app.q1_protocol = probe_options.q1_protocol;
        }
    }
    options.app.weapon_behavior =
        options
            .weapon_behavior
            .as_ref()
            .map(|selection| AppWeaponBehavior {
                product: selection.product.clone(),
                id: selection.id.clone(),
            });
    options.app.render_worker = options.render_worker;
    options.app.rules = options.rules.as_deref().and_then(MatchRules::from_str);
    options.app.bot_skill = options.bot_skill.map(|skill| skill as u8);
    options.app.console_debug = options.console_debug;
    options.app.hidden = options.hidden;
    options.app.allow_load_paths = options.allow_load_paths;
    options.app.startup_commands = options.startup_commands.clone();
    options.app.display_overrides = AppDisplayOverrides {
        width: options.display_overrides.width,
        height: options.display_overrides.height,
        gamma: options.display_overrides.gamma,
    };
    options.app.explicit_rules = AppExplicitRules {
        skill: options.explicit_rules.skill,
        mode: options.explicit_rules.mode,
        capacity: options.explicit_rules.capacity,
    };
    options.app.movement_product = options.movement_product.clone();
    options.app.user_content_root = options.user_content_root.clone();
    options.app.map_product = options.map_product.clone();
    options.app.quake_c_program = options.quake_c_program.clone();
    options.app.extra_quake_c_programs = options.extra_quake_c_programs.clone();
    options.app.q2_game_library = options.q2_game_library.clone();
    options.app.extra_q2_game_libraries = options.extra_q2_game_libraries.clone();
    options.app.extra_qvm_programs = options.extra_qvm_programs.clone();
    options.app.vm_game = options.vm_game;
    options.app.server_profile_path = options.server_profile_path.clone();
    options.app.mods = options
        .mods
        .iter()
        .map(|selection| quake_contracts::mods::ModSelection {
            product: selection.product.clone(),
            id: selection.id.clone(),
        })
        .collect();
    options.app.mod_paths = options.mod_paths.clone();
    options.app.playdemo = options.playdemo.clone();
    options.app.timedemo = options.timedemo.clone();
    options.app.record_demo = options.record_demo.clone();
    options.app.extra_weapon_behaviors = options
        .extra_weapon_behaviors
        .iter()
        .map(|wb| AppWeaponBehavior {
            product: wb.product.clone(),
            id: wb.id.clone(),
        })
        .collect();
    Ok(())
}

/// Unix SIGINT/SIGTERM → request-quit (`stop` in `src/main.ts` lines
/// 186-199): the handler records the request and the serving loop
/// stops at its next check so the ordinary close path runs; the
/// process never hard-exits from a signal. As in `main.ts`, handlers
/// are installed only on the run-application path (help, version,
/// weapon-behavior, list-content and the splash child never reach
/// `run_serving_loop`). Non-Unix platforms are a no-op stub.
mod signal_quit {
    use std::sync::atomic::{AtomicBool, Ordering};

    static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

    /// `application.requestQuit()`: arms the quit flag the run loop
    /// polls each iteration so it can return through the normal
    /// close path.
    pub fn request_quit() {
        QUIT_REQUESTED.store(true, Ordering::SeqCst);
    }

    /// Whether a trapped SIGINT/SIGTERM (or an explicit
    /// `request_quit`) asked the run loop to stop.
    pub fn quit_requested() -> bool {
        QUIT_REQUESTED.load(Ordering::SeqCst)
    }

    #[cfg(unix)]
    mod unix_impl {
        use super::request_quit;

        extern "C" fn on_signal(_signum: libc::c_int) {
            request_quit();
        }

        fn install_one(signum: libc::c_int) -> Option<libc::sigaction> {
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as *const () as usize;
                libc::sigemptyset(&mut action.sa_mask);
                action.sa_flags = libc::SA_RESTART;
                let mut previous: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signum, &action, &mut previous) == 0 {
                    Some(previous)
                } else {
                    None
                }
            }
        }

        /// Installed SIGINT/SIGTERM handlers; dropping the guard
        /// restores the previous dispositions (`process.off` before
        /// `close()` in `main.ts`).
        pub struct SignalHandlers {
            previous: [Option<libc::sigaction>; 2],
        }

        impl SignalHandlers {
            pub fn install() -> Self {
                Self {
                    previous: [install_one(libc::SIGINT), install_one(libc::SIGTERM)],
                }
            }
        }

        impl Drop for SignalHandlers {
            fn drop(&mut self) {
                unsafe {
                    let signals = [libc::SIGINT, libc::SIGTERM];
                    for (index, previous) in self.previous.iter().enumerate() {
                        if let Some(old) = previous {
                            libc::sigaction(signals[index], old, std::ptr::null_mut());
                        }
                    }
                }
            }
        }
    }

    #[cfg(unix)]
    pub use unix_impl::SignalHandlers;

    #[cfg(not(unix))]
    pub struct SignalHandlers;

    #[cfg(not(unix))]
    impl SignalHandlers {
        pub fn install() -> Self {
            Self
        }
    }

    /// Trap SIGINT/SIGTERM into [`request_quit`]. The returned
    /// guard removes the handlers when dropped.
    pub fn install_signal_handlers() -> SignalHandlers {
        SignalHandlers::install()
    }
}

/// Simulation frame cap: `--frames` or the historical 60-frame default.
fn serving_frame_cap(options: &CliOptions) -> u64 {
    match options.app.frame_limit {
        Some(frames) if frames > 0 => frames,
        _ => DEFAULT_FRAME_CAP,
    }
}

/// Count how many catalog products are `Installed` under `root`.
fn count_installed_products(root: &str) -> usize {
    let Ok(mut catalog) = quake_content::catalog_index::discover_installed_content_sync(
        root,
        None,
        quake_content::catalog_products::EXPECTED_PRODUCTS,
        0,
    ) else {
        return 0;
    };
    let _ = quake_content::catalog_index::append_discovered_addons_sync(&mut catalog, root, None);
    catalog
        .products
        .iter()
        .filter(|p| {
            matches!(
                p.availability,
                quake_content::catalog_index::SyncAvailability::Installed
            )
        })
        .count()
}

/// Resolve default content root when `--content-root` is not explicitly passed:
/// evaluates all candidate roots (`own_directory`, parent `../`, Steam library, and
/// `qfiles` / `../qfiles` probes) and prefers the candidate with the highest count of
/// installed products so a lone sibling folder like `../quake2` never shadows Steam.
fn resolve_cli_content_root(steam_only: bool) -> String {
    let search = quake_content::ContentRootSearch {
        own_directory: std::env::current_dir().ok(),
        home_directory: quake_content::user_data::home_directory().map(std::path::PathBuf::from),
    };
    let fallback = quake_content::resolve_default_content_root(&search, steam_only);
    let fallback_str = fallback.to_string_lossy().into_owned();

    let mut candidates = Vec::<String>::new();
    for cand in quake_content::content_root_candidates(&search, steam_only) {
        if cand.is_dir() && quake_content::has_game_anchor(&cand) {
            let resolved = quake_content::catalog_index::resolve_path(&cand.to_string_lossy());
            if !candidates.contains(&resolved) {
                candidates.push(resolved);
            }
        }
    }
    if !steam_only {
        let mut probe_bases = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            probe_bases.push(cwd);
        }
        if let Ok(exe) = std::env::current_exe() {
            let mut cur = exe.parent();
            while let Some(dir) = cur {
                probe_bases.push(dir.to_path_buf());
                cur = dir.parent();
            }
        }
        for base in probe_bases {
            for extra in [base.join("qfiles"), base.join("../qfiles")] {
                if extra.is_dir() && quake_content::has_game_anchor(&extra) {
                    let resolved =
                        quake_content::catalog_index::resolve_path(&extra.to_string_lossy());
                    if !candidates.contains(&resolved) {
                        candidates.push(resolved);
                    }
                }
            }
        }
    }

    let mut best: Option<(String, usize)> = None;
    for cand in candidates {
        let count = count_installed_products(&cand);
        if count > 0
            && best
                .as_ref()
                .is_none_or(|(_, best_count)| count > *best_count)
        {
            best = Some((cand, count));
        }
    }
    best.map(|(root, _)| root).unwrap_or(fallback_str)
}

/// Bounded serving loop: tick one frame at a time until the frame cap,
/// pumping any active UDP server socket so status/challenge queries are served.
fn run_serving_loop(
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
    cap: u64,
    mut network: Option<network_host::LiveUdpHost>,
    mut mod_bridge: Option<mod_supervisor_bridge::LiveModSupervisorBridge>,
    mut demo_ctrl: Option<network_host::demo_persistence::DemoSessionController>,
    map_name: &str,
    pace_realtime: bool,
) -> Result<u64, String> {
    let dt_secs = 1.0f32 / 60.0;
    let mut frame = sim.frame;
    while frame < cap {
        let tick_start = std::time::Instant::now();
        if signal_quit::quit_requested() {
            break;
        }
        if let Some(net) = network.as_mut() {
            let _ = net.pump(
                "Quake Anthology Dedicated",
                map_name,
                sim.client_records().len(),
            );
        }
        frame = sim.tick(1)?;
        let _ = sim.take_owned_events();

        let mut recorded_origin = [0.0f32; 3];
        let mut recorded_angles = [0.0f32; 3];
        let mut recorded_health = 100i16;
        let mut recorded_armor = 0i16;

        if let Some(bridge) = mod_bridge.as_mut() {
            let clients = sim.client_records();
            let mut host_snaps = Vec::with_capacity(clients.len().max(1));
            let mut user_cmds = Vec::with_capacity(clients.len().max(1));
            if clients.is_empty() {
                host_snaps.push(mod_supervisor_bridge::HostEntitySnapshot::new(1, "player"));
                user_cmds.push(mod_supervisor_bridge::BridgeUserCmd {
                    entity_id: 1,
                    msec: 16,
                    ..mod_supervisor_bridge::BridgeUserCmd::default()
                });
            } else {
                for (idx, _client) in clients.iter().enumerate() {
                    let ent_id = (idx + 1) as u32;
                    host_snaps.push(mod_supervisor_bridge::HostEntitySnapshot::new(
                        ent_id, "player",
                    ));
                    user_cmds.push(mod_supervisor_bridge::BridgeUserCmd {
                        entity_id: ent_id,
                        msec: 16,
                        ..mod_supervisor_bridge::BridgeUserCmd::default()
                    });
                }
            }
            bridge.sync_entities_in(&host_snaps);
            let _report = bridge.step_tick_with_usercmds(dt_secs, &user_cmds)?;
            for event in bridge.drain_host_events() {
                if let Some(net) = network.as_mut() {
                    if let quake_guest::concurrent_supervisor::GuestHostEvent::Print {
                        source_mod,
                        text,
                        ..
                    } = event
                    {
                        net.send_chat(&source_mod, &text);
                    }
                }
            }
            let sync_out = bridge.sync_entities_out();
            if let Some(player_ent) = sync_out.entities.iter().find(|e| e.id == 1) {
                recorded_origin = player_ent.origin;
                recorded_angles = player_ent.angles;
                recorded_health = player_ent.health.round() as i16;
                recorded_armor = player_ent.armor.round() as i16;
            }
        }

        if let Some(ctrl) = demo_ctrl.as_mut() {
            if ctrl.is_recording() {
                ctrl.record_frame(&network_host::demo_persistence::DemoKeyframe {
                    time_secs: frame as f32 * dt_secs,
                    origin: recorded_origin,
                    angles: recorded_angles,
                    weapon_slot: 1,
                    health: recorded_health,
                    armor: recorded_armor,
                    map_name: map_name.to_string(),
                });
            } else if ctrl.is_playing() {
                let cam = ctrl.tick_playdemo(dt_secs);
                if let (Some(kf), Some(net)) = (cam, network.as_mut()) {
                    net.broadcast_player_state(
                        kf.origin,
                        kf.angles[1],
                        kf.angles[0],
                        kf.weapon_slot as usize,
                    );
                }
                if !ctrl.is_playing() {
                    break;
                }
            }
        }

        if pace_realtime {
            let elapsed = tick_start.elapsed();
            let target = std::time::Duration::from_millis(16);
            if elapsed < target {
                std::thread::sleep(target - elapsed);
            }
        }
    }
    if let Some(ctrl) = demo_ctrl.as_mut() {
        if ctrl.is_recording() || ctrl.is_playing() {
            if let Ok(network_host::demo_persistence::DemoCommandOutput::RecordingStopped {
                path,
                frames,
            }) = ctrl.stop()
            {
                write_stdout(&format!(
                    "Stopped demo recording {} ({frames} frames)\n",
                    path.display()
                ));
            }
        }
    }
    Ok(frame)
}

/// `list-content` in `src/main.ts`: rows are
/// `expectation.id<TAB>availability.kind<TAB>expectation.title` from
/// `discoverInstalledContent` over the corpus root and the default
/// user content root. (TS also threads the addon roots; the sync
/// discovery API has no addon-root input.)
/// Automated visual & gameplay regression harness (`--verify-suite`, Item 25).
/// Deterministically renders Q1, Q2, Q3, all installed expansions, and cross-game mixes
/// on GL and/or CPU, checks pixel luma/contrast invariants, and writes screenshots + JSON report.
fn run_verify_suite(
    corpus_root: &str,
    output_dir: &str,
    renderer_filter: Option<&str>,
) -> Result<(), String> {
    std::fs::create_dir_all(output_dir)
        .map_err(|e| format!("Failed to create output dir {output_dir}: {e}"))?;
    let home = quake_content::user_data::home_directory().unwrap_or_default();
    let user_root = quake_content::user_data::default_user_content_root(&home)
        .to_string_lossy()
        .into_owned();
    let mut catalog = quake_content::catalog_index::discover_installed_content_sync(
        corpus_root,
        Some(&user_root),
        quake_content::catalog_products::EXPECTED_PRODUCTS,
        0,
    )?;
    let _ = quake_content::catalog_index::append_discovered_addons_sync(
        &mut catalog,
        corpus_root,
        Some(&user_root),
    );
    let is_installed = |id: &str| {
        catalog.products.iter().any(|p| {
            p.expectation_id == id
                && matches!(
                    p.availability,
                    quake_content::catalog_index::SyncAvailability::Installed
                )
        })
    };
    struct VerifyCase {
        id: &'static str,
        product: &'static str,
        map_product: Option<&'static str>,
        map: &'static str,
    }
    let cases = [
        VerifyCase {
            id: "q1_start",
            product: "q1-classic-id1",
            map_product: None,
            map: "maps/start.bsp",
        },
        VerifyCase {
            id: "q1_e1m1",
            product: "q1-classic-id1",
            map_product: None,
            map: "maps/e1m1.bsp",
        },
        VerifyCase {
            id: "q2_base1",
            product: "q2-classic-baseq2",
            map_product: None,
            map: "maps/base1.bsp",
        },
        VerifyCase {
            id: "q3_q3dm0",
            product: "q3-baseq3",
            map_product: None,
            map: "maps/q3dm0.bsp",
        },
        VerifyCase {
            id: "exp_hipnotic",
            product: "q1-classic-hipnotic",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_q1_rogue",
            product: "q1-classic-rogue",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_dopa",
            product: "q1-rerelease-dopa",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_mg1",
            product: "q1-rerelease-mg1",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_xatrix",
            product: "q2-classic-xatrix",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_q2_rogue",
            product: "q2-classic-rogue",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_mg2",
            product: "q2-rerelease-mg2",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_n64",
            product: "q2-rerelease-n64",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "exp_missionpack",
            product: "q3-missionpack",
            map_product: None,
            map: "",
        },
        VerifyCase {
            id: "mix_q2_on_e1m1",
            product: "q2-classic-baseq2",
            map_product: Some("q1-classic-id1"),
            map: "maps/e1m1.bsp",
        },
        VerifyCase {
            id: "mix_q3_on_base1",
            product: "q3-baseq3",
            map_product: Some("q2-classic-baseq2"),
            map: "maps/base1.bsp",
        },
    ];
    let backends: Vec<&str> = match renderer_filter {
        Some("gl") => vec!["gl"],
        Some("cpu") => vec!["cpu"],
        _ => vec!["gl", "cpu"],
    };
    let mut reports = Vec::new();
    let mut failures = 0usize;
    for case in &cases {
        let map_prod = case.map_product.unwrap_or(case.product);
        if !is_installed(case.product) || !is_installed(map_prod) {
            continue;
        }
        let resolved_map = if case.map.is_empty() {
            crate::graphical::resolve_default_map_for_catalog(&catalog, map_prod)
                .unwrap_or_else(|| "maps/start.bsp".to_string())
        } else {
            case.map.to_string()
        };
        for &backend in &backends {
            let shot_path = format!("{output_dir}/{}_{backend}.ppm", case.id);
            let t0 = std::time::Instant::now();
            // SAFETY: Single-threaded verification runner setting child capture env for this run.
            std::env::set_var("QUAKE_DUMP_FRAME", &shot_path);
            let sim_opts = quake_app::simulation_runtime::SimulationOptions {
                recipe: case.product.to_string(),
                map: resolved_map.clone(),
                mode: "singleplayer".to_string(),
                skill: 1,
                seed: 1337,
                max_clients: 1,
                dedicated: false,
            };
            let runtime = bootstrap::runtime_for_options(&ApplicationOptions {
                product: case.product.to_string(),
                map: resolved_map.clone(),
                ..ApplicationOptions::default()
            });
            let mut sim = quake_app::simulation_runtime::create_simulation(sim_opts, runtime)?;
            let _ = sim.add_client("verify".to_string());
            let run_res = crate::graphical::run_graphical(crate::graphical::GraphicalLoop {
                corpus_root: corpus_root.to_string(),
                user_root: Some(user_root.clone()),
                catalog: Some(&catalog),
                product: case.product.to_string(),
                game_explicit: true,
                map_product: case.map_product.map(str::to_string),
                character_product: None,
                character_model: None,
                movement_spec: None,
                map: resolved_map.clone(),
                width: 640,
                height: 400,
                want_gl: backend == "gl",
                gamma: 1.0,
                skill: 1,
                seats: 1,
                mode: "singleplayer".to_string(),
                rules: "standard".to_string(),
                hidden: true,
                start_menu: false,
                frame_limit: Some(4),
                startup_commands: Vec::new(),
                network: None,
                sim: &mut sim,
                quit_requested: &signal_quit::quit_requested,
                on_window_ready: None,
            });
            std::env::remove_var("QUAKE_DUMP_FRAME");
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let (status, mean_luma, std_luma, err_msg) = match run_res {
                Ok(_) => match std::fs::read(&shot_path) {
                    Ok(bytes) => {
                        // Parse P6 header (3 newline-terminated lines) and analyze pixel luma.
                        let mut nl = 0usize;
                        let mut data_off = 0usize;
                        for (i, &b) in bytes.iter().enumerate() {
                            if b == b'\n' {
                                nl += 1;
                                if nl == 3 {
                                    data_off = i + 1;
                                    break;
                                }
                            }
                        }
                        let rgb = &bytes[data_off..];
                        let npix = (rgb.len() / 3).max(1) as f64;
                        let mut sum = 0.0f64;
                        let mut sum_sq = 0.0f64;
                        for px in rgb.as_chunks::<3>().0 {
                            let l = 0.299 * f64::from(px[0])
                                + 0.587 * f64::from(px[1])
                                + 0.114 * f64::from(px[2]);
                            sum += l;
                            sum_sq += l * l;
                        }
                        let mean = sum / npix;
                        let var = (sum_sq / npix - mean * mean).max(0.0);
                        let std = var.sqrt();
                        if mean < 3.0 || std < 2.0 {
                            failures += 1;
                            (
                                "FAIL_BLANK",
                                mean,
                                std,
                                Some("Frame appears blank/flat".to_string()),
                            )
                        } else {
                            ("PASS", mean, std, None)
                        }
                    }
                    Err(e) => {
                        failures += 1;
                        ("FAIL_IO", 0.0, 0.0, Some(e.to_string()))
                    }
                },
                Err(err) => {
                    failures += 1;
                    ("FAIL_RUN", 0.0, 0.0, Some(err))
                }
            };
            write_stdout(&format!(
                "[{status:10}] {:18} {:3} map={:26} luma={:5.1} std={:5.1} ({:.0}ms)\n",
                case.id, backend, resolved_map, mean_luma, std_luma, elapsed_ms
            ));
            reports.push(serde_json::json!({
                "case": case.id,
                "product": case.product,
                "map_product": map_prod,
                "map": resolved_map,
                "renderer": backend,
                "status": status,
                "mean_luma": mean_luma,
                "std_luma": std_luma,
                "elapsed_ms": elapsed_ms,
                "screenshot": shot_path,
                "error": err_msg,
            }));
        }
    }
    let report_path = format!("{output_dir}/verify_report.json");
    let report_json = serde_json::to_string_pretty(&serde_json::json!({
        "version": VERSION,
        "total": reports.len(),
        "failures": failures,
        "cases": reports,
    }))
    .map_err(|e| e.to_string())?;
    std::fs::write(&report_path, report_json).map_err(|e| e.to_string())?;
    write_stdout(&format!(
        "Verify suite complete: {} cases, {} failures. Report: {report_path}\n",
        reports.len(),
        failures
    ));
    if failures > 0 {
        return Err(format!("{failures} verification case(s) failed"));
    }
    Ok(())
}

fn run_list_content(corpus_root: &str) -> Result<(), String> {
    let home = quake_content::user_data::home_directory().unwrap_or_default();
    let user_root = quake_content::user_data::default_user_content_root(&home)
        .to_string_lossy()
        .into_owned();
    let mut catalog = quake_content::catalog_index::discover_installed_content_sync(
        corpus_root,
        Some(&user_root),
        quake_content::catalog_products::EXPECTED_PRODUCTS,
        0,
    )?;
    let discovered_addons = quake_content::catalog_index::append_discovered_addons_sync(
        &mut catalog,
        corpus_root,
        Some(&user_root),
    );
    let addon_titles: std::collections::HashMap<&str, &str> = discovered_addons
        .iter()
        .map(|a| (a.expectation_id.as_str(), a.title.as_str()))
        .collect();
    for product in &catalog.products {
        let title = quake_content::catalog_products::EXPECTED_PRODUCTS
            .iter()
            .find(|expectation| expectation.id == product.expectation_id)
            .map(|expectation| expectation.title)
            .or_else(|| addon_titles.get(product.expectation_id.as_str()).copied())
            .unwrap_or("");
        let kind = match &product.availability {
            quake_content::catalog_index::SyncAvailability::Installed => "installed",
            quake_content::catalog_index::SyncAvailability::Missing { .. } => "missing",
            quake_content::catalog_index::SyncAvailability::Unresolved { .. } => "unresolved",
        };
        write_stdout(&format!(
            "{}\t{}\t{}\n",
            product.expectation_id, kind, title
        ));
    }
    Ok(())
}

/// Outer-catch leg of the `list-content` dispatch in `src/main.ts`:
/// crash log (with the retained recent-output tail), stderr, exit 1.
fn report_list_content_error(message: &str) -> i32 {
    let argv: Vec<String> = std::env::args().collect();
    let entry = std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "quake-anthology".to_string());
    let _ = bootstrap::write_crash_log(
        &bootstrap::crash_log_directory(),
        VERSION,
        &timestamp_iso(),
        &entry,
        &argv,
        &bootstrap::describe_failure(message),
        &recent_snapshot(),
    );
    write_stderr(&format!("{}\n", message));
    1
}

fn timestamp_iso() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (year, month, day): (i64, u64, u64) = {
        let z: i64 = days as i64 + 719468;
        let era = z.div_euclid(146097);
        let doe = z.rem_euclid(146097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (y + i64::from(m <= 2), m, d)
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hour, minute, second, 0
    )
}

/// Fold CLI-local guest flags into the effective `ApplicationOptions`
/// for `runtime_for_options` (`selected*` in `content.ts`).
fn effective_app_options(options: &CliOptions) -> ApplicationOptions {
    let mut app = options.app.clone();
    if app.quake_c_program.is_none() {
        app.quake_c_program = options.quake_c_program.clone();
    }
    if app.extra_quake_c_programs.is_empty() && !options.extra_quake_c_programs.is_empty() {
        app.extra_quake_c_programs = options.extra_quake_c_programs.clone();
    }
    if app.q2_game_library.is_none() {
        app.q2_game_library = options.q2_game_library.clone();
    }
    if app.extra_q2_game_libraries.is_empty() && !options.extra_q2_game_libraries.is_empty() {
        app.extra_q2_game_libraries = options.extra_q2_game_libraries.clone();
    }
    if app.extra_qvm_programs.is_empty() && !options.extra_qvm_programs.is_empty() {
        app.extra_qvm_programs = options.extra_qvm_programs.clone();
    }
    if app.vm_game.is_none() {
        app.vm_game = options.vm_game;
    }
    if app.user_content_root.is_none() {
        app.user_content_root = options.user_content_root.clone();
    }
    if app.mods.is_empty() && !options.mods.is_empty() {
        app.mods = options
            .mods
            .iter()
            .map(|sel| quake_contracts::mods::ModSelection {
                product: sel.product.clone(),
                id: sel.id.clone(),
            })
            .collect();
    }
    if app.mod_paths.is_empty() && !options.mod_paths.is_empty() {
        app.mod_paths = options.mod_paths.clone();
    }
    if app.playdemo.is_none() {
        app.playdemo = options.playdemo.clone();
    }
    if app.timedemo.is_none() {
        app.timedemo = options.timedemo.clone();
    }
    if app.record_demo.is_none() {
        app.record_demo = options.record_demo.clone();
    }
    if let Some(path) = &options.server_profile_path {
        if app.server_profile_path.is_none() {
            app.server_profile_path = Some(path.clone());
        }
    }
    if let Some(map_product) = &options.map_product {
        if app.map_product.is_none() {
            app.map_product = Some(map_product.clone());
        }
    }
    app
}

/// Live SDL2 splash child (`--splash-child <width> <height>` in `main.ts`
/// via `runSplashChild` in `splash.ts`): opens an SDL2 window displaying
/// `assets/ui/title.png` cover-scaled via `splash::scale_cover`, prints `ready`,
/// pumps SDL events so the compositor stays responsive while the parent loads,
/// and exits cleanly when stdin closes (parent closes pipe) or user closes window.
/// Falls back cleanly to headless stdout protocol if SDL2/display is unavailable.
fn run_splash_child(args: &[String]) -> i32 {
    let spec = match splash::parse_splash_child_args(args) {
        Ok(spec) => spec,
        Err(_) => return 1,
    };
    let force_headless = std::env::var("QUAKE_HEADLESS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !force_headless {
        if let (Ok(title_img), Ok(mut host)) = (
            menu_art_assets::decode_splash_title(),
            quake_platform::sdl_native::NativeSdlVideoHost::open_default(),
        ) {
            let opts = quake_platform::sdl::SdlWindowOptions::cpu(
                "Quake Anthology",
                spec.width as i64,
                spec.height as i64,
            );
            if let Ok(mut window) =
                quake_platform::sdl::SdlWindowDevice::open(&mut host, &opts, None)
            {
                let pixels = splash::scale_cover(&title_img, spec.width, spec.height);
                let _ = window.present(&mut host, &pixels);
                let parent_gone = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let gone_flag = parent_gone.clone();
                std::thread::spawn(move || {
                    use std::io::Read;
                    let mut stdin = std::io::stdin().lock();
                    let mut buf = [0u8; 64];
                    while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
                    gone_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                });
                write_stdout("ready\n");
                let mut ticks = 0u64;
                loop {
                    if parent_gone.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(frames) = window.poll(&mut host) {
                        let routed = quake_platform::sdl::route_window_events(&frames, window.id);
                        if routed.iter().any(|e| {
                            matches!(
                                e,
                                quake_platform::sdl::SdlEvent::Quit { .. }
                                    | quake_platform::sdl::SdlEvent::Window { event: 14, .. }
                            )
                        }) {
                            break;
                        }
                    }
                    ticks += 1;
                    if ticks.is_multiple_of(30) {
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        write_stdout(&format!("tick {now_ms}\n"));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
                let _ = window.close(&mut host);
                return 0;
            }
        }
    }
    // Headless fallback matching splash child stdout protocol.
    let mut child = splash::SplashChild::new(spec);
    write_stdout(&format!("{}\n", child.present_ready().trim_end()));
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    for _ in 0..30 {
        let _ = child.tick_line(now_ms);
    }
    if let Some(line) = child.tick_line(now_ms) {
        write_stdout(&format!("{}\n", line.trim_end()));
    }
    0
}

/// Spawn the out-of-process splash screen child window (identical to `openSplash` in TS)
/// and return a handle whose `close()` closes stdin and reaps the child.
struct LiveSplashProcess {
    child: Option<std::process::Child>,
}

impl LiveSplashProcess {
    fn open(width: usize, height: usize) -> Option<Self> {
        let force_headless = std::env::var("QUAKE_HEADLESS")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        if force_headless || splash::is_splash_child() {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        let mut child = std::process::Command::new(exe)
            .args(["--splash-child", &width.to_string(), &height.to_string()])
            .env("QTS_SPLASH_CHILD", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        // Wait briefly for the splash child to present its first frame ("ready\n").
        if let Some(stdout) = child.stdout.take() {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader};
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                while matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                    if line.contains("ready") {
                        let _ = tx.send(());
                    }
                    line.clear();
                }
            });
            let _ = rx.recv_timeout(std::time::Duration::from_millis(1200));
        }
        Some(Self { child: Some(child) })
    }

    fn close(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
            while std::time::Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for LiveSplashProcess {
    fn drop(&mut self) {
        self.close();
    }
}

fn run_application(mut options: CliOptions) -> i32 {
    use quake_app::simulation_runtime::{create_simulation, SimulationOptions};
    // Open the live Quake Anthology title splash screen immediately on interactive launch
    // (closed as soon as the main graphical window opens, matching TS `main.ts`).
    let mut live_splash = if !options.app.dedicated && !options.hidden && !splash::is_splash_child()
    {
        let sw = if options.app.width > 0 {
            options.app.width as usize
        } else {
            960
        };
        let sh = if options.app.height > 0 {
            options.app.height as usize
        } else {
            600
        };
        LiveSplashProcess::open(sw, sh)
    } else {
        None
    };

    // Discover installed content ONCE per launch and reuse across default map
    // resolution, simulation map/guest installation, menu listing, and level load!
    let cached_catalog = if !options.app.corpus_root.is_empty() {
        quake_content::catalog_index::discover_installed_content_sync(
            &options.app.corpus_root,
            options.user_content_root.as_deref(),
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        )
        .ok()
        .map(|mut cat| {
            let home_fallback;
            let effective_user_root = match options.user_content_root.as_deref() {
                Some(u) => Some(u),
                None => {
                    home_fallback = quake_content::user_data::home_directory().map(|h| {
                        quake_content::user_data::default_user_content_root(&h)
                            .to_string_lossy()
                            .into_owned()
                    });
                    home_fallback.as_deref()
                }
            };
            let _ = quake_content::catalog_index::append_discovered_addons_sync(
                &mut cat,
                &options.app.corpus_root,
                effective_user_root,
            );
            cat
        })
    } else {
        None
    };
    // When the user selects `--game` or `--map-game` without an explicit `--map`,
    // pick a real playable default map from that product's mounted archives instead
    // of leaving the fallback `maps/base1.bsp` (which fails on Q1/Q3 products!).
    if !options.map_explicit {
        if let Some(catalog) = cached_catalog.as_ref() {
            let map_prod = options
                .app
                .map_product
                .as_deref()
                .unwrap_or(&options.app.product);
            if let Some(resolved) =
                crate::graphical::resolve_default_map_for_catalog(catalog, map_prod)
            {
                options.app.map = resolved;
            }
        }
    }
    let cap = serving_frame_cap(&options);
    // Splash / startup timing (`main.ts`: openSplash + startupStamp).
    let mut timer = splash::StartupTimer::new();
    let mut recent = BoundedQueue::new(bootstrap::RECENT_OUTPUT_CAPACITY);
    let mut splash_handle: Option<splash::SplashScreenHandle> =
        if bootstrap::splash_required(&options.app) && !splash::is_splash_child() {
            Some(splash::SplashScreenHandle::new())
        } else {
            None
        };
    if let Some(line) = timer.stamp("splash") {
        recent.push(line.clone());
        record_recent(line.clone());
        write_stderr(&format!("{}\n", line));
    }
    // LLM legacy migration is one-time and best-effort (`main.ts`).
    bootstrap::migrate_legacy_llm_settings();
    // LLM settings service (`LlmSettingsService.open`, skipped for
    // dedicated non-menu runs: `command.kind !== "menu" && dedicated`).
    let want_llm = !(!options.is_menu && options.app.dedicated);
    let _llm_service = if want_llm {
        let base = bootstrap::llm_settings_directory();
        Some(quake_core::llm_session::LlmSettingsService::open(
            base,
            Box::new(HeadlessLlmTransport),
            Box::new(HeadlessSubscriptionAuth),
        ))
    } else {
        None
    };
    if let Some(line) = timer.stamp("llm-settings") {
        recent.push(line.clone());
        record_recent(line.clone());
        write_stderr(&format!("{}\n", line));
    }
    // Product-to-runtime-kind routing over existing kinds
    // (`content.ts`: builtin typescript vs guest quakec / qvm / native).
    let effective = effective_app_options(&options);
    let runtime = bootstrap::runtime_for_options(&effective);
    let simulation_options = SimulationOptions {
        recipe: options.app.product.clone(),
        map: options.app.map.clone(),
        mode: options.app.mode.as_str().to_string(),
        skill: options.app.skill,
        seed: options.app.seed,
        max_clients: options.app.seats as usize,
        dedicated: options.app.dedicated,
    };
    let argv: Vec<String> = std::env::args().collect();
    let entry = std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "quake-anthology".to_string());
    let timestamp = timestamp_iso();
    let write_crash = |message: &str, recent: &BoundedQueue<String>| {
        let _ = bootstrap::write_crash_log(
            &bootstrap::crash_log_directory(),
            VERSION,
            &timestamp,
            &entry,
            &argv,
            &bootstrap::describe_failure(message),
            recent,
        );
    };
    let mut sim = match create_simulation(simulation_options, runtime) {
        Ok(sim) => sim,
        Err(err) => {
            write_crash(&err, &recent);
            write_stderr(&format!("{}\n", err));
            if let Some(mut handle) = splash_handle.take() {
                handle.close();
            }
            return 1;
        }
    };
    // Propagate CLI guest/mod configuration (`--progs`, `--q2-game`, `--vm-game`, `--mod`, `--weapon-behavior`, Item 1).
    {
        let mut gm = quake_app::simulation_runtime::GuestModConfig::default();
        if let Some(ref p) = effective.quake_c_program {
            gm.progs = Some(p.clone());
        }
        if let Some(ref q2g) = effective.q2_game_library {
            gm.q2_game = Some(q2g.clone());
        }
        if let Some(vm) = effective.vm_game {
            gm.vm_game = Some(vm);
        }
        for m in &effective.mods {
            gm.mods.push(format!("{}/{}", m.product, m.id));
        }
        if let Some(ref wb) = options.weapon_behavior {
            gm.weapon_behavior = Some(format!("{}/{}", wb.product, wb.id));
        }
        sim.set_guest_mod_config(gm);
    }
    let map_install = if let Some(catalog) = cached_catalog.as_ref() {
        sim.install_map_from_loaded_catalog(catalog, options.app.map_product.as_deref())
    } else {
        sim.install_map_from_catalog(
            &options.app.corpus_root,
            options.user_content_root.as_deref(),
            options.app.map_product.as_deref(),
        )
    };
    let guest_install = map_install.and_then(|_| {
        let q2_libs: Vec<String> = if !options.app.extra_q2_game_libraries.is_empty() {
            options.app.extra_q2_game_libraries.clone()
        } else {
            options.app.q2_game_library.iter().cloned().collect()
        };
        let qc_progs: Vec<String> = if !options.app.extra_quake_c_programs.is_empty() {
            options.app.extra_quake_c_programs.clone()
        } else {
            options.app.quake_c_program.iter().cloned().collect()
        };
        let qvm_progs = options.app.extra_qvm_programs.clone();
        let res = if let Some(catalog) = cached_catalog.as_ref() {
            sim.install_guest_mod_stack(
                catalog,
                &q2_libs,
                &qc_progs,
                &qvm_progs,
                options.app.vm_game.map(i64::from),
            )
        } else {
            sim.install_guest_program_from_catalog(
                &options.app.corpus_root,
                options.user_content_root.as_deref(),
                options.app.q2_game_library.as_deref(),
            )
        };
        res.map(|()| 0usize)
    });
    if let Err(err) = guest_install {
        write_crash(&err, &recent);
        write_stderr(&format!("{}\n", err));
        if let Some(mut handle) = splash_handle.take() {
            handle.close();
        }
        return 1;
    }
    if let Err(err) = sim.add_client("player".to_string()) {
        write_crash(&err, &recent);
        write_stderr(&format!("{}\n", err));
        if let Some(mut handle) = splash_handle.take() {
            handle.close();
        }
        return 1;
    }
    // Open real UDP socket if networking was requested, applying native protocol version & LAN filter.
    let effective_proto = options
        .q1_protocol
        .map(|p| p as u32)
        .or_else(|| options.q2_protocol.as_ref().map(|p| p.version as u32))
        .unwrap_or(0);
    let live_network = match &options.network {
        NetworkSpec::Offline => None,
        NetworkSpec::Server { kind, host, port } => {
            match network_host::LiveUdpHost::bind_server(kind, host, *port) {
                Ok(mut host) => {
                    if effective_proto > 0 || options.trusted_networks_only {
                        let proto = if effective_proto > 0 {
                            effective_proto
                        } else {
                            host.protocol_version
                        };
                        host.configure_protocol(proto, options.trusted_networks_only);
                    }
                    Some(host)
                }
                Err(err) => {
                    write_crash(&err, &recent);
                    write_stderr(&format!("{}\n", err));
                    if let Some(mut handle) = splash_handle.take() {
                        handle.close();
                    }
                    return 1;
                }
            }
        }
        NetworkSpec::Client { kind, remote } => {
            match network_host::LiveUdpHost::open_client(kind, remote) {
                Ok(mut host) => {
                    if effective_proto > 0 || options.trusted_networks_only {
                        let proto = if effective_proto > 0 {
                            effective_proto
                        } else {
                            host.protocol_version
                        };
                        host.configure_protocol(proto, options.trusted_networks_only);
                    }
                    Some(host)
                }
                Err(err) => {
                    write_crash(&err, &recent);
                    write_stderr(&format!("{}\n", err));
                    if let Some(mut handle) = splash_handle.take() {
                        handle.close();
                    }
                    return 1;
                }
            }
        }
    };
    // Build concurrent multi-language guest mod supervisor bridge when local mod paths
    // or explicit guest artifacts (`--progs`, `--q2-game`, `--qvm`, `--weapon-behavior`) are supplied.
    let progs_paths: Vec<String> = if !effective.extra_quake_c_programs.is_empty() {
        effective.extra_quake_c_programs.clone()
    } else {
        effective.quake_c_program.iter().cloned().collect()
    };
    let q2_game_paths: Vec<String> = if !effective.extra_q2_game_libraries.is_empty() {
        effective.extra_q2_game_libraries.clone()
    } else {
        effective.q2_game_library.iter().cloned().collect()
    };
    let qvm_paths = effective.extra_qvm_programs.clone();
    let weapon_behaviors: Vec<String> = if !effective.extra_weapon_behaviors.is_empty() {
        effective
            .extra_weapon_behaviors
            .iter()
            .map(|wb| format!("{}/{}", wb.product, wb.id))
            .collect()
    } else {
        effective
            .weapon_behavior
            .iter()
            .map(|wb| format!("{}/{}", wb.product, wb.id))
            .collect()
    };
    let mod_bridge_config = mod_supervisor_bridge::ModBridgeConfig {
        mod_paths: effective.mod_paths.clone(),
        progs_paths,
        q2_game_paths,
        qvm_paths,
        vm_game: effective.vm_game,
        weapon_behaviors,
        allow_rerelease_qc: effective.product.contains("rerelease"),
        is_quakeworld: effective.product == "q1-quakeworld",
    };
    let mod_bridge = if !mod_bridge_config.mod_paths.is_empty()
        || !mod_bridge_config.progs_paths.is_empty()
        || !mod_bridge_config.q2_game_paths.is_empty()
        || !mod_bridge_config.qvm_paths.is_empty()
        || !mod_bridge_config.weapon_behaviors.is_empty()
    {
        match mod_supervisor_bridge::LiveModSupervisorBridge::from_config(
            &mod_bridge_config,
            Box::new(quake_guest::concurrent_supervisor::OpenSpaceTraceHost),
        ) {
            Ok(bridge) => Some(bridge),
            Err(err) => {
                write_crash(&err, &recent);
                write_stderr(&format!("{}\n", err));
                if let Some(mut handle) = splash_handle.take() {
                    handle.close();
                }
                return 1;
            }
        }
    } else {
        None
    };
    let mut dedicated_demo_ctrl = None;
    if options.app.dedicated {
        let mut demo_ctrl = network_host::demo_persistence::DemoSessionController::new();
        let demo_dir = std::path::Path::new(&options.app.corpus_root);
        let default_demo_fmt = match effective.product.as_str() {
            p if p.starts_with("q1-quakeworld") => {
                network_host::demo_persistence::DemoFormat::QwQwd
            }
            p if p.starts_with("q2-") => network_host::demo_persistence::DemoFormat::Q2Dm2,
            p if p.starts_with("q3-") => network_host::demo_persistence::DemoFormat::Q3Dm68,
            _ => network_host::demo_persistence::DemoFormat::Q1Dem,
        };
        if let Some(demo_name) = options.timedemo.as_deref() {
            if let Ok(summary) = demo_ctrl.run_timedemo(demo_dir, demo_name, |_, _| {}) {
                write_stdout(&format!("{}\n", summary.format_console_line()));
            }
        } else if let Some(demo_name) = options.playdemo.as_deref() {
            if let Ok(network_host::demo_persistence::DemoCommandOutput::PlaybackStarted {
                format,
                frames,
                ..
            }) = demo_ctrl.playdemo(demo_dir, demo_name)
            {
                write_stdout(&format!(
                    "Playing demo {demo_name} ({format:?}, {frames} frames)\n"
                ));
                dedicated_demo_ctrl = Some(demo_ctrl);
            }
        } else if let Some(demo_name) = options.record_demo.as_deref() {
            if let Ok(network_host::demo_persistence::DemoCommandOutput::RecordingStarted {
                path,
                format,
            }) = demo_ctrl.start_record(demo_dir, demo_name, default_demo_fmt, -1)
            {
                write_stdout(&format!("Recording demo {} ({format:?})\n", path.display()));
                dedicated_demo_ctrl = Some(demo_ctrl);
            }
        }
    }
    // `stop` in `main.ts`: SIGINT/SIGTERM arm request-quit. The
    // handlers are removed once `run` returns, before the close leg.
    let _signals = signal_quit::install_signal_handlers();
    let result = if options.app.dedicated {
        let pace = options.app.frame_limit.is_none() && live_network.is_some();
        run_serving_loop(
            &mut sim,
            cap,
            live_network,
            mod_bridge,
            dedicated_demo_ctrl,
            &options.app.map,
            pace,
        )
    } else {
        let (width, height) = (
            if options.app.width > 0 {
                options.app.width as usize
            } else {
                960
            },
            if options.app.height > 0 {
                options.app.height as usize
            } else {
                600
            },
        );
        let want_gl = options.app.renderer == quake_app::app_options::ApplicationRenderer::Gl;
        let gamma = if options.app.gamma > 0.0 {
            options.app.gamma
        } else {
            1.0
        };
        let movement_spec = options.movement_product.clone().or_else(|| {
            Some(match options.app.movement {
                GameFamily::Q1 => "q1".to_string(),
                GameFamily::Q2 => "q2".to_string(),
                GameFamily::Q3 => "q3".to_string(),
            })
        });
        let mut on_window_ready = || {
            if let Some(mut s) = live_splash.take() {
                s.close();
            }
        };
        let character_product = if options.character_explicit {
            Some(match options.app.character {
                GameFamily::Q1 => "q1-classic-id1".to_string(),
                GameFamily::Q2 => "q2-classic-baseq2".to_string(),
                GameFamily::Q3 => "q3-baseq3".to_string(),
            })
        } else {
            None
        };
        let character_model = if options.character_explicit {
            Some(options.app.character_model.clone())
        } else {
            None
        };
        crate::graphical::run_graphical(crate::graphical::GraphicalLoop {
            corpus_root: options.app.corpus_root.clone(),
            user_root: options.user_content_root.clone(),
            catalog: cached_catalog.as_ref(),
            product: options.app.product.clone(),
            game_explicit: options.game_explicit,
            map_product: options.app.map_product.clone(),
            character_product,
            character_model,
            movement_spec,
            map: options.app.map.clone(),
            width,
            height,
            want_gl,
            gamma,
            skill: options.app.skill,
            seats: options.app.seats.clamp(1, 4) as u8,
            mode: options.app.mode.as_str().to_string(),
            rules: options
                .rules
                .clone()
                .or_else(|| options.app.rules.map(|r| r.as_str().to_string()))
                .unwrap_or_else(|| "standard".to_string()),
            hidden: options.hidden,
            start_menu: options.is_menu,
            frame_limit: options.app.frame_limit,
            startup_commands: options.startup_commands.clone(),
            network: live_network,
            sim: &mut sim,
            quit_requested: &signal_quit::quit_requested,
            on_window_ready: Some(&mut on_window_ready),
        })
    };
    drop(_signals);
    let close: Result<(), String> = Ok(());
    // Preserve the close-error precedence (`lifecycle_result` APP-006):
    // a run failure outranks a close failure; a close failure after a
    // clean run becomes the result.
    let _combined = bootstrap::lifecycle_result(result.clone(), close.clone());
    let outcome = match (result, close) {
        (Ok(frame), Ok(())) => {
            let print_exit_summary =
                options.app.dedicated || options.app.hidden || options.app.frame_limit.is_some();
            if print_exit_summary {
                let text = if options.app.dedicated {
                    format!(
                        "Quake Anthology {} (dedicated server frame {})",
                        VERSION, frame
                    )
                } else if options.is_menu {
                    format!("Quake Anthology {} (menu frame {})", VERSION, frame)
                } else {
                    format!(
                        "Quake Anthology {} ({} map {} frame {})",
                        VERSION, options.app.product, options.app.map, frame
                    )
                };
                recent.push(format!("{text}\n"));
                record_recent(format!("{text}\n"));
                write_stdout(&format!("{}\n", text));
            }
            if let Some(mut handle) = splash_handle.take() {
                handle.close();
            }
            drop(_llm_service);
            0
        }
        (Err(err), _) => {
            write_crash(&err, &recent);
            write_stderr(&format!("{}\n", err));
            if let Some(mut handle) = splash_handle.take() {
                handle.close();
            }
            drop(_llm_service);
            1
        }
        (Ok(_), Err(error)) => {
            write_crash(&error, &recent);
            write_stderr(&format!("{}\n", error));
            if let Some(mut handle) = splash_handle.take() {
                handle.close();
            }
            drop(_llm_service);
            1
        }
    };
    let _ = _combined;
    outcome
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--splash-child` runs in its own process so its SDL pump stays
    // responsive (`main.ts` first branch, `splash.ts` `runSplashChild`).
    if args.first().map(String::as_str) == Some("--splash-child") {
        std::process::exit(run_splash_child(&args));
    }
    // Unhandled panic crash log (`unhandledRejection`/`uncaughtException`
    // in `main.ts`): redacted argv, described failure, recent output tail.
    std::panic::set_hook(Box::new(|info| {
        let base_message = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            format!("Panic: {:?}", info)
        };
        let message = if let Some(loc) = info.location() {
            format!(
                "{base_message} (at {}:{}:{})",
                loc.file(),
                loc.line(),
                loc.column()
            )
        } else {
            base_message
        };
        let recent = recent_snapshot();
        let argv: Vec<String> = std::env::args().collect();
        let entry = std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "quake-anthology".to_string());
        let timestamp = timestamp_iso();
        let _ = bootstrap::write_crash_log(
            &bootstrap::crash_log_directory(),
            VERSION,
            &timestamp,
            &entry,
            &argv,
            &bootstrap::describe_failure(&message),
            &recent,
        );
        write_stderr(&format!("{}\n", message));
    }));
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(message) => {
            write_stderr(&format!("{}\n", message));
            std::process::exit(1);
        }
    };
    let code = match command {
        Command::Help => {
            print_help();
            0
        }
        Command::Version => {
            print_version();
            0
        }
        Command::WeaponBehaviorHelp => {
            print_weapon_behavior_help();
            0
        }
        Command::WeaponBehavior(tool) => {
            let tool = *tool;
            let recent_ref =
                std::cell::RefCell::new(BoundedQueue::new(bootstrap::RECENT_OUTPUT_CAPACITY));
            let argv: Vec<String> = std::env::args().collect();
            let entry = std::env::current_exe()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "quake-anthology".to_string());
            let result = weapon_tool::run_weapon_behavior_tool(tool, |text| {
                recent_ref.borrow_mut().push(text.to_string());
                record_recent(text.to_string());
                write_stdout(&format!("{}\n", text))
            });
            match result {
                Ok(()) => 0,
                Err(message) => {
                    let _ = bootstrap::write_crash_log(
                        &bootstrap::crash_log_directory(),
                        VERSION,
                        &timestamp_iso(),
                        &entry,
                        &argv,
                        &bootstrap::describe_failure(&message),
                        &recent_ref.into_inner(),
                    );
                    write_stderr(&format!("{}\n", message));
                    1
                }
            }
        }
        Command::ListContent { corpus_root } => match run_list_content(&corpus_root) {
            Ok(()) => 0,
            Err(message) => report_list_content_error(&message),
        },
        Command::VerifySuite {
            corpus_root,
            output_dir,
            renderer,
        } => match run_verify_suite(&corpus_root, &output_dir, renderer.as_deref()) {
            Ok(()) => 0,
            Err(message) => {
                write_stderr(&format!("verify-suite failed: {message}\n"));
                1
            }
        },
        Command::Run(options) => run_application(*options),
    };
    if code != 0 {
        std::process::exit(code);
    }
}
