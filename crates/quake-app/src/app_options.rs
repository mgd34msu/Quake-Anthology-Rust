// SPDX-License-Identifier: GPL-2.0-or-later
//! Application option kernels.
//! Port of `app/bootstrap/options.ts` (`ApplicationOptions`,
//! `parseApplicationCommand`, `applicationHelp`, `mapResourcePath`,
//! `liveQ2Protocol`) plus `validateFieldOfView` from
//! `app/bootstrap/shared-setting-cvars.ts`, the `+command`
//! helpers from `app/bootstrap/startup-commands.ts`,
//! `parseWeaponBehaviorTool` from
//! `app/bootstrap/weapon-behavior-tool-options.ts`, and the
//! default content-root search from `content/roots.ts`
//! (`resolveDefaultContentRoot`, `contentRootCandidates`,
//! `steamCommonDirectories`) that `parseApplicationCommand`
//! applies when no `--content-root` is given.

use std::collections::HashMap;
use std::path::Path;

use quake_contracts::common::CommandDialect;
use quake_contracts::content::GameFamily;
use quake_contracts::mods::{read_mod_selection, ModSelection};
use quake_contracts::weapon_behaviors::ProjectileRole;
use quake_core::command_text::{
    ascii_fold, command_separator_offset, tokenize_command, CommandTextMode,
};
use quake_network::q1_discovery::{default_net_quake_profile, Q1Protocol};

/// `validateFieldOfView` in `app/bootstrap/shared-setting-cvars.ts`.
pub fn validate_field_of_view(text: &str) -> Option<String> {
    let numeric = !text.is_empty()
        && text.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '+' || c == '-');
    let invalid = || Some("Field of view must be between 60 and 160 degrees".to_owned());
    if !numeric {
        return invalid();
    }
    let Ok(value) = text.parse::<f64>() else {
        return invalid();
    };
    if !value.is_finite() || !(60.0..=160.0).contains(&value) {
        invalid()
    } else {
        None
    }
}

fn integer(value: &str, label: &str, minimum: i64, maximum: i64) -> Result<i64, String> {
    if value.is_empty() || !value.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("{label} must be an integer"));
    }
    // TS converts with `Number(value)` and rejects non-safe integers
    // with the range error; an `i64` overflow is out of range for
    // every bound this parser uses, so it takes the same branch.
    let number: i64 = match value.parse() {
        Ok(number) => number,
        Err(_) => return Err(format!("{label} must be between {minimum} and {maximum}")),
    };
    if number < minimum || number > maximum {
        return Err(format!("{label} must be between {minimum} and {maximum}"));
    }
    Ok(number)
}

fn family(value: &str) -> Result<GameFamily, String> {
    GameFamily::from_str(value).ok_or_else(|| format!("Unknown game family: {value}"))
}

/// `mapResourcePath` in `app/bootstrap/options.ts`.
pub fn map_resource_path(name: &str) -> Result<String, String> {
    let normalized = name.replace('\\', "/");
    // TS regex `^(?:maps\/)?[a-zA-Z0-9_/-]+(?:\.bsp)?$`: the optional
    // prefix uses only run characters, so validity is a non-empty run
    // plus an optional `.bsp` suffix (`maps/` and `maps/.bsp` pass).
    let core = normalized.strip_suffix(".bsp").unwrap_or(&normalized);
    let valid = !core.is_empty()
        && core
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-'))
        && !normalized.split('/').any(|part| part == "..");
    if !valid {
        return Err(format!("Invalid map name: {name}"));
    }
    let prefixed = if normalized.starts_with("maps/") {
        normalized.clone()
    } else {
        format!("maps/{normalized}")
    };
    Ok(if prefixed.ends_with(".bsp") {
        prefixed
    } else {
        format!("{prefixed}.bsp")
    })
}

/// `ContentRootSearch` in `content/roots.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentRootSearch {
    /// Directory of the executable (or working directory when run
    /// from source).
    pub own_directory: Option<String>,
    pub home_directory: Option<String>,
}

fn search_home_directory(search: &ContentRootSearch) -> String {
    search
        .home_directory
        .clone()
        .unwrap_or_else(|| quake_content::user_data::home_directory().unwrap_or_default())
}

/// `ownDirectory` in `content/roots.ts`: the working directory when
/// run from source (compiled hosts pass their executable directory
/// through [`ContentRootSearch::own_directory`]).
fn own_directory(search: &ContentRootSearch) -> String {
    let raw = search.own_directory.clone().unwrap_or_else(|| {
        std::env::current_dir()
            .map(|cwd| cwd.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_string())
    });
    quake_content::catalog_index::resolve_path(&raw)
}

/// `steamRootDirectories` in `content/roots.ts`.
fn steam_root_directories(home: &str) -> Vec<String> {
    [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ]
    .iter()
    .map(|suffix| {
        quake_content::catalog_index::resolve_path(
            &Path::new(home).join(suffix).to_string_lossy(),
        )
    })
    .collect()
}

/// `steamAppsDirectories` in `content/roots.ts`: every Steam
/// library's `steamapps` directory, main roots first, then extra
/// libraries from each root's `libraryfolders.vdf`.
fn steam_apps_directories(home: &str) -> Vec<String> {
    let mut apps: Vec<String> = Vec::new();
    let add = |candidate: String, apps: &mut Vec<String>| {
        if !apps.contains(&candidate) {
            apps.push(candidate);
        }
    };
    for steam_root in steam_root_directories(home) {
        let root_apps =
            quake_content::catalog_index::resolve_path(&format!("{steam_root}/steamapps"));
        add(root_apps.clone(), &mut apps);
        if let Ok(vdf) = std::fs::read_to_string(format!("{root_apps}/libraryfolders.vdf")) {
            for library in quake_content::user_data::vdf_paths(&vdf) {
                let candidate =
                    quake_content::catalog_index::resolve_path(&format!("{library}/steamapps"));
                add(candidate, &mut apps);
            }
        }
    }
    apps
}

/// `steamCommonDirectories` in `content/roots.ts`: default Steam
/// `steamapps/common` directories, including extra libraries.
pub fn steam_common_directories(home: &str) -> Vec<String> {
    steam_apps_directories(home)
        .into_iter()
        .map(|apps| quake_content::catalog_index::resolve_path(&format!("{apps}/common")))
        .filter(|path| Path::new(path).is_dir())
        .collect()
}

