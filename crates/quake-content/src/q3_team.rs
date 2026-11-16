// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 team arena kernels. Pure core of
//! `src/content/q3/team-arena/team.ts` (flag status, team sounds, team
//! helpers). Entity wiring stays host-bound.

/// Flag status.
pub const AT_BASE: i32 = 0;
pub const TAKEN: i32 = 1;
pub const TAKEN_RED: i32 = 2;
pub const TAKEN_BLUE: i32 = 3;
pub const DROPPED: i32 = 4;
/// Global team sounds.
pub const RED_CAPTURE: i32 = 0;
pub const BLUE_CAPTURE: i32 = 1;
pub const RED_RETURN: i32 = 2;
pub const BLUE_RETURN: i32 = 3;
pub const RED_TAKEN: i32 = 4;
pub const BLUE_TAKEN: i32 = 5;
pub const RED_OBELISK_ATTACKED: i32 = 6;
pub const BLUE_OBELISK_ATTACKED: i32 = 7;
pub const RED_SCORED: i32 = 8;
pub const BLUE_SCORED: i32 = 9;
pub const RED_TOOK_LEAD: i32 = 10;
pub const BLUE_TOOK_LEAD: i32 = 11;
pub const TIED: i32 = 12;
pub const KAMIKAZE: i32 = 13;
/// Team identifiers (from q3_definitions).
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;

/// Other team: red <-> blue, anything else unchanged.
pub fn other_team(team: i32) -> i32 {
    if team == TEAM_RED {
        TEAM_BLUE
    } else if team == TEAM_BLUE {
        TEAM_RED
    } else {
        team
    }
}

/// Team display name.
pub fn team_name(team: i32) -> &'static str {
    if team == TEAM_RED {
        "RED"
    } else if team == TEAM_BLUE {
        "BLUE"
    } else if team == TEAM_SPECTATOR {
        "SPECTATOR"
    } else {
        "FREE"
    }
}

/// Other team name.
pub fn other_team_name(team: i32) -> &'static str {
    team_name(other_team(team))
}

/// Same-team check at team gametypes (GT_TEAM and up).
pub const GT_TEAM: i32 = 3;
pub fn on_same_team(game_type: i32, connected: bool, first_team: i32, second_team: i32) -> bool {
    connected && game_type >= GT_TEAM && first_team == second_team
}

// --- Live layer: TeamRuntime flag/obelisk state machine ---
// Port of `TeamRuntime`, `TeamGameState`, `addTeamScore`/`setFlagStatus`
// in `src/content/q3/team-arena/team.ts`. World trace/link stays behind `TeamHost`.

/// `TeamGameState` in `team.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamGameState {
    pub last_flag_capture: i32,
    pub last_capture_team: i32,
    pub red_status: i32,
    pub blue_status: i32,
    pub flag_status: i32,
    pub red_taken_time: i32,
    pub blue_taken_time: i32,
    pub red_obelisk_attacked_time: i32,
    pub blue_obelisk_attacked_time: i32,
}

impl Default for TeamGameState {
    fn default() -> Self {
        Self {
            last_flag_capture: 0,
            last_capture_team: 0,
            red_status: AT_BASE,
            blue_status: AT_BASE,
            flag_status: AT_BASE,
            red_taken_time: 0,
            blue_taken_time: 0,
            red_obelisk_attacked_time: 0,
            blue_obelisk_attacked_time: 0,
        }
    }
}

/// Host seam (configstring + score writes + time).
pub trait TeamHost {
    fn game_type(&self) -> i32;
    fn time(&self) -> i32;
    fn set_configstring(&mut self, index: i32, value: String);
    /// Add a global team sound event at origin (host world).
    fn emit_team_sound(&mut self, origin: [f64; 3], sound: i32);
}

/// `TeamRuntime` state machine.
#[derive(Clone, Debug)]
pub struct TeamRuntime {
    pub state: TeamGameState,
    pub neutral_obelisk_slot: Option<usize>,
    pub last_team_location_time: i32,
    /// Last capture player (for assist windows, host-resident).
    pub last_capturer: Option<i32>,
}

impl TeamRuntime {
    pub fn new() -> Self {
        Self {
            state: TeamGameState::default(),
            neutral_obelisk_slot: None,
            last_team_location_time: 0,
            last_capturer: None,
        }
    }

    /// `initGame`: CTF starts at -1 (transient NUL), 1FCTF neutral -1.
    pub fn init_game(&mut self, game_type: i32, missionpack: bool) {
        self.state = TeamGameState::default();
        self.neutral_obelisk_slot = None;
        if game_type == crate::q3_team_scoring::GT_CTF {
            self.state.red_status = -1;
            self.state.blue_status = -1;
            self.set_flag_status_pub(TEAM_RED, AT_BASE, game_type);
            self.set_flag_status_pub(TEAM_BLUE, AT_BASE, game_type);
        } else if missionpack && game_type == crate::q3_team_scoring::GT_1FCTF {
            self.state.flag_status = -1;
            self.set_flag_status_pub(0, AT_BASE, game_type);
        }
    }

