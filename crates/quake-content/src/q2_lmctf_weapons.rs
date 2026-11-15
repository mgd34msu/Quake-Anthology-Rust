// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF weapon + admin kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/weapons.ts` and `admin.ts`.

use crate::q2_lmctf_match::LmctfMatch;
use crate::q2_lmctf_types::LmctfRules;

/// Plasma ammo cost.
pub const PLASMA_COST: i32 = 9;
/// Plasma double-cost flag (8192 suppresses the extra cell).
pub const DOUBLE_COST_FLAG: i32 = 8192;
/// Plasma empty sound cadence.
pub const EMPTY_CADENCE: f64 = 1.0;
/// Plasma vent frame.
pub const VENT_FRAME: i32 = 35;
/// Plasma player model.
pub const PLASMA_PLAYER_MODEL: i32 = 12;
/// Plasma kick speed.
pub const PLASMA_KICK: f64 = 2.0;
/// Plasma projection offsets.
pub const PLASMA_PROJECTION: [f64; 3] = [8.0, 8.0, -8.0];
/// Plasma quantity/warning.
pub const PLASMA_QUANTITY: i32 = 10;
pub const PLASMA_WARNING: i32 = 10;
/// Referee extra flag bits.
pub const FLAG_REFEREE: i32 = 2;
pub const FLAG_FORCED: i32 = 4;
/// Rcon flags.
pub const FLAG_RCON: i32 = 6;
/// Plasma mode message.
pub fn plasma_mode_text(bounce: bool) -> &'static str {
    if bounce {
        "bounce plasma\n"
    } else {
        "spread plasma\n"
    }
}

/// Plasma ammo cost with the double-cost flag.
pub fn plasma_cost(flags: i32) -> i32 {
    if (flags & DOUBLE_COST_FLAG) == 0 {
        PLASMA_COST + 1
    } else {
        PLASMA_COST
    }
}

/// Fires when ammo is at least 1.
pub fn can_fire(ammo: i32) -> bool {
    ammo >= 1
}

/// Vent sound: ready frame 35 with no attack.
pub fn vent_due(phase: &str, frame: i32, attack: bool, latched: bool, pending: bool) -> bool {
    phase == "ready" && frame == VENT_FRAME && !attack && !latched && !pending
}

/// Rcon grant flags.
pub fn rcon_flags(current: i32) -> i32 {
    current | FLAG_RCON
}

/// Referee grant flags: add 2, clear 4.
pub fn referee_flags(current: i32) -> i32 {
    (current | FLAG_REFEREE) & !FLAG_FORCED
}

/// Failed password clear.
pub fn failed_flags(current: i32) -> i32 {
    current & !FLAG_RCON
}

/// Referee check.
pub fn is_referee(extra: i32) -> bool {
    (extra & FLAG_REFEREE) != 0
}

/// Rcon check.
pub fn is_rcon(extra: i32) -> bool {
    (extra & FLAG_RCON) == FLAG_RCON
}

/// Pause command eligible (referee only).
pub fn pause_eligible(extra: i32) -> bool {
    is_referee(extra)
}

/// Outcome of `lmctfAdminCommand` (`admin.ts`).
///
/// `actor_print` goes to the command issuer, `broadcast_print` to all
/// players. The `LmctfMatch` argument is already mutated per the command.
#[derive(Clone, Debug, PartialEq)]
pub struct AdminOutcome {
    pub handled: bool,
    pub actor_print: Option<String>,
    pub broadcast_print: Option<String>,
}

impl AdminOutcome {
    fn actor(handled: bool, text: &str) -> Self {
        AdminOutcome {
            handled,
            actor_print: Some(text.to_string()),
            broadcast_print: None,
        }
    }

    fn unhandled() -> Self {
        AdminOutcome {
            handled: false,
            actor_print: None,
            broadcast_print: None,
        }
    }
}

/// Names handled by the referee block (`lock`/`unlock`/…).
pub const REFEREE_COMMANDS: [&str; 5] = ["lock", "unlock", "startmatch", "stopmatch", "gotomap"];

