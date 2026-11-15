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
