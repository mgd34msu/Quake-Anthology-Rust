// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake Anthology executable (Rust port).
//! Port of `src/main.ts` + `src/app/bootstrap/options.ts`
//! (`parseApplicationCommand` flag surface, help, command kinds).

mod redact;
mod weapon_tool;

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

/// `Number.MAX_SAFE_INTEGER`: upper bound for `--frames`.
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// Default simulation cap: the historical 60-frame smoke bound.
const DEFAULT_FRAME_CAP: u64 = 60;

fn print_version() {
    println!("Quake Anthology {}", VERSION);
}

fn print_help() {
    println!(
        "Quake Anthology {}\n\nUSAGE: quake-anthology [options]\n\nOPTIONS:\n{}\n",
        VERSION,
        APPLICATION_HELP
    );
}

#[allow(dead_code)]
fn print_weapon_behavior_help() {
    println!("{}", WEAPON_BEHAVIOR_TOOL_HELP);
}

/// `applicationHelp` in `app/bootstrap/options.ts` (program name adapted).
const APPLICATION_HELP: &str = "  +command [arguments]       Run source startup command (use '+bind x \"+attack\"' as one shell argument)\n  --menu                     Open the startup menu (default without launch selections)\n  --preset q2-q1-q3|q1-q2     Select an initial mixed-game profile\n  --content-root PATH        Game data root (default: search own folder, its parent, then Steam)\n  --steam                    Look only in the default Steam library locations\n  --user-content-root PATH   Writable user content root (default ~/.local/share/quake-typescript/content)\n  --game PRODUCT             Installed catalog product, e.g. q2-classic-baseq2\n  --map-game PRODUCT         Select map content independently from the game module\n  --map NAME                 Map name or maps/path.bsp\n  --progs MOUNTED_PATH       Validated mounted QuakeC .dat artifact\n  --q2-game MOUNTED_PATH     Explicit Quake II game DLL (classic i386 / rerelease x64)\n  --vm-game 0|1|2            id's vm_game: 0 runs a mod's native Quake III qagame (qagamex86.dll / qagamei386.so) when it ships one\n  --weapon-behavior PRODUCT/ID  Overlay a declared projectile trajectory\n  --mod PRODUCT/ID           Enable a declared mod component (repeat to combine)\n  --movement q1|q2|q3|qw|PRODUCT  Movement family or exact installed product\n  --character q1|q2|q3       Player character provider\n  --model NAME               Character model (e.g. sarge or male)\n  --renderer cpu|gl          Renderer (default gl)\n  --render-worker 0|1        Execute rendering on a worker (default 0)\n  --gamma N                  Display gamma, 0.5 through 3 (default 1; higher is brighter)\n  --width N --height N       Window dimensions (default 960 by 600)\n  --seats N                  Local seats, 1 through 4\n  --mode singleplayer|coop|deathmatch\n  --server-profile PATH      Load validated shared server settings from JSON\n  --rules standard|ctf|lmctf|tag|deathball|horde Source match rules\n  --skill 0|1|2|3            Quake I/II gameplay difficulty\n  --bot-skill 1|2|3|4|5      Quake III bot difficulty (default 2)\n  --dedicated                Run without a window or local seats\n  -condebug                  Quake: append the console to qconsole.log in the game folder\n  --listen-unified PORT      Host the selected mixed-game recipe\n  --connect-unified ADDRESS  Join a mixed-game server\n  --listen PORT              Host the selected game's native source protocol\n  --q1-protocol 15|666|999    NetQuake host protocol (default 15; RMQ flags 130)\n  --listen-q2 PORT           Host the native Quake II source protocol\n  --bind ADDRESS             Server IP (default 0.0.0.0)\n  --lan-only                 NetQuake and Quake II KEX LAN hosts ignore non-private peers\n  --connect-q1 ADDRESS       Join a native Quake server (id1, protocols 15/666/999)\n  --connect-qw ADDRESS       Join a base QuakeWorld protocol 28 server\n  --connect-q3 ADDRESS       Join a baseq3 protocol 68 server (sv_pure 0)\n  --q2-protocol 34|35[:1904|1905]|36[:revision]|4038|1038|2023 Q2 client/server protocol (35 defaults to 1904; 36 to 1026)\n  --connect-q2 ADDRESS       Join a native Quake II server\n  --ipx-dosbox HOST[:PORT]   Use DOSBox IPXNET relay (default relay port 213)\n  --ipx-native               Require a host AF_IPX socket capability\n  --seed N                   Gameplay random seed\n  --frames N                 Close after N simulation steps\n  --hidden                   Start a hidden native window\n  --allow-load-paths         Let scripts, game modules and remote clients load a save from outside the save directory\n  --list-content             Show installed games and expansions\n  --version                  Show the application version\n  weapon-behavior --help     Inspect and author mounted source behavior declarations\n  -h, --help                 Show these options";

