// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server command kernels. Pure core of
//! `src/content/q3/presentation/server-commands.ts` (cg_servercmds.c):
//! command token caps, voice chat pools, and order tasks.

pub const MAX_TOKEN_CHARS: usize = 1024;
pub const MAX_STRING_TOKENS: usize = 1024;
pub const VOICE_LISTS: usize = 8;
pub const VOICE_CHATS: usize = 64;
pub const VOICE_SOUNDS: usize = 64;
pub const HEAD_VOICES: usize = 64;
pub const BUFFERED_VOICES: usize = 32;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Order task from a command word (case-insensitive).
pub fn order_task(command: &str) -> i32 {
    match command.to_ascii_lowercase().as_str() {
        "getflag" | "offense" => 1,
        "defend" | "defendflag" => 2,
        "patrol" => 3,
        "followme" => 4,
        "returnflag" => 5,
        "followflagcarrier" => 6,
        "camp" => 7,
        _ => -1,
    }
}

/// argv token truncated to 1023 chars (NUL first).
pub fn argv_token(values: &[String], index: usize) -> String {
    let value = values.get(index);
    match value {
        None => String::new(),
        Some(text) => {
            let nul = text.find('\0').unwrap_or(text.len());
            text[..nul].chars().take(1023).collect()
        }
    }
}

/// Byte-channel validation: all chars must be <= 255.
pub fn is_bytes(text: &str) -> bool {
    text.chars().all(|c| (c as u32) <= 255)
}

/// Quoted token overflow past 1023 chars.
pub fn quoted_overflows(length: usize) -> bool {
    length >= 1024
}

/// Unquoted token returns empty when past 1023 chars.
pub fn unquoted_token(length: usize) -> String {
    if length >= 1024 {
        String::new()
    } else {
        "x".repeat(length)
    }
}

// --- Live layer: ClientServerCommandRuntime parsers ---
// Port of the pure parsers in
// `src/content/q3/presentation/server-commands.ts`
// (`parseServerInfo`, `parseScores`, `parseTeamInfo`, `flagStatus`).
// The async command stream/voice/system effects stay host-bound.

/// `validGameType` in `server-commands.ts` (icon list, passthrough).
pub fn valid_game_type(value: i32) -> i32 {
    match value {
        0..=7 => value,
        _ => value,
    }
}

/// `emptyScore` team placeholder (`TEAM_FREE = 3`).
pub const TEAM_FREE: i32 = 3;

/// `parseScores` row: 14 tokens per score from base 4.
pub fn score_row_base(index: usize) -> usize {
    index * 14
}

/// `parseScores` header: numScores clamped to 64 in `dispatch`.
pub fn num_scores(count: i32) -> usize {
    count.clamp(0, 64) as usize
}

/// `parseTeamInfo` row width: 6 tokens per player from base 2.
pub fn team_row_base(index: usize) -> usize {
    index * 6 + 2
}

/// `flagStatus` decode for CTF (two chars) and 1FCTF (one char).
pub fn flag_status_ctf(value: &str) -> (i32, i32) {
    let bytes = value.as_bytes();
    let red = if bytes.is_empty() {
        0
    } else {
        (bytes[0] as i32) - 48
    };
    let blue = if bytes.len() < 2 {
        0
    } else {
        (bytes[1] as i32) - 48
    };
    (red, blue)
}

/// `parseServerInfo` field paths (`maps/<mapname>.bsp` trimmed to 63).
pub fn server_map_path(mapname: &str) -> String {
    format!("maps/{mapname}.bsp").chars().take(63).collect()
}

/// Warmup sound selection in `parseWarmup`.
pub fn warmup_sound(missionpack: bool, game_type: i32) -> &'static str {
    warmup_sound_enum(missionpack, game_type).name()
}

/// Spectator list width guard.
pub const SPECTATOR_LIST_MAX: usize = 1023;

pub fn spectator_fits(text: &str) -> bool {
    text.len() <= SPECTATOR_LIST_MAX
}

// --- Live layer: ClientServerCommandCvar / ClientServerCommandSound ---
// Port of `ClientServerCommandCvar` / `ClientServerCommandSound` in
// `src/content/q3/presentation/server-commands.ts`: the `readVmCvar` and
// `sound` name tables the command runtime addresses. Variant names for
// cvars are the exact cvar names, as in `ClientVmCvarSymbol`
// (`q3_config.rs`) and `ServerCommandCvar` (`q3_server_commands.rs`).

