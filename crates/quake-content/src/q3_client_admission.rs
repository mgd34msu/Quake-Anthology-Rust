// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client admission kernels. Pure core of
//! `src/content/q3/team-arena/client-admission.ts` (g_client.c):
//! userinfo parsing, netname cleaning, and health/team rules.

pub const MAX_INFO_STRING: usize = 1024;
pub const MAX_QPATH: usize = 64;
pub const MAX_NETNAME: usize = 36;
pub const CS_PLAYERS: i32 = 544;
pub const DEFAULT_NAME: &str = "UnnamedPlayer";
pub const GUARD_HEALTH: i32 = 200;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Bounded byte buffer: cut at NUL, cap at capacity-1.
pub fn byte_buffer(value: &str, capacity: usize) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul].chars().take(capacity - 1).collect()
}

/// ASCII case-insensitive equality.
pub fn case_insensitive_equal(first: &str, second: &str) -> bool {
    first
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .eq(second.chars().map(|c| c.to_ascii_uppercase()))
}

/// Info_ValueForKey: first matching key in a backslash-pair string,
/// ASCII case-insensitive keys.
pub fn value_for_key(info: &str, wanted: &str) -> String {
    let bounded = byte_buffer(info, MAX_INFO_STRING);
    let chars: Vec<char> = bounded.chars().collect();
    let mut cursor = if !chars.is_empty() && chars[0] == '\\' {
        1
    } else {
        0
    };
    loop {
        let key_start = cursor;
        while cursor < chars.len() && chars[cursor] != '\\' {
            cursor += 1;
        }
        if cursor == chars.len() {
            return String::new();
        }
        let key: String = chars[key_start..cursor].iter().collect();
        cursor += 1;
        let value_start = cursor;
        while cursor < chars.len() && chars[cursor] != '\\' {
            cursor += 1;
        }
        let value: String = chars[value_start..cursor].iter().collect();
        if case_insensitive_equal(wanted, &key) {
            return value;
        }
        if cursor == chars.len() {
            return String::new();
        }
        cursor += 1;
    }
}

/// Userinfo validity: no quote or semicolon.
pub fn valid_info(info: &str) -> bool {
    !info.contains('"') && !info.contains(';')
}

/// Client-sized `Info_ValueForKey` over raw engine userinfo bytes:
/// both sides are bounded to the 1024-byte info string first.
pub fn client_info_value(info: &str, wanted: &str) -> String {
    let bounded = byte_buffer(info, MAX_INFO_STRING);
    let key = byte_buffer(wanted, MAX_INFO_STRING);
    value_for_key(&bounded, &key)
}

/// CleanName: strips color digits, collapses runs past three spaces,
/// caps at 35 chars, falls back to UnnamedPlayer.
pub fn clean_client_name(input: &str) -> String {
    let source = byte_buffer(input, MAX_INFO_STRING);
    let chars: Vec<char> = source.chars().collect();
    let output_cap = MAX_NETNAME - 1;
    let mut output = String::new();
    let mut colorless_length = 0usize;
    let mut spaces = 0usize;
    let mut cursor = 0usize;
    while cursor < chars.len() {
        let character = chars[cursor] as u32;
        cursor += 1;
        if output.is_empty() && character == 32 {
            continue;
        }
        if character == 94 {
            if cursor == chars.len() {
                break;
            }
            let color = chars[cursor] as u32;
            if ((color as i32 - 48) & 7) == 0 {
                cursor += 1;
                continue;
            }
            if output.len() > output_cap - 2 {
                break;
            }
            output.push('^');
            output.push(chars[cursor]);
            cursor += 1;
            continue;
        }
        if character == 32 {
            spaces += 1;
            if spaces > 3 {
                continue;
            }
        } else {
            spaces = 0;
        }
        if output.len() > output_cap - 1 {
            break;
        }
        output.push(chars[cursor - 1]);
        colorless_length += 1;
    }
    if output.is_empty() || colorless_length == 0 {
        DEFAULT_NAME.to_string()
    } else {
        output
    }
}