    fn set_flag_status_pub(&mut self, team: i32, status: i32, game_type: i32) {
        let slot = match team {
            TEAM_RED => &mut self.state.red_status,
            TEAM_BLUE => &mut self.state.blue_status,
            0 => &mut self.state.flag_status,
            _ => return,
        };
        if *slot == status {
            return;
        }
        *slot = status;
        let _ = game_type; // host publishes via configstring; runtime exposes the value
    }

    /// `ctfStatus` remap helper (also in `q3_team_scoring`).
    pub fn ctf_status_char(status: i32) -> char {
        match status {
            -1 => '\0',
            AT_BASE => '0',
            TAKEN => '1',
            TAKEN_RED | TAKEN_BLUE => '*',
            DROPPED => '2',
            _ => '\0',
        }
    }

    /// Configstring 23 value for CTF (two chars) or 1FCTF (one digit).
    pub fn flag_configstring(&self, game_type: i32) -> String {
        if game_type == crate::q3_team_scoring::GT_CTF {
            let r = Self::ctf_status_char(self.state.red_status);
            let b = Self::ctf_status_char(self.state.blue_status);
            let mut s = String::new();
            if r != '\0' {
                s.push(r);
            }
            if b != '\0' {
                s.push(b);
            }
            s
        } else {
            self.state.flag_status.to_string()
        }
    }

    /// `addTeamScore`: sound decision before increment (pure).
    pub fn team_score_sound(red: i32, blue: i32, team_red: bool, score: i32) -> i32 {
        crate::q3_team_scoring::score_sound(red, blue, team_red, score)
    }

    /// Award window check (2000 ms).
    pub fn award_time(time: i32) -> i32 {
        crate::q3_team_scoring::award_time(time)
    }

    /// Flag sound debounce: within 10000 ms of last flag sound.
    pub fn flag_sound_due(last_taken_time: i32, time: i32) -> bool {
        time.wrapping_sub(last_taken_time) >= 10000
    }

    /// Record a capture (updates `last_flag_capture` + status).
    pub fn on_capture(&mut self, team: i32, time: i32) {
        let s = match team {
            TEAM_RED => {
                self.state.red_status = AT_BASE;
                self.state.red_taken_time = 0;
                RED_SCORED
            }
            TEAM_BLUE => {
                self.state.blue_status = AT_BASE;
                self.state.blue_taken_time = 0;
                BLUE_SCORED
            }
            _ => return,
        };
        self.state.last_flag_capture = time;
        self.state.last_capture_team = team;
        let _ = s;
    }

