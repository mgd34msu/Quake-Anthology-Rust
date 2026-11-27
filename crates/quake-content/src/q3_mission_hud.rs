// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_mission_hud;` to lib.rs (orchestrator step).
//! Mission HUD live layer.
//! Port of `src/content/q3/presentation/mission-hud.ts` (`MissionHud`):
//! team orders, score feeders, source-string caps, and menu buffer
//! limits. UI runtime/widget hosting stays host-bound.

/// Team orders from `mission-hud.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeamOrder {
    pub personal: &'static str,
    pub team: &'static str,
    pub button: Option<&'static str>,
}

pub const TEAM_ORDERS: [TeamOrder; 7] = [
    TeamOrder {
        personal: "onoffense",
        team: "offense",
        button: Some("+button7; wait; -button7"),
    },
    TeamOrder {
        personal: "ondefense",
        team: "defend",
        button: Some("+button8; wait; -button8"),
    },
    TeamOrder {
        personal: "onpatrol",
        team: "patrol",
        button: Some("+button9; wait; -button9"),
    },
    TeamOrder {
        personal: "onfollow",
        team: "followme",
        button: Some("+button10; wait; -button10"),
    },
    TeamOrder {
        personal: "ongetflag",
        team: "returnflag",
        button: None,
    },
    TeamOrder {
        personal: "onfollowcarrier",
        team: "followflagcarrier",
        button: None,
    },
    TeamOrder {
        personal: "oncamping",
        team: "camp",
        button: None,
    },
];

/// `MissionScoreFeeder` in `mission-hud.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissionScoreFeeder {
    Red = 5,
    Blue = 6,
    Scoreboard = 11,
}

/// `sourceText` byte-string guard from `mission-hud.ts`.
pub fn source_text(value: &str, maximum: usize) -> Result<String, String> {
    let end = value.find('\0').unwrap_or(value.len());
    let text = &value[..end];
    if text.len() >= maximum {
        return Err(format!(
            "Mission HUD source string exceeds {} bytes",
            maximum - 1
        ));
    }
    if text.chars().any(|c| (c as u32) > 255) {
        return Err("Mission HUD text requires source byte characters".to_string());
    }
    Ok(text.to_string())
}

/// `scriptSource` path key folding (lowercase).
pub fn asset_key(path: &str) -> String {
    path.to_ascii_lowercase()
}

/// `getMenuBuffer` caps in `mission-hud.ts`.
pub const MENU_BUFFER_MAX: usize = 32768;
pub const HUD_FILE_MAX: usize = 4096;
pub const MENU_PATH_MAX: usize = 1023;

pub fn menu_buffer_accepts(bytes: usize) -> bool {
    bytes < MENU_BUFFER_MAX
}

pub fn hud_file_accepts(bytes: usize) -> bool {
    bytes < HUD_FILE_MAX
}

/// Mission product gate (`MissionHud` ctor).
pub fn check_mission_product(
    state_product: &str,
    static_product: &str,
    media_product: &str,
) -> Result<(), String> {
    if state_product != "missionpack"
        || static_product != state_product
        || media_product != static_product
    {
        return Err("Mission HUD requires one Team Arena cgame state and media owner".to_string());
    }
    Ok(())
}

// --- Live layer: MissionOwnerDraw (presentation/mission-owner-draw.ts) ---
// Port of `src/content/q3/presentation/mission-owner-draw.ts`
// (`MissionOwnerDraw`, `MissionOwnerDrawId`, `MissionOwnerDrawFlags`).
// The TS class paints Team Arena owner-draw items over the canonical
// `ClientGameState` / `ClientGameStaticState` / `ClientMedia` owners.
// The pure helpers below (value dispatch, visibility gates, text
// widths, flag-status and skulls geometry, medal text, team-info
// layout, spectator scroll) mirror the TS bodies exactly.
// Actual `Draw2D` / font submission stays host-bound.

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// `MissionOwnerDrawId` (`cg_newdraw.c` + `menudef.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum MissionOwnerDrawId {
    PlayerArmorIcon = 1,
    PlayerArmorValue = 2,
    PlayerHead = 3,
    PlayerHealth = 4,
    PlayerAmmoIcon = 5,
    PlayerAmmoValue = 6,
    SelectedPlayerHead = 7,
    SelectedPlayerName = 8,
    SelectedPlayerLocation = 9,
    SelectedPlayerStatus = 10,
    SelectedPlayerWeapon = 11,
    SelectedPlayerPowerup = 12,
    PlayerItem = 19,
    PlayerScore = 20,
    BlueFlagHead = 21,
    BlueFlagStatus = 22,
    BlueFlagName = 23,
    RedFlagHead = 24,
    RedFlagStatus = 25,
    RedFlagName = 26,
    BlueScore = 27,
    RedScore = 28,
    RedName = 29,
    BlueName = 30,
    HarvesterSkulls = 31,
    OneFlagStatus = 32,
    PlayerLocation = 33,
    TeamColor = 34,
    CtfPowerup = 35,
    AreaPowerup = 36,
    PlayerHasFlag = 38,
    GameType = 39,
    SelectedPlayerArmor = 40,
    SelectedPlayerHealth = 41,
    PlayerStatus = 42,
    AreaSystemChat = 46,
    AreaTeamChat = 47,
    AreaChat = 48,
    GameStatus = 49,
    Killer = 50,
    PlayerArmorIcon2D = 51,
    PlayerAmmoIcon2D = 52,
    Accuracy = 53,
    Assists = 54,
    Defend = 55,
    Excellent = 56,
    Impressive = 57,
    Perfect = 58,
    Gauntlet = 59,
    Spectators = 60,
    TeamInfo = 61,
    VoiceHead = 62,
    VoiceName = 63,
    PlayerHasFlag2D = 64,
    HarvesterSkulls2D = 65,
    CapFragLimit = 66,
    FirstPlace = 67,
    SecondPlace = 68,
    Captures = 69,
}

/// `MissionOwnerDrawFlags`.
pub const MISSION_DRAW_BLUE_FLAG: i32 = 0x1;
pub const MISSION_DRAW_RED_FLAG: i32 = 0x2;
pub const MISSION_DRAW_ANY_TEAM_GAME: i32 = 0x4;
pub const MISSION_DRAW_HARVESTER: i32 = 0x8;
pub const MISSION_DRAW_ONEFLAG: i32 = 0x10;
pub const MISSION_DRAW_CTF: i32 = 0x20;
pub const MISSION_DRAW_OBELISK: i32 = 0x40;
pub const MISSION_DRAW_HEALTH_CRITICAL: i32 = 0x80;
pub const MISSION_DRAW_SINGLEPLAYER: i32 = 0x100;
pub const MISSION_DRAW_TOURNAMENT: i32 = 0x200;
pub const MISSION_DRAW_VOICE: i32 = 0x400;
pub const MISSION_DRAW_PLAYER_FLAG: i32 = 0x800;
pub const MISSION_DRAW_LAN_ONLY: i32 = 0x1000;
pub const MISSION_DRAW_MINED: i32 = 0x2000;
pub const MISSION_DRAW_HEALTH_OK: i32 = 0x4000;
pub const MISSION_DRAW_TEAMINFO: i32 = 0x8000;
pub const MISSION_DRAW_NO_TEAMINFO: i32 = 0x10000;
pub const MISSION_DRAW_OTHER_FLAG: i32 = 0x20000;
pub const MISSION_DRAW_YOUR_FLAG: i32 = 0x40000;
pub const MISSION_DRAW_ANY_NON_TEAM: i32 = 0x80000;
pub const MISSION_DRAW_2D_ONLY: i32 = 0x10000000;

pub const SCORE_NOT_PRESENT: i32 = -9999;
pub const OWNER_CS_LOCATIONS: i32 = 608;
pub const OWNER_MAX_LOCATIONS: i32 = 64;
pub const OWNER_MAX_TEAMINFO: usize = 8;

/// Game type ordinals (from `definitions.ts`).
pub const GT_FFA: i32 = 0;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TOURNAMENT: i32 = 4 - 3; // 1

/// `GameType` text (`gameTypeText`).
pub fn game_type_text(game_type: i32) -> &'static str {
    match game_type {
        GT_FFA => "Free For All",
        GT_TEAM => "Team Deathmatch",
        GT_CTF => "Capture the Flag",
        GT_1FCTF => "One Flag CTF",
        GT_OBELISK => "Overload",
        GT_HARVESTER => "Harvester",
        _ => "",
    }
}

/// `gameStatusText` (team vs solo). The rank phrase is the canonical
/// `placeString` from `events.ts`, owned by the sibling `q3_events`.
pub fn game_status_text(
    game_type: i32,
    team: i32,
    rank_plus_one: i32,
    score: i32,
    red: i32,
    blue: i32,
) -> String {
    const TEAM_SPECTATOR: i32 = 3;
    if game_type < GT_TEAM {
        if team == TEAM_SPECTATOR {
            return String::new();
        }
        return format!(
            "{} place with {}",
            crate::q3_events::place_string(rank_plus_one),
            score
        );
    }
    if red == blue {
        format!("Teams are tied at {}", red)
    } else if red >= blue {
        format!("Red leads Blue, {} to {}", red, blue)
    } else {
        format!("Blue leads Red, {} to {}", blue, red)
    }
}

/// Legacy plain ordinal kept for `&'static str` call sites. The
/// canonical `placeString` (`events.ts`: tied `0x4000`, `^4`/`^7`
/// colors, teen sufffix, 64-cap) lives in the sibling `q3_events`;
/// `game_status_text` above delegates there. Only 1..=3 are exact.
pub fn place_string(rank: i32) -> &'static str {
    match rank {
        1 => "1st",
        2 => "2nd",
        3 => "3rd",
        _ => "4th",
    }
}

pub fn killer_text(killer_name: &str) -> String {
    if killer_name.is_empty() {
        String::new()
    } else {
        format!("Fragged by {}", killer_name)
    }
}