/// `ClientServerCommandCvar` (`server-commands.ts`): the `readVmCvar`
/// names this command surface may address.
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientServerCommandCvar {
    cg_teamChatHeight,
    cg_teamChatTime,
    cg_teamChatsOnly,
    cg_showmiss,
    ui_singlePlayerActive,
    ui_recordSPDemo,
    ui_recordSPDemoName,
    com_buildScript,
    cg_noVoiceChats,
    cg_noVoiceText,
    cg_noTaunt,
}

impl ClientServerCommandCvar {
    /// The cvar name (identical to the variant name).
    pub fn as_str(&self) -> &'static str {
        match self {
            ClientServerCommandCvar::cg_teamChatHeight => "cg_teamChatHeight",
            ClientServerCommandCvar::cg_teamChatTime => "cg_teamChatTime",
            ClientServerCommandCvar::cg_teamChatsOnly => "cg_teamChatsOnly",
            ClientServerCommandCvar::cg_showmiss => "cg_showmiss",
            ClientServerCommandCvar::ui_singlePlayerActive => "ui_singlePlayerActive",
            ClientServerCommandCvar::ui_recordSPDemo => "ui_recordSPDemo",
            ClientServerCommandCvar::ui_recordSPDemoName => "ui_recordSPDemoName",
            ClientServerCommandCvar::com_buildScript => "com_buildScript",
            ClientServerCommandCvar::cg_noVoiceChats => "cg_noVoiceChats",
            ClientServerCommandCvar::cg_noVoiceText => "cg_noVoiceText",
            ClientServerCommandCvar::cg_noTaunt => "cg_noTaunt",
        }
    }

    /// All symbols in `ClientServerCommandCvar` declaration order.
    pub const ALL: &[ClientServerCommandCvar] = &[
        ClientServerCommandCvar::cg_teamChatHeight,
        ClientServerCommandCvar::cg_teamChatTime,
        ClientServerCommandCvar::cg_teamChatsOnly,
        ClientServerCommandCvar::cg_showmiss,
        ClientServerCommandCvar::ui_singlePlayerActive,
        ClientServerCommandCvar::ui_recordSPDemo,
        ClientServerCommandCvar::ui_recordSPDemoName,
        ClientServerCommandCvar::com_buildScript,
        ClientServerCommandCvar::cg_noVoiceChats,
        ClientServerCommandCvar::cg_noVoiceText,
        ClientServerCommandCvar::cg_noTaunt,
    ];

    /// Look up a cvar by its name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "cg_teamChatHeight" => Some(ClientServerCommandCvar::cg_teamChatHeight),
            "cg_teamChatTime" => Some(ClientServerCommandCvar::cg_teamChatTime),
            "cg_teamChatsOnly" => Some(ClientServerCommandCvar::cg_teamChatsOnly),
            "cg_showmiss" => Some(ClientServerCommandCvar::cg_showmiss),
            "ui_singlePlayerActive" => Some(ClientServerCommandCvar::ui_singlePlayerActive),
            "ui_recordSPDemo" => Some(ClientServerCommandCvar::ui_recordSPDemo),
            "ui_recordSPDemoName" => Some(ClientServerCommandCvar::ui_recordSPDemoName),
            "com_buildScript" => Some(ClientServerCommandCvar::com_buildScript),
            "cg_noVoiceChats" => Some(ClientServerCommandCvar::cg_noVoiceChats),
            "cg_noVoiceText" => Some(ClientServerCommandCvar::cg_noVoiceText),
            "cg_noTaunt" => Some(ClientServerCommandCvar::cg_noTaunt),
            _ => None,
        }
    }
}

impl std::fmt::Display for ClientServerCommandCvar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `ClientServerCommandSound` (`server-commands.ts`): the `sound()` names
/// this command surface may address (`localSound` arguments).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientServerCommandSound {
    CountPrepareSound,
    CountPrepareTeamSound,
    CountFightSound,
    TalkSound,
    VoteNow,
    VotePassed,
    VoteFailed,
}

impl ClientServerCommandSound {
    /// All symbols in `ClientServerCommandSound` declaration order.
    pub const ALL: [ClientServerCommandSound; 7] = [
        ClientServerCommandSound::CountPrepareSound,
        ClientServerCommandSound::CountPrepareTeamSound,
        ClientServerCommandSound::CountFightSound,
        ClientServerCommandSound::TalkSound,
        ClientServerCommandSound::VoteNow,
        ClientServerCommandSound::VotePassed,
        ClientServerCommandSound::VoteFailed,
    ];