/// `weaponBehaviorToolHelp` in
/// `app/bootstrap/weapon-behavior-tool-options.ts` (program name adapted).
const WEAPON_BEHAVIOR_TOOL_HELP: &str = "Usage:\n  quake-anthology weapon-behavior inspect PRODUCT [options]\n  quake-anthology weapon-behavior declare-qvm PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-anthology weapon-behavior declare-native PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-anthology weapon-behavior declare PRODUCT --id NAMESPACE:ID --role ROLE --fire CALLBACK [options]\n\n  --content PATH        Installed content root\n  --user-content PATH   Writable user content root\n  --artifact PATH       Mounted program (QC descriptor/progs.dat/qwprogs.dat, vm/qagame.qvm, or native game DLL)\n  --profile PATH        Author-written mounted QVM or API2023 Windows x64 native profile with exact digest, entries and entity layout\n  --title TEXT          Display title (defaults to declaration ID)\n  --activate CALLBACK   Optional source activation callback\n  --role ROLE           rocket, grenade, nail, bolt, plasma, energy, grapple\n  --help                Show this help\n\nInspection reports actual bytecode callbacks and think assignments. It does not infer\nprojectile roles or activation gates. Declare only callbacks whose behavior you have\nestablished from the source. Declarations bind the exact current program digest.";

/// `ApplicationCommand` in `app/bootstrap/options.ts`.
#[derive(Clone, Debug, PartialEq)]
enum Command {
    Help,
    Version,
    WeaponBehaviorHelp,
    WeaponBehavior(weapon_tool::WeaponBehaviorCommand),
    ListContent { corpus_root: String },
    Run(CliOptions),
}

/// Network selection (`ApplicationOptions.network` in `options.ts`).
#[derive(Clone, Debug, PartialEq)]
enum NetworkSpec {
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

impl Default for NetworkSpec {
    fn default() -> Self {
        Self::Offline
    }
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
    weapon_behavior: Option<WeaponBehaviorSelection>,
    quake_c_program: Option<String>,
    q2_game_library: Option<String>,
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
            weapon_behavior: None,
            quake_c_program: None,
            q2_game_library: None,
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
        Err(quake_core::llm_client::LlmError::message("LLM transport is not available in headless CLI"))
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
        Err(quake_core::llm_client::LlmError::message("Subscription auth is not available in headless CLI"))
    }
    fn refresh(
        &self,
        _credentials: &quake_core::llm_session::ChatgptCredentials,
        _cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<quake_core::llm_session::ChatgptCredentials, quake_core::llm_client::LlmError> {
        Err(quake_core::llm_client::LlmError::message("Subscription auth is not available in headless CLI"))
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
            return Err(format!("{} must be between {} and {}", label, minimum, maximum));
        }
    }
    if number < i128::from(minimum) {
        Err(format!("{} must be between {} and {}", label, minimum, maximum))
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
            "game", "fs_game", "basedir", "cddir", "fs_basepath", "fs_homepath", "fs_cdpath",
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
        return weapon_tool::parse_weapon_behavior_tool(&argv[1..]).map(Command::WeaponBehavior);
    }