/// Search order: own folder, the folder above it, then default Steam
/// libraries (`contentRootCandidates` in `content/roots.ts`).
pub fn content_root_candidates(search: &ContentRootSearch, steam_only: bool) -> Vec<String> {
    let steam = steam_common_directories(&search_home_directory(search));
    if steam_only {
        return steam;
    }
    let own = own_directory(search);
    let parent = Path::new(&own)
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_else(|| own.clone());
    let mut candidates: Vec<String> = Vec::new();
    for candidate in [own, parent].into_iter().chain(steam) {
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// First candidate holding a game anchor; searching stops there
/// (`resolveDefaultContentRoot` in `content/roots.ts`).
pub fn resolve_default_content_root(search: &ContentRootSearch, steam_only: bool) -> String {
    let candidates = content_root_candidates(search, steam_only);
    for candidate in &candidates {
        if quake_content::has_game_anchor(Path::new(candidate)) {
            return candidate.clone();
        }
    }
    match candidates.into_iter().next() {
        Some(first) => first,
        None => quake_content::catalog_index::resolve_path(
            &Path::new(&search_home_directory(search))
                .join(".local/share/Steam/steamapps/common")
                .to_string_lossy(),
        ),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationRenderer {
    Cpu,
    Gl,
}

impl ApplicationRenderer {
    pub fn as_str(self) -> &'static str {
        match self {
            ApplicationRenderer::Cpu => "cpu",
            ApplicationRenderer::Gl => "gl",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "cpu" => Some(ApplicationRenderer::Cpu),
            "gl" => Some(ApplicationRenderer::Gl),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererSelection {
    Default,
    Explicit,
}

impl RendererSelection {
    pub fn as_str(self) -> &'static str {
        match self {
            RendererSelection::Default => "default",
            RendererSelection::Explicit => "explicit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

impl GameMode {
    pub fn as_str(self) -> &'static str {
        match self {
            GameMode::Singleplayer => "singleplayer",
            GameMode::Coop => "coop",
            GameMode::Deathmatch => "deathmatch",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "singleplayer" => Some(GameMode::Singleplayer),
            "coop" => Some(GameMode::Coop),
            "deathmatch" => Some(GameMode::Deathmatch),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchRules {
    Standard,
    Ctf,
    Lmctf,
    Tag,
    Deathball,
    Horde,
}

impl MatchRules {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchRules::Standard => "standard",
            MatchRules::Ctf => "ctf",
            MatchRules::Lmctf => "lmctf",
            MatchRules::Tag => "tag",
            MatchRules::Deathball => "deathball",
            MatchRules::Horde => "horde",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "standard" => Some(MatchRules::Standard),
            "ctf" => Some(MatchRules::Ctf),
            "lmctf" => Some(MatchRules::Lmctf),
            "tag" => Some(MatchRules::Tag),
            "deathball" => Some(MatchRules::Deathball),
            "horde" => Some(MatchRules::Horde),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkTransport {
    IpxNative,
    IpxDosbox { relay: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkConfig {
    Offline,
    NativeServer { host: String, port: i64 },
    Q2Server { host: String, port: i64 },
    UnifiedServer { host: String, port: i64 },
    Q1Client { remote: String },
    QwClient { remote: String },
    Q2Client { remote: String },
    Q3Client { remote: String },
    UnifiedClient { remote: String },
}

impl NetworkConfig {
    pub fn is_offline(&self) -> bool {
        matches!(self, NetworkConfig::Offline)
    }
    pub fn is_client(&self) -> bool {
        matches!(
            self,
            NetworkConfig::Q1Client { .. }
                | NetworkConfig::QwClient { .. }
                | NetworkConfig::Q2Client { .. }
                | NetworkConfig::Q3Client { .. }
                | NetworkConfig::UnifiedClient { .. }
        )
    }
    pub fn is_server(&self) -> bool {
        matches!(
            self,
            NetworkConfig::NativeServer { .. }
                | NetworkConfig::Q2Server { .. }
                | NetworkConfig::UnifiedServer { .. }
        )
    }
    pub fn kind_str(&self) -> &'static str {
        match self {
            NetworkConfig::Offline => "offline",
            NetworkConfig::NativeServer { .. } => "native-server",
            NetworkConfig::Q2Server { .. } => "q2-server",
            NetworkConfig::UnifiedServer { .. } => "unified-server",
            NetworkConfig::Q1Client { .. } => "q1-client",
            NetworkConfig::QwClient { .. } => "qw-client",
            NetworkConfig::Q2Client { .. } => "q2-client",
            NetworkConfig::Q3Client { .. } => "q3-client",
            NetworkConfig::UnifiedClient { .. } => "unified-client",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q2Protocol {
    Classic { version: i64 },
    R1Q2 { version: i64, revision: i64 },
    PrivateClassic { version: i64 },
    Kex { version: i64 },
    Rerelease { version: i64 },
    Q2Pro { version: i64, revision: i64 },
}

impl Q2Protocol {
    pub fn kind_str(&self) -> &'static str {
        match self {
            Q2Protocol::Classic { .. } => "q2-classic",
            Q2Protocol::R1Q2 { .. } => "q2-r1q2",
            Q2Protocol::PrivateClassic { .. } => "q2-private-classic",
            Q2Protocol::Kex { .. } => "q2-kex",
            Q2Protocol::Rerelease { .. } => "q2-rerelease",
            Q2Protocol::Q2Pro { .. } => "q2-q2pro",
        }
    }
    pub fn version(&self) -> i64 {
        match *self {
            Q2Protocol::Classic { version }
            | Q2Protocol::R1Q2 { version, .. }
            | Q2Protocol::PrivateClassic { version }
            | Q2Protocol::Kex { version }
            | Q2Protocol::Rerelease { version }
            | Q2Protocol::Q2Pro { version, .. } => version,
        }
    }
    pub fn revision(&self) -> Option<i64> {
        match *self {
            Q2Protocol::R1Q2 { revision, .. } => Some(revision),
            Q2Protocol::Q2Pro { revision, .. } => Some(revision),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExplicitRules {
    pub skill: bool,
    pub mode: bool,
    pub capacity: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayOverrides {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub gamma: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehavior {
    pub product: String,
    pub id: String,
}

/// Application render/request options (`ApplicationOptions` in
/// `app/bootstrap/options.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationOptions {
    pub trusted_networks_only: bool,
    pub network_transport: Option<NetworkTransport>,
    pub q3_map_launch: Option<String>,
    pub q3_product: Option<String>,
    pub authored_campaign_start: bool,
    pub startup_commands: Vec<String>,
    pub explicit_rules: ExplicitRules,
    pub team_arena_skirmish: Option<String>,
    pub remote_content: Option<String>,
    pub q1_protocol: Option<Q1Protocol>,
    pub q2_protocol: Option<Q2Protocol>,
    pub server_profile: Option<String>,
    pub server_profile_path: Option<String>,
    pub corpus_root: String,
    pub user_content_root: Option<String>,
    pub native_config_root: Option<String>,
    pub addon_content_roots: Vec<String>,
    pub product: String,
    pub map_product: Option<String>,
    pub map: String,
    pub quake_c_program: Option<String>,
    pub q2_game_library: Option<String>,
    pub vm_game: Option<u8>,
    pub weapon_behavior: Option<WeaponBehavior>,
    pub mods: Vec<ModSelection>,
    pub movement: GameFamily,
    pub movement_product: Option<String>,
    pub character: GameFamily,
    pub character_model: String,
    pub character_skin: Option<String>,
    pub character_top_color: Option<i64>,
    pub character_bottom_color: Option<i64>,
    pub renderer: ApplicationRenderer,
    pub render_worker: Option<bool>,
    pub renderer_selection: RendererSelection,
    pub gamma: f64,
    pub display_overrides: DisplayOverrides,
    pub dedicated: bool,
    pub console_debug: bool,
    pub width: i64,
    pub height: i64,
    pub seats: i64,
    pub skill: u8,
    pub bot_skill: Option<u8>,
    pub mode: GameMode,
    pub rules: Option<MatchRules>,
    pub seed: u64,
    pub frame_limit: Option<u64>,
    pub hidden: bool,
    pub allow_load_paths: bool,
    pub network: NetworkConfig,
}

impl Default for ApplicationOptions {
    fn default() -> Self {
        Self {
            trusted_networks_only: false,
            network_transport: None,
            q3_map_launch: None,
            q3_product: None,
            authored_campaign_start: false,
            startup_commands: Vec::new(),
            explicit_rules: ExplicitRules::default(),
            team_arena_skirmish: None,
            remote_content: None,
            q1_protocol: None,
            q2_protocol: None,
            server_profile: None,
            server_profile_path: None,
            corpus_root: String::new(),
            user_content_root: None,
            native_config_root: None,
            addon_content_roots: Vec::new(),
            product: "q2-classic-baseq2".to_owned(),
            map_product: None,
            map: "maps/base1.bsp".to_owned(),
            quake_c_program: None,
            q2_game_library: None,
            vm_game: None,
            weapon_behavior: None,
            mods: Vec::new(),
            movement: GameFamily::Q1,
            movement_product: None,
            character: GameFamily::Q3,
            character_model: "sarge".to_owned(),
            character_skin: None,
            character_top_color: None,
            character_bottom_color: None,
            renderer: ApplicationRenderer::Gl,
            render_worker: None,
            renderer_selection: RendererSelection::Default,
            gamma: 1.0,
            display_overrides: DisplayOverrides::default(),
            dedicated: false,
            console_debug: false,
            width: 960,
            height: 600,
            seats: 1,
            skill: 1,
            bot_skill: None,
            mode: GameMode::Singleplayer,
            rules: None,
            seed: 1,
            frame_limit: None,
            hidden: false,
            allow_load_paths: false,
            network: NetworkConfig::Offline,
        }
    }
}

/// `weaponBehaviorToolHelp` in
/// `app/bootstrap/weapon-behavior-tool-options.ts`.
pub const WEAPON_BEHAVIOR_TOOL_HELP: &str = "Usage:\n  quake-typescript weapon-behavior inspect PRODUCT [options]\n  quake-typescript weapon-behavior declare-qvm PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-typescript weapon-behavior declare-native PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-typescript weapon-behavior declare PRODUCT --id NAMESPACE:ID --role ROLE --fire CALLBACK [options]\n\n  --content PATH        Installed content root\n  --user-content PATH   Writable user content root\n  --artifact PATH       Mounted program (QC descriptor/progs.dat/qwprogs.dat, vm/qagame.qvm, or native game DLL)\n  --profile PATH        Author-written mounted QVM or API2023 Windows x64 native profile with exact digest, entries and entity layout\n  --title TEXT          Display title (defaults to declaration ID)\n  --activate CALLBACK   Optional source activation callback\n  --role ROLE           rocket, grenade, nail, bolt, plasma, energy, grapple\n  --help                Show this help\n\nInspection reports actual bytecode callbacks and think assignments. It does not infer\nprojectile roles or activation gates. Declare only callbacks whose behavior you have\nestablished from the source. Declarations bind the exact current program digest.\n";

/// `ToolContent` in `app/bootstrap/weapon-behavior-tool-options.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorToolContent {
    pub product: String,
    pub corpus_root: String,
    pub user_content_root: String,
    pub artifact: Option<String>,
}

/// `WeaponBehaviorToolCommand` in
/// `app/bootstrap/weapon-behavior-tool-options.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeaponBehaviorToolCommand {
    Help,
    Inspect {
        content: WeaponBehaviorToolContent,
    },
    DeclareQvm {
        content: WeaponBehaviorToolContent,
        profile: String,
    },
    DeclareNative {
        content: WeaponBehaviorToolContent,
        profile: String,
    },
    Declare {
        content: WeaponBehaviorToolContent,
        id: String,
        title: String,
        role: ProjectileRole,
        fire: String,
        activate: Option<String>,
    },
}

impl WeaponBehaviorToolCommand {
    pub fn is_help(&self) -> bool {
        matches!(self, WeaponBehaviorToolCommand::Help)
    }
    pub fn content(&self) -> Option<&WeaponBehaviorToolContent> {
        match self {
            WeaponBehaviorToolCommand::Help => None,
            WeaponBehaviorToolCommand::Inspect { content }
            | WeaponBehaviorToolCommand::DeclareQvm { content, .. }
            | WeaponBehaviorToolCommand::DeclareNative { content, .. }
            | WeaponBehaviorToolCommand::Declare { content, .. } => Some(content),
        }
    }
}

/// `behaviorId` in `app/bootstrap/weapon-behavior-tool-options.ts`:
/// `^[^:\s]+:[^\s]+$`.
fn behavior_id(value: &str) -> bool {
    match value.split_once(':') {
        Some((namespace, id)) => {
            !namespace.is_empty()
                && !id.is_empty()
                && !namespace.chars().any(char::is_whitespace)
                && !id.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

/// `role` in `app/bootstrap/weapon-behavior-tool-options.ts`.
fn projectile_role(value: &str) -> Result<ProjectileRole, String> {
    ProjectileRole::from_name(value).ok_or_else(|| format!("Invalid projectile role: {value}"))
}

/// `parseWeaponBehaviorTool` in
/// `app/bootstrap/weapon-behavior-tool-options.ts`. `argv` is the
/// argument list after the `weapon-behavior` verb.
pub fn parse_weapon_behavior_tool(argv: &[String]) -> Result<WeaponBehaviorToolCommand, String> {
    if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(WeaponBehaviorToolCommand::Help);
    }
    let action = argv.first().map(|value| value.as_str()).unwrap_or("");
    let product = argv.get(1).map(|value| value.as_str());
    if !["inspect", "declare", "declare-qvm", "declare-native"].contains(&action)
        || product.is_none_or(|product| product.starts_with("--"))
    {
        return Err(WEAPON_BEHAVIOR_TOOL_HELP.to_string());
    }
    let product = product.unwrap().to_string();
    let mut flags: HashMap<String, String> = HashMap::new();
    let mut index = 2usize;
    while index < argv.len() {
        let key = argv[index].clone();
        let value = argv.get(index + 1).map(|value| value.as_str());
        if ![
            "--content",
            "--user-content",
            "--artifact",
            "--id",
            "--title",
            "--role",
            "--fire",
            "--activate",
            "--profile",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("Unknown behavior option: {key}"));
        }
        let Some(value) = value.filter(|value| {
            !value.starts_with("--") && !value.is_empty() && !value.contains('\0')
        }) else {
            return Err(format!("Missing or invalid value for {key}"));
        };
        if flags.insert(key.clone(), value.to_string()).is_some() {
            return Err(format!("Repeated behavior option: {key}"));
        }
        index += 2;
    }
    let artifact = match flags.get("--artifact") {
        Some(path) => Some(quake_content::normalize_resource_path(path)?),
        None => None,
    };
    // TS resolves the default content root with no search overrides
    // here, even when `parseApplicationCommand` received some.
    let home = quake_content::user_data::home_directory().unwrap_or_default();
    let content = WeaponBehaviorToolContent {
        product,
        corpus_root: match flags.get("--content") {
            Some(path) => quake_content::catalog_index::resolve_path(path),
            None => resolve_default_content_root(&ContentRootSearch::default(), false),
        },
        user_content_root: quake_content::catalog_index::resolve_path(
            &flags.get("--user-content").cloned().unwrap_or_else(|| {
                quake_content::user_data::default_user_content_root(&home)
                    .to_string_lossy()
                    .into_owned()
            }),
        ),
        artifact,
    };
    const DECLARATION_FLAGS: [&str; 5] = ["--id", "--title", "--role", "--fire", "--activate"];
    if action == "declare-qvm" || action == "declare-native" {
        let profile = flags.get("--profile");
        if profile.is_none() || DECLARATION_FLAGS.iter().any(|key| flags.contains_key(*key)) {
            return Err(format!(
                "{action} requires --profile and takes identity, role and callbacks from that declaration"
            ));
        }
        let profile = quake_content::normalize_resource_path(profile.unwrap())?;
        return Ok(if action == "declare-qvm" {
            WeaponBehaviorToolCommand::DeclareQvm { content, profile }
        } else {
            WeaponBehaviorToolCommand::DeclareNative { content, profile }
        });
    }
    if flags.contains_key("--profile") {
        return Err("--profile requires declare-qvm or declare-native".to_string());
    }
    if action == "inspect" {
        if DECLARATION_FLAGS.iter().any(|key| flags.contains_key(*key)) {
            return Err("Declaration options require the declare action".to_string());
        }
        return Ok(WeaponBehaviorToolCommand::Inspect { content });
    }
    let id = flags.get("--id").cloned();
    let fire = flags.get("--fire").cloned();
    let selected_role = flags.get("--role").cloned();
    let activate = flags.get("--activate").cloned();
    if id.as_deref().is_none_or(|id| !behavior_id(id))
        || fire.is_none()
        || selected_role.is_none()
    {
        return Err("Declare requires --id NAMESPACE:ID, --role ROLE and --fire CALLBACK".to_string());
    }
    let id = id.unwrap();
    Ok(WeaponBehaviorToolCommand::Declare {
        content,
        title: flags.get("--title").cloned().unwrap_or_else(|| id.clone()),
        role: projectile_role(&selected_role.unwrap())?,
        fire: fire.unwrap(),
        activate,
        id,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApplicationCommand {
    Help,
    Version,
    WeaponBehavior(WeaponBehaviorToolCommand),
    ListContent { corpus_root: String },
    Run(ApplicationOptions),
    Menu(ApplicationOptions),
}

impl ApplicationCommand {
    pub fn is_help(&self) -> bool {
        matches!(self, ApplicationCommand::Help)
    }
    pub fn is_version(&self) -> bool {
        matches!(self, ApplicationCommand::Version)
    }
    pub fn options(&self) -> Option<&ApplicationOptions> {
        match self {
            ApplicationCommand::Run(options) | ApplicationCommand::Menu(options) => Some(options),
            _ => None,
        }
    }
}

/// `applicationHelp` in `app/bootstrap/options.ts`.
pub const APPLICATION_HELP: &str = "Quake\n\nUsage: bun run src/main.ts [options]\n\n  +command [arguments]       Run source startup command (use '+bind x \"+attack\"' as one shell argument)\n  --menu                     Open the startup menu (default without launch selections)\n  --preset q2-q1-q3|q1-q2     Select an initial mixed-game profile\n  --content-root PATH        Game data root (default: search own folder, its parent, then Steam)\n  --steam                    Look only in the default Steam library locations\n  --user-content-root PATH   Writable user content root (default ~/.local/share/quake-typescript/content)\n  --game PRODUCT             Installed catalog product, e.g. q2-classic-baseq2\n  --map-game PRODUCT         Select map content independently from the game module\n  --map NAME                 Map name or maps/path.bsp\n  --progs MOUNTED_PATH       Validated mounted QuakeC .dat artifact\n  --q2-game MOUNTED_PATH     Explicit Quake II game DLL (classic i386 / rerelease x64)\n  --vm-game 0|1|2            id's vm_game: 0 runs a mod's native Quake III qagame (qagamex86.dll / qagamei386.so) when it ships one\n  --weapon-behavior PRODUCT/ID  Overlay a declared projectile trajectory\n  --mod PRODUCT/ID           Enable a declared mod component (repeat to combine)\n  --movement q1|q2|q3|qw|PRODUCT  Movement family or exact installed product\n  --character q1|q2|q3       Player character provider\n  --model NAME               Character model (e.g. sarge or male)\n  --renderer cpu|gl          Renderer (default gl)\n  --render-worker 0|1       Execute rendering on a worker (default 0)\n  --gamma N                 Display gamma, 0.5 through 3 (default 1; higher is brighter)\n  --width N --height N       Window dimensions (default 960 by 600)\n  --seats N                  Local seats, 1 through 4\n  --mode singleplayer|coop|deathmatch\n  --server-profile PATH      Load validated shared server settings from JSON\n  --rules standard|ctf|lmctf|tag|deathball|horde Source match rules\n  --skill 0|1|2|3            Quake I/II gameplay difficulty\n  --bot-skill 1|2|3|4|5      Quake III bot difficulty (default 2)\n  --dedicated                Run without a window or local seats\n  -condebug                  Quake: append the console to qconsole.log in the game folder\n  --listen-unified PORT      Host the selected mixed-game recipe\n  --connect-unified ADDRESS  Join a mixed-game server\n  --listen PORT              Host the selected game's native source protocol\n  --q1-protocol 15|666|999    NetQuake host protocol (default 15; RMQ flags 130)\n  --listen-q2 PORT           Host the native Quake II source protocol\n  --bind ADDRESS             Server IP (default 0.0.0.0)\n  --lan-only                 NetQuake and Quake II KEX LAN hosts ignore non-private peers\n  --connect-q1 ADDRESS       Join a native Quake server (id1, protocols 15/666/999)\n  --connect-qw ADDRESS       Join a base QuakeWorld protocol 28 server\n  --connect-q3 ADDRESS       Join a baseq3 protocol 68 server (sv_pure 0)\n  --q2-protocol 34|35[:1904|1905]|36[:revision]|4038|1038|2023 Q2 client/server protocol (35 defaults to 1904; 36 to 1026)\n  --connect-q2 ADDRESS       Join a native Quake II server\n  --ipx-dosbox HOST[:PORT]   Use DOSBox IPXNET relay (default relay port 213)\n  --ipx-native               Require a host AF_IPX socket capability\n  --seed N                   Gameplay random seed\n  --frames N                 Close after N simulation steps\n  --hidden                   Start a hidden native window\n  --allow-load-paths         Let scripts, game modules and remote clients load a save from outside the save directory\n  --list-content             Show installed games and expansions\n  --version                  Show the application version\n  weapon-behavior --help     Inspect and author mounted source behavior declarations\n  -h, --help                 Show these options\n";

/// `sourceCommandText` validation in `core/commands/text.ts`: text
/// is truncated at the first NUL and every remaining unit must be a
/// source byte (<= 255). TS throws; this parser reports it as an
/// error and the check also keeps `tokenize_command` (which panics
/// on non-source text) unreachable for such input.
fn validate_source_bytes(text: &str) -> Result<(), String> {
    let prefix = text.split('\0').next().unwrap_or("");
    if prefix.chars().any(|ch| ch as u32 > 255) {
        return Err("Command text requires source bytes".to_string());
    }
    Ok(())
}

/// `operand` in `app/bootstrap/startup-commands.ts`.
fn startup_operand(value: &str) -> Result<String, String> {
    validate_source_bytes(value)?;
    if value.contains('"') || value.contains('\r') || value.contains('\n') || value.contains('\0')
    {
        return Err(
            "Startup argument cannot contain quotes or line breaks; use a quoted +command batch or exec a cfg file."
                .to_string(),
        );
    }
    Ok(format!("\"{value}\""))
}

/// `readStartupCommand` in `app/bootstrap/startup-commands.ts` (argv slice).
fn read_startup_command(argv: &[String], index: usize) -> Result<(String, usize), String> {
    let first = argv
        .get(index)
        .map(|value| value.as_str())
        .ok_or_else(|| "Expected +command".to_string())?;
    if !first.starts_with('+') || first.len() == 1 {
        return Err("Expected +command".to_string());
    }
    let mut text = first[1..].to_string();
    let mut end = index;
    while let Some(next) = argv.get(end + 1).map(|value| value.as_str()) {
        if next.starts_with('+') || next.starts_with("--") {
            break;
        }
        text.push(' ');
        text.push_str(&startup_operand(next)?);
        end += 1;
    }
    validate_source_bytes(&text)?;
    if text.contains('\r')
        || text.contains('\n')
        || text.contains('\0')
        || command_separator_offset(&text, CommandDialect::Q3) < text.len()
    {
        return Err("Use a separate +command for each startup command.".to_string());
    }
    let tokens = tokenize_command(&text, CommandDialect::Q3, CommandTextMode::Source).argv;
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
        let second = tokens
            .get(1)
            .map(|token| ascii_fold(token))
            .unwrap_or_default();
        if ["game", "fs_game", "basedir", "cddir", "fs_basepath", "fs_homepath", "fs_cdpath"]
            .contains(&second.as_str())
        {
            return Err(
                "Filesystem +set selection is unsupported; use --game with an installed catalog product and --content-root or --user-content-root."
                    .to_string(),
            );
        }
    }
    Ok((text, end))
}

/// `startupRequestsWorld` in `app/bootstrap/startup-commands.ts`.
fn startup_requests_world(lines: &[String]) -> bool {
    lines.iter().any(|line| {
        // Lines already passed `read_startup_command` source-byte
        // validation, so tokenization cannot newly fail here.
        let head = tokenize_command(line, CommandDialect::Q3, CommandTextMode::Source)
            .argv
            .first()
            .map(|token| token.to_lowercase())
            .unwrap_or_default();
        ["map", "devmap", "spmap", "spdevmap"].contains(&head.as_str())
    })
}

fn parse_q2_protocol_prefix(value: &str) -> Option<i64> {
    value.parse::<i64>().ok()
}

/// `parseApplicationQ2Protocol` in `app/bootstrap/options.ts`.
pub fn parse_application_q2_protocol(value: &str) -> Result<Q2Protocol, String> {
    match value {
        "34" => return Ok(Q2Protocol::Classic { version: 34 }),
        "35" | "35:1904" => {
            return Ok(Q2Protocol::R1Q2 {
                version: 35,
                revision: 1904,
            })
        }
        "35:1905" => {
            return Ok(Q2Protocol::R1Q2 {
                version: 35,
                revision: 1905,
            })
        }
        "4038" => return Ok(Q2Protocol::PrivateClassic { version: 4038 }),
        "2023" => return Ok(Q2Protocol::Kex { version: 2023 }),
        "1038" => return Ok(Q2Protocol::Rerelease { version: 1038 }),
        _ => {}
    }
    let revision: i64 = if value == "36" {
        1026
    } else if let Some(suffix) = value.strip_prefix("36:") {
        parse_q2_protocol_prefix(suffix).unwrap_or(0)
    } else {
        0
    };
    match revision {
        1015 | 1017 | 1018 | 1019 | 1020 | 1021 | 1022 | 1023 | 1024 | 1025 | 1026 => {
            Ok(Q2Protocol::Q2Pro {
                version: 36,
                revision,
            })
        }
        _ => Err("--q2-protocol requires 34, 35:1904/1905, 36:1015/1017..1026, 4038, 1038 or 2023"
            .to_string()),
    }
}

/// `liveQ2Protocol` in `app/bootstrap/options.ts`.
pub fn live_q2_protocol(options: &ApplicationOptions, rerelease: bool) -> Q2Protocol {
    if let Some(protocol) = &options.q2_protocol {
        return protocol.clone();
    }
    if rerelease {
        Q2Protocol::Kex { version: 2023 }
    } else {
        Q2Protocol::Classic { version: 34 }
    }
}

/// `parseApplicationCommand` in `app/bootstrap/options.ts` with
/// the default content-root search.
/// Unknown flags and missing values are errors, matching TS.
pub fn parse_application_command(argv: &[String]) -> Result<ApplicationCommand, String> {
    parse_application_command_with_search(argv, &ContentRootSearch::default())
}

/// `parseApplicationCommand` in `app/bootstrap/options.ts`.
/// Unknown flags and missing values are errors, matching TS.
pub fn parse_application_command_with_search(
    argv: &[String],
    search: &ContentRootSearch,
) -> Result<ApplicationCommand, String> {
    if argv.first().map(|value| value.as_str()) == Some("weapon-behavior") {
        return parse_weapon_behavior_tool(&argv[1..]).map(ApplicationCommand::WeaponBehavior);
    }
    #[derive(PartialEq, Eq, Clone, Copy)]
    enum RootKind {
        Auto,
        Steam,
        Explicit,
    }
    let mut root_kind = RootKind::Auto;
    let mut root_path = String::new();
    let mut options = ApplicationOptions::default();
    let mut startup_commands: Vec<String> = Vec::new();
    let mut list = false;
    let mut menu = false;
    let mut explicit_launch = false;
    let mut listen_kind: &'static str = "q2-server";
    let mut remote_kind: &'static str = "q2-client";
    let mut bind = "0.0.0.0".to_string();
    let mut listen: Option<i64> = None;
    let mut remote: Option<String> = None;
    const NON_LAUNCH: [&str; 12] = [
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
    ];
    let mut index = 0usize;
    while index < argv.len() {
        let flag = argv[index].clone();
        if flag.starts_with('+') {
            let (text, end) = read_startup_command(argv, index)?;
            startup_commands.push(text);
            index = end;
            index += 1;
            continue;
        }
        if flag == "--menu" {
            menu = true;
            index += 1;
            continue;
        }
        if flag == "--steam" {
            root_kind = RootKind::Steam;
            index += 1;
            continue;
        }
        if !NON_LAUNCH.contains(&flag.as_str()) {
            explicit_launch = true;
        }
        if flag == "--help" || flag == "-h" {
            return Ok(ApplicationCommand::Help);
        }
        if flag == "--version" {
            return Ok(ApplicationCommand::Version);
        }
        if flag == "--lan-only" {
            options.trusted_networks_only = true;
            index += 1;
            continue;
        }
        if flag == "--dedicated" {
            options.dedicated = true;
            index += 1;
            continue;
        }
        if flag == "-condebug" || flag == "--condebug" {
            options.console_debug = true;
            index += 1;
            continue;
        }
        if flag == "--hidden" {
            options.hidden = true;
            index += 1;
            continue;
        }
        if flag == "--allow-load-paths" {
            options.allow_load_paths = true;
            index += 1;
            continue;
        }
        if flag == "--list-content" {
            list = true;
            index += 1;
            continue;
        }
        if flag == "--ipx-native" {
            if options.network_transport.is_some() {
                return Err("Choose one IPX transport".to_string());
            }
            options.network_transport = Some(NetworkTransport::IpxNative);
            index += 1;
            continue;
        }
        let value = match argv.get(index + 1) {
            Some(candidate) if !candidate.starts_with("--") => candidate.clone(),
            _ => return Err(format!("Missing value for {flag}")),
        };
        match flag.as_str() {
            "--ipx-dosbox" => {
                if options.network_transport.is_some() {
                    return Err("Choose one IPX transport".to_string());
                }
                if value.trim().is_empty() || value.starts_with("--") {
                    return Err("--ipx-dosbox requires a relay hostname or IPv4 address".to_string());
                }
                options.network_transport = Some(NetworkTransport::IpxDosbox { relay: value });
            }
            "--preset" => {
                options.movement_product = None;
                if value == "q2-q1-q3" {
                    options.product = "q2-classic-baseq2".to_string();
                    options.map = "maps/base1.bsp".to_string();
                    options.movement = GameFamily::Q1;
                    options.character = GameFamily::Q3;
                    options.character_model = "sarge".to_string();
                } else if value == "q1-q2" {
                    options.product = "q1-rerelease-id1".to_string();
                    options.map = "maps/e1m1.bsp".to_string();
                    options.movement = GameFamily::Q2;
                    options.character = GameFamily::Q2;
                    options.character_model = "male".to_string();
                } else {
                    return Err(format!("Unknown launch preset: {value}"));
                }
            }
            "--user-content-root" => {
                options.user_content_root =
                    Some(quake_content::catalog_index::resolve_path(&value));
            }
            "--content-root" => {
                root_kind = RootKind::Explicit;
                root_path = quake_content::catalog_index::resolve_path(&value);
            }
            "--map-game" => {
                options.map_product = Some(value);
            }
            "--game" => {
                options.product = value;
            }
            "--mod" => {
                options.mods.push(read_mod_selection(&value)?);
            }
            "--map" => {
                options.map = map_resource_path(&value)?;
            }
            "--weapon-behavior" => {
                let slash = value.find('/');
                if slash.is_none_or(|slash| {
                    slash == 0
                        || slash == value.len() - 1
                        || value.chars().any(|c| c.is_whitespace())
                        || !value[slash + 1..].contains(':')
                }) {
                    return Err("Weapon behavior must be PRODUCT/DECLARED_ID".to_string());
                }
                let slash = slash.unwrap();
                options.weapon_behavior = Some(WeaponBehavior {
                    product: value[..slash].to_string(),
                    id: value[slash + 1..].to_string(),
                });
            }
            "--q2-game" => {
                let path = quake_content::normalize_resource_path(&value)?;
                if !path.ends_with(".dll") {
                    return Err("--q2-game requires a mounted .dll artifact".to_string());
                }
                options.q2_game_library = Some(path);
            }
            "--vm-game" => {
                let vm_game: u8 = match value.as_str() {
                    "0" => 0,
                    "1" => 1,
                    "2" => 2,
                    _ => {
                        return Err("--vm-game requires 0 (native module), 1 (interpreted) or 2 (compiled)".to_string());
                    }
                };
                options.vm_game = Some(vm_game);
            }
            "--progs" => {
                let path = quake_content::normalize_resource_path(&value)?;
                if !path.ends_with(".dat") {
                    return Err("--progs requires a mounted .dat artifact".to_string());
                }
                options.quake_c_program = Some(path);
            }
            "--movement" => {
                options.movement_product = None;
                if ["q1", "q2", "q3"].contains(&value.as_str()) {
                    options.movement = family(&value)?;
                } else {
                    let valid = {
                        let mut chars = value.chars();
                        matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
                            && chars
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
                    };
                    if !valid {
                        return Err(format!("Invalid movement product: {value}"));
                    }
                    options.movement_product =
                        Some(if value == "qw" { "q1-quakeworld".to_string() } else { value });
                }
            }
            "--character" => {
                let selected = family(&value)?;
                options.character = selected;
                options.character_model = match selected {
                    GameFamily::Q3 => "sarge".to_string(),
                    GameFamily::Q2 => "male".to_string(),
                    GameFamily::Q1 => "player".to_string(),
                };
            }
            "--model" => {
                if value.is_empty()
                    || !value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                {
                    return Err(format!("Invalid character model: {value}"));
                }
                options.character_model = value;
            }
            "--render-worker" => {
                if value != "0" && value != "1" {
                    return Err("Render worker must be 0 or 1".to_string());
                }
                options.render_worker = Some(value == "1");
            }
            "--renderer" => {
                let renderer = ApplicationRenderer::from_str(&value)
                    .ok_or_else(|| format!("Unknown renderer: {value}"))?;
                options.renderer = renderer;
                options.renderer_selection = RendererSelection::Explicit;
            }
            "--width" => {
                let width = integer(&value, "--width", 64, 16384)?;
                options.width = width;
                options.display_overrides.width = Some(width);
            }
            "--gamma" => {
                let gamma: f64 = value.parse().map_err(|_| {
                    "Display gamma must be between 0.5 and 3".to_string()
                })?;
                if !gamma.is_finite() || !(0.5..=3.0).contains(&gamma) {
                    return Err("Display gamma must be between 0.5 and 3".to_string());
                }
                options.gamma = gamma;
                options.display_overrides.gamma = Some(gamma);
            }
            "--height" => {
                let height = integer(&value, "--height", 64, 16384)?;
                options.height = height;
                options.display_overrides.height = Some(height);
            }
            "--seats" => {
                options.seats = integer(&value, "--seats", 1, 4)?;
                options.explicit_rules.capacity = true;
            }
            "--seed" => {
                options.seed = integer(&value, "--seed", 0, 0xffffffff)? as u64;
            }
            "--frames" => {
                options.frame_limit = Some(integer(&value, "--frames", 1, 9007199254740991)? as u64);
            }
            "--listen" | "--listen-q2" | "--listen-unified" => {
                let kind = if flag == "--listen-unified" {
                    "unified-server"
                } else if flag == "--listen" {
                    "native-server"
                } else {
                    "q2-server"
                };
                if listen.is_some() && listen_kind != kind {
                    return Err("Choose one server listener".to_string());
                }
                listen_kind = kind;
                listen = Some(integer(&value, &flag, 0, 65535)?);
            }
            "--q2-protocol" => {
                options.q2_protocol = Some(parse_application_q2_protocol(&value)?);
            }
            "--q1-protocol" => {
                let version = integer(&value, "--q1-protocol", 15, 999)?;
                options.q1_protocol = Some(default_net_quake_profile(version as i32)?);
            }
            "--connect-qw" | "--connect-q1" | "--connect-q2" | "--connect-q3" | "--connect-unified" => {
                if remote.is_some() {
                    return Err("Choose one remote connection".to_string());
                }
                remote_kind = if flag == "--connect-unified" {
                    "unified-client"
                } else if flag == "--connect-qw" {
                    "qw-client"
                } else if flag == "--connect-q1" {
                    "q1-client"
                } else if flag == "--connect-q3" {
                    "q3-client"
                } else {
                    "q2-client"
                };
                remote = Some(value);
            }
            "--bind" => {
                if value.is_empty()
                    || !value.chars().all(|c| {
                        c.is_ascii_alphanumeric()
                            || matches!(c, '.' | '_' | ':' | '[' | ']' | '-')
                    })
                {
                    return Err(format!("Invalid bind address: {value}"));
                }
                bind = value;
            }
            "--skill" => {
                let skill = integer(&value, "--skill", 0, 3)? as u8;
                options.skill = skill;
                options.explicit_rules.skill = true;
            }
            "--bot-skill" => {
                let bot_skill = integer(&value, "--bot-skill", 1, 5)? as u8;
                options.bot_skill = Some(bot_skill);
            }
            "--server-profile" => {
                options.server_profile_path =
                    Some(quake_content::catalog_index::resolve_path(&value));
            }
            "--rules" => {
                let rules = MatchRules::from_str(&value)
                    .ok_or_else(|| format!("Unknown match rules: {value}"))?;
                options.rules = Some(rules);
            }
            "--mode" => {
                let mode = GameMode::from_str(&value)
                    .ok_or_else(|| format!("Unknown game mode: {value}"))?;
                options.mode = mode;
                options.explicit_rules.mode = true;
            }
            _ => return Err(format!("Unknown option: {flag}")),
        }
        index += 2;
    }
    if matches!(
        options.rules,
        Some(MatchRules::Ctf | MatchRules::Lmctf)
    ) || (options.rules.is_none()
        && (options.product == "q2-classic-ctf" || options.product == "q2-classic-lmctf"))
    {
        options.mode = GameMode::Deathmatch;
    }
    options.corpus_root = match root_kind {
        RootKind::Explicit => root_path.clone(),
        RootKind::Steam => resolve_default_content_root(search, true),
        RootKind::Auto => resolve_default_content_root(search, false),
    };
    if let Some(user_root) = &options.user_content_root {
        let user_path = Path::new(user_root);
        let corpus_path = Path::new(&options.corpus_root);
        if quake_content::is_install_root(user_path, corpus_path) || user_path == corpus_path {
            return Err(format!(
                "--user-content-root {user_root} is a game install; choose a separate writable folder"
            ));
        }
    }
    if !startup_commands.is_empty() {
        options.startup_commands = startup_commands.clone();
    }
    explicit_launch |= startup_requests_world(&startup_commands);
    if list {
        return Ok(ApplicationCommand::ListContent {
            corpus_root: options.corpus_root.clone(),
        });
    }
    if listen.is_some() && remote.is_some() {
        return Err("Choose a server listener or a remote connection".to_string());
    }
    if let Some(port) = listen {
        options.network = match listen_kind {
            "native-server" => NetworkConfig::NativeServer { host: bind.clone(), port },
            "unified-server" => NetworkConfig::UnifiedServer { host: bind.clone(), port },
            _ => NetworkConfig::Q2Server { host: bind.clone(), port },
        };
    } else if bind != "0.0.0.0" {
        return Err("--bind requires --listen, --listen-q2 or --listen-unified".to_string());
    }
    if let Some(address) = remote.clone() {
        if options.dedicated {
            return Err("A dedicated server cannot connect to a remote server".to_string());
        }
        if options.bot_skill.is_some() {
            return Err("--bot-skill sets bot difficulty on the host and cannot be used when joining a server".to_string());
        }
        options.network = match remote_kind {
            "q1-client" => NetworkConfig::Q1Client { remote: address },
            "qw-client" => NetworkConfig::QwClient { remote: address },
            "q3-client" => NetworkConfig::Q3Client { remote: address },
            "unified-client" => NetworkConfig::UnifiedClient { remote: address },
            _ => NetworkConfig::Q2Client { remote: address },
        };
    }
    if options.network_transport.is_some()
        && matches!(
            options.network,
            NetworkConfig::UnifiedServer { .. } | NetworkConfig::UnifiedClient { .. }
        )
    {
        return Err("Unified networking uses UDP; IPX applies to native game protocols".to_string());
    }
    if options.network_transport.is_some() && options.network.is_offline() {
        return Err("IPX selection requires --listen, --listen-q2 or a native client connection".to_string());
    }
    if matches!(
        options.network_transport,
        Some(NetworkTransport::IpxNative)
    ) && bind != "0.0.0.0"
    {
        return Err("--bind selects an IP interface and cannot bind native AF_IPX".to_string());
    }
    if options.network_transport.is_some()
        && matches!(options.network, NetworkConfig::QwClient { .. })
    {
        return Err("QuakeWorld uses UDP; IPX is not a QuakeWorld transport".to_string());
    }
    if options.q2_protocol.is_some()
        && !matches!(
            options.network,
            NetworkConfig::Q2Client { .. }
                | NetworkConfig::Q2Server { .. }
                | NetworkConfig::NativeServer { .. }
        )
    {
        return Err("--q2-protocol requires --connect-q2, --listen-q2 or --listen".to_string());
    }
    if options.q1_protocol.is_some()
        && !matches!(options.network, NetworkConfig::NativeServer { .. })
    {
        return Err("--q1-protocol requires --listen for a Quake I host".to_string());
    }
    if options.q1_protocol.is_some() && options.product == "q1-quakeworld" {
        return Err("--q1-protocol selects NetQuake; QuakeWorld uses native protocol 28".to_string());
    }
    if options.explicit_rules.mode
        && options.mode == GameMode::Singleplayer
        && (options.seats > 1 || !options.network.is_offline())
    {
        return Err("--mode singleplayer conflicts with --seats above 1 and with network options".to_string());
    }
    if !options.network.is_offline() && options.mode == GameMode::Singleplayer {
        options.mode = if matches!(
            options.network,
            NetworkConfig::NativeServer { .. } | NetworkConfig::UnifiedServer { .. }
        ) && (options.product.starts_with("q3-") || options.product == "q1-quakeworld")
        {
            GameMode::Deathmatch
        } else {
            GameMode::Coop
        };
    }
    if options.seats > 1 && options.mode == GameMode::Singleplayer {
        options.mode = GameMode::Coop;
    }
    if matches!(
        options.rules,
        Some(MatchRules::Ctf | MatchRules::Lmctf | MatchRules::Tag | MatchRules::Deathball)
    ) {
        options.mode = GameMode::Deathmatch;
    }
    if menu && (options.dedicated || !options.network.is_offline()) {
        return Err("--menu requires a local, non-dedicated application".to_string());
    }
    if menu || !explicit_launch {
        Ok(ApplicationCommand::Menu(options))
    } else {
        Ok(ApplicationCommand::Run(options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn run(argv: &[&str]) -> Result<ApplicationOptions, String> {
        match parse_application_command(&args(argv))? {
            ApplicationCommand::Run(options) | ApplicationCommand::Menu(options) => Ok(options),
            ApplicationCommand::Help => Err("help".to_string()),
            ApplicationCommand::Version => Err("version".to_string()),
            ApplicationCommand::WeaponBehavior(_) => Err("weapon-behavior".to_string()),
            ApplicationCommand::ListContent { .. } => Err("list-content".to_string()),
        }
    }

    #[test]
    fn fov() {
        assert_eq!(validate_field_of_view("90"), None);
        assert_eq!(
            validate_field_of_view("59.9"),
            Some("Field of view must be between 60 and 160 degrees".to_owned())
        );
        assert!(validate_field_of_view("abc").is_some());
        assert_eq!(
            validate_field_of_view("x"),
            Some("Field of view must be between 60 and 160 degrees".to_owned())
        );
        assert_eq!(
            validate_field_of_view(""),
            Some("Field of view must be between 60 and 160 degrees".to_owned())
        );
    }

    #[test]
    fn weapon_behavior_and_defaults() {
        assert_eq!(
            parse_application_command(&args(&["weapon-behavior", "--help"])),
            Ok(ApplicationCommand::WeaponBehavior(
                WeaponBehaviorToolCommand::Help
            ))
        );
        match parse_application_command(&args(&[])) {
            Ok(ApplicationCommand::Menu(options)) => {
                assert_eq!(options.product, "q2-classic-baseq2");
                assert_eq!(options.width, 960);
                assert_eq!(options.gamma, 1.0);
            }
            other => panic!("expected menu defaults, got {other:?}"),
        }
    }

    #[test]
    fn help_version_and_unknown() {
        assert_eq!(
            parse_application_command(&args(&["--help"])),
            Ok(ApplicationCommand::Help)
        );
        assert_eq!(
            parse_application_command(&args(&["-h"])),
            Ok(ApplicationCommand::Help)
        );
        assert_eq!(
            parse_application_command(&args(&["--version"])),
            Ok(ApplicationCommand::Version)
        );
        assert_eq!(
            parse_application_command(&args(&["--bogus", "value"])),
            Err("Unknown option: --bogus".to_string())
        );
        assert_eq!(
            parse_application_command(&args(&["--game"])),
            Err("Missing value for --game".to_string())
        );
        assert_eq!(
            parse_application_command(&args(&["--game", "--map", "x"])),
            Err("Missing value for --game".to_string())
        );
        assert_eq!(
            parse_application_command(&args(&["--renderer", "vulkan"])),
            Err("Unknown renderer: vulkan".to_string())
        );
    }

    #[test]
    fn flag_table_parity_values_are_consumed() {
        // Each TS flag with a value is consumed into typed options.
        let options = run(&["--game", "q1-classic-id1"]).unwrap();
        assert_eq!(options.product, "q1-classic-id1");
        let options = run(&["--map", "e1m1"]).unwrap();
        assert_eq!(options.map, "maps/e1m1.bsp");
        assert_eq!(map_resource_path("maps/e1m1.bsp").unwrap(), "maps/e1m1.bsp");
        assert!(map_resource_path("../e1m1").is_err());
        assert!(map_resource_path("e1 m1").is_err());
        let options = run(&["--map-game", "q1-classic-id1"]).unwrap();
        assert_eq!(options.map_product.as_deref(), Some("q1-classic-id1"));
        assert!(run(&["--progs", "progs.dat"]).is_ok());
        assert_eq!(
            run(&["--progs", "../progs.dat"]).unwrap_err(),
            "Invalid relative resource path: ../progs.dat".to_string()
        );
        assert_eq!(
            run(&["--q2-game", "game.dll"]).unwrap().q2_game_library.as_deref(),
            Some("game.dll")
        );
        assert!(run(&["--q2-game", "game.txt"]).is_err());
        assert_eq!(run(&["--vm-game", "0"]).unwrap().vm_game, Some(0));
        assert!(run(&["--vm-game", "3"]).is_err());
        let options = run(&["--movement", "q2"]).unwrap();
        assert_eq!(options.movement, GameFamily::Q2);
        let options = run(&["--movement", "qw"]).unwrap();
        assert_eq!(options.movement_product.as_deref(), Some("q1-quakeworld"));
        assert!(run(&["--movement", "no pe"]).is_err());
        let options = run(&["--character", "q1"]).unwrap();
        assert_eq!(options.character, GameFamily::Q1);
        assert_eq!(options.character_model, "player");
        assert!(run(&["--character", "q9"]).is_err());
        assert_eq!(run(&["--model", "sarge"]).unwrap().character_model, "sarge");
        assert!(run(&["--model", "bad name"]).is_err());
        assert_eq!(run(&["--render-worker", "1"]).unwrap().render_worker, Some(true));
        assert!(run(&["--render-worker", "2"]).is_err());
        assert_eq!(
            run(&["--renderer", "cpu"]).unwrap().renderer,
            ApplicationRenderer::Cpu
        );
        assert_eq!(run(&["--width", "1280"]).unwrap().width, 1280);
        assert!(run(&["--width", "10"]).is_err());
        assert_eq!(run(&["--gamma", "2"]).unwrap().gamma, 2.0);
        assert!(run(&["--gamma", "9"]).is_err());
        assert_eq!(run(&["--height", "720"]).unwrap().height, 720);
        assert_eq!(run(&["--seats", "2"]).unwrap().seats, 2);
        assert!(run(&["--seats", "9"]).is_err());
        assert_eq!(run(&["--seed", "42"]).unwrap().seed, 42);
        assert_eq!(run(&["--frames", "60"]).unwrap().frame_limit, Some(60));
        assert_eq!(run(&["--skill", "2"]).unwrap().skill, 2);
        assert!(run(&["--skill", "9"]).is_err());
        assert_eq!(run(&["--bot-skill", "3"]).unwrap().bot_skill, Some(3));
        assert!(run(&["--bot-skill", "9"]).is_err());
        assert_eq!(
            run(&["--server-profile", "profiles/a.json"]).unwrap().server_profile_path,
            Some(quake_content::catalog_index::resolve_path("profiles/a.json"))
        );
        assert_eq!(run(&["--rules", "ctf"]).unwrap().rules, Some(MatchRules::Ctf));
        assert!(run(&["--rules", "bogus"]).is_err());
        assert_eq!(run(&["--mode", "coop"]).unwrap().mode, GameMode::Coop);
        assert!(run(&["--mode", "bogus"]).is_err());
        assert_eq!(
            run(&["--content-root", "games"]).unwrap().corpus_root,
            quake_content::catalog_index::resolve_path("games")
        );
        assert!(run(&["--user-content-root", "userdata"]).is_ok());
        assert_eq!(
            run(&["--weapon-behavior", "prod/id:with:colon"]).unwrap().weapon_behavior,
            Some(WeaponBehavior {
                product: "prod".to_string(),
                id: "id:with:colon".to_string()
            })
        );
        assert!(run(&["--weapon-behavior", "no-slash"]).is_err());
        assert!(run(&["--mod", "prod/comp"]).is_ok());
        assert!(run(&["--mod", "no-slash"]).is_err());
        assert!(run(&["--preset", "q2-q1-q3"]).is_ok());
        assert_eq!(run(&["--preset", "q1-q2"]).unwrap().product, "q1-rerelease-id1");
        assert!(run(&["--preset", "bogus"]).is_err());
    }

    #[test]
    fn flag_table_parity_booleans_and_network() {
        assert!(run(&["--dedicated"]).unwrap().dedicated);
        assert!(run(&["-condebug"]).unwrap().console_debug);
        assert!(run(&["--condebug"]).unwrap().console_debug);
        assert!(run(&["--hidden"]).unwrap().hidden);
        assert!(run(&["--allow-load-paths"]).unwrap().allow_load_paths);
        assert!(run(&["--lan-only"]).unwrap().trusted_networks_only);
        assert!(matches!(
            run(&["--ipx-native", "--listen-q2", "27960"]).unwrap().network_transport,
            Some(NetworkTransport::IpxNative)
        ));
        assert!(matches!(
            run(&["--ipx-dosbox", "relay:213", "--listen-q2", "27960"]).unwrap().network,
            NetworkConfig::Q2Server { .. }
        ));
        assert_eq!(
            run(&["--ipx-native", "--ipx-dosbox", "r"]).is_err(),
            true
        );
        let options = run(&["--listen", "27960"]).unwrap();
        assert!(matches!(options.network, NetworkConfig::NativeServer { port: 27960, .. }));
        let options = run(&["--listen-q2", "27960"]).unwrap();
        assert!(matches!(options.network, NetworkConfig::Q2Server { .. }));
        let options = run(&["--listen-unified", "27960"]).unwrap();
        assert!(matches!(options.network, NetworkConfig::UnifiedServer { .. }));
        assert!(run(&["--listen", "1", "--listen-q2", "2"]).is_err());
        assert!(run(&["--connect-q1", "host:1"]).is_ok());
        assert!(run(&["--connect-qw", "host:1"]).is_ok());
        assert!(run(&["--connect-q2", "host:1"]).is_ok());
        assert!(run(&["--connect-q3", "host:1"]).is_ok());
        assert!(run(&["--connect-unified", "host:1"]).is_ok());
        assert!(run(&["--listen", "27960", "--connect-q1", "h"]).is_err());
        assert!(run(&["--bind", "127.0.0.1"]).is_err());
        assert!(run(&["--bind", "bad addr", "--listen", "27960"]).is_err());
        assert!(run(&["--bind", "127.0.0.1", "--listen", "27960"]).is_ok());
        assert_eq!(
            run(&["--q2-protocol", "34", "--connect-q2", "h"]).unwrap().q2_protocol,
            Some(Q2Protocol::Classic { version: 34 })
        );
        assert!(run(&["--q2-protocol", "99"]).is_err());
        assert!(run(&["--q2-protocol", "34"]).is_err());
        assert!(run(&["--q1-protocol", "15", "--listen", "27960"]).is_ok());
        assert!(run(&["--q1-protocol", "20", "--listen", "27960"]).is_err());
        assert!(run(&["--q1-protocol", "15"]).is_err());
        // Post-validation mirrors TS.
        assert!(run(&["--mode", "singleplayer", "--seats", "2"]).is_err());
        assert!(run(&["--menu", "--dedicated"]).is_err());
        assert!(run(&["--dedicated", "--connect-q2", "h"]).is_err());
        assert!(run(&["--bot-skill", "2", "--connect-q2", "h"]).is_err());
        assert_eq!(run(&["--seats", "2"]).unwrap().mode, GameMode::Coop);
        assert_eq!(run(&["--rules", "ctf"]).unwrap().mode, GameMode::Deathmatch);
        assert_eq!(
            run(&["--game", "q2-classic-ctf"]).unwrap().mode,
            GameMode::Deathmatch
        );
    }

    #[test]
    fn startup_commands_and_menu_run_shape() {
        // Bare +/- non-launch flags stay Menu; launch flags become Run.
        assert!(matches!(
            parse_application_command(&args(&["--gamma", "2"])),
            Ok(ApplicationCommand::Menu(_))
        ));
        assert!(matches!(
            parse_application_command(&args(&["--game", "q1-classic-id1"])),
            Ok(ApplicationCommand::Run(_))
        ));
        assert!(matches!(
            parse_application_command(&args(&["+map", "e1m1"])),
            Ok(ApplicationCommand::Run(_))
        ));
        assert!(parse_application_command(&args(&["+connect", "h"])).is_err());
        assert!(parse_application_command(&args(&["+set", "game", "x"])).is_err());
        assert!(matches!(
            parse_application_command(&args(&["--list-content"])),
            Ok(ApplicationCommand::ListContent { .. })
        ));
        let options = run(&["+bind", "x"]).unwrap();
        assert_eq!(options.startup_commands.len(), 1);
    }

    #[test]
    fn q2_protocol_and_live_default() {
        assert_eq!(
            parse_application_q2_protocol("36:1026").unwrap(),
            Q2Protocol::Q2Pro { version: 36, revision: 1026 }
        );
        assert!(parse_application_q2_protocol("36:999").is_err());
        let mut options = ApplicationOptions::default();
        assert_eq!(live_q2_protocol(&options, false), Q2Protocol::Classic { version: 34 });
        assert_eq!(live_q2_protocol(&options, true), Q2Protocol::Kex { version: 2023 });
        options.q2_protocol = Some(Q2Protocol::Rerelease { version: 1038 });
        assert_eq!(live_q2_protocol(&options, false), Q2Protocol::Rerelease { version: 1038 });
    }
}

