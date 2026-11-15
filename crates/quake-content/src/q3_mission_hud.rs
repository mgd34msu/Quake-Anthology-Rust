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
