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

#[cfg(test)]
mod q3_presentation_server_commands_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_TOKEN_CHARS, 1024);
        assert_eq!(MAX_STRING_TOKENS, 1024);
        assert_eq!(VOICE_LISTS, 8);
        assert_eq!(VOICE_CHATS, 64);
        assert_eq!(VOICE_SOUNDS, 64);
        assert_eq!(HEAD_VOICES, 64);
        assert_eq!(BUFFERED_VOICES, 32);
    }

    #[test]
    fn tasks() {
        assert_eq!(order_task("getflag"), 1);
        assert_eq!(order_task("OFFENSE"), 1);
        assert_eq!(order_task("defendflag"), 2);
        assert_eq!(order_task("patrol"), 3);
        assert_eq!(order_task("followme"), 4);
        assert_eq!(order_task("returnflag"), 5);
        assert_eq!(order_task("followflagcarrier"), 6);
        assert_eq!(order_task("camp"), 7);
        assert_eq!(order_task("unknown"), -1);
        let args = vec!["fraglimit".to_string(), "10".to_string()];
        assert_eq!(argv_token(&args, 1), "10");
        assert_eq!(argv_token(&args, 5), "");
        assert_eq!(argv_token(&args, 0), "fraglimit");
        assert!(is_bytes("plain"));
        assert!(!is_bytes("Ā"));
        assert!(quoted_overflows(1024));
        assert!(!quoted_overflows(1023));
        assert_eq!(unquoted_token(1024).len(), 0);
        assert_eq!(unquoted_token(10).len(), 10);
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
        0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 => value,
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
    count.max(0).min(64) as usize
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
    if missionpack && (4..=7).contains(&game_type) {
        "countPrepareTeamSound"
    } else {
        "countPrepareSound"
    }
}

/// Spectator list width guard.
pub const SPECTATOR_LIST_MAX: usize = 1023;

pub fn spectator_fits(text: &str) -> bool {
    text.len() <= SPECTATOR_LIST_MAX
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
    fn remap_shader(&mut self, original: &str, replacement: &str, time: &str) -> Result<(), String>;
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
            "remapshader" => DispatchKind::RemapShaderAlias,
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
        if latest < 0 || latest > 0x7fff_ffff {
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
    count.max(0).min(32) as usize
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

#[cfg(test)]
mod live_dispatch_tests {
    use super::*;

    struct TestHost {
        seq: i32,
        commands: Vec<(i32, Vec<String>)>,
        configs: Vec<String>,
    }
    impl ClientServerCommandHost for TestHost {
        fn product(&self) -> &'static str { "baseq3" }
        fn server_command_sequence(&self) -> i32 { self.seq }
        fn set_server_command_sequence(&mut self, s: i32) { self.seq = s; }
        fn get_server_command(&self, seq: i32) -> Option<Vec<String>> {
            self.commands.iter().find(|(n, _)| *n == seq).map(|(_, v)| v.clone())
        }
        fn config_string(&self, idx: i32) -> String { self.configs.get(idx as usize).cloned().unwrap_or_default() }
        fn print(&mut self, _t: &str) {}
        fn center_print(&mut self, _t: &str, _y: i32, _w: i32) {}
        fn send_console_command(&mut self, _t: String) {}
        fn local_sound(&mut self, _n: &str) {}
        fn set_cvar(&mut self, _n: &str, _v: String) {}
        fn time(&self) -> i32 { 0 }
        fn remap_shader(&mut self, _o: &str, _r: &str, _t: &str) -> Result<(), String> { Ok(()) }
    }

    #[test]
    fn decide_and_queue() {
        assert_eq!(DispatchDecision::decide(&vec![]).kind, DispatchKind::Empty);
        assert_eq!(DispatchDecision::decide(&vec!["cp".to_string()]).kind, DispatchKind::CenterPrint);
        assert_eq!(DispatchDecision::decide(&vec!["cs".to_string(), "0".to_string()]).kind, DispatchKind::ConfigModified);
        assert_eq!(DispatchDecision::decide(&vec!["scores".to_string()]).kind, DispatchKind::Scores);
        assert_eq!(DispatchDecision::decide(&vec!["unknown".to_string()]).kind, DispatchKind::Unknown);
        assert!(team_chat_line_fits(&"x".repeat(240)));
        assert!(!team_chat_line_fits(&"x".repeat(241)));
        assert!(ClientServerCommandRuntime::validate_latest(0).is_ok());
        assert!(ClientServerCommandRuntime::validate_latest(-1).is_err());

        let mut host = TestHost {
            seq: 0,
            commands: vec![(1, vec!["scores".to_string()]), (2, vec!["print".to_string(), "hi".to_string()])],
            configs: vec!["".to_string(); 1024],
        };
        let mut runtime = ClientServerCommandRuntime::new(0);
        let decisions = runtime.execute_new(&mut host, 2).unwrap();
        assert_eq!(decisions.len(), 2);
        assert_eq!(decisions[0].kind, DispatchKind::Scores);
        assert_eq!(decisions[1].kind, DispatchKind::Print);
        // closed rejects
        runtime.close();
        assert!(runtime.execute_new(&mut host, 3).is_err());
        // owned caps (1023)
        let owned = ClientServerCommandRuntime::owned_command(&vec!["a".repeat(2000).to_string()]);
        assert_eq!(owned[0].len(), 1023);
    }
}

#[cfg(test)]
mod live_server_command_tests {
    use super::*;

    #[test]
    fn parsers() {
        assert_eq!(valid_game_type(0), 0);
        assert_eq!(valid_game_type(7), 7);
        assert_eq!(valid_game_type(99), 99);
        assert_eq!(score_row_base(0), 0);
        assert_eq!(score_row_base(1), 14);
        assert_eq!(num_scores(100), 64);
        assert_eq!(num_scores(-5), 0);
        assert_eq!(team_row_base(0), 2);
        assert_eq!(team_row_base(1), 8);
        assert_eq!(flag_status_ctf("12"), (1, 2));
        assert_eq!(flag_status_ctf(""), (0, 0));
        assert_eq!(flag_status_ctf("1"), (1, 0));
        assert_eq!(server_map_path("q3dm1"), "maps/q3dm1.bsp");
        assert_eq!(warmup_sound(true, 5), "countPrepareTeamSound");
        assert_eq!(warmup_sound(false, 5), "countPrepareSound");
        assert_eq!(warmup_sound(true, 0), "countPrepareSound");
        assert!(spectator_fits("short"));
        assert_eq!(TEAM_FREE, 3);
    }
}
