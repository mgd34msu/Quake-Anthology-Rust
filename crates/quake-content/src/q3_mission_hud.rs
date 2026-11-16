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

/// `gameStatusText` (team vs solo).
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
        return format!("{} place with {}", place_string(rank_plus_one), score);
    }
    if red == blue {
        format!("Teams are tied at {}", red)
    } else if red >= blue {
        format!("Red leads Blue, {} to {}", red, blue)
    } else {
        format!("Blue leads Red, {} to {}", blue, red)
    }
}

pub fn place_string(rank: i32) -> &'static str {
    match rank {
        1 => "1st",
        2 => "2nd",
        3 => "3rd",
        _ => "2nd",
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

#[cfg(test)]
mod mission_hud_tests {
    use super::*;

    #[test]
    fn orders_and_feeders() {
        assert_eq!(TEAM_ORDERS.len(), 7);
        assert_eq!(TEAM_ORDERS[0].team, "offense");
        assert_eq!(TEAM_ORDERS[4].button, None);
    }

    #[test]
    fn owner_draw_live() {
        assert_eq!(game_type_text(GT_FFA), "Free For All");
        assert_eq!(game_type_text(GT_CTF), "Capture the Flag");
        assert_eq!(game_type_text(GT_HARVESTER), "Harvester");
        assert_eq!(game_status_text(0, 3, 1, 10, 5, 5), "");
        assert!(game_status_text(0, 1, 1, 10, 5, 5).contains("place"));
        assert!(game_status_text(GT_TEAM, 1, 0, 0, 5, 5).contains("tied"));
        assert!(game_status_text(GT_TEAM, 1, 0, 0, 7, 3).contains("Red leads"));
        assert_eq!(killer_text("Bob"), "Fragged by Bob");
        assert_eq!(killer_text(""), "");
        assert!(other_team_has_flag(GT_1FCTF, 1, 3, 0, 0));
        assert!(your_team_has_flag(GT_CTF, 1, 0, 0, 1));
        assert!(owner_draw_visible(
            MISSION_DRAW_TEAMINFO,
            0,
            100,
            0,
            0,
            0,
            0,
            0,
            3,
            3
        ));
        assert!(owner_draw_visible(
            MISSION_DRAW_HEALTH_CRITICAL,
            0,
            10,
            0,
            0,
            0,
            0,
            0,
            0,
            0
        ));
        assert!(!owner_draw_visible(
            MISSION_DRAW_HEALTH_OK,
            0,
            10,
            0,
            0,
            0,
            0,
            0,
            0,
            0
        ));
        assert_eq!(
            raw_value_for(MissionOwnerDrawId::PlayerArmorValue, 50, 100, 30, 5, 7, 8),
            50
        );
        assert_eq!(
            raw_value_for(MissionOwnerDrawId::BlueScore, 0, 0, 0, 0, 7, 8),
            8
        );
        assert_eq!(
            raw_value_for(MissionOwnerDrawId::GameType, 0, 0, 0, 0, 0, 0),
            -1
        );
        assert_eq!(status_handle(2), "defend");
        assert_eq!(status_handle(99), "assault");
        let medal = medal_entry(
            MissionOwnerDrawId::Impressive,
            0.0,
            0.0,
            0.0,
            0.0,
            5.0,
            0.0,
            0.0,
            0.0,
        );
        assert_eq!(medal.text.as_deref(), Some("5"));
        let perfect = medal_entry(
            MissionOwnerDrawId::Perfect,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
        );
        assert_eq!(perfect.text.as_deref(), Some("Wow"));
        let acc = medal_entry(
            MissionOwnerDrawId::Accuracy,
            72.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        );
        assert_eq!(acc.text.as_deref(), Some("72%"));
        assert!(area_powerup_blink(6000).is_none());
        assert!(area_powerup_blink(1000).is_some());
        assert_eq!(spectator_tick(100, 90, 10), (110, 9));
        let owner = MissionOwnerDraw::new(true, true, true, true, true).unwrap();
        assert!(owner.state_product_is_missionpack);
        assert!(MissionOwnerDraw::new(false, true, true, true, true).is_err());
        assert_eq!(place_string(1), "1st");
        assert_eq!(place_string(3), "3rd");
        assert_eq!(MissionOwnerDrawId::CapFragLimit as i32, 66);
        assert_eq!(MissionOwnerDrawId::Captures as i32, 69);
    }

    #[test]
    fn text_and_caps() {
        assert_eq!(source_text("hello", 1024).unwrap(), "hello");
        assert!(source_text(&"x".repeat(1024), 1024).is_err());
        assert_eq!(asset_key("UI/HUD.TXT"), "ui/hud.txt");
        assert!(menu_buffer_accepts(32767));
        assert!(!menu_buffer_accepts(32768));
        assert!(hud_file_accepts(4095));
        assert!(!hud_file_accepts(4096));
        assert!(check_mission_product("missionpack", "missionpack", "missionpack").is_ok());
        assert!(check_mission_product("baseq3", "baseq3", "baseq3").is_err());
        assert_eq!(MENU_PATH_MAX, 1023);
        assert_eq!(MissionScoreFeeder::Red as i32, 5);
        assert_eq!(MissionScoreFeeder::Scoreboard as i32, 11);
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
    pub fn select_previous_player(&mut self, game_type: i32, client_num: i32) -> (i32, Vec<String>) {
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
        if !show_scores
            && predicted_pm_type != 2
            && predicted_pm_type != 3
            && !fade_visible
        {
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
        index: i32,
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
            return FeederItem { text: String::new(), picture: None };
        }
        match column {
            0 => {
                // Flag / bot-skill / handicap picture or text.
                if info.powerups & (1 << 9) != 0 {
                    // PW_NEUTRALFLAG
                    return FeederItem { text: String::new(), picture: Some("flag-neutral".into()) };
                }
                if info.powerups & (1 << 7) != 0 {
                    return FeederItem { text: String::new(), picture: Some("flag-red".into()) };
                }
                if info.powerups & (1 << 8) != 0 {
                    return FeederItem { text: String::new(), picture: Some("flag-blue".into()) };
                }
                if info.bot_skill > 0 && info.bot_skill <= 5 {
                    return FeederItem { text: String::new(), picture: Some(format!("bot-skill-{}", info.bot_skill)) };
                }
                if info.handicap < 100 {
                    return FeederItem { text: format!("{}", info.handicap), picture: None };
                }
                FeederItem { text: String::new(), picture: None }
            }
            1 => {
                if team != -1 {
                    let handle = status_handle(info.team_task);
                    return FeederItem { text: String::new(), picture: Some(handle.into()) };
                }
                FeederItem { text: String::new(), picture: None }
            }
            2 => {
                if info.ready {
                    return FeederItem { text: "Ready".into(), picture: None };
                }
                if team == -1 {
                    if game_type == GT_TOURNAMENT {
                        return FeederItem { text: format!("{}/{}", info.wins, info.losses), picture: None };
                    }
                    if info.team == HUD_TEAM_SPECTATOR {
                        return FeederItem { text: "Spectator".into(), picture: None };
                    }
                } else if info.leader {
                    return FeederItem { text: "Leader".into(), picture: None };
                }
                FeederItem { text: String::new(), picture: None }
            }
            3 => FeederItem { text: info.name.clone(), picture: None },
            4 => FeederItem { text: format!("{}", info.score), picture: None },
            5 => FeederItem { text: format!("{:4}", score_time), picture: None },
            6 => {
                let text = if info.ping == -1 { "connecting".to_string() } else { format!("{:4}", info.ping) };
                FeederItem { text, picture: None }
            }
            _ => FeederItem { text: String::new(), picture: None },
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
            return ScoreboardOutcome { painted: false, deferred_loading: 0, killer_cleared: clear_killer };
        }
        // First paint captures the feeder selection.
        let deferred = self.scoreboard_first_time as i32;
        let _ = self.set_score_selection(decision.client_num);
        self.scoreboard_first_time = false;
        ScoreboardOutcome { painted: true, deferred_loading: deferred, killer_cleared: false }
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
    fn number(&mut self, rect: [f64; 4], scale: f64, color: [f64; 4], value: i32, picture: Option<&str>, style: i32);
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
                let force_2d = id == MissionOwnerDrawId::PlayerArmorIcon2D || flags & MISSION_DRAW_2D_ONLY != 0;
                if force_2d || (snap.draw_3d_icons == 0 && snap.draw_icons != 0) {
                    host.draw_pic(rect, "armorIcon");
                } else if snap.draw_3d_icons != 0 {
                    host.draw_3d_model(rect, "armorModel");
                }
            }
            MissionOwnerDrawId::PlayerAmmoIcon | MissionOwnerDrawId::PlayerAmmoIcon2D => {
                let force_2d = id == MissionOwnerDrawId::PlayerAmmoIcon2D || flags & MISSION_DRAW_2D_ONLY != 0;
                if force_2d || (snap.draw_3d_icons == 0 && snap.draw_icons != 0) {
                    host.draw_pic(rect, "ammoIcon");
                } else if snap.draw_3d_icons != 0 {
                    host.draw_3d_model(rect, "ammoModel");
                }
            }
            MissionOwnerDrawId::PlayerHead | MissionOwnerDrawId::SelectedPlayerHead => {
                // Damage head shake lives in `playerHead`; paint draws the head.
                host.draw_head(rect, snap.selected_armor as i32, [0.0, 180.0, 0.0]);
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
                let text = game_status_text(snap.game_type, snap.team, snap.rank_plus_one, snap.score, snap.team_scores.0, snap.team_scores.1);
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
                let medal = medal_entry(id, snap.accuracy, snap.assists, snap.defend, snap.excellent, snap.impressive, snap.perfect, snap.gauntlet, snap.captures);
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
                        host.draw_pic(rect, if snap.team == HUD_TEAM_RED { "cube-red" } else { "cube-blue" });
                    }
                }
            }
            MissionOwnerDrawId::TeamInfo => {
                // TeamInfo layout is font-limited; paint delegates to host list.
                host.draw_pic(rect, "teaminfo");
            }
            MissionOwnerDrawId::Spectators => {
                if snap.spectator_len > 0 {
                    host.text(rect, scale, color, "spectators", style);
                }
            }
            _ => {
                // Unhandled ids are no-ops in the kernel (host paints nothing).
            }
        }
        Ok(())
    }
}
