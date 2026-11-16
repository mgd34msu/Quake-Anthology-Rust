// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 session kernels. Pure core of
//! `src/content/q3/team-arena/session.ts` (g_session.c + TeamCount/PickTeam):
//! team picking, session cvar buffer layout, and client init rules.

pub const MAX_STRING_CHARS: usize = 1024;
pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;
pub const TEAM_NUM_TEAMS: i32 = 4;
pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;
pub const GT_MAX_GAME_TYPE: i32 = 8;
pub const SPECTATOR_NOT: i32 = 0;
pub const SPECTATOR_FREE: i32 = 1;
pub const SPECTATOR_FOLLOW: i32 = 2;
pub const SPECTATOR_SCOREBOARD: i32 = 3;
pub const CONNECTION_DISCONNECTED: i32 = 0;
pub const CONNECTION_CONNECTING: i32 = 1;
pub const CONNECTION_CONNECTED: i32 = 2;

/// Pick the smaller team; ties break towards the team trailing in score,
/// defaulting to blue.
pub fn pick_team(red_count: i32, blue_count: i32, red_score: i32, blue_score: i32) -> i32 {
    if blue_count > red_count {
        TEAM_RED
    } else if red_count > blue_count {
        TEAM_BLUE
    } else if blue_score > red_score {
        TEAM_RED
    } else {
        TEAM_BLUE
    }
}

/// Session cvar buffer: cut at the first NUL and cap at 1023 chars.
pub fn cvar_buffer(value: &str) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul].chars().take(MAX_STRING_CHARS - 1).collect()
}

/// Whether a session buffer holds only byte characters (<= 255).
pub fn cvar_is_bytes(value: &str) -> bool {
    value.chars().all(|c| (c as u32) <= 255)
}

/// Signed byte at an offset (bytes >= 128 wrap negative).
pub fn signed_byte(buffer: &[u8], offset: usize) -> i32 {
    let byte = buffer[offset] as i32;
    if byte < 128 {
        byte
    } else {
        byte - 256
    }
}

/// Session write value: seven space-separated ints.
pub fn session_value(
    team: i32,
    spectator_time: i32,
    spectator_state: i32,
    spectator_client: i32,
    wins: i32,
    losses: i32,
    team_leader: i32,
) -> String {
    format!(
        "{} {} {} {} {} {} {}",
        team, spectator_time, spectator_state, spectator_client, wins, losses, team_leader
    )
}

/// Tournament init team: spectator once two non-spectators exist.
pub fn tournament_team(num_non_spectators: i32) -> i32 {
    if num_non_spectators >= 2 {
        TEAM_SPECTATOR
    } else {
        TEAM_FREE
    }
}

/// Deathmatch init team: spectator once the client cap is reached.
pub fn ffa_team(num_non_spectators: i32, max_game_clients: i32) -> i32 {
    if max_game_clients > 0 && num_non_spectators >= max_game_clients {
        TEAM_SPECTATOR
    } else {
        TEAM_FREE
    }
}

/// Userinfo team value starting with 's' means spectator.
pub fn userinfo_is_spectator(team_value: &str) -> bool {
    team_value.starts_with('s')
}

/// Initial session team without a pick (server paths needing a decision).
/// Returns `None` when the caller must run `pick_team` (team auto-join).
pub fn init_team_decision(
    game_type: i32,
    team_auto_join: bool,
    userinfo_team: &str,
    num_non_spectators: i32,
    max_game_clients: i32,
) -> Option<i32> {
    if game_type >= GT_TEAM {
        if team_auto_join {
            return None;
        }
        return Some(TEAM_SPECTATOR);
    }
    if userinfo_is_spectator(userinfo_team) {
        return Some(TEAM_SPECTATOR);
    }
    if game_type == GT_TOURNAMENT {
        return Some(tournament_team(num_non_spectators));
    }
    Some(ffa_team(num_non_spectators, max_game_clients))
}

