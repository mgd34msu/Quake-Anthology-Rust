// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/flags.ts`, `types.ts`, and `techs.ts`:
//! flag effects, spawnflags, scoring, and tech formulas.

/// `Q2CtfRules` defaults in `src/content/q2/multiplayer/ctf/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfRules {
    pub force_join: String,
    pub competition: i32,
    pub match_lock: bool,
    pub election_percentage: i32,
    pub match_minutes: i32,
    pub setup_minutes: i32,
    pub start_seconds: i32,
    pub admin_password: String,
    pub warp_list: Vec<String>,
    pub capture_limit: i32,
    pub instant_weapons: bool,
}

/// `createQ2CtfRules` defaults.
pub fn create_q2_ctf_rules() -> Q2CtfRules {
    Q2CtfRules {
        force_join: String::new(),
        competition: 0,
        match_lock: true,
        election_percentage: 66,
        match_minutes: 20,
        setup_minutes: 10,
        start_seconds: 20,
        admin_password: String::new(),
        warp_list: ["q2ctf1", "q2ctf2", "q2ctf3", "q2ctf4", "q2ctf5"]
            .iter()
            .map(|name| name.to_string())
            .collect(),
        capture_limit: 0,
        instant_weapons: false,
    }
}

/// `otherCtfTeam`: 1 <-> 2.
pub fn other_ctf_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}

/// `ctfTeamName`: 1 RED, 2 BLUE, else UNKNOWN.
pub fn ctf_team_name(team: i32) -> &'static str {
    if team == 1 {
        "RED"
    } else if team == 2 {
        "BLUE"
    } else {
        "UNKNOWN"
    }
}

/// Flag effects: red 0x40000, blue 0x80000.
pub const FLAG_EFFECT_RED: i32 = 0x40000;
pub const FLAG_EFFECT_BLUE: i32 = 0x80000;
/// Dropped flag spawnflags mask.
pub const DROPPED_MASK: i32 = 0x30000;
/// Used-targets spawnflag.
pub const TARGETS_FLAG: i32 = 0x40000;
/// Dropped flag spawnflags.
pub const DROPPED_SPAWNFLAGS: i32 = 0x10000;
/// Base flag spawnflags.
pub const BASE_SPAWNFLAGS: i32 = 0;
/// Flag animation frame base.
pub const FLAG_FRAME_BASE: i32 = 173;
/// Flag animation frames.
pub const FLAG_FRAME_COUNT: i32 = 16;
/// Flag return delay.
pub const RETURN_DELAY: f64 = 30.0;
/// Drop fuse grace (owner pickup block).
pub const DROP_GRACE: f64 = 2.0;
/// Drop throw distance and z.
pub const DROP_FORWARD: f64 = 24.0;
pub const DROP_DOWN: f64 = 16.0;
/// Drop throw speed and up.
pub const DROP_SPEED: f64 = 100.0;
pub const DROP_UP: f64 = 300.0;
/// Flag setup drop distance.
pub const SETUP_DROP: f64 = 128.0;
/// Score values: return 1, capture 15, assists 1/2, defenses 1/2.
pub const SCORE_RETURN: i32 = 1;
pub const SCORE_CAPTURE: i32 = 15;
pub const SCORE_ASSIST_RETURN: i32 = 1;
pub const SCORE_ASSIST_FRAG: i32 = 2;
pub const SCORE_CARRIER_FRAG: i32 = 2;
pub const SCORE_DEFENSE: i32 = 1;
/// Assist window.
pub const ASSIST_WINDOW: f64 = 10.0;
/// Defense near distance.
pub const DEFENSE_DISTANCE: f64 = 400.0;
/// Defense hurt window.
pub const DEFENSE_HURT_WINDOW: f64 = 8.0;
/// Flag effect bits cleared on effects refresh.
pub const EFFECT_CLEAR: i32 = 0xc0000;
/// Foodcube drop effect.
pub const FOODCUBE_EFFECT: i32 = 0x200;
/// Flag team from classname.
pub fn flag_team(classname: &str) -> Option<i32> {
    match classname {
        "item_flag_team1" => Some(1),
        "item_flag_team2" => Some(2),
        _ => None,
    }
}

/// Other team.
pub fn other_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}

/// Team name.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}

/// Flag effect by team.
pub fn flag_effect(team: i32) -> i32 {
    if team == 1 {
        FLAG_EFFECT_RED
    } else {
        FLAG_EFFECT_BLUE
    }
}

/// Dropped: spawnflags have the 0x30000 bits.
pub fn is_dropped(spawnflags: i32) -> bool {
    (spawnflags & DROPPED_MASK) != 0
}