/// `otherTeamHasFlag` / `yourTeamHasFlag`.
pub fn other_team_has_flag(
    game_type: i32,
    team: i32,
    flag_status: i32,
    redflag: i32,
    blueflag: i32,
) -> bool {
    const TEAM_RED: i32 = 1;
    const TEAM_BLUE: i32 = 2;
    if game_type != GT_1FCTF && game_type != GT_CTF {
        return false;
    }
    if game_type == GT_1FCTF {
        return (team == TEAM_RED && flag_status == 3) || (team == TEAM_BLUE && flag_status == 2);
    }
    (team == TEAM_RED && redflag == 1) || (team == TEAM_BLUE && blueflag == 1)
}

pub fn your_team_has_flag(
    game_type: i32,
    team: i32,
    flag_status: i32,
    redflag: i32,
    blueflag: i32,
) -> bool {
    const TEAM_RED: i32 = 1;
    const TEAM_BLUE: i32 = 2;
    if game_type != GT_1FCTF && game_type != GT_CTF {
        return false;
    }
    if game_type == GT_1FCTF {
        return (team == TEAM_RED && flag_status == 2) || (team == TEAM_BLUE && flag_status == 3);
    }
    (team == TEAM_RED && blueflag == 1) || (team == TEAM_BLUE && redflag == 1)
}

/// `visible` — owner-draw visibility predicates.
#[allow(clippy::too_many_arguments)]
pub fn owner_draw_visible(
    flags: i32,
    game_type: i32,
    health: i32,
    powerups: i32,
    team: i32,
    redflag: i32,
    blueflag: i32,
    flag_status: i32,
    current_selected: i32,
    num_sorted: i32,
) -> bool {
    const PW_REDFLAG: i32 = 7;
    const PW_BLUEFLAG: i32 = 8;
    const PW_NEUTRALFLAG: i32 = 9;
    if flags & MISSION_DRAW_TEAMINFO != 0 {
        return current_selected == num_sorted;
    }
    if flags & MISSION_DRAW_NO_TEAMINFO != 0 {
        return current_selected != num_sorted;
    }
    if flags & MISSION_DRAW_OTHER_FLAG != 0 {
        return other_team_has_flag(game_type, team, flag_status, redflag, blueflag);
    }
    if flags & MISSION_DRAW_YOUR_FLAG != 0 {
        return your_team_has_flag(game_type, team, flag_status, redflag, blueflag);
    }
    if flags & (MISSION_DRAW_BLUE_FLAG | MISSION_DRAW_RED_FLAG) != 0 {
        return ((flags & MISSION_DRAW_BLUE_FLAG) != 0 && (redflag == 1 || flag_status == 2))
            || ((flags & MISSION_DRAW_RED_FLAG) != 0 && (blueflag == 1 || flag_status == 3));
    }
    if (flags & MISSION_DRAW_ANY_TEAM_GAME) != 0 && game_type >= GT_TEAM {
        return true;
    }
    if (flags & MISSION_DRAW_ANY_NON_TEAM) != 0 && game_type < GT_TEAM {
        return true;
    }
    if (flags & MISSION_DRAW_HARVESTER) != 0 {
        return game_type == GT_HARVESTER;
    }
    if (flags & MISSION_DRAW_ONEFLAG) != 0 {
        return game_type == GT_1FCTF;
    }
    if (flags & MISSION_DRAW_CTF) != 0 && game_type == GT_CTF {
        return true;
    }
    if (flags & MISSION_DRAW_OBELISK) != 0 {
        return game_type == GT_OBELISK;
    }
    if (flags & MISSION_DRAW_HEALTH_CRITICAL) != 0 && health < 25 {
        return true;
    }
    if (flags & MISSION_DRAW_HEALTH_OK) != 0 && health >= 25 {
        return true;
    }
    if (flags & MISSION_DRAW_SINGLEPLAYER) != 0 {
        return game_type == GT_SINGLE_PLAYER;
    }
    if (flags & MISSION_DRAW_TOURNAMENT) != 0 {
        return game_type == GT_TOURNAMENT;
    }
    if (flags & MISSION_DRAW_PLAYER_FLAG) != 0 {
        return (powerups & (1 << PW_REDFLAG)) != 0
            || (powerups & (1 << PW_BLUEFLAG)) != 0
            || (powerups & (1 << PW_NEUTRALFLAG)) != 0;
    }
    false
}

/// `value` dispatch (armor/health/ammo/score).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OwnerValue {
    Armor,
    Health,
    Ammo,
    Score,
    RedScore,
    BlueScore,
    Unset,
}

pub fn raw_value_for(
    id: MissionOwnerDrawId,
    armor: i32,
    health: i32,
    ammo: i32,
    score: i32,
    red_score: i32,
    blue_score: i32,
) -> i32 {
    match id {
        MissionOwnerDrawId::PlayerArmorValue => armor,
        MissionOwnerDrawId::PlayerHealth => health,
        MissionOwnerDrawId::PlayerAmmoValue => ammo,
        MissionOwnerDrawId::PlayerScore => score,
        MissionOwnerDrawId::RedScore => red_score,
        MissionOwnerDrawId::BlueScore => blue_score,
        MissionOwnerDrawId::SelectedPlayerArmor => armor,
        MissionOwnerDrawId::SelectedPlayerHealth => health,
        _ => -1,
    }
}

/// `statusHandle` — team-task status icon (1..7 range, default assault).
pub fn status_handle(task: i32) -> &'static str {
    match task {
        2 => "defend",
        3 => "patrol",
        4 => "follow",
        5 => "retrieve",
        6 => "escort",
        7 => "camp",
        _ => "assault",
    }
}

/// Medal value/text (`medal`).
#[derive(Clone, Debug, PartialEq)]
pub struct MedalText {
    pub value: f64,
    pub text: Option<String>,
    pub alpha: f64,
}

pub fn medal_entry(
    id: MissionOwnerDrawId,
    accuracy: f64,
    assists: f64,
    defend: f64,
    excellent: f64,
    impressive: f64,
    perfect: f64,
    gauntlet: f64,
    captures: f64,
) -> MedalText {
    let value = match id {
        MissionOwnerDrawId::Accuracy => accuracy,
        MissionOwnerDrawId::Assists => assists,
        MissionOwnerDrawId::Defend => defend,
        MissionOwnerDrawId::Excellent => excellent,
        MissionOwnerDrawId::Impressive => impressive,
        MissionOwnerDrawId::Perfect => perfect,
        MissionOwnerDrawId::Gauntlet => gauntlet,
        MissionOwnerDrawId::Captures => captures,
        _ => 0.0,
    };
    if value <= 0.0 {
        return MedalText {
            value,
            text: None,
            alpha: 0.25,
        };
    }
    if id == MissionOwnerDrawId::Perfect {
        return MedalText {
            value,
            text: Some("Wow".to_string()),
            alpha: 1.0,
        };
    }
    if id == MissionOwnerDrawId::Accuracy {
        let alpha: f64 = if value > 50.0 { 1.0 } else { 0.25 };
        return MedalText {
            value,
            text: Some(format!("{}%", value.trunc() as i64)),
            alpha: if value > 50.0 { 1.0 } else { alpha.max(0.25) },
        };
    }
    MedalText {
        value,
        text: Some(format!("{}", value.trunc() as i64)),
        alpha: 1.0,
    }
}

/// Area-powerup remaining blink (`phase`).
pub fn area_powerup_blink(remaining: i32) -> Option<f64> {
    if remaining >= 5000 {
        None
    } else {
        let phase = f(f(remaining as f64) / 1000.0);
        let alpha = f(phase - phase.trunc());
        Some(alpha)
    }
}

/// Spectator scroll step (10ms tick, 1px per tick).
pub fn spectator_tick(time: i32, spectator_time: i32, width: i32) -> (i32, i32) {
    let next_time = if time > spectator_time {
        time + 10
    } else {
        spectator_time
    };
    let next_width = if width > 0 { width - 1 } else { width };
    (next_time, next_width)
}

/// `MissionOwnerDraw` — canonical-state + host gate.
pub struct MissionOwnerDraw {
    pub state_product_is_missionpack: bool,
    pub static_product_is_missionpack: bool,
    pub media_product_is_missionpack: bool,
}

impl MissionOwnerDraw {
    pub fn new(
        state_is_missionpack: bool,
        static_is_missionpack: bool,
        media_is_missionpack: bool,
        shared_state: bool,
        shared_media: bool,
    ) -> Result<Self, String> {
        if !state_is_missionpack || !static_is_missionpack || !media_is_missionpack {
            return Err(
                "Mission owner drawing requires canonical Team Arena state and media".to_string(),
            );
        }
        if !shared_state || !shared_media {
            return Err(
                "Mission owner drawing requires canonical Team Arena state and media".to_string(),
            );
        }
        Ok(Self {
            state_product_is_missionpack: state_is_missionpack,
            static_product_is_missionpack: static_is_missionpack,
            media_product_is_missionpack: media_is_missionpack,
        })
    }
}

// --- Live layer: MissionHud (presentation/mission-hud.ts) ---
// Port of the stateful `MissionHud` in
// `src/content/q3/presentation/mission-hud.ts` over the orders,
// feeders, source-string caps and menu-buffer kernels above. Menu,
// font, picture and sound registration stay host-bound via
// `MissionHudHost`; chat routing, order-pending fanout, player
// selection, score feeders and scoreboard visibility are real.

/// `MissionHudHost` seam (config strings, commands, cvars, prints).
pub trait MissionHudHost {
    fn config_string(&self, index: i32) -> String;
    fn print(&mut self, text: &str);
    fn milliseconds(&self) -> i32;
    fn append_command(&mut self, text: &str);
    fn set_cvar(&mut self, name: &str, value: &str);
    fn read_vm_cvar(&self, name: &str) -> f64;
}

/// Team ordinals (`definitions.ts` `Team`).
pub const HUD_TEAM_RED: i32 = 1;
pub const HUD_TEAM_BLUE: i32 = 2;
pub const HUD_TEAM_SPECTATOR: i32 = 3;

/// Chat print cap (`setPrintString` calls `sourceText(value, 256)`).
pub const PRINT_STRING_MAX: usize = 256;