    /// The TS enum string value.
    pub fn name(self) -> &'static str {
        match self {
            ClientServerCommandSound::CountPrepareSound => "countPrepareSound",
            ClientServerCommandSound::CountPrepareTeamSound => "countPrepareTeamSound",
            ClientServerCommandSound::CountFightSound => "countFightSound",
            ClientServerCommandSound::TalkSound => "talkSound",
            ClientServerCommandSound::VoteNow => "voteNow",
            ClientServerCommandSound::VotePassed => "votePassed",
            ClientServerCommandSound::VoteFailed => "voteFailed",
        }
    }

    /// Look up a sound by its TS enum string value.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "countPrepareSound" => Some(ClientServerCommandSound::CountPrepareSound),
            "countPrepareTeamSound" => Some(ClientServerCommandSound::CountPrepareTeamSound),
            "countFightSound" => Some(ClientServerCommandSound::CountFightSound),
            "talkSound" => Some(ClientServerCommandSound::TalkSound),
            "voteNow" => Some(ClientServerCommandSound::VoteNow),
            "votePassed" => Some(ClientServerCommandSound::VotePassed),
            "voteFailed" => Some(ClientServerCommandSound::VoteFailed),
            _ => None,
        }
    }
}

// --- Live layer: cvar/sound handling legs ---
// Port of the `cvar`/`localSound` call sites in
// `src/content/q3/presentation/server-commands.ts`
// (`parseWarmup`, `configModified`, `addToTeamChat`, `mapRestart`,
// `dispatch`, `parseVoiceChats`, voice playback). The cvar reads
// themselves stay host-bound; these are the pure gates/sound picks the
// reads and `localSound` arguments feed.