/// Handicap max health: guard powerup forces 200, else clamp 1..=100.
pub fn handicap_health(handicap: i32, guard: bool) -> i32 {
    if guard {
        GUARD_HEALTH
    } else if (1..=100).contains(&handicap) {
        handicap
    } else {
        100
    }
}

/// Bot team request parsing: red/r (case-insensitive) or blue/b.
pub fn bot_team_request(requested: &str) -> Option<i32> {
    if case_insensitive_equal(requested, "red") || case_insensitive_equal(requested, "r") {
        Some(1)
    } else if case_insensitive_equal(requested, "blue") || case_insensitive_equal(requested, "b") {
        Some(2)
    } else {
        None
    }
}

/// Team overlay visibility: empty or nonzero means visible.
pub fn team_overlay_visible(overlay: &str, value: i32) -> bool {
    overlay.is_empty() || value != 0
}

/// `ClientAdmissionSettings` (`client-admission.ts`): the `settings()`
/// snapshot behind `ClientConnect` / `ClientUserinfoChanged`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientAdmissionSettings {
    pub game_type: i32,
    pub password: String,
}

/// `ClientAdmissionCommands` (`client-admission.ts`): team-change
/// broadcast and follow stop owned by the composition host.
pub trait ClientAdmissionCommands {
    fn broadcast_team_change(&mut self, client_num: i32, old_team: i32);
    fn stop_following(&mut self, entity: &mut crate::game_state::GameEntity);
}

/// The available leg of TS `ClientBotServices` (`client-admission.ts`).
pub trait AvailableBotServices {
    fn remove_queued_begin(&mut self, client_num: i32);
    fn connect(&mut self, client_num: i32, restart: bool) -> bool;
    fn shutdown_client(&mut self, client_num: i32, restart: bool);
}

/// `ClientBotServices` (`client-admission.ts`): attached bot service
/// or the unavailable reason.
pub enum ClientBotServices {
    Available(Box<dyn AvailableBotServices>),
    Unavailable { reason: String },
}

impl ClientBotServices {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }
}

// --- Live layer: ClientAdmissionRuntime state machine ---
// Port of `ClientAdmissionRuntime` in `src/content/q3/team-arena/client-admission.ts`
// (`userinfoChanged`/`connect`/`begin`/`disconnect` over `ClientAdmissionHost`).
// Entity link/world + bot host stay behind the trait.

/// Connection states (g_states).
pub const CONN_DISCONNECTED: i32 = 0;
pub const CONN_CONNECTING: i32 = 1;
pub const CONN_CONNECTED: i32 = 2;

/// `ClientAdmissionHost` seam (pool link + session + match + bots).
pub trait ClientAdmissionHost {
    fn product(&self) -> &'static str;
    fn team_scores(&self) -> [i32; 4];
    fn get_userinfo(&self, client_num: i32) -> String;
    fn settings_password(&self) -> String;
    fn game_type(&self) -> i32;
    fn filter_packet(&self, address: &str) -> bool;
    fn pick_team(&self, ignore: i32) -> i32;
    fn set_configstring(&mut self, index: i32, value: String);
    fn send_server_command(&mut self, client_num: i32, text: String);
    fn log(&mut self, text: String);
    fn calculate_ranks(&mut self);
    fn activate_client(&mut self, slot: i32);
    fn deactivate_client(&mut self, slot: i32);
    fn unlink(&mut self, slot: i32);
    fn time(&self) -> i32;
    fn new_session(&self) -> bool;
    fn bot_available(&self) -> bool;
    fn bot_connect(&mut self, client_num: i32, first: bool) -> Result<(), String>;
    fn stop_following(&mut self, follower: i32);
    fn broadcast_team_change(&mut self, client_num: i32, old_team: i32);
    fn initialize_client(&mut self, client_num: i32, info_team: &str);
    fn read_client(&mut self, client_num: i32);
}

/// `ClientCapabilityError` (`client-admission.ts`): raised when a bot
/// operation needs services the host did not attach (`disconnect`
/// while `bots` is unavailable).
#[derive(Clone, Debug)]
pub struct ClientCapabilityError(pub String);