/// Whether the session cvar gametype changed (clears session data).
pub fn gametype_changed(previous: i32, current: i32) -> bool {
    previous != current
}

// --- Live layer: GameSessionManager state machine ---
// Port of `GameSessionManager` in `src/content/q3/team-arena/session.ts`
// (`teamCount`/`pickTeam` + `SessionWorldState`/`SessionServices` wiring).
// The TS `SessionDataError` byte-buffer + integer-scan semantics are
// mirrored here; cvar access stays behind the host trait.

use std::collections::HashMap;

/// Session service seam (cvar store + prints).
pub trait SessionServices {
    fn get_session(&self, name: &str) -> String;
    fn set_session(&mut self, name: String, value: String);
    fn print(&mut self, msg: &str);
    fn broadcast_team_change(&mut self, client_num: i32, old_team: i32);
}

/// Per-client session snapshot (the seven ints of `sess`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientSession {
    pub team: i32,
    pub spectator_time: i32,
    pub spectator_state: i32,
    pub spectator_client: i32,
    pub wins: i32,
    pub losses: i32,
    pub team_leader: i32,
}

impl ClientSession {
    pub fn empty() -> Self {
        Self {
            team: TEAM_FREE,
            spectator_time: 0,
            spectator_state: SPECTATOR_NOT,
            spectator_client: 0,
            wins: 0,
            losses: 0,
            team_leader: 0,
        }
    }
}

/// World snapshot the manager mutates (mirror of `SessionWorldState`).
#[derive(Clone, Debug)]
pub struct SessionWorld {
    pub sessions: Vec<ClientSession>,
    /// `pers.connected` per client (`CONNECTION_*` values).
    pub connected: Vec<i32>,
    pub max_clients: usize,
    pub team_scores: [i32; 4],
    pub game_type: i32,
    pub team_auto_join: bool,
    pub max_game_clients: i32,
    pub time: i32,
    pub num_non_spectators: i32,
    pub new_session: bool,
}

impl SessionWorld {
    pub fn new(max_clients: usize) -> Self {
        Self {
            sessions: vec![ClientSession::empty(); max_clients],
            connected: vec![CONNECTION_DISCONNECTED; max_clients],
            max_clients,
            team_scores: [0, 0, 0, 0],
            game_type: GT_FFA,
            team_auto_join: false,
            max_game_clients: 0,
            time: 0,
            num_non_spectators: 0,
            new_session: false,
        }
    }

    pub fn team_count(&self, ignore: i32, team: i32) -> i32 {
        let mut count = 0;
        for idx in 0..self.max_clients {
            if idx as i32 == ignore {
                continue;
            }
            let Some(sess) = self.sessions.get(idx) else {
                continue;
            };
            let connected = self
                .connected
                .get(idx)
                .copied()
                .unwrap_or(CONNECTION_DISCONNECTED);
            if connected == CONNECTION_DISCONNECTED {
                continue;
            }
            if sess.team == team {
                count += 1;
            }
        }
        count
    }

    pub fn pick_team(&self, ignore: i32) -> i32 {
        let blue = self.team_count(ignore, TEAM_BLUE);
        let red = self.team_count(ignore, TEAM_RED);
        if blue > red {
            TEAM_RED
        } else if red > blue {
            TEAM_BLUE
        } else if self.team_scores[TEAM_BLUE as usize] > self.team_scores[TEAM_RED as usize] {
            TEAM_RED
        } else {
            TEAM_BLUE
        }
    }

    pub fn client_at(&self, client_num: i32) -> Result<usize, String> {
        if client_num < 0 || client_num as usize >= self.max_clients {
            return Err(format!("session client {} outside configured clients", client_num));
        }
        Ok(client_num as usize)
    }
}

/// `SessionDataError` equivalent.
#[derive(Debug)]
pub struct SessionDataError(pub String);

impl std::fmt::Display for SessionDataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SessionDataError: {}", self.0)
    }
}

impl std::error::Error for SessionDataError {}