/// `lmctfAdminCommand` dispatch (`src/content/q2/multiplayer/lmctf/admin.ts`).
///
/// Command names arrive lowercased from the runtime. `extra_flags` is the
/// issuer's `extraFlags`; `match` is mutated (pause/lock/start/stop/
/// changeMap) exactly like the TS source.
pub fn lmctf_admin_command(
    rules: &LmctfRules,
    match_: &mut LmctfMatch,
    extra_flags: &mut i32,
    name: &str,
    args: &[&str],
    now: f64,
    issuer_name: &str,
) -> AdminOutcome {
    let flags = *extra_flags;
    let password = args.join(" ");
    if matches!(name, "pausematch" | "unpausematch" | "pause_match") {
        if (flags & FLAG_REFEREE) != 0 {
            let text = match_.toggle_pause(rules.auto_lock);
            return AdminOutcome {
                handled: true,
                actor_print: None,
                broadcast_print: Some(text),
            };
        }
        return AdminOutcome::actor(true, "You are not a Referee\n");
    }
    if name == "referee" {
        let text = if password == rules.rcon_password {
            if password.is_empty() {
                "Rcon Mode is off\n".to_string()
            } else {
                *extra_flags |= FLAG_RCON;
                "You are now an Rcon\n".to_string()
            }
        } else if password == rules.ref_password {
            if password.is_empty() {
                "Referee Mode is off\n".to_string()
            } else {
                *extra_flags = (*extra_flags | FLAG_REFEREE) & !FLAG_FORCED;
                "You are now a Referee\n".to_string()
            }
        } else {
            *extra_flags &= !FLAG_RCON;
            "Incorrect Referee Password\n".to_string()
        };
        return AdminOutcome {
            handled: true,
            actor_print: Some(text),
            broadcast_print: None,
        };
    }
    if name == "match" {
        if (flags & FLAG_REFEREE) == 0 {
            return AdminOutcome::actor(true, "You are not a Referee\n");
        }
        let map = password;
        if map.is_empty() {
            return AdminOutcome::actor(true, "USAGE: match <mapname>\n");
        }
        if !rules.map_list.iter().any(|listed| listed == &map) {
            return AdminOutcome::actor(true, &format!("{map} is not a map from the maplist.\n"));
        }
        match_.change_map(map, true, rules.auto_lock);
        return AdminOutcome::actor(true, "Match countdown beginning.\n");
    }
    if !REFEREE_COMMANDS.contains(&name) {
        return AdminOutcome::unhandled();
    }
    if (flags & FLAG_REFEREE) == 0 {
        return AdminOutcome::actor(true, "Referee-only command denied.\n");
    }
    match name {
        "lock" | "unlock" => {
            match_.teams_locked = !match_.teams_locked;
            AdminOutcome {
                handled: true,
                actor_print: None,
                broadcast_print: Some(format!(
                    "Teams are now {}locked\n",
                    if match_.teams_locked { "" } else { "un" }
                )),
            }
        }
        "startmatch" => {
            if match_.phase != crate::q2_lmctf_match::MatchPhase::None {
                AdminOutcome::actor(true, "Match already running, stop it first\n")
            } else {
                match_.start(rules.countdown_seconds as f64, now, rules.auto_lock);
                AdminOutcome {
                    handled: true,
                    actor_print: None,
                    broadcast_print: None,
                }
            }
        }
        "stopmatch" => {
            if match_.phase == crate::q2_lmctf_match::MatchPhase::None {
                AdminOutcome::actor(true, "No match running\n")
            } else {
                match_.stop(rules.auto_lock);
                AdminOutcome {
                    handled: true,
                    actor_print: None,
                    broadcast_print: Some(format!("Match stopped by {issuer_name}\n")),
                }
            }
        }
        "gotomap" => {
            let map = password.to_lowercase();
            if !map.is_empty() && !rules.map_list.iter().any(|listed| listed == &map) {
                return AdminOutcome::actor(
                    true,
                    &format!("{map} is not a map from the maplist.\n"),
                );
            }
            if !map.is_empty() {
                match_.change_map(map, false, rules.auto_lock);
            }
            AdminOutcome {
                handled: true,
                actor_print: None,
                broadcast_print: None,
            }
        }
        _ => AdminOutcome::unhandled(),
    }
}

#[cfg(test)]
mod q2_lmctf_weapons_tests {
    use super::*;

    #[test]
    fn plasma() {
        assert_eq!(plasma_cost(0), 10);
        assert_eq!(plasma_cost(8192), 9);
        assert!(can_fire(1));
        assert!(!can_fire(0));
        assert_eq!(plasma_mode_text(true), "bounce plasma\n");
        assert_eq!(plasma_mode_text(false), "spread plasma\n");
        assert!(vent_due("ready", 35, false, false, false));
        assert!(!vent_due("ready", 35, true, false, false));
        assert!(!vent_due("firing", 35, false, false, false));
        assert_eq!(PLASMA_PLAYER_MODEL, 12);
        assert_eq!(PLASMA_PROJECTION, [8.0, 8.0, -8.0]);
    }