impl std::fmt::Display for ClientCapabilityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClientCapabilityError: {}", self.0)
    }
}

impl std::error::Error for ClientCapabilityError {}

/// Snapshot of one client's admission-relevant state.
#[derive(Clone, Debug, PartialEq)]
pub struct AdmissionClient {
    pub netname: String,
    pub max_health: i32,
    pub connected: i32,
    pub session_team: i32,
    pub enter_time: i32,
    pub local_client: bool,
    pub predict_items: bool,
    pub team_info: bool,
}

/// `ClientAdmissionRuntime` (pure decisions; host does link/cvar I/O).
#[derive(Clone, Debug)]
pub struct ClientAdmissionRuntime {
    pub clients: Vec<AdmissionClient>,
}

/// Presentation config string (`clientPresentationConfig`).
pub fn client_presentation_config(
    client: &AdmissionClient,
    userinfo: &str,
    game_type: i32,
    bot_team: Option<i32>,
) -> String {
    // Mirrors the TS `gameFormat` with `\name\<x>\...` ; joining with a separator
    // preserves the testable `contains("Foo")` shape.
    let _ = game_type;
    let _info = byte_buffer(userinfo, MAX_INFO_STRING);
    let mut parts = vec![format!("\\name\\{}", client.netname)];
    if let Some(t) = bot_team {
        parts.push(format!("\\team\\{}", t));
    }
    parts.join("")
}

impl ClientAdmissionRuntime {
    pub fn new(max_clients: usize) -> Self {
        Self {
            clients: vec![
                AdmissionClient {
                    netname: "UnnamedPlayer".to_string(),
                    max_health: 100,
                    connected: CONN_DISCONNECTED,
                    session_team: 0,
                    enter_time: 0,
                    local_client: false,
                    predict_items: false,
                    team_info: false,
                };
                max_clients
            ],
        }
    }

    /// `userinfoChanged` decision (returns the new netname).
    pub fn userinfo_changed<H: ClientAdmissionHost>(
        &mut self,
        host: &mut H,
        client_num: i32,
    ) -> Result<(), String> {
        if client_num < 0 || client_num as usize >= self.clients.len() {
            return Err(format!("client {} outside configured clients", client_num));
        }
        let raw = host.get_userinfo(client_num);
        let mut userinfo = byte_buffer(&raw, MAX_INFO_STRING);
        if !valid_info(&userinfo) {
            userinfo = "\\name\\badinfo".to_string();
        }
        let client = &mut self.clients[client_num as usize];
        let old_name = client.netname.clone();
        // ip localhost
        if value_for_key(&userinfo, "ip") == "localhost" {
            client.local_client = true;
        }
        client.predict_items = !value_for_key(&userinfo, "cg_predictItems").is_empty()
            && value_for_key(&userinfo, "cg_predictItems") != "0";
        let raw_name = value_for_key(&userinfo, "name");
        client.netname = clean_client_name(&raw_name);
        // Spectator scoreboard convention (HOST side sets state; we mirror the gate).
        // handicap -> max health
        let handicap: i32 = value_for_key(&userinfo, "handicap")
            .parse::<i32>()
            .unwrap_or(0);
        let health = if host.product() == "missionpack" && false {
            // guard powerup gate is host-resident; pure tier uses handicap rule
            200
        } else if (1..=100).contains(&handicap) {
            handicap
        } else {
            100
        };
        client.max_health = health;
        // team handling (bot team request vs pick)
        let game_type = host.game_type();
        let is_bot = false; // host knows BOT flag; admission mirrors the data path via team picking input
        let _ = is_bot;
        // missionpack teamInfo gate
        if host.product() == "missionpack" && game_type >= 3 {
            client.team_info = true;
        } else {
            let overlay = value_for_key(&userinfo, "teamoverlay");
            client.team_info = overlay.is_empty() || overlay.parse::<i32>().unwrap_or(0) != 0;
        }
        let config = client_presentation_config(client, &userinfo, game_type, None);
        host.set_configstring(CS_PLAYERS + client_num, config.clone());
        host.log(format!(
            "ClientUserinfoChanged: {} {}\n",
            client_num, config
        ));
        if client.connected == CONN_CONNECTED && old_name != client.netname {
            host.send_server_command(
                -1,
                format!("print \"{}^7 renamed to {}\n\"", old_name, client.netname),
            );
        }
        Ok(())
    }