/// Flag animation frame advance (16-frame cycle from 173).
pub fn flag_frame(frame: i32) -> i32 {
    FLAG_FRAME_BASE
        + ((((frame - FLAG_FRAME_BASE + 1) % FLAG_FRAME_COUNT) + FLAG_FRAME_COUNT)
            % FLAG_FRAME_COUNT)
}

/// Drop grace: owner pickup blocked until timestamp + 2.
pub fn drop_grace(timestamp: f64, now: f64) -> bool {
    now < timestamp + DROP_GRACE
}

/// Dropped flag origin: forward 24 then down 16.
pub fn drop_origin(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * DROP_FORWARD,
        origin[1] + forward[1] * DROP_FORWARD,
        origin[2] + forward[2] * DROP_FORWARD - DROP_DOWN,
    ]
}

/// Dropped flag velocity: forward*100, z 300.
pub fn drop_velocity(forward: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * DROP_SPEED,
        forward[1] * DROP_SPEED,
        forward[2] * DROP_SPEED + DROP_UP,
    ]
}

/// Effects refresh: clear 0xC0000, re-add the carried team effect when alive.
pub fn effects(effects: i32, carried: Option<i32>, health: i32) -> i32 {
    let cleared = effects & !EFFECT_CLEAR;
    match carried {
        Some(team) if health > 0 => cleared | flag_effect(team),
        _ => cleared,
    }
}

/// Assist due: event within 10s of now.
pub fn assist_due(event: Option<f64>, now: f64) -> bool {
    match event {
        Some(at) => at + ASSIST_WINDOW > now,
        None => false,
    }
}

/// Defense near check.
pub fn defense_near(distance: f64) -> bool {
    distance < DEFENSE_DISTANCE
}

/// Carrier-defense hurt window.
pub fn carrier_defense_due(hurt_at: Option<f64>, now: f64) -> bool {
    match hurt_at {
        Some(at) => now - at < DEFENSE_HURT_WINDOW,
        None => false,
    }
}

#[cfg(test)]
mod q2_ctf_tests {
    use super::*;

    #[test]
    fn teams_and_flags() {
        assert_eq!(flag_team("item_flag_team1"), Some(1));
        assert_eq!(flag_team("item_flag_team2"), Some(2));
        assert_eq!(flag_team("unknown"), None);
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(0), "UNKNOWN");
        assert_eq!(flag_effect(1), 0x40000);
        assert_eq!(flag_effect(2), 0x80000);
        assert!(is_dropped(0x10000));
        assert!(is_dropped(0x20000));
        assert!(!is_dropped(0));
        assert!(!is_dropped(TARGETS_FLAG));
    }

    #[test]
    fn frames_and_drops() {
        assert_eq!(flag_frame(173), 174);
        assert_eq!(flag_frame(188), 173);
        assert!(drop_grace(10.0, 11.5));
        assert!(!drop_grace(10.0, 12.5));
        assert_eq!(
            drop_origin([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [24.0, 0.0, -16.0]
        );
        assert_eq!(drop_velocity([1.0, 0.0, 0.0]), [100.0, 0.0, 300.0]);
        assert_eq!(effects(0xc0000, Some(1), 100), 0x40000);
        assert_eq!(effects(0xc0000, None, 100), 0);
        assert_eq!(effects(0xc0000, Some(2), 0), 0);
        assert!(assist_due(Some(5.0), 14.0));
        assert!(!assist_due(Some(5.0), 16.0));
        assert!(defense_near(399.0));
        assert!(!defense_near(400.0));
        assert!(carrier_defense_due(Some(5.0), 12.0));
        assert!(!carrier_defense_due(Some(5.0), 13.5));
        assert_eq!(SCORE_RETURN, 1);
        assert_eq!(SCORE_CAPTURE, 15);
        assert_eq!(FOODCUBE_EFFECT, 0x200);
    }

    #[test]
    fn rules_and_teams() {
        let rules = create_q2_ctf_rules();
        assert_eq!(rules.election_percentage, 66);
        assert!(rules.match_lock);
        assert_eq!(rules.warp_list.len(), 5);
        assert_eq!(rules.capture_limit, 0);
        assert_eq!(other_ctf_team(1), 2);
        assert_eq!(other_ctf_team(2), 1);
        assert_eq!(ctf_team_name(1), "RED");
        assert_eq!(ctf_team_name(2), "BLUE");
        assert_eq!(ctf_team_name(0), "UNKNOWN");
    }
}