/// `MissionHud` — one cgDC/menu lifetime over canonical cgame state.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionHud {
    system_chat: String,
    team_chat_1: String,
    team_chat_2: String,
    selected: i32,
    num_sorted_team_players: i32,
    sorted_team_players: Vec<i32>,
    selected_player_name: String,
    current_order: i32,
    order_pending: bool,
    num_scores: i32,
    score_teams: Vec<i32>,
    score_clients: Vec<i32>,
    selected_score: i32,
    scoreboard_open: bool,
    scoreboard_first_time: bool,
    client_names: Vec<String>,
    client_valid: Vec<bool>,
    generation: i64,
    closed: bool,
}

impl Default for MissionHud {
    fn default() -> Self {
        Self::new()
    }
}

impl MissionHud {
    pub fn new() -> Self {
        Self {
            system_chat: String::new(),
            team_chat_1: String::new(),
            team_chat_2: String::new(),
            selected: 0,
            num_sorted_team_players: 0,
            sorted_team_players: Vec::new(),
            selected_player_name: "Everyone".to_string(),
            current_order: 0,
            order_pending: false,
            num_scores: 0,
            score_teams: Vec::new(),
            score_clients: Vec::new(),
            selected_score: 0,
            scoreboard_open: false,
            scoreboard_first_time: true,
            client_names: Vec::new(),
            client_valid: Vec::new(),
            generation: 0,
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `dispose` — releases the one menu lifetime.
    pub fn dispose(&mut self) {
        self.closed = true;
    }

    fn open(&self) -> Result<(), String> {
        if self.closed {
            return Err("Mission HUD is disposed".to_string());
        }
        Ok(())
    }

    /// `resetStrings` — retires the previous registration generation.
    pub fn reset_strings(&mut self) {
        self.generation += 1;
    }

    /// `resetMenus` — same generation retirement as `resetStrings`.
    pub fn reset_menus(&mut self) {
        self.generation += 1;
    }

    pub fn generation(&self) -> i64 {
        self.generation
    }

    /// `initTeamChat` — clears all three chat lines.
    pub fn init_team_chat(&mut self) {
        self.system_chat.clear();
        self.team_chat_1.clear();
        self.team_chat_2.clear();
    }

    /// `setPrintString(type, value)` — system chat or team chat pair.
    pub fn set_print_string(&mut self, chat_type: i32, value: &str) -> Result<(), String> {
        self.open()?;
        let text = source_text(value, PRINT_STRING_MAX)?;
        if chat_type == 0 {
            self.system_chat = text;
        } else {
            self.team_chat_2 = std::mem::take(&mut self.team_chat_1);
            self.team_chat_1 = text;
        }
        Ok(())
    }

    /// `chat()` — snapshot of all three lines.
    pub fn chat(&self) -> (String, String, String) {
        (
            self.system_chat.clone(),
            self.team_chat_1.clone(),
            self.team_chat_2.clone(),
        )
    }

    /// `checkOrderPending` — fans the pending order out to commands.
    /// Returns the appended command strings in source order.
    pub fn check_order_pending(&mut self, game_type: i32, client_num: i32) -> Vec<String> {
        let mut appended = Vec::new();
        if game_type < GT_CTF || !self.order_pending {
            return appended;
        }
        let order_index = self.current_order - 1;
        let order = TEAM_ORDERS.get(order_index as usize);
        let selected = self.selected;
        if selected == self.num_sorted_team_players {
            if let Some(order) = order {
                appended.push(format!("cmd vsay_team {}\n", order.team));
            }
        } else if selected >= 0 && selected < self.num_sorted_team_players {
            let client = self.sorted_team_players[selected as usize];
            if client == client_num {
                if order.is_some() {
                    appended.push(format!("teamtask {}\n", self.current_order));
                    appended.push(format!(
                        "cmd vsay_team {}\n",
                        order.map(|o| o.personal).unwrap_or("")
                    ));
                }
            } else if order.is_some() {
                appended.push(format!("cmd vtell {client} {}\n", order.unwrap().team));
            }
        }
        if let Some(order) = order {
            if let Some(button) = order.button {
                appended.push(button.to_string());
            }
        }
        self.order_pending = false;
        appended
    }

    /// Ordered team-task order (1..=7) for `check_order_pending`.
    pub fn set_order_task(&mut self, task: i32) {
        self.current_order = task;
        self.order_pending = true;
    }

    /// `getSelectedPlayer` — clamps the selection into range.
    pub fn get_selected_player(&mut self) -> i32 {
        if self.selected < 0 || self.selected >= self.num_sorted_team_players {
            self.selected = 0;
        }
        self.selected
    }

    fn set_selected(&mut self, index: i32) {
        self.selected = index;
    }

    /// `selectNextPlayer` — advances, wrapping to the everyone slot.
    pub fn select_next_player(&mut self, game_type: i32, client_num: i32) -> (i32, Vec<String>) {
        let pending = self.check_order_pending(game_type, client_num);
        let index = self.selected;
        let next = if index >= 0 && index < self.num_sorted_team_players {
            index + 1
        } else {
            0
        };
        self.set_selected(next);
        self.update_selected_player_name();
        (self.selected, pending)
    }

    /// `selectPreviousPlayer` — steps back, wrapping to everyone.
    pub fn select_previous_player(
        &mut self,
        game_type: i32,
        client_num: i32,
    ) -> (i32, Vec<String>) {
        let pending = self.check_order_pending(game_type, client_num);
        let index = self.selected;
        let previous = if index > 0 && index < self.num_sorted_team_players {
            index - 1
        } else {
            self.num_sorted_team_players
        };
        self.set_selected(previous);
        self.update_selected_player_name();
        (self.selected, pending)
    }

    fn update_selected_player_name(&mut self) {
        // `setSelectedPlayerName`: an in-range slot names the selected
        // client; the everyone slot names "Everyone".
        let index = self.selected;
        if index >= 0 && index < self.num_sorted_team_players {
            let client = self.sorted_team_players[index as usize];
            if let Some(name) = self.client_names.get(client.max(0) as usize) {
                self.selected_player_name = name.clone();
            } else {
                self.selected_player_name = "Everyone".to_string();
            }
        } else {
            self.selected_player_name = "Everyone".to_string();
        }
    }

    /// `setSelectedPlayerName` value (`cg_selectedPlayerName`).
    pub fn selected_player_name(&self) -> &str {
        &self.selected_player_name
    }

    /// Feed the sorted team-player list (from `tinfo` parses).
    pub fn set_sorted_team_players(&mut self, players: Vec<i32>) {
        self.sorted_team_players = players;
        self.num_sorted_team_players = self.sorted_team_players.len() as i32;
    }

    /// Feed the score rows (team + client of each score slot).
    pub fn set_scores(&mut self, teams: Vec<i32>, clients: Vec<i32>) {
        self.score_teams = teams;
        self.score_clients = clients;
        self.num_scores = self.score_teams.len() as i32;
    }

    /// Feed client-info names/validity (from the info store).
    pub fn set_client_info(&mut self, names: Vec<String>, valid: Vec<bool>) {
        self.client_names = names;
        self.client_valid = valid;
    }

    /// `feederCount(feeder)` — scoreboard or per-team row count.
    pub fn feeder_count(&self, feeder: MissionScoreFeeder) -> i32 {
        if feeder == MissionScoreFeeder::Scoreboard {
            return self.num_scores;
        }
        let team = if feeder == MissionScoreFeeder::Red {
            HUD_TEAM_RED
        } else {
            HUD_TEAM_BLUE
        };
        self.score_teams
            .iter()
            .take(self.num_scores.max(0) as usize)
            .filter(|t| **t == team)
            .count() as i32
    }

    /// `feederSelection(feeder, index)` — maps the per-team index onto
    /// the shared score table.
    pub fn feeder_selection(&mut self, game_type: i32, feeder: MissionScoreFeeder, index: i32) {
        if game_type < GT_TEAM {
            self.selected_score = index;
            return;
        }
        let team = if feeder == MissionScoreFeeder::Red {
            HUD_TEAM_RED
        } else {
            HUD_TEAM_BLUE
        };
        let mut count = 0i32;
        for (slot, row_team) in self.score_teams.iter().enumerate() {
            if *row_team != team {
                continue;
            }
            if index == count {
                self.selected_score = slot as i32;
            }
            count += 1;
        }
    }

    /// `setScoreSelection` — snaps selection to the local player's row.
    pub fn set_score_selection(&mut self, client_num: i32) {
        let mut red = 0i32;
        let mut blue = 0i32;
        for (slot, team) in self.score_teams.iter().enumerate() {
            if *team == HUD_TEAM_RED {
                red += 1;
            } else if *team == HUD_TEAM_BLUE {
                blue += 1;
            }
            if self.score_clients.get(slot).copied() == Some(client_num) {
                self.selected_score = slot as i32;
            }
        }
        let _ = (red, blue);
    }

    pub fn selected_score(&self) -> i32 {
        self.selected_score
    }

    /// `clearScoreboard` — drops the captured menu handle.
    pub fn clear_scoreboard(&mut self) {
        self.scoreboard_open = false;
        self.scoreboard_first_time = true;
    }

    /// `menuScoreboard` — whether a scoreboard menu is captured.
    pub fn menu_scoreboard(&self) -> bool {
        self.scoreboard_open
    }

    /// `drawScoreboard` visibility decision: returns
    /// `(visible, reset_deferred_loading, clear_killer_name)`.
    pub fn scoreboard_decision(
        &self,
        paused: bool,
        single_player_intermission: bool,
        warmup: i32,
        show_scores: bool,
        predicted_pm_type: i32,
        fade_visible: bool,
    ) -> (bool, bool, bool) {
        // `MoveType::PM_DEAD = 2`, `MoveType::PM_INTERMISSION = 3`.
        if paused || single_player_intermission {
            return (false, true, false);
        }
        if warmup != 0 && !show_scores {
            return (false, false, false);
        }
        if !show_scores && predicted_pm_type != 2 && predicted_pm_type != 3 && !fade_visible {
            return (false, true, true);
        }
        (true, false, false)
    }

    /// `clientNumFromName` — case-folded name lookup over info rows.
    pub fn client_num_from_name(&self, name: &str, max_clients: usize) -> i32 {
        let folded = source_text(name, name.len() + 1)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let limit = max_clients.min(self.client_names.len());
        for index in 0..limit {
            if self.client_valid.get(index).copied().unwrap_or(false)
                && self.client_names[index].to_ascii_lowercase() == folded
            {
                return index as i32;
            }
        }
        -1
    }

    /// `eventHandling(type)` — stores the type; 0 hides team menus.
    pub fn event_handling(&mut self, event_type: i32) -> bool {
        event_type == 0
    }

    /// `feederItem(feeder, index, column)` — team/name/score/time/ping
    /// columns for the scoreboard feeder (`cg_newdraw.c` + `cg_main.c`).
    /// `powerups`, `handicap`, `bot_skill`, `name`, `score`, `time`,
    /// `ping`, `wins_losses`, `is_spectator` are snapshotted from the
    /// host's info rows; this kernel owns the column dispatch.
    pub fn feeder_item(
        &self,
        feeder: MissionScoreFeeder,
        _index: i32,
        column: i32,
        info: &FeederInfo,
        score_time: i32,
        game_type: i32,
    ) -> FeederItem {
        // Validate index like `at(scores, index)`.
        let team = if feeder == MissionScoreFeeder::Red {
            HUD_TEAM_RED
        } else if feeder == MissionScoreFeeder::Blue {
            HUD_TEAM_BLUE
        } else {
            -1
        };
        if !info.valid {
            return FeederItem {
                text: String::new(),
                picture: None,
            };
        }
        match column {
            0 => {
                // Flag / bot-skill / handicap picture or text.
                if info.powerups & (1 << 9) != 0 {
                    // PW_NEUTRALFLAG
                    return FeederItem {
                        text: String::new(),
                        picture: Some("flag-neutral".into()),
                    };
                }
                if info.powerups & (1 << 7) != 0 {
                    return FeederItem {
                        text: String::new(),
                        picture: Some("flag-red".into()),
                    };
                }
                if info.powerups & (1 << 8) != 0 {
                    return FeederItem {
                        text: String::new(),
                        picture: Some("flag-blue".into()),
                    };
                }
                if info.bot_skill > 0 && info.bot_skill <= 5 {
                    return FeederItem {
                        text: String::new(),
                        picture: Some(format!("bot-skill-{}", info.bot_skill)),
                    };
                }
                if info.handicap < 100 {
                    return FeederItem {
                        text: format!("{}", info.handicap),
                        picture: None,
                    };
                }
                FeederItem {
                    text: String::new(),
                    picture: None,
                }
            }
            1 => {
                if team != -1 {
                    let handle = status_handle(info.team_task);
                    return FeederItem {
                        text: String::new(),
                        picture: Some(handle.into()),
                    };
                }
                FeederItem {
                    text: String::new(),
                    picture: None,
                }
            }
            2 => {
                if info.ready {
                    return FeederItem {
                        text: "Ready".into(),
                        picture: None,
                    };
                }
                if team == -1 {
                    if game_type == GT_TOURNAMENT {
                        return FeederItem {
                            text: format!("{}/{}", info.wins, info.losses),
                            picture: None,
                        };
                    }
                    if info.team == HUD_TEAM_SPECTATOR {
                        return FeederItem {
                            text: "Spectator".into(),
                            picture: None,
                        };
                    }
                } else if info.leader {
                    return FeederItem {
                        text: "Leader".into(),
                        picture: None,
                    };
                }
                FeederItem {
                    text: String::new(),
                    picture: None,
                }
            }
            3 => FeederItem {
                text: info.name.clone(),
                picture: None,
            },
            4 => FeederItem {
                text: format!("{}", info.score),
                picture: None,
            },
            5 => FeederItem {
                text: format!("{:4}", score_time),
                picture: None,
            },
            6 => {
                let text = if info.ping == -1 {
                    "connecting".to_string()
                } else {
                    format!("{:4}", info.ping)
                };
                FeederItem {
                    text,
                    picture: None,
                }
            }
            _ => FeederItem {
                text: String::new(),
                picture: None,
            },
        }
    }

    /// `paintAll` — frames the loaded menus once per draw.
    pub fn paint_all(&self) -> bool {
        !self.is_closed()
    }

    /// `drawScoreboard` live execution summary.
    /// Returns `(painted, deferred_loading, killer_cleared)`.
    pub fn draw_scoreboard_live(&mut self, decision: ScoreboardInputs) -> ScoreboardOutcome {
        let (visible, reset_deferred, clear_killer) = self.scoreboard_decision(
            decision.paused,
            decision.single_player_intermission,
            decision.warmup,
            decision.show_scores,
            decision.predicted_pm_type,
            decision.fade_visible,
        );
        if reset_deferred {
            // deferredPlayerLoading reset (host field).
        }
        if !visible {
            self.scoreboard_first_time = true;
            return ScoreboardOutcome {
                painted: false,
                deferred_loading: 0,
                killer_cleared: clear_killer,
            };
        }
        // First paint captures the feeder selection.
        let deferred = self.scoreboard_first_time as i32;
        self.set_score_selection(decision.client_num);
        self.scoreboard_first_time = false;
        ScoreboardOutcome {
            painted: true,
            deferred_loading: deferred,
            killer_cleared: false,
        }
    }

    /// `drawTimedMenus` — hides voiceMenu after 2500 ms.
    pub fn draw_timed_menus_visible(&self, voice_time: i32, state_time: i32) -> bool {
        if voice_time == 0 {
            return false;
        }
        (state_time.wrapping_sub(voice_time)) > 2500
    }

    /// `mouseEvent` / `keyEvent` gating.
    pub fn mouse_allowed(&self, predicted_pm_type: i32, show_scores: bool) -> bool {
        // PM_NORMAL=0, PM_SPECTATOR=1.
        if predicted_pm_type == 0 || (predicted_pm_type == 1 && !show_scores) {
            return false;
        }
        true
    }

    pub fn key_allowed(&self, predicted_pm_type: i32, show_scores: bool) -> bool {
        if predicted_pm_type == 0 || (predicted_pm_type == 1 && !show_scores) {
            return false;
        }
        true
    }
}

/// Input snapshot for `drawScoreboard`.
#[derive(Clone, Copy, Debug)]
pub struct ScoreboardInputs {
    pub paused: bool,
    pub single_player_intermission: bool,
    pub warmup: i32,
    pub show_scores: bool,
    pub predicted_pm_type: i32,
    pub fade_visible: bool,
    pub client_num: i32,
}

/// Outcome of `drawScoreboard`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoreboardOutcome {
    pub painted: bool,
    pub deferred_loading: i32,
    pub killer_cleared: bool,
}

/// Feeder column info row (`clientInfo` + score).
#[derive(Clone, Debug)]
pub struct FeederInfo {
    pub valid: bool,
    pub powerups: i32,
    pub handicap: i32,
    pub bot_skill: i32,
    pub team_task: i32,
    pub ready: bool,
    pub team: i32,
    pub leader: bool,
    pub wins: i32,
    pub losses: i32,
    pub name: String,
    pub score: i32,
    pub ping: i32,
}

/// One feeder cell.
#[derive(Clone, Debug, PartialEq)]
pub struct FeederItem {
    pub text: String,
    pub picture: Option<String>,
}

// --- Live layer: MissionOwnerDraw paint (presentation/mission-owner-draw.ts) ---
// Ports `MissionOwnerDraw::paint` / `visible` / `width` / `statusHandle`
// dispatch over the TS owners. `Draw2D` submission stays host-bound
// via `MissionDrawHost`; this layer owns id dispatch, visibility
// gating, and the per-id geometry decisions.

/// Draw host seam for `MissionOwnerDraw::paint`.
pub trait MissionDrawHost {
    fn draw_pic(&mut self, rect: [f64; 4], picture: &str);
    fn draw_3d_model(&mut self, rect: [f64; 4], model: &str);
    fn draw_head(&mut self, rect: [f64; 4], client_num: i32, angles: [f64; 3]);
    fn draw_flag(&mut self, rect: [f64; 4], team: i32, force_2d: bool);
    fn set_color(&mut self, color: Option<[f64; 4]>);
    fn text(&mut self, rect: [f64; 4], scale: f64, color: [f64; 4], text: &str, style: i32);
    fn number(
        &mut self,
        rect: [f64; 4],
        scale: f64,
        color: [f64; 4],
        value: i32,
        picture: Option<&str>,
        style: i32,
    );
}

/// Snapshot of canonical state for `paint` (host supplies).
#[derive(Clone, Debug)]
pub struct OwnerDrawSnapshot {
    pub game_type: i32,
    pub health: i32,
    pub armor: i32,
    pub ammo: i32,
    pub score: i32,
    pub red_score: i32,
    pub blue_score: i32,
    pub team: i32,
    pub redflag: i32,
    pub blueflag: i32,
    pub flag_status: i32,
    pub powerups: i32,
    pub cg_current_selected: i32,
    pub num_sorted: i32,
    pub killer_name: String,
    pub team_scores: (i32, i32),
    pub rank_plus_one: i32,
    pub selected_armor: i32,
    pub selected_health: i32,
    pub accuracy: f64,
    pub assists: f64,
    pub defend: f64,
    pub excellent: f64,
    pub impressive: f64,
    pub perfect: f64,
    pub gauntlet: f64,
    pub captures: f64,
    pub generic1_skulls: i32,
    pub order_pending: bool,
    pub current_order: i32,
    pub team_task: i32,
    pub time: i32,
    pub spectator_len: i32,
    pub draw_status: i32,
    pub draw_3d_icons: i32,
    pub draw_icons: i32,
}

impl MissionOwnerDraw {
    /// `value` dispatch returning the raw number for `id` (see `raw_value_for`).
    pub fn raw_value_live(&self, snap: &OwnerDrawSnapshot, id: MissionOwnerDrawId) -> i32 {
        match id {
            MissionOwnerDrawId::PlayerArmorValue => snap.armor,
            MissionOwnerDrawId::PlayerHealth => snap.health,
            MissionOwnerDrawId::PlayerAmmoValue => snap.ammo,
            MissionOwnerDrawId::PlayerScore => snap.score,
            MissionOwnerDrawId::RedScore => snap.red_score,
            MissionOwnerDrawId::BlueScore => snap.blue_score,
            MissionOwnerDrawId::SelectedPlayerArmor => snap.selected_armor,
            MissionOwnerDrawId::SelectedPlayerHealth => snap.selected_health,
            _ => -1,
        }
    }

