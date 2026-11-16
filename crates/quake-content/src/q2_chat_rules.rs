// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 chat flood and cheat gates.
//! Pure decisions from `src/content/q2/base/player/commands.ts`
//! (`q2ChatAllowed`, `q2CheatsAllowed`): the flood window and the
//! deathmatch/ multiplayer cheat block. The live-execution layer at
//! the bottom ports the printing/mutating bodies (`q2ChatAllowed`,
//! `say`, `q2CheatsAllowed`, `Q2Players.chatAllowed`).

/// Flood window size.
pub const FLOOD_WINDOW: usize = 10;

/// Chat gate: returns (allowed, lock_until, times).
/// `flood_times` holds recent send times (oldest first, capped 10).
pub fn q2_chat_allowed(
    now: f64,
    flood_messages: i64,
    flood_seconds: f64,
    flood_wait_seconds: f64,
    lock_until: f64,
    times: &[f64],
) -> (bool, f64, Vec<f64>) {
    if flood_messages == 0 {
        return (true, lock_until, times.to_vec());
    }
    if now < lock_until {
        return (false, lock_until, times.to_vec());
    }
    let lookback = times.len().saturating_sub(10.min(flood_messages.max(0) as usize));
    let previous = times.get(lookback);
    if (flood_messages > 0) && times.len() >= flood_messages as usize && previous.is_some() {
        let previous = previous.unwrap();
        if now - previous < flood_seconds {
            return (false, now + flood_wait_seconds, times.to_vec());
        }
    }
    let mut next = times.to_vec();
    next.push(now);
    if next.len() > FLOOD_WINDOW {
        next.remove(0);
    }
    (true, lock_until, next)
}

/// Chat lock message seconds remaining (truncated).
pub fn chat_lock_seconds(lock_until: f64, now: f64) -> f64 {
    (lock_until - now).trunc()
}

/// `q2CheatsAllowed`: rerelease blocks when multiplayer, classic in deathmatch.
pub fn q2_cheats_allowed(edition: &str, max_clients: i64, mode: &str, cheats: bool) -> bool {
    let blocked = if edition == "rerelease" {
        max_clients > 1
    } else {
        mode == "deathmatch"
    };
    !blocked || cheats
}

// ---------------------------------------------------------------------------
// Live execution (`q2ChatAllowed`, `say`, `q2CheatsAllowed` in
// `src/content/q2/base/player/commands.ts`; `Q2Players.chatAllowed` in
// `src/content/q2/base/player/index.ts`). Prints execute through
// `Q2ChatHost`; flood state mutates in place.
// ---------------------------------------------------------------------------

/// Chat message budget before the trailing newline (`slice(0, 150)`).
pub const CHAT_MAX_CHARS: usize = 150;

/// Deathmatch flags enabling team chat scoping (`64 | 128`).
pub const TEAM_CHAT_FLAGS: i32 = 64 | 128;

/// Force-team flag: team is the skin prefix, not the suffix.
pub const FORCE_TEAM_FLAG: i32 = 128;

/// `q2CheatsAllowed` denial message.
pub const CHEATS_MESSAGE: &str =
    "You must run the server with '+set cheats 1' to enable this command.\n";

/// Stateful flood fields (`Q2PlayerState.floodTimes` / `floodLockUntil`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2ChatState {
    pub flood_times: Vec<f64>,
    pub flood_lock_until: f64,
}

/// Host seams for live chat (`game.host.now`, `hooks.emit` prints).
/// Defaults are inert so partial hosts still compile.
#[allow(unused_variables)]
pub trait Q2ChatHost {
    /// `game.host.now()`.
    fn now(&self) -> f64 {
        0.0
    }
    /// `print` helper: high-level print to the commanding actor.
    fn print_high(&mut self, actor: u32, text: &str) {}
    /// Chat-level print to one recipient actor (`say` emit).
    fn print_chat(&mut self, actor: u32, text: &str) {}
}

/// `Math.trunc` as interpolated by TS templates (`-0` prints as `0`).
fn trunc_seconds(value: f64) -> f64 {
    let truncated = value.trunc();
    if truncated == 0.0 {
        0.0
    } else {
        truncated
    }
}

/// Executing `q2ChatAllowed`: prints the denial reason and records the
/// send time on success. `flood_messages` is the raw TS `number`
/// (`!== 0` gate, `Math.trunc` window, raw length comparison).
pub fn q2_chat_allowed_live<H: Q2ChatHost>(
    host: &mut H,
    actor: u32,
    flood_messages: f64,
    flood_seconds: f64,
    flood_wait_seconds: f64,
    state: &mut Q2ChatState,
) -> bool {
    let now = host.now();
    if flood_messages != 0.0 {
        if now < state.flood_lock_until {
            let seconds = trunc_seconds(state.flood_lock_until - now);
            host.print_high(
                actor,
                &format!("You can't talk for {seconds} more seconds\n"),
            );
            return false;
        }
        let length = state.flood_times.len();
        let index = (length as f64 - flood_messages.trunc().min(10.0)).max(0.0);
        let previous = if index.is_finite() {
            state.flood_times.get(index as usize).copied()
        } else {
            None
        };
        if (length as f64) >= flood_messages {
            if let Some(previous) = previous {
                if now - previous < flood_seconds {
                    state.flood_lock_until = now + flood_wait_seconds;
                    let seconds = trunc_seconds(flood_wait_seconds);
                    host.print_high(
                        actor,
                        &format!("Flood protection:  You can't talk for {seconds} seconds.\n"),
                    );
                    return false;
                }
            }
        }
        state.flood_times.push(now);
        if state.flood_times.len() > FLOOD_WINDOW {
            state.flood_times.remove(0);
        }
    }
    true
}