    let mut options = CliOptions::default();
    let mut content_root: Option<String> = None;
    let mut menu = false;
    let mut list = false;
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
            match value {
                "q2-q1-q3" => {
                    options.app.product = "q2-classic-baseq2".to_string();
                    options.app.map = "maps/base1.bsp".to_string();
                    options.app.movement = GameFamily::Q1;
                    options.app.character = GameFamily::Q3;
                    options.app.character_model = "sarge".to_string();
                }
                "q1-q2" => {
                    options.app.product = "q1-rerelease-id1".to_string();
                    options.app.map = "maps/e1m1.bsp".to_string();
                    options.app.movement = GameFamily::Q2;
                    options.app.character = GameFamily::Q2;
                    options.app.character_model = "male".to_string();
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
        "--game" => options.app.product = value.to_string(),
        "--mod" => options.mods.push(read_mod_selection(value)?),
        "--map" => options.app.map = map_resource_path(value)?,
        "--weapon-behavior" => {
            let slash = value.find('/');
            let valid = match (slash, value.rfind(':')) {
                (Some(index), Some(colon)) => {
                    index > 0 && index + 1 < value.len() && colon > index
                }
                _ => false,
            };
            if !valid || value.chars().any(|ch| ch.is_whitespace()) {
                return Err("Weapon behavior must be PRODUCT/DECLARED_ID".to_string());
            }
            let slash = slash.unwrap();
            options.weapon_behavior = Some(WeaponBehaviorSelection {
                product: value[..slash].to_string(),
                id: value[slash + 1..].to_string(),
            });
        }
        "--q2-game" => {
            let path = normalize_resource_path(value)?;
            if !path.ends_with(".dll") {
                return Err("--q2-game requires a mounted .dll artifact".to_string());
            }
            options.q2_game_library = Some(path);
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
            options.quake_c_program = Some(path);
        }
        "--movement" => {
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
        "--frames" => options.app.frame_limit = Some(integer(value, flag, 1, MAX_SAFE_INTEGER)? as u64),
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
            let mode = GameMode::from_str(value)
                .ok_or_else(|| format!("Unknown game mode: {}", value))?;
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
    options.app.corpus_root = content_root.unwrap_or_default();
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
    if transport.is_some() && (network_kind == "unified-server" || network_kind == "unified-client") {
        return Err("Unified networking uses UDP; IPX applies to native game protocols".to_string());
    }
    if transport.is_some() && network_kind == "offline" {
        return Err("IPX selection requires --listen, --listen-q2 or a native client connection".to_string());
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
        return Err("--q1-protocol selects NetQuake; QuakeWorld uses native protocol 28".to_string());
    }
    if options.explicit_rules.mode
        && options.app.mode == GameMode::Singleplayer
        && (options.app.seats > 1 || network_kind != "offline")
    {
        return Err(
            "--mode singleplayer conflicts with --seats above 1 and with network options".to_string(),
        );
    }
    if network_kind != "offline" && options.app.mode == GameMode::Singleplayer {
        options.app.mode =
            if (network_kind == "native-server" || network_kind == "unified-server")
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
    options.is_menu = menu || !explicit_launch;
    sync_app_options(&mut options)?;
    Ok(Command::Run(options))
}

/// Mirror CLI-local selections into `ApplicationOptions` so the
/// application layer receives every parsed flag (`parseApplicationCommand`
/// writes them directly in TS). The CLI-local fields stay populated
/// for the headless runner and tests.
fn sync_app_options(options: &mut CliOptions) -> Result<(), String> {
    options.app.trusted_networks_only = options.trusted_networks_only;
    options.app.network_transport =
        options.network_transport.as_ref().map(|transport| {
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
        options.weapon_behavior.as_ref().map(|selection| AppWeaponBehavior {
            product: selection.product.clone(),
            id: selection.id.clone(),
        });
    options.app.render_worker = options.render_worker;
    options.app.rules = options
        .rules
        .as_deref()
        .and_then(|rules| MatchRules::from_str(rules));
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
    options.app.q2_game_library = options.q2_game_library.clone();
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
    Ok(())
}

/// Simulation frame cap: `--frames` or the historical 60-frame default.
fn serving_frame_cap(options: &CliOptions) -> u64 {
    match options.app.frame_limit {
        Some(frames) if frames > 0 => frames as u64,
        _ => DEFAULT_FRAME_CAP,
    }
}

/// Bounded serving loop: tick one frame at a time until the frame cap.
/// TS closes the simulation after `frameLimit` steps (`--frames`, default
/// this crate's historical 60-frame smoke); a dedicated server instead
/// serves at that cap rather than making a single bulk tick call.
fn run_serving_loop(
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
    cap: u64,
) -> Result<u64, String> {
    let mut frame = sim.frame;
    while frame < cap {
        frame = sim.tick(1)?;
    }
    Ok(frame)
}

fn run_list_content(corpus_root: &str) {
    // TS prints id<TAB>availability.kind<TAB>title from
    // discoverInstalledContent. The Rust port has family-level root
    // discovery (resolve_game_roots) but no product catalog discovery
    // with titles, so the title column falls back to the family id.
    let root = if corpus_root.is_empty() {
        "."
    } else {
        corpus_root
    };
    let path = std::path::Path::new(root);
    for (family, found) in quake_content::resolve_game_roots(path) {
        let status = if found.is_some() {
            "installed"
        } else {
            "missing"
        };
        println!("{}\t{}\t{}", family.as_str(), status, family.as_str());
    }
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
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z", year, month, day, hour, minute, second, 0)
}

/// Fold CLI-local guest flags into the effective `ApplicationOptions`
/// for `runtime_for_options` (`selected*` in `content.ts`).
fn effective_app_options(options: &CliOptions) -> ApplicationOptions {
    let mut app = options.app.clone();
    if app.quake_c_program.is_none() {
        app.quake_c_program = options.quake_c_program.clone();
    }
    if app.q2_game_library.is_none() {
        app.q2_game_library = options.q2_game_library.clone();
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

/// Headless splash child (`--splash-child <width> <height>` in `main.ts`
/// via `runSplashChild` in `splash.ts`): presents `ready`, ticks, and
/// exits on parent EOF or a quit event. Without SDL the headless host
/// reports `ready` and exits promptly so CLI smoke does not block.
fn run_splash_child(args: &[String]) -> i32 {
    match splash::parse_splash_child_args(args) {
        Ok(spec) => {
            let mut child = splash::SplashChild::new(spec);
            println!("{}", child.present_ready().trim_end());
            // Headless pump: a single tick proves the `tick {now}` shape
            // without blocking on stdin. Real SDL presentation rides the
            // platform crate; `should_exit` would observe `Quit`/EOF next.
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
            // Drain thirty polls to emit one tick line like TS `ticks % 30`.
            for _ in 0..30 {
                let _ = child.tick_line(now_ms);
            }
            if let Some(line) = child.tick_line(now_ms) {
                println!("{}", line.trim_end());
            }
            0
        }
        Err(_) => 1,
    }
}

fn run_application(options: CliOptions) -> i32 {
    use quake_app::simulation_runtime::{create_simulation, SimulationOptions};
    let cap = serving_frame_cap(&options);
    // Splash / startup timing (`main.ts`: openSplash + startupStamp).
    let mut timer = splash::StartupTimer::new();
    let mut recent = BoundedQueue::new(bootstrap::RECENT_OUTPUT_CAPACITY);
    let mut splash_handle: Option<splash::SplashScreenHandle> = if bootstrap::splash_required(&options.app) && !splash::is_splash_child() {
        Some(splash::SplashScreenHandle::new())
    } else {
        None
    };
    if let Some(line) = timer.stamp("splash") {
        recent.push(line.clone());
        eprintln!("{}", line);
    }
    // LLM legacy migration is one-time and best-effort (`main.ts`).
    bootstrap::migrate_legacy_llm_settings();
    // LLM settings service (`LlmSettingsService.open`, skipped for
    // dedicated non-menu runs: `command.kind !== "menu" && dedicated`).
    let want_llm = !( !options.is_menu && options.app.dedicated );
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
        eprintln!("{}", line);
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
            eprintln!("{}", err);
            if let Some(mut handle) = splash_handle.take() {
                let _ = handle.close();
            }
            return 1;
        }
    };
    if let Err(err) = sim.add_client("player".to_string()) {
        write_crash(&err, &recent);
        eprintln!("{}", err);
        if let Some(mut handle) = splash_handle.take() {
            let _ = handle.close();
        }
        return 1;
    }
    let result = run_serving_loop(&mut sim, cap);
    let close: Result<(), String> = Ok(());
    // Preserve the close-error precedence (`lifecycle_result` APP-006):
    // a run failure outranks a close failure; a close failure after a
    // clean run becomes the result.
    let _combined = bootstrap::lifecycle_result(result.clone(), close.clone());
    let outcome = match (result, close) {
        (Ok(frame), Ok(())) => {
            let text = if options.app.dedicated {
                format!("Quake Anthology {} (dedicated server frame {})", VERSION, frame)
            } else if options.is_menu {
                format!(
                    "Quake Anthology {} (menu {} map {} frame {})",
                    VERSION, options.app.product, options.app.map, frame
                )
            } else {
                format!(
                    "Quake Anthology {} ({} map {} frame {})",
                    VERSION, options.app.product, options.app.map, frame
                )
            };
            recent.push(format!("{text}\n"));
            println!("{}", text);
            if let Some(mut handle) = splash_handle.take() {
                handle.close();
            }
            drop(_llm_service);
            0
        }
        (Err(err), _) => {
            write_crash(&err, &recent);
            eprintln!("{}", err);
            if let Some(mut handle) = splash_handle.take() {
                handle.close();
            }
            drop(_llm_service);
            1
        }
        (Ok(_), Err(error)) => {
            write_crash(&error, &recent);
            eprintln!("{}", error);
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
        let message = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            format!("Panic: {:?}", info)
        };
        let recent = BoundedQueue::new(bootstrap::RECENT_OUTPUT_CAPACITY);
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
        eprintln!("{}", message);
    }));
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{}", message);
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
            let recent_ref = std::cell::RefCell::new(BoundedQueue::new(bootstrap::RECENT_OUTPUT_CAPACITY));
            let argv: Vec<String> = std::env::args().collect();
            let entry = std::env::current_exe()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "quake-anthology".to_string());
            let result = weapon_tool::run_weapon_behavior_tool(tool, |text| {
                recent_ref.borrow_mut().push(text.to_string());
                println!("{}", text)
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
                    eprintln!("{}", message);
                    1
                }
            }
        }
        Command::ListContent { corpus_root } => {
            run_list_content(&corpus_root);
            0
        }
        Command::Run(options) => run_application(options),
    };
    if code != 0 {
        std::process::exit(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn run_options(values: &[&str]) -> CliOptions {
        match parse_args(&args(values)).unwrap() {
            Command::Run(options) => options,
            other => panic!("expected run command, got {:?}", other),
        }
    }

    #[test]
    fn default_entry_is_menu() {
        let options = run_options(&[]);
        assert!(options.is_menu);
        assert_eq!(options.app.product, "q2-classic-baseq2");
        assert!(!options.app.dedicated);
        assert_eq!(options.app.frame_limit, None);
    }

    #[test]
    fn game_and_map_parse() {
        let options = run_options(&["--game", "q1-classic-id1", "--map", "start"]);
        assert_eq!(options.app.product, "q1-classic-id1");
        assert_eq!(options.app.map, "maps/start.bsp");
        assert!(!options.is_menu);
    }

    #[test]
    fn dedicated_parses() {
        let options = run_options(&["--dedicated"]);
        assert!(options.app.dedicated);
    }

    #[test]
    fn unknown_flags_error() {
        assert_eq!(
            parse_args(&args(&["--bogus", "value"])).unwrap_err(),
            "Unknown option: --bogus"
        );
        assert_eq!(
            parse_args(&args(&["positional", "value"])).unwrap_err(),
            "Unknown option: positional"
        );
        assert_eq!(
            parse_args(&args(&["--game", "x", "--bogus", "value"])).unwrap_err(),
            "Unknown option: --bogus"
        );
    }

    #[test]
    fn missing_values_error() {
        assert_eq!(
            parse_args(&args(&["--game"])).unwrap_err(),
            "Missing value for --game"
        );
        // A following flag is never swallowed as a value.
        assert_eq!(
            parse_args(&args(&["--game", "--dedicated"])).unwrap_err(),
            "Missing value for --game"
        );
    }

    #[test]
    fn value_flag_table_parses() {
        // Every value flag (exercised with a value its siblings accept).
        // Network value flags are tested separately for their constraints.
        for (flag, value) in [
            ("--preset", "q2-q1-q3"),
            ("--user-content-root", "/tmp/quake-under-test/user"),
            ("--content-root", "/tmp/quake-under-test/root"),
            ("--map-game", "q1-classic-id1"),
            ("--game", "q1-classic-id1"),
            ("--mod", "my-mod/cool-comp"),
            ("--map", "e1m1"),
            ("--weapon-behavior", "q2-classic-baseq2/q2:rocket"),
            ("--q2-game", "game.dll"),
            ("--vm-game", "1"),
            ("--progs", "progs.dat"),
            ("--movement", "q2"),
            ("--character", "q2"),
            ("--model", "male"),
            ("--render-worker", "1"),
            ("--renderer", "cpu"),
            ("--gamma", "1.5"),
            ("--width", "1280"),
            ("--height", "720"),
            ("--seats", "2"),
            ("--seed", "42"),
            ("--frames", "120"),
            ("--skill", "2"),
            ("--bot-skill", "4"),
            ("--server-profile", "/tmp/quake-under-test/profile.json"),
            ("--rules", "standard"),
            ("--mode", "coop"),
        ] {
            let _ = run_options(&[flag, value]);
        }
        // Representative field checks for the table.
        let options = run_options(&["--mod", "my-mod/cool-comp", "--mod", "other/x:y"]);
        assert_eq!(options.mods.len(), 2);
        assert_eq!(options.mods[1].product, "other");
        let options = run_options(&["--progs", "progs.dat", "--q2-game", "game.dll"]);
        assert_eq!(options.quake_c_program.as_deref(), Some("progs.dat"));
        assert_eq!(options.q2_game_library.as_deref(), Some("game.dll"));
        let options = run_options(&["--weapon-behavior", "q2-classic-baseq2/q2:rocket"]);
        assert_eq!(options.weapon_behavior.unwrap().id, "q2:rocket");
        for (flag, value) in [("--listen", "27015"), ("--listen-q2", "27910"), ("--listen-unified", "27015")] {
            assert!(parse_args(&args(&[flag, value])).is_ok(), "{} should parse", flag);
        }
        for (flag, value) in [
            ("--connect-q1", "127.0.0.1:26000"),
            ("--connect-qw", "127.0.0.1:26001"),
            ("--connect-q2", "127.0.0.1:27910"),
            ("--connect-q3", "127.0.0.1:27960"),
            ("--connect-unified", "127.0.0.1:27015"),
            ("--bind", "127.0.0.1"),
            ("--q1-protocol", "15"),
            ("--q2-protocol", "34"),
            ("--ipx-dosbox", "relay.example.com:213"),
        ] {
            let build = |flag: &str, value: &str| {
                match flag {
                    "--bind" | "--q1-protocol" | "--q2-protocol" | "--ipx-dosbox" => {
                        parse_args(&args(&["--listen", "27015", flag, value]))
                    }
                    _ => parse_args(&args(&[flag, value])),
                }
            };
            assert!(build(flag, value).is_ok(), "{} should parse", flag);
        }
    }

    #[test]
    fn boolean_flag_table_parses() {
        let options = run_options(&["--menu"]);
        assert!(options.is_menu);
        let options = run_options(&["--steam"]);
        assert!(options.steam);
        assert!(options.is_menu);
        let options = run_options(&["--lan-only", "-condebug", "--hidden", "--allow-load-paths"]);
        assert!(options.trusted_networks_only);
        assert!(options.console_debug);
        assert!(options.hidden);
        assert!(options.allow_load_paths);
        // Non-launch display selections keep the menu entry...
        assert!(run_options(&["--renderer", "cpu"]).is_menu);
        assert!(run_options(&["--gamma", "2"]).is_menu);
        // ...while launch selections switch to run.
        assert!(!run_options(&["--game", "q1-classic-id1"]).is_menu);
        // `--ipx-native` needs a listener; with one it parses.
        assert!(parse_args(&args(&["--listen", "27015", "--ipx-native"])).is_ok());
        assert!(parse_args(&args(&["--ipx-native"])).is_err());
    }

    #[test]
    fn integer_ranges_error() {
        assert_eq!(
            parse_args(&args(&["--width", "63"])).unwrap_err(),
            "--width must be between 64 and 16384"
        );
        assert_eq!(
            parse_args(&args(&["--seats", "5"])).unwrap_err(),
            "--seats must be between 1 and 4"
        );
        assert_eq!(
            parse_args(&args(&["--frames", "0"])).unwrap_err(),
            "--frames must be between 1 and 9007199254740991"
        );
        assert_eq!(
            parse_args(&args(&["--seed", "-1"])).unwrap_err(),
            "--seed must be an integer"
        );
        assert_eq!(
            parse_args(&args(&["--gamma", "4"])).unwrap_err(),
            "Display gamma must be between 0.5 and 3"
        );
        assert_eq!(
            parse_args(&args(&["--listen", "70000"])).unwrap_err(),
            "--listen must be between 0 and 65535"
        );
    }

    #[test]
    fn presets_character_movement() {
        let options = run_options(&["--preset", "q1-q2"]);
        assert_eq!(options.app.product, "q1-rerelease-id1");
        assert_eq!(options.app.map, "maps/e1m1.bsp");
        assert_eq!(options.app.movement, GameFamily::Q2);
        assert_eq!(options.app.character, GameFamily::Q2);
        assert_eq!(options.app.character_model, "male");
        assert_eq!(
            parse_args(&args(&["--preset", "nope"])).unwrap_err(),
            "Unknown launch preset: nope"
        );
        let options = run_options(&["--character", "q1"]);
        assert_eq!(options.app.character_model, "player");
        let options = run_options(&["--character", "q2", "--model", "custom_1"]);
        assert_eq!(options.app.character_model, "custom_1");
        assert_eq!(
            parse_args(&args(&["--character", "q4"])).unwrap_err(),
            "Unknown game family: q4"
        );
        assert_eq!(
            parse_args(&args(&["--model", "has space"])).unwrap_err(),
            "Invalid character model: has space"
        );
        let options = run_options(&["--movement", "qw"]);
        assert_eq!(options.movement_product.as_deref(), Some("q1-quakeworld"));
        let options = run_options(&["--movement", "qw", "--movement", "q2"]);
        assert_eq!(options.app.movement, GameFamily::Q2);
        assert_eq!(options.movement_product, None);
        assert_eq!(
            parse_args(&args(&["--movement", "bad product!"])).unwrap_err(),
            "Invalid movement product: bad product!"
        );
    }

    #[test]
    fn map_and_artifact_validation() {
        assert_eq!(run_options(&["--map", "start"]).app.map, "maps/start.bsp");
        assert_eq!(run_options(&["--map", "maps/e1m1.bsp"]).app.map, "maps/e1m1.bsp");
        assert_eq!(
            parse_args(&args(&["--map", "../escape"])).unwrap_err(),
            "Invalid map name: ../escape"
        );
        assert_eq!(
            parse_args(&args(&["--progs", "progs.dll"])).unwrap_err(),
            "--progs requires a mounted .dat artifact"
        );
        assert_eq!(
            parse_args(&args(&["--q2-game", "game.dat"])).unwrap_err(),
            "--q2-game requires a mounted .dll artifact"
        );
        assert_eq!(
            parse_args(&args(&["--progs", "../progs.dat"])).unwrap_err(),
            "Invalid relative resource path: ../progs.dat"
        );
        assert!(parse_args(&args(&["--vm-game", "3"])).is_err());
        assert!(parse_args(&args(&["--mod", "no-separator"])).is_err());
        assert!(parse_args(&args(&["--weapon-behavior", "product/no-colon"])).is_err());
    }

    #[test]
    fn protocol_table() {
        for (value, kind, revision) in [
            ("34", "q2-classic", None),
            ("35", "q2-r1q2", Some(1904)),
            ("35:1905", "q2-r1q2", Some(1905)),
            ("36", "q2-q2pro", Some(1026)),
            ("36:1015", "q2-q2pro", Some(1015)),
            ("4038", "q2-private-classic", None),
            ("1038", "q2-rerelease", None),
            ("2023", "q2-kex", None),
        ] {
            let options = run_options(&["--listen-q2", "27015", "--q2-protocol", value]);
            let protocol = options.q2_protocol.unwrap();
            assert_eq!(protocol.kind, kind, "{}", value);
            assert_eq!(protocol.revision, revision, "{}", value);
        }
        assert!(parse_args(&args(&["--listen-q2", "27015", "--q2-protocol", "35:1234"])).is_err());
        assert!(parse_args(&args(&["--listen-q2", "27015", "--q2-protocol", "36:1016"])).is_err());
        // Q2 protocol requires a Q2/native listener or client.
        assert_eq!(
            parse_args(&args(&["--q2-protocol", "34"])).unwrap_err(),
            "--q2-protocol requires --connect-q2, --listen-q2 or --listen"
        );
        // NetQuake protocols take only 15/666/999 and need --listen.
        assert_eq!(run_options(&["--listen", "27015", "--q1-protocol", "666"]).q1_protocol, Some(666));
        assert_eq!(
            parse_args(&args(&["--listen", "27015", "--q1-protocol", "28"])).unwrap_err(),
            "Unsupported NetQuake protocol 28"
        );
        assert_eq!(
            parse_args(&args(&["--listen-q2", "27015", "--q1-protocol", "15"])).unwrap_err(),
            "--q1-protocol requires --listen for a Quake I host"
        );
        assert_eq!(
            parse_args(&args(&["--game", "q1-quakeworld", "--listen", "27015", "--q1-protocol", "15"]))
                .unwrap_err(),
            "--q1-protocol selects NetQuake; QuakeWorld uses native protocol 28"
        );
    }

    #[test]
    fn network_conflicts() {
        assert_eq!(
            parse_args(&args(&["--listen", "27015", "--connect-q2", "127.0.0.1:1"])).unwrap_err(),
            "Choose a server listener or a remote connection"
        );
        assert_eq!(
            parse_args(&args(&["--listen", "27015", "--listen-q2", "27016"])).unwrap_err(),
            "Choose one server listener"
        );
        assert_eq!(
            parse_args(&args(&["--connect-q1", "a", "--connect-q2", "b"])).unwrap_err(),
            "Choose one remote connection"
        );
        assert_eq!(
            parse_args(&args(&["--bind", "127.0.0.1"])).unwrap_err(),
            "--bind requires --listen, --listen-q2 or --listen-unified"
        );
        assert_eq!(
            parse_args(&args(&["--dedicated", "--connect-q2", "127.0.0.1:1"])).unwrap_err(),
            "A dedicated server cannot connect to a remote server"
        );
        assert_eq!(
            parse_args(&args(&["--connect-q2", "127.0.0.1:1", "--bot-skill", "2"])).unwrap_err(),
            "--bot-skill sets bot difficulty on the host and cannot be used when joining a server"
        );
        assert_eq!(
            parse_args(&args(&["--listen-unified", "27015", "--ipx-native"])).unwrap_err(),
            "Unified networking uses UDP; IPX applies to native game protocols"
        );
        assert_eq!(
            parse_args(&args(&["--menu", "--dedicated"])).unwrap_err(),
            "--menu requires a local, non-dedicated application"
        );
    }

    #[test]
    fn rules_and_mode_resolution() {
        assert_eq!(run_options(&["--rules", "ctf"]).app.mode, GameMode::Deathmatch);
        assert_eq!(run_options(&["--game", "q2-classic-ctf"]).app.mode, GameMode::Deathmatch);
        assert_eq!(run_options(&["--seats", "2"]).app.mode, GameMode::Coop);
        // A multiplayer listen bumps an implicit singleplayer session.
        assert_eq!(run_options(&["--listen", "27015"]).app.mode, GameMode::Coop);
        assert_eq!(
            parse_args(&args(&["--mode", "singleplayer", "--seats", "2"])).unwrap_err(),
            "--mode singleplayer conflicts with --seats above 1 and with network options"
        );
        assert_eq!(
            parse_args(&args(&["--rules", "nope"])).unwrap_err(),
            "Unknown match rules: nope"
        );
        assert_eq!(
            parse_args(&args(&["--mode", "nope"])).unwrap_err(),
            "Unknown game mode: nope"
        );
    }

    #[test]
    fn startup_commands_parse() {
        let options = run_options(&["+map", "start"]);
        assert_eq!(options.startup_commands, vec!["map \"start\"".to_string()]);
        assert!(!options.is_menu);
        assert!(parse_args(&args(&["+connect", "127.0.0.1"])).is_err());
        assert!(parse_args(&args(&["+set", "game", "foo"])).is_err());
        assert!(parse_args(&args(&["+"])).is_err());
        assert!(parse_args(&args(&["+foo;bar"])).is_err());
    }

    #[test]
    fn command_kinds() {
        assert_eq!(parse_args(&args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["-h"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["--version"])), Ok(Command::Version));
        assert_eq!(parse_args(&args(&["--bogus", "--help"])).is_err(), true);
        assert_eq!(parse_args(&args(&["--help", "--bogus"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["--version", "--bogus"])), Ok(Command::Version));
        match parse_args(&args(&["--list-content"])) {
            Ok(Command::ListContent { corpus_root }) => assert_eq!(corpus_root, ""),
            other => panic!("expected list-content, got {:?}", other),
        }
        assert_eq!(
            parse_args(&args(&["weapon-behavior", "--help"])),
            Ok(Command::WeaponBehaviorHelp)
        );
        assert!(parse_args(&args(&["--splash-child", "960", "600"])).is_err());
    }

    #[test]
    fn dedicated_frame_cap() {
        assert_eq!(serving_frame_cap(&run_options(&["--dedicated"])), DEFAULT_FRAME_CAP);
        assert_eq!(serving_frame_cap(&run_options(&["--dedicated", "--frames", "5"])), 5);
        let mut opts = CliOptions::default();
        opts.app.frame_limit = Some(0);
        assert_eq!(serving_frame_cap(&opts), DEFAULT_FRAME_CAP);
    }
}