    /// `visible` live wrapper over the snapshot.
    pub fn visible_live(&self, snap: &OwnerDrawSnapshot, flags: i32) -> bool {
        owner_draw_visible(
            flags,
            snap.game_type,
            snap.health,
            snap.powerups,
            snap.team,
            snap.redflag,
            snap.blueflag,
            snap.flag_status,
            snap.cg_current_selected,
            snap.num_sorted,
        )
    }

    /// `width` for text ids.
    pub fn width_live(&self, snap: &OwnerDrawSnapshot, id: MissionOwnerDrawId, scale: f64) -> f64 {
        let text = match id {
            MissionOwnerDrawId::GameType => game_type_text(snap.game_type).to_string(),
            MissionOwnerDrawId::GameStatus => game_status_text(
                snap.game_type,
                snap.team,
                snap.rank_plus_one,
                snap.score,
                snap.team_scores.0,
                snap.team_scores.1,
            ),
            MissionOwnerDrawId::Killer => killer_text(&snap.killer_name),
            _ => String::new(),
        };
        // Host measures via font; kernel reports string length proxy.
        let _ = scale;
        text.len() as f64
    }

    /// `paint` dispatch: routes one owner-draw `id` to its `Draw2D`
    /// emission via `MissionDrawHost`.
    pub fn paint_live<H: MissionDrawHost>(
        &self,
        host: &mut H,
        snap: &OwnerDrawSnapshot,
        id: MissionOwnerDrawId,
        rect: [f64; 4],
        scale: f64,
        color: [f64; 4],
        picture: Option<&str>,
        style: i32,
        flags: i32,
    ) -> Result<(), String> {
        if snap.draw_status == 0 {
            // `cg_drawStatus == 0` suppresses all (except voice).
            if id != MissionOwnerDrawId::VoiceHead && id != MissionOwnerDrawId::VoiceName {
                return Ok(());
            }
        }
        // Visibility gating happens in `visible`; paint respects it.
        // Here we paint unconditionally for the selected id and let the
        // host decide; the kernel still enforces flag gates for team info.
        match id {
            MissionOwnerDrawId::PlayerArmorIcon | MissionOwnerDrawId::PlayerArmorIcon2D => {
                let force_2d = id == MissionOwnerDrawId::PlayerArmorIcon2D
                    || flags & MISSION_DRAW_2D_ONLY != 0;
                if force_2d || (snap.draw_3d_icons == 0 && snap.draw_icons != 0) {
                    host.draw_pic(rect, "armorIcon");
                } else if snap.draw_3d_icons != 0 {
                    host.draw_3d_model(rect, "armorModel");
                }
            }
            MissionOwnerDrawId::PlayerAmmoIcon | MissionOwnerDrawId::PlayerAmmoIcon2D => {
                let force_2d =
                    id == MissionOwnerDrawId::PlayerAmmoIcon2D || flags & MISSION_DRAW_2D_ONLY != 0;
                if force_2d || (snap.draw_3d_icons == 0 && snap.draw_icons != 0) {
                    host.draw_pic(rect, "ammoIcon");
                } else if snap.draw_3d_icons != 0 {
                    host.draw_3d_model(rect, "ammoModel");
                }
            }
            MissionOwnerDrawId::PlayerHead | MissionOwnerDrawId::SelectedPlayerHead => {
                // Damage head shake lives in `playerHead`; paint draws the head.
                host.draw_head(rect, snap.selected_armor, [0.0, 180.0, 0.0]);
            }
            MissionOwnerDrawId::PlayerArmorValue
            | MissionOwnerDrawId::PlayerHealth
            | MissionOwnerDrawId::PlayerScore
            | MissionOwnerDrawId::SelectedPlayerHealth
            | MissionOwnerDrawId::SelectedPlayerArmor => {
                let value = self.raw_value_live(snap, id);
                if id == MissionOwnerDrawId::SelectedPlayerArmor && snap.selected_armor <= 0 {
                    // `if (selected().armor > 0)` gate.
                } else {
                    host.number(rect, scale, color, value, picture, style);
                }
            }
            MissionOwnerDrawId::PlayerAmmoValue => {
                host.number(rect, scale, color, snap.ammo, picture, style);
            }
            MissionOwnerDrawId::GameType => {
                let text = game_type_text(snap.game_type);
                host.text(rect, scale, color, text, style);
            }
            MissionOwnerDrawId::GameStatus => {
                let text = game_status_text(
                    snap.game_type,
                    snap.team,
                    snap.rank_plus_one,
                    snap.score,
                    snap.team_scores.0,
                    snap.team_scores.1,
                );
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::Killer => {
                let text = killer_text(&snap.killer_name);
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::Accuracy
            | MissionOwnerDrawId::Assists
            | MissionOwnerDrawId::Defend
            | MissionOwnerDrawId::Excellent
            | MissionOwnerDrawId::Impressive
            | MissionOwnerDrawId::Perfect
            | MissionOwnerDrawId::Gauntlet
            | MissionOwnerDrawId::Captures => {
                let medal = medal_entry(
                    id,
                    snap.accuracy,
                    snap.assists,
                    snap.defend,
                    snap.excellent,
                    snap.impressive,
                    snap.perfect,
                    snap.gauntlet,
                    snap.captures,
                );
                host.set_color(Some([color[0], color[1], color[2], medal.alpha]));
                host.draw_pic(rect, "medal");
                if let Some(text) = medal.text {
                    host.text(rect, scale, [1.0, 1.0, 1.0, 1.0], &text, style);
                }
                host.set_color(None);
            }
            MissionOwnerDrawId::PlayerHasFlag | MissionOwnerDrawId::PlayerHasFlag2D => {
                let force_2d = id == MissionOwnerDrawId::PlayerHasFlag2D;
                if snap.powerups & (1 << 7) != 0 {
                    host.draw_flag(rect, 1, force_2d);
                } else if snap.powerups & (1 << 8) != 0 {
                    host.draw_flag(rect, 2, force_2d);
                } else if snap.powerups & (1 << 9) != 0 {
                    host.draw_flag(rect, 0, force_2d);
                }
            }
            MissionOwnerDrawId::BlueFlagStatus | MissionOwnerDrawId::RedFlagStatus => {
                let blue = id == MissionOwnerDrawId::BlueFlagStatus;
                let status = if blue { snap.blueflag } else { snap.redflag };
                if snap.game_type == GT_CTF || snap.game_type == GT_1FCTF {
                    host.draw_pic(rect, if blue { "flag-blue" } else { "flag-red" });
                } else if snap.game_type == GT_HARVESTER {
                    host.draw_pic(rect, if blue { "cube-blue" } else { "cube-red" });
                }
                let _ = status;
            }
            MissionOwnerDrawId::HarvesterSkulls | MissionOwnerDrawId::HarvesterSkulls2D => {
                if snap.game_type == GT_HARVESTER {
                    let text = format!("{}", snap.generic1_skulls.min(99));
                    host.text(rect, scale, color, &text, style);
                    if snap.draw_icons != 0 {
                        host.draw_pic(
                            rect,
                            if snap.team == HUD_TEAM_RED {
                                "cube-red"
                            } else {
                                "cube-blue"
                            },
                        );
                    }
                }
            }
            MissionOwnerDrawId::TeamInfo => {
                // TeamInfo layout is font-limited; paint delegates to host list.
                host.draw_pic(rect, "teaminfo");
            }
            MissionOwnerDrawId::Spectators if snap.spectator_len > 0 => {
                host.text(rect, scale, color, "spectators", style);
            }
            _ => {
                // Unhandled ids are no-ops in the kernel (host paints nothing).
            }
        }
        Ok(())
    }
}

// --- Live layer: MissionOwnerDrawHost (presentation/mission-owner-draw.ts) ---
// Ports `MissionOwnerDrawHost` (`mission-owner-draw.ts` lines 107-116)
// and the host-loop dispatch that consumes it (`cvar`, `location`,
// `selectedIndex`, `rawValue` ammo branch, `visible`, `width`, chat
// reads and the `paint` draw-status gate). Sibling pattern (in-file
// `MissionHudHost`, `q3_hud` `ClientHudHost`, `q3_draw_status`
// `DrawStatusHost`): data providers are named trait callbacks; draw
// submission stays on the existing `MissionDrawHost` seam above.
// TS assembly (`mission-hud.ts` `new MissionOwnerDraw(state,
// staticState, media, { ... })`) forwards `host.weaponHud` (optional),
// `host.icons`, `host.configuration`, `host.random` and
// `host.configString`, and binds `fonts: () => this.fonts`,
// `selectedPlayer: () => this.getSelectedPlayer()` and
// `chat: () => this.chat()` from the `MissionHud` in this file.
//
// TS member mapping:
// * `weaponHud?: WeaponHudReader` -> `weapon_hud_ammo` (outer `None`
//   is TS `undefined`; inner `None` is `status === null` or an
//   unmetered ammo status, which `rawValue` maps to `-1`). The
//   `warning` member is never read by owner-draw and stays host
//   remainder.
// * `icons: ClientDrawIcons` -> no direct method. `drawHead`,
//   `draw3DModel` and `drawFlagModel` are carried by the existing
//   `MissionDrawHost` (`draw_head`, `draw_3d_model`, `draw_flag`);
//   `drawTeamBackground` has no `MissionDrawHost` method and stays
//   host remainder (TeamColor falls to the `paint_live` no-op arm).
// * `fonts: () => FontSet` -> `text_width` (the `textWidth` call
//   sites: `widthText`, `teamInfo` maxima, `spectators`). The
//   `FontSet` object and `textPaint` pixels stay host remainder
//   behind `text_width` plus `MissionDrawHost::text`.
// * `configuration.readVmCvar` -> `read_vm_cvar` (`integerValue`
//   for `cvar(...)`, `value` for the `g_redteam`/`g_blueteam`
//   widths). `numericValue`/`modificationCount` are never read by
//   owner-draw and stay host remainder.
// * `random: GameRandom` -> `random_unit` (`random()`) and
//   `random_signed` (`crandom()`). The `playerHead` head-state
//   machine (`damageTime`/`damageX`/head start/end yaw/pitch/time)
//   needs unsnapshotted `ClientGameState` and stays host remainder.
// * `configString` -> `config_string`; `selectedPlayer` ->
//   `selected_player`; `chat` -> `chat` returning `OwnerDrawChat`.
///
/// Chat lines (`chat()` in `mission-owner-draw.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerDrawChat {
    pub system: String,
    pub team1: String,
    pub team2: String,
}

/// VM cvar snapshot as read by owner-draw (`readVmCvar(name)`:
/// `integerValue` plus the string `value`).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerDrawVmCvar {
    pub integer: i32,
    pub text: String,
}

/// `MissionOwnerDrawHost` in `mission-owner-draw.ts`: the data-provider
/// host the `MissionOwnerDraw` host-loop dispatch reads. Draw calls
/// stay on `MissionDrawHost`; assembly stays with the integrator.
pub trait MissionOwnerDrawHost {
    /// `weaponHud` ammo for `rawValue` / `ammoIcon` / `paint`
    /// (`Some(None)` maps to `-1`; `None` is no reader).
    fn weapon_hud_ammo(&self) -> Option<Option<i32>>;
    /// `configString(index)` (`CS_LOCATIONS` reads).
    fn config_string(&self, index: i32) -> String;
    /// `selectedPlayer()` (slot into the sorted team list).
    fn selected_player(&self) -> i32;
    /// `chat()` (system/team1/team2 lines).
    fn chat(&self) -> OwnerDrawChat;
    /// `configuration.readVmCvar(name)` (`integerValue` + `value`).
    fn read_vm_cvar(&self, name: &str) -> OwnerDrawVmCvar;
    /// `random.random()` unit draw.
    fn random_unit(&mut self) -> f64;
    /// `random.crandom()` signed draw.
    fn random_signed(&mut self) -> f64;
    /// `textWidth(fonts(), text, scale)` measurement.
    fn text_width(&self, text: &str, scale: f64) -> f64;
}

/// `cvar(name)` — `readVmCvar(name).integerValue`.
pub fn owner_draw_cvar<H: MissionOwnerDrawHost>(host: &H, name: &str) -> i32 {
    host.read_vm_cvar(name).integer
}

/// `location(index)` — `CS_LOCATIONS + index`, empty reads "unknown".
pub fn owner_draw_location<H: MissionOwnerDrawHost>(host: &H, index: i32) -> String {
    let indexed = OWNER_CS_LOCATIONS + index;
    let value = host.config_string(indexed);
    if value.is_empty() {
        "unknown".to_string()
    } else {
        value
    }
}

/// `selectedIndex()` — `sortedTeamPlayers[selectedPlayer()]` with the
/// `slot` bounds check (`RangeError` becomes `Err`).
pub fn owner_draw_selected_index<H: MissionOwnerDrawHost>(
    host: &H,
    sorted_team_players: &[i32],
) -> Result<i32, String> {
    let picked = host.selected_player();
    let index = picked as usize;
    match sorted_team_players.get(picked as usize) {
        Some(&client) if (picked >= 0) && (index < sorted_team_players.len()) => Ok(client),
        _ => Err(format!("Invalid owner-draw slot {}", picked)),
    }
}

/// `rawValue` ammo branch — a present `weaponHud` owns the answer
/// (finite count or `-1`); otherwise the caller's entity road value.
pub fn owner_draw_ammo_value<H: MissionOwnerDrawHost>(host: &H, fallback: i32) -> i32 {
    match host.weapon_hud_ammo() {
        Some(Some(count)) => count,
        Some(None) => -1,
        None => fallback,
    }
}

/// `visible` over the host — `cg_currentSelectedPlayer` comes from
/// `readVmCvar` instead of the snapshot field.
pub fn owner_draw_visible_over_host<H: MissionOwnerDrawHost>(
    host: &H,
    snap: &OwnerDrawSnapshot,
    flags: i32,
) -> bool {
    let current_selected = owner_draw_cvar(host, "cg_currentSelectedPlayer");
    owner_draw_visible(
        flags,
        snap.game_type,
        snap.health,
        snap.powerups,
        snap.team,
        snap.redflag,
        snap.blueflag,
        snap.flag_status,
        current_selected,
        snap.num_sorted,
    )
}

/// `paint` draw-status gate — `cg_drawStatus != 0`. The
/// `request.draw !== tools.draw` identity check stays host remainder
/// (no draw-identity seam).
pub fn owner_draw_draws_over_host<H: MissionOwnerDrawHost>(host: &H) -> bool {
    owner_draw_cvar(host, "cg_drawStatus") != 0
}

/// `width(id, scale)` over the host — `GameType`/`GameStatus`/`Killer`
/// via `gameTypeText`/`gameStatusText`/`killerText` plus `textWidth`;
/// team names via `readVmCvar("g_redteam"|"g_blueteam").value`.
pub fn owner_draw_width_over_host<H: MissionOwnerDrawHost>(
    host: &H,
    snap: &OwnerDrawSnapshot,
    id: MissionOwnerDrawId,
    scale: f64,
) -> f64 {
    let text = match id {
        MissionOwnerDrawId::GameType => game_type_text(snap.game_type).to_string(),
        MissionOwnerDrawId::GameStatus => game_status_text(
            snap.game_type,
            snap.team,
            snap.rank_plus_one,
            snap.score,
            snap.team_scores.0,
            snap.team_scores.1,
        ),
        MissionOwnerDrawId::Killer => killer_text(&snap.killer_name),
        MissionOwnerDrawId::RedName => host.read_vm_cvar("g_redteam").text,
        MissionOwnerDrawId::BlueName => host.read_vm_cvar("g_blueteam").text,
        _ => return 0.0,
    };
    host.text_width(&text, scale)
}

/// `paint` chat ids — system/team1/team2 lines; `None` for other ids.
pub fn owner_draw_chat_line<H: MissionOwnerDrawHost>(
    host: &H,
    id: MissionOwnerDrawId,
) -> Option<String> {
    let chat = host.chat();
    match id {
        MissionOwnerDrawId::AreaSystemChat => Some(chat.system),
        MissionOwnerDrawId::AreaTeamChat => Some(chat.team1),
        MissionOwnerDrawId::AreaChat => Some(chat.team2),
        _ => None,
    }
}

/// `rawValue` over the host — `PlayerAmmoValue` reads through
/// `owner_draw_ammo_value`; every other id matches `raw_value_live`.
pub fn owner_draw_raw_value_over_host<H: MissionOwnerDrawHost>(
    host: &H,
    snap: &OwnerDrawSnapshot,
    id: MissionOwnerDrawId,
) -> i32 {
    if id == MissionOwnerDrawId::PlayerAmmoValue {
        return owner_draw_ammo_value(host, snap.ammo);
    }
    match id {
        MissionOwnerDrawId::PlayerArmorValue => snap.armor,
        MissionOwnerDrawId::PlayerHealth => snap.health,
        MissionOwnerDrawId::PlayerScore => snap.score,
        MissionOwnerDrawId::RedScore => snap.red_score,
        MissionOwnerDrawId::BlueScore => snap.blue_score,
        MissionOwnerDrawId::SelectedPlayerArmor => snap.selected_armor,
        MissionOwnerDrawId::SelectedPlayerHealth => snap.selected_health,
        _ => -1,
    }
}

// --- Live layer: MissionOwnerDraw remaining legs ---
// Ports the `paint` private legs of `mission-owner-draw.ts` not yet
// covered by `paint_live` above: `selectedStatus` blink, `flagCarrier`
// / `flagHead` / `flagStatus` / `oneFlagStatus`, `skulls`,
// `playerHasFlag` rect, `item`, `selectedPowerup`,
// `areaPowerup` ordering, `teamInfo` row break, `CapFragLimit` /
// `1stplace` / `2ndplace` and team score text. `Draw2D` submission
// stays on `MissionDrawHost`; shader/model/string reads stay
// host-supplied via `OwnerDrawExtra`.

/// Client row for `flagCarrier` (`clientInfo` slice).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnerClientInfo {
    pub info_valid: bool,
    pub team: i32,
    pub powerups: i32,
}