    #[test]
    fn admin() {
        assert_eq!(rcon_flags(0), 6);
        assert_eq!(referee_flags(6), 2);
        assert_eq!(failed_flags(6), 0);
        assert_eq!(failed_flags(5), 1);
        assert!(is_referee(2));
        assert!(!is_referee(4));
        assert!(is_rcon(6));
        assert!(!is_rcon(2));
        assert!(pause_eligible(2));
        assert!(!pause_eligible(4));
        assert_eq!(FLAG_REFEREE, 2);
        assert_eq!(FLAG_FORCED, 4);
    }

    #[test]
    fn admin_dispatch() {
        let mut rules = crate::q2_lmctf_types::create_lmctf_rules();
        rules.rcon_password = "rconpw".to_string();
        rules.ref_password = "refpw".to_string();
        rules.map_list = vec!["q2dm1".to_string()];
        rules.countdown_seconds = 15;
        // Pause: referee only.
        let mut match_ = crate::q2_lmctf_match::LmctfMatch::new();
        let mut flags = 0i32;
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "pausematch",
            &[],
            0.0,
            "bob",
        );
        assert_eq!(out.actor_print.as_deref(), Some("You are not a Referee\n"));
        assert!(!match_.paused);
        let mut flags = 2i32;
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "pause_match",
            &[],
            0.0,
            "bob",
        );
        assert!(match_.paused);
        assert_eq!(out.broadcast_print.as_deref(), Some("Game Paused\n"));
        // Unknown names are unhandled.
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "team",
            &["red"],
            0.0,
            "bob",
        );
        assert!(!out.handled);
        // Referee passwords.
        let mut flags = 6i32;
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "referee",
            &["wrong"],
            0.0,
            "bob",
        );
        assert_eq!(
            out.actor_print.as_deref(),
            Some("Incorrect Referee Password\n")
        );
        assert_eq!(flags, 0);
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "referee",
            &["refpw"],
            0.0,
            "bob",
        );
        assert_eq!(out.actor_print.as_deref(), Some("You are now a Referee\n"));
        assert_eq!(flags, 2);
        // match: usage, unknown map (no lowercase), ok.
        let out = lmctf_admin_command(&rules, &mut match_, &mut flags, "match", &[], 0.0, "bob");
        assert_eq!(out.actor_print.as_deref(), Some("USAGE: match <mapname>\n"));
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "match",
            &["Q2DM1"],
            0.0,
            "bob",
        );
        assert_eq!(
            out.actor_print.as_deref(),
            Some("Q2DM1 is not a map from the maplist.\n")
        );
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "match",
            &["q2dm1"],
            0.0,
            "bob",
        );
        assert_eq!(
            out.actor_print.as_deref(),
            Some("Match countdown beginning.\n")
        );
        assert_eq!(
            match_.pending_map,
            Some(crate::q2_lmctf_match::PendingMap {
                map: "q2dm1".to_string(),
                countdown: true,
            })
        );
        // startmatch / stopmatch / lock / gotomap.
        let mut match_ = crate::q2_lmctf_match::LmctfMatch::new();
        lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "startmatch",
            &[],
            0.0,
            "bob",
        );
        assert_eq!(match_.phase, crate::q2_lmctf_match::MatchPhase::Countdown);
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "startmatch",
            &[],
            0.0,
            "bob",
        );
        assert_eq!(
            out.actor_print.as_deref(),
            Some("Match already running, stop it first\n")
        );
        let out = lmctf_admin_command(&rules, &mut match_, &mut flags, "lock", &[], 0.0, "bob");
        assert_eq!(
            out.broadcast_print.as_deref(),
            Some("Teams are now locked\n")
        );
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "stopmatch",
            &[],
            0.0,
            "jane",
        );
        assert_eq!(
            out.broadcast_print.as_deref(),
            Some("Match stopped by jane\n")
        );
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "stopmatch",
            &[],
            0.0,
            "jane",
        );
        assert_eq!(out.actor_print.as_deref(), Some("No match running\n"));
        // gotomap lowercases before the maplist check.
        let out = lmctf_admin_command(
            &rules,
            &mut match_,
            &mut flags,
            "gotomap",
            &["Q2DM1"],
            0.0,
            "bob",
        );
        assert!(out.handled);
        assert_eq!(
            match_.pending_map,
            Some(crate::q2_lmctf_match::PendingMap {
                map: "q2dm1".to_string(),
                countdown: false,
            })
        );
        // Non-referee denied for referee-only commands.
        let mut plain = 0i32;
        let out = lmctf_admin_command(&rules, &mut match_, &mut plain, "lock", &[], 0.0, "bob");
        assert_eq!(
            out.actor_print.as_deref(),
            Some("Referee-only command denied.\n")
        );
    }
}
