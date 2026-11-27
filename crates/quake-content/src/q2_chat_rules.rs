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

/// Nearby entity entry for LMCTF `replace_location` (`lmctf60/g_replace.c:131-347`).
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfLandmark<'a> {
    pub classname: &'a str,
    pub pickup_name: Option<&'a str>,
    pub message: Option<&'a str>,
    pub origin: [f64; 3],
    pub spawnflags: i32,
    pub visible: bool,
    pub is_item: bool,
    pub carried_by_speaker: bool,
}

/// LMCTF `replace_location` (`lmctf60/g_replace.c:131-347`):
/// - `%l` uses `position_valid = false, line_of_sight = true`
/// - `%p` uses `position_valid = true, line_of_sight = false`
pub fn lmctf_replace_location(
    person_origin: [f64; 3],
    red_flag_origin: Option<[f64; 3]>,
    blue_flag_origin: Option<[f64; 3]>,
    landmarks: &[LmctfLandmark<'_>],
    position_valid: bool,
    line_of_sight: bool,
) -> String {
    let mut fav: Option<&LmctfLandmark<'_>> = None;
    let mut fav_rating = 0.0_f64;
    let mut fav_name: Option<&str> = None;
    let mut no_prefix = false;

    for cur in landmarks {
        let dx = person_origin[0] - cur.origin[0];
        let dy = person_origin[1] - cur.origin[1];
        let dz = person_origin[2] - cur.origin[2];
        let mut dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > 1024.0 {
            continue;
        }
        let name = cur.classname;
        let mut rating = 1.0_f64;
        let mut showname: Option<&str> = None;
        let mut cur_no_prefix = false;

        if name == "flag" {
            if cur.carried_by_speaker {
                continue;
            }
            showname = Some("Flag");
            rating *= 10.0;
        } else if (name == "info_flag_red" || name == "info_flag_blue") && position_valid {
            showname = Some("Base");
            rating *= 12.0;
        } else if name == "info_position" && position_valid {
            if !cur.visible && (cur.spawnflags & 1) != 0 {
                continue;
            }
            showname = cur.message;
            rating *= 1000.0;
            if (cur.spawnflags & 2) != 0 {
                cur_no_prefix = true;
            }
        } else if matches!(name, "item_quad" | "item_invulnerability") {
            rating *= 8.0;
        } else if name == "item_health_mega" {
            showname = Some("Mega Health");
            rating *= 7.0;
        } else if matches!(
            name,
            "weapon_bfg" | "weapon_railgun" | "weapon_rocketlauncher" | "weapon_hyperblaster"
        ) {
            rating *= 6.0;
        } else if matches!(
            name,
            "weapon_chaingun"
                | "weapon_grenadelauncher"
                | "item_power_screen"
                | "item_power_shield"
        ) {
            rating *= 5.0;
        } else if matches!(
            name,
            "weapon_machinegun"
                | "weapon_supershotgun"
                | "weapon_shotgun"
                | "item_armor_body"
                | "item_armor_combat"
                | "item_armor_jacket"
        ) {
            rating *= 4.0;
        } else if matches!(
            name,
            "item_silencer"
                | "item_breather"
                | "item_enviro"
                | "item_adrenaline"
                | "item_bandolier"
                | "item_pack"
        ) {
            rating *= 3.0;
        } else if !cur.is_item {
            continue;
        }

        if dist < 64.0 {
            dist = 64.0;
        }
        rating *= 12000.0 / dist;

        if !cur.visible && line_of_sight {
            continue;
        }

        if rating > fav_rating {
            fav = Some(cur);
            fav_rating = rating;
            fav_name = showname;
            no_prefix = cur_no_prefix;
        }
    }

    let Some(fav) = fav else {
        return String::new();
    };
    let label = fav_name.or(fav.pickup_name).unwrap_or(fav.classname);
    if no_prefix {
        return label.to_string();
    }

    let mut out = String::new();
    let dv = [
        fav.origin[0] - person_origin[0],
        fav.origin[1] - person_origin[1],
        fav.origin[2] - person_origin[2],
    ];
    let dv_len = (dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).sqrt();
    if dv_len < 128.0 {
        out.push_str("at ");
    } else if dv[0].abs() > dv[1].abs() && dv[0].abs() > dv[2].abs() {
        out.push_str(if dv[0] > 0.0 {
            "north of "
        } else {
            "south of "
        });
    } else if dv[1].abs() > dv[2].abs() {
        out.push_str(if dv[1] > 0.0 { "west of " } else { "east of " });
    } else {
        out.push_str(if dv[2] > 0.0 { "below " } else { "above " });
    }

    if !position_valid {
        out.push_str("the ");
        if let (Some(red), Some(blue)) = (red_flag_origin, blue_flag_origin) {
            let rd = ((fav.origin[0] - red[0]).powi(2)
                + (fav.origin[1] - red[1]).powi(2)
                + (fav.origin[2] - red[2]).powi(2))
            .sqrt();
            let bd = ((fav.origin[0] - blue[0]).powi(2)
                + (fav.origin[1] - blue[1]).powi(2)
                + (fav.origin[2] - blue[2]).powi(2))
            .sqrt();
            if rd > 2.0 * bd {
                out.push_str("blue ");
            } else if bd > 2.0 * rd {
                out.push_str("red ");
            }
        }
    }

    out.push_str(label);
    out
}

/// LMCTF `string_replace` (`lmctf60/g_replace.c:4-556`) expansion context.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfChatContext<'a> {
    /// `%l` LOS landmark text (`replace_location(..., false, true)`).
    pub location: &'a str,
    /// `%p` non-LOS `info_position` text (`replace_location(..., true, false)`).
    pub position: &'a str,
    /// `%a` regular armor points.
    pub armor: i32,
    /// `%a` regular armor pickup name (e.g. `"Combat Armor"`).
    pub armor_name: &'a str,
    /// `%a` power armor type (`"screen"`, `"shield"`, or `""`).
    pub power_armor_kind: &'a str,
    /// `%a` cells available for power armor.
    pub power_armor_cells: i32,
    /// `%h` current health points.
    pub health: i32,
    /// `%h` maximum health points (default `100` when `<= 0`).
    pub max_health: i32,
    /// `%h` sum of health pickups within 256u.
    pub nearby_health: i32,
    /// `%r` / `%t` held rune / artifact pickup name.
    pub rune: &'a str,
    /// `%w` active weapon pickup name.
    pub weapon: &'a str,
    /// `%w` ammo count for active weapon (optional phrase when `ammo_name` non-empty).
    pub ammo_count: i32,
    /// `%w` ammo pickup name (when non-empty, formats `"%s with %i %s"`).
    pub ammo_name: &'a str,
    /// `%w` best nearby weapon (optional).
    pub nearby_weapon: &'a str,
    /// `%n` team number (`1` = red team, `2` = blue team, else unassigned team).
    pub team: i32,
    /// `%f` flag status summary (`replace_flaginfo`).
    pub flag_status: &'a str,
    /// `%v` crosshair popup player netname (truncated to 15 chars per `replace_viewinfo`).
    pub crosshair_player: &'a str,
    /// `%c` enemy flag carrier netname (`replace_carrierinfo`).
    pub carrier_name: &'a str,
    /// `%c` enemy flag carrier location text.
    pub carrier_location: &'a str,
    /// Userinfo string (`\key\value\...`) for `%<key>` / `%key` expansion.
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

fn format_lmctf_armor(ctx: &LmctfChatContext<'_>) -> String {
    let mut out = String::new();
    let mut has_armor = false;
    if !ctx.power_armor_kind.is_empty() && ctx.power_armor_cells > 0 {
        has_armor = true;
        out.push_str(&format!("{} cells of ", ctx.power_armor_cells));
        if ctx.power_armor_kind.eq_ignore_ascii_case("screen") {
            out.push_str("power screen ");
        } else {
            out.push_str("power shield ");
        }
    }
    if ctx.armor > 0 {
        has_armor = true;
        if out.len() > 1 {
            out.push_str("and ");
        }
        let name = if ctx.armor_name.is_empty() {
            "Armor"
        } else {
            ctx.armor_name
        };
        out.push_str(&format!("{} of {}", ctx.armor, name));
    }
    if !has_armor {
        out.push_str("no armor");
    }
    out
}

fn format_lmctf_health(ctx: &LmctfChatContext<'_>) -> String {
    if ctx.health <= 0 {
        return "dead".to_string();
    }
    let mut out = format!("{} health", ctx.health);
    let max_h = if ctx.max_health > 0 {
        ctx.max_health
    } else {
        100
    };
    if ctx.health < max_h {
        out.push_str(" with ");
        if ctx.nearby_health <= 0 {
            out.push_str("none ");
        } else {
            out.push_str(&format!("{} ", ctx.nearby_health));
        }
        out.push_str("nearby");
    }
    out
}

fn format_lmctf_weapon(ctx: &LmctfChatContext<'_>) -> String {
    let mut out = if ctx.weapon.is_empty() {
        "no weapon".to_string()
    } else if !ctx.ammo_name.is_empty() {
        format!("{} with {} {}", ctx.weapon, ctx.ammo_count, ctx.ammo_name)
    } else {
        ctx.weapon.to_string()
    };
    if !ctx.nearby_weapon.is_empty() {
        out.push_str(&format!(" ({} nearby)", ctx.nearby_weapon));
    }
    out
}

fn format_lmctf_team(team: i32) -> &'static str {
    match team {
        1 => "red team",
        2 => "blue team",
        _ => "unassigned team",
    }
}