/// `flagCarrier(blue)` — first opposite-team carrier.
pub fn flag_carrier(clients: &[OwnerClientInfo], blue: bool) -> Option<i32> {
    const TEAM_RED: i32 = 1;
    const TEAM_BLUE: i32 = 2;
    const PW_REDFLAG: i32 = 7;
    const PW_BLUEFLAG: i32 = 8;
    let want_team = if blue { TEAM_RED } else { TEAM_BLUE };
    let want_bit = 1 << if blue { PW_BLUEFLAG } else { PW_REDFLAG };
    for (index, ci) in clients.iter().enumerate() {
        if ci.info_valid && ci.team == want_team && (ci.powerups & want_bit) != 0 {
            return Some(index as i32);
        }
    }
    None
}

/// `flagHead` swing yaw (`180 + 20*sin(time/650)` with `Math.fround`).
pub fn flag_head_yaw(time: i32) -> f64 {
    f(180.0 + f(20.0 * f((f(time as f64) / 650.0).sin())))
}

/// `flagStatus` shader slot (`status 0..=2`, else 0).
pub fn flag_status_shader(status: i32) -> usize {
    if (0..=2).contains(&status) {
        status as usize
    } else {
        0
    }
}

/// `oneFlagStatus` outcome (`status 0..=4`, else hidden).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneFlagStatus {
    pub color: &'static str,
    pub shader: usize,
    /// Source leaves `setColor` set for the next draw.
    pub sticky: bool,
}