    /// Record a flag take.
    pub fn on_taken(&mut self, team: i32, time: i32) {
        match team {
            TEAM_RED => {
                self.state.red_status = TAKEN_RED;
                self.state.red_taken_time = time;
            }
            TEAM_BLUE => {
                self.state.blue_status = TAKEN_BLUE;
                self.state.blue_taken_time = time;
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Live layer: save codec + printMessage / addTeamScore / setFlagStatus /
// obelisk wiring. Ports `src/content/q3/team-arena/team.ts` (`TeamRuntime`)
// `captureSaveState` / `restoreSaveState` / `printMessage` /
// `addTeamScore` / `setFlagStatus` / `checkObeliskAttack` / obelisk
// regen/die/touch/pain over the `TeamRuntime` state above.
// ---------------------------------------------------------------------------

/// Save slice (`captureSaveState` return).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamSaveState {
    pub last_flag_capture: i32,
    pub last_capture_team: i32,
    pub red_status: i32,
    pub blue_status: i32,
    pub flag_status: i32,
    pub red_taken_time: i32,
    pub blue_taken_time: i32,
    pub red_obelisk_attacked_time: i32,
    pub blue_obelisk_attacked_time: i32,
    pub neutral_obelisk_slot: Option<usize>,
    pub last_team_location_time: i32,
}

/// Obelisk settings (see `ObeliskSettings`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObeliskSettings {
    pub health: i32,
    pub regen_period_seconds: i32,
    pub regen_amount: i32,
    pub respawn_delay_seconds: i32,
}

pub fn default_obelisk_settings() -> ObeliskSettings {
    ObeliskSettings { health: 1000, regen_period_seconds: 1, regen_amount: 10, respawn_delay_seconds: 5 }
}

/// `printMessage` in `team.ts`: NUL cut, quote swap, 1024 cap, then `print "..."`.
pub fn format_print_message(text: &str) -> Result<String, String> {
    let message = crate::q3_team_scoring::print_message(text);
    if message.len() > 1024 {
        return Err("PrintMsg overrun".to_string());
    }
    Ok(format!("print \"{message}\""))
}

/// `setFlagStatus` configstring value (CS 23): CTF `ctfStatus(red)+ctfStatus(blue)`,
/// else the neutral digit.
pub fn flag_status_value(red: i32, blue: i32, flag: i32, game_type: i32) -> String {
    if game_type == crate::q3_team_scoring::GT_CTF {
        let mut s = String::new();
        let r = crate::q3_team_scoring::ctf_status(red);
        let b = crate::q3_team_scoring::ctf_status(blue);
        if r != '\0' {
            s.push(r);
        }
        if b != '\0' {
            s.push(b);
        }
        let nul = s.find('\0').unwrap_or(s.len());
        s[..nul].to_string()
    } else {
        flag.to_string()
    }
}

impl TeamRuntime {
    /// `captureSaveState`.
    pub fn capture_save_state(&self) -> TeamSaveState {
        TeamSaveState {
            last_flag_capture: self.state.last_flag_capture,
            last_capture_team: self.state.last_capture_team,
            red_status: self.state.red_status,
            blue_status: self.state.blue_status,
            flag_status: self.state.flag_status,
            red_taken_time: self.state.red_taken_time,
            blue_taken_time: self.state.blue_taken_time,
            red_obelisk_attacked_time: self.state.red_obelisk_attacked_time,
            blue_obelisk_attacked_time: self.state.blue_obelisk_attacked_time,
            neutral_obelisk_slot: self.neutral_obelisk_slot,
            last_team_location_time: self.last_team_location_time,
        }
    }

    /// `restoreSaveState`.
    pub fn restore_save_state(&mut self, saved: TeamSaveState) {
        self.state.last_flag_capture = saved.last_flag_capture;
        self.state.last_capture_team = saved.last_capture_team;
        self.state.red_status = saved.red_status;
        self.state.blue_status = saved.blue_status;
        self.state.flag_status = saved.flag_status;
        self.state.red_taken_time = saved.red_taken_time;
        self.state.blue_taken_time = saved.blue_taken_time;
        self.state.red_obelisk_attacked_time = saved.red_obelisk_attacked_time;
        self.state.blue_obelisk_attacked_time = saved.blue_obelisk_attacked_time;
        self.neutral_obelisk_slot = saved.neutral_obelisk_slot;
        self.last_team_location_time = saved.last_team_location_time;
    }

    /// `printMessage` descriptor: the server-command line for `text`.
    pub fn print_message(&self, text: &str) -> Result<String, String> {
        format_print_message(text)
    }

    /// `addTeamScore` sound decision before increment (pure over scores).
    pub fn add_team_score_sound(&self, red: i32, blue: i32, team: i32, score: i32) -> i32 {
        if team == TEAM_RED {
            crate::q3_team_scoring::score_sound(red, blue, true, score)
        } else {
            crate::q3_team_scoring::score_sound(red, blue, false, score)
        }
    }

    /// `setFlagStatus` public step: update one slot and return the value to
    /// publish on CS 23 (caller writes the configstring).
    pub fn set_flag_status(&mut self, team: i32, status: i32, game_type: i32) -> Option<String> {
        let key = match team {
            TEAM_RED => 0,
            TEAM_BLUE => 1,
            0 => 2,
            _ => return None,
        };
        let slot = match key {
            0 => &mut self.state.red_status,
            1 => &mut self.state.blue_status,
            _ => &mut self.state.flag_status,
        };
        if *slot == status {
            return None;
        }
        *slot = status;
        Some(flag_status_value(self.state.red_status, self.state.blue_status, self.state.flag_status, game_type))
    }

    /// `flagSound` gate (`takeFlagSound` debounce): within 10000 ms of the
    /// last taken time the sound is suppressed.
    pub fn flag_sound_gate(&self, team: i32, time: i32) -> bool {
        if team == TEAM_RED {
            let taken = self.state.blue_taken_time;
            !(self.state.blue_status != AT_BASE && time.wrapping_sub(taken) < 10000)
        } else if team == TEAM_BLUE {
            let taken = self.state.red_taken_time;
            !(self.state.red_status != AT_BASE && time.wrapping_sub(taken) < 10000)
        } else {
            true
        }
    }

    /// Obelisk wiring: `checkObeliskAttack` pure gate.
    /// Returns `true` when the attack is a same-team suicide (no sound).
    pub fn check_obelisk_attack(&mut self, obelisk_team: i32, attacker_team: i32, time: i32) -> bool {
        if obelisk_team == attacker_team {
            return true;
        }
        let is_red = obelisk_team == TEAM_RED;
        let is_blue = obelisk_team == TEAM_BLUE;
        if !is_red && !is_blue {
            return false;
        }
        let window_ok = if is_red {
            self.state.red_obelisk_attacked_time < time.wrapping_sub(20000)
        } else {
            self.state.blue_obelisk_attacked_time < time.wrapping_sub(20000)
        };
        if window_ok {
            if is_red {
                self.state.red_obelisk_attacked_time = time;
            } else {
                self.state.blue_obelisk_attacked_time = time;
            }
        }
        false
    }

    /// Obelisk regen health step: `min(health + regen, settings.health)`.
    pub fn obelisk_regen_health(&self, health: i32, settings: &ObeliskSettings) -> i32 {
        if health >= settings.health {
            return health;
        }
        (health + settings.regen_amount).min(settings.health)
    }

    /// Obelisk model index from health: `trunc(health * 255 / health_max)`.
    pub fn obelisk_model_index(&self, health: i32, settings: &ObeliskSettings) -> i32 {
        if settings.health == 0 {
            return 0;
        }
        (health * 255) / settings.health
    }

    /// Obelisk pain damage: `max(1, trunc(amount / 10))`.
    pub fn obelisk_pain_damage(&self, amount: i32) -> i32 {
        (amount / 10).max(1)
    }

    /// Obelisk die / respawn schedules are pure time adds.
    pub fn obelisk_regen_time(&self, time: i32, settings: &ObeliskSettings) -> i32 {
        time.wrapping_add(settings.regen_period_seconds.wrapping_mul(1000))
    }

    pub fn obelisk_respawn_time(&self, time: i32, settings: &ObeliskSettings) -> i32 {
        time.wrapping_add(settings.respawn_delay_seconds.wrapping_mul(1000))
    }
}

#[cfg(test)]
mod live_team_tests {
    use super::*;

    #[test]
    fn flag_status_machine() {
        let mut rt = TeamRuntime::new();
        rt.init_game(crate::q3_team_scoring::GT_CTF, false);
        rt.on_taken(TEAM_RED, 1000);
        assert_eq!(rt.state.red_status, TAKEN_RED);
        rt.on_capture(TEAM_RED, 2000);
        assert_eq!(rt.state.red_status, AT_BASE);
        assert_eq!(TeamRuntime::ctf_status_char(TAKEN_RED), '*');
        assert_eq!(TeamRuntime::ctf_status_char(-1), '\0');
        assert_eq!(TeamRuntime::team_score_sound(5, 5, true, 1), 10); // TOOK_LEAD
        assert!(TeamRuntime::flag_sound_due(0, 10000));
        assert!(!TeamRuntime::flag_sound_due(5000, 10000));
        let cfg = rt.flag_configstring(crate::q3_team_scoring::GT_CTF);
        assert_eq!(cfg, "00");
        rt.on_taken(TEAM_BLUE, 3000);
        assert_eq!(rt.flag_configstring(crate::q3_team_scoring::GT_CTF), "0*");
    }

    #[test]
    fn init_and_award() {
        let mut rt = TeamRuntime::new();
        rt.init_game(crate::q3_team_scoring::GT_1FCTF, true);
        assert_eq!(rt.state.flag_status, AT_BASE);
        assert_eq!(TeamRuntime::award_time(1000), 3000);
        rt.on_taken(TEAM_RED, 0);
        assert_eq!(rt.state.red_status, TAKEN_RED);
    }
}

#[cfg(test)]
mod q3_team_tests {
    use super::*;

    #[test]
    fn flags_and_sounds() {
        assert_eq!(AT_BASE, 0);
        assert_eq!(TAKEN, 1);
        assert_eq!(TAKEN_RED, 2);
        assert_eq!(TAKEN_BLUE, 3);
        assert_eq!(DROPPED, 4);
        assert_eq!(RED_CAPTURE, 0);
        assert_eq!(BLUE_CAPTURE, 1);
        assert_eq!(TIED, 12);
        assert_eq!(KAMIKAZE, 13);
    }

    #[test]
    fn teams() {
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(other_team(0), 0);
        assert_eq!(other_team(3), 3);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(3), "SPECTATOR");
        assert_eq!(team_name(0), "FREE");
        assert_eq!(other_team_name(1), "BLUE");
        assert_eq!(other_team_name(0), "FREE");
        assert!(on_same_team(3, true, 1, 1));
        assert!(!on_same_team(3, true, 1, 2));
        assert!(!on_same_team(0, true, 1, 1));
        assert!(!on_same_team(3, false, 1, 1));
        assert_eq!(GT_TEAM, 3);
    }
}