fn format_lmctf_carrier(ctx: &LmctfChatContext<'_>) -> String {
    if ctx.carrier_name.is_empty() {
        " no carrier".to_string()
    } else {
        format!("{} is at {}", ctx.carrier_name, ctx.carrier_location)
    }
}

/// LMCTF `string_replace` (`lmctf60/g_replace.c:4-109`): expands
/// `%a/%h/%w/%l/%p/%c/%f/%n/%r/%t/%v` and `%<userinfo_key>` / `%key` macros.
/// Unknown `%key` resolves to `""` (`Info_ValueForKey`), never leaving literal `%key`.
pub fn lmctf_string_replace(text: &str, ctx: &LmctfChatContext<'_>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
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
            // Scan token until whitespace, NUL, or next `%` (matching `g_replace.c:33-39`).
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] != b'%' && bytes[end] != b' ' && bytes[end] != 0 {
                // Stop multi-char keys on punctuation like `>` / `,` / `.` only if after single char?
                // In `g_replace.c:39`: stops on `\0`, `%`, or `' '`. For multi-char userinfo keys,
                // keep alphanumeric + `_` + `-` so `"<%name>"` or `"%l,"` works cleanly.
                if end > i + 1 && !bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_' {
                    break;
                }
                end += 1;
            }
            // If token started with a single macro letter followed by punctuation (e.g. `%p,`),
            // keep only the single macro letter.
            let token = &text[i + 1..end];
            if token.len() == 1 {
                let ch = token.as_bytes()[0].to_ascii_lowercase();
                match ch {
                    b'l' => out.push_str(ctx.location),
                    b'p' => out.push_str(ctx.position),
                    b'a' => out.push_str(&format_lmctf_armor(ctx)),
                    b'h' => out.push_str(&format_lmctf_health(ctx)),
                    b't' | b'r' => {
                        if ctx.rune.is_empty() {
                            out.push_str("no artifact");
                        } else {
                            out.push_str(ctx.rune);
                        }
                    }
                    b'w' => out.push_str(&format_lmctf_weapon(ctx)),
                    b'n' => out.push_str(format_lmctf_team(ctx.team)),
                    b'f' => out.push_str(ctx.flag_status),
                    b'v' => {
                        let clipped: String = ctx.crosshair_player.chars().take(15).collect();
                        out.push_str(&clipped);
                    }
                    b'c' => out.push_str(&format_lmctf_carrier(ctx)),
                    _ => {
                        // `g_replace.c:80-83` outputs literal char; unknown single key not in
                        // userinfo emits `""` if looked up or literal char? Check `Info_ValueForKey`:
                        if let Some(val) = userinfo_value(ctx.userinfo, token) {
                            out.push_str(val);
                        }
                    }
                }
                i = end;
                continue;
            } else if !token.is_empty() {
                // Multi-char `%key` -> `Info_ValueForKey`, returning `""` when absent.
                if let Some(val) = userinfo_value(ctx.userinfo, token) {
                    out.push_str(val);
                }
                i = end;
                continue;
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
            location: "at the red Base",
            position: "Red Flag Room",
            armor: 75,
            armor_name: "Combat Armor",
            power_armor_kind: "shield",
            power_armor_cells: 40,
            health: 80,
            max_health: 100,
            nearby_health: 25,
            rune: "Haste",
            weapon: "Railgun",
            ammo_count: 14,
            ammo_name: "slugs",
            nearby_weapon: "",
            team: 1,
            flag_status: "Your red flag is at home.  ",
            crosshair_player: "LongEnemyPlayerName123",
            carrier_name: "Scout",
            carrier_location: "Mid Bridge",
            userinfo: "\\name\\Ranger\\skin\\male/ctf_rb_red",
        };
        let out = lmctf_string_replace(
            "l=%l|p=%p|a=%a|h=%h|r=%r|w=%w|n=%n|f=%f|v=%v|c=%c|<%name>|%unknown|",
            &ctx,
        );
        assert_eq!(
            out,
            "l=at the red Base|p=Red Flag Room|a=40 cells of power shield and 75 of Combat Armor|h=80 health with 25 nearby|r=Haste|w=Railgun with 14 slugs|n=red team|f=Your red flag is at home.  |v=LongEnemyPlayer|c=Scout is at Mid Bridge|<Ranger>||"
        );
    }

    #[test]
    fn lmctf_replace_location_honors_info_position_spawnflags_and_los() {
        let landmarks = [
            LmctfLandmark {
                classname: "info_position",
                pickup_name: None,
                message: Some("Hidden Bunker"),
                origin: [10.0, 0.0, 0.0],
                spawnflags: 1, // LOS required
                visible: false,
                is_item: false,
                carried_by_speaker: false,
            },
            LmctfLandmark {
                classname: "info_position",
                pickup_name: None,
                message: Some("Upper Hall"),
                origin: [40.0, 0.0, 0.0],
                spawnflags: 2, // noprefix
                visible: false,
                is_item: false,
                carried_by_speaker: false,
            },
            LmctfLandmark {
                classname: "weapon_railgun",
                pickup_name: Some("Railgun"),
                origin: [200.0, 0.0, 0.0],
                message: None,
                spawnflags: 0,
                visible: true,
                is_item: true,
                carried_by_speaker: false,
            },
        ];
        // %p: non-LOS info_position (skips spawnflags&1 hidden, applies spawnflags&2 noprefix)
        let pos = lmctf_replace_location(
            [0.0, 0.0, 0.0],
            Some([0.0, 0.0, 0.0]),
            Some([1000.0, 0.0, 0.0]),
            &landmarks,
            true,
            false,
        );
        assert_eq!(pos, "Upper Hall");
        // %l: LOS landmark (ignores info_position when position_valid=false, picks visible Railgun)
        let loc = lmctf_replace_location(
            [0.0, 0.0, 0.0],
            Some([0.0, 0.0, 0.0]),
            Some([1000.0, 0.0, 0.0]),
            &landmarks,
            false,
            true,
        );
        assert_eq!(loc, "north of the red Railgun");
    }
}