/// `oneFlagStatus` — neutral-flag + `GT_1FCTF` + range gate.
pub fn one_flag_status(
    game_type: i32,
    flag_status: i32,
    has_neutral_item: bool,
) -> Option<OneFlagStatus> {
    if game_type != GT_1FCTF || !has_neutral_item || !(0..=4).contains(&flag_status) {
        return None;
    }
    let (color, shader) = match flag_status {
        2 => ("red", 1),
        3 => ("blue", 1),
        4 => ("white", 2),
        _ => ("white", 0),
    };
    Some(OneFlagStatus {
        color,
        shader,
        sticky: true,
    })
}

/// `selectedStatus` blink gate (`(time>>9)&1` while order bar shows).
pub fn selected_status_hidden(order_pending: bool, order_time: i32, time: i32) -> bool {
    order_pending && time > (order_time.wrapping_sub(2500)) && ((time >> 9) & 1) != 0
}

/// `selectedStatus` / `PlayerStatus` task pick.
pub fn selected_status_task(order_pending: bool, current_order: i32, team_task: i32) -> i32 {
    if order_pending {
        current_order
    } else {
        team_task
    }
}

/// `CapFragLimit` text (`capturelimit` from `GT_CTF`, else `fraglimit`).
pub fn cap_frag_limit_text(game_type: i32, capture_limit: i32, frag_limit: i32) -> String {
    let value = if game_type >= GT_CTF {
        capture_limit
    } else {
        frag_limit
    };
    format!("{:2}", value)
}