/// `fold` in `server-commands.ts`: lowercase `A`-`Z` only.
pub fn fold_command(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

/// `localSound` default channel in `server-commands.ts`.
pub const LOCAL_SOUND_CHANNEL: i32 = 7;
/// `talkSound` channel used by the `chat`/`tchat` dispatch leg.
pub const TALK_SOUND_CHANNEL: i32 = 6;
/// Voice playback channel (`startLocalSound(snd, 3)` in `playVoiceChat`).
pub const VOICE_SOUND_CHANNEL: i32 = 3;

/// `localSound(name, channel)` channel choice (default 7, talk 6).
pub fn local_sound_channel(sound: ClientServerCommandSound) -> i32 {
    match sound {
        ClientServerCommandSound::TalkSound => TALK_SOUND_CHANNEL,
        _ => LOCAL_SOUND_CHANNEL,
    }
}

/// Warmup sound selection in `parseWarmup` (typed variant of
/// `warmup_sound`): `countPrepareTeamSound` for missionpack team
/// games (`GT_CTF..=GT_HARVESTER`), else `countPrepareSound`.
pub fn warmup_sound_enum(missionpack: bool, game_type: i32) -> ClientServerCommandSound {
    if missionpack && (4..=7).contains(&game_type) {
        ClientServerCommandSound::CountPrepareTeamSound
    } else {
        ClientServerCommandSound::CountPrepareSound
    }
}

/// `addToTeamChat` height cap (`cg_teamChatHeight`, max 8).
pub fn team_chat_height(chat_height: i32) -> i32 {
    chat_height.min(8)
}

/// `addToTeamChat` early-out: rows reset when height or
/// `cg_teamChatTime` is non-positive.
pub fn team_chat_active(height: i32, chat_time: i32) -> bool {
    height > 0 && chat_time > 0
}

/// `chat` dispatch leg: suppressed when `cg_teamChatsOnly` is set.
pub fn chat_suppressed(team_chats_only: i32) -> bool {
    team_chats_only != 0
}

/// `voiceChatLocal` leg: suppressed when `cg_teamChatsOnly` is set
/// unless the mode is `vtchat` (1).
pub fn voice_chat_suppressed(mode: i32, team_chats_only: i32) -> bool {
    mode != 1 && team_chats_only != 0
}

/// `configModified` vote-string legs (cs 9/15): `voteNow` in missionpack.
pub fn vote_now_sound(missionpack: bool) -> Option<ClientServerCommandSound> {
    if missionpack {
        Some(ClientServerCommandSound::VoteNow)
    } else {
        None
    }
}

/// `print` dispatch leg (missionpack): folded vote result prefixes.
pub fn vote_sound_for_print(missionpack: bool, value: &str) -> Option<ClientServerCommandSound> {
    if !missionpack {
        return None;
    }
    let text = fold_command(value);
    if text.starts_with("vote failed") || text.starts_with("team vote failed") {
        Some(ClientServerCommandSound::VoteFailed)
    } else if text.starts_with("vote passed") || text.starts_with("team vote passed") {
        Some(ClientServerCommandSound::VotePassed)
    } else {
        None
    }
}

/// `mapRestart` leg: `CG_MapRestart` print when `cg_showmiss` is set.
pub fn map_restart_prints_map_name(showmiss: i32) -> bool {
    showmiss != 0
}

/// `mapRestart` leg: `countFightSound` when warmup is zero.
pub fn map_restart_fight_sound(warmup: i32) -> Option<ClientServerCommandSound> {
    if warmup == 0 {
        Some(ClientServerCommandSound::CountFightSound)
    } else {
        None
    }
}

/// `mapRestart` demo leg (missionpack single-player): console command
/// when `ui_singlePlayerActive` and `ui_recordSPDemo` are set and the
/// `ui_recordSPDemoName` value is non-empty.
pub fn demo_record_command(
    single_player_active: i32,
    record_demo: i32,
    demo_name: &str,
) -> Option<String> {
    let demo = demo_name.split('\0').next().unwrap_or("");
    if single_player_active != 0 && record_demo != 0 && !demo.is_empty() {
        Some(format!("set g_synchronousclients 1 ; record {demo} \n"))
    } else {
        None
    }
}

/// Taunt ids filtered when `cg_noTaunt` is set (`vchat`/`vtchat`/`vtell`).
pub fn is_taunt_command(command_id: &str) -> bool {
    matches!(
        command_id,
        "kill_insult" | "taunt" | "death_insult" | "kill_gauntlet" | "praise"
    )
}

/// `vchat`/`vtchat`/`vtell` dispatch leg: skip taunts when `cg_noTaunt`
/// is set.
pub fn taunt_suppressed(no_taunt: i32, command_id: &str) -> bool {
    no_taunt != 0 && is_taunt_command(command_id)
}

/// `parseVoiceChats`: scripts stored compressed when `com_buildScript`
/// is zero.
pub fn voice_script_compressed(com_build_script: i32) -> bool {
    com_build_script == 0
}

/// `playVoiceChat`: audible only when `cg_noVoiceChats` is zero.
pub fn voice_playback_allowed(no_voice_chats: i32) -> bool {
    no_voice_chats == 0
}

/// `playVoiceChat`: text line only when not voice-only and
/// `cg_noVoiceText` is zero.
pub fn voice_text_allowed(voice_only: bool, no_voice_text: i32) -> bool {
    !voice_only && no_voice_text == 0
}

// --- Live layer: ClientServerCommandRuntime dispatch queue ---
// Port of `ClientServerCommandRuntime` in `src/content/q3/presentation/server-commands.ts`
// (`executeNewServerCommands` / `dispatch` / `configModified` / voice dispatch).
// The async queue + command work is a pure state machine; engine/command I/O stays host-bound.

/// `ClientServerCommandHost` seam.
pub trait ClientServerCommandHost {
    fn product(&self) -> &'static str;
    fn server_command_sequence(&self) -> i32;
    fn set_server_command_sequence(&mut self, sequence: i32);
    /// Fetch one server command by sequence.
    fn get_server_command(&self, sequence: i32) -> Option<Vec<String>>;
    /// Config string read.
    fn config_string(&self, index: i32) -> String;
    /// Print a console line.
    fn print(&mut self, text: &str);
    /// Center print (host draw).
    fn center_print(&mut self, text: &str, y: i32, width: i32);
    /// Send a client command.
    fn send_console_command(&mut self, text: String);
    /// Local sound.
    fn local_sound(&mut self, name: &str);
    /// Set a cvar.
    fn set_cvar(&mut self, name: &str, value: String);
    /// Current map time.
    fn time(&self) -> i32;
    /// Register a shader remap.
    fn remap_shader(&mut self, original: &str, replacement: &str, time: &str)
        -> Result<(), String>;
}

/// Dispatch result kind (which branch fired).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchKind {
    Empty,
    CenterPrint,
    ConfigModified,
    Print,
    ChatTchat,
    Scores,
    TeamInfo,
    MapRestart,
    LoadDeferred,
    ClientLevelShot,
    RemapShaderAlias,
    Unknown,
}