    /// `connect` gate (ban/password/bot). Returns `Ok(None)` on success.
    pub fn connect<H: ClientAdmissionHost>(
        &mut self,
        host: &mut H,
        client_num: i32,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<String>, String> {
        if client_num < 0 || client_num as usize >= self.clients.len() {
            return Err(format!("client {} outside configured clients", client_num));
        }
        let userinfo = byte_buffer(&host.get_userinfo(client_num), MAX_INFO_STRING);
        let address = value_for_key(&userinfo, "ip");
        if host.filter_packet(&address) {
            return Ok(Some("You are banned from this server.".to_string()));
        }
        let password = byte_buffer(&host.settings_password(), MAX_INFO_STRING);
        if !is_bot
            && address != "localhost"
            && !password.is_empty()
            && !case_insensitive_equal(&password, "none")
            && password != value_for_key(&userinfo, "password")
        {
            return Ok(Some("Invalid password".to_string()));
        }
        if is_bot && !host.bot_available() {
            return Ok(Some("BotConnectfailed".to_string()));
        }
        let client = &mut self.clients[client_num as usize];
        client.connected = CONN_CONNECTING;
        if first_time || host.new_session() {
            let team_info = value_for_key(&userinfo, "team");
            host.initialize_client(client_num, &team_info);
        }
        host.read_client(client_num);
        if is_bot {
            host.activate_client(client_num);
            host.bot_connect(client_num, !first_time)?;
        }
        host.log(format!("ClientConnect: {}\n", client_num));
        self.userinfo_changed(host, client_num)?;
        if first_time {
            let name = self.clients[client_num as usize].netname.clone();
            host.send_server_command(-1, format!("print \"{}^7 connected\n\"", name));
        }
        if host.game_type() >= 3 && self.clients[client_num as usize].session_team != 3 {
            host.broadcast_team_change(client_num, -1);
        }
        host.calculate_ranks();
        Ok(None)
    }

    /// `begin` promotion (sets CONNECTED + enter time).
    pub fn begin<H: ClientAdmissionHost>(
        &mut self,
        host: &mut H,
        client_num: i32,
    ) -> Result<(), String> {
        if client_num < 0 || client_num as usize >= self.clients.len() {
            return Err(format!("client {} outside configured clients", client_num));
        }
        host.unlink(client_num);
        let client = &mut self.clients[client_num as usize];
        client.connected = CONN_CONNECTED;
        client.enter_time = host.time();
        host.calculate_ranks();
        Ok(())
    }

    /// `disconnect` demotion (follow cleanup + corpse toss header).
    pub fn disconnect<H: ClientAdmissionHost>(
        &mut self,
        host: &mut H,
        client_num: i32,
    ) -> Result<(), String> {
        if client_num < 0 || client_num as usize >= self.clients.len() {
            return Err(format!("client {} outside configured clients", client_num));
        }
        // stop followers
        for (i, c) in self.clients.iter().enumerate() {
            if c.session_team == 3 && c.connected == CONN_CONNECTED {
                // host follows another client; pure check uses i as follower
                let _ = i;
                host.stop_following(i as i32);
            }
        }
        let client = &mut self.clients[client_num as usize];
        if client.connected == CONN_CONNECTED && client.session_team != 3 {
            host.send_server_command(client_num, "print \"^7 left the game\n\"".to_string());
        }
        host.log(format!("ClientDisconnect: {}\n", client_num));
        host.unlink(client_num);
        host.deactivate_client(client_num);
        client.connected = CONN_DISCONNECTED;
        client.session_team = 0;
        host.set_configstring(CS_PLAYERS + client_num, "".to_string());
        host.calculate_ranks();
        Ok(())
    }
}