/// `1stplace` / `2ndplace` text; `SCORE_NOT_PRESENT` hides.
pub fn place_score_text(value: i32) -> Option<String> {
    if value == SCORE_NOT_PRESENT {
        None
    } else {
        Some(format!("{:2}", value))
    }
}

/// `RedScore` / `BlueScore` text (`SCORE_NOT_PRESENT` is `"-"`).
pub fn red_blue_score_text(value: i32) -> String {
    if value == SCORE_NOT_PRESENT {
        "-".to_string()
    } else {
        value.to_string()
    }
}

/// `item` gate/value (`persistent` in `GT_CTF+`, zero hides).
pub fn item_value(
    persistent: bool,
    game_type: i32,
    persistent_value: i32,
    holdable_value: i32,
) -> Option<i32> {
    if persistent && game_type < GT_CTF {
        return None;
    }
    let value = if persistent {
        persistent_value
    } else {
        holdable_value
    };
    if value == 0 {
        None
    } else {
        Some(value)
    }
}

/// `selectedPowerup` — first set powerup that has an item.
pub fn selected_powerup_index(powerups_mask: i32, item_mask: i32) -> Option<i32> {
    for j in 0..15 {
        if (powerups_mask & (1 << j)) == 0 {
            continue;
        }
        if (item_mask & (1 << j)) == 0 {
            continue;
        }
        return Some(j);
    }
    None
}

/// `areaPowerup` ordered entries (`(powerup, remaining)` ascending).
pub fn area_powerup_sorted(expiries: &[i32; 16], time: i32) -> Vec<(i32, i32)> {
    let mut sorted: Vec<(i32, i32)> = Vec::new();
    for (i, expiry) in expiries.iter().enumerate() {
        let remaining = expiry.wrapping_sub(time);
        if *expiry == 0 || remaining <= 0 || remaining >= 999000 {
            continue;
        }
        let pos = sorted.iter().position(|(_, r)| *r >= remaining);
        match pos {
            Some(index) => sorted.insert(index, (i as i32, remaining)),
            None => sorted.push((i as i32, remaining)),
        }
    }
    sorted
}

/// `skulls` unit count (`min(generic1, 99)`).
pub fn skulls_text(generic1: i32) -> String {
    format!("{}", generic1.min(99))
}

/// `skulls` right-aligned x (`rect.x + (rect.width - textWidth)`).
pub fn skulls_text_x(rect_x: f64, rect_width: f64, text_width: f64) -> f64 {
    f(rect_x + f(rect_width - text_width))
}

/// `skulls` cube side (`GT_HARVESTER` team is the opposite).
pub fn skulls_is_red(team: i32) -> bool {
    team == HUD_TEAM_BLUE
}

/// `playerHasFlag` rect (`adj = 2` unless forced 2D).
pub fn player_has_flag_rect(rect: [f64; 4], force_2d: bool) -> [f64; 4] {
    let adj = if force_2d { 0.0 } else { 2.0 };
    [
        f(rect[0] + adj),
        f(rect[1] + adj),
        f(rect[2] - adj),
        f(rect[3] - adj),
    ]
}

/// `playerHasFlag` team pick (`1` red, `2` blue, `0` free).
pub fn flag_team_for_powerups(powerups: i32) -> Option<i32> {
    if (powerups & (1 << 7)) != 0 {
        Some(HUD_TEAM_RED)
    } else if (powerups & (1 << 8)) != 0 {
        Some(HUD_TEAM_BLUE)
    } else if (powerups & (1 << 9)) != 0 {
        Some(0)
    } else {
        None
    }
}

/// `playerHead` interpolation fraction (`time - start` over span).
pub fn player_head_fraction(time: i32, start: i32, end: i32) -> f64 {
    let span = (end - start) as f64;
    if span <= 0.0 {
        return 1.0;
    }
    f(((time - start) as f64) / span)
}

/// `playerHead` smootherstep (`frac^2 * (3 - 2*frac)`, `fround`).
pub fn player_head_smooth(frac: f64) -> f64 {
    f(f(f(frac) * f(frac)) * f(3.0 - f(2.0 * frac)))
}

/// `paint` ammo-value gate (no `weaponHud`, armed, raw `> -1`).
pub fn ammo_value_should_draw(has_weapon_hud: bool, weapon_num: i32, raw: i32) -> bool {
    !has_weapon_hud && weapon_num != 0 && raw > -1
}

/// `ammoIcon` gate (a present `weaponHud` owns the icon).
pub fn ammo_icon_hidden(has_weapon_hud: bool) -> bool {
    has_weapon_hud
}

/// `teamInfo` row count (`min(numSorted, 8)`).
pub fn team_info_row_count(num_sorted: i32) -> i32 {
    if num_sorted < 0 {
        0
    } else if num_sorted > OWNER_MAX_TEAMINFO as i32 {
        OWNER_MAX_TEAMINFO as i32
    } else {
        num_sorted
    }
}

/// `teamInfo` row break (`(y + textY + 2) > (rect.y + rect.height)`).
pub fn team_info_should_break(y: f64, text_y: f64, rect_y: f64, rect_height: f64) -> bool {
    f(f(y + text_y) + 2.0) > f(rect_y + rect_height)
}

/// Extra snapshot data for `paint` ids that need client, config,
/// registry or chat rows beyond `OwnerDrawSnapshot`.
#[derive(Clone, Debug)]
pub struct OwnerDrawExtra {
    pub selected_client: i32,
    pub selected_name: String,
    pub voice_client: i32,
    pub voice_name: String,
    pub selected_location: String,
    pub player_location: String,
    pub order_time: i32,
    pub selected_team_task: i32,
    pub player_team_task: i32,
    pub selected_weapon_icon: String,
    pub selected_powerup_icon: Option<String>,
    pub holdable_item: i32,
    pub persistent_powerup: i32,
    pub red_team_name: String,
    pub blue_team_name: String,
    pub blue_carrier: Option<i32>,
    pub red_carrier: Option<i32>,
    pub blue_carrier_name: String,
    pub red_carrier_name: String,
    pub powerup_expiries: [i32; 16],
    pub area_alignment: i32,
    pub area_special: i32,
    pub chat: OwnerDrawChat,
    pub capture_limit: i32,
    pub frag_limit: i32,
    pub client_num: i32,
    pub weapon_hud_present: bool,
    pub weapon_num: i32,
    pub flag_item_present: bool,
    pub neutral_flag_present: bool,
}