/// `Q2Players.chatAllowed(actor, game)`: the flood gate runs (and
/// mutates) only for an existing, admitted actor.
#[allow(clippy::too_many_arguments)]
pub fn players_chat_allowed<H: Q2ChatHost>(
    host: &mut H,
    actor: u32,
    entity_exists: bool,
    admitted: bool,
    flood_messages: f64,
    flood_seconds: f64,
    flood_wait_seconds: f64,
    state: &mut Q2ChatState,
) -> bool {
    entity_exists
        && admitted
        && q2_chat_allowed_live(
            host,
            actor,
            flood_messages,
            flood_seconds,
            flood_wait_seconds,
            state,
        )
}

/// `team(context, skin)`: prefix before `/` under the force-team flag,
/// else the suffix; no slash keeps the skin whole.
pub fn chat_team(deathmatch_flags: i32, skin: &str) -> String {
    match skin.find('/') {
        None => skin.to_string(),
        Some(slash) => {
            if (deathmatch_flags & FORCE_TEAM_FLAG) != 0 {
                skin[..slash].to_string()
            } else {
                skin[slash + 1..].to_string()
            }
        }
    }
}

/// Team-scoped chat applies under either team flag (`say` `isTeam`).
pub fn team_scoped(team_only: bool, deathmatch_flags: i32) -> bool {
    team_only && (deathmatch_flags & TEAM_CHAT_FLAGS) != 0
}

/// `say` words: join, then strip one surrounding quote pair.
pub fn say_words(args: &[String]) -> String {
    let mut words = args.join(" ");
    if words.starts_with('"') {
        words = if words.len() > 1 && words.ends_with('"') {
            words[1..words.len() - 1].to_string()
        } else {
            words[1..].to_string()
        };
    }
    words
}

/// `say` message: `(name)` when team-scoped, truncated, newline-ended.
pub fn say_message(name: &str, words: &str, team: bool) -> String {
    let full = if team {
        format!("({name}): {words}")
    } else {
        format!("{name}: {words}")
    };
    let mut message: String = full.chars().take(CHAT_MAX_CHARS).collect();
    message.push('\n');
    message
}

/// One `players.states` row as `say` reads it (presence, connection, skin).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ChatRecipient {
    pub actor: u32,
    pub connected: bool,
    pub skin: String,
}

/// `say(args, teamOnly)` body. `Err` is the disconnect throw.
#[allow(clippy::too_many_arguments)]
pub fn q2_say_live<H: Q2ChatHost>(
    host: &mut H,
    actor: u32,
    name: &str,
    skin: &str,
    deathmatch_flags: i32,
    flood_messages: f64,
    flood_seconds: f64,
    flood_wait_seconds: f64,
    state: &mut Q2ChatState,
    recipients: &[Q2ChatRecipient],
    args: &[String],
    team_only: bool,
) -> Result<(), String> {
    if args.is_empty()
        || !q2_chat_allowed_live(
            host,
            actor,
            flood_messages,
            flood_seconds,
            flood_wait_seconds,
            state,
        )
    {
        return Ok(());
    }
    let is_team = team_scoped(team_only, deathmatch_flags);
    let words = say_words(args);
    let message = say_message(name, &words, is_team);
    let own_team = chat_team(deathmatch_flags, skin);
    for other in recipients {
        if !other.connected {
            continue;
        }
        if is_team && chat_team(deathmatch_flags, &other.skin) != own_team {
            continue;
        }
        host.print_chat(other.actor, &message);
    }
    if !recipients.iter().any(|other| other.actor == actor) {
        return Err("Chat actor disconnected during synchronous command".to_string());
    }
    Ok(())
}

/// Executing `q2CheatsAllowed`: prints the denial when gated.
pub fn q2_cheats_allowed_live<H: Q2ChatHost>(
    host: &mut H,
    actor: u32,
    edition: &str,
    max_clients: i64,
    mode: &str,
    cheats: bool,
) -> bool {
    let gated = if edition == "rerelease" {
        max_clients > 1
    } else {
        mode == "deathmatch"
    };
    if gated && !cheats {
        host.print_high(actor, CHEATS_MESSAGE);
        return false;
    }
    true
}

#[cfg(test)]
mod q2_chat_rules_tests {
    use super::*;

    #[test]
    fn floods() {
        // Disabled.
        let (allowed, _, _) = q2_chat_allowed(1.0, 0, 5.0, 5.0, 0.0, &[]);
        assert!(allowed);
        // Locked.
        let (allowed, _, _) = q2_chat_allowed(1.0, 3, 5.0, 5.0, 10.0, &[]);
        assert!(!allowed);
        assert_eq!(chat_lock_seconds(10.0, 1.9), 8.0);
        // Window trips when enough recent messages.
        let times = [0.0, 0.1, 0.2];
        let (allowed, lock, _) = q2_chat_allowed(0.3, 3, 5.0, 7.0, 0.0, &times);
        assert!(!allowed);
        assert_eq!(lock, 7.3);
        // Spaced out: allowed and appended.
        let (allowed, _, next) = q2_chat_allowed(10.0, 3, 5.0, 7.0, 0.0, &times);
        assert!(allowed);
        assert_eq!(next.len(), 4);
    }

    #[test]
    fn cheats() {
        assert!(q2_cheats_allowed("classic", 8, "coop", false));
        assert!(!q2_cheats_allowed("classic", 8, "deathmatch", false));
        assert!(q2_cheats_allowed("classic", 8, "deathmatch", true));
        assert!(!q2_cheats_allowed("rerelease", 8, "coop", false));
        assert!(q2_cheats_allowed("rerelease", 1, "deathmatch", false));
    }
}