/// Session cvar buffer with byte guard (throws when >255 char).
pub fn cvar_buffer_checked(value: &str) -> Result<String, SessionDataError> {
    let nul = value.find('\0').unwrap_or(value.len());
    let visible = &value[..nul];
    let bounded: String = visible.chars().take(MAX_STRING_CHARS - 1).collect();
    for ch in bounded.chars() {
        if (ch as u32) > 255 {
            return Err(SessionDataError(
                "session cvar must contain byte characters".to_string(),
            ));
        }
    }
    Ok(bounded)
}

/// Checked cvar buffer as code units (one `u8` per char, each <= 255),
/// matching the TS string model where offsets index code units.
fn cvar_code_units(value: &str) -> Result<Vec<u8>, SessionDataError> {
    let checked = cvar_buffer_checked(value)?;
    Ok(checked.chars().map(|c| c as u32 as u8).collect())
}

fn signed_byte_at(units: &[u8], offset: usize) -> i32 {
    let byte = units[offset] as i32;
    if byte < 128 {
        byte
    } else {
        byte - 256
    }
}

/// `gameAtoi` over code units (bg_lib atoi; reads past the end see NUL).
fn game_atoi(units: &[u8]) -> i32 {
    let byte_at = |offset: usize| -> i32 {
        if offset >= units.len() {
            0
        } else {
            signed_byte_at(units, offset)
        }
    };
    let mut offset = 0usize;
    while byte_at(offset) <= 32 && byte_at(offset) != 0 {
        offset += 1;
    }
    if byte_at(offset) == 0 {
        return 0;
    }
    let sign = match byte_at(offset) {
        43 => {
            offset += 1;
            1
        }
        45 => {
            offset += 1;
            -1
        }
        _ => 1,
    };
    let mut value: i32 = 0;
    loop {
        let character = byte_at(offset);
        offset += 1;
        if !(48..=57).contains(&character) {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(character - 48);
    }
    value.wrapping_mul(sign)
}

/// `scanInteger` over code units: the value comes from `gameAtoi`, and the
/// next offset consumes one delimiter (or lands one past the end when the
/// digits run to the buffer end, so a later scan reports truncated data).
fn scan_integer_units(units: &[u8], offset: usize) -> Result<(i32, usize), SessionDataError> {
    if offset > units.len() {
        return Err(SessionDataError(
            "truncated session data scans beyond its terminating NUL".to_string(),
        ));
    }
    let value = game_atoi(&units[offset..]);
    let mut cursor = offset;
    while cursor < units.len() && signed_byte_at(units, cursor) <= 32 {
        cursor += 1;
    }
    if cursor == units.len() {
        return Ok((value, cursor));
    }
    let sign = units[cursor] as i32;
    if sign == 43 || sign == 45 {
        cursor += 1;
    }
    loop {
        if cursor == units.len() {
            return Ok((value, cursor + 1));
        }
        let character = units[cursor] as i32;
        cursor += 1;
        if !(48..=57).contains(&character) {
            return Ok((value, cursor));
        }
    }
}

/// Signed byte at a code-unit offset (buffer must hold byte characters).
pub fn signed_byte_str(buffer: &str, offset: usize) -> Result<i32, SessionDataError> {
    let Some(ch) = buffer.chars().nth(offset) else {
        return Err(SessionDataError(
            "truncated session data scans beyond its terminating NUL".to_string(),
        ));
    };
    let byte = ch as u32 as i32;
    if byte < 128 {
        Ok(byte)
    } else {
        Ok(byte - 256)
    }
}

/// `scanInteger` port. The buffer must hold byte characters (as produced by
/// `cvar_buffer_checked`); offsets index code units, one per char.
/// Returns the parsed value and the next offset.
pub fn scan_integer(buffer: &str, offset: usize) -> Result<(i32, usize), SessionDataError> {
    let mut units = Vec::with_capacity(buffer.len());
    for ch in buffer.chars() {
        let code = ch as u32;
        if code > 255 {
            return Err(SessionDataError(
                "Game numbers require byte characters".to_string(),
            ));
        }
        units.push(code as u8);
    }
    scan_integer_units(&units, offset)
}

/// `GameSessionManager` live manager.
pub struct GameSessionManager<S: SessionServices> {
    pub world: SessionWorld,
    pub services: S,
}

impl<S: SessionServices> GameSessionManager<S> {
    pub fn new(mut world: SessionWorld, services: S) -> Result<Self, String> {
        if world.max_clients > world.sessions.len() {
            return Err("session maxClients exceeds its client storage".to_string());
        }
        if world.team_scores.len() != TEAM_NUM_TEAMS as usize {
            return Err("session team scores require TEAM_NUM_TEAMS slots".to_string())
        }
        // validate all client indices are within
        for i in 0..world.max_clients as i32 {
            let _ = world.client_at(i)?;
        }
        // retain mut for future extension
        let _ = &mut world;
        Ok(Self { world, services })
    }

    /// `writeClient`: formats the seven ints and stores as `session<N>`.
    pub fn write_client(&mut self, client_num: i32) -> Result<(), String> {
        let idx = self.world.client_at(client_num)?;
        let s = &self.world.sessions[idx];
        let value = session_value(
            s.team,
            s.spectator_time,
            s.spectator_state,
            s.spectator_client,
            s.wins,
            s.losses,
            s.team_leader,
        );
        let name = format!("session{}", client_num);
        self.services.set_session(name, value);
        Ok(())
    }

    /// `readClient`: parses the seven ints from `session<N>`.
    pub fn read_client(&mut self, client_num: i32) -> Result<(), SessionDataError> {
        let idx = self
            .world
            .client_at(client_num)
            .map_err(|e| SessionDataError(e))?;
        let name = format!("session{}", client_num);
        let raw = self.services.get_session(&name);
        let units = cvar_code_units(&raw)?;
        // Assignment order mirrors the TS: spectatorTime, spectatorClient,
        // wins and losses land as scanned, so a truncated tail leaves those
        // fields updated; team, spectatorState and teamLeader land last.
        let (session_team, off1) = scan_integer_units(&units, 0)?;
        let (spectator_time, off2) = scan_integer_units(&units, off1)?;
        self.world.sessions[idx].spectator_time = spectator_time;
        let (spectator_state, off3) = scan_integer_units(&units, off2)?;
        let (spectator_client, off4) = scan_integer_units(&units, off3)?;
        self.world.sessions[idx].spectator_client = spectator_client;
        let (wins, off5) = scan_integer_units(&units, off4)?;
        self.world.sessions[idx].wins = wins;
        let (losses, off6) = scan_integer_units(&units, off5)?;
        self.world.sessions[idx].losses = losses;
        let (team_leader, _) = scan_integer_units(&units, off6)?;
        let sess = &mut self.world.sessions[idx];
        sess.team = session_team;
        sess.spectator_state = spectator_state;
        sess.team_leader = team_leader;
        Ok(())
    }

    /// `initializeClient`: picks team / spectator handling then writes.
    pub fn initialize_client(&mut self, client_num: i32, userinfo_team: &str) -> Result<(), String> {
        let idx = self.world.client_at(client_num)?;
        let game_type = self.world.game_type;
        let auto_join = self.world.team_auto_join;
        let n = self.world.num_non_spectators;
        let max_game = self.world.max_game_clients;
        let time = self.world.time;
        let chosen: i32 = if game_type >= GT_TEAM {
            if auto_join {
                let t = self.world.pick_team(-1);
                self.services.broadcast_team_change(client_num, -1);
                t
            } else {
                TEAM_SPECTATOR
            }
        } else if userinfo_is_spectator(userinfo_team) {
            TEAM_SPECTATOR
        } else {
            match game_type {
                GT_TOURNAMENT => tournament_team(n),
                _ => ffa_team(n, max_game),
            }
        };
        let sess = &mut self.world.sessions[idx];
        sess.team = chosen;
        sess.spectator_state = SPECTATOR_FREE;
        sess.spectator_time = time;
        self.write_client(client_num)
    }

    /// `initializeWorld`: gametype change clears session data.
    pub fn initialize_world(&mut self) -> Result<(), SessionDataError> {
        let prev_units = cvar_code_units(&self.services.get_session("session"))?;
        let prev = game_atoi(&prev_units);
        if self.world.game_type != prev {
            self.world.new_session = true;
            self.services.print("Gametype changed, clearing session data.\n");
        }
        Ok(())
    }

    /// `writeWorld`: persists gametype + all `CONNECTED` clients.
    pub fn write_world(&mut self) -> Result<(), String> {
        self.services
            .set_session("session".to_string(), self.world.game_type.to_string());
        for idx in 0..self.world.max_clients as i32 {
            let i = self.world.client_at(idx)?;
            let connected = self
                .world
                .connected
                .get(i)
                .copied()
                .unwrap_or(CONNECTION_DISCONNECTED);
            if connected == CONNECTION_CONNECTED {
                self.write_client(idx)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod live_session_tests {
    use super::*;

    #[derive(Default)]
    struct MemServices {
        store: HashMap<String, String>,
        printed: Vec<String>,
        broadcasts: Vec<(i32, i32)>,
    }
    impl SessionServices for MemServices {
        fn get_session(&self, name: &str) -> String {
            self.store.get(name).cloned().unwrap_or_default()
        }
        fn set_session(&mut self, name: String, value: String) {
            self.store.insert(name, value);
        }
        fn print(&mut self, msg: &str) {
            self.printed.push(msg.to_string());
        }
        fn broadcast_team_change(&mut self, n: i32, old: i32) {
            self.broadcasts.push((n, old));
        }
    }

    #[test]
    fn manager_roundtrip() {
        let mut world = SessionWorld::new(4);
        world.connected = vec![
            CONNECTION_CONNECTED,
            CONNECTION_CONNECTED,
            CONNECTION_DISCONNECTED,
            CONNECTION_DISCONNECTED,
        ];
        world.sessions[0].team = TEAM_RED;
        world.sessions[0].spectator_time = 100;
        world.sessions[0].spectator_client = -1;
        world.sessions[0].wins = 2;
        world.sessions[0].losses = 1;
        let mut mgr = GameSessionManager::new(world, MemServices::default()).unwrap();
        mgr.write_client(0).unwrap();
        let stored = mgr.services.get_session("session0");
        assert_eq!(stored, "1 100 0 -1 2 1 0");
        let mut world2 = SessionWorld::new(4);
        world2.connected = vec![
            CONNECTION_CONNECTED,
            CONNECTION_DISCONNECTED,
            CONNECTION_DISCONNECTED,
            CONNECTION_DISCONNECTED,
        ];
        let mut mgr2 = GameSessionManager::new(world2, MemServices::default()).unwrap();
        mgr2.services.set_session("session1".to_string(), "2 200 1 3 4 5 6".to_string());
        mgr2.read_client(1).unwrap();
        assert_eq!(mgr2.world.sessions[1].team, 2);
        assert_eq!(mgr2.world.sessions[1].wins, 4);
        // byte-guard rejects non-byte cvar
        mgr2.services.set_session("session2".to_string(), "Ā".to_string());
        assert!(mgr2.read_client(2).is_err());
    }

    #[test]
    fn init_and_world() {
        let mut world = SessionWorld::new(3);
        world.game_type = GT_TEAM;
        world.team_auto_join = true;
        world.num_non_spectators = 0;
        world.team_scores = [0, 0, 0, 0];
        world.connected = vec![CONNECTION_DISCONNECTED; 3];
        let mut mgr = GameSessionManager::new(world, MemServices::default()).unwrap();
        // auto-join picks smaller team (blue when tie)
        mgr.initialize_client(0, "r").unwrap();
        assert_eq!(mgr.world.sessions[0].team, TEAM_BLUE);
        assert_eq!(mgr.services.broadcasts.len(), 1);
        assert_eq!(mgr.world.sessions[0].spectator_state, SPECTATOR_FREE);
        mgr.initialize_world().unwrap();
        // gametype 3 vs empty prev (0) triggers new session
        assert!(mgr.world.new_session);
        mgr.write_world().unwrap();
        assert_eq!(mgr.services.get_session("session"), "3");
    }

    #[test]
    fn pick_team_counts() {
        let mut world = SessionWorld::new(4);
        world.connected = vec![
            CONNECTION_CONNECTED,
            CONNECTION_CONNECTED,
            CONNECTION_CONNECTED,
            CONNECTION_DISCONNECTED,
        ];
        world.sessions[0].team = TEAM_RED;
        world.sessions[1].team = TEAM_RED;
        world.sessions[2].team = TEAM_BLUE;
        // ignore 0 -> red 1, blue 1, tie -> blue when scores equal
        assert_eq!(world.pick_team(0), TEAM_BLUE);
        world.team_scores[TEAM_BLUE as usize] = 10;
        assert_eq!(world.pick_team(0), TEAM_RED);
    }
}

#[cfg(test)]
mod q3_session_tests {
    use super::*;

    #[test]
    fn picking() {
        assert_eq!(pick_team(3, 1, 0, 0), TEAM_BLUE);
        assert_eq!(pick_team(1, 3, 0, 0), TEAM_RED);
        assert_eq!(pick_team(2, 2, 5, 9), TEAM_RED);
        assert_eq!(pick_team(2, 2, 9, 5), TEAM_BLUE);
        assert_eq!(pick_team(2, 2, 5, 5), TEAM_BLUE);
    }

    #[test]
    fn buffers() {
        assert_eq!(cvar_buffer("abc\0def"), "abc");
        assert_eq!(cvar_buffer("abc"), "abc");
        assert_eq!(cvar_buffer(&"x".repeat(2000)).len(), 1023);
        assert!(cvar_is_bytes("plain ascii"));
        assert!(!cvar_is_bytes("Ā"));
        assert_eq!(signed_byte(&[127], 0), 127);
        assert_eq!(signed_byte(&[128], 0), -128);
        assert_eq!(signed_byte(&[255], 0), -1);
        assert_eq!(session_value(1, 100, 2, -1, 3, 4, 0), "1 100 2 -1 3 4 0");
    }

    #[test]
    fn init_teams() {
        assert_eq!(tournament_team(0), TEAM_FREE);
        assert_eq!(tournament_team(2), TEAM_SPECTATOR);
        assert_eq!(ffa_team(5, 0), TEAM_FREE);
        assert_eq!(ffa_team(5, 5), TEAM_SPECTATOR);
        assert_eq!(ffa_team(4, 5), TEAM_FREE);
        assert!(userinfo_is_spectator("s"));
        assert!(userinfo_is_spectator("spectator"));
        assert!(!userinfo_is_spectator("b"));
        assert_eq!(GT_TEAM, 3);
        assert_eq!(GT_TOURNAMENT, 1);
        assert_eq!(init_team_decision(GT_TEAM, true, "r", 0, 0), None);
        assert_eq!(init_team_decision(GT_TEAM, false, "r", 0, 0), Some(TEAM_SPECTATOR));
        assert_eq!(init_team_decision(GT_FFA, false, "spectator", 0, 0), Some(TEAM_SPECTATOR));
        assert_eq!(init_team_decision(GT_TOURNAMENT, false, "b", 0, 0), Some(TEAM_FREE));
        assert_eq!(init_team_decision(GT_TOURNAMENT, false, "b", 2, 0), Some(TEAM_SPECTATOR));
        assert_eq!(init_team_decision(GT_SINGLE_PLAYER, false, "b", 5, 5), Some(TEAM_SPECTATOR));
        assert!(!gametype_changed(3, 3));
        assert!(gametype_changed(0, 3));
    }
}

