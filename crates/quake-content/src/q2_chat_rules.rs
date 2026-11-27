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
    let lookback = times
        .len()
        .saturating_sub(10.min(flood_messages.max(0) as usize));
    let previous = times.get(lookback);
    if flood_messages > 0
        && times.len() >= flood_messages as usize
        && previous.is_some_and(|&prev| now - prev < flood_seconds)
    {
        return (false, now + flood_wait_seconds, times.to_vec());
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

/// LMCTF `string_replace` (`lmctf60/g_replace.c:4-109`) expansion context.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfChatContext<'a> {
    /// `%l` nearest location / info_position description.
    pub location: &'a str,
    /// `%a` armor points.
    pub armor: i32,
    /// `%h` health points.
    pub health: i32,
    /// `%t` held rune / tech name.
    pub tech: &'a str,
    /// `%w` active weapon name.
    pub weapon: &'a str,
    /// `%n` nearest teammate name.
    pub nearest_teammate: &'a str,
    /// `%p` player name in crosshair.
    pub crosshair_player: &'a str,
    /// `%f` flag status summary.
    pub flag_status: &'a str,
    /// `%v` last victim / target name.
    pub victim: &'a str,
    /// `%c` active weapon ammo count.
    pub ammo_count: i32,
    /// Userinfo string (`\key\value\...`) for `%<key>` expansion.
    pub userinfo: &'a str,
}

fn userinfo_value<'a>(userinfo: &'a str, key: &str) -> Option<&'a str> {
    let mut parts = userinfo.split('\\');
    if userinfo.starts_with('\\') {
        let _ = parts.next();
    }
    while let Some(k) = parts.next() {
        let Some(v) = parts.next() else {
            break;
        };
        if k.eq_ignore_ascii_case(key) {
            return Some(v);
        }
    }
    None
}

/// LMCTF `string_replace` (`lmctf60/g_replace.c:4-109`): expands
/// `%l/%a/%h/%t/%w/%n/%p/%f/%v/%c` and `%<userinfo_key>` macros in chat text.
pub fn lmctf_string_replace(text: &str, ctx: &LmctfChatContext<'_>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            // Check `%<userinfo_key>` first when followed by `<key>`.
            if next == b'<' {
                if let Some(close_rel) = text[i + 2..].find('>') {
                    let key = &text[i + 2..i + 2 + close_rel];
                    if let Some(val) = userinfo_value(ctx.userinfo, key) {
                        out.push_str(val);
                    }
                    i += 2 + close_rel + 1;
                    continue;
                }
            }
            let single_word_end = i + 2 >= bytes.len()
                || !bytes[i + 2].is_ascii_alphanumeric() && bytes[i + 2] != b'_';
            if single_word_end {
                match next {
                    b'l' | b'L' => {
                        out.push_str(ctx.location);
                        i += 2;
                        continue;
                    }
                    b'a' | b'A' => {
                        out.push_str(&ctx.armor.to_string());
                        i += 2;
                        continue;
                    }
                    b'h' | b'H' => {
                        out.push_str(&ctx.health.to_string());
                        i += 2;
                        continue;
                    }
                    b't' | b'T' => {
                        out.push_str(ctx.tech);
                        i += 2;
                        continue;
                    }
                    b'w' | b'W' => {
                        out.push_str(ctx.weapon);
                        i += 2;
                        continue;
                    }
                    b'n' | b'N' => {
                        out.push_str(ctx.nearest_teammate);
                        i += 2;
                        continue;
                    }
                    b'p' | b'P' => {
                        out.push_str(ctx.crosshair_player);
                        i += 2;
                        continue;
                    }
                    b'f' | b'F' => {
                        out.push_str(ctx.flag_status);
                        i += 2;
                        continue;
                    }
                    b'v' | b'V' => {
                        out.push_str(ctx.victim);
                        i += 2;
                        continue;
                    }
                    b'c' | b'C' => {
                        out.push_str(&ctx.ammo_count.to_string());
                        i += 2;
                        continue;
                    }
                    _ => {}
                }
            } else {
                // Multi-char `%key` userinfo lookup (`lmctf60/g_replace.c`).
                let mut end = i + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                let key = &text[i + 1..end];
                if let Some(val) = userinfo_value(ctx.userinfo, key) {
                    out.push_str(val);
                    i = end;
                    continue;
                }
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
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
mod tests {
    use super::*;

    #[test]
    fn lmctf_string_replace_expands_macros_and_userinfo() {
        let ctx = LmctfChatContext {
            location: "Red Base",
            armor: 75,
            health: 95,
            tech: "Haste",
            weapon: "Railgun",
            nearest_teammate: "Scout",
            crosshair_player: "Enemy1",
            flag_status: "Home",
            victim: "Target2",
            ammo_count: 14,
            userinfo: "\\name\\Ranger\\skin\\male/ctf_rb_red",
        };
        let out = lmctf_string_replace(
            "at %l h=%h a=%a t=%t w=%w n=%n p=%p f=%f v=%v c=%c <%name>",
            &ctx,
        );
        assert_eq!(
            out,
            "at Red Base h=95 a=75 t=Haste w=Railgun n=Scout p=Enemy1 f=Home v=Target2 c=14 <Ranger>"
        );
    }
}