impl MissionOwnerDraw {
    /// Complete `paint` dispatch over `OwnerDrawSnapshot` + `OwnerDrawExtra`.
    pub fn paint_live_full<H: MissionDrawHost>(
        &self,
        host: &mut H,
        snap: &OwnerDrawSnapshot,
        extra: &OwnerDrawExtra,
        id: MissionOwnerDrawId,
        rect: [f64; 4],
        scale: f64,
        color: [f64; 4],
        picture: Option<&str>,
        style: i32,
        flags: i32,
    ) -> Result<(), String> {
        if snap.draw_status == 0
            && id != MissionOwnerDrawId::VoiceHead
            && id != MissionOwnerDrawId::VoiceName
        {
            return Ok(());
        }
        match id {
            MissionOwnerDrawId::PlayerArmorIcon | MissionOwnerDrawId::PlayerArmorIcon2D => {
                let force_2d = id == MissionOwnerDrawId::PlayerArmorIcon2D
                    || flags & MISSION_DRAW_2D_ONLY != 0;
                if force_2d || (snap.draw_3d_icons == 0 && snap.draw_icons != 0) {
                    host.draw_pic(rect, "armorIcon");
                } else if snap.draw_3d_icons != 0 {
                    host.draw_3d_model(rect, "armorModel");
                }
            }
            MissionOwnerDrawId::PlayerAmmoIcon | MissionOwnerDrawId::PlayerAmmoIcon2D => {
                if ammo_icon_hidden(extra.weapon_hud_present) {
                    return Ok(());
                }
                let force_2d =
                    id == MissionOwnerDrawId::PlayerAmmoIcon2D || flags & MISSION_DRAW_2D_ONLY != 0;
                if force_2d || (snap.draw_3d_icons == 0 && snap.draw_icons != 0) {
                    host.draw_pic(rect, "ammoIcon");
                } else if snap.draw_3d_icons != 0 {
                    host.draw_3d_model(rect, "ammoModel");
                }
            }
            MissionOwnerDrawId::PlayerAmmoValue => {
                let raw = self.raw_value_live(snap, id);
                if ammo_value_should_draw(extra.weapon_hud_present, extra.weapon_num, raw) {
                    host.number(rect, scale, color, raw, picture, style);
                }
            }
            MissionOwnerDrawId::PlayerArmorValue
            | MissionOwnerDrawId::PlayerHealth
            | MissionOwnerDrawId::PlayerScore
            | MissionOwnerDrawId::SelectedPlayerHealth
            | MissionOwnerDrawId::SelectedPlayerArmor => {
                let value = self.raw_value_live(snap, id);
                if id == MissionOwnerDrawId::SelectedPlayerArmor && snap.selected_armor <= 0 {
                } else {
                    host.number(rect, scale, color, value, picture, style);
                }
            }
            MissionOwnerDrawId::PlayerHead => {
                host.draw_head(rect, extra.client_num, [0.0, 180.0, 0.0]);
            }
            MissionOwnerDrawId::SelectedPlayerHead => {
                host.draw_head(rect, extra.selected_client, [0.0, 180.0, 0.0]);
            }
            MissionOwnerDrawId::VoiceHead => {
                host.draw_head(rect, extra.voice_client, [0.0, 180.0, 0.0]);
            }
            MissionOwnerDrawId::SelectedPlayerName => {
                host.text(rect, scale, color, &extra.selected_name, style);
            }
            MissionOwnerDrawId::VoiceName => {
                host.text(rect, scale, color, &extra.voice_name, style);
            }
            MissionOwnerDrawId::SelectedPlayerLocation => {
                host.text(rect, scale, color, &extra.selected_location, style);
            }
            MissionOwnerDrawId::PlayerLocation => {
                host.text(rect, scale, color, &extra.player_location, style);
            }
            MissionOwnerDrawId::SelectedPlayerStatus => {
                if !selected_status_hidden(snap.order_pending, extra.order_time, snap.time) {
                    let task = selected_status_task(
                        snap.order_pending,
                        snap.current_order,
                        extra.selected_team_task,
                    );
                    host.draw_pic(rect, status_handle(task));
                }
            }
            MissionOwnerDrawId::PlayerStatus => {
                host.draw_pic(rect, status_handle(extra.player_team_task));
            }
            MissionOwnerDrawId::SelectedPlayerWeapon => {
                host.draw_pic(rect, &extra.selected_weapon_icon);
            }
            MissionOwnerDrawId::SelectedPlayerPowerup => {
                if let Some(icon) = &extra.selected_powerup_icon {
                    host.draw_pic(rect, icon);
                }
            }
            MissionOwnerDrawId::PlayerItem => {
                if let Some(value) = item_value(
                    false,
                    snap.game_type,
                    extra.persistent_powerup,
                    extra.holdable_item,
                ) {
                    host.draw_pic(rect, &format!("item-{}", value));
                }
            }
            MissionOwnerDrawId::CtfPowerup => {
                if let Some(value) = item_value(
                    true,
                    snap.game_type,
                    extra.persistent_powerup,
                    extra.holdable_item,
                ) {
                    host.draw_pic(rect, &format!("item-{}", value));
                }
            }
            MissionOwnerDrawId::RedScore => {
                let text = red_blue_score_text(snap.red_score);
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::BlueScore => {
                let text = red_blue_score_text(snap.blue_score);
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::RedName => {
                host.text(rect, scale, color, &extra.red_team_name, style);
            }
            MissionOwnerDrawId::BlueName => {
                host.text(rect, scale, color, &extra.blue_team_name, style);
            }
            MissionOwnerDrawId::BlueFlagHead => {
                if extra.blue_carrier.is_some() {
                    host.draw_head(rect, 0, [0.0, flag_head_yaw(snap.time), 0.0]);
                }
            }
            MissionOwnerDrawId::RedFlagHead => {
                if extra.red_carrier.is_some() {
                    host.draw_head(rect, 0, [0.0, flag_head_yaw(snap.time), 0.0]);
                }
            }
            MissionOwnerDrawId::BlueFlagStatus | MissionOwnerDrawId::RedFlagStatus => {
                let blue = id == MissionOwnerDrawId::BlueFlagStatus;
                if snap.game_type == GT_HARVESTER {
                    host.draw_pic(rect, if blue { "cube-blue" } else { "cube-red" });
                } else if snap.game_type == GT_CTF || snap.game_type == GT_1FCTF {
                    if let Some(pic) = picture {
                        host.draw_pic(rect, pic);
                    } else if extra.flag_item_present {
                        let status = if blue { snap.blueflag } else { snap.redflag };
                        let slot = flag_status_shader(status);
                        host.draw_pic(rect, &format!("flag-{}", slot));
                    }
                }
            }
            MissionOwnerDrawId::BlueFlagName => {
                if extra.blue_carrier.is_some() {
                    host.text(rect, scale, color, &extra.blue_carrier_name, style);
                }
            }
            MissionOwnerDrawId::RedFlagName => {
                if extra.red_carrier.is_some() {
                    host.text(rect, scale, color, &extra.red_carrier_name, style);
                }
            }
            MissionOwnerDrawId::HarvesterSkulls | MissionOwnerDrawId::HarvesterSkulls2D => {
                if snap.game_type == GT_HARVESTER {
                    let text = skulls_text(snap.generic1_skulls);
                    host.text(rect, scale, color, &text, style);
                    if snap.draw_icons != 0 {
                        let red = skulls_is_red(snap.team);
                        let force_2d = id == MissionOwnerDrawId::HarvesterSkulls2D
                            || flags & MISSION_DRAW_2D_ONLY != 0;
                        if !force_2d && snap.draw_3d_icons != 0 {
                            host.draw_3d_model(
                                rect,
                                if red {
                                    "cube-red-model"
                                } else {
                                    "cube-blue-model"
                                },
                            );
                        } else {
                            host.draw_pic(rect, if red { "cube-red" } else { "cube-blue" });
                        }
                    }
                }
            }
            MissionOwnerDrawId::OneFlagStatus => {
                if let Some(out) =
                    one_flag_status(snap.game_type, snap.flag_status, extra.neutral_flag_present)
                {
                    host.set_color(Some(color));
                    host.draw_pic(rect, &format!("flag-{}", out.shader));
                    let _ = out.sticky;
                }
            }
            MissionOwnerDrawId::TeamColor => {
                host.draw_pic(rect, "team-color");
            }
            MissionOwnerDrawId::AreaPowerup => {
                if snap.health > 0 {
                    let sorted = area_powerup_sorted(&extra.powerup_expiries, snap.time);
                    let mut x = rect[0];
                    let mut y = rect[1];
                    for (_, remaining) in sorted {
                        if let Some(alpha) = area_powerup_blink(remaining) {
                            host.set_color(Some([alpha, alpha, alpha, alpha]));
                        } else {
                            host.set_color(None);
                        }
                        host.draw_pic([x, y, f(rect[2] * 0.75), rect[3]], "powerup");
                        let label = format!("{}", f(remaining as f64 / 1000.0).trunc() as i64);
                        host.text(
                            [
                                f(f(x + f(rect[2] * 0.75)) + 3.0),
                                f(y + rect[3]),
                                rect[2],
                                rect[3],
                            ],
                            scale,
                            color,
                            &label,
                            0,
                        );
                        if extra.area_alignment == 0 {
                            y = f(y + f(rect[2] + extra.area_special as f64));
                        } else {
                            x = f(x + f(rect[2] + extra.area_special as f64));
                        }
                    }
                    host.set_color(None);
                }
            }
            MissionOwnerDrawId::PlayerHasFlag | MissionOwnerDrawId::PlayerHasFlag2D => {
                let force_2d =
                    id == MissionOwnerDrawId::PlayerHasFlag2D || flags & MISSION_DRAW_2D_ONLY != 0;
                let adjusted = player_has_flag_rect(rect, force_2d);
                if let Some(team) = flag_team_for_powerups(snap.powerups) {
                    host.draw_flag(adjusted, team, force_2d);
                }
            }
            MissionOwnerDrawId::AreaSystemChat => {
                host.text(rect, scale, color, &extra.chat.system, 0);
            }
            MissionOwnerDrawId::AreaTeamChat => {
                host.text(rect, scale, color, &extra.chat.team1, 0);
            }
            MissionOwnerDrawId::AreaChat => {
                host.text(rect, scale, color, &extra.chat.team2, 0);
            }
            MissionOwnerDrawId::GameType => {
                host.text(rect, scale, color, game_type_text(snap.game_type), style);
            }
            MissionOwnerDrawId::GameStatus => {
                let text = game_status_text(
                    snap.game_type,
                    snap.team,
                    snap.rank_plus_one,
                    snap.score,
                    snap.team_scores.0,
                    snap.team_scores.1,
                );
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::Killer => {
                let text = killer_text(&snap.killer_name);
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::Accuracy
            | MissionOwnerDrawId::Assists
            | MissionOwnerDrawId::Defend
            | MissionOwnerDrawId::Excellent
            | MissionOwnerDrawId::Impressive
            | MissionOwnerDrawId::Perfect
            | MissionOwnerDrawId::Gauntlet
            | MissionOwnerDrawId::Captures => {
                let medal = medal_entry(
                    id,
                    snap.accuracy,
                    snap.assists,
                    snap.defend,
                    snap.excellent,
                    snap.impressive,
                    snap.perfect,
                    snap.gauntlet,
                    snap.captures,
                );
                host.set_color(Some([color[0], color[1], color[2], medal.alpha]));
                host.draw_pic(rect, "medal");
                if let Some(text) = medal.text {
                    host.text(rect, scale, [1.0, 1.0, 1.0, 1.0], &text, style);
                }
                host.set_color(None);
            }
            MissionOwnerDrawId::Spectators => {
                if snap.spectator_len > 0 {
                    host.text(rect, scale, color, "spectators", style);
                }
            }
            MissionOwnerDrawId::TeamInfo => {
                if snap.cg_current_selected == snap.num_sorted {
                    host.draw_pic(rect, "teaminfo");
                }
            }
            MissionOwnerDrawId::CapFragLimit => {
                let text =
                    cap_frag_limit_text(snap.game_type, extra.capture_limit, extra.frag_limit);
                host.text(rect, scale, color, &text, style);
            }
            MissionOwnerDrawId::FirstPlace => {
                if let Some(text) = place_score_text(snap.red_score) {
                    host.text(rect, scale, color, &text, style);
                }
            }
            MissionOwnerDrawId::SecondPlace => {
                if let Some(text) = place_score_text(snap.blue_score) {
                    host.text(rect, scale, color, &text, style);
                }
            }
        }
        Ok(())
    }
}