/// Pure dispatch decision (host does the side effects).
#[derive(Clone, Debug, PartialEq)]
pub struct DispatchDecision {
    pub kind: DispatchKind,
    pub command_name: String,
    pub argv: Vec<String>,
}

impl DispatchDecision {
    pub fn decide(argv: &[String]) -> Self {
        if argv.is_empty() || argv[0].is_empty() {
            return Self {
                kind: DispatchKind::Empty,
                command_name: String::new(),
                argv: argv.to_vec(),
            };
        }
        let name = argv_token(argv, 0);
        let kind = match name.as_str() {
            "cp" => DispatchKind::CenterPrint,
            "cs" => DispatchKind::ConfigModified,
            "print" => DispatchKind::Print,
            "chat" | "tchat" | "vchat" | "vtchat" | "vtell" => DispatchKind::ChatTchat,
            "scores" => DispatchKind::Scores,
            "tinfo" => DispatchKind::TeamInfo,
            "map_restart" => DispatchKind::MapRestart,
            "loaddefered" => DispatchKind::LoadDeferred,
            "clientLevelShot" => DispatchKind::ClientLevelShot,
            s if s.eq_ignore_ascii_case("remapshader") => DispatchKind::RemapShaderAlias,
            _ => DispatchKind::Unknown,
        };
        Self {
            kind,
            command_name: name,
            argv: argv.to_vec(),
        }
    }
}

/// Runtime queue state (pending promise chain + closed flag).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientServerCommandRuntime {
    pub sequence: i32,
    pub closed: bool,
    pub pending_count: usize,
}

impl ClientServerCommandRuntime {
    pub fn new(initial_sequence: i32) -> Self {
        Self {
            sequence: initial_sequence,
            closed: false,
            pending_count: 0,
        }
    }

    /// Mirror `executeNewServerCommands` clock validation.
    pub fn validate_latest(latest: i32) -> Result<(), String> {
        if latest < 0 {
            return Err("Invalid reliable command sequence".to_string());
        }
        Ok(())
    }

    /// Advance to `latest_sequence`, dispatching each queued command.
    pub fn execute_new<H: ClientServerCommandHost>(
        &mut self,
        host: &mut H,
        latest: i32,
    ) -> Result<Vec<DispatchDecision>, String> {
        Self::validate_latest(latest)?;
        if self.closed {
            return Err("Cgame command runtime is closed".to_string());
        }
        let mut decisions = Vec::new();
        while host.server_command_sequence() < latest {
            let next = host.server_command_sequence() + 1;
            host.set_server_command_sequence(next);
            self.sequence = next;
            if let Some(command) = host.get_server_command(next) {
                let owned = Self::owned_command(&command);
                let decision = DispatchDecision::decide(&owned);
                // Host dispatches side effects; runtime validates token caps
                let _ = Self::check_caps(&decision);
                decisions.push(decision);
            }
        }
        Ok(decisions)
    }

    /// Copy a command with byte caps (1023 each) and count guard.
    pub fn owned_command(values: &[String]) -> Vec<String> {
        if values.len() > MAX_STRING_TOKENS {
            // Mirror `commandCopy` RangeError; pure runtime returns empty on overflow
            return Vec::new();
        }
        values
            .iter()
            .map(|v| {
                let nul = v.find('\0').unwrap_or(v.len());
                v[..nul].chars().take(MAX_TOKEN_CHARS - 1).collect()
            })
            .collect()
    }

    /// Check token byte constraints.
    pub fn check_caps(decision: &DispatchDecision) -> Result<(), String> {
        for arg in &decision.argv {
            if !is_bytes(arg) {
                return Err("Cgame text requires source byte characters".to_string());
            }
            if arg.len() >= MAX_TOKEN_CHARS {
                return Err("Quoted source token overflows MAX_TOKEN_CHARS".to_string());
            }
        }
        Ok(())
    }

    /// Close the runtime (idempotent).
    pub fn close(&mut self) {
        self.closed = true;
    }
}

/// Team chat line wrapper (`addToTeamChat` width gate).
pub fn team_chat_line_fits(line: &str) -> bool {
    line.len() <= 240
}

// --- Live layer: config-string dispatch (`configModified`) ---
// Port of the `configModified` switch in
// `src/content/q3/presentation/server-commands.ts` over the parser
// kernels above. The async model/sound registers stay host-bound;
// the routing and field extraction below are real.

/// Config-string handler routing (`configModified` switch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigAction {
    /// 0: server info (game type, flags, limits, map name).
    ServerInfo,
    /// 2: music start.
    Music,
    /// 5: warmup parse.
    Warmup,
    /// 6: red score.
    Scores1,
    /// 7: blue score.
    Scores2,
    /// 8..11: shared vote fields.
    VoteField(&'static str),
    /// 21: level start time.
    LevelStartTime,
    /// 22: intermission.
    Intermission,
    /// 23: flag status.
    FlagStatus,
    /// 24: shader remap stream.
    ShaderState,
    /// 12..19: team-vote fields for slot 0 (red) or 1 (blue).
    TeamVoteField { slot: i32, field: &'static str },
    /// 32..288: game model register.
    GameModel { slot: usize },
    /// 288..544: game sound register (non-`*` only).
    GameSound { slot: usize },
    /// 544..608: client info + spectator string.
    ClientInfo { slot: usize },
    /// Any other index: refresh only.
    Refresh,
}

/// Map a configstring index to its handler (`configModified`).
pub fn config_modified_action(index: i32) -> ConfigAction {
    match index {
        0 => ConfigAction::ServerInfo,
        2 => ConfigAction::Music,
        5 => ConfigAction::Warmup,
        6 => ConfigAction::Scores1,
        7 => ConfigAction::Scores2,
        8 => ConfigAction::VoteField("time"),
        9 => ConfigAction::VoteField("string"),
        10 => ConfigAction::VoteField("yes"),
        11 => ConfigAction::VoteField("no"),
        21 => ConfigAction::LevelStartTime,
        22 => ConfigAction::Intermission,
        23 => ConfigAction::FlagStatus,
        24 => ConfigAction::ShaderState,
        12..=19 => {
            let slot = index % 2;
            let field = match index {
                12 | 13 => "time",
                14 | 15 => "string",
                16 | 17 => "yes",
                _ => "no",
            };
            ConfigAction::TeamVoteField { slot, field }
        }
        32..288 => ConfigAction::GameModel {
            slot: (index - 32) as usize,
        },
        288..544 => ConfigAction::GameSound {
            slot: (index - 288) as usize,
        },
        544..608 => ConfigAction::ClientInfo {
            slot: (index - 544) as usize,
        },
        _ => ConfigAction::Refresh,
    }
}

/// `infoValueForKey` — `\key\value` lookup with the source lookahead.
pub fn info_value_for_key(info: &str, key: &str) -> String {
    let tokens: Vec<&str> = info.split('\\').collect();
    let mut index = 0usize;
    while index + 1 < tokens.len() {
        if tokens[index] == key {
            return tokens[index + 1].to_string();
        }
        index += 1;
    }
    String::new()
}

/// Fields extracted by `parseServerInfo` from the serverinfo string.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerInfoFields {
    pub game_type: i32,
    pub dm_flags: i32,
    pub team_flags: i32,
    pub fraglimit: i32,
    pub capturelimit: i32,
    pub timelimit: i32,
    pub maxclients: i32,
    pub mapname: String,
    pub red_team: String,
    pub blue_team: String,
}

/// `parseServerInfo` — full field extraction (pure).
pub fn parse_server_info(info: &str) -> ServerInfoFields {
    let value = |key: &str| info_value_for_key(info, key);
    let mapname = format!("maps/{}.bsp", value("mapname"))
        .chars()
        .take(63)
        .collect::<String>();
    ServerInfoFields {
        game_type: valid_game_type(crate::q3_config::game_atoi(&value("g_gametype"))),
        dm_flags: crate::q3_config::game_atoi(&value("dmflags")),
        team_flags: crate::q3_config::game_atoi(&value("teamflags")),
        fraglimit: crate::q3_config::game_atoi(&value("fraglimit")),
        capturelimit: crate::q3_config::game_atoi(&value("capturelimit")),
        timelimit: crate::q3_config::game_atoi(&value("timelimit")),
        maxclients: crate::q3_config::game_atoi(&value("sv_maxclients")),
        mapname,
        red_team: value("g_redTeam").chars().take(63).collect(),
        blue_team: value("g_blueTeam").chars().take(63).collect(),
    }
}

/// `parseTeamInfo` row clamp (TEAM_MAXOVERLAY = 32).
pub fn team_info_count(count: i32) -> usize {
    count.clamp(0, 32) as usize
}

/// `flagStatus` decode for one-flag CTF (single char).
pub fn flag_status_one_flag(value: &str) -> i32 {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        0
    } else {
        (bytes[0] as i32) - 48
    }
}
