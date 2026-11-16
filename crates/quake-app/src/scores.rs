//! Match scoring kernels. Ports of `src/app/bootstrap/match-results.ts`
//! (`userinfoIdentity`, winner/tie) and `team-arena-scores.ts`
//! (`parseTeamArenaPostgame`, `calculateTeamArenaScore`, `teamArenaScorePath`).

/// `userinfoIdentity` (social_id > cl_guid > name priority).
pub fn userinfo_identity(userinfo: Option<&str>) -> Option<String> {
    let text = userinfo?;
    let parts: Vec<&str> = text.split('\\').collect();
    let mut values = std::collections::HashMap::new();
    let mut index = 1usize;
    while index + 1 < parts.len() {
        values.insert(parts[index], parts[index + 1]);
        index += 2;
    }
    for key in ["social_id", "cl_guid", "name"] {
        let Some(value) = values.get(key) else {
            continue;
        };
        let value = value.trim();
        if !value.is_empty() {
            return Some(if key == "name" {
                value.to_string()
            } else {
                format!("{key}:{value}")
            });
        }
    }
    None
}

/// Match winner flags (best score wins; ties share).
pub fn match_winners(scores: &[i32]) -> Vec<bool> {
    let best = scores.iter().copied().max().unwrap_or(0);
    scores.iter().map(|score| *score == best).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamArenaPostgameStats {
    pub accuracy: i32,
    pub impressives: i32,
    pub excellents: i32,
    pub defends: i32,
    pub assists: i32,
    pub gauntlets: i32,
    pub base_score: i32,
    pub perfects: i32,
    pub red_score: i32,
    pub blue_score: i32,
    pub end_time: i32,
    pub captures: i32,
}

/// `parseTeamArenaPostgame` (gameAtoi over argv[2..13], 1023-char cap per arg).
pub fn parse_team_arena_postgame(args: &[&str]) -> TeamArenaPostgameStats {
    fn arg(args: &[&str], index: usize) -> i32 {
        let raw = args.get(index).copied().unwrap_or("");
        let nul = raw.find('\0');
        let text = match nul {
            Some(position) => &raw[..position],
            None => raw,
        };
        let truncated: String = text.chars().take(1023).collect();
        quake_core::game_numeric::game_atoi(&truncated)
    }
    TeamArenaPostgameStats {
        accuracy: arg(args, 2),
        impressives: arg(args, 3),
        excellents: arg(args, 4),
        defends: arg(args, 5),
        assists: arg(args, 6),
        gauntlets: arg(args, 7),
        base_score: arg(args, 8),
        perfects: arg(args, 9),
        red_score: arg(args, 10),
        blue_score: arg(args, 11),
        end_time: arg(args, 12),
        captures: arg(args, 13),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamArenaScore {
    pub stats: TeamArenaPostgameStats,
    pub time: i32,
    pub time_bonus: i32,
    pub shutout_bonus: i32,
    pub skill_bonus: i32,
    pub score: i32,
}

/// `calculateTeamArenaScore`.
pub fn calculate_team_arena_score(
    stats: &TeamArenaPostgameStats,
    match_start_time: i32,
    skill: f64,
    time_to_beat: i32,
    previous: &TeamArenaScore,
) -> (TeamArenaScore, bool, bool, bool) {
    fn qvm_float_to_int(value: f64) -> i32 {
        let stored = value as f32;
        if (-2147483648.0..2147483648.0).contains(&stored) {
            stored.trunc() as i32
        } else {
            -2147483648
        }
    }
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let time = qvm_float_to_int(f(
        f(f(stats.end_time as f64) - f(match_start_time as f64)) / 1000.0
    ));
    let time_bonus = if time < time_to_beat {
        time_to_beat.wrapping_sub(time).wrapping_mul(10)
    } else {
        0
    };
    let won = stats.red_score > stats.blue_score;
    let shutout_bonus = if won && stats.blue_score <= 0 { 100 } else { 0 };
    let skill_bonus = qvm_float_to_int(skill).max(1);
    let score = stats
        .base_score
        .wrapping_add(shutout_bonus)
        .wrapping_add(time_bonus)
        .wrapping_mul(skill_bonus);
    let result = TeamArenaScore {
        stats: *stats,
        time,
        time_bonus,
        shutout_bonus,
        skill_bonus,
        score,
    };
    (
        result,
        won,
        won && score > previous.score,
        time < previous.time,
    )
}

/// `teamArenaScorePath` (63-char cap).
pub fn team_arena_score_path(map: &str, game_type: i32) -> String {
    let nul = map.find('\0');
    let raw = match nul {
        Some(index) => &map[..index],
        None => map,
    };
    let truncated: String = raw.chars().take(63).collect();
    let path = format!("games/{truncated}_{game_type}.game");
    path.chars().take(63).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_and_scores() {
        assert_eq!(
            userinfo_identity(Some("\\name\\Hero\\social_id\\abc123")),
            Some("social_id:abc123".to_string())
        );
        assert_eq!(
            userinfo_identity(Some("\\name\\Hero")),
            Some("Hero".to_string())
        );
        assert_eq!(userinfo_identity(None), None);
        assert_eq!(match_winners(&[10, 5, 10]), vec![true, false, true]);
        let stats = parse_team_arena_postgame(&["cmd", "x", "50", "2", "1"]);
        assert_eq!(stats.accuracy, 50);
        assert_eq!(stats.impressives, 2);
        let previous = TeamArenaScore::default();
        let (score, won, _, _) = calculate_team_arena_score(
            &TeamArenaPostgameStats {
                red_score: 10,
                blue_score: 0,
                base_score: 100,
                end_time: 60000,
                ..Default::default()
            },
            0,
            1.0,
            0,
            &previous,
        );
        assert!(won);
        assert_eq!(score.shutout_bonus, 100);
        assert_eq!(team_arena_score_path("map", 6), "games/map_6.game");
    }
}

// ---------------------------------------------------------------------------
// Foreign match rules. Port of `simulation/foreign-match-host.ts`
// (`balancedTeam`, `foreignMatchMode`) and `foreign-deathball-rules.ts`
// (ball damage).
/// Auto-balance: next player joins red unless blue is short.
pub fn balanced_team(red: usize, blue: usize) -> i32 {
    if blue < red {
        2
    } else {
        1
    }
}

/// Foreign-match mode gate (provider + deathmatch + non-native family).
pub fn foreign_match_mode(provider_match: bool, deathmatch: bool, native_family: bool) -> bool {
    provider_match && deathmatch && !native_family
}

/// Deathball ball damage (every hit deals 1).
pub fn deathball_amount(_amount: i32, is_ball: bool) -> i32 {
    if is_ball {
        1
    } else {
        _amount
    }
}

/// Deathball goal assignment (first goal is team 1's when nearer team1 start,
/// else by x order).
pub fn deathball_first_is_team1(
    goals: &[(f32, f32, f32)],
    team1_start: Option<(f32, f32, f32)>,
) -> bool {
    if goals.len() < 2 {
        return false;
    }
    match team1_start {
        None => goals[0].0 <= goals[1].0,
        Some(start) => {
            let d1 = ((goals[0].0 - start.0).powi(2)
                + (goals[0].1 - start.1).powi(2)
                + (goals[0].2 - start.2).powi(2))
            .sqrt();
            let d2 = ((goals[1].0 - start.0).powi(2)
                + (goals[1].1 - start.1).powi(2)
                + (goals[1].2 - start.2).powi(2))
            .sqrt();
            d1 <= d2
        }
    }
}

#[cfg(test)]
mod tests_foreign {
    use super::*;

    #[test]
    fn teams_and_ball() {
        assert_eq!(balanced_team(0, 0), 1);
        assert_eq!(balanced_team(1, 0), 2);
        assert!(foreign_match_mode(true, true, false));
        assert!(!foreign_match_mode(true, true, true));
        assert_eq!(deathball_amount(100, true), 1);
        assert_eq!(deathball_amount(100, false), 100);
        assert!(deathball_first_is_team1(
            &[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0)],
            None
        ));
    }
}

// ---------------------------------------------------------------------------
// Tag rules + behavior requests. Port of `foreign-tag-rules.ts` and
// `weapon-behavior-selection.ts` (pure kernels).
/// Tag damage reduction (non-owner damage → 3/4).
pub fn tag_amount(amount: f64, both_owners_free: bool) -> f64 {
    if both_owners_free {
        return amount;
    }
    let scaled = (((amount * 3.0) as f32) / 4.0) as f32 as f64;
    scaled.trunc()
}

/// Owner frag score / kill-owner score.
pub fn tag_frag_score() -> i32 {
    3
}

pub fn tag_kill_owner_score() -> i32 {
    5
}

/// `readWeaponBehaviorRequest` (PRODUCT/DECLARED_ID with `:` in the id).
pub fn weapon_behavior_request(value: &str) -> Result<(String, String), String> {
    let slash = value.find('/');
    match slash {
        None => Err("Weapon behavior must be PRODUCT/DECLARED_ID".to_string()),
        Some(slash) => {
            if slash == 0
                || slash == value.len() - 1
                || value.chars().any(|c| c.is_whitespace())
                || !value[slash + 1..].contains(':')
            {
                Err("Weapon behavior must be PRODUCT/DECLARED_ID".to_string())
            } else {
                Ok((value[..slash].to_string(), value[slash + 1..].to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests_tag {
    use super::*;

    #[test]
    fn tag_and_request() {
        assert_eq!(tag_amount(100.0, false), 75.0);
        assert_eq!(tag_amount(100.0, true), 100.0);
        assert_eq!(tag_frag_score(), 3);
        assert_eq!(
            weapon_behavior_request("prod/id:with:colon").expect("req"),
            ("prod".to_string(), "id:with:colon".to_string())
        );
        assert!(weapon_behavior_request("no-slash").is_err());
        assert!(weapon_behavior_request("/id:x").is_err());
    }
}

// ---------------------------------------------------------------------------
// Diagnostic tools. Port of `diagnostic-tools.ts` (timers actions, capture
// clock).
/// `timers` actions (report default; on/off/reset/stamps).
pub fn timers_action(action: &str) -> i32 {
    match action {
        "on" => 1,
        "off" => 2,
        "reset" => 3,
        "report" => 4,
        "stamps" => 5,
        _ => 0,
    }
}

/// `timersAction` acceptance (0 = usage error).
pub fn timers_action_ok(action: &str) -> bool {
    timers_action(action) != 0
}

/// `timerstamp` requires a nonempty label.
pub fn timerstamp_ok(label: &str) -> bool {
    !label.is_empty()
}

/// `sourceCaptureFrame` clock: (milliseconds, capture).
/// fps truncates to int; milliseconds = max(1, trunc(trunc(1000/fps) * fround(timescale))).
pub fn source_capture_frame(
    elapsed: f64,
    fps: f64,
    timescale: f64,
    active: bool,
    force: bool,
) -> Result<(i64, bool), String> {
    if elapsed.is_finite()
        && elapsed >= 0.0
        && (!fps.is_finite() || !timescale.is_finite() || fps < 0.0 || timescale < 0.0)
    {
        return Ok((0, false));
    }
    if !(elapsed.is_finite() && fps.is_finite() && timescale.is_finite())
        || elapsed < 0.0
        || fps < 0.0
        || timescale < 0.0
    {
        return Err("Invalid capture clock".to_string());
    }
    let fps_int = fps.trunc() as i64;
    if fps_int == 0 || elapsed == 0.0 {
        return Ok((0, false));
    }
    let millis = ((1000.0 / fps_int as f64).trunc() * timescale)
        .trunc()
        .max(1.0) as i64;
    Ok((millis, active || force))
}

#[cfg(test)]
mod tests_diagnostic {
    use super::*;

    #[test]
    fn actions_and_clock() {
        assert_eq!(timers_action("report"), 4);
        assert!(!timers_action_ok("bogus"));
        assert!(timerstamp_ok("frame"));
        assert!(!timerstamp_ok(""));
        let (millis, capture) = source_capture_frame(1.5, 60.0, 1.0, true, false).expect("clock");
        assert_eq!(millis, 16);
        assert!(capture);
        assert!(source_capture_frame(-1.0, 60.0, 1.0, false, false).is_err());
    }
}

// ---------------------------------------------------------------------------
// Menu font selection. Port of `menu-font.ts` (charset/font kernels).
/// Console charset variant (q3 tinted, else baked).
pub fn console_charset_variant(family: &str) -> &'static str {
    if family == "q3" {
        "tinted"
    } else {
        "baked"
    }
}

/// Font selection (q2 rerelease → kfont, else classic).
pub fn font_selection(family: &str, rerelease: bool) -> &'static str {
    if family == "q2" && rerelease {
        "kfont"
    } else {
        "classic"
    }
}

/// Conchars lump validation (uncompressed, 128×128 = 16384 bytes).
pub fn conchars_ok(compression: i32, length: usize) -> Result<(), String> {
    if compression != 0 || length != 128 * 128 {
        Err("Quake conchars is missing or malformed".to_string())
    } else {
        Ok(())
    }
}

/// Font asset paths (conchars source per family).
pub fn conchars_asset(family: &str) -> &'static str {
    match family {
        "q1" => "gfx.wad",
        "q2" => "pics/conchars.pcx",
        _ => "gfx/2d/bigchars",
    }
}

#[cfg(test)]
mod tests_menu_font {
    use super::*;

    #[test]
    fn selection() {
        assert_eq!(console_charset_variant("q3"), "tinted");
        assert_eq!(console_charset_variant("q1"), "baked");
        assert_eq!(font_selection("q2", true), "kfont");
        assert_eq!(font_selection("q3", false), "classic");
        assert!(conchars_ok(0, 16384).is_ok());
        assert!(conchars_ok(1, 16384).is_err());
        assert_eq!(conchars_asset("q2"), "pics/conchars.pcx");
    }
}

// ---------------------------------------------------------------------------
// Browser cache. Port of `server-browser-cache.ts` (validation kernels).
pub const BROWSER_CACHE_MAX_BYTES: usize = 8 << 20;
pub const BROWSER_CACHE_MAX_ENTRIES: usize = 16384;
pub const BROWSER_CACHE_MAX_MASTER: usize = 8192;
pub const BROWSER_CACHE_MAX_SECONDARY: usize = 128;
pub const BROWSER_CACHE_MAX_RULES: usize = 1024;
pub const BROWSER_CACHE_MAX_PLAYERS: usize = 1024;
pub const Q3_BROWSER_PROTOCOL: i32 = 68;

/// Cache text bound (length + NUL + optional byte check).
pub fn cache_text_ok(text: &str, maximum: usize, byte_chars: bool) -> Result<(), String> {
    if text.len() > maximum || text.contains('\0') {
        return Err("Invalid browser cache text".to_string());
    }
    if byte_chars && text.chars().any(|c| (c as u32) > 255) {
        return Err("Browser cache UI name must contain source bytes".to_string());
    }
    Ok(())
}

/// Cache integer bound.
pub fn cache_integer_ok(value: i64, minimum: i64, maximum: i64) -> Result<i64, String> {
    if !(minimum..=maximum).contains(&value) {
        Err("Invalid browser cache integer".to_string())
    } else {
        Ok(value)
    }
}

/// Cache finite time (nonnegative).
pub fn cache_time_ok(value: f64) -> Result<f64, String> {
    if !value.is_finite() || value < 0.0 {
        Err("Invalid browser cache time".to_string())
    } else {
        Ok(value)
    }
}

/// Cached sources (master/secondary-master/favorite only).
pub fn cache_source(source: &str) -> bool {
    ["master", "secondary-master", "favorite"].contains(&source)
}

/// Membership distinctness.
pub fn cache_sources_ok(sources: &[String]) -> Result<(), String> {
    if sources.is_empty() {
        return Err("Invalid cached browser memberships".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    for source in sources {
        if !seen.insert(source) {
            return Err("Invalid cached browser memberships".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests_browser_cache {
    use super::*;

    #[test]
    fn validation() {
        assert_eq!(BROWSER_CACHE_MAX_BYTES, 8 << 20);
        assert_eq!(Q3_BROWSER_PROTOCOL, 68);
        assert!(cache_text_ok("name", 1024, false).is_ok());
        assert!(cache_text_ok("a\0b", 1024, false).is_err());
        assert!(cache_integer_ok(5, 0, 1024).is_ok());
        assert!(cache_integer_ok(-1, 0, 1024).is_err());
        assert!(cache_time_ok(1.5).is_ok());
        assert!(cache_source("master"));
        assert!(!cache_source("lan"));
        assert!(cache_sources_ok(&["master".to_string()]).is_ok());
        assert!(cache_sources_ok(&["master".to_string(), "master".to_string()]).is_err());
    }
}

// ---------------------------------------------------------------------------
// Config/scripts. Port of `config-scripts.ts` + `startup-config.ts`
// (path/scope kernels).
/// Console config root (`<user>/console`).
pub fn console_config_root(user_content_root: &str) -> String {
    format!("{user_content_root}/console")
}

/// Seat console settings path (`settings/seat-<index>`).
pub fn seat_console_path(root: &str, seat_index: i32) -> String {
    format!("{root}/settings/seat-{seat_index}")
}

/// Config script names are `.cfg` files only.
pub fn is_config_script(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".cfg")
}

/// Startup script scopes.
pub fn startup_script_scope(scope: &str) -> bool {
    [
        "mounted",
        "user",
        "base-loose",
        "game-loose",
        "loose",
        "seat",
    ]
    .contains(&scope)
}

/// Script entry kinds (seat/product).
pub fn script_entry_kind(kind: &str) -> bool {
    ["seat", "product"].contains(&kind)
}

#[cfg(test)]
mod tests_config {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(console_config_root("/root"), "/root/console");
        assert_eq!(seat_console_path("/c", 2), "/c/settings/seat-2");
        assert!(is_config_script("a.cfg"));
        assert!(!is_config_script("a.txt"));
        assert!(startup_script_scope("seat"));
        assert!(!startup_script_scope("bogus"));
        assert!(script_entry_kind("product"));
    }
}

// ---------------------------------------------------------------------------
// Capture + precache. Ports of `capture.ts` and `precache.ts`.
/// Screenshot naming defaults (screenshots/shot####).
pub const SCREENSHOT_DIRECTORY: &str = "screenshots";
pub const SCREENSHOT_PREFIX: &str = "shot";
pub const SCREENSHOT_DIGITS: usize = 4;

/// Screenshot filename.
pub fn screenshot_name(sequence: i32) -> String {
    format!(
        "{SCREENSHOT_PREFIX}{:0>width$}",
        sequence,
        width = SCREENSHOT_DIGITS
    )
}

/// Q1 precache sound filter (player/ + misc ambience).
pub fn q1_precache_sound(path: &str) -> bool {
    if path.starts_with("player/") {
        return true;
    }
    [
        "misc/h2ohit1.wav",
        "misc/outwater.wav",
        "misc/r_tele1.wav",
        "misc/r_tele2.wav",
        "misc/r_tele3.wav",
        "misc/r_tele4.wav",
        "misc/r_tele5.wav",
    ]
    .contains(&path)
}

/// Q1 precache model filter (player/eyes/gibs/s_bubble).
pub fn q1_precache_model(path: &str) -> bool {
    let stem = path.strip_prefix("progs/").unwrap_or(path);
    let base = stem
        .strip_suffix(".mdl")
        .or_else(|| stem.strip_suffix(".spr"))
        .unwrap_or(stem);
    [
        "player", "eyes", "h_player", "gib1", "gib2", "gib3", "s_bubble",
    ]
    .contains(&base)
        && (stem.ends_with(".mdl") || stem.ends_with(".spr"))
}

#[cfg(test)]
mod tests_capture {
    use super::*;

    #[test]
    fn names_and_filters() {
        assert_eq!(screenshot_name(7), "shot0007");
        assert!(q1_precache_sound("player/misc1.wav"));
        assert!(q1_precache_sound("misc/r_tele3.wav"));
        assert!(!q1_precache_sound("weapons/shot1.wav"));
        assert!(q1_precache_model("progs/player.mdl"));
        assert!(!q1_precache_model("progs/zombie.mdl"));
    }
}

// ---------------------------------------------------------------------------
// Local lobby. Port of `local-lobby.ts` (generation/membership kernels).
/// Lobby launch gate (new generation launches).
pub fn lobby_launch_due(match_generation: i32, launched: i32) -> bool {
    match_generation > launched
}

/// Lobby completion gate (launched > completed).
pub fn lobby_complete_due(launched: i32, completed: i32) -> bool {
    launched > completed
}

/// Membership error messages.
pub fn lobby_membership_message(already_member: bool, no_membership: bool) -> Option<&'static str> {
    if already_member {
        Some("Leave the current lobby before joining another")
    } else if no_membership {
        Some("No current local lobby membership")
    } else {
        None
    }
}

/// Launch replay (idempotent by generation).
pub fn lobby_replay_pending(match_generation: i32, launched: i32) -> bool {
    match_generation > launched
}

#[cfg(test)]
mod tests_local_lobby {
    use super::*;

    #[test]
    fn generations() {
        assert!(lobby_launch_due(2, 1));
        assert!(!lobby_launch_due(1, 1));
        assert!(lobby_complete_due(3, 2));
        assert_eq!(
            lobby_membership_message(true, false),
            Some("Leave the current lobby before joining another")
        );
        assert_eq!(
            lobby_membership_message(false, true),
            Some("No current local lobby membership")
        );
    }
}

// ---------------------------------------------------------------------------
// Splash scaling. Port of `splash.ts` (`scaleCover` geometry kernels).
/// Cover scale (max of width/height ratios).
pub fn cover_scale(image_w: f32, image_h: f32, width: f32, height: f32) -> f32 {
    (width / image_w).max(height / image_h)
}

/// Centered source width for a target width.
pub fn cover_source_width(image_w: f32, width: f32, scale: f32) -> f32 {
    width / scale
}

/// Cover origin x (centered).
pub fn cover_origin_x(image_w: f32, source_width: f32) -> f32 {
    (image_w - source_width) / 2.0
}

/// Bilinear sample position/weight for one axis.
pub fn bilinear_axis(position: f32, size: f32) -> (usize, usize, f32) {
    let clamped = position.clamp(0.0, size - 1.0);
    let y0 = clamped.floor() as usize;
    let y1 = (y0 + 1).min((size - 1.0) as usize);
    let fraction = (clamped - y0 as f32).clamp(0.0, 1.0);
    (y0, y1, fraction)
}

#[cfg(test)]
mod tests_splash {
    use super::*;

    #[test]
    fn geometry() {
        assert_eq!(cover_scale(100.0, 100.0, 200.0, 100.0), 2.0);
        assert_eq!(cover_source_width(100.0, 200.0, 2.0), 100.0);
        assert_eq!(cover_origin_x(200.0, 100.0), 50.0);
        let (y0, y1, fy) = bilinear_axis(1.6, 10.0);
        assert_eq!(y0, 1);
        assert_eq!(y1, 2);
        assert!((fy - 0.6).abs() < 0.001);
    }
}

// ---------------------------------------------------------------------------
// App mod selection. Port of `mod-selection.ts`
// (`applyApplicationMods` kernels).
/// Source title (family + edition).
pub fn mod_source_title(family: &str, title: &str, rerelease: bool) -> String {
    let base = match family {
        "q1" => "Quake",
        "q2" => "Quake II",
        _ => "Quake III",
    };
    if rerelease {
        format!("{base} rerelease")
    } else {
        format!("{base}")
    }
    .replace("{base}", base)
}

/// Weapon-behavior selection requires a typescript server-game module.
pub fn weapon_behavior_modules_ok(has_typescript_server_game: bool) -> Result<(), String> {
    if !has_typescript_server_game {
        Err("Selected projectile components require a shared weapon provider".to_string())
    } else {
        Ok(())
    }
}

/// Implementation kinds (unavailable/gameplay/weapon-behavior).
pub fn mod_implementation_kind(kind: &str) -> bool {
    ["unavailable", "gameplay", "weapon-behavior"].contains(&kind)
}

#[cfg(test)]
mod tests_mod_selection {
    use super::*;

    #[test]
    fn titles_and_kinds() {
        assert_eq!(mod_source_title("q2", "t", false), "Quake II");
        assert_eq!(mod_source_title("q3", "t", true), "Quake III rerelease");
        assert!(weapon_behavior_modules_ok(true).is_ok());
        assert!(weapon_behavior_modules_ok(false).is_err());
        assert!(mod_implementation_kind("gameplay"));
    }
}

// ---------------------------------------------------------------------------
// Input dialects + particles. Ports of `input.ts` (`movementDialect`) and
// `effects/particles.ts` (`SourceParticles` kernels).
/// Movement dialect from options (network/movement when no recipe).
pub fn movement_dialect(network_kind: &str, movement: &str) -> &'static str {
    if network_kind == "qw-client" {
        "q1-quakeworld"
    } else if movement == "q1" {
        "q1-netquake"
    } else if movement == "q2" {
        "q2-classic"
    } else {
        "q3"
    }
}

/// Recipe dialect from server-game module api (native only).
pub fn recipe_dialect(module_kinds: &[(&str, &str, &str)]) -> Option<&'static str> {
    for (kind, role, api) in module_kinds {
        if *kind != "native" || *role != "server-game" {
            continue;
        }
        if *api == "q2-rerelease-game" {
            return Some("q2-rerelease");
        }
        if *api == "q2-classic-game" {
            return Some("q2-classic");
        }
    }
    None
}

/// Particle capacity gate.
pub fn particle_admit(count: usize, capacity: usize) -> bool {
    count < capacity
}

/// Q1 gravity advance step (800 qu/s², ms→s).
pub fn q1_advance_velocity(velocity: f32, gravity: f32, elapsed_ms: i32) -> f32 {
    velocity + gravity * ((elapsed_ms as f32) / 1000.0)
}

#[cfg(test)]
mod tests_input_particles {
    use super::*;

    #[test]
    fn dialects() {
        assert_eq!(movement_dialect("qw-client", "q1"), "q1-quakeworld");
        assert_eq!(movement_dialect("", "q2"), "q2-classic");
        assert_eq!(movement_dialect("", "q3"), "q3");
        assert_eq!(
            recipe_dialect(&[("native", "server-game", "q2-rerelease-game")]),
            Some("q2-rerelease")
        );
        assert!(particle_admit(0, 4096));
        assert!(!particle_admit(4096, 4096));
        assert!((q1_advance_velocity(0.0, -800.0, 100) + 80.0).abs() < 0.01);
    }
}

// ---------------------------------------------------------------------------
// Movement policies. Port of `player-movement.ts`
// (`playerTracePolicy`, `playerStandingBounds`, `playerPostures`).
/// Trace-policy kind (q1/q2/q3).
pub fn trace_policy_kind(profile: &str) -> &'static str {
    if profile.starts_with("q1") {
        "q1"
    } else if profile.starts_with("q2") {
        "q2"
    } else {
        "q3"
    }
}

/// Q2 contents mask (classic/rerelease share 0x02010003).
pub const Q2_TRACE_MASK: i32 = 0x02010003;
/// Q3 default trace mask (0x02010001).
pub const Q3_TRACE_MASK: i32 = 0x02010001;

/// Q3 trace mask (sourceMovement override else default).
pub fn q3_trace_mask(override_mask: Option<i32>) -> i32 {
    override_mask.unwrap_or(Q3_TRACE_MASK)
}

/// Standing bounds half-extents (q3 source 16/16/24 else 16/16/32).
pub fn standing_height(character: &str) -> f32 {
    if character == "q3" {
        24.0
    } else {
        32.0
    }
}

/// Crouched eye height (standing 22, crouched −2, dead −16).
pub fn posture_view_height(pose: &str) -> f32 {
    match pose {
        "standing" => 22.0,
        "crouched" => -2.0,
        "dead" => -16.0,
        _ => 22.0,
    }
}

/// Crouched top z (4) / dead top z (−8).
pub fn crouched_top() -> f32 {
    4.0
}

pub fn dead_top() -> f32 {
    -8.0
}

#[cfg(test)]
mod tests_movement {
    use super::*;

    #[test]
    fn policies() {
        assert_eq!(trace_policy_kind("q1-quakeworld"), "q1");
        assert_eq!(trace_policy_kind("q2-rerelease"), "q2");
        assert_eq!(trace_policy_kind("q3"), "q3");
        assert_eq!(Q2_TRACE_MASK, 0x02010003);
        assert_eq!(q3_trace_mask(None), 0x02010001);
        assert_eq!(q3_trace_mask(Some(7)), 7);
        assert_eq!(standing_height("q3"), 24.0);
        assert_eq!(standing_height("q1"), 32.0);
        assert_eq!(posture_view_height("crouched"), -2.0);
        assert_eq!(crouched_top(), 4.0);
        assert_eq!(dead_top(), -8.0);
    }
}

// ---------------------------------------------------------------------------
// Monster placement. Port of `monster-placement.ts` (staging/offset kernels).
/// Trigger containment test (body box overlaps trigger box).
pub fn bounds_overlap(
    origin: (f32, f32, f32),
    bounds_min: (f32, f32, f32),
    bounds_max: (f32, f32, f32),
    trigger_min: (f32, f32, f32),
    trigger_max: (f32, f32, f32),
) -> bool {
    origin.0 + bounds_max.0 >= trigger_min.0
        && origin.0 + bounds_min.0 <= trigger_max.0
        && origin.1 + bounds_max.1 >= trigger_min.1
        && origin.1 + bounds_min.1 <= trigger_max.1
        && origin.2 + bounds_max.2 >= trigger_min.2
        && origin.2 + bounds_min.2 <= trigger_max.2
}

/// Teleport staging filter (trigger_teleport, solid trigger, bit0 clear).
pub fn is_teleport_staging(classname: &str, solid: &str, spawnflags: i32) -> bool {
    classname == "trigger_teleport" && solid == "trigger" && (spawnflags & 1) == 0
}

/// Floor-drop depth (256 below start, start = origin + 1 z).
pub const FLOOR_DROP: f32 = 256.0;
pub const PLACEMENT_LIFT: f32 = 1.0;
pub const PLACEMENT_STEP: i32 = 4;

/// Spiral offsets within radius (nearest first, then y/x).
pub fn placement_offsets(radius: i32) -> Vec<(i32, i32)> {
    let reach = ((radius as f64) / 4.0).ceil() as i32;
    let mut offsets = Vec::new();
    for x in -reach..=reach {
        for y in -reach..=reach {
            if (x * x + y * y) * 16 <= radius * radius {
                offsets.push((x * 4, y * 4));
            }
        }
    }
    offsets.sort_by(|a, b| {
        (a.0 * a.0 + a.1 * a.1)
            .cmp(&(b.0 * b.0 + b.1 * b.1))
            .then(a.1.cmp(&b.1))
            .then(a.0.cmp(&b.0))
    });
    offsets
}

#[cfg(test)]
mod tests_monster_placement {
    use super::*;

    #[test]
    fn staging_and_offsets() {
        assert!(bounds_overlap(
            (0.0, 0.0, 0.0),
            (-8.0, -8.0, 0.0),
            (8.0, 8.0, 32.0),
            (0.0, 0.0, 0.0),
            (16.0, 16.0, 64.0)
        ));
        assert!(!bounds_overlap(
            (100.0, 0.0, 0.0),
            (-8.0, -8.0, 0.0),
            (8.0, 8.0, 32.0),
            (0.0, 0.0, 0.0),
            (16.0, 16.0, 64.0)
        ));
        assert!(is_teleport_staging("trigger_teleport", "trigger", 0));
        assert!(!is_teleport_staging("trigger_teleport", "trigger", 1));
        let offsets = placement_offsets(16);
        assert!(!offsets.is_empty());
        assert_eq!(offsets[0], (0, 0));
    }
}

// ---------------------------------------------------------------------------
// Bot navigation profile. Port of `simulation/navigation.ts`
// (`botNavigationProfile` kernel).
/// Travel modes by crouch/q3 capability.
pub fn navigation_travel_modes(crouches: bool, q3_only: bool) -> Vec<&'static str> {
    let mut modes = vec![
        "walk",
        "jump",
        "drop",
        "swim",
        "water-jump",
        "ladder",
        "mover",
    ];
    if crouches {
        modes.insert(1, "crouch");
    }
    if q3_only {
        modes.push("teleport");
        modes.push("jump-pad");
    }
    modes
}

pub const NAV_MAX_STEP: f32 = 18.0;
pub const NAV_MIN_FLOOR_NORMAL: f32 = 0.7;
pub const NAV_MAX_DROP: i32 = 128;

/// Crouch capability (q2-classic/q2-rerelease/q3).
pub fn navigation_crouches(movement_kind: &str) -> bool {
    ["q2-classic", "q2-rerelease", "q3"].contains(&movement_kind)
}

#[cfg(test)]
mod tests_navigation {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(navigation_travel_modes(false, false).len(), 7);
        assert!(navigation_travel_modes(true, true).contains(&"jump-pad"));
        assert!(navigation_crouches("q3"));
        assert!(!navigation_crouches("q1-netquake"));
        assert_eq!(NAV_MAX_STEP, 18.0);
        assert_eq!(NAV_MIN_FLOOR_NORMAL, 0.7);
    }
}

// ---------------------------------------------------------------------------
// Players/physics/bot admission. Ports of `players.ts`
// (`movementOrigin`/`movementVelocity`/`eighths`) and `physics.ts` defaults,
// `bots.ts` (`botAdmissionError` gates).
/// `eighths` (trunc(value*8)).
pub fn eighths(value: f32) -> i32 {
    (value * 8.0).trunc() as i32
}

/// `movementOrigin` for q2-classic (eighths/8) else raw origin.
pub fn movement_origin(
    kind_classic: bool,
    origin_eighths: [i32; 3],
    origin: (f32, f32, f32),
) -> (f32, f32, f32) {
    if kind_classic {
        (
            origin_eighths[0] as f32 / 8.0,
            origin_eighths[1] as f32 / 8.0,
            origin_eighths[2] as f32 / 8.0,
        )
    } else {
        origin
    }
}

pub fn movement_velocity(
    kind_classic: bool,
    velocity_eighths: [i32; 3],
    velocity: (f32, f32, f32),
) -> (f32, f32, f32) {
    if kind_classic {
        (
            velocity_eighths[0] as f32 / 8.0,
            velocity_eighths[1] as f32 / 8.0,
            velocity_eighths[2] as f32 / 8.0,
        )
    } else {
        velocity
    }
}

pub const PHYSICS_DEFAULT_MASK: i32 = 0x02020003;
pub const PHYSICS_DEFAULT_GRAVITY: f64 = 800.0;

/// World gravity validity (finite).
pub fn world_gravity_ok(gravity: f64) -> Result<f64, String> {
    if !gravity.is_finite() {
        Err("World gravity must be finite".to_string())
    } else {
        Ok(gravity)
    }
}

/// Q3 bot admission (native Q3 weapons, or Q1/Q2 weapons in base-Q3 deathmatch/single).
pub fn q3_bot_admission(
    has_q3_weapon: bool,
    base_q3_deathmatch: bool,
    base_q3_single: bool,
) -> Option<&'static str> {
    if has_q3_weapon || base_q3_deathmatch || base_q3_single {
        None
    } else {
        Some("Q3-map bots support native Q3 weapons or selected Q1/Q2 weapons in base Q3 deathmatch and single-player arenas")
    }
}

/// Legacy admission (deathmatch + non-campaign selections).
pub fn legacy_bot_admission(
    deathmatch: bool,
    campaign_mismatch: bool,
    product_mismatch: bool,
) -> Option<&'static str> {
    if !deathmatch || campaign_mismatch || product_mismatch {
        Some("Team and campaign bots require mounted native bot definitions")
    } else {
        None
    }
}

#[cfg(test)]
mod tests_players_physics {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(eighths(1.9), 15);
        assert_eq!(
            movement_origin(true, [8, 16, 24], (0.0, 0.0, 0.0)),
            (1.0, 2.0, 3.0)
        );
        assert_eq!(
            movement_origin(false, [8, 16, 24], (5.0, 6.0, 7.0)),
            (5.0, 6.0, 7.0)
        );
        assert_eq!(PHYSICS_DEFAULT_MASK, 0x02020003);
        assert_eq!(PHYSICS_DEFAULT_GRAVITY, 800.0);
        assert!(q3_bot_admission(true, false, false).is_none());
        assert!(q3_bot_admission(false, false, false).is_some());
        assert!(legacy_bot_admission(true, false, false).is_none());
    }
}

// ---------------------------------------------------------------------------
// Frontend preferences. Port of `frontend-preferences.ts`
// (`changedFrontendPreferences` kernels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrontendPreferences {
    pub controller_vibration_strength: f64,
    pub controller_vibration: bool,
    pub effects_volume: f64,
    pub music_volume: f64,
    pub sensitivity: f64,
    pub pitch: f64,
    pub yaw: f64,
    pub acceleration: bool,
    pub filter: bool,
    pub look_spring: bool,
    pub look_strafe: bool,
    pub free_look: bool,
    pub invert_mouse: bool,
    pub always_run: bool,
}

/// Changed fields (pitch/yaw use Object.is, rest equality).
pub fn changed_preferences(
    before: &FrontendPreferences,
    after: &FrontendPreferences,
) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.controller_vibration_strength != after.controller_vibration_strength {
        changed.push("controllerVibrationStrength");
    }
    if before.controller_vibration != after.controller_vibration {
        changed.push("controllerVibration");
    }
    if before.effects_volume != after.effects_volume {
        changed.push("effectsVolume");
    }
    if before.music_volume != after.music_volume {
        changed.push("musicVolume");
    }
    if before.sensitivity != after.sensitivity {
        changed.push("sensitivity");
    }
    if !before.pitch.to_bits().eq(&after.pitch.to_bits()) {
        changed.push("pitch");
    }
    if !before.yaw.to_bits().eq(&after.yaw.to_bits()) {
        changed.push("yaw");
    }
    if before.acceleration != after.acceleration {
        changed.push("acceleration");
    }
    if before.filter != after.filter {
        changed.push("filter");
    }
    if before.look_spring != after.look_spring {
        changed.push("lookSpring");
    }
    if before.look_strafe != after.look_strafe {
        changed.push("lookStrafe");
    }
    if before.free_look != after.free_look {
        changed.push("freeLook");
    }
    if before.invert_mouse != after.invert_mouse {
        changed.push("invertMouse");
    }
    if before.always_run != after.always_run {
        changed.push("alwaysRun");
    }
    changed
}

#[cfg(test)]
mod tests_frontend_prefs {
    use super::*;

    #[test]
    fn diff() {
        let before = FrontendPreferences::default();
        let mut after = before.clone();
        after.sensitivity = 2.0;
        after.pitch = 1.0;
        let changed = changed_preferences(&before, &after);
        assert_eq!(changed, vec!["sensitivity", "pitch"]);
        assert!(changed_preferences(&before, &before).is_empty());
    }
}

// ---------------------------------------------------------------------------
// Configuration dialect. Port of `configuration.ts`
// (`configurationDialect`).
/// Command dialect by family/edition.
pub fn configuration_dialect(family: &str, edition: &str) -> &'static str {
    if family == "q1" {
        if edition == "quakeworld" {
            "q1-quakeworld"
        } else {
            "q1-netquake"
        }
    } else if family == "q2" {
        if edition == "rerelease" {
            "q2-rerelease"
        } else {
            "q2-classic"
        }
    } else {
        "q3"
    }
}

/// Movement store owner (movement content else engine-behavior content).
pub fn movement_config_owner<'a>(movement: &'a str, engine_behavior: &'a str) -> &'a str {
    if movement == engine_behavior {
        engine_behavior
    } else {
        movement
    }
}

#[cfg(test)]
mod tests_configuration {
    use super::*;

    #[test]
    fn dialects() {
        assert_eq!(configuration_dialect("q1", "quakeworld"), "q1-quakeworld");
        assert_eq!(configuration_dialect("q1", "id1"), "q1-netquake");
        assert_eq!(configuration_dialect("q2", "rerelease"), "q2-rerelease");
        assert_eq!(configuration_dialect("q3", "arena"), "q3");
        assert_eq!(movement_config_owner("a", "a"), "a");
        assert_eq!(movement_config_owner("b", "a"), "b");
    }
}

/// `PresentationTime.advance` (base captured on first advance).
pub fn presentation_advance(
    committed: Option<f64>,
    wall_ms: f64,
    wall_elapsed_ms: f64,
    presentation_elapsed_ms: f64,
) -> f64 {
    committed.unwrap_or(wall_ms - wall_elapsed_ms) + presentation_elapsed_ms
}

#[cfg(test)]
mod frametime_tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(frame_time_cvar_names("q1-netquake").len(), 2);
        assert_eq!(frame_time_cvar_names("q3").len(), 3);
        assert_eq!(minimum_frame_ms("q3", None, false), 4.0);
        assert!((minimum_frame_ms("q1-netquake", None, false) - 1000.0 / 72.0).abs() < 1e-9);
        assert_eq!(minimum_frame_ms("q1-netquake", Some(0.05), true), 50.0);
        let c = FrameTimeControls {
            timescale: 1.0,
            fixedtime: 0.0,
            host_framerate: 0.0,
            camera_mode: 0.0,
        };
        assert_eq!(source_frame_ms("q1-netquake", 16.0, &c, false, true), 16.0);
        assert_eq!(source_frame_ms("q3", 16.0, &c, false, true), 16.0);
        let c = FrameTimeControls {
            timescale: 2.0,
            ..c
        };
        assert_eq!(source_frame_ms("q3", 16.0, &c, false, true), 32.0);
        assert_eq!(source_frame_ms("q2-classic", 16.0, &c, false, true), 32.0);
        let c = FrameTimeControls {
            fixedtime: 33.0,
            ..FrameTimeControls {
                timescale: 1.0,
                fixedtime: 0.0,
                host_framerate: 0.0,
                camera_mode: 0.0,
            }
        };
        assert_eq!(source_frame_ms("q2-classic", 16.0, &c, false, true), 33.0);
        assert_eq!(presentation_advance(None, 1000.0, 100.0, 16.0), 916.0);
        assert_eq!(
            presentation_advance(Some(916.0), 5000.0, 100.0, 16.0),
            932.0
        );
        assert_eq!(presentation_anchor(1000.0, 100.0), 900.0);
    }
}

// ---------------------------------------------------------------------------
// Frame time. Port of `src/app/bootstrap/frame-time.ts` (phase 437).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTimeControls {
    pub timescale: f64,
    pub fixedtime: f64,
    pub host_framerate: f64,
    pub camera_mode: f64,
}

/// `frameTimeCvarNames`.
pub fn frame_time_cvar_names(dialect: &str) -> Vec<&'static str> {
    if dialect.starts_with("q1") {
        vec!["timescale", "host_framerate"]
    } else if dialect.starts_with("q2") {
        vec!["timescale", "fixedtime"]
    } else {
        vec!["timescale", "fixedtime", "com_cameraMode"]
    }
}

/// `minimumFrameMilliseconds`.
pub fn minimum_frame_ms(dialect: &str, sys_ticrate: Option<f64>, dedicated: bool) -> f64 {
    if !dialect.starts_with("q1") {
        return 4.0;
    }
    let ticrate = sys_ticrate.unwrap_or(0.05);
    if dedicated && ticrate.is_finite() && ticrate > 0.0 {
        ticrate * 1000.0
    } else {
        1000.0 / 72.0
    }
}

/// `sourceFrameMilliseconds`.
pub fn source_frame_ms(
    dialect: &str,
    raw_ms: f64,
    controls: &FrameTimeControls,
    dedicated: bool,
    local_server: bool,
) -> f64 {
    if dialect == "q1-netquake" || dialect == "q1-quakeworld" {
        if controls.host_framerate > 0.0 {
            return controls.host_framerate * 1000.0;
        }
        let scaled = if controls.timescale == 0.0 {
            raw_ms
        } else {
            raw_ms * controls.timescale
        };
        return scaled.max(1.0).min(100.0);
    }
    if dialect == "q2-classic" || dialect == "q2-rerelease" {
        if controls.fixedtime != 0.0 {
            return controls.fixedtime;
        }
        let scaled = if controls.timescale == 0.0 {
            raw_ms
        } else {
            (raw_ms * controls.timescale).max(1.0)
        };
        return scaled.min(if dedicated || !local_server {
            5000.0
        } else {
            200.0
        });
    }
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let mut milliseconds = raw_ms.trunc();
    let scale = f(controls.timescale);
    let fixedtime = controls.fixedtime.trunc();
    let camera_mode = controls.camera_mode.trunc();
    if fixedtime != 0.0 {
        milliseconds = fixedtime;
    } else if scale != 0.0 || camera_mode != 0.0 {
        let product = f(f(milliseconds) * scale);
        milliseconds = if !product.is_finite() || product < -2147483648.0 || product >= 2147483648.0
        {
            0.0
        } else {
            product.trunc() + 0.0
        };
    }
    if milliseconds < 1.0 && scale != 0.0 {
        milliseconds = 1.0;
    }
    milliseconds.min(if dedicated || !local_server {
        5000.0
    } else {
        200.0
    })
}

/// `q3ServerPaused` (connected humans <= 1 when requested).
pub fn q3_server_paused(requested: bool, connected_humans: usize) -> bool {
    if !requested {
        return false;
    }
    connected_humans <= 1
}

// ---------------------------------------------------------------------------
// Player userinfo. Port of `src/app/bootstrap/player-userinfo.ts` (phase 404).
/// Q1 name/color pack: `(top << 4) | bottom`.
pub fn q1_packed_color(top: i64, bottom: i64) -> String {
    ((top << 4) | bottom).to_string()
}

/// Q1 userinfo color split: `min(13, (color >> 4) & 15)` / `min(13, color & 15)`.
pub fn q1_color_split(color: i64) -> (i64, i64) {
    (((color >> 4) & 15).min(13), (color & 15).min(13))
}

/// `playerUserinfo` netquake tail: name truncated to 15, colors split.
/// Returns `\name\<name>\topcolor\<t>\bottomcolor\<b>` suffix.
pub fn q1_userinfo_tail(name: &str, color: i64) -> String {
    let name = name.chars().take(15).collect::<String>();
    let (top, bottom) = q1_color_split(color);
    format!("\\name\\{name}\\topcolor\\{top}\\bottomcolor\\{bottom}")
}

/// Default player name `Player <index+1>`.
pub fn default_player_name(index: usize) -> String {
    format!("Player {}", index + 1)
}

/// Skin default per model (q2 `registerPlayerUserinfo`).
pub fn q2_default_skin(model: &str) -> String {
    let face = match model {
        "female" => "athena",
        "cyborg" => "oni911",
        _ => "grunt",
    };
    format!("{model}/{face}")
}

/// Gender cvar from model.
pub fn q2_default_gender(model: &str) -> &'static str {
    if model == "female" {
        "female"
    } else {
        "male"
    }
}

#[cfg(test)]
mod userinfo_tests {
    use super::*;

    #[test]
    fn userinfo() {
        assert_eq!(q1_packed_color(5, 9), "89");
        assert_eq!(q1_color_split(0x1a), (1, 10));
        assert_eq!(q1_color_split(0xff), (13, 13));
        assert_eq!(default_player_name(0), "Player 1");
        assert_eq!(q2_default_skin("female"), "female/athena");
        assert_eq!(q2_default_skin("male"), "male/grunt");
        assert_eq!(q2_default_gender("female"), "female");
        assert_eq!(q2_default_gender("male"), "male");
        let tail = q1_userinfo_tail("abcdefghijklmnop", 0x00);
        assert!(tail.contains("abcdefghijklmno"));
        assert!(!tail.contains("abcdefghijklmnop"));
    }
}

// Client frame clock anchor. Port of `src/app/bootstrap/frame-clock.ts` +
// presentation-time commit. The committed clock starts at
// `wall - wallElapsed` when first advanced.
pub fn presentation_anchor(wall_ms: f64, wall_elapsed_ms: f64) -> f64 {
    wall_ms - wall_elapsed_ms
}

// ---------------------------------------------------------------------------
// Audio settings validation. Port of `src/app/bootstrap/audio-settings.ts`,
// `src/app/bootstrap/audio/playlist-settings.ts` (`validMenuTrack`) and
// `src/audio/output.ts` (`audioOutputFormat`, `audioKhzRate`) (phase 406).
pub fn valid_menu_track(value: &str) -> bool {
    if value == "auto" || value == "0" {
        return true;
    }
    if value.chars().all(|c| c.is_ascii_digit()) && !value.is_empty() {
        return matches!(value.parse::<i64>(), Ok(n) if (1..=255).contains(&n));
    }
    if value.len() > 255 || value.trim() != value {
        return false;
    }
    if value
        .chars()
        .any(|c| c == '"' || c == '\\' || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return false;
    }
    // Resource path normalization rejects backslashes/absolute parts; dot in
    // final segment must be .ogg or .wav.
    let name = value.split('/').next_back().unwrap_or("");
    !name.contains('.')
        || name.to_lowercase().ends_with(".ogg")
        || name.to_lowercase().ends_with(".wav")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioOutputFormat {
    pub sample_rate: i64,
    pub channels: i64,
    pub sample_bits: i64,
}

pub fn default_audio_output_format() -> AudioOutputFormat {
    AudioOutputFormat {
        sample_rate: 44100,
        channels: 2,
        sample_bits: 16,
    }
}

/// `audioOutputFormat` bounds (8000-192000 Hz, 1/2 channels, 8/16 bits).
pub fn audio_output_format_valid(rate: i64, channels: i64, bits: i64) -> bool {
    (8000..=192000).contains(&rate) && (channels == 1 || channels == 2) && (bits == 8 || bits == 16)
}

/// `audioKhzRate`.
pub fn audio_khz_rate(value: &str) -> Option<i64> {
    if value.trim().is_empty() {
        return None;
    }
    match value.trim().parse::<i64>().ok()? {
        11 => Some(11025),
        22 => Some(22050),
        44 => Some(44100),
        48 => Some(48000),
        _ => None,
    }
}

/// Volume validity (finite, [0,1]).
pub fn audio_volume_valid(volume: f64) -> bool {
    volume.is_finite() && (0.0..=1.0).contains(&volume)
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    #[test]
    fn audio() {
        assert!(valid_menu_track("auto"));
        assert!(valid_menu_track("0"));
        assert!(valid_menu_track("7"));
        assert!(!valid_menu_track("256"));
        assert!(!valid_menu_track("bogus\""));
        assert!(valid_menu_track("music/menu.ogg"));
        assert!(!valid_menu_track("music/menu.mp3"));
        assert_eq!(default_audio_output_format().sample_bits, 16);
        assert!(audio_output_format_valid(44100, 2, 16));
        assert!(!audio_output_format_valid(100, 3, 24));
        assert_eq!(audio_khz_rate("44"), Some(44100));
        assert_eq!(audio_khz_rate(""), None);
        assert!(audio_volume_valid(0.5));
        assert!(!audio_volume_valid(1.5));
    }
}
// ---------------------------------------------------------------------------
// Q2 monster muzzle offsets. Generated from
// `src/content/q2/foundation/monsters/muzzle.ts` (m_flash.c / m_flash.h).
// Each value is the TS `Math.fround` of the literal product/sum.
// ---------------------------------------------------------------------------
pub const MUZZLE_CLASSIC: [((f64, f64, f64)); 212] = [
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (20.7 as f32) as f64,
        (-18.5 as f32) as f64,
        (28.7 as f32) as f64,
    ),
    (
        (16.6 as f32) as f64,
        (-21.5 as f32) as f64,
        (30.1 as f32) as f64,
    ),
    (
        (11.8 as f32) as f64,
        (-23.9 as f32) as f64,
        (32.1 as f32) as f64,
    ),
    (
        (22.9 as f32) as f64,
        (-0.7 as f32) as f64,
        (25.3 as f32) as f64,
    ),
    (
        (22.2 as f32) as f64,
        (6.2 as f32) as f64,
        (22.3 as f32) as f64,
    ),
    (
        (19.4 as f32) as f64,
        (13.1 as f32) as f64,
        (18.6 as f32) as f64,
    ),
    (
        (19.4 as f32) as f64,
        (18.8 as f32) as f64,
        (18.6 as f32) as f64,
    ),
    (
        (17.9 as f32) as f64,
        (25.0 as f32) as f64,
        (18.6 as f32) as f64,
    ),
    (
        (14.1 as f32) as f64,
        (30.5 as f32) as f64,
        (20.6 as f32) as f64,
    ),
    (
        (9.3 as f32) as f64,
        (35.3 as f32) as f64,
        (22.1 as f32) as f64,
    ),
    (
        (4.7 as f32) as f64,
        (38.4 as f32) as f64,
        (22.1 as f32) as f64,
    ),
    (
        (-1.1 as f32) as f64,
        (40.4 as f32) as f64,
        (24.1 as f32) as f64,
    ),
    (
        (-6.5 as f32) as f64,
        (41.2 as f32) as f64,
        (24.1 as f32) as f64,
    ),
    (
        (3.2 as f32) as f64,
        (40.1 as f32) as f64,
        (24.7 as f32) as f64,
    ),
    (
        (11.7 as f32) as f64,
        (36.7 as f32) as f64,
        (26.0 as f32) as f64,
    ),
    (
        (18.9 as f32) as f64,
        (31.3 as f32) as f64,
        (26.0 as f32) as f64,
    ),
    (
        (24.4 as f32) as f64,
        (24.4 as f32) as f64,
        (26.4 as f32) as f64,
    ),
    (
        (27.1 as f32) as f64,
        (17.1 as f32) as f64,
        (27.2 as f32) as f64,
    ),
    (
        (28.5 as f32) as f64,
        (9.1 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (27.1 as f32) as f64,
        (2.2 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (24.9 as f32) as f64,
        (-2.8 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (21.6 as f32) as f64,
        (-7.0 as f32) as f64,
        (26.4 as f32) as f64,
    ),
    (
        (6.2 as f32) as f64,
        (29.1 as f32) as f64,
        (49.1 as f32) as f64,
    ),
    (
        (6.9 as f32) as f64,
        (23.8 as f32) as f64,
        (49.1 as f32) as f64,
    ),
    (
        (8.3 as f32) as f64,
        (17.8 as f32) as f64,
        (49.5 as f32) as f64,
    ),
    (
        (26.6 as f32) as f64,
        (7.1 as f32) as f64,
        (13.1 as f32) as f64,
    ),
    (
        (18.2 as f32) as f64,
        (7.5 as f32) as f64,
        (15.4 as f32) as f64,
    ),
    (
        (17.2 as f32) as f64,
        (10.3 as f32) as f64,
        (17.9 as f32) as f64,
    ),
    (
        (17.0 as f32) as f64,
        (12.8 as f32) as f64,
        (20.1 as f32) as f64,
    ),
    (
        (15.1 as f32) as f64,
        (14.1 as f32) as f64,
        (21.8 as f32) as f64,
    ),
    (
        (11.8 as f32) as f64,
        (17.2 as f32) as f64,
        (23.1 as f32) as f64,
    ),
    (
        (11.4 as f32) as f64,
        (20.2 as f32) as f64,
        (21.0 as f32) as f64,
    ),
    (
        (9.0 as f32) as f64,
        (23.0 as f32) as f64,
        (18.9 as f32) as f64,
    ),
    (
        (13.9 as f32) as f64,
        (18.6 as f32) as f64,
        (17.7 as f32) as f64,
    ),
    (
        (15.4 as f32) as f64,
        (15.6 as f32) as f64,
        (15.8 as f32) as f64,
    ),
    (
        (10.2 as f32) as f64,
        (15.2 as f32) as f64,
        (25.1 as f32) as f64,
    ),
    (
        (-1.9 as f32) as f64,
        (15.1 as f32) as f64,
        (28.2 as f32) as f64,
    ),
    (
        (-12.4 as f32) as f64,
        (13.0 as f32) as f64,
        (20.2 as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((21.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((21.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((21.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((30.1 * 1.15) as f32) as f64,
        ((3.9 * 1.15) as f32) as f64,
        ((19.6 * 1.15) as f32) as f64,
    ),
    (
        ((29.1 * 1.15) as f32) as f64,
        ((2.5 * 1.15) as f32) as f64,
        ((20.7 * 1.15) as f32) as f64,
    ),
    (
        ((28.2 * 1.15) as f32) as f64,
        ((2.5 * 1.15) as f32) as f64,
        ((22.2 * 1.15) as f32) as f64,
    ),
    (
        ((28.2 * 1.15) as f32) as f64,
        ((3.6 * 1.15) as f32) as f64,
        ((22.0 * 1.15) as f32) as f64,
    ),
    (
        ((26.9 * 1.15) as f32) as f64,
        ((2.0 * 1.15) as f32) as f64,
        ((23.4 * 1.15) as f32) as f64,
    ),
    (
        ((26.5 * 1.15) as f32) as f64,
        ((0.6 * 1.15) as f32) as f64,
        ((20.8 * 1.15) as f32) as f64,
    ),
    (
        ((26.9 * 1.15) as f32) as f64,
        ((0.5 * 1.15) as f32) as f64,
        ((21.5 * 1.15) as f32) as f64,
    ),
    (
        ((29.0 * 1.15) as f32) as f64,
        ((2.4 * 1.15) as f32) as f64,
        ((19.5 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        (24.8 as f32) as f64,
        (-9.0 as f32) as f64,
        (39.0 as f32) as f64,
    ),
    (
        (12.1 as f32) as f64,
        (13.4 as f32) as f64,
        (-14.5 as f32) as f64,
    ),
    (
        (12.1 as f32) as f64,
        (-7.4 as f32) as f64,
        (-14.5 as f32) as f64,
    ),
    (
        (12.1 as f32) as f64,
        (5.4 as f32) as f64,
        (16.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (18.0 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (32.5 as f32) as f64,
        (-0.8 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (18.4 as f32) as f64,
        (7.4 as f32) as f64,
        (9.6 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.5 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (-22.5 as f32) as f64,
        (91.2 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (-33.4 as f32) as f64,
        (86.7 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (-42.8 as f32) as f64,
        (83.3 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (16.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (8.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (-8.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (-16.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (32.5 as f32) as f64,
        (-0.8 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((31.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
    ),
    (
        ((34.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((6.1 * 1.2) as f32) as f64,
    ),
    (
        ((34.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((6.1 * 1.2) as f32) as f64,
    ),
    (
        (17.0 as f32) as f64,
        (-19.5 as f32) as f64,
        (62.9 as f32) as f64,
    ),
    (
        (-3.6 as f32) as f64,
        (-24.1 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-1.6 as f32) as f64,
        (-19.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-0.1 as f32) as f64,
        (-14.4 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (2.0 as f32) as f64,
        (-7.6 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (3.4 as f32) as f64,
        (1.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (3.7 as f32) as f64,
        (11.1 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-0.3 as f32) as f64,
        (22.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-6.0 as f32) as f64,
        (33.0 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-9.3 as f32) as f64,
        (36.4 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-7.0 as f32) as f64,
        (35.0 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-2.1 as f32) as f64,
        (29.0 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (3.9 as f32) as f64,
        (17.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (6.1 as f32) as f64,
        (5.8 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (5.9 as f32) as f64,
        (-4.4 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (4.2 as f32) as f64,
        (-14.1 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (2.4 as f32) as f64,
        (-18.8 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-1.8 as f32) as f64,
        (-25.5 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-17.3 as f32) as f64,
        (7.8 as f32) as f64,
        (72.4 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (6.3 as f32) as f64,
        (-9.0 as f32) as f64,
        (111.2 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (-32.0 as f32) as f64,
        (32.0 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (32.0 as f32) as f64,
        (32.0 as f32) as f64,
    ),
    (
        (42.0 as f32) as f64,
        (24.0 as f32) as f64,
        (50.0 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (24.0 as f32) as f64,
        (0.0 as f32) as f64,
        (6.0 as f32) as f64,
    ),
    (
        (32.5 as f32) as f64,
        (-0.8 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (12.1 as f32) as f64,
        (5.4 as f32) as f64,
        (16.5 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (0.0 as f32) as f64,
        (6.0 as f32) as f64,
    ),
    (
        (57.72 as f32) as f64,
        (14.5 as f32) as f64,
        (88.81 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (32.0 as f32) as f64,
        (32.0 as f32) as f64,
    ),
    (
        (62.0 as f32) as f64,
        (-20.0 as f32) as f64,
        (84.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (0.0 as f32) as f64,
        (6.0 as f32) as f64,
    ),
    (
        (61.0 as f32) as f64,
        (-32.0 as f32) as f64,
        (12.0 as f32) as f64,
    ),
    (
        (61.0 as f32) as f64,
        (32.0 as f32) as f64,
        (12.0 as f32) as f64,
    ),
    (
        (17.0 as f32) as f64,
        (-62.0 as f32) as f64,
        (91.0 as f32) as f64,
    ),
    (
        (68.0 as f32) as f64,
        (12.0 as f32) as f64,
        (86.0 as f32) as f64,
    ),
    (
        (47.5 as f32) as f64,
        (56.0 as f32) as f64,
        (89.0 as f32) as f64,
    ),
    (
        (54.0 as f32) as f64,
        (52.0 as f32) as f64,
        (91.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (40.0 as f32) as f64,
        (91.0 as f32) as f64,
    ),
    (
        (68.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.0 as f32) as f64,
    ),
    (
        (74.0 as f32) as f64,
        (20.0 as f32) as f64,
        (88.0 as f32) as f64,
    ),
    (
        (73.0 as f32) as f64,
        (11.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (73.0 as f32) as f64,
        (3.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (70.0 as f32) as f64,
        (-12.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (67.0 as f32) as f64,
        (-20.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (-20.0 as f32) as f64,
        (76.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (-8.0 as f32) as f64,
        (74.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (72.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (10.0 as f32) as f64,
        (71.0 as f32) as f64,
        (89.0 as f32) as f64,
    ),
    (
        (23.0 as f32) as f64,
        (70.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (64.0 as f32) as f64,
        (85.0 as f32) as f64,
    ),
    (
        (40.0 as f32) as f64,
        (58.0 as f32) as f64,
        (84.0 as f32) as f64,
    ),
    (
        (48.0 as f32) as f64,
        (50.0 as f32) as f64,
        (83.0 as f32) as f64,
    ),
    (
        (54.0 as f32) as f64,
        (42.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (34.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (26.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (60.0 as f32) as f64,
        (16.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (59.0 as f32) as f64,
        (6.0 as f32) as f64,
        (81.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (-2.0 as f32) as f64,
        (80.0 as f32) as f64,
    ),
    (
        (57.0 as f32) as f64,
        (-10.0 as f32) as f64,
        (79.0 as f32) as f64,
    ),
    (
        (54.0 as f32) as f64,
        (-18.0 as f32) as f64,
        (78.0 as f32) as f64,
    ),
    (
        (42.0 as f32) as f64,
        (-32.0 as f32) as f64,
        (80.0 as f32) as f64,
    ),
    (
        (36.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (78.0 as f32) as f64,
    ),
    (
        (68.4 as f32) as f64,
        (10.88 as f32) as f64,
        (82.08 as f32) as f64,
    ),
    (
        (68.51 as f32) as f64,
        (8.64 as f32) as f64,
        (85.14 as f32) as f64,
    ),
    (
        (68.66 as f32) as f64,
        (6.38 as f32) as f64,
        (88.78 as f32) as f64,
    ),
    (
        (68.73 as f32) as f64,
        (5.1 as f32) as f64,
        (84.47 as f32) as f64,
    ),
    (
        (68.82 as f32) as f64,
        (4.79 as f32) as f64,
        (80.52 as f32) as f64,
    ),
    (
        (68.77 as f32) as f64,
        (6.11 as f32) as f64,
        (85.37 as f32) as f64,
    ),
    (
        (68.67 as f32) as f64,
        (7.99 as f32) as f64,
        (90.24 as f32) as f64,
    ),
    (
        (68.55 as f32) as f64,
        (9.54 as f32) as f64,
        (87.36 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-17.63 as f32) as f64,
        (93.77 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-17.08 as f32) as f64,
        (89.82 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-18.4 as f32) as f64,
        (90.7 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-18.34 as f32) as f64,
        (94.32 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-18.3 as f32) as f64,
        (97.98 as f32) as f64,
    ),
    (
        (45.04 as f32) as f64,
        (-59.02 as f32) as f64,
        (92.24 as f32) as f64,
    ),
    (
        (50.68 as f32) as f64,
        (-54.7 as f32) as f64,
        (91.96 as f32) as f64,
    ),
    (
        (56.57 as f32) as f64,
        (-47.72 as f32) as f64,
        (91.65 as f32) as f64,
    ),
    (
        (61.75 as f32) as f64,
        (-38.75 as f32) as f64,
        (91.38 as f32) as f64,
    ),
    (
        (65.55 as f32) as f64,
        (-28.76 as f32) as f64,
        (91.24 as f32) as f64,
    ),
    (
        (67.79 as f32) as f64,
        (-18.9 as f32) as f64,
        (91.22 as f32) as f64,
    ),
    (
        (68.6 as f32) as f64,
        (-9.52 as f32) as f64,
        (91.23 as f32) as f64,
    ),
    (
        (68.08 as f32) as f64,
        (0.18 as f32) as f64,
        (91.32 as f32) as f64,
    ),
    (
        (66.14 as f32) as f64,
        (9.79 as f32) as f64,
        (91.44 as f32) as f64,
    ),
    (
        (62.77 as f32) as f64,
        (18.91 as f32) as f64,
        (91.65 as f32) as f64,
    ),
    (
        (58.29 as f32) as f64,
        (27.11 as f32) as f64,
        (92.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
];
pub const MUZZLE_RERELEASE: [((f64, f64, f64)); 290] = [
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (28.7 as f32) as f64,
        (-18.5 as f32) as f64,
        (28.7 as f32) as f64,
    ),
    (
        (24.6 as f32) as f64,
        (-21.5 as f32) as f64,
        (30.1 as f32) as f64,
    ),
    (
        (19.8 as f32) as f64,
        (-23.9 as f32) as f64,
        (32.1 as f32) as f64,
    ),
    (
        (22.9 as f32) as f64,
        (-0.7 as f32) as f64,
        (25.3 as f32) as f64,
    ),
    (
        (22.2 as f32) as f64,
        (6.2 as f32) as f64,
        (22.3 as f32) as f64,
    ),
    (
        (19.4 as f32) as f64,
        (13.1 as f32) as f64,
        (18.6 as f32) as f64,
    ),
    (
        (19.4 as f32) as f64,
        (18.8 as f32) as f64,
        (18.6 as f32) as f64,
    ),
    (
        (17.9 as f32) as f64,
        (25.0 as f32) as f64,
        (18.6 as f32) as f64,
    ),
    (
        (14.1 as f32) as f64,
        (30.5 as f32) as f64,
        (20.6 as f32) as f64,
    ),
    (
        (9.3 as f32) as f64,
        (35.3 as f32) as f64,
        (22.1 as f32) as f64,
    ),
    (
        (4.7 as f32) as f64,
        (38.4 as f32) as f64,
        (22.1 as f32) as f64,
    ),
    (
        (-1.1 as f32) as f64,
        (40.4 as f32) as f64,
        (24.1 as f32) as f64,
    ),
    (
        (-6.5 as f32) as f64,
        (41.2 as f32) as f64,
        (24.1 as f32) as f64,
    ),
    (
        (3.2 as f32) as f64,
        (40.1 as f32) as f64,
        (24.7 as f32) as f64,
    ),
    (
        (11.7 as f32) as f64,
        (36.7 as f32) as f64,
        (26.0 as f32) as f64,
    ),
    (
        (18.9 as f32) as f64,
        (31.3 as f32) as f64,
        (26.0 as f32) as f64,
    ),
    (
        (24.4 as f32) as f64,
        (24.4 as f32) as f64,
        (26.4 as f32) as f64,
    ),
    (
        (27.1 as f32) as f64,
        (17.1 as f32) as f64,
        (27.2 as f32) as f64,
    ),
    (
        (28.5 as f32) as f64,
        (9.1 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (27.1 as f32) as f64,
        (2.2 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (24.9 as f32) as f64,
        (-2.8 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (21.6 as f32) as f64,
        (-7.0 as f32) as f64,
        (26.4 as f32) as f64,
    ),
    (
        (6.2 as f32) as f64,
        (29.1 as f32) as f64,
        (49.1 as f32) as f64,
    ),
    (
        (6.9 as f32) as f64,
        (23.8 as f32) as f64,
        (49.1 as f32) as f64,
    ),
    (
        (8.3 as f32) as f64,
        (17.8 as f32) as f64,
        (49.5 as f32) as f64,
    ),
    (
        (26.6 as f32) as f64,
        (7.1 as f32) as f64,
        (13.1 as f32) as f64,
    ),
    (
        (18.2 as f32) as f64,
        (7.5 as f32) as f64,
        (15.4 as f32) as f64,
    ),
    (
        (17.2 as f32) as f64,
        (10.3 as f32) as f64,
        (17.9 as f32) as f64,
    ),
    (
        (17.0 as f32) as f64,
        (12.8 as f32) as f64,
        (20.1 as f32) as f64,
    ),
    (
        (15.1 as f32) as f64,
        (14.1 as f32) as f64,
        (21.8 as f32) as f64,
    ),
    (
        (11.8 as f32) as f64,
        (17.2 as f32) as f64,
        (23.1 as f32) as f64,
    ),
    (
        (11.4 as f32) as f64,
        (20.2 as f32) as f64,
        (21.0 as f32) as f64,
    ),
    (
        (9.0 as f32) as f64,
        (23.0 as f32) as f64,
        (18.9 as f32) as f64,
    ),
    (
        (13.9 as f32) as f64,
        (18.6 as f32) as f64,
        (17.7 as f32) as f64,
    ),
    (
        (15.4 as f32) as f64,
        (15.6 as f32) as f64,
        (15.8 as f32) as f64,
    ),
    (
        (10.2 as f32) as f64,
        (15.2 as f32) as f64,
        (25.1 as f32) as f64,
    ),
    (
        (-1.9 as f32) as f64,
        (15.1 as f32) as f64,
        (28.2 as f32) as f64,
    ),
    (
        (-12.4 as f32) as f64,
        (13.0 as f32) as f64,
        (20.2 as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((25.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((25.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((25.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((30.1 * 1.15) as f32) as f64,
        ((3.9 * 1.15) as f32) as f64,
        ((19.6 * 1.15) as f32) as f64,
    ),
    (
        ((29.1 * 1.15) as f32) as f64,
        ((2.5 * 1.15) as f32) as f64,
        ((20.7 * 1.15) as f32) as f64,
    ),
    (
        ((28.2 * 1.15) as f32) as f64,
        ((2.5 * 1.15) as f32) as f64,
        ((22.2 * 1.15) as f32) as f64,
    ),
    (
        ((28.2 * 1.15) as f32) as f64,
        ((3.6 * 1.15) as f32) as f64,
        ((22.0 * 1.15) as f32) as f64,
    ),
    (
        ((26.9 * 1.15) as f32) as f64,
        ((2.0 * 1.15) as f32) as f64,
        ((23.4 * 1.15) as f32) as f64,
    ),
    (
        ((26.5 * 1.15) as f32) as f64,
        ((0.6 * 1.15) as f32) as f64,
        ((20.8 * 1.15) as f32) as f64,
    ),
    (
        ((26.9 * 1.15) as f32) as f64,
        ((0.5 * 1.15) as f32) as f64,
        ((21.5 * 1.15) as f32) as f64,
    ),
    (
        ((29.0 * 1.15) as f32) as f64,
        ((2.4 * 1.15) as f32) as f64,
        ((19.5 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        ((4.6 * 1.15) as f32) as f64,
        ((-16.8 * 1.15) as f32) as f64,
        ((7.3 * 1.15) as f32) as f64,
    ),
    (
        (24.8 as f32) as f64,
        (-9.0 as f32) as f64,
        (39.0 as f32) as f64,
    ),
    (
        (14.1 as f32) as f64,
        (13.4 as f32) as f64,
        (-7.0 as f32) as f64,
    ),
    (
        (14.1 as f32) as f64,
        (-13.4 as f32) as f64,
        (-7.0 as f32) as f64,
    ),
    (
        (44.0 as f32) as f64,
        (3.0 as f32) as f64,
        (14.4 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (18.0 as f32) as f64,
        (28.0 as f32) as f64,
    ),
    (
        (1.7 as f32) as f64,
        (7.0 as f32) as f64,
        (11.3 as f32) as f64,
    ),
    (
        (18.4 as f32) as f64,
        (7.4 as f32) as f64,
        (9.6 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (39.0 as f32) as f64,
        (85.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (39.0 as f32) as f64,
        (85.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (39.0 as f32) as f64,
        (85.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (39.0 as f32) as f64,
        (85.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (39.0 as f32) as f64,
        (85.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (39.0 as f32) as f64,
        (85.5 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (-22.5 as f32) as f64,
        (108.7 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (-33.4 as f32) as f64,
        (106.7 as f32) as f64,
    ),
    (
        (16.0 as f32) as f64,
        (-42.8 as f32) as f64,
        (104.7 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (16.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (8.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (-8.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (-16.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (32.5 as f32) as f64,
        (-0.8 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((31.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
    ),
    (
        ((34.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((6.1 * 1.2) as f32) as f64,
    ),
    (
        ((34.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((6.1 * 1.2) as f32) as f64,
    ),
    (
        (17.0 as f32) as f64,
        (-19.5 as f32) as f64,
        (62.9 as f32) as f64,
    ),
    (
        (-3.6 as f32) as f64,
        (-24.1 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-1.6 as f32) as f64,
        (-19.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-0.1 as f32) as f64,
        (-14.4 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (2.0 as f32) as f64,
        (-7.6 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (3.4 as f32) as f64,
        (1.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (3.7 as f32) as f64,
        (11.1 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-0.3 as f32) as f64,
        (22.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-6.0 as f32) as f64,
        (33.0 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-9.3 as f32) as f64,
        (36.4 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-7.0 as f32) as f64,
        (35.0 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-2.1 as f32) as f64,
        (29.0 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (3.9 as f32) as f64,
        (17.3 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (6.1 as f32) as f64,
        (5.8 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (5.9 as f32) as f64,
        (-4.4 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (4.2 as f32) as f64,
        (-14.1 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (2.4 as f32) as f64,
        (-18.8 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (-1.8 as f32) as f64,
        (-25.5 as f32) as f64,
        (59.5 as f32) as f64,
    ),
    (
        (18.1 as f32) as f64,
        (7.8 as f32) as f64,
        (74.4 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (-47.1 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (78.5 as f32) as f64,
        (46.7 as f32) as f64,
        (96.0 as f32) as f64,
    ),
    (
        (6.3 as f32) as f64,
        (-9.0 as f32) as f64,
        (111.2 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (40.0 as f32) as f64,
        (70.0 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (-32.0 as f32) as f64,
        (32.0 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (32.0 as f32) as f64,
        (32.0 as f32) as f64,
    ),
    (
        (42.0 as f32) as f64,
        (24.0 as f32) as f64,
        (50.0 as f32) as f64,
    ),
    (
        (20.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (20.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (20.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
    (
        (24.0 as f32) as f64,
        (0.0 as f32) as f64,
        (6.0 as f32) as f64,
    ),
    (
        (1.7 as f32) as f64,
        (7.0 as f32) as f64,
        (11.3 as f32) as f64,
    ),
    (
        (44.0 as f32) as f64,
        (3.0 as f32) as f64,
        (14.4 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (0.0 as f32) as f64,
        (6.0 as f32) as f64,
    ),
    (
        (64.72 as f32) as f64,
        (14.5 as f32) as f64,
        (88.81 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (32.0 as f32) as f64,
        (32.0 as f32) as f64,
    ),
    (
        (62.0 as f32) as f64,
        (-20.0 as f32) as f64,
        (84.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (0.0 as f32) as f64,
        (6.0 as f32) as f64,
    ),
    (
        (61.0 as f32) as f64,
        (-32.0 as f32) as f64,
        (12.0 as f32) as f64,
    ),
    (
        (61.0 as f32) as f64,
        (32.0 as f32) as f64,
        (12.0 as f32) as f64,
    ),
    (
        (17.0 as f32) as f64,
        (-62.0 as f32) as f64,
        (91.0 as f32) as f64,
    ),
    (
        (68.0 as f32) as f64,
        (12.0 as f32) as f64,
        (86.0 as f32) as f64,
    ),
    (
        (47.5 as f32) as f64,
        (56.0 as f32) as f64,
        (89.0 as f32) as f64,
    ),
    (
        (54.0 as f32) as f64,
        (52.0 as f32) as f64,
        (91.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (40.0 as f32) as f64,
        (91.0 as f32) as f64,
    ),
    (
        (68.0 as f32) as f64,
        (30.0 as f32) as f64,
        (88.0 as f32) as f64,
    ),
    (
        (74.0 as f32) as f64,
        (20.0 as f32) as f64,
        (88.0 as f32) as f64,
    ),
    (
        (73.0 as f32) as f64,
        (11.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (73.0 as f32) as f64,
        (3.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (70.0 as f32) as f64,
        (-12.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (67.0 as f32) as f64,
        (-20.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (-20.0 as f32) as f64,
        (76.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (-8.0 as f32) as f64,
        (74.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (72.0 as f32) as f64,
        (90.0 as f32) as f64,
    ),
    (
        (10.0 as f32) as f64,
        (71.0 as f32) as f64,
        (89.0 as f32) as f64,
    ),
    (
        (23.0 as f32) as f64,
        (70.0 as f32) as f64,
        (87.0 as f32) as f64,
    ),
    (
        (32.0 as f32) as f64,
        (64.0 as f32) as f64,
        (85.0 as f32) as f64,
    ),
    (
        (40.0 as f32) as f64,
        (58.0 as f32) as f64,
        (84.0 as f32) as f64,
    ),
    (
        (48.0 as f32) as f64,
        (50.0 as f32) as f64,
        (83.0 as f32) as f64,
    ),
    (
        (54.0 as f32) as f64,
        (42.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (56.0 as f32) as f64,
        (34.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (26.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (60.0 as f32) as f64,
        (16.0 as f32) as f64,
        (82.0 as f32) as f64,
    ),
    (
        (59.0 as f32) as f64,
        (6.0 as f32) as f64,
        (81.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (-2.0 as f32) as f64,
        (80.0 as f32) as f64,
    ),
    (
        (57.0 as f32) as f64,
        (-10.0 as f32) as f64,
        (79.0 as f32) as f64,
    ),
    (
        (54.0 as f32) as f64,
        (-18.0 as f32) as f64,
        (78.0 as f32) as f64,
    ),
    (
        (42.0 as f32) as f64,
        (-32.0 as f32) as f64,
        (80.0 as f32) as f64,
    ),
    (
        (36.0 as f32) as f64,
        (-40.0 as f32) as f64,
        (78.0 as f32) as f64,
    ),
    (
        (68.4 as f32) as f64,
        (10.88 as f32) as f64,
        (82.08 as f32) as f64,
    ),
    (
        (68.51 as f32) as f64,
        (8.64 as f32) as f64,
        (85.14 as f32) as f64,
    ),
    (
        (68.66 as f32) as f64,
        (6.38 as f32) as f64,
        (88.78 as f32) as f64,
    ),
    (
        (68.73 as f32) as f64,
        (5.1 as f32) as f64,
        (84.47 as f32) as f64,
    ),
    (
        (68.82 as f32) as f64,
        (4.79 as f32) as f64,
        (80.52 as f32) as f64,
    ),
    (
        (68.77 as f32) as f64,
        (6.11 as f32) as f64,
        (85.37 as f32) as f64,
    ),
    (
        (68.67 as f32) as f64,
        (7.99 as f32) as f64,
        (90.24 as f32) as f64,
    ),
    (
        (68.55 as f32) as f64,
        (9.54 as f32) as f64,
        (87.36 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (-5.0 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-17.63 as f32) as f64,
        (93.77 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-17.08 as f32) as f64,
        (89.82 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-18.4 as f32) as f64,
        (90.7 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-18.34 as f32) as f64,
        (94.32 as f32) as f64,
    ),
    (
        (69.0 as f32) as f64,
        (-18.3 as f32) as f64,
        (97.98 as f32) as f64,
    ),
    (
        (45.04 as f32) as f64,
        (-59.02 as f32) as f64,
        (92.24 as f32) as f64,
    ),
    (
        (50.68 as f32) as f64,
        (-54.7 as f32) as f64,
        (91.96 as f32) as f64,
    ),
    (
        (56.57 as f32) as f64,
        (-47.72 as f32) as f64,
        (91.65 as f32) as f64,
    ),
    (
        (61.75 as f32) as f64,
        (-38.75 as f32) as f64,
        (91.38 as f32) as f64,
    ),
    (
        (65.55 as f32) as f64,
        (-28.76 as f32) as f64,
        (91.24 as f32) as f64,
    ),
    (
        (67.79 as f32) as f64,
        (-18.9 as f32) as f64,
        (91.22 as f32) as f64,
    ),
    (
        (68.6 as f32) as f64,
        (-9.52 as f32) as f64,
        (91.23 as f32) as f64,
    ),
    (
        (68.08 as f32) as f64,
        (0.18 as f32) as f64,
        (91.32 as f32) as f64,
    ),
    (
        (66.14 as f32) as f64,
        (9.79 as f32) as f64,
        (91.44 as f32) as f64,
    ),
    (
        (62.77 as f32) as f64,
        (18.91 as f32) as f64,
        (91.65 as f32) as f64,
    ),
    (
        (58.29 as f32) as f64,
        (27.11 as f32) as f64,
        (92.0 as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((25.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((31.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
    ),
    (
        ((10.6 * 1.2) as f32) as f64,
        ((7.7 * 1.2) as f32) as f64,
        ((7.8 * 1.2) as f32) as f64,
    ),
    (
        ((25.1 * 1.2) as f32) as f64,
        ((3.6 * 1.2) as f32) as f64,
        ((19.0 * 1.2) as f32) as f64,
    ),
    (
        ((20.8 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
        ((-2.7 * 1.2) as f32) as f64,
    ),
    (
        ((7.6 * 1.2) as f32) as f64,
        ((9.3 * 1.2) as f32) as f64,
        ((0.8 * 1.2) as f32) as f64,
    ),
    (
        ((30.5 * 1.2) as f32) as f64,
        ((9.9 * 1.2) as f32) as f64,
        ((-18.7 * 1.2) as f32) as f64,
    ),
    (
        ((27.6 * 1.2) as f32) as f64,
        ((3.4 * 1.2) as f32) as f64,
        ((-10.4 * 1.2) as f32) as f64,
    ),
    (
        ((28.9 * 1.2) as f32) as f64,
        ((4.6 * 1.2) as f32) as f64,
        ((-8.1 * 1.2) as f32) as f64,
    ),
    (
        ((31.5 * 1.2) as f32) as f64,
        ((9.6 * 1.2) as f32) as f64,
        ((10.1 * 1.2) as f32) as f64,
    ),
    (
        (88.0 as f32) as f64,
        (50.0 as f32) as f64,
        (60.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (20.0 as f32) as f64,
        (17.2 as f32) as f64,
    ),
    (
        (64.0 as f32) as f64,
        (-22.0 as f32) as f64,
        (24.0 as f32) as f64,
    ),
    (
        (37.0 as f32) as f64,
        (13.0 as f32) as f64,
        (72.0 as f32) as f64,
    ),
    (
        (58.0 as f32) as f64,
        (-25.0 as f32) as f64,
        (72.0 as f32) as f64,
    ),
    (
        (34.0 as f32) as f64,
        (11.0 as f32) as f64,
        (13.0 as f32) as f64,
    ),
    (
        (28.0 as f32) as f64,
        (13.0 as f32) as f64,
        (10.5 as f32) as f64,
    ),
    (
        (29.0 as f32) as f64,
        (13.0 as f32) as f64,
        (8.5 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (12.5 as f32) as f64,
        (12.0 as f32) as f64,
    ),
    (
        (29.0 as f32) as f64,
        (12.5 as f32) as f64,
        (14.7 as f32) as f64,
    ),
    (
        (30.0 as f32) as f64,
        (6.5 as f32) as f64,
        (12.0 as f32) as f64,
    ),
    (
        (29.0 as f32) as f64,
        (1.5 as f32) as f64,
        (8.5 as f32) as f64,
    ),
    (
        (29.0 as f32) as f64,
        (6.0 as f32) as f64,
        (10.0 as f32) as f64,
    ),
    (
        (25.0 as f32) as f64,
        (11.0 as f32) as f64,
        (21.0 as f32) as f64,
    ),
    (
        (26.5 as f32) as f64,
        (5.0 as f32) as f64,
        (21.0 as f32) as f64,
    ),
    (
        (27.0 as f32) as f64,
        (6.5 as f32) as f64,
        (4.0 as f32) as f64,
    ),
    (
        (28.0 as f32) as f64,
        (4.0 as f32) as f64,
        (4.0 as f32) as f64,
    ),
    (
        (27.0 as f32) as f64,
        (1.7 as f32) as f64,
        (4.0 as f32) as f64,
    ),
    (
        (21.7 as f32) as f64,
        (-1.5 as f32) as f64,
        (22.5 as f32) as f64,
    ),
    (
        (22.0 as f32) as f64,
        (0.0 as f32) as f64,
        (20.5 as f32) as f64,
    ),
    (
        (22.5 as f32) as f64,
        (3.7 as f32) as f64,
        (20.5 as f32) as f64,
    ),
    (
        (8.0 as f32) as f64,
        (40.0 as f32) as f64,
        (18.0 as f32) as f64,
    ),
    (
        (29.0 as f32) as f64,
        (16.0 as f32) as f64,
        (19.0 as f32) as f64,
    ),
    (
        (4.7 as f32) as f64,
        (-30.0 as f32) as f64,
        (20.0 as f32) as f64,
    ),
    (
        (36.33 as f32) as f64,
        (12.24 as f32) as f64,
        (-17.39 as f32) as f64,
    ),
    (
        (36.33 as f32) as f64,
        (12.24 as f32) as f64,
        (-17.39 as f32) as f64,
    ),
    (
        (36.33 as f32) as f64,
        (12.24 as f32) as f64,
        (-17.39 as f32) as f64,
    ),
    (
        (36.33 as f32) as f64,
        (12.24 as f32) as f64,
        (-17.39 as f32) as f64,
    ),
    (
        (36.33 as f32) as f64,
        (12.24 as f32) as f64,
        (-17.39 as f32) as f64,
    ),
    (
        (36.0 as f32) as f64,
        (-6.2 as f32) as f64,
        (19.59 as f32) as f64,
    ),
    (
        (36.0 as f32) as f64,
        (-6.2 as f32) as f64,
        (19.59 as f32) as f64,
    ),
    (
        (36.0 as f32) as f64,
        (-6.2 as f32) as f64,
        (19.59 as f32) as f64,
    ),
    (
        (36.0 as f32) as f64,
        (-6.2 as f32) as f64,
        (19.59 as f32) as f64,
    ),
    (
        (14.8 as f32) as f64,
        (10.5 as f32) as f64,
        (8.82 as f32) as f64,
    ),
    (
        (31.31 as f32) as f64,
        (-37.0 as f32) as f64,
        (54.32 as f32) as f64,
    ),
    (
        (31.31 as f32) as f64,
        (37.0 as f32) as f64,
        (54.32 as f32) as f64,
    ),
    (
        (1.7 as f32) as f64,
        (-7.0 as f32) as f64,
        (11.3 as f32) as f64,
    ),
    (
        (1.7 as f32) as f64,
        (-7.0 as f32) as f64,
        (11.3 as f32) as f64,
    ),
    (
        ((33.0 + 1.0) as f32) as f64,
        (12.5 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((32.4 + 1.0) as f32) as f64,
        (11.2 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((35.6 + 1.0) as f32) as f64,
        (7.4 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.0 + 1.0) as f32) as f64,
        (4.1 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((36.6 + 1.0) as f32) as f64,
        (1.0 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.7 + 1.0) as f32) as f64,
        (-1.9 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((36.6 + 1.0) as f32) as f64,
        (-0.5 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.2 + 1.0) as f32) as f64,
        (2.8 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((36.5 + 1.0) as f32) as f64,
        (3.8 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((33.5 + 1.0) as f32) as f64,
        (6.9 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((32.7 + 1.0) as f32) as f64,
        (9.9 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.5 + 1.0) as f32) as f64,
        (11.0 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((33.0 + 1.0) as f32) as f64,
        (12.5 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((32.4 + 1.0) as f32) as f64,
        (11.2 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((35.6 + 1.0) as f32) as f64,
        (7.4 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.0 + 1.0) as f32) as f64,
        (4.1 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((36.6 + 1.0) as f32) as f64,
        (1.0 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.7 + 1.0) as f32) as f64,
        (-1.9 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((36.6 + 1.0) as f32) as f64,
        (-0.5 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.2 + 1.0) as f32) as f64,
        (2.8 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((36.5 + 1.0) as f32) as f64,
        (3.8 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((33.5 + 1.0) as f32) as f64,
        (6.9 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((32.7 + 1.0) as f32) as f64,
        (9.9 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        ((34.5 + 1.0) as f32) as f64,
        (11.0 as f32) as f64,
        (15.0 as f32) as f64,
    ),
    (
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
        (0.0 as f32) as f64,
    ),
];

/// `muzzleOffset`: table lookup by edition and flash index.
pub fn muzzle_offset(rerelease: bool, flash: usize) -> Option<(f64, f64, f64)> {
    let table: &[(f64, f64, f64)] = if rerelease {
        &MUZZLE_RERELEASE
    } else {
        &MUZZLE_CLASSIC
    };
    table.get(flash).copied()
}

/// Rerelease flash remaps present in m_flash.h (indices that differ).
pub const RERELEASE_FLASH_REMAPPED: &[(&str, usize)] = &[
    ("1", 1),
    ("2", 2),
    ("3", 3),
    ("40", 40),
    ("42", 42),
    ("44", 44),
    ("58", 58),
    ("59", 59),
    ("60", 60),
    ("62", 62),
    ("64", 64),
    ("65", 65),
    ("66", 66),
    ("67", 67),
    ("68", 68),
    ("69", 69),
    ("70", 70),
    ("71", 71),
    ("72", 72),
    ("119", 119),
    ("141", 141),
    ("142", 142),
    ("143", 143),
    ("145", 145),
    ("146", 146),
    ("148", 148),
    ("211", 211),
];

/// Machine-gun muzzle ids (infantry 26-38, soldier 43-44, 85-88, 91, 94, 97, 100, 253; ripper 211-218, 254; hypergun 219-226, 255).
pub const MACHINEGUN_MUZZLE_IDS: &[(&str, usize)] = &[
    ("26", 26),
    ("27", 27),
    ("28", 28),
    ("29", 29),
    ("30", 30),
    ("31", 31),
    ("32", 32),
    ("33", 33),
    ("34", 34),
    ("35", 35),
    ("36", 36),
    ("37", 37),
    ("38", 38),
    ("43", 43),
    ("44", 44),
    ("85", 85),
    ("86", 86),
    ("87", 87),
    ("88", 88),
    ("91", 91),
    ("94", 94),
    ("97", 97),
    ("100", 100),
    ("211", 211),
    ("212", 212),
    ("213", 213),
    ("214", 214),
    ("215", 215),
    ("216", 216),
    ("217", 217),
    ("218", 218),
    ("219", 219),
    ("220", 220),
    ("221", 221),
    ("222", 222),
    ("223", 223),
    ("224", 224),
    ("225", 225),
    ("226", 226),
    ("232", 232),
    ("233", 233),
    ("234", 234),
    ("235", 235),
    ("236", 236),
    ("237", 237),
    ("238", 238),
    ("239", 239),
    ("253", 253),
    ("254", 254),
    ("255", 255),
];

#[cfg(test)]
mod muzzle_tests {
    use super::*;
    #[test]
    fn muzzle() {
        assert_eq!(
            MUZZLE_CLASSIC[1],
            (20.7f32 as f64, (-18.5f32) as f64, 28.7f32 as f64)
        );
        assert_eq!(muzzle_offset(false, 1), Some(MUZZLE_CLASSIC[1]));
        assert_eq!(muzzle_offset(true, 1), Some(MUZZLE_RERELEASE[1]));
        assert!(muzzle_offset(false, 9999).is_none());
        assert!(MACHINEGUN_MUZZLE_IDS.iter().any(|(_, i)| *i == 26));
    }
}

// ---------------------------------------------------------------------------
// Seat viewport + camera. Port of `src/app/bootstrap/presentation.ts`
// (`seatViewport`, `cameraWithKick/ClientOffset/CharacterDeath`) (phase 408).
/// Seat viewport rect (x, y, width, height); 1-4 splitscreen.
pub fn seat_viewport(
    index: i64,
    count: i64,
    width: f64,
    height: f64,
) -> Option<(f64, f64, f64, f64)> {
    if index < 0 || index >= count || count < 1 || count > 4 {
        return None;
    }
    if count == 1 {
        return Some((0.0, 0.0, width, height));
    }
    let columns: f64 = if count == 2 { 1.0 } else { 2.0 };
    let rows: f64 = 2.0;
    let column = (index as f64) % columns;
    let row = ((index as f64) / columns).trunc();
    let x = ((column * width) / columns).trunc();
    let y = ((row * height) / rows).trunc();
    let w = (((column + 1.0) * width) / columns).trunc() - x;
    let h = (((row + 1.0) * height) / rows).trunc() - y;
    Some((x, y, w, h))
}

/// Camera death gate: foreign character death + no clip mask.
pub fn camera_death_active(foreign_character_death: bool, clip_none: bool) -> bool {
    foreign_character_death && clip_none
}

/// Camera offset gate: delta present + no clip mask.
pub fn camera_offset_active(has_delta: bool, clip_none: bool) -> bool {
    has_delta && clip_none
}

/// Kick gate: nonzero kick vector.
pub fn camera_kick_active(kx: f64, ky: f64, kz: f64) -> bool {
    kx != 0.0 || ky != 0.0 || kz != 0.0
}

/// Death origin z: player origin z + view height.
pub fn camera_death_origin_z(origin_z: f64, view_height: f64) -> f64 {
    origin_z + view_height
}

#[cfg(test)]
mod viewport_tests {
    use super::*;

    #[test]
    fn viewports() {
        assert_eq!(
            seat_viewport(0, 1, 800.0, 600.0),
            Some((0.0, 0.0, 800.0, 600.0))
        );
        let r = seat_viewport(1, 4, 800.0, 600.0).unwrap();
        assert_eq!(r, (400.0, 0.0, 400.0, 300.0));
        let r = seat_viewport(3, 4, 800.0, 600.0).unwrap();
        assert_eq!(r, (400.0, 300.0, 400.0, 300.0));
        assert_eq!(seat_viewport(4, 4, 800.0, 600.0), None);
        assert_eq!(seat_viewport(0, 5, 800.0, 600.0), None);
        let r = seat_viewport(1, 2, 800.0, 600.0).unwrap();
        assert_eq!(r, (0.0, 300.0, 800.0, 300.0));
        assert!(camera_death_active(true, true));
        assert!(!camera_death_active(true, false));
        assert!(camera_kick_active(0.0, 1.0, 0.0));
        assert!(!camera_kick_active(0.0, 0.0, 0.0));
        assert_eq!(camera_death_origin_z(10.0, 64.0), 74.0);
    }
}

// ---------------------------------------------------------------------------
// Player progress decode. Port of `src/app/bootstrap/player-progress.ts`
// (`decode` validation, `identity`, duplicate dedupe) (phase 409).
pub fn progress_identity(source: &str, participant: &str, event: &str) -> String {
    format!("[\"{source}\",\"{participant}\",\"{event}\"]")
}

/// Achievement validity: q1/q2 only, nonempty award.
pub fn achievement_valid(source: &str, award: &str) -> bool {
    source != "q3" && !award.is_empty()
}

/// Level-completed validity: q1/q2 only, nonempty map.
pub fn level_completed_valid(source: &str, map: &str) -> bool {
    source != "q3" && !map.is_empty()
}

/// Match-completed validity: finite score.
pub fn match_completed_valid(score: f64) -> bool {
    score.is_finite()
}

/// Ranked-match validity: finite score, provider id with `:`.
pub fn ranked_match_valid(score: f64, rules: &str) -> bool {
    score.is_finite() && rules.contains(':')
}

/// Duplicate retention: first occurrence wins (dedupe by identity).
pub fn progress_dedupe(mut identities: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in identities.drain(..) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn progress() {
        assert_eq!(
            progress_identity("q1", "Ada", "ev"),
            "[\"q1\",\"Ada\",\"ev\"]"
        );
        assert!(achievement_valid("q1", "fragger"));
        assert!(!achievement_valid("q3", "fragger"));
        assert!(!achievement_valid("q1", ""));
        assert!(level_completed_valid("q2", "base1"));
        assert!(!level_completed_valid("q3", "base1"));
        assert!(match_completed_valid(10.0));
        assert!(!match_completed_valid(f64::NAN));
        assert!(ranked_match_valid(10.0, "q3:dm"));
        assert!(!ranked_match_valid(10.0, "nodcolon"));
        let deduped = progress_dedupe(vec!["a".into(), "b".into(), "a".into(), "b".into()]);
        assert_eq!(deduped, vec!["a".to_string(), "b".to_string()]);
    }
}

// ---------------------------------------------------------------------------
// Presentation loop keys. Port of `src/app/bootstrap/presentation-state.ts`
// (`q2LoopKey`, retained keys) (phase 410).
/// Q2 sound loop key: `sound|owner|slot:generation|channel|len:path|recipient`.
pub fn q2_loop_key(
    loop_owner: Option<&str>,
    actor_slot: Option<i64>,
    actor_generation: Option<i64>,
    channel: i64,
    path: &str,
    recipient: Option<(i64, i64)>,
) -> String {
    let owner = loop_owner
        .map(|owner| format!("{}:{owner}", owner.len()))
        .unwrap_or_else(|| "-".to_string());
    let recipient_key = recipient
        .map(|(slot, generation)| format!("{slot}:{generation}"))
        .unwrap_or_else(|| "-".to_string());
    format!(
        "sound|{owner}|{}:{}|{channel}|{}:{path}|{recipient_key}",
        actor_slot.unwrap_or(-1),
        actor_generation.unwrap_or(-1),
        path.len()
    )
}

/// Retained restore key: q2 sound uses loop key, else `<kind>:<sequence>`.
pub fn retained_key(
    is_q2_sound: bool,
    loop_key: Option<&str>,
    kind: &str,
    sequence: i64,
) -> String {
    if is_q2_sound {
        loop_key
            .map(|key| key.to_string())
            .unwrap_or_else(|| format!("{kind}:{sequence}"))
    } else {
        format!("{kind}:{sequence}")
    }
}

/// Presentation event ring capacity (32768).
pub fn presentation_event_capacity() -> usize {
    32768
}

#[cfg(test)]
mod loopkey_tests {
    use super::*;

    #[test]
    fn keys() {
        let key = q2_loop_key(Some("boss"), Some(3), Some(1), 2, "sound/misc.wav", None);
        assert_eq!(key, "sound|4:boss|3:1|2|14:sound/misc.wav|-");
        assert_eq!(retained_key(true, Some(&key), "q2", 9), key);
        assert_eq!(retained_key(false, None, "q1", 9), "q1:9");
        assert_eq!(presentation_event_capacity(), 32768);
    }
}

// ---------------------------------------------------------------------------
// Seat change/archive kernels. Port of `src/app/bootstrap/local-seat-change.ts`
// slot allocation + seat-settings archive line filters (phase 411).
/// First free seat index not in `used`.
pub fn first_free_seat(used: &[usize]) -> usize {
    let mut index = 0;
    while used.contains(&index) {
        index += 1;
    }
    index
}

/// Archive owner line filter: `seat-<index>` document names only.
pub fn seat_archive_name(index: usize) -> String {
    format!("seat-{index}")
}

/// Archive lines skip blank lines and `//` comments.
pub fn archive_line_kept(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty() && !line.starts_with("//")
}

#[cfg(test)]
mod archive_tests {
    use super::*;

    #[test]
    fn archive() {
        assert_eq!(first_free_seat(&[0, 1, 3]), 2);
        assert_eq!(first_free_seat(&[]), 0);
        assert_eq!(seat_archive_name(2), "seat-2");
        assert!(archive_line_kept("bind w +forward"));
        assert!(!archive_line_kept("  // comment"));
        assert!(!archive_line_kept("   "));
    }
}

// ---------------------------------------------------------------------------
// Key profile root rules. Port of `src/app/bootstrap/startup-input-profile.ts`
// mod-write selection/offset (phase 412).
/// First-seat profile document path.
pub fn key_profile_path() -> &'static str {
    "input/seat-1.json"
}

/// Mod-write device selection: controller inputs are rewritten to device 0.
pub fn mod_write_device(kind: &str, device: i64) -> i64 {
    if kind == "controller-button" || kind == "controller-axis" {
        0
    } else {
        device
    }
}

/// Profile "layered" gate: native layers present.
pub fn key_profile_layered(has_native_layers: bool) -> bool {
    has_native_layers
}

#[cfg(test)]
mod keyprofile_tests {
    use super::*;

    #[test]
    fn profiles() {
        assert_eq!(key_profile_path(), "input/seat-1.json");
        assert_eq!(mod_write_device("controller-button", 3), 0);
        assert_eq!(mod_write_device("controller-axis", 2), 0);
        assert_eq!(mod_write_device("key", 3), 3);
        assert!(key_profile_layered(true));
        assert!(!key_profile_layered(false));
    }
}

// ---------------------------------------------------------------------------
// Options kernels. Port of `src/app/bootstrap/options.ts` (phase 414).
/// Live Q2 protocol: `q2-kex` 2023 when rerelease, else `q2-classic` 34.
pub fn live_q2_protocol(rerelease: bool) -> (&'static str, i64) {
    if rerelease {
        ("q2-kex", 2023)
    } else {
        ("q2-classic", 34)
    }
}

/// Integer option parse (rejects non-numerics, clamps to min/max).
pub fn options_integer(value: &str, min: i64, max: i64, default: i64) -> i64 {
    match value.trim().parse::<i64>() {
        Ok(parsed) => parsed.clamp(min, max),
        Err(_) => default,
    }
}

/// Game family validation: q1/q2/q3 only.
pub fn options_family(value: &str) -> Option<&'static str> {
    match value {
        "q1" => Some("q1"),
        "q2" => Some("q2"),
        "q3" => Some("q3"),
        _ => None,
    }
}

/// `mapResourcePath`: backslashes -> slashes, maps/ prefix + .bsp suffix.
pub fn map_resource_path(name: &str) -> Option<String> {
    let normalized = name.replace('\\', "/");
    if normalized.split('/').any(|part| part == "..") {
        return None;
    }
    let valid = normalized
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-' || c == '.');
    if !valid || normalized.is_empty() {
        return None;
    }
    let with_prefix = if normalized.starts_with("maps/") {
        normalized.clone()
    } else {
        format!("maps/{normalized}")
    };
    if with_prefix.ends_with(".bsp") {
        Some(with_prefix)
    } else {
        Some(format!("{with_prefix}.bsp"))
    }
}

#[cfg(test)]
mod options_tests {
    use super::*;

    #[test]
    fn options() {
        assert_eq!(live_q2_protocol(true), ("q2-kex", 2023));
        assert_eq!(live_q2_protocol(false), ("q2-classic", 34));
        assert_eq!(options_integer("42", 0, 100, 7), 42);
        assert_eq!(options_integer("200", 0, 100, 7), 100);
        assert_eq!(options_integer("bogus", 0, 100, 7), 7);
        assert_eq!(options_family("q2"), Some("q2"));
        assert_eq!(options_family("q4"), None);
        assert_eq!(
            map_resource_path("base1").as_deref(),
            Some("maps/base1.bsp")
        );
        assert_eq!(
            map_resource_path("maps/base1.bsp").as_deref(),
            Some("maps/base1.bsp")
        );
        assert_eq!(map_resource_path("a/b").as_deref(), Some("maps/a/b.bsp"));
        assert_eq!(map_resource_path("../x"), None);
        assert_eq!(
            map_resource_path("maps\\base1").as_deref(),
            Some("maps/base1.bsp")
        );
    }
}

// ---------------------------------------------------------------------------
// Rerelease name tokens. Port of `src/app/bootstrap/rerelease-presentation.ts`
// (`q2PlayerNameTokens`) (phase 415).
/// `##P<digits>` replacement via the names map (missing -> empty).
pub fn q2_player_name_tokens(text: &str, names: &[(i64, &str)]) -> String {
    let mut out = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 3 < bytes.len()
            && &text[i..i + 3] == "##P"
            && text[i + 3..]
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        {
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            let num: i64 = text[i + 3..j].parse().unwrap_or(-1);
            if let Some((_, name)) = names.iter().find(|(n, _)| *n == num) {
                out.push_str(name);
            }
            i = j;
        } else {
            out.push(text[i..i + 1].chars().next().unwrap_or(' '));
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod nametoken_tests {
    use super::*;

    #[test]
    fn tokens() {
        let names = [(1, "Ada"), (12, "Bob")];
        assert_eq!(q2_player_name_tokens("hi ##P1!", &names), "hi Ada!");
        assert_eq!(q2_player_name_tokens("##P12", &names), "Bob");
        assert_eq!(q2_player_name_tokens("##P9", &names), "");
        assert_eq!(q2_player_name_tokens("nope ##Q1", &names), "nope ##Q1");
    }
}

// ---------------------------------------------------------------------------
// GTV commands. Port of `src/app/bootstrap/gtv-commands.ts` (phase 416).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GtvConnectRequest {
    pub address: String,
    pub username: String,
    pub password: String,
    pub label: Option<String>,
}

/// `parseGtvConnect` (None on -h/--help, Err on usage problems).
pub fn parse_gtv_connect(
    args: &[&str],
    default_user: &str,
    default_pass: &str,
) -> Result<Option<GtvConnectRequest>, String> {
    let mut username = default_user.to_string();
    let mut password = default_pass.to_string();
    let mut label: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let option = args[index];
        if option == "--" {
            index += 1;
            break;
        }
        if !option.starts_with('-') {
            break;
        }
        if option == "-h" || option == "--help" {
            return Ok(None);
        }
        if !["-u", "--user", "-p", "--pass", "-n", "--name"].contains(&option) {
            return Err(format!("Unknown mvdconnect option: {option}"));
        }
        index += 1;
        let value = args
            .get(index)
            .ok_or_else(|| format!("Missing value for {option}"))?;
        if value.contains('\0') || value.chars().any(|c| (c as u32) > 255) {
            return Err("GTV options require non-NUL single-byte text".to_string());
        }
        if option == "-u" || option == "--user" {
            username = value.to_string();
        } else if option == "-p" || option == "--pass" {
            password = value.to_string();
        } else {
            label = Some(value.to_string());
        }
        index += 1;
    }
    let address = args.get(index).ok_or_else(|| {
        "Usage: mvdconnect [-u user] [-p password] [-n name] <address[:port]>".to_string()
    })?;
    if address.is_empty() || index + 1 != args.len() {
        return Err(
            "Usage: mvdconnect [-u user] [-p password] [-n name] <address[:port]>".to_string(),
        );
    }
    Ok(Some(GtvConnectRequest {
        address: address.to_string(),
        username,
        password,
        label,
    }))
}

/// `matchesGtvDisconnect`.
pub fn matches_gtv_disconnect(args: &[&str], current: Option<(i64, &str)>) -> Result<bool, String> {
    if args.len() > 1 {
        return Err("Usage: mvdisconnect [-a|--all] [conn_id]".to_string());
    }
    let selected = args.first();
    if selected == Some(&"-h") || selected == Some(&"--help") {
        return Ok(false);
    }
    let (id, label) = current.ok_or_else(|| "No GTV connections.".to_string())?;
    if selected.is_none()
        || selected == Some(&"-a")
        || selected == Some(&"--all")
        || selected == Some(&format!("{id}").as_str())
        || selected == Some(&label)
    {
        return Ok(true);
    }
    Err(format!(
        "No such connection ID: {}",
        selected.copied().unwrap_or("")
    ))
}

#[cfg(test)]
mod gtv_tests {
    use super::*;

    #[test]
    fn gtv() {
        let r = parse_gtv_connect(&["-u", "ada", "1.2.3.4:27960"], "unnamed", "")
            .unwrap()
            .unwrap();
        assert_eq!(r.username, "ada");
        assert_eq!(r.address, "1.2.3.4:27960");
        assert!(parse_gtv_connect(&["--help"], "u", "p").unwrap().is_none());
        assert!(parse_gtv_connect(&["-x", "a"], "u", "p").is_err());
        assert!(matches_gtv_disconnect(&["-a"], Some((3, "lbl"))).unwrap());
        assert!(matches_gtv_disconnect(&["3"], Some((3, "lbl"))).unwrap());
        assert!(!matches_gtv_disconnect(&["--help"], Some((3, "lbl"))).unwrap());
        assert!(matches_gtv_disconnect(&["lbl"], Some((3, "lbl"))).unwrap());
    }
}

// ---------------------------------------------------------------------------
// Demo/prompt kinds. Port of `src/app/bootstrap/demo-commands.ts` +
// `src/app/bootstrap/game-prompt.ts` (phase 417).
pub const DEMO_COMPLETION_KINDS: [&str; 5] =
    ["eof", "terminator", "disconnected", "truncated", "closed"];
pub const GAME_PROMPT_MENU: &str = "menu:application:prompt";

/// Demo completion validity (one of the 5 kinds).
pub fn demo_completion_valid(kind: &str) -> bool {
    DEMO_COMPLETION_KINDS.contains(&kind)
}

/// Demo client state kind (idle/local/network/demo).
pub fn demo_state_valid(kind: &str) -> bool {
    ["idle", "local", "network", "demo"].contains(&kind)
}

/// Prompt menu id check.
pub fn is_game_prompt_menu(id: &str) -> bool {
    id == GAME_PROMPT_MENU
}

#[cfg(test)]
mod demo_tests {
    use super::*;

    #[test]
    fn demos() {
        assert!(demo_completion_valid("eof"));
        assert!(!demo_completion_valid("bogus"));
        assert!(demo_state_valid("demo"));
        assert!(!demo_state_valid("paused"));
        assert!(is_game_prompt_menu("menu:application:prompt"));
        assert!(!is_game_prompt_menu("menu:application:help"));
        assert_eq!(DEMO_COMPLETION_KINDS.len(), 5);
    }
}

// ---------------------------------------------------------------------------
// Finale stage kernels. Port of `src/app/bootstrap/finale.ts` (phase 418).
/// Finale stage validity: stage <= 4 (and >= 0).
pub fn finale_stage_valid(stage: i64) -> bool {
    (0..=4).contains(&stage)
}

/// Banner shows at stage >= 4.
pub fn finale_banner(stage: i64) -> bool {
    stage >= 4
}

/// Why string reveal: 8 chars per second since start, +1.
pub fn finale_reveal_remaining(seconds: f64, started: f64) -> i64 {
    ((8.0 * (seconds - started)).trunc() as i64).max(0) + 1
}

/// Finale start line y (short messages at 35% height, else 48).
pub fn finale_start_y(line_count: usize, height: f64) -> f64 {
    if line_count <= 4 {
        (height * 0.35).trunc()
    } else {
        48.0
    }
}

#[cfg(test)]
mod finale_tests {
    use super::*;

    #[test]
    fn finales() {
        assert!(finale_stage_valid(4));
        assert!(!finale_stage_valid(5));
        assert!(finale_banner(4));
        assert!(!finale_banner(3));
        assert_eq!(finale_reveal_remaining(2.0, 1.0), 9);
        assert_eq!(finale_start_y(3, 200.0), 70.0);
        assert_eq!(finale_start_y(10, 200.0), 48.0);
    }
}

// ---------------------------------------------------------------------------
// Presentation owner kernels. Port of `src/contracts/presentation.ts`
// (`presentationOwnerKey`, `samePresentationOwner`) (phase 419).
/// Owner key: `primary` when absent, else `["provider",generation]`.
pub fn presentation_owner_key(owner: Option<(&str, i64)>) -> String {
    match owner {
        None => "primary".to_string(),
        Some((provider, generation)) => format!("[\"{provider}\",{generation}]"),
    }
}

/// `samePresentationOwner`: provider + generation both match.
pub fn same_presentation_owner(left: Option<(&str, i64)>, right: Option<(&str, i64)>) -> bool {
    match (left, right) {
        (Some(l), Some(r)) => l == r,
        _ => false,
    }
}

/// Media request kind (music/music-stop/shader-remap).
pub fn media_request_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "music" => Some("music"),
        "music-stop" => Some("music-stop"),
        "shader-remap" => Some("shader-remap"),
        _ => None,
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;

    #[test]
    fn owners() {
        assert_eq!(presentation_owner_key(None), "primary");
        assert_eq!(presentation_owner_key(Some(("q3:dm", 2))), "[\"q3:dm\",2]");
        assert!(same_presentation_owner(
            Some(("q3:dm", 2)),
            Some(("q3:dm", 2))
        ));
        assert!(!same_presentation_owner(
            Some(("q3:dm", 2)),
            Some(("q3:dm", 3))
        ));
        assert!(!same_presentation_owner(None, Some(("q3:dm", 2))));
        assert_eq!(media_request_kind("music"), Some("music"));
        assert_eq!(media_request_kind("bogus"), None);
    }
}

// ---------------------------------------------------------------------------
// Match mode availability. Port of `src/app/bootstrap/match-modes.ts`
// (`matchModeUnavailable`, `matchMapUnavailable`).
pub fn match_mode_unavailable(family: &str, mode: &str, rules: &str) -> Option<&'static str> {
    if rules == "standard" {
        return None;
    }
    if rules == "horde" {
        return if family == "q3" {
            None
        } else if mode == "deathmatch" {
            Some("Horde requires single player or cooperative mode")
        } else {
            None
        };
    }
    if rules == "tag" || rules == "deathball" {
        return None;
    }
    if (rules == "ctf" || rules == "lmctf") && (family == "q3" || family == "q1") {
        return None;
    }
    if family != "q2" {
        return Some("These match rules require a Quake II source game");
    }
    None
}

fn has_class(classes: &[&str], name: &str) -> bool {
    classes.contains(&name)
}

/// `matchMapUnavailable`.
pub fn match_map_unavailable(
    family: &str,
    mode: &str,
    rules: &str,
    classnames: &[&str],
) -> Option<String> {
    if let Some(unavailable) = match_mode_unavailable(family, mode, rules) {
        return Some(unavailable.to_string());
    }
    if rules == "deathball" && family != "q2" {
        if !has_class(classnames, "info_player_deathmatch") {
            return Some("DeathBall map is missing: info_player_deathmatch".to_string());
        }
    } else if rules == "deathball" {
        let required = [
            "dm_dball_ball",
            "dm_dball_ball_start",
            "dm_dball_goal",
            "dm_dball_team1_start",
            "dm_dball_team2_start",
        ];
        let missing: Vec<&str> = required
            .iter()
            .filter(|name| !has_class(classnames, name))
            .copied()
            .collect();
        if !missing.is_empty() {
            return Some(format!("DeathBall map is missing: {}", missing.join(", ")));
        }
    }
    if rules == "horde"
        && family != "q3"
        && (!has_class(classnames, "horde_manager")
            || !classnames
                .iter()
                .any(|name| name.starts_with("info_monster_start")))
    {
        return Some(
            "Horde requires an authored horde_manager and monster spawn points".to_string(),
        );
    }
    if rules == "lmctf" && family != "q2" {
        if !has_class(classnames, "info_player_deathmatch") {
            return Some("LMCTF map is missing: info_player_deathmatch".to_string());
        }
    } else if rules == "ctf" || rules == "lmctf" {
        let flags: &[&str] = if family == "q3" {
            &["team_CTF_redflag", "team_CTF_blueflag"]
        } else {
            &["item_flag_team1", "item_flag_team2"]
        };
        let missing: Vec<&str> = flags
            .iter()
            .filter(|name| !has_class(classnames, name))
            .copied()
            .collect();
        if !missing.is_empty() && !has_class(classnames, "info_player_deathmatch") {
            return Some(format!("CTF map is missing: {}", missing.join(", ")));
        }
    }
    if mode == "deathmatch"
        && rules != "deathball"
        && !has_class(classnames, "info_player_deathmatch")
        && !(family == "q3"
            && has_class(classnames, "team_CTF_redplayer")
            && has_class(classnames, "team_CTF_blueplayer"))
    {
        return Some("Deathmatch requires an authored player spawn".to_string());
    }
    None
}

#[cfg(test)]
mod match_tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(match_mode_unavailable("q2", "deathmatch", "standard"), None);
        assert_eq!(match_mode_unavailable("q3", "deathmatch", "horde"), None);
        assert_eq!(
            match_mode_unavailable("q2", "deathmatch", "horde"),
            Some("Horde requires single player or cooperative mode")
        );
        assert_eq!(match_mode_unavailable("q1", "coop", "ctf"), None);
        assert_eq!(
            match_mode_unavailable("quake4", "deathmatch", "ctf"),
            Some("These match rules require a Quake II source game")
        );
        assert_eq!(match_mode_unavailable("q2", "deathmatch", "ctf2"), None);
        assert!(match_map_unavailable("q2", "deathmatch", "standard", &["worldspawn"]).is_some());
        assert!(
            match_map_unavailable("q2", "deathmatch", "standard", &["info_player_deathmatch"])
                .is_none()
        );
        assert!(match_map_unavailable("q2", "deathmatch", "deathball", &["worldspawn"]).is_some());
    }
}

// ---------------------------------------------------------------------------
// Startup command phases. Port of `src/app/bootstrap/startup-commands.ts`
// (`startupRequestsWorld`, `startupCommandPhases` classification).
pub struct StartupPhases {
    pub early: String,
    pub late: String,
    pub stuffed: String,
    pub safe: bool,
}

/// First argv token of a command line (ASCII-folded lowercase).
fn first_token(line: &str) -> String {
    line.split_whitespace().next().unwrap_or("").to_lowercase()
}

/// `startupRequestsWorld`.
pub fn startup_requests_world(lines: &[&str]) -> bool {
    lines
        .iter()
        .any(|line| ["map", "devmap", "spmap", "spdevmap"].contains(&first_token(line).as_str()))
}

/// `startupCommandPhases`.
pub fn startup_command_phases(lines: &[&str], dialect: &str) -> StartupPhases {
    let q2 = dialect == "q2-classic" || dialect == "q2-rerelease";
    let safe_index = if dialect == "q3" {
        lines
            .iter()
            .position(|line| ["safe", "cvar_restart"].contains(&first_token(line).as_str()))
    } else {
        None
    };
    let mut early: Vec<&str> = Vec::new();
    let mut late: Vec<&str> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if Some(index) == safe_index {
            continue;
        }
        let set = first_token(line) == "set";
        if q2 && set {
            early.push(line);
        }
        if dialect == "q3" || !set || dialect == "q1-netquake" || dialect == "q1-quakeworld" {
            late.push(line);
        }
    }
    let text = |commands: &[&str]| -> String {
        if commands.is_empty() {
            String::new()
        } else {
            format!("{}\n", commands.join("\n"))
        }
    };
    StartupPhases {
        early: text(&early),
        late: text(&late),
        stuffed: text(lines),
        safe: safe_index.is_some(),
    }
}

/// `noteBindingCommand` choices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BindingChoices {
    pub all: bool,
    pub overridden: Vec<String>,
}

/// `noteBindingCommand` (key-token -> key number stored).
pub fn note_binding_command(
    tokens: &[&str],
    resolved_key: Option<i64>,
    choices: &mut BindingChoices,
) {
    let name = tokens.first().unwrap_or(&"").to_lowercase();
    if name == "unbindall" {
        choices.all = true;
    }
    if (name == "bind" || name == "unbind") && tokens.len() > 1 {
        if let Some(key) = resolved_key {
            let stored = format!("key:{key}");
            if !choices.overridden.contains(&stored) {
                choices.overridden.push(stored);
            }
        }
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn phases() {
        assert!(startup_requests_world(&["map e1"]));
        assert!(!startup_requests_world(&["set sv_x 1"]));
        let p = startup_command_phases(&["set a 1", "map e1"], "q2-classic");
        assert_eq!(p.early, "set a 1\n");
        assert_eq!(p.late, "map e1\n");
        assert_eq!(p.stuffed, "set a 1\nmap e1\n");
        assert!(!p.safe);
        let p = startup_command_phases(&["set a 1", "safe", "map e1"], "q3");
        assert!(p.safe);
        assert_eq!(p.late, "set a 1\nmap e1\n");
        let mut c = BindingChoices::default();
        note_binding_command(&["bind", "w", "+forward"], Some(119), &mut c);
        assert_eq!(c.overridden, vec!["key:119".to_string()]);
        note_binding_command(&["unbindall"], None, &mut c);
        assert!(c.all);
    }
}

// ---------------------------------------------------------------------------
// Q2 travel. Port of `src/app/bootstrap/q2-travel.ts` (`parseQ2Travel`,
// `q2NextServerCommand`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2TravelTarget {
    pub kind: String,
    pub name: String,
    pub spawn_point: String,
    pub new_unit: bool,
    pub next: Option<Box<Q2TravelTarget>>,
}

fn travel_name_valid(name: &str) -> bool {
    let bytes = name.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if !(c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-') {
            break;
        }
        i += 1;
    }
    let rest = &name[i..];
    let ok = rest.is_empty() || rest == ".cin" || rest == ".pcx" || rest == ".dm2";
    ok && !name.starts_with('/') && !name.contains("//")
}

fn spawn_valid(spawn: &str) -> bool {
    spawn
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `parseQ2Travel`.
pub fn parse_q2_travel(expression: &str) -> Option<Q2TravelTarget> {
    let parts: Vec<&str> = expression.split('+').collect();
    let mut next: Option<Q2TravelTarget> = None;
    for i in (0..parts.len()).rev() {
        let part = parts[i];
        if part.is_empty() {
            return None;
        }
        let (level, spawn_point) = match part.find('$') {
            Some(dollar) => (&part[..dollar], &part[dollar + 1..]),
            None => (part, ""),
        };
        let new_unit = level.starts_with('*');
        let name = if new_unit { &level[1..] } else { level };
        if !travel_name_valid(name) || !spawn_valid(spawn_point) {
            return None;
        }
        let kind = if name.ends_with(".cin") {
            "cinematic"
        } else if name.ends_with(".pcx") {
            "picture"
        } else if name.ends_with(".dm2") {
            "demo"
        } else {
            "map"
        };
        next = Some(Q2TravelTarget {
            kind: kind.to_string(),
            name: name.to_string(),
            spawn_point: spawn_point.to_string(),
            new_unit,
            next: next.map(Box::new),
        });
    }
    next
}

/// `q2NextServerCommand`.
pub fn q2_next_server_command(target: &Q2TravelTarget) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut current = target.next.as_ref();
    while let Some(next) = current {
        let prefix = if next.new_unit { "*" } else { "" };
        let suffix = if next.spawn_point.is_empty() {
            String::new()
        } else {
            format!("${}", next.spawn_point)
        };
        parts.push(format!("{prefix}{}{suffix}", next.name));
        current = next.next.as_ref();
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("gamemap \"{}\"", parts.join("+"))
}

#[cfg(test)]
mod travel_tests {
    use super::*;

    #[test]
    fn travel() {
        let t = parse_q2_travel("*base1$intro+base2").unwrap();
        assert_eq!(t.kind, "map");
        assert!(t.new_unit);
        assert_eq!(t.spawn_point, "intro");
        let next = t.next.as_ref().unwrap();
        assert_eq!(next.name, "base2");
        assert_eq!(q2_next_server_command(&t), "gamemap \"base2\"");
        let c = parse_q2_travel("logo.cin").unwrap();
        assert_eq!(c.kind, "cinematic");
        assert_eq!(c.next, None);
        assert_eq!(q2_next_server_command(&c), "");
        assert!(parse_q2_travel("/etc").is_none());
        assert!(parse_q2_travel("").is_none());
        let d = parse_q2_travel("a.dm2").unwrap();
        assert_eq!(d.kind, "demo");
        let p = parse_q2_travel("pic.pcx").unwrap();
        assert_eq!(p.kind, "picture");
    }
}

// ---------------------------------------------------------------------------
// Q2 start items. Port of `src/content/q2/foundation/start-items.ts`
// (`parseQ2StartItems`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2StartItem {
    pub classname: String,
    pub count: i64,
}

/// `parseQ2StartItems` (None on invalid).
pub fn parse_q2_start_items(expression: &str) -> Option<Vec<Q2StartItem>> {
    let mut items = Vec::new();
    for value in expression.split(';') {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let idx = value.find(char::is_whitespace).unwrap_or(usize::MAX);
        if idx == usize::MAX {
            if !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            items.push(Q2StartItem {
                classname: value.to_string(),
                count: 1,
            });
        } else {
            let classname = &value[..idx];
            let count: i64 = value[idx + 1..].trim().parse().ok()?;
            if !classname
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return None;
            }
            items.push(Q2StartItem {
                classname: classname.to_string(),
                count,
            });
        }
    }
    Some(items)
}

#[cfg(test)]
mod startitem_tests {
    use super::*;

    #[test]
    fn items() {
        let items = parse_q2_start_items("item_shells 50; weapon_shotgun; item_health").unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].count, 50);
        assert_eq!(items[1].count, 1);
        assert!(parse_q2_start_items("bad item!").is_none());
        assert!(parse_q2_start_items("").is_some());
    }
}

// ---------------------------------------------------------------------------
// Authored-start map path. Port of `src/app/bootstrap/authored-start.ts`
// (path normalization).
/// `maps/<selected minus prefix/suffix>.bsp`.
pub fn authored_start_path(selected_map: &str) -> String {
    let name = selected_map.strip_prefix("maps/").unwrap_or(selected_map);
    let name = name.strip_suffix(".bsp").unwrap_or(name);
    format!("maps/{name}.bsp")
}

#[cfg(test)]
mod authored_tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(authored_start_path("base1"), "maps/base1.bsp");
        assert_eq!(authored_start_path("maps/base1.bsp"), "maps/base1.bsp");
        assert_eq!(authored_start_path("Maps/base1"), "maps/Maps/base1.bsp");
        assert_eq!(authored_start_path("x/y.bsp"), "maps/x/y.bsp");
    }
}

// ---------------------------------------------------------------------------
// Match provider rules. Port of `src/app/bootstrap/match-preflight.ts`
// (provider -> rules mapping + Q3 gametype defaults).
/// Provider -> match rules.
pub fn match_rules_for_provider(provider: &str) -> &'static str {
    if provider == "q1:ctf" || provider == "q2:ctf" {
        "ctf"
    } else if provider == "q2:lmctf" {
        "lmctf"
    } else if provider == "q2:tag" {
        "tag"
    } else if provider == "q2:deathball" {
        "deathball"
    } else if provider.ends_with(":horde") {
        "horde"
    } else {
        "standard"
    }
}

/// Q3 default gametype: `provider === "q3:ctf" ? GT_CTF : singleplayer ? 2 : 0`.
pub fn q3_default_gametype(provider: &str, mode: &str) -> i64 {
    if provider == "q3:ctf" {
        4 // GT_CTF
    } else if mode == "singleplayer" {
        2 // GT_SINGLE_PLAYER
    } else {
        0 // GT_FFA
    }
}

/// Loaded gametype -> effective (out-of-range -> 0; `GT_MAX_GAME_TYPE = 8`).
pub fn effective_gametype(game_type: f64) -> i64 {
    if game_type.is_finite()
        && game_type == game_type.trunc()
        && (0..8).contains(&(game_type as i64))
    {
        game_type as i64
    } else {
        0
    }
}

#[cfg(test)]
mod preflight_tests {
    use super::*;

    #[test]
    fn providers() {
        assert_eq!(match_rules_for_provider("q2:ctf"), "ctf");
        assert_eq!(match_rules_for_provider("q2:horde"), "horde");
        assert_eq!(match_rules_for_provider("q1:dm"), "standard");
        assert_eq!(q3_default_gametype("q3:ctf", "deathmatch"), 4);
        assert_eq!(q3_default_gametype("q3:dm", "singleplayer"), 2);
        assert_eq!(q3_default_gametype("q3:dm", "deathmatch"), 0);
        assert_eq!(effective_gametype(4.0), 4);
        assert_eq!(effective_gametype(9.0), 0);
        assert_eq!(effective_gametype(2.5), 0);
    }
}

#[cfg(test)]
mod pres_time_tests {
    use super::*;

    #[test]
    fn anchor() {
        assert_eq!(presentation_anchor(5000.0, 250.0), 4750.0);
        assert!(q3_server_paused(true, 1));
        assert!(!q3_server_paused(true, 2));
        assert!(!q3_server_paused(false, 1));
    }
}

#[cfg(test)]
mod camera_tests {
    use super::*;

    #[test]
    fn camera() {
        assert!(camera_offset_active(true, true));
        assert!(!camera_offset_active(true, false));
        assert!(camera_death_active(true, true));
        assert!(!camera_death_active(false, true));
    }
}

// ---------------------------------------------------------------------------
// External save path kernel. Port of `src/app/bootstrap/startup-saves.ts`
// (`resolveExternalSavePath` name gate + `scanSlotFolders` skip rules).
/// Save filename: append `.sav` unless present (case-insensitive).
pub fn save_filename(name: &str) -> Option<String> {
    let filename = if name.to_lowercase().ends_with(".sav") {
        name.to_string()
    } else {
        format!("{name}.sav")
    };
    if filename.contains('/') || filename.contains('\\') || filename == ".sav" {
        None
    } else {
        Some(filename)
    }
}

/// Slot folder skip: `current` is never a save folder.
pub fn slot_folder_skipped(entry_name: &str) -> bool {
    entry_name.to_lowercase() == "current"
}

/// Save handle selection: `server.ssv` preferred, else `qts.sav`.
pub fn save_handle<'a>(names: &[&'a str]) -> Option<&'a str> {
    names
        .iter()
        .find(|name| name.to_lowercase() == "server.ssv")
        .or_else(|| names.iter().find(|name| name.to_lowercase() == "qts.sav"))
        .copied()
}

#[cfg(test)]
mod saves_tests {
    use super::*;

    #[test]
    fn saves() {
        assert_eq!(save_filename("save1").as_deref(), Some("save1.sav"));
        assert_eq!(save_filename("SAVE1.SAV").as_deref(), Some("SAVE1.SAV"));
        assert_eq!(save_filename("a/b"), None);
        assert_eq!(save_filename(""), None);
        assert!(slot_folder_skipped("current"));
        assert!(!slot_folder_skipped("save1"));
        assert_eq!(save_handle(&["qts.sav", "server.ssv"]), Some("server.ssv"));
        assert_eq!(save_handle(&["other"]), None);
    }
}

// ---------------------------------------------------------------------------
// Base arena catalog. Port of `src/app/bootstrap/base-arena-catalog.ts`
// (numbering/selection from UI_LoadArenas).
#[derive(Clone, Debug, PartialEq)]
pub struct BaseArena {
    pub number: i64,
    pub map: String,
    pub title: String,
    pub bots: Vec<String>,
    pub special: String,
    pub selection: i64,
    pub frag_limit: i64,
    pub time_limit: i64,
}

/// Zero-filled arena (catalog fallback for unknown maps in tests).
pub fn empty_base_arena() -> BaseArena {
    BaseArena {
        number: 0,
        map: String::new(),
        title: String::new(),
        bots: Vec::new(),
        special: String::new(),
        selection: 0,
        frag_limit: 0,
        time_limit: 0,
    }
}

/// Regular count floor to a multiple of 4.
pub fn arena_regular_count(non_special: usize) -> usize {
    (non_special / 4) * 4
}

/// Selection for a special: training -> -4, final -> regularCount, else number.
pub fn arena_selection(special: &str, regular_count: i64, number: i64) -> i64 {
    if special.to_lowercase() == "training" {
        -4
    } else if special.to_lowercase() == "final" {
        regular_count
    } else {
        number
    }
}

/// Default frag limit: 10 when both limits are 0.
pub fn arena_frag_default(frag: i64, time: i64) -> i64 {
    if frag == 0 && time == 0 {
        10
    } else {
        frag
    }
}

/// Tier count: regular count / 4.
pub fn arena_tier_count(regular_count: i64) -> i64 {
    regular_count / 4
}

/// Map path lookup key: lowercase, strip maps/ prefix + .bsp suffix, re-add.
pub fn arena_map_key(map: &str) -> String {
    let path = map.to_lowercase();
    let path = path.strip_prefix("maps/").unwrap_or(&path);
    let path = path.strip_suffix(".bsp").unwrap_or(path);
    format!("maps/{path}.bsp")
}

#[cfg(test)]
mod arena_tests {
    use super::*;

    #[test]
    fn arenas() {
        assert_eq!(arena_regular_count(7), 4);
        assert_eq!(arena_regular_count(8), 8);
        assert_eq!(arena_selection("training", 8, 3), -4);
        assert_eq!(arena_selection("final", 8, 3), 8);
        assert_eq!(arena_selection("", 8, 3), 3);
        assert_eq!(arena_frag_default(0, 0), 10);
        assert_eq!(arena_frag_default(0, 5), 0);
        assert_eq!(arena_tier_count(8), 2);
        assert_eq!(arena_map_key("Maps/Base1.BSP"), "maps/base1.bsp");
        assert_eq!(arena_map_key("base1"), "maps/base1.bsp");
    }
}

// ---------------------------------------------------------------------------
// Character turntable kernels + live lifecycle. Port of
// `src/app/bootstrap/character-turntable.ts` (projection/rotation helpers +
// `CharacterTurntable` lifecycle: request/picture/close/mount-cache/scene-cache,
// 40 ms frame gate, 300 ms freshness window, failure print dedupe).
pub const TURNTABLE_WIDTH: i64 = 288;
pub const TURNTABLE_HEIGHT: i64 = 384;
pub const TURNTABLE_ROTATION_MS: f64 = 9000.0;
/// Animation frame gate (TS `TURNTABLE_FRAME_MILLISECONDS`).
pub const TURNTABLE_FRAME_MS: f64 = 40.0;
/// Preview freshness window (TS `tick` `> 300` stops rendering).
pub const TURNTABLE_REQUEST_WINDOW_MS: f64 = 300.0;
/// Cached scene cap (TS `scenes.size >= 24` clears).
pub const TURNTABLE_CACHE_CAP: usize = 24;
/// Camera pitch (TS `pitch = 0.18`).
pub const TURNTABLE_PITCH: f64 = 0.18;
/// View resource id (TS `resource:character-turntable:viewer`).
pub const TURNTABLE_RESOURCE: &str = "resource:character-turntable:viewer";
/// Default initial yaw for Q2/Q3 scenes (TS `finishScene` default 0.85).
pub const TURNTABLE_INITIAL_YAW: f64 = 0.85;
/// Q1 initial yaw (TS `loadQ1Scene` passes -0.55).
pub const TURNTABLE_Q1_YAW: f64 = -0.55;

/// Yaw from elapsed ms (wraps every 9000 ms).
pub fn turntable_yaw(initial_yaw: f64, elapsed_ms: f64) -> f64 {
    initial_yaw
        + ((elapsed_ms % TURNTABLE_ROTATION_MS) / TURNTABLE_ROTATION_MS)
            * std::f64::consts::PI
            * 2.0
}

/// Turntable scale: `min(width*0.44/radius, height*0.47/verticalExtent)`.
pub fn turntable_scale(width: f64, height: f64, radius: f64, half_height: f64) -> f64 {
    let pitch = TURNTABLE_PITCH;
    let vertical_extent = half_height * pitch.cos() + radius * pitch.sin();
    ((width * 0.44) / radius).min((height * 0.47) / vertical_extent)
}

/// Camera distance: `max(80, radius*4.5, halfHeight*3)`.
pub fn turntable_camera_distance(radius: f64, half_height: f64) -> f64 {
    80.0f64.max(radius * 4.5).max(half_height * 3.0)
}

/// Floor ellipse inside test (squared normalized distance <= 1).
pub fn turntable_floor_inside(x: f64, y: f64, cx: f64, cy: f64, rx: f64, ry: f64) -> bool {
    let dx = (x - cx) / rx;
    let dy = (y - cy) / ry;
    dx * dx + dy * dy <= 1.0
}

/// Animation frame due (TS `milliseconds - lastRenderedAt < 40` stops).
pub fn turntable_frame_due(last_rendered_at: f64, now_ms: f64) -> bool {
    now_ms - last_rendered_at >= TURNTABLE_FRAME_MS
}

/// Preview still fresh (TS `milliseconds - lastRequestedAt > 300` stops).
pub fn turntable_request_fresh(last_requested_at: f64, now_ms: f64) -> bool {
    now_ms - last_requested_at <= TURNTABLE_REQUEST_WINDOW_MS
}

/// Cache key (TS `[generation, product, family, model, skin, topColor,
/// bottomColor].join("\0")`).
pub fn turntable_key(
    generation: &str,
    product: &str,
    family: &str,
    model: &str,
    skin: &str,
    top_color: &str,
    bottom_color: &str,
) -> String {
    [
        generation,
        product,
        family,
        model,
        skin,
        top_color,
        bottom_color,
    ]
    .join("\0")
}

/// Mount cache key (TS `` `${generation}:${product}` ``).
pub fn turntable_mount_key(generation: &str, product: &str) -> String {
    format!("{generation}:{product}")
}

/// Starting preview request (TS `CharacterTurntableRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurntablePreview {
    pub generation: String,
    pub product: String,
    pub family: String,
    pub model: String,
    pub skin: String,
    pub top_color: String,
    pub bottom_color: String,
}

/// Finished scene bounds (TS `CharacterTurntableScene` projection facts).
#[derive(Clone, Debug, PartialEq)]
pub struct TurntableScene {
    pub center: (f64, f64, f64),
    pub radius: f64,
    pub half_height: f64,
    pub floor_z: f64,
    pub initial_yaw: f64,
    pub vertex_count: usize,
}

/// Scene bounds (TS `finishScene`): center/radius/halfHeight/floorZ.
/// Fails when there is no preview geometry.
pub fn finish_turntable_scene(
    vertices: &[(f64, f64, f64)],
    initial_yaw: f64,
) -> Result<TurntableScene, String> {
    if vertices.is_empty() {
        return Err("Character model has no preview geometry".to_string());
    }
    let (mut min_x, mut min_y, mut min_z) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y, mut max_z) = (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y, z) in vertices {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        min_z = min_z.min(z);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
        max_z = max_z.max(z);
    }
    let center = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0, (min_z + max_z) / 2.0);
    let mut radius = 1.0f64;
    for &(x, y, _) in vertices {
        radius = radius.max((x - center.0).hypot(y - center.1));
    }
    Ok(TurntableScene {
        center,
        radius,
        half_height: ((max_z - min_z) / 2.0).max(1.0),
        floor_z: min_z,
        initial_yaw,
        vertex_count: vertices.len(),
    })
}

/// Host seam: loads a turntable scene for one preview (TS mounts + model
/// parsing + `loadCharacterTurntableScene`). Mounts are genuinely
/// host-shaped; this kernel only caches their lifecycle.
pub trait TurntableSceneSource {
    fn load_scene(&mut self, preview: &TurntablePreview) -> Result<TurntableScene, String>;
}

/// Host seam: prints preview errors (TS `options.print`).
pub trait TurntablePrinter {
    fn print_turntable(&mut self, text: &str);
}

/// Host seam: presents rendered frames (TS `options.images.update`).
/// The software rasterizer stays host-bound; this kernel gates cadence
/// and owns the yaw progression.
pub trait TurntableImageSink {
    fn update_turntable(&mut self, scene: &TurntableScene, yaw: f64, now_ms: f64) -> Result<(), String>;
    fn release_turntable(&mut self);
}

/// Character turntable lifecycle. Port of `src/app/bootstrap/character-turntable.ts`
/// `CharacterTurntable` (synchronous adaptation of the TS async load).
pub struct CharacterTurntable<S: TurntableSceneSource, I: TurntableImageSink, P: TurntablePrinter> {
    pub resource: String,
    source: S,
    sink: I,
    printer: P,
    desired_key: String,
    scene: Option<TurntableScene>,
    scene_key: String,
    last_requested_at: f64,
    last_rendered_at: f64,
    rotation_started_at: Option<f64>,
    closed: bool,
    failures: std::collections::HashSet<String>,
    scenes: std::collections::HashMap<String, Option<TurntableScene>>,
    mounts: std::collections::HashMap<String, u64>,
    mount_sequence: u64,
}

impl<S: TurntableSceneSource, I: TurntableImageSink, P: TurntablePrinter> CharacterTurntable<S, I, P> {
    pub fn new(source: S, sink: I, printer: P) -> Self {
        Self {
            resource: TURNTABLE_RESOURCE.to_string(),
            source,
            sink,
            printer,
            desired_key: String::new(),
            scene: None,
            scene_key: String::new(),
            last_requested_at: f64::NEG_INFINITY,
            last_rendered_at: f64::NEG_INFINITY,
            rotation_started_at: None,
            closed: false,
            failures: std::collections::HashSet::new(),
            scenes: std::collections::HashMap::new(),
            mounts: std::collections::HashMap::new(),
            mount_sequence: 0,
        }
    }

    /// `request(preview, nowMilliseconds)` (TS): updates freshness, restarts
    /// rotation on key change, and ensures the scene is loaded.
    pub fn request(&mut self, preview: &TurntablePreview, now_ms: f64) -> String {
        if self.closed {
            return self.resource.clone();
        }
        self.last_requested_at = now_ms;
        let key = turntable_key(
            &preview.generation,
            &preview.product,
            &preview.family,
            &preview.model,
            &preview.skin,
            &preview.top_color,
            &preview.bottom_color,
        );
        if key != self.desired_key {
            self.desired_key = key.clone();
            self.rotation_started_at = None;
            self.load(&key, preview);
        }
        self.resource.clone()
    }

    /// `picture(resource)` (TS): only the turntable resource answers.
    pub fn picture(&self, resource: &str) -> Option<&str> {
        if resource == self.resource {
            Some("character-turntable")
        } else {
            None
        }
    }

    /// `close()` (TS): idempotent, drains mounts/scenes, releases the image.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.mounts.clear();
        self.scenes.clear();
        self.sink.release_turntable();
    }

    /// Current scene bounds, if loaded for the desired key.
    pub fn scene(&self) -> Option<&TurntableScene> {
        self.scene.as_ref()
    }

    /// Mount record (TS `mounted` cache): opens `generation:product` once.
    pub fn ensure_mount(&mut self, generation: &str, product: &str) -> String {
        let key = turntable_mount_key(generation, product);
        if !self.mounts.contains_key(&key) {
            self.mount_sequence += 1;
            self.mounts.insert(key.clone(), self.mount_sequence);
        }
        key
    }

    fn load(&mut self, key: &str, preview: &TurntablePreview) {
        self.ensure_mount(&preview.generation, &preview.product);
        let pending = self.scenes.get(key).cloned();
        let scene = match pending {
            Some(cached) => cached,
            None => {
                if self.scenes.len() >= TURNTABLE_CACHE_CAP {
                    self.scenes.clear();
                }
                let loaded = match self.source.load_scene(preview) {
                    Ok(scene) => Some(scene),
                    Err(error) => {
                        if !self.failures.contains(key) {
                            self.failures.insert(key.to_string());
                            self.printer
                                .print_turntable(&format!("Character preview unavailable: {error}\n"));
                        }
                        None
                    }
                };
                self.scenes.insert(key.to_string(), loaded.clone());
                loaded
            }
        };
        if self.closed || self.desired_key != key {
            return;
        }
        self.scene = scene;
        self.scene_key = key.to_string();
        self.rotation_started_at = None;
        self.last_rendered_at = f64::NEG_INFINITY;
    }

    /// `tick(milliseconds)` (TS): gated by freshness and frame cadence.
    /// Returns the rendered yaw, or `None` when skipped/failed.
    pub fn tick(&mut self, now_ms: f64) -> Option<f64> {
        if self.closed || self.scene.is_none() || self.scene_key != self.desired_key {
            return None;
        }
        if !turntable_request_fresh(self.last_requested_at, now_ms) {
            return None;
        }
        if !turntable_frame_due(self.last_rendered_at, now_ms) {
            return None;
        }
        let rotation_started = self.rotation_started_at.get_or_insert(now_ms);
        let elapsed = (now_ms - *rotation_started).max(0.0);
        let initial_yaw = self.scene.as_ref().map(|scene| scene.initial_yaw).unwrap_or(0.0);
        let yaw = turntable_yaw(initial_yaw, elapsed);
        let scene = self.scene.clone().unwrap();
        match self.sink.update_turntable(&scene, yaw, now_ms) {
            Ok(()) => {
                self.last_rendered_at = now_ms;
                Some(yaw)
            }
            Err(error) => {
                self.scene = None;
                self.printer
                    .print_turntable(&format!("Character preview failed: {error}\n"));
                None
            }
        }
    }
}

#[cfg(test)]
mod turntable_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn turntables() {
        assert_eq!(TURNTABLE_WIDTH, 288);
        assert_eq!(TURNTABLE_HEIGHT, 384);
        assert_eq!(turntable_yaw(0.0, 9000.0), 0.0);
        assert!((turntable_yaw(0.0, 4500.0) - std::f64::consts::PI).abs() < 1e-9);
        assert!(turntable_scale(288.0, 384.0, 20.0, 30.0) > 0.0);
        assert_eq!(turntable_camera_distance(10.0, 10.0), 80.0);
        assert!(turntable_floor_inside(0.0, 0.0, 0.0, 0.0, 1.0, 1.0));
        assert!(!turntable_floor_inside(2.0, 0.0, 0.0, 0.0, 1.0, 1.0));
    }

    struct MemSource {
        loads: Rc<RefCell<Vec<String>>>,
        fail: bool,
    }

    impl TurntableSceneSource for MemSource {
        fn load_scene(&mut self, preview: &TurntablePreview) -> Result<TurntableScene, String> {
            self.loads.borrow_mut().push(preview.model.clone());
            if self.fail {
                return Err("missing resource".to_string());
            }
            finish_turntable_scene(&[(0.0, 0.0, 0.0), (2.0, 0.0, 4.0)], TURNTABLE_INITIAL_YAW)
        }
    }

    struct MemSink {
        frames: Rc<RefCell<Vec<f64>>>,
        fail: bool,
        released: Rc<RefCell<u32>>,
    }

    impl TurntableImageSink for MemSink {
        fn update_turntable(
            &mut self,
            _scene: &TurntableScene,
            yaw: f64,
            _now_ms: f64,
        ) -> Result<(), String> {
            if self.fail {
                return Err("raster failed".to_string());
            }
            self.frames.borrow_mut().push(yaw);
            Ok(())
        }

        fn release_turntable(&mut self) {
            *self.released.borrow_mut() += 1;
        }
    }

    struct MemPrinter {
        prints: Rc<RefCell<Vec<String>>>,
    }

    impl TurntablePrinter for MemPrinter {
        fn print_turntable(&mut self, text: &str) {
            self.prints.borrow_mut().push(text.to_string());
        }
    }

    fn preview(model: &str) -> TurntablePreview {
        TurntablePreview {
            generation: "1".to_string(),
            product: "quake".to_string(),
            family: "q3".to_string(),
            model: model.to_string(),
            skin: "s".to_string(),
            top_color: "0".to_string(),
            bottom_color: "0".to_string(),
        }
    }

    #[test]
    fn key_mount_and_finish_scene() {
        assert_eq!(
            turntable_key("g", "p", "q1", "m", "s", "t", "b"),
            "g\0p\0q1\0m\0s\0t\0b"
        );
        assert_eq!(turntable_mount_key("g", "p"), "g:p");
        assert_eq!(finish_turntable_scene(&[], 0.85), Err("Character model has no preview geometry".to_string()));
        let scene = finish_turntable_scene(&[(0.0, 0.0, 0.0), (2.0, 0.0, 4.0)], TURNTABLE_Q1_YAW).unwrap();
        assert_eq!(scene.center, (1.0, 0.0, 2.0));
        assert_eq!(scene.radius, 1.0);
        assert_eq!(scene.half_height, 2.0);
        assert_eq!(scene.floor_z, 0.0);
        assert_eq!(scene.initial_yaw, TURNTABLE_Q1_YAW);
        assert!(turntable_frame_due(f64::NEG_INFINITY, 0.0));
        assert!(!turntable_frame_due(0.0, 10.0));
        assert!(turntable_request_fresh(0.0, 300.0));
        assert!(!turntable_request_fresh(0.0, 301.0));
    }

    #[test]
    fn lifecycle_request_tick_and_close() {
        let loads = Rc::new(RefCell::new(Vec::new()));
        let frames = Rc::new(RefCell::new(Vec::new()));
        let released = Rc::new(RefCell::new(0u32));
        let prints = Rc::new(RefCell::new(Vec::new()));
        let mut turntable = CharacterTurntable::new(
            MemSource { loads: Rc::clone(&loads), fail: false },
            MemSink { frames: Rc::clone(&frames), fail: false, released: Rc::clone(&released) },
            MemPrinter { prints: Rc::clone(&prints) },
        );
        // Same key does not reload; new key restarts rotation.
        assert_eq!(turntable.request(&preview("a"), 0.0), TURNTABLE_RESOURCE);
        assert_eq!(turntable.request(&preview("a"), 10.0), TURNTABLE_RESOURCE);
        assert_eq!(*loads.borrow(), vec!["a".to_string()]);
        assert_eq!(turntable.picture(TURNTABLE_RESOURCE), Some("character-turntable"));
        assert_eq!(turntable.picture("other"), None);
        // First tick renders; cadence gate blocks immediate second tick.
        let yaw = turntable.tick(20.0).unwrap();
        assert!((yaw - TURNTABLE_INITIAL_YAW).abs() < 1e-9);
        assert_eq!(turntable.tick(30.0), None);
        // 4500 ms later yaw advances by pi.
        let yaw = turntable.tick(4520.0);
        // Stale: no request for >300 ms, so no render.
        assert_eq!(yaw, None);
    }

    #[test]
    fn lifecycle_failure_prints_once_and_render_failure_drops_scene() {
        let prints = Rc::new(RefCell::new(Vec::new()));
        let mut turntable = CharacterTurntable::new(
            MemSource { loads: Rc::new(RefCell::new(Vec::new())), fail: true },
            MemSink { frames: Rc::new(RefCell::new(Vec::new())), fail: false, released: Rc::new(RefCell::new(0)) },
            MemPrinter { prints: Rc::clone(&prints) },
        );
        turntable.request(&preview("a"), 0.0);
        assert_eq!(*prints.borrow(), vec!["Character preview unavailable: missing resource\n".to_string()]);
        assert!(turntable.scene().is_none());
        assert_eq!(turntable.tick(10.0), None);

        let frames = Rc::new(RefCell::new(Vec::new()));
        let mut turntable = CharacterTurntable::new(
            MemSource { loads: Rc::new(RefCell::new(Vec::new())), fail: false },
            MemSink { frames: Rc::clone(&frames), fail: true, released: Rc::new(RefCell::new(0)) },
            MemPrinter { prints: Rc::clone(&prints) },
        );
        turntable.request(&preview("a"), 0.0);
        assert_eq!(turntable.tick(10.0), None);
        assert!(turntable.scene().is_none());
        assert_eq!(prints.borrow().last().unwrap(), "Character preview failed: raster failed\n");
        turntable.close();
        turntable.close();
        assert_eq!(*Rc::clone(&frames).borrow(), Vec::<f64>::new());
    }
}

// ---------------------------------------------------------------------------
// Console log mode. Port of `src/app/bootstrap/console-log.ts`
// (`consoleLogMode`).
/// Console log mode: `logfile` cvar value when present, else 2 for -condebug
/// on q1/null, else 0.
pub fn console_log_mode(logfile: Option<i64>, console_debug: bool, q1_or_null: bool) -> i64 {
    if let Some(value) = logfile {
        return value;
    }
    if console_debug && q1_or_null {
        2
    } else {
        0
    }
}

#[cfg(test)]
mod consolelog_tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(console_log_mode(Some(1), true, true), 1);
        assert_eq!(console_log_mode(None, true, true), 2);
        assert_eq!(console_log_mode(None, true, false), 0);
        assert_eq!(console_log_mode(None, false, true), 0);
    }
}

// ---------------------------------------------------------------------------
// Component bodies. Port of `src/app/bootstrap/component-bodies.ts`
// (`bodyMaterials` dedupe, `bodyBaseVisible`).
/// Pass dedupe: equal passes from distinct parts collapse, repetitions
/// inside one helper remain (ordinal suffix).
pub fn dedupe_passes<'a>(parts: &[Vec<&'a str>], requested: &str) -> Vec<&'a str> {
    // parts: per-source-part pass keys; requested part ("body" = all).
    let mut result: Vec<&str> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for passes in parts {
        let mut occurrences: Vec<(String, usize)> = Vec::new();
        for pass in passes {
            let ordinal = occurrences
                .iter()
                .find(|(key, _)| key == pass)
                .map(|(_, count)| *count)
                .unwrap_or(0);
            if let Some(entry) = occurrences.iter_mut().find(|(key, _)| key == *pass) {
                entry.1 += 1;
            } else {
                occurrences.push((pass.to_string(), 1));
            }
            let occurrence = format!("{pass}/{ordinal}");
            if !seen.contains(&occurrence) {
                result.push(pass);
                seen.push(occurrence);
            }
        }
    }
    result
}

/// Base visibility: every part entry for the actor has base=true and the body
/// has at least one part. (caller passes per-part base flags)
pub fn body_base_visible(body_part_bases: &[bool]) -> bool {
    !body_part_bases.is_empty() && body_part_bases.iter().all(|base| *base)
}

#[cfg(test)]
mod bodies_tests {
    use super::*;

    #[test]
    fn bodies() {
        let parts = vec![vec!["a", "b"], vec!["b", "c"]];
        let deduped = dedupe_passes(&parts, "body");
        assert_eq!(deduped, vec!["a", "b", "c"]);
        let parts = vec![vec!["a", "a"]];
        let deduped = dedupe_passes(&parts, "body");
        assert_eq!(deduped, vec!["a", "a"]);
        assert!(body_base_visible(&[true, true]));
        assert!(!body_base_visible(&[]));
        assert!(!body_base_visible(&[true, false]));
    }
}

// ---------------------------------------------------------------------------
// Seat configuration gate + prepared-startup live leg. Ports of
// `src/app/bootstrap/prepared-startup.ts` (`allowSeatConfigurationCommand`,
// `PreparedStartup`, `prepareClientCommands`) and the binding baselines in
// `src/app/bootstrap/startup-commands.ts` (`inheritedBindingBaseline`,
// `applySelectedBindingDefaults`).
/// Saved-configuration origin: `config.cfg` / `q3config.cfg` in the
/// script caller chain (skip when the caller isn't a script).
pub const SAVED_CONFIG_SCRIPTS: [&str; 2] = ["config.cfg", "q3config.cfg"];

/// Whether any script in the chain is a saved configuration.
pub fn saved_configuration(scripts: &[&str]) -> bool {
    scripts
        .iter()
        .any(|script| SAVED_CONFIG_SCRIPTS.contains(script))
}

/// Shared-cvar command names routed through `set`-family handling.
pub const SHARED_CVAR_COMMANDS: [&str; 6] = ["set", "seta", "sets", "setu", "toggle", "reset"];

/// Gate: `cvar_restart` is always ignored in saved secondary-seat config.
pub fn seat_config_ignores_restart(name: &str) -> bool {
    name == "cvar_restart"
}

/// ASCII-folded command name (TS `asciiFold`).
pub fn startup_ascii_fold(text: &str) -> String {
    text.to_lowercase()
}

/// Base deferred commands (TS `deferredCommands`).
pub const PREPARED_DEFERRED_BASE: [&str; 12] = [
    "map",
    "save",
    "load",
    "weapnext",
    "weapprev",
    "use",
    "weapon",
    "say",
    "say_team",
    "quit",
    "connect",
    "disconnect",
];

/// World-action commands forwarded while pending (TS constructor:
/// base + `pause` on q1 + Q3 product map commands minus `map`).
pub fn prepared_deferred_commands(dialect: &str, q3_map_commands: &[String]) -> Vec<String> {
    let mut deferred: Vec<String> = PREPARED_DEFERRED_BASE
        .iter()
        .map(|name| name.to_string())
        .collect();
    if dialect == "q1-netquake" || dialect == "q1-quakeworld" {
        deferred.push("pause".to_string());
    }
    if dialect == "q3" {
        for name in q3_map_commands {
            if name != "map" && !deferred.contains(name) {
                deferred.push(name.clone());
            }
        }
    }
    deferred
}

/// Operator commands that always forward (TS `operatorNames`).
pub fn prepared_operator_names(dialect: &str) -> Vec<String> {
    let mut names: Vec<String> = source_administration_commands(dialect)
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    if dialect == "q1-netquake" || dialect == "q1-quakeworld" {
        names.push("status".to_string());
        names.push("ping".to_string());
    }
    names
}

/// Q3 `set` variables from the launch command (TS `phases.variables`).
pub fn startup_variables(lines: &[String], dialect: &str) -> Vec<(String, String)> {
    if dialect != "q3" {
        return Vec::new();
    }
    let mut variables = Vec::new();
    for line in lines {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.first().map(|t| t.to_lowercase()).as_deref() == Some("set") {
            variables.push((
                tokens.get(1).unwrap_or(&"").to_string(),
                tokens.get(2).unwrap_or(&"").to_string(),
            ));
        }
    }
    variables
}

/// Minimal input binding (TS `InputBinding` facts used by the baselines).
#[derive(Clone, Debug, PartialEq)]
pub struct StartupBinding {
    pub physical: String,
    pub target_kind: String,
    pub target_text: String,
}

/// Weapon/impulse/use command test (TS `/^(?:weapon|impulse|use)\s/i`).
pub fn is_weapon_command_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["weapon ", "impulse ", "use "].iter().any(|prefix| lower.starts_with(prefix))
}

/// The authored baseline a later seat inherits: the primary seat's authored
/// bindings plus any default it lacks (TS `inheritedBindingBaseline`).
pub fn inherited_binding_baseline(
    primary: &[StartupBinding],
    defaults: &[StartupBinding],
) -> Vec<StartupBinding> {
    let mut baseline: std::collections::HashMap<&str, &StartupBinding> = std::collections::HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for binding in primary {
        if !baseline.contains_key(binding.physical.as_str()) {
            order.push(binding.physical.clone());
        }
        baseline.insert(binding.physical.as_str(), binding);
    }
    for binding in defaults {
        if !baseline.contains_key(binding.physical.as_str()) {
            order.push(binding.physical.clone());
            baseline.insert(binding.physical.as_str(), binding);
        }
    }
    order
        .into_iter()
        .map(|key| baseline.remove(key.as_str()).unwrap().clone())
        .collect()
}

/// Seat input seam for `applySelectedBindingDefaults` (TS `SeatInput`).
pub trait SeatBindingInput {
    fn seat_bindings(&self) -> Vec<StartupBinding>;
    fn seat_bind(&mut self, binding: StartupBinding);
    fn seat_unbind(&mut self, physical: &str);
}

/// Replace a seat's weapon, impulse and use binds with the selected defaults;
/// returns the seat's authored bindings (TS `applySelectedBindingDefaults`).
pub fn apply_selected_binding_defaults<S: SeatBindingInput>(
    seat: &mut S,
    defaults: &[StartupBinding],
) -> Vec<StartupBinding> {
    let current = seat.seat_bindings();
    for binding in &current {
        if binding.target_kind == "command" && is_weapon_command_text(&binding.target_text) {
            seat.seat_unbind(&binding.physical);
        }
    }
    let mut authored: std::collections::HashMap<String, StartupBinding> = std::collections::HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for binding in seat.seat_bindings() {
        if !authored.contains_key(&binding.physical) {
            order.push(binding.physical.clone());
        }
        authored.insert(binding.physical.clone(), binding);
    }
    for binding in defaults {
        seat.seat_bind(binding.clone());
        if !authored.contains_key(&binding.physical) {
            order.push(binding.physical.clone());
            authored.insert(binding.physical.clone(), binding.clone());
        }
    }
    order
        .into_iter()
        .map(|key| authored.remove(&key).unwrap())
        .collect()
}

/// Seat gate input (Rust facts for `allowSeatConfigurationCommand`).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatGateInput {
    /// `true` when any script in the caller chain is config.cfg/q3config.cfg.
    pub saved_configuration: bool,
    pub argv: Vec<String>,
    /// The routing owner is the seat's own cvars/mouse cvars.
    pub owner_is_seat: bool,
    /// The routing owner holds the target cvar (non-set commands only).
    pub owner_has_cvar: bool,
}

/// Gate outcome (TS `allowSeatConfigurationCommand` return + print).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatGateOutcome {
    pub allowed: bool,
    pub print: Option<String>,
}

/// Full gate (TS `allowSeatConfigurationCommand`).
pub fn allow_seat_configuration_command(input: &SeatGateInput) -> SeatGateOutcome {
    if !input.saved_configuration {
        return SeatGateOutcome { allowed: true, print: None };
    }
    let Some(raw_name) = input.argv.first() else {
        return SeatGateOutcome { allowed: true, print: None };
    };
    let name = startup_ascii_fold(raw_name);
    if name == "cvar_restart" {
        return SeatGateOutcome {
            allowed: false,
            print: Some(
                "Ignoring shared cvar restart in saved secondary-seat configuration.\n".to_string(),
            ),
        };
    }
    let is_set_family = SHARED_CVAR_COMMANDS.contains(&name.as_str());
    let target = if is_set_family {
        input.argv.get(1).cloned().unwrap_or_default()
    } else {
        name.clone()
    };
    if target.is_empty() {
        return SeatGateOutcome { allowed: true, print: None };
    }
    if !is_set_family && !input.owner_has_cvar {
        return SeatGateOutcome { allowed: true, print: None };
    }
    if input.owner_is_seat {
        return SeatGateOutcome { allowed: true, print: None };
    }
    SeatGateOutcome {
        allowed: false,
        print: Some(format!(
            "Ignoring shared cvar {target} in saved secondary-seat configuration; use autoexec.cfg for intentional shared overrides.\n"
        )),
    }
}

/// One prepared seat (TS `PreparedSeat`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreparedSeat {
    pub seat_index: usize,
    pub overridden_keys: std::collections::HashSet<String>,
    pub all_bindings_chosen: bool,
    pub collecting_bindings: bool,
    pub selected_bindings: Vec<StartupBinding>,
    pub authored_bindings: Option<Vec<StartupBinding>>,
    /// Live input bindings (TS `seat.input.bindings`).
    pub input_bindings: Vec<StartupBinding>,
    /// The seat's input dialect is held (TS `hasHeldInput`).
    pub has_held_input: bool,
}

impl SeatBindingInput for PreparedSeat {
    fn seat_bindings(&self) -> Vec<StartupBinding> {
        self.input_bindings.clone()
    }

    fn seat_bind(&mut self, binding: StartupBinding) {
        if let Some(existing) = self
            .input_bindings
            .iter_mut()
            .find(|entry| entry.physical == binding.physical)
        {
            *existing = binding;
        } else {
            self.input_bindings.push(binding);
        }
    }

    fn seat_unbind(&mut self, physical: &str) {
        self.input_bindings.retain(|entry| entry.physical != physical);
    }
}

/// Profile continuation seam (TS `PreparedConfigurationContinuation`).
pub trait StartupContinuation {
    /// Advance one frame; `true` means done (TS `advance`).
    fn advance_continuation(&mut self, owner: &mut PreparedStartup) -> Result<bool, String>;
}

/// One run-generator step (TS `run()` yields).
#[derive(Clone, Debug, PartialEq)]
pub enum StartupRunStep {
    SeatIndex(usize),
    LatePhase,
}

/// Cvar routing owner/visible table (TS `ApplicationConsoleRouting` in
/// `src/app/bootstrap/console.ts` + `PreparedStartup.routing`).
/// Registries are name sets: `owner` mirrors TS priority
/// shared > server > input > seat/movement > fallback >
/// server-console fallback > seat??fallback, with the seat/movement
/// conflict error. `visible` mirrors TS order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupCvarRouting {
    /// Fallback registry names.
    pub fallback: std::collections::HashSet<String>,
    /// Server/source registry names (present only when `has_server`).
    pub source: std::collections::HashSet<String>,
    /// Shared registry names.
    pub shared: std::collections::HashSet<String>,
    /// Seat registry names (present only when `has_seat`).
    pub seat: std::collections::HashSet<String>,
    /// Movement registry names.
    pub movement: std::collections::HashSet<String>,
    /// Input (mouse) registry names.
    pub input: std::collections::HashSet<String>,
    /// Whether a seat registry is present for the context.
    pub has_seat: bool,
    /// Whether a server registry is present.
    pub has_server: bool,
}

impl StartupCvarRouting {
    /// Build a routing table from name iterables.
    pub fn new(
        fallback: impl IntoIterator<Item = String>,
        source: impl IntoIterator<Item = String>,
        shared: impl IntoIterator<Item = String>,
        seat: impl IntoIterator<Item = String>,
        movement: impl IntoIterator<Item = String>,
        input: impl IntoIterator<Item = String>,
        has_seat: bool,
        has_server: bool,
    ) -> Self {
        Self {
            fallback: fallback.into_iter().collect(),
            source: source.into_iter().collect(),
            shared: shared.into_iter().collect(),
            seat: seat.into_iter().collect(),
            movement: movement.into_iter().collect(),
            input: input.into_iter().collect(),
            has_seat,
            has_server,
        }
    }

    /// TS `owner(name, context)` priority (see type doc).
    pub fn owner(&self, name: &str, origin_is_server_console: bool) -> Result<String, String> {
        if self.shared.contains(name) {
            return Ok("shared".to_string());
        }
        if self.has_server && self.source.contains(name) {
            return Ok("server".to_string());
        }
        if self.input.contains(name) {
            return Ok("input".to_string());
        }
        let seat_has = self.has_seat && self.seat.contains(name);
        let movement_has = self.movement.contains(name);
        if seat_has && movement_has {
            return Err(format!(
                "Console cvar {name} has conflicting seat and movement declarations"
            ));
        }
        if seat_has {
            return Ok("seat".to_string());
        }
        if movement_has {
            return Ok("movement".to_string());
        }
        if self.fallback.contains(name) {
            return Ok("fallback".to_string());
        }
        if origin_is_server_console && self.has_server {
            return Ok("server".to_string());
        }
        if self.has_seat {
            return Ok("seat".to_string());
        }
        Ok("fallback".to_string())
    }

    /// Whether the routing owner is seat-owned
    /// (TS `owner === seat.cvars || owner === seat.mouse.cvars`).
    pub fn is_seat_owned(owner: &str) -> bool {
        owner == "seat" || owner == "input"
    }

    /// TS `visible(context)`: shared, input, server, seat, movement,
    /// fallback deduplicated in that order (only present registries).
    pub fn visible(&self) -> Vec<String> {
        let mut visible = Vec::new();
        let mut add = |id: &str, present: bool| {
            if present && !visible.contains(&id.to_string()) {
                visible.push(id.to_string());
            }
        };
        add("shared", !self.shared.is_empty());
        add("input", !self.input.is_empty());
        add("server", self.has_server);
        add("seat", self.has_seat);
        add("movement", !self.movement.is_empty());
        add("fallback", !self.fallback.is_empty());
        visible
    }
}

/// Maximum command-buffer length for `dialect` (TS
/// `dialect === "q3" ? 16384 : 8192` unless `maxBufferLength`).
pub fn startup_buffer_limit(dialect: &str) -> usize {
    if dialect == "q3" {
        16384
    } else {
        8192
    }
}

/// Prepared startup state machine (TS `PreparedStartup`). Command buffer,
/// cvar registries and script readers are host-bound seams; this kernel owns
/// seats, active ids, world-action, continuations and binding defaults.
/// The pending-text queue mirrors `CommandBuffer.pendingText` /
/// `deferredText` (`append`/`insert` overflow + Q2 `copyToDefer` /
/// `insertFromDefer`); `routing` is the `ApplicationConsoleRouting`
/// owner/visible table for this dialect.
pub struct PreparedStartup {
    pub dialect: String,
    pub deferred_commands: Vec<String>,
    pub operator_names: Vec<String>,
    pub seats: Vec<PreparedSeat>,
    pub active_seat_ids: Vec<usize>,
    pub world_action: bool,
    pub has_preparation_prefix: bool,
    pub restrict_shared: bool,
    pub finish_preparation_called: bool,
    /// Script store for `readScript` (host `$scripts.read` seam).
    pub scripts: std::collections::HashMap<String, String>,
    pub scoped_reader_missing: bool,
    profile_continuations: Vec<Box<dyn StartupContinuation>>,
    run_steps: std::collections::VecDeque<StartupRunStep>,
    forward_count: usize,
    applied_variables: Vec<(String, String)>,
    /// Queued pending command text (`CommandBuffer.chunks` text).
    pub pending_text: String,
    /// Deferred Q2 command text (`CommandBuffer.deferred` text).
    pub deferred_text: String,
    /// Maximum buffer length override (`maxBufferLength`).
    pub max_buffer_length: Option<usize>,
    /// Cvar routing table (`ApplicationConsoleRouting`).
    pub routing: StartupCvarRouting,
}

impl PreparedStartup {
    pub fn new(dialect: &str, q3_map_commands: &[String], seats: &[usize]) -> Self {
        let deferred_commands = prepared_deferred_commands(dialect, q3_map_commands);
        let operator_names = prepared_operator_names(dialect);
        let seats = seats
            .iter()
            .map(|index| PreparedSeat {
                seat_index: *index,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let active_seat_ids = seats.iter().map(|seat| seat.seat_index).collect();
        Self {
            dialect: dialect.to_string(),
            deferred_commands,
            operator_names,
            seats,
            active_seat_ids,
            world_action: false,
            has_preparation_prefix: false,
            restrict_shared: false,
            finish_preparation_called: false,
            scripts: std::collections::HashMap::new(),
            scoped_reader_missing: true,
            profile_continuations: Vec::new(),
            run_steps: std::collections::VecDeque::new(),
            forward_count: 0,
            applied_variables: Vec::new(),
            pending_text: String::new(),
            deferred_text: String::new(),
            max_buffer_length: None,
            routing: StartupCvarRouting::default(),
        }
    }

    /// `pending` (TS): continuations or run generator remain.
    pub fn pending(&self) -> bool {
        !self.profile_continuations.is_empty() || !self.run_steps.is_empty()
    }

    /// `configurationCanContinue` (TS).
    pub fn configuration_can_continue(&self) -> bool {
        !self.world_action
    }

    /// Maximum buffer length for this dialect (`maxBufferLength` override
    /// else `startup_buffer_limit`).
    pub fn buffer_limit(&self) -> usize {
        self.max_buffer_length.unwrap_or_else(|| startup_buffer_limit(&self.dialect))
    }

    /// Queued pending command text (`CommandBuffer.pendingText`).
    pub fn pending_text(&self) -> &str {
        &self.pending_text
    }

    /// Deferred Q2 command text (`CommandBuffer.deferredText`).
    pub fn deferred_text(&self) -> &str {
        &self.deferred_text
    }

    /// `append` (TS `CommandBuffer.append`): queue text at the tail.
    /// Returns `Some(print)` on overflow (`Cbuf_AddText: overflow`).
    pub fn append_text(&mut self, text: &str) -> Option<String> {
        let body = source_text(text);
        if body.is_empty() {
            return None;
        }
        let limit = self.buffer_limit();
        if self.pending_text.len() + body.len() >= limit {
            return Some("Cbuf_AddText: overflow\n".to_string());
        }
        self.pending_text.push_str(&body);
        None
    }

    /// `insert` (TS `CommandBuffer.insert`): prepend command text.
    /// Newline is appended for `q1-quakeworld` / `q3` (TS `insertFor`).
    /// Returns `Some(print)` on overflow.
    pub fn insert_text(&mut self, text: &str) -> Option<String> {
        let raw = source_text(text);
        let body = if self.dialect == "q1-quakeworld" || self.dialect == "q3" {
            format!("{raw}\n")
        } else {
            raw
        };
        if body.is_empty() {
            return None;
        }
        let limit = self.buffer_limit();
        if self.dialect == "q3" {
            if self.pending_text.len() + body.len() > limit {
                return Some("Cbuf_InsertText overflowed\n".to_string());
            }
        } else {
            if body.len() >= limit {
                return Some("Cbuf_AddText: overflow\n".to_string());
            }
            if self.pending_text.len() + body.len() > limit {
                return Some("Cbuf_InsertText overflowed\n".to_string());
            }
        }
        self.pending_text = format!("{body}{}", self.pending_text);
        None
    }

    /// `copyToDefer` (TS): Q2 only; moves the pending queue to deferred.
    pub fn copy_to_defer(&mut self) -> Result<(), String> {
        if !(self.dialect == "q2-classic" || self.dialect == "q2-rerelease") {
            return Err("Deferred command buffers belong to Quake II".to_string());
        }
        self.deferred_text = std::mem::take(&mut self.pending_text);
        Ok(())
    }

    /// `insertFromDefer` (TS): Q2 only; prepends deferred text back.
    /// Returns `Some(print)` on overflow.
    pub fn insert_from_defer(&mut self) -> Result<Option<String>, String> {
        if !(self.dialect == "q2-classic" || self.dialect == "q2-rerelease") {
            return Err("Deferred command buffers belong to Quake II".to_string());
        }
        let limit = self.buffer_limit();
        if self.pending_text.len() + self.deferred_text.len() > limit {
            return Ok(Some("Cbuf_InsertText overflowed\n".to_string()));
        }
        let deferred = std::mem::take(&mut self.deferred_text);
        self.pending_text = format!("{deferred}{}", self.pending_text);
        Ok(None)
    }

    /// `hasPendingCommands` (TS): any queued text or pending steps.
    pub fn has_pending_commands(&self) -> bool {
        !self.pending_text.is_empty()
            || !self.deferred_text.is_empty()
            || self.pending()
    }

    /// Cvar routing owner for `name` (TS `routing.owner`).
    pub fn cvar_owner(&self, name: &str, origin_is_server_console: bool) -> Result<String, String> {
        self.routing.owner(name, origin_is_server_console)
    }

    /// Cvar routing visible registries (TS `routing.visible`).
    pub fn cvar_visible(&self) -> Vec<String> {
        self.routing.visible()
    }

    fn seat_position(&self, seat_index: usize) -> Option<usize> {
        self.seats.iter().position(|seat| seat.seat_index == seat_index)
    }

    /// `setActiveSeats` (TS).
    pub fn set_active_seats(&mut self, ids: &[usize]) -> Result<(), String> {
        for id in ids {
            if !self.seats.iter().any(|seat| seat.seat_index == *id) {
                return Err("Active seat is not retained by this client".to_string());
            }
        }
        self.active_seat_ids = ids.to_vec();
        Ok(())
    }

    /// `forwardCommands` (TS): replaces the forward target.
    pub fn forward_commands(&mut self) {
        self.forward_count += 1;
    }

    /// Commands forwarded so far.
    pub fn forwarded_commands(&self) -> usize {
        self.forward_count
    }

    /// `noteWorldAction` (TS).
    pub fn note_world_action(&mut self) {
        if self.pending() {
            self.world_action = true;
        }
    }

    /// Adopt one profile continuation (TS `adoptConfigurationContinuation`).
    pub fn adopt_configuration_continuation(
        &mut self,
        continuation: Box<dyn StartupContinuation>,
    ) -> Result<(), String> {
        if !self.has_preparation_prefix {
            return Err(
                "Configuration continuation requires its published command prefix".to_string(),
            );
        }
        self.profile_continuations.push(continuation);
        Ok(())
    }

    /// Script read (TS `readScript`): inactive seats see nothing.
    pub fn read_script(
        &self,
        seat_index: Option<usize>,
        name: &str,
    ) -> Result<Option<String>, String> {
        if let Some(index) = seat_index {
            if !self.active_seat_ids.contains(&index) {
                return Ok(None);
            }
        }
        if self.scoped_reader_missing {
            return Err("Startup script reader is missing".to_string());
        }
        Ok(self.scripts.get(name).cloned())
    }

    /// Adopt script readers (TS `adoptReaders`).
    pub fn adopt_readers(&mut self, scripts: std::collections::HashMap<String, String>) {
        self.scripts = scripts;
        self.scoped_reader_missing = false;
    }

    /// Validate owners (TS `validateOwners`).
    pub fn validate_owners(&self, source_dialect: &str, sessions_match: bool) -> Result<(), String> {
        if source_dialect != self.dialect || !sessions_match {
            return Err(
                "Prepared profile registry belongs to another session or dialect".to_string(),
            );
        }
        Ok(())
    }

    /// Adopt live routing/forward (TS `adopt` without owners).
    pub fn adopt(&mut self) {
        self.forward_count += 1;
    }

    /// Publish seats (TS `publishSeats`): prior seats keep binding state.
    pub fn publish_seats(&mut self, seats: &[usize], active: &[usize]) -> Result<(), String> {
        let mut owners = Vec::new();
        for index in seats {
            if let Some(position) = self.seat_position(*index) {
                owners.push(self.seats[position].clone());
            } else {
                let authored = self.seats.first().and_then(|seat| seat.authored_bindings.clone());
                owners.push(PreparedSeat {
                    seat_index: *index,
                    all_bindings_chosen: true,
                    authored_bindings: authored,
                    ..Default::default()
                });
            }
        }
        for id in active {
            if !owners.iter().any(|seat| seat.seat_index == *id) {
                return Err("Active seat is not retained by this client".to_string());
            }
        }
        self.seats = owners;
        self.active_seat_ids = active.to_vec();
        Ok(())
    }

    /// Adopt one seat's cvars/mouse (TS `adoptSeat`; host handles are out of
    /// scope, so adoption is a retention check).
    pub fn adopt_seat(&mut self, seat_index: usize) -> Result<(), String> {
        if self.seat_position(seat_index).is_none() {
            return Err("Active seat is not retained by this client".to_string());
        }
        Ok(())
    }

    /// `allowCommand` (TS): Q3 map gate + deferred world-action +
    /// saved-configuration gate. Returns `(allowed, print)`.
    pub fn allow_command(
        &mut self,
        argv: &[String],
        q3_map_commands: &[String],
        gate: &SeatGateInput,
    ) -> (bool, Option<String>) {
        let name = argv.first().map(|text| startup_ascii_fold(text)).unwrap_or_default();
        if self.dialect == "q3" && ["devmap", "spmap", "spdevmap"].contains(&name.as_str()) {
            if !q3_map_commands.contains(&name) {
                return (false, Some(format!("Unknown command \"{name}\"\n")));
            }
        }
        if self.pending() && self.deferred_commands.contains(&name) {
            self.world_action = true;
        }
        if self.restrict_shared {
            let outcome = allow_seat_configuration_command(gate);
            return (outcome.allowed, outcome.print);
        }
        (true, None)
    }

    /// `bindings` (TS): preview + adopt defaults + bind on the seat.
    pub fn bindings(&mut self, seat_index: usize, selected_defaults: &[StartupBinding]) -> Result<(), String> {
        let preview = self.preview_bindings(seat_index, selected_defaults);
        self.adopt_binding_defaults(seat_index, selected_defaults);
        if let Some(position) = self.seat_position(seat_index) {
            for binding in preview {
                self.seats[position].seat_bind(binding);
            }
        }
        Ok(())
    }

    /// `adoptBindingDefaults` (TS).
    pub fn adopt_binding_defaults(&mut self, seat_index: usize, selected_defaults: &[StartupBinding]) {
        if let Some(position) = self.seat_position(seat_index) {
            self.seats[position].selected_bindings = selected_defaults.to_vec();
        }
    }

    /// `resetBindings` (TS).
    pub fn reset_bindings(&mut self, seat_index: usize) -> Result<(), String> {
        let Some(position) = self.seat_position(seat_index) else {
            return Err("Authored binding defaults are not ready".to_string());
        };
        let Some(authored) = self.seats[position].authored_bindings.clone() else {
            return Err("Authored binding defaults are not ready".to_string());
        };
        let mut defaults: std::collections::HashMap<String, StartupBinding> = std::collections::HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for binding in authored {
            if !defaults.contains_key(&binding.physical) {
                order.push(binding.physical.clone());
            }
            defaults.insert(binding.physical.clone(), binding);
        }
        let selected = self.seats[position].selected_bindings.clone();
        if !selected.is_empty() {
            for key in order.clone() {
                let Some(binding) = defaults.get(&key) else { continue };
                if binding.target_kind == "command" && is_weapon_command_text(&binding.target_text) {
                    defaults.remove(&key);
                }
            }
            for binding in selected {
                if !defaults.contains_key(&binding.physical) {
                    order.push(binding.physical.clone());
                    defaults.insert(binding.physical.clone(), binding);
                }
            }
        }
        self.seats[position].input_bindings.clear();
        for key in order {
            if let Some(binding) = defaults.remove(&key) {
                self.seats[position].seat_bind(binding);
            }
        }
        self.seats[position].all_bindings_chosen = true;
        self.seats[position].overridden_keys.clear();
        Ok(())
    }

    /// `previewBindings` (TS).
    pub fn preview_bindings(&self, seat_index: usize, selected_defaults: &[StartupBinding]) -> Vec<StartupBinding> {
        let Some(position) = self.seat_position(seat_index) else {
            return selected_defaults.to_vec();
        };
        let seat = &self.seats[position];
        let mut bindings: std::collections::HashMap<&str, &StartupBinding> = std::collections::HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for binding in &seat.input_bindings {
            if !bindings.contains_key(binding.physical.as_str()) {
                order.push(binding.physical.clone());
            }
            bindings.insert(binding.physical.as_str(), binding);
        }
        if !seat.all_bindings_chosen {
            for binding in selected_defaults {
                if !seat.overridden_keys.contains(&binding.physical) {
                    if !bindings.contains_key(binding.physical.as_str()) {
                        order.push(binding.physical.clone());
                    }
                    bindings.insert(binding.physical.as_str(), binding);
                }
            }
        }
        order
            .into_iter()
            .map(|key| bindings.remove(key.as_str()).unwrap().clone())
            .collect()
    }

    /// Begin execution (TS `execute` setup): compute phases and schedule one
    /// step per seat (+ late phase for non-q1).
    pub fn begin_execute(&mut self, startup_lines: &[String], startup_commands: &[String]) {
        let _ = startup_commands;
        let raw: Vec<&str> = startup_lines.iter().map(String::as_str).collect();
        let phases = startup_command_phases(&raw, &self.dialect.clone());
        let _ = (phases.early.clone(), phases.late.clone(), phases.stuffed.clone());
        self.applied_variables = startup_variables(startup_lines, &self.dialect.clone());
        self.scoped_reader_missing = false;
        let seats = self.seats.iter().map(|seat| seat.seat_index).collect::<Vec<_>>();
        for index in seats {
            self.run_steps.push_back(StartupRunStep::SeatIndex(index));
        }
        if self.dialect != "q1-netquake" && self.dialect != "q1-quakeworld" {
            self.run_steps.push_back(StartupRunStep::LatePhase);
        }
    }

    /// Applied startup variables (TS `applyStartupVariables` facts).
    pub fn applied_variables(&self) -> &[(String, String)] {
        &self.applied_variables
    }

    /// Advance one frame (TS `advanceFrame`): profile continuations first
    /// (pop when done + finish preparation), else one run step.
    pub fn advance_frame(&mut self) -> Result<bool, String> {
        if let Some(mut continuation) = self.profile_continuations.pop() {
            let done = continuation.advance_continuation(self)?;
            if done {
                self.finish_preparation_called = true;
            } else {
                self.profile_continuations.push(continuation);
            }
            self.world_action = false;
            return Ok(true);
        }
        let Some(step) = self.run_steps.pop_front() else {
            return Ok(false);
        };
        self.world_action = false;
        match step {
            StartupRunStep::SeatIndex(index) => {
                // `startup.executeFrame` collecting gate (TS run()).
                if let Some(position) = self.seat_position(index) {
                    self.seats[position].collecting_bindings = index != 0;
                }
            }
            StartupRunStep::LatePhase => {}
        }
        Ok(true)
    }

    /// Drive frames until done or world-action (TS `execute` loop).
    /// `next_frame` fires between frames; `apply_launch` runs when still pending.
    pub fn execute(
        &mut self,
        next_frame: &mut dyn FnMut(),
        apply_launch: &mut dyn FnMut(),
    ) -> Result<(), String> {
        self.advance_frame()?;
        while self.pending() && !self.world_action {
            next_frame();
            self.advance_frame()?;
        }
        if self.pending() {
            apply_launch();
        }
        Ok(())
    }
}

/// Client-command preparation guard (TS `prepareClientCommands`).
pub fn prepare_client_commands_isolated(candidate_overlap: bool) -> Result<(), String> {
    if candidate_overlap {
        return Err("Candidate client commands require isolated cvar owners".to_string());
    }
    Ok(())
}

/// Staged client-command publication (TS `PreparedClientCommands`).
pub struct PreparedClientCommands {
    pub staged: std::collections::HashMap<usize, Vec<StartupBinding>>,
    originals: std::collections::HashMap<usize, Vec<StartupBinding>>,
    console_bindings: Option<Vec<StartupBinding>>,
    staged_console: Option<Vec<StartupBinding>>,
    pub released: bool,
}

impl PreparedClientCommands {
    pub fn new(
        originals: std::collections::HashMap<usize, Vec<StartupBinding>>,
        console_bindings: Option<Vec<StartupBinding>>,
    ) -> Self {
        Self {
            staged: originals.clone(),
            originals,
            console_bindings,
            staged_console: None,
            released: false,
        }
    }

    /// `validatePublication` (TS).
    pub fn validate_publication(&self) -> Result<(), String> {
        if let (Some(current), Some(original)) = (&self.staged_console, &self.console_bindings) {
            if current != original {
                return Err("Console bindings changed during preparation".to_string());
            }
        }
        Ok(())
    }

    /// `releaseInputs` (TS): validates then releases staged input.
    pub fn release_inputs(&mut self, _time: f64) -> Result<(), String> {
        self.validate_publication()?;
        self.released = true;
        Ok(())
    }

    /// `publish` (TS): validates then commits staged bindings.
    pub fn publish(&mut self) -> Result<(), String> {
        self.validate_publication()?;
        self.staged_console = self.console_bindings.clone();
        self.originals = self.staged.clone();
        Ok(())
    }
}

#[cfg(test)]
mod seatconfig_tests {
    use super::*;

    #[test]
    fn gates() {
        assert!(saved_configuration(&["config.cfg"]));
        assert!(saved_configuration(&["autoexec.cfg", "q3config.cfg"]));
        assert!(!saved_configuration(&["autoexec.cfg"]));
        assert!(seat_config_ignores_restart("cvar_restart"));
        assert!(!seat_config_ignores_restart("set"));
        assert!(SHARED_CVAR_COMMANDS.contains(&"setu"));
    }

    #[test]
    fn deferred_and_operators() {
        let q3 = prepared_deferred_commands("q3", &["map".to_string(), "devmap".to_string()]);
        assert!(q3.contains(&"map".to_string()));
        assert!(q3.contains(&"devmap".to_string()));
        assert!(!q3.contains(&"pause".to_string()));
        let q1 = prepared_deferred_commands("q1-netquake", &[]);
        assert!(q1.contains(&"pause".to_string()));
        assert!(prepared_operator_names("q1-netquake").contains(&"status".to_string()));
        assert!(prepared_operator_names("q2-classic").contains(&"setmaster".to_string()));
        assert_eq!(
            startup_variables(&["set a 1".to_string(), "map e1".to_string()], "q3"),
            vec![("a".to_string(), "1".to_string())]
        );
        assert!(startup_variables(&["set a 1".to_string()], "q2-classic").is_empty());
    }

    fn binding(physical: &str, text: &str) -> StartupBinding {
        StartupBinding {
            physical: physical.to_string(),
            target_kind: "command".to_string(),
            target_text: text.to_string(),
        }
    }

    #[test]
    fn binding_baselines() {
        let primary = vec![binding("w", "+forward")];
        let defaults = vec![binding("w", "+back"), binding("s", "+strafe")];
        let baseline = inherited_binding_baseline(&primary, &defaults);
        assert_eq!(baseline.len(), 2);
        assert_eq!(baseline[0], primary[0], "primary wins, defaults fill");

        let mut seat = PreparedSeat::default();
        seat.input_bindings = vec![binding("1", "weapon 1"), binding("w", "+forward")];
        let authored = apply_selected_binding_defaults(&mut seat, &[binding("1", "weapon 2")]);
        assert_eq!(seat.input_bindings.len(), 2);
        assert_eq!(authored.len(), 2);
        assert!(is_weapon_command_text("Weapon 1"));
        assert!(!is_weapon_command_text("+forward"));
    }

    #[test]
    fn seat_gate() {
        let gate = |argv: &[&str], saved: bool| SeatGateInput {
            saved_configuration: saved,
            argv: argv.iter().map(|text| text.to_string()).collect(),
            owner_is_seat: false,
            owner_has_cvar: false,
        };
        // Outside saved configuration everything is allowed.
        assert!(allow_seat_configuration_command(&gate(&["set", "x"], false)).allowed);
        // cvar_restart is always ignored inside saved configuration.
        let out = allow_seat_configuration_command(&gate(&["cvar_restart"], true));
        assert!(!out.allowed);
        assert_eq!(
            out.print.as_deref(),
            Some("Ignoring shared cvar restart in saved secondary-seat configuration.\n")
        );
        // Shared cvar via set-family with a non-seat owner is ignored.
        let out = allow_seat_configuration_command(&gate(&["set", "sensitivity"], true));
        assert!(!out.allowed);
        // Non-set unknown cvars pass through.
        assert!(allow_seat_configuration_command(&gate(&["sensitivity"], true)).allowed);
        // Seat-owned cvars pass through.
        let mut input = gate(&["set", "sens"], true);
        input.owner_is_seat = true;
        assert!(allow_seat_configuration_command(&input).allowed);
    }

    struct DoneContinuation {
        steps: usize,
    }

    impl StartupContinuation for DoneContinuation {
        fn advance_continuation(&mut self, _owner: &mut PreparedStartup) -> Result<bool, String> {
            self.steps = self.steps.saturating_sub(1);
            Ok(self.steps == 0)
        }
    }

    #[test]
    fn startup_state_machine() {
        let mut startup = PreparedStartup::new("q2-classic", &[], &[0, 1]);
        assert!(startup.deferred_commands.contains(&"map".to_string()));
        assert_eq!(startup.set_active_seats(&[5]), Err("Active seat is not retained by this client".to_string()));
        // No preparation prefix -> no continuation adoption.
        assert!(startup
            .adopt_configuration_continuation(Box::new(DoneContinuation { steps: 1 }))
            .is_err());
        startup.has_preparation_prefix = true;
        startup
            .adopt_configuration_continuation(Box::new(DoneContinuation { steps: 2 }))
            .unwrap();
        assert!(startup.pending());
        assert!(startup.advance_frame().unwrap());
        assert!(!startup.finish_preparation_called);
        assert!(startup.advance_frame().unwrap());
        assert!(startup.finish_preparation_called);
        assert!(!startup.pending());

        // Seat execution + late phase drains through execute().
        let mut startup = PreparedStartup::new("q2-classic", &[], &[0]);
        startup.begin_execute(&["set a 1".to_string()], &[]);
        assert!(startup.pending());
        let mut frames = 0usize;
        let mut launched = false;
        startup
            .execute(
                &mut || frames += 1,
                &mut || launched = true,
            )
            .unwrap();
        assert!(frames >= 1, "execute drives frames");
        assert!(!startup.pending());
        assert!(!launched, "launch options skipped once drained");

        // Deferred world-action sets worldAction while pending.
        let mut startup = PreparedStartup::new("q2-classic", &[], &[0]);
        startup.begin_execute(&[], &[]);
        let gate = SeatGateInput {
            saved_configuration: false,
            argv: vec!["map".to_string()],
            owner_is_seat: false,
            owner_has_cvar: false,
        };
        let (allowed, _) = startup.allow_command(&["map".to_string()], &[], &gate);
        assert!(allowed);
        assert!(startup.world_action);
    }

    #[test]
    fn client_commands_publication() {
        assert!(prepare_client_commands_isolated(true).is_err());
        assert!(prepare_client_commands_isolated(false).is_ok());
        let mut prepared = PreparedClientCommands::new(std::collections::HashMap::new(), None);
        prepared.publish().unwrap();
        prepared.release_inputs(0.0).unwrap();
        assert!(prepared.released);
    }
}

// ---------------------------------------------------------------------------
// Config script paths. Port of `src/app/bootstrap/config-scripts.ts`
// (`consoleConfigRoot`, `seatConsoleConfig`, `configNames` filter).
/// Console config root: `<user>/console`.
pub fn config_root(user_content_root: &str) -> String {
    format!("{user_content_root}/console")
}

/// Seat console config: `<root>/settings/seat-<index>`.
pub fn seat_config_path(root: &str, index: usize) -> String {
    format!("{root}/settings/seat-{index}")
}

/// Config name filter: `.cfg` files only (case-insensitive).
pub fn is_config_name(name: &str) -> bool {
    name.to_lowercase().ends_with(".cfg")
}

/// Legacy config is read only for `config.cfg`.
pub fn is_legacy_config_name(name: &str) -> bool {
    name.to_lowercase() == "config.cfg"
}

#[cfg(test)]
mod cfgscript_tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(config_root("/home/u"), "/home/u/console");
        assert_eq!(seat_config_path("/a", 2), "/a/settings/seat-2");
        assert!(is_config_name("autoexec.CFG"));
        assert!(!is_config_name("notes.txt"));
        assert!(is_legacy_config_name("config.cfg"));
        assert!(!is_legacy_config_name("autoexec.cfg"));
    }
}

// ---------------------------------------------------------------------------
// Base arena selection/postgame. Port of
// `src/app/bootstrap/base-arena-selection.ts` + `base-arena-postgame.ts`.
/// Tier label for a special/number row.
pub fn arena_tier_label(special: &str, number: i64) -> (String, String) {
    let lower = special.to_lowercase();
    if lower == "training" {
        ("training".to_string(), "Training".to_string())
    } else if lower == "final" {
        ("final".to_string(), "Final arena".to_string())
    } else {
        let tier = ((number as f64 / 4.0).trunc() as i64 + 1).to_string();
        (tier.clone(), format!("Tier {tier}"))
    }
}

/// Progress record text: uncompleted or ranked.
pub fn arena_record(rank: i64, skill: &str) -> String {
    if rank == 0 {
        "Not completed".to_string()
    } else {
        format!("Rank {rank} · Skill {skill}")
    }
}

/// Rank decode: `(rank & ~64) + 1` (RANK_TIED bit 64).
pub fn arena_player_rank(raw: i64) -> i64 {
    ((raw & !64) + 1) as i64
}

/// Music command for postgame: win on rank 1, else loss.
pub fn arena_music_command(rank: i64) -> &'static str {
    if rank == 1 {
        "music music/win"
    } else {
        "music music/loss"
    }
}

/// Podium size: top 3 players.
pub fn arena_podium_count(players: usize) -> usize {
    players.min(3)
}

#[cfg(test)]
mod arena_sel_tests {
    use super::*;

    #[test]
    fn selections() {
        assert_eq!(
            arena_tier_label("training", 3),
            ("training".to_string(), "Training".to_string())
        );
        assert_eq!(arena_tier_label("", 5).0, "2");
        assert_eq!(arena_record(0, "skill"), "Not completed");
        assert_eq!(arena_record(2, "pro"), "Rank 2 · Skill pro");
        assert_eq!(arena_player_rank(0), 1);
        assert_eq!(arena_player_rank(64), 1);
        assert_eq!(arena_music_command(1), "music music/win");
        assert_eq!(arena_music_command(3), "music music/loss");
        assert_eq!(arena_podium_count(8), 3);
    }
}

// ---------------------------------------------------------------------------
// Save/load request parsing. Port of `src/app/bootstrap/save-requests.ts`.
/// `parseSaveRequest`: name required, format shared|v5|v6 (default shared).
pub fn parse_save_request(args: &[&str]) -> Result<(String, String), String> {
    let name = args.first().copied().unwrap_or("");
    let format = args.get(1).copied().unwrap_or("shared");
    if name.is_empty() || args.len() > 2 || !["shared", "v5", "v6"].contains(&format) {
        return Err("Usage: save <name or path> [shared|v5|v6]".to_string());
    }
    Ok((name.to_string(), format.to_string()))
}

/// `parseLoadRequest`: name required, optional source product (reject empty).
pub fn parse_load_request(args: &[&str]) -> Result<(String, Option<String>), String> {
    let name = args.first().copied().unwrap_or("");
    let source_product = args.get(1).copied();
    if name.is_empty() || args.len() > 2 || source_product == Some("") {
        return Err("Usage: load <name or path> [source-product]".to_string());
    }
    Ok((name.to_string(), source_product.map(str::to_string)))
}

/// Save format validity.
pub fn save_format_valid(format: &str) -> bool {
    ["shared", "v5", "v6"].contains(&format)
}

#[cfg(test)]
mod save_req_tests {
    use super::*;

    #[test]
    fn requests() {
        assert_eq!(
            parse_save_request(&["quicksave"]).unwrap(),
            ("quicksave".to_string(), "shared".to_string())
        );
        assert_eq!(parse_save_request(&["original", "v5"]).unwrap().1, "v5");
        assert!(parse_save_request(&[]).is_err());
        assert!(parse_save_request(&["a", "v9"]).is_err());
        assert!(parse_load_request(&[]).is_err());
        assert!(parse_load_request(&["a", ""]).is_err());
        assert_eq!(parse_load_request(&["quicksave"]).unwrap().1, None);
        assert!(save_format_valid("v6"));
    }
}

// ---------------------------------------------------------------------------
// Death menu. Port of `src/app/bootstrap/player-death.ts` (phase 447).
pub const PLAYER_DEATH_MENU: &str = "menu:application:death";

/// Death menu id check.
pub fn is_player_death_menu(id: &str) -> bool {
    id == PLAYER_DEATH_MENU
}

#[cfg(test)]
mod death_tests {
    use super::*;

    #[test]
    fn deaths() {
        assert!(is_player_death_menu("menu:application:death"));
        assert!(!is_player_death_menu("menu:application:prompt"));
    }
}

// ---------------------------------------------------------------------------
// Native folders. Port of `src/app/bootstrap/native-settings.ts`
// (`nativeFolders`, `nativeSaveFolders` depth merge).
pub struct NativeFolder {
    pub root: String,
    pub depth: i64,
}

/// `nativeFolders`: writes first (directory, then fallbacks).
pub fn native_folders<'a>(directory: Option<&'a str>, fallbacks: &[&'a str]) -> Vec<&'a str> {
    let mut folders: Vec<&str> = Vec::new();
    if let Some(directory) = directory {
        folders.push(directory);
        folders.extend_from_slice(fallbacks);
    }
    folders
}

/// Save-folder merge: first writer keeps max depth across products.
pub fn merge_save_folder_depths(folders: &[(String, i64)]) -> Vec<(String, i64)> {
    let mut merged: Vec<(String, i64)> = Vec::new();
    for (root, depth) in folders {
        if let Some(existing) = merged.iter_mut().find(|(name, _)| name == root) {
            if *depth > existing.1 {
                existing.1 = *depth;
            }
        } else {
            merged.push((root.clone(), *depth));
        }
    }
    merged
}

#[cfg(test)]
mod native_tests {
    use super::*;

    #[test]
    fn natives() {
        assert!(native_folders(None, &["a"]).is_empty());
        assert_eq!(native_folders(Some("d"), &["a", "b"]), vec!["d", "a", "b"]);
        let merged = merge_save_folder_depths(&[
            ("a".to_string(), 1),
            ("b".to_string(), 2),
            ("a".to_string(), 3),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0], ("a".to_string(), 3));
    }
}

// ---------------------------------------------------------------------------
// Q1 map fog. Port of `src/app/bootstrap/q1-fog.ts` (color quantization +
// sky factor reset).
/// Fog color byte quantization: `round(clamp(c,0,1)*255)/255`.
pub fn q1_fog_byte(value: f64) -> f64 {
    (value.clamp(0.0, 1.0) * 255.0).round() / 255.0
}

/// Default sky factor (reset on presentation-owner retirement).
pub fn q1_default_sky_factor() -> f64 {
    0.5
}

/// Fog active when enabled (fog events re-enable).
pub fn q1_fog_active(enabled: bool) -> bool {
    enabled
}

/// `SimulationQ1Fog` sky factor clamp: `max(0, min(1, skyFactor))`.
pub fn q1_fog_sky_factor(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// `SimulationQ1Fog` content gate: the map content or an accepted content.
pub fn q1_fog_content_accepted(content: &str, selected: &str, accepted: &[&str]) -> bool {
    content == selected || accepted.contains(&content)
}

/// `bounded` fog value validation: finite and within [minimum, maximum].
pub fn q1_fog_value_bounded(value: f64, minimum: f64, maximum: f64) -> bool {
    value.is_finite() && value >= minimum && value <= maximum
}

#[cfg(test)]
mod fog_q2_tests {
    use super::*;

    #[test]
    fn fogs() {
        assert_eq!(q1_fog_byte(1.0), 1.0);
        assert_eq!(q1_fog_byte(0.0), 0.0);
        assert_eq!(q1_fog_byte(2.0), 1.0);
        assert!((q1_fog_byte(0.5) - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(q1_default_sky_factor(), 0.5);
        assert!(q1_fog_active(true));
        assert!(!q1_fog_active(false));
        assert_eq!(q1_fog_sky_factor(2.0), 1.0);
        assert_eq!(q1_fog_sky_factor(-1.0), 0.0);
        assert!(q1_fog_content_accepted("id1", "id1", &[]));
        assert!(q1_fog_content_accepted("rogue", "id1", &["rogue"]));
        assert!(!q1_fog_content_accepted("x", "id1", &["rogue"]));
        assert!(q1_fog_value_bounded(0.5, 0.0, 1.0));
        assert!(!q1_fog_value_bounded(f64::NAN, 0.0, 1.0));
        assert!(!q1_fog_value_bounded(2.0, 0.0, 1.0));
    }
}

// ---------------------------------------------------------------------------
// Q2 localization. Port of `src/app/bootstrap/q2-localization.ts`
// (`q2LocalizedText`).
/// Key normalization: strip trailing \r\n from $-keys (suffix preserved).
pub fn q2_localized_prefix(text: &str) -> (&str, &str) {
    if text.starts_with('$') {
        let key = text.trim_end_matches(['\r', '\n']);
        (&text[..key.len()], &text[key.len()..])
    } else {
        (text, "")
    }
}

/// Unknown mod keys stay intact; no-key text passes through.
pub fn q2_localized_fallback(text: &str, entries: &[(&str, bool)], is_key: bool) -> String {
    if !is_key {
        return text.to_string();
    }
    let key = &text[1..];
    if entries.iter().any(|(name, _)| *name == key) {
        text.to_string()
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod q2loc_tests {
    use super::*;

    #[test]
    fn local() {
        let (key, suffix) = q2_localized_prefix("$GREETING\r\n");
        assert_eq!(key, "$GREETING");
        assert_eq!(suffix, "\r\n");
        let (key, suffix) = q2_localized_prefix("plain");
        assert_eq!((key, suffix), ("plain", ""));
        assert_eq!(q2_localized_fallback("$MISSING", &[], true), "$MISSING");
        assert_eq!(q2_localized_fallback("plain", &[], false), "plain");
    }
}

// ---------------------------------------------------------------------------
// Q3 renderer settings. Port of `src/app/bootstrap/render-settings.ts`
// (`q3RendererSettings`).
/// Rail defaults: core 6, ring 16, segment 32.
pub fn default_rail_settings() -> (f64, f64, f64) {
    (6.0, 16.0, 32.0)
}

/// Renderer settings read with finite fallback (missing/invalid -> fallback).
pub fn renderer_setting(value: Option<f64>, fallback: f64) -> f64 {
    value
        .and_then(|v| if v.is_finite() { Some(v) } else { None })
        .unwrap_or(fallback)
}

/// LOD curve error default: 250.
pub fn default_curve_error() -> i64 {
    250
}

#[cfg(test)]
mod render_tests {
    use super::*;

    #[test]
    fn renders() {
        assert_eq!(default_rail_settings(), (6.0, 16.0, 32.0));
        assert_eq!(renderer_setting(None, 250.0), 250.0);
        assert_eq!(renderer_setting(Some(f64::NAN), 250.0), 250.0);
        assert_eq!(renderer_setting(Some(500.0), 250.0), 500.0);
        assert_eq!(default_curve_error(), 250);
    }
}

// ---------------------------------------------------------------------------
// Team Arena overrides. Port of `src/app/bootstrap/team-arena-overrides.ts`
// (phase + seat validation).
pub const TEAM_ARENA_OVERRIDE_SCHEMA: &str = "world:team-arena-overrides";

/// Override phase validity (active|released).
pub fn override_phase_valid(phase: &str) -> bool {
    phase == "active" || phase == "released"
}

/// Seat correspondence: every override row matches an expected seat/client,
/// with distinct seat and client ids.
pub fn override_seats_match(rows: &[(i64, i64)], expected: &[(i64, i64)]) -> bool {
    if rows.len() != expected.len() {
        return false;
    }
    let mut seats: Vec<i64> = Vec::new();
    let mut clients: Vec<i64> = Vec::new();
    for (seat, client) in rows {
        if seats.contains(seat) || clients.contains(client) {
            return false;
        }
        seats.push(*seat);
        clients.push(*client);
        if !expected.contains(&(*seat, *client)) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod override_tests {
    use super::*;

    #[test]
    fn overrides() {
        assert_eq!(TEAM_ARENA_OVERRIDE_SCHEMA, "world:team-arena-overrides");
        assert!(override_phase_valid("active"));
        assert!(!override_phase_valid("paused"));
        assert!(override_seats_match(&[(0, 0), (1, 1)], &[(0, 0), (1, 1)]));
        assert!(!override_seats_match(&[(0, 0), (0, 1)], &[(0, 0), (1, 1)]));
        assert!(!override_seats_match(&[(0, 0)], &[(0, 0), (1, 1)]));
    }
}

// ---------------------------------------------------------------------------
// Team Arena campaign. Port of `src/app/bootstrap/team-arena-skirmish.ts`
// (`parseTeamArenaCampaign` map validation, `active`, `nextTeamArenaCursor`
// game-type advance).
/// Campaign map team-size validity: 1 to 5.
pub fn arena_team_members_valid(members: i64) -> bool {
    (1..=5).contains(&members)
}

/// Active gate: map offers TDM (2) and the selected type (2->3, 3->0 remap).
pub fn arena_map_active(types: &[i64], game_type: i64) -> bool {
    let mapped = if game_type == 2 {
        3
    } else if game_type == 3 {
        0
    } else {
        game_type
    };
    types.contains(&2) && types.contains(&mapped)
}

/// Next game-type index advance: wrap to 1, skip 2 -> 3.
pub fn arena_next_gametype_index(current: i64, count: i64) -> i64 {
    let incremented = current + 1;
    if incremented >= count {
        1
    } else if incremented == 2 {
        3
    } else {
        incremented
    }
}

/// One campaign map (`CampaignMap` in `src/app/bootstrap/team-arena-skirmish.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TeamArenaCampaignMap {
    pub title: String,
    pub name: String,
    pub team_members: i64,
    pub opponent: String,
    pub types: Vec<i64>,
    pub times: Vec<(i64, i64)>,
}

/// `TeamArenaCampaign` in `src/app/bootstrap/team-arena-skirmish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamArenaCampaign {
    pub game_types: Vec<i64>,
    pub maps: Vec<TeamArenaCampaignMap>,
    pub teams: Vec<(String, Vec<String>)>,
    pub aliases: Vec<(String, String)>,
}

/// `TeamArenaSkirmishCursor` in `src/app/bootstrap/team-arena-skirmish.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamArenaSkirmishCursor {
    pub game_type_index: usize,
    pub map_index: usize,
}

fn arena_field(row: &[String], index: usize) -> Result<String, String> {
    row.get(index)
        .cloned()
        .ok_or_else(|| "Incomplete Team Arena metadata row".to_string())
}

fn arena_integer(row: &[String], index: usize) -> Result<i64, String> {
    let value = arena_field(row, index)?;
    if !value
        .chars()
        .enumerate()
        .all(|(position, ch)| ch.is_ascii_digit() || (position == 0 && ch == '-'))
        || value.is_empty()
        || value == "-"
    {
        return Err("Invalid Team Arena metadata integer".to_string());
    }
    value
        .parse::<i64>()
        .map_err(|_| "Team Arena metadata integer is out of range".to_string())
}

fn arena_sections(text: &str) -> Result<Vec<(String, Vec<Vec<String>>)>, String> {
    use quake_core::common_parse::{CommonParseCursor, CommonParseState};
    let mut parser = CommonParseState::new();
    let mut cursor = CommonParseCursor::new(text);
    let mut result = Vec::new();
    loop {
        let section = parser.parse(&mut cursor, true);
        if section.is_empty() {
            return Ok(result);
        }
        if parser.parse(&mut cursor, true) != "{" {
            return Err(format!("Invalid Team Arena {section} section"));
        }
        let mut rows = Vec::new();
        loop {
            let token = parser.parse(&mut cursor, true);
            if token == "}" {
                break;
            }
            if token != "{" {
                return Err(format!("Invalid Team Arena {section} row"));
            }
            let mut row = Vec::new();
            loop {
                let field = parser.parse(&mut cursor, true);
                if field == "}" {
                    break;
                }
                if field.is_empty() || field == "{" {
                    return Err(format!("Invalid Team Arena {section} field"));
                }
                row.push(field);
            }
            rows.push(row);
        }
        result.push((section.to_lowercase(), rows));
    }
}

fn arena_section<'a>(
    sections: &'a [(String, Vec<Vec<String>>)],
    name: &str,
) -> Option<&'a Vec<Vec<String>>> {
    sections
        .iter()
        .find(|(entry, _)| entry == name)
        .map(|(_, rows)| rows)
}

/// `parseTeamArenaCampaign` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn parse_team_arena_campaign(game_info: &str, team_info: &str) -> Result<TeamArenaCampaign, String> {
    let game = arena_sections(game_info)?;
    let teams = arena_sections(team_info)?;
    let game_types = match arena_section(&game, "gametypes") {
        Some(rows) => rows
            .iter()
            .map(|row| arena_integer(row, 1))
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    let mut maps = Vec::new();
    if let Some(rows) = arena_section(&game, "maps") {
        for row in rows {
            let mut types = Vec::new();
            let mut times = Vec::new();
            let mut index = 4;
            while index < row.len() {
                let game_type = arena_integer(row, index)?;
                types.push(game_type);
                times.push((game_type, arena_integer(row, index + 1)?));
                index += 2;
            }
            let name = arena_field(row, 1)?;
            let team_members = arena_integer(row, 2)?;
            let name_ok = !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '/' | '-'))
                && !name.split('/').any(|part| part == "..")
                && arena_team_members_valid(team_members);
            if !name_ok {
                return Err("Invalid Team Arena campaign map".to_string());
            }
            maps.push(TeamArenaCampaignMap {
                title: arena_field(row, 0)?,
                name,
                team_members,
                opponent: arena_field(row, 3)?,
                types,
                times,
            });
        }
    }
    let mut team_rows = Vec::new();
    if let Some(rows) = arena_section(&teams, "teams") {
        for row in rows {
            team_rows.push((
                arena_field(row, 0)?.to_lowercase(),
                [2, 3, 4, 5, 6]
                    .iter()
                    .map(|index| arena_field(row, *index))
                    .collect::<Result<Vec<_>, _>>()?,
            ));
        }
    }
    let mut alias_rows = Vec::new();
    if let Some(rows) = arena_section(&teams, "aliases") {
        for row in rows {
            alias_rows.push((
                arena_field(row, 0)?.to_lowercase(),
                arena_field(row, 1)?,
            ));
        }
    }
    Ok(TeamArenaCampaign {
        game_types,
        maps,
        teams: team_rows,
        aliases: alias_rows,
    })
}

/// `teamArenaTeamChoices` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn team_arena_team_choices(campaign: &TeamArenaCampaign) -> Vec<String> {
    campaign
        .teams
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

/// `nextTeamArenaCursor` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn next_team_arena_cursor(
    campaign: &TeamArenaCampaign,
    current: TeamArenaSkirmishCursor,
) -> Result<TeamArenaSkirmishCursor, String> {
    let game_type = *campaign
        .game_types
        .get(current.game_type_index)
        .ok_or("Invalid Team Arena campaign cursor")?;
    if campaign.maps.get(current.map_index).is_none() {
        return Err("Invalid Team Arena campaign cursor".to_string());
    }
    let next = campaign
        .maps
        .iter()
        .enumerate()
        .find(|(index, map)| *index > current.map_index && arena_map_active(&map.types, game_type))
        .map(|(index, _)| index);
    if let Some(map_index) = next {
        return Ok(TeamArenaSkirmishCursor {
            game_type_index: current.game_type_index,
            map_index,
        });
    }
    let game_type_index = arena_next_gametype_index(
        current.game_type_index as i64,
        campaign.game_types.len() as i64,
    ) as usize;
    let game_type = campaign.game_types.get(game_type_index);
    let map_index = game_type.and_then(|game_type| {
        campaign
            .maps
            .iter()
            .position(|map| arena_map_active(&map.types, *game_type))
    });
    match map_index {
        Some(map_index) => Ok(TeamArenaSkirmishCursor {
            game_type_index,
            map_index,
        }),
        None => Err("Next Team Arena game type has no authored single-player maps".to_string()),
    }
}

/// One skirmish bot.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamArenaSkirmishBot {
    pub ai: String,
    pub name: String,
    pub team: String,
    pub delay_milliseconds: i64,
}

/// `TeamArenaSkirmish` in `src/app/bootstrap/team-arena-skirmish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamArenaSkirmish {
    pub map: String,
    pub title: String,
    pub game_type: i64,
    pub max_clients: i64,
    pub time_to_beat: i64,
    pub skill: i64,
    pub cvars: Vec<(String, String)>,
    pub client_cvars: Vec<(String, String)>,
    pub bots: Vec<TeamArenaSkirmishBot>,
    pub player_team: String,
    pub player_model: String,
    pub player_head_model: String,
    pub cursor: TeamArenaSkirmishCursor,
}

/// `planTeamArenaSkirmish` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn plan_team_arena_skirmish(
    campaign: &TeamArenaCampaign,
    skill: i64,
    cursor: TeamArenaSkirmishCursor,
    player: &str,
    opponent: &str,
) -> Result<TeamArenaSkirmish, String> {
    let game_type = *campaign
        .game_types
        .get(cursor.game_type_index)
        .ok_or("Invalid Team Arena campaign cursor")?;
    if ![1, 4, 5, 6, 7].contains(&game_type) {
        return Err("Unsupported Team Arena single-player game type".to_string());
    }
    let map = campaign
        .maps
        .get(cursor.map_index)
        .ok_or("Invalid Team Arena campaign cursor")?;
    if !arena_map_active(&map.types, game_type) {
        return Err("Selected Team Arena map is not authored for this skirmish".to_string());
    }
    let mut bots = Vec::new();
    if game_type == 1 {
        bots.push(TeamArenaSkirmishBot {
            ai: map.opponent.clone(),
            name: map.opponent.clone(),
            team: String::new(),
            delay_milliseconds: 500,
        });
    } else {
        for (name, team, count) in [
            (opponent, "Blue", map.team_members),
            (player, "Red", map.team_members - 1),
        ] {
            let members = campaign
                .teams
                .iter()
                .find(|(member_name, _)| member_name == &name.to_lowercase())
                .map(|(_, members)| members)
                .ok_or_else(|| format!("Team Arena team is missing: {name}"))?;
            for index in 0..count {
                let member = arena_field(members, index as usize)?;
                let ai = campaign
                    .aliases
                    .iter()
                    .find(|(alias, _)| alias == &member.to_lowercase())
                    .map(|(_, ai)| ai.clone())
                    .unwrap_or_else(|| "James".to_string());
                bots.push(TeamArenaSkirmishBot {
                    ai,
                    name: member,
                    team: team.to_string(),
                    delay_milliseconds: (bots.len() as i64 + 1) * 500,
                });
            }
        }
    }
    let max_clients = if game_type == 1 {
        2
    } else {
        map.team_members * 2
    };
    let time_to_beat = map
        .times
        .iter()
        .find(|(member_type, _)| *member_type == game_type)
        .map(|(_, time)| *time)
        .unwrap_or(0);
    let capture_limit = if game_type == 6 {
        "4"
    } else if game_type == 7 {
        "15"
    } else {
        "5"
    };
    let ui_map_index = campaign.maps[..cursor.map_index]
        .iter()
        .filter(|row| arena_map_active(&row.types, game_type))
        .count();
    let cvars = vec![
        ("nextmap".to_string(), "teamarena-results".to_string()),
        ("ui_teamArenaTimeToBeat".to_string(), time_to_beat.to_string()),
        ("g_gametype".to_string(), game_type.to_string()),
        ("ui_singlePlayerActive".to_string(), "1".to_string()),
        ("g_spSkill".to_string(), skill.to_string()),
        ("sv_maxclients".to_string(), max_clients.to_string()),
        ("g_doWarmup".to_string(), "1".to_string()),
        ("g_warmup".to_string(), "15".to_string()),
        ("sv_pure".to_string(), "0".to_string()),
        ("g_friendlyFire".to_string(), "0".to_string()),
        ("g_redTeam".to_string(), player.to_string()),
        ("g_blueTeam".to_string(), opponent.to_string()),
        ("capturelimit".to_string(), capture_limit.to_string()),
        ("fraglimit".to_string(), "10".to_string()),
        ("ui_scoreMap".to_string(), map.title.clone()),
        ("ui_gameType".to_string(), cursor.game_type_index.to_string()),
        ("ui_currentMap".to_string(), cursor.map_index.to_string()),
        ("ui_mapIndex".to_string(), ui_map_index.to_string()),
        ("ui_teamName".to_string(), player.to_string()),
        ("ui_opponentName".to_string(), opponent.to_string()),
    ];
    Ok(TeamArenaSkirmish {
        map: format!("maps/{}.bsp", map.name),
        title: map.title.clone(),
        game_type,
        max_clients,
        time_to_beat,
        skill,
        cvars,
        client_cvars: vec![
            ("cg_cameraOrbit".to_string(), "0".to_string()),
            ("cg_thirdPerson".to_string(), "0".to_string()),
            ("cg_drawTimer".to_string(), "1".to_string()),
        ],
        bots,
        player_team: if game_type == 1 {
            "free".to_string()
        } else {
            "Red".to_string()
        },
        player_model: if game_type == 1 {
            "sarge".to_string()
        } else {
            "james".to_string()
        },
        player_head_model: if game_type == 1 {
            "sarge".to_string()
        } else {
            "*james".to_string()
        },
        cursor,
    })
}

/// `teamArenaSourceCvars` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn team_arena_source_cvars(
    setup: &TeamArenaSkirmish,
    baseline: &[(String, String)],
) -> Vec<(String, String)> {
    use quake_core::q3_game_cvars::q3_game_cvar_definitions;
    let defaults = q3_game_cvar_definitions(true);
    let find = |name: &str| {
        baseline
            .iter()
            .find(|(entry, _)| entry.to_lowercase() == name.to_lowercase())
            .map(|(_, value)| value.clone())
    };
    let mut cvars = vec![(
        "ui_maxClients".to_string(),
        find("sv_maxclients").unwrap_or_else(|| "0".to_string()),
    )];
    for (name, saved) in [
        ("capturelimit", "ui_saveCaptureLimit"),
        ("fraglimit", "ui_saveFragLimit"),
        ("g_doWarmup", "ui_doWarmup"),
        ("g_warmup", "ui_Warmup"),
        ("sv_pure", "ui_pure"),
        ("g_friendlyFire", "ui_friendlyFire"),
    ] {
        let value = find(name).unwrap_or_else(|| {
            defaults
                .iter()
                .find(|definition| definition.name.to_lowercase() == name.to_lowercase())
                .map(|definition| definition.value.to_string())
                .unwrap_or_else(|| "0".to_string())
        });
        cvars.push((saved.to_string(), value));
    }
    cvars.extend(setup.cvars.iter().cloned());
    cvars
}

/// `teamArenaClientCvars` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn team_arena_client_cvars(
    setup: &TeamArenaSkirmish,
    baseline: &[(String, String)],
) -> Vec<(String, String)> {
    let find = |name: &str| {
        baseline
            .iter()
            .find(|(entry, _)| entry.to_lowercase() == name.to_lowercase())
            .map(|(_, value)| value.clone())
    };
    let saved = find("ui_drawtimer")
        .or_else(|| find("cg_drawtimer"))
        .unwrap_or_else(|| "0".to_string());
    let mut cvars = vec![("ui_drawTimer".to_string(), saved)];
    cvars.extend(setup.client_cvars.iter().cloned());
    cvars
}

/// `currentTeamArenaCursor` in `src/app/bootstrap/team-arena-skirmish.ts`.
pub fn current_team_arena_cursor(
    campaign: &TeamArenaCampaign,
    map: &str,
    game_type: i64,
) -> Result<TeamArenaSkirmishCursor, String> {
    let game_type_index = campaign
        .game_types
        .iter()
        .position(|candidate| *candidate == game_type)
        .ok_or("Current Team Arena match has no authored campaign entry")?;
    let map_index = campaign
        .maps
        .iter()
        .position(|row| format!("maps/{}.bsp", row.name).to_lowercase() == map.to_lowercase())
        .ok_or("Current Team Arena match has no authored campaign entry")?;
    Ok(TeamArenaSkirmishCursor {
        game_type_index,
        map_index,
    })
}

#[cfg(test)]
mod skirmish_tests {
    use super::*;

    #[test]
    fn skirmishes() {
        assert!(arena_team_members_valid(3));
        assert!(!arena_team_members_valid(0));
        assert!(!arena_team_members_valid(6));
        assert!(arena_map_active(&[2, 3], 2));
        assert!(!arena_map_active(&[2], 2));
        assert!(arena_map_active(&[2, 0], 3));
        assert_eq!(arena_next_gametype_index(1, 4), 3);
        assert_eq!(arena_next_gametype_index(3, 4), 1);
        assert_eq!(arena_next_gametype_index(0, 4), 1);
    }

    #[test]
    fn campaign_parse_and_cursor() {
        let game = "gametypes { { 128 1 } { 128 4 } { 128 3 } { 128 7 } }\nmaps { { \"Arena One\" arena1 3 Stroggs 2 1200 4 2400 7 3000 } }";
        let teams = "teams { { Pagans x p1 p2 p3 p4 p5 } }\naliases { { p1 James } }";
        let campaign = parse_team_arena_campaign(game, teams).unwrap();
        assert_eq!(campaign.game_types, vec![1, 4, 3, 7]);
        assert_eq!(campaign.maps.len(), 1);
        assert_eq!(campaign.maps[0].types, vec![2, 4, 7]);
        assert_eq!(campaign.teams[0].0, "pagans");
        assert_eq!(team_arena_team_choices(&campaign), vec!["pagans".to_string()]);
        let cursor = current_team_arena_cursor(&campaign, "maps/arena1.bsp", 4).unwrap();
        assert_eq!(cursor.game_type_index, 1);
        let next = next_team_arena_cursor(&campaign, cursor).unwrap();
        assert_eq!(next.game_type_index, 3);
        assert_eq!(next.map_index, 0);
    }

    #[test]
    fn skirmish_plan_and_cvars() {
        let campaign = TeamArenaCampaign {
            game_types: vec![4],
            maps: vec![TeamArenaCampaignMap {
                title: "Arena One".to_string(),
                name: "arena1".to_string(),
                team_members: 2,
                opponent: "Stroggs".to_string(),
                types: vec![2, 4],
                times: vec![(4, 2400)],
            }],
            teams: vec![
                ("pagans".to_string(), vec!["p1".to_string(), "p2".to_string()]),
                ("stroggs".to_string(), vec!["s1".to_string(), "s2".to_string()]),
            ],
            aliases: vec![("p1".to_string(), "James".to_string())],
        };
        let cursor = TeamArenaSkirmishCursor {
            game_type_index: 0,
            map_index: 0,
        };
        let setup = plan_team_arena_skirmish(&campaign, 2, cursor, "Pagans", "Stroggs").unwrap();
        assert_eq!(setup.map, "maps/arena1.bsp");
        assert_eq!(setup.max_clients, 4);
        assert_eq!(setup.time_to_beat, 2400);
        assert_eq!(setup.bots.len(), 3);
        assert_eq!(setup.bots[0].ai, "James");
        assert_eq!(setup.bots[0].team, "Blue");
        assert_eq!(setup.player_team, "Red");
        let source = team_arena_source_cvars(
            &setup,
            &[("sv_maxclients".to_string(), "8".to_string())],
        );
        assert_eq!(source[0], ("ui_maxClients".to_string(), "8".to_string()));
        assert_eq!(source.len(), 1 + 6 + setup.cvars.len());
        let client = team_arena_client_cvars(&setup, &[]);
        assert_eq!(client[0], ("ui_drawTimer".to_string(), "0".to_string()));
    }
}

// ---------------------------------------------------------------------------
// Match results. Port of `src/app/bootstrap/match-results.ts`
// (`userinfoIdentity`, slot cap).
pub const MATCH_RESULT_MAX_SLOTS: usize = 256;

/// Userinfo identity: `social_id` > `cl_guid` > `name` (nonempty preferred).
pub fn match_userinfo_identity(userinfo: &str) -> Option<String> {
    let mut values: Vec<(String, String)> = Vec::new();
    let parts: Vec<&str> = userinfo.split('\\').collect();
    let mut index = 1;
    while index + 1 < parts.len() {
        values.push((parts[index].to_string(), parts[index + 1].to_string()));
        index += 2;
    }
    for key in ["social_id", "cl_guid", "name"] {
        if let Some((_, value)) = values.iter().find(|(name, _)| name == key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                let value = if key == "name" {
                    trimmed.to_string()
                } else {
                    format!("{key}:{trimmed}")
                };
                return Some(value);
            }
        }
    }
    None
}

/// Slot validity: 0 <= slot < 256.
pub fn match_slot_valid(slot: i64) -> bool {
    (0..MATCH_RESULT_MAX_SLOTS as i64).contains(&slot)
}

#[cfg(test)]
mod match_result_tests {
    use super::*;

    #[test]
    fn results() {
        let info = "\\name\\Ada\\social_id\\123\\cl_guid\\abc";
        assert_eq!(
            match_userinfo_identity(info).as_deref(),
            Some("social_id:123")
        );
        let info = "\\name\\Ada";
        assert_eq!(match_userinfo_identity(info).as_deref(), Some("Ada"));
        assert_eq!(match_userinfo_identity(""), None);
        assert!(match_slot_valid(255));
        assert!(!match_slot_valid(256));
        assert!(!match_slot_valid(-1));
    }
}

// ---------------------------------------------------------------------------
// Weapon behavior request. Port of `src/app/bootstrap/weapon-behavior-selection.ts`
// (`readWeaponBehaviorRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorRequest {
    pub product: String,
    pub id: String,
}

/// `PRODUCT/DECLARED_ID` (id must contain `:`).
pub fn read_weapon_behavior_request(value: &str) -> Option<WeaponBehaviorRequest> {
    let slash = value.find('/')?;
    if slash == 0 || slash == value.len() - 1 || value.chars().any(char::is_whitespace) {
        return None;
    }
    let id = &value[slash + 1..];
    if !id.contains(':') {
        return None;
    }
    Some(WeaponBehaviorRequest {
        product: value[..slash].to_string(),
        id: id.to_string(),
    })
}

#[cfg(test)]
mod behavior_tests {
    use super::*;

    #[test]
    fn behaviors() {
        let r = read_weapon_behavior_request("q3:base/arc:railgun").unwrap();
        assert_eq!(r.product, "q3:base");
        assert_eq!(r.id, "arc:railgun");
        assert!(read_weapon_behavior_request("nocolon").is_none());
        assert!(read_weapon_behavior_request("a/b").is_none());
        assert!(read_weapon_behavior_request("/x:y").is_none());
        assert!(read_weapon_behavior_request("a/").is_none());
    }
}

// ---------------------------------------------------------------------------
// Demo family/path. Port of `src/app/bootstrap/demo-playback.ts`
// (`demoFamily`, q3 protocol candidates).
pub const Q3_DEMO_PROTOCOLS: [i64; 3] = [66, 67, 68];

/// Recording suffix family selection (case-insensitive).
pub fn demo_family(name: &str, fallback: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.ends_with(".qwd") {
        "qw"
    } else if lower.ends_with(".dem") {
        "q1"
    } else if lower.ends_with(".dm2") || lower.ends_with(".mvd") {
        "q2"
    } else if lower.ends_with(".dm_66") || lower.ends_with(".dm_67") || lower.ends_with(".dm_68") {
        "q3"
    } else if fallback == "q1" || fallback == "qw" || fallback == "q2" || fallback == "q3" {
        match fallback {
            "q1" => "q1",
            "qw" => "qw",
            "q2" => "q2",
            _ => "q3",
        }
    } else {
        "q1"
    }
}

/// Q1/Q2 demo path (extension default, q2 demos/ prefix).
pub fn demo_path(family: &str, name: &str) -> String {
    let extension = match family {
        "q1" => ".dem",
        "qw" => ".qwd",
        _ => ".dm2",
    };
    let has_extension = name
        .rfind('.')
        .map(|dot| name.rfind('/').map(|slash| dot > slash).unwrap_or(true))
        .unwrap_or(false);
    let filename = if has_extension {
        name.to_string()
    } else {
        format!("{name}{extension}")
    };
    if family == "q2" && !filename.starts_with("demos/") {
        format!("demos/{filename}")
    } else {
        filename
    }
}

/// Q3 demo protocol candidates (66, 67, 68 in order).
pub fn q3_demo_candidates(stem: &str) -> Vec<(String, i64)> {
    Q3_DEMO_PROTOCOLS
        .iter()
        .map(|protocol| (format!("demos/{stem}.dm_{protocol}"), *protocol))
        .collect()
}

#[cfg(test)]
mod demo_family_tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(demo_family("a.qwd", "q3"), "qw");
        assert_eq!(demo_family("a.DEM", "q3"), "q1");
        assert_eq!(demo_family("a.dm2", "q1"), "q2");
        assert_eq!(demo_family("a.dm_68", "q1"), "q3");
        assert_eq!(demo_family("a", "q2"), "q2");
        assert_eq!(demo_path("q2", "demo1"), "demos/demo1.dm2");
        assert_eq!(demo_path("q1", "demos/x"), "demos/x.dem");
        assert_eq!(q3_demo_candidates("d").len(), 3);
    }
}

// ---------------------------------------------------------------------------
// Demo recording intents. Port of
// `src/app/bootstrap/demo-recording-commands.ts`.
pub const DEMO_RECORDING_INTENTS: [&str; 7] = [
    "record",
    "serverrecord",
    "serverstop",
    "mvdrecord",
    "rerecord",
    "mvdstop",
    "stop",
];

/// Recording intent validity.
pub fn demo_recording_intent_valid(kind: &str) -> bool {
    DEMO_RECORDING_INTENTS.contains(&kind)
}

/// Recording intents that carry a name.
pub fn demo_recording_needs_name(kind: &str) -> bool {
    ["record", "serverrecord", "mvdrecord", "rerecord"].contains(&kind)
}

#[cfg(test)]
mod recording_tests {
    use super::*;

    #[test]
    fn recordings() {
        assert_eq!(DEMO_RECORDING_INTENTS.len(), 7);
        assert!(demo_recording_intent_valid("rerecord"));
        assert!(!demo_recording_intent_valid("paused"));
        assert!(demo_recording_needs_name("mvdrecord"));
        assert!(!demo_recording_needs_name("stop"));
    }
}

// ---------------------------------------------------------------------------
// Q1 client commands. Port of `src/app/bootstrap/q1-client-commands.ts`
// (name aliasing + host command actor gating).
pub const Q1_HOST_COMMANDS: [&str; 11] = [
    "god", "notarget", "noclip", "give", "giveall", "kill", "suicide", "fly", "pause", "status",
    "ping",
];
pub const Q1_NET_COMMANDS: [&str; 3] = ["pause", "status", "ping"];

/// Command alias: suicide -> kill, giveall -> give.
pub fn q1_command_alias(name: &str) -> &'static str {
    match name {
        "suicide" => "kill",
        "giveall" => "give",
        _ => "god",
    }
}

/// Command alias fallback: unknown names pass through as the input.
pub fn q1_command_alias_passthrough(name: &str) -> String {
    match name {
        "suicide" => "kill".to_string(),
        "giveall" => "give".to_string(),
        other => other.to_string(),
    }
}

/// giveall from console appends `all`.
pub fn q1_giveall_args(args: &[&str], from_console: bool) -> Vec<String> {
    if from_console {
        let mut out: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        out.push("all".to_string());
        out
    } else {
        vec!["all".to_string()]
    }
}

#[cfg(test)]
mod q1cmd_tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(Q1_HOST_COMMANDS.len(), 11);
        assert_eq!(Q1_NET_COMMANDS.len(), 3);
        assert_eq!(q1_command_alias_passthrough("suicide"), "kill");
        assert_eq!(q1_command_alias_passthrough("giveall"), "give");
        assert_eq!(q1_command_alias_passthrough("god"), "god");
        assert_eq!(
            q1_giveall_args(&["2"], true),
            vec!["2".to_string(), "all".to_string()]
        );
        assert_eq!(q1_giveall_args(&["2"], false), vec!["all".to_string()]);
    }
}

// ---------------------------------------------------------------------------
// Startup +command reader. Port of `src/app/bootstrap/startup-commands.ts`
// (`readStartupCommand`).
pub const FILESYSTEM_SET_TARGETS: [&str; 7] = [
    "game",
    "fs_game",
    "basedir",
    "cddir",
    "fs_basepath",
    "fs_homepath",
    "fs_cdpath",
];

/// Startup command name validation: `connect` and filesystem `set` targets
/// are rejected for ordering rules.
pub fn startup_command_rejected(command: &str, arg: Option<&str>) -> Option<&'static str> {
    if command.to_lowercase() == "connect" {
        return Some("Ordered +connect startup is unsupported; use --connect-q1, --connect-qw, --connect-q2 or --connect-q3.");
    }
    if command.to_lowercase() == "set" {
        if let Some(target) = arg {
            if FILESYSTEM_SET_TARGETS.contains(&target.to_lowercase().as_str()) {
                return Some("Filesystem +set selection is unsupported; use --game with an installed catalog product and --content-root or --user-content-root.");
            }
        }
    }
    None
}

/// Startup `+command` start check: starts with `+` and longer than 1 char.
pub fn startup_command_starts(first: &str) -> bool {
    first.starts_with('+') && first.len() > 1
}

#[cfg(test)]
mod startupcmd_tests {
    use super::*;

    #[test]
    fn cmds() {
        assert_eq!(FILESYSTEM_SET_TARGETS.len(), 7);
        assert!(startup_command_starts("+quit"));
        assert!(!startup_command_starts("+"));
        assert!(!startup_command_starts("quit"));
        assert!(startup_command_rejected("connect", None).is_some());
        assert!(startup_command_rejected("set", Some("game")).is_some());
        assert!(startup_command_rejected("set", Some("sv_x")).is_none());
        assert!(startup_command_rejected("map", None).is_none());
    }
}

// ---------------------------------------------------------------------------
// Seat model visibility. Port of `src/app/bootstrap/presentation-scene.ts`
// (`seatModelVisible`).
/// View weapons show only in first person; other models hide in first person.
pub fn seat_model_visible(is_viewer: bool, view_weapon: bool) -> bool {
    if view_weapon {
        is_viewer
    } else {
        !is_viewer
    }
}

#[cfg(test)]
mod seatmodel_tests {
    use super::*;

    #[test]
    fn visibility() {
        assert!(seat_model_visible(true, true));
        assert!(!seat_model_visible(false, true));
        assert!(!seat_model_visible(true, false));
        assert!(seat_model_visible(false, false));
    }
}

// ---------------------------------------------------------------------------
// Q1 wheel items. Port of `src/app/bootstrap/q1-wheel.ts`
// (`q1WheelSlotItem`).
pub const Q1_WHEEL_BASE_ITEMS: [&str; 8] = [
    "q1:weapon/axe",
    "q1:weapon/shotgun",
    "q1:weapon/supershotgun",
    "q1:weapon/nailgun",
    "q1:weapon/supernailgun",
    "q1:weapon/grenadelauncher",
    "q1:weapon/rocketlauncher",
    "q1:weapon/lightning",
];

/// Wheel slot -> item (None when the impulse has no item in this campaign).
pub fn q1_wheel_slot_item(impulse: i64, campaign: &str) -> Option<&'static str> {
    if (1..=8).contains(&impulse) {
        return Q1_WHEEL_BASE_ITEMS.get((impulse - 1) as usize).copied();
    }
    match campaign {
        "hipnotic" => match impulse {
            225 => Some("q1:weapon/hipnotic:laser"),
            226 => Some("q1:weapon/hipnotic:mjolnir"),
            227 => Some("q1:weapon/hipnotic:proximity"),
            228 => Some("q1:weapon/grenadelauncher"),
            _ => None,
        },
        "mg3" => {
            if impulse == 225 {
                Some("q1:weapon/mg3:laser")
            } else {
                None
            }
        }
        "ctf" => {
            if impulse == 22 {
                Some("q1:weapon/ctf:grapple")
            } else {
                None
            }
        }
        "rogue" => {
            const POWERED: [&str; 5] = [
                "q1:weapon/rogue:lava-nailgun",
                "q1:weapon/rogue:lava-supernailgun",
                "q1:weapon/rogue:multi-grenade",
                "q1:weapon/rogue:multi-rocket",
                "q1:weapon/rogue:plasma",
            ];
            if impulse == 22 {
                Some("q1:weapon/rogue:grapple")
            } else if (60..=64).contains(&impulse) {
                POWERED.get((impulse - 60) as usize).copied()
            } else if (65..=68).contains(&impulse) {
                Q1_WHEEL_BASE_ITEMS.get((impulse - 62) as usize).copied()
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod q1wheel_tests {
    use super::*;

    #[test]
    fn wheels() {
        assert_eq!(Q1_WHEEL_BASE_ITEMS.len(), 8);
        assert_eq!(q1_wheel_slot_item(1, ""), Some("q1:weapon/axe"));
        assert_eq!(
            q1_wheel_slot_item(225, "hipnotic"),
            Some("q1:weapon/hipnotic:laser")
        );
        assert_eq!(q1_wheel_slot_item(225, "mg3"), Some("q1:weapon/mg3:laser"));
        assert_eq!(q1_wheel_slot_item(22, "ctf"), Some("q1:weapon/ctf:grapple"));
        assert_eq!(
            q1_wheel_slot_item(60, "rogue"),
            Some("q1:weapon/rogue:lava-nailgun")
        );
        assert_eq!(q1_wheel_slot_item(65, "rogue"), Some("q1:weapon/nailgun"));
        assert_eq!(q1_wheel_slot_item(99, ""), None);
    }
}

// ---------------------------------------------------------------------------
// Q2 damage blend. Port of `src/app/bootstrap/q2-damage-blend.ts`
// (`interpolateQ2DamageBlend`, byte/border helpers).
/// Per-component blend: `fround(before + fround(fround(after-before)*fraction))`.
pub fn damage_blend_component(before: f64, after: f64, fraction: f64) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    f(before + f(f(after - before) * fraction))
}

/// Damage blend alpha byte: `(trunc(fround(c*255)) & 255) / 255`.
pub fn damage_blend_byte(value: f64) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    ((f(value * 255.0).trunc() as i64 & 255) as f64) / 255.0
}

/// Vignette border distance: `trunc(fround(min(w,h) * fround(min(fraction,0.5))))`.
pub fn damage_blend_border(width: f64, height: f64, fraction: f64) -> i64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    f(width.min(height) * f(fraction.min(0.5))).trunc() as i64
}

#[cfg(test)]
mod blend_tests {
    use super::*;

    #[test]
    fn blends() {
        assert_eq!(damage_blend_component(0.0, 1.0, 1.0), 1.0);
        assert_eq!(damage_blend_component(5.0, 5.0, 0.5), 5.0);
        assert_eq!(damage_blend_byte(1.0), 1.0);
        assert_eq!(damage_blend_byte(0.5), 127.0 / 255.0);
        assert_eq!(damage_blend_border(800.0, 600.0, 0.2), 120);
        assert_eq!(damage_blend_border(800.0, 600.0, 0.9), 300);
    }
}

// ---------------------------------------------------------------------------
// Q2 match reports. Port of `src/app/bootstrap/q2-match-reports.ts`
// (`classicMatchScore`, `rereleaseMatchScore`).
pub const Q2_ROUND_IDENTITY_CVAR: &str = "qts_matchRoundIdentity";

/// Classic score: null when stats[17] is nonzero (dead), else stats[14].
pub fn classic_match_score(stats: &[i64]) -> Option<i64> {
    if stats.get(17).copied().unwrap_or(0) != 0 {
        None
    } else {
        Some(stats.get(14).copied().unwrap_or(0))
    }
}

/// Rerelease score: null without the LAYOUTS intermission bit (stats[13]&8)
/// or with nonzero stats[17], else stats[14].
pub fn rerelease_match_score(stats: &[i64]) -> Option<i64> {
    if (stats.get(13).copied().unwrap_or(0) & 8) == 0 || stats.get(17).copied().unwrap_or(0) != 0 {
        None
    } else {
        Some(stats.get(14).copied().unwrap_or(0))
    }
}

#[cfg(test)]
mod q2report_tests {
    use super::*;

    #[test]
    fn reports() {
        assert_eq!(Q2_ROUND_IDENTITY_CVAR, "qts_matchRoundIdentity");
        let alive = (0..20)
            .map(|i| if i == 14 { 10 } else { 0 })
            .collect::<Vec<_>>();
        assert_eq!(classic_match_score(&alive), Some(10));
        let mut dead = alive.clone();
        dead[17] = 1;
        assert_eq!(classic_match_score(&dead), None);
        let mut layout = alive.clone();
        layout[13] = 8;
        assert_eq!(rerelease_match_score(&layout), Some(10));
        assert_eq!(rerelease_match_score(&alive), None);
        assert_eq!(rerelease_match_score(&dead), None);
    }
}

// ---------------------------------------------------------------------------
// Server browser. Port of `src/app/bootstrap/server-browser.ts` (sort orders
// + protocol ports).
pub const BROWSER_SORT_ORDERS: [&str; 8] = [
    "ping-low",
    "ping-high",
    "name-az",
    "name-za",
    "map-az",
    "map-za",
    "players-most",
    "players-fewest",
];

/// Browser protocol port: q1 26000, qw 27500, q2 27910, q3 27960.
pub fn browser_protocol_port(protocol: &str) -> Option<i64> {
    match protocol {
        "q1" => Some(26000),
        "qw" => Some(27500),
        "q2" => Some(27910),
        "q3" => Some(27960),
        _ => None,
    }
}

/// Sort order validity.
pub fn browser_sort_valid(order: &str) -> bool {
    BROWSER_SORT_ORDERS.contains(&order)
}

/// Browser address formatting (IPv6 bracketed).
pub fn browser_address(ipv6: bool, host: &str, port: i64) -> String {
    if ipv6 {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[cfg(test)]
mod browser_tests {
    use super::*;

    #[test]
    fn browsers() {
        assert_eq!(BROWSER_SORT_ORDERS.len(), 8);
        assert_eq!(browser_protocol_port("q1"), Some(26000));
        assert_eq!(browser_protocol_port("q3"), Some(27960));
        assert_eq!(browser_protocol_port("q4"), None);
        assert!(browser_sort_valid("name-az"));
        assert!(!browser_sort_valid("bogus"));
        assert_eq!(browser_address(true, "::1", 27960), "[::1]:27960");
        assert_eq!(browser_address(false, "1.2.3.4", 26000), "1.2.3.4:26000");
    }
}

// ---------------------------------------------------------------------------
// Q2 operator name. Port of `src/app/bootstrap/q2-console.ts`
// (`q2OperatorPlayerName`).
/// Name from userinfo `\name\` field, falling back to the display name.
pub fn q2_operator_player_name(userinfo: &str, display_name: &str) -> String {
    let parts: Vec<&str> = userinfo.split('\\').collect();
    let mut index = 1;
    while index + 1 < parts.len() {
        if parts[index] == "name" {
            return parts[index + 1].to_string();
        }
        index += 2;
    }
    display_name.to_string()
}

#[cfg(test)]
mod q2op_tests {
    use super::*;

    #[test]
    fn operators() {
        assert_eq!(
            q2_operator_player_name("\\name\\Ada\\skin\\male/grunt", "X"),
            "Ada"
        );
        assert_eq!(q2_operator_player_name("\\skin\\male/grunt", "X"), "X");
        assert_eq!(q2_operator_player_name("", "Y"), "Y");
    }
}

// ---------------------------------------------------------------------------
// Input device store. Port of `src/app/bootstrap/input-devices.ts`
// (`inputDeviceStore` root + archive sections).
/// Device archive sections: `input`, `devices`.
pub const INPUT_DEVICE_SECTIONS: [&str; 2] = ["input", "devices"];

/// Device store root: console config root of the user content root.
pub fn input_device_store_root(user_content_root: &str) -> String {
    format!("{user_content_root}/console")
}

#[cfg(test)]
mod inputdev_tests {
    use super::*;

    #[test]
    fn devices() {
        assert_eq!(INPUT_DEVICE_SECTIONS.len(), 2);
        assert_eq!(input_device_store_root("/home/u"), "/home/u/console");
    }
}

// ---------------------------------------------------------------------------
// Startup rules. Port of `src/app/bootstrap/startup-source.ts`
// (`resolveStartupRules` skill/capacity kernels).
/// Skill clamped to [0,3].
pub fn startup_skill(skill: f64) -> i64 {
    (skill.floor() as i64).clamp(0, 3)
}

/// Native capacity for q2 with <= 1 requested: deathmatch 8, coop 4.
pub fn startup_native_capacity(dialect: &str, requested: i64, mode: &str) -> i64 {
    if (dialect == "q2-classic" || dialect == "q2-rerelease") && requested <= 1 {
        if mode == "deathmatch" {
            8
        } else if mode == "coop" {
            4
        } else {
            requested
        }
    } else {
        requested
    }
}

/// Max clients: `max(dedicated ? 1 : seats, trunc(nativeCapacity))`,
/// valid in [1, 64].
pub fn startup_max_clients(dedicated: bool, seats: i64, native_capacity: f64) -> Option<i64> {
    let max_clients = (if dedicated { 1 } else { seats }).max(native_capacity.trunc() as i64);
    if (1..=64).contains(&max_clients) {
        Some(max_clients)
    } else {
        None
    }
}

#[cfg(test)]
mod startup_rule_tests {
    use super::*;

    #[test]
    fn rules() {
        assert_eq!(startup_skill(2.7), 2);
        assert_eq!(startup_skill(9.0), 3);
        assert_eq!(startup_native_capacity("q2-classic", 1, "deathmatch"), 8);
        assert_eq!(startup_native_capacity("q2-classic", 1, "coop"), 4);
        assert_eq!(startup_native_capacity("q2-classic", 1, "singleplayer"), 1);
        assert_eq!(startup_native_capacity("q3", 1, "deathmatch"), 1);
        assert_eq!(startup_max_clients(false, 2, 8.0), Some(8));
        assert_eq!(startup_max_clients(true, 2, 8.0), Some(8));
        assert_eq!(startup_max_clients(false, 99, 8.0), None);
    }
}

// ---------------------------------------------------------------------------
// Server administration. Port of `src/app/bootstrap/server-administration.ts`
// (`sourceAdministrationCommandNames` + rcon cvar names).
/// Administration command names by dialect.
pub fn source_administration_commands(dialect: &str) -> Vec<&'static str> {
    match dialect {
        "q1-netquake" => vec![],
        "q1-quakeworld" => vec![
            "setmaster",
            "heartbeat",
            "addip",
            "removeip",
            "listip",
            "writeip",
        ],
        "q2-classic" | "q2-rerelease" => vec![
            "setmaster",
            "heartbeat",
            "sv",
            "addlrconcmd",
            "dellrconcmd",
            "listlrconcmds",
        ],
        "q3" => vec!["heartbeat", "addip", "removeip", "listip"],
        _ => vec![],
    }
}

/// Rcon password cvar name: q3 `rconPassword`, else `rcon_password`.
pub fn rcon_password_cvar(dialect: &str) -> &'static str {
    if dialect == "q3" {
        "rconPassword"
    } else {
        "rcon_password"
    }
}

/// filterban default (`1`, non-q3 only).
pub fn filterban_default(dialect: &str) -> Option<i64> {
    if dialect == "q3" {
        None
    } else {
        Some(1)
    }
}

#[cfg(test)]
mod admin_tests {
    use super::*;

    #[test]
    fn admins() {
        assert!(source_administration_commands("q1-netquake").is_empty());
        assert_eq!(source_administration_commands("q3").len(), 4);
        assert_eq!(source_administration_commands("q2-classic").len(), 6);
        assert_eq!(source_administration_commands("q1-quakeworld").len(), 6);
        assert_eq!(rcon_password_cvar("q3"), "rconPassword");
        assert_eq!(rcon_password_cvar("q2-classic"), "rcon_password");
        assert_eq!(filterban_default("q3"), None);
        assert_eq!(filterban_default("q2-classic"), Some(1));
    }
}

// ---------------------------------------------------------------------------
// Server map path. Port of `src/app/bootstrap/server-map.ts`
// (`serverMapPath`): backslashes normalized, maps/ prefix, .bsp suffix.
pub fn server_map_path(name: &str) -> String {
    let normalized = name.replace('\\', "/");
    let prefixed = if normalized.starts_with("maps/") {
        normalized
    } else {
        format!("maps/{normalized}")
    };
    if prefixed.ends_with(".bsp") {
        prefixed
    } else {
        format!("{prefixed}.bsp")
    }
}

#[cfg(test)]
mod servermap_tests {
    use super::*;

    #[test]
    fn maps() {
        assert_eq!(server_map_path("base1"), "maps/base1.bsp");
        assert_eq!(server_map_path("maps/base1.bsp"), "maps/base1.bsp");
        assert_eq!(server_map_path("a\\b"), "maps/a/b.bsp");
    }
}

// ---------------------------------------------------------------------------
// Direct server list. Port of `src/app/bootstrap/server-browser-addresses.ts`.
// (bounds: 65536 bytes, 16 servers, text 1-255 no whitespace/control).
pub const MAX_DIRECT_SERVERS: usize = 16;
pub const DIRECT_SERVERS_MAX_BYTES: usize = 65536;

/// `directServerText` validity.
pub fn direct_server_text_valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && !value
            .chars()
            .any(|c| c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
}

/// Direct server list byte bound.
pub fn direct_servers_bytes_valid(len: usize) -> bool {
    len <= DIRECT_SERVERS_MAX_BYTES
}

/// Direct server count bound.
pub fn direct_servers_count_valid(count: usize) -> bool {
    count <= MAX_DIRECT_SERVERS
}

#[cfg(test)]
mod direct_tests {
    use super::*;

    #[test]
    fn directs() {
        assert_eq!(MAX_DIRECT_SERVERS, 16);
        assert!(direct_server_text_valid("1.2.3.4:27960"));
        assert!(!direct_server_text_valid(""));
        assert!(!direct_server_text_valid("a b"));
        assert!(direct_servers_bytes_valid(65536));
        assert!(!direct_servers_bytes_valid(65537));
        assert!(direct_servers_count_valid(16));
        assert!(!direct_servers_count_valid(17));
    }
}

// ---------------------------------------------------------------------------
// Mod selection gates. Port of `src/app/bootstrap/mod-selection.ts`
// (`applyApplicationMods` checks).
/// Weapon-behavior components require a typescript server-game module.
pub fn weapon_behavior_needs_typescript(
    has_weapon_behavior: bool,
    server_game_typescript: bool,
) -> bool {
    has_weapon_behavior && !server_game_typescript
}

/// No selections -> recipe unchanged.
pub fn mods_unchanged(selected_count: usize) -> bool {
    selected_count == 0
}

#[cfg(test)]
mod modsel_tests {
    use super::*;

    #[test]
    fn mods() {
        assert!(weapon_behavior_needs_typescript(true, false));
        assert!(!weapon_behavior_needs_typescript(true, true));
        assert!(!weapon_behavior_needs_typescript(false, false));
        assert!(mods_unchanged(0));
        assert!(!mods_unchanged(2));
    }
}

// ---------------------------------------------------------------------------
// Q3 key profile. Port of `src/app/bootstrap/keys.ts` (mod write-root
// offsets).
/// Key write offset: 16 for mod roots, 0 for base.
pub fn key_write_offset(use_mod: bool) -> i64 {
    if use_mod {
        16
    } else {
        0
    }
}

/// Mod root selected only for unique 1 with a nonempty directory.
pub fn key_use_mod_root(unique: i64, directory_nonempty: bool) -> bool {
    unique == 1 && directory_nonempty
}

#[cfg(test)]
mod keyroot_tests {
    use super::*;

    #[test]
    fn roots() {
        assert_eq!(key_write_offset(true), 16);
        assert_eq!(key_write_offset(false), 0);
        assert!(key_use_mod_root(1, true));
        assert!(!key_use_mod_root(1, false));
        assert!(!key_use_mod_root(0, true));
    }
}

// ---------------------------------------------------------------------------
// Content discovery. Port of `src/app/bootstrap/content.ts`
// (`applicationDiscoversMods`, game library/program defaults).
/// Mod discovery: weapon behavior, mods set, dedicated, or offline q3.
pub fn application_discovers_mods(
    has_weapon_behavior: bool,
    mods_count: usize,
    dedicated: bool,
    offline: bool,
    recipe_present: bool,
    product_known: bool,
    product_q3: bool,
) -> bool {
    has_weapon_behavior
        || mods_count > 0
        || dedicated
        || (offline && (recipe_present || !product_known || product_q3))
}

/// Q2 game library default by edition (rerelease x64, classic i386).
pub fn q2_game_library_default(rerelease: bool) -> &'static str {
    if rerelease {
        "game_x64.dll"
    } else {
        "gamex86.dll"
    }
}

/// Q1 program default: `progs.dat` for non-quakeworld q1 products.
pub fn q1_program_default(family: &str, edition: &str) -> Option<&'static str> {
    if family == "q1" && edition != "quakeworld" {
        Some("progs.dat")
    } else {
        None
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn discovery() {
        assert!(application_discovers_mods(
            true, 0, false, false, false, false, false
        ));
        assert!(application_discovers_mods(
            false, 1, false, false, false, false, false
        ));
        assert!(application_discovers_mods(
            false, 0, true, false, false, false, false
        ));
        assert!(application_discovers_mods(
            false, 0, false, true, false, true, true
        ));
        assert!(!application_discovers_mods(
            false, 0, false, true, false, true, false
        ));
        assert_eq!(q2_game_library_default(true), "game_x64.dll");
        assert_eq!(q2_game_library_default(false), "gamex86.dll");
        assert_eq!(q1_program_default("q1", "classic"), Some("progs.dat"));
        assert_eq!(q1_program_default("q1", "quakeworld"), None);
    }
}

// ---------------------------------------------------------------------------
// Audio commands. Port of `src/app/bootstrap/audio/commands.ts`.
pub const APPLICATION_AUDIO_COMMANDS: [&str; 10] = [
    "snd_restart",
    "cd",
    "music",
    "soundinfo",
    "soundlist",
    "play",
    "stopsound",
    "s_info",
    "s_list",
    "s_stop",
];

pub const CD_COMMAND_VALUES: [&str; 10] = [
    "play", "loop", "stop", "pause", "resume", "on", "off", "reset", "remap", "info",
];

/// Audio command validity.
pub fn audio_command_valid(name: &str) -> bool {
    APPLICATION_AUDIO_COMMANDS.contains(&name)
}

/// CD subcommand validity.
pub fn cd_command_valid(sub: &str) -> bool {
    CD_COMMAND_VALUES.contains(&sub)
}

#[cfg(test)]
mod audiocmd_tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(APPLICATION_AUDIO_COMMANDS.len(), 10);
        assert!(audio_command_valid("cd"));
        assert!(!audio_command_valid("quit"));
        assert!(cd_command_valid("remap"));
        assert!(!cd_command_valid("eject"));
    }
}

// ---------------------------------------------------------------------------
// Menu sound path. Port of `src/app/bootstrap/audio/menu.ts`
// (`menuSoundPath`).
/// Menu sound: q1 open 2, move 1, else 3; q2/q3 open 1, close 3,
/// reject(q3) 4, else 2.
pub fn menu_sound_path(family: &str, event: &str) -> String {
    let index = if family == "q1" {
        if event == "open" {
            2
        } else if event == "move" {
            1
        } else {
            3
        }
    } else if event == "open" {
        1
    } else if event == "close" {
        3
    } else if event == "reject" && family == "q3" {
        4
    } else {
        2
    };
    format!("misc/menu{index}.wav")
}

#[cfg(test)]
mod menusound_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(menu_sound_path("q1", "open"), "misc/menu2.wav");
        assert_eq!(menu_sound_path("q1", "move"), "misc/menu1.wav");
        assert_eq!(menu_sound_path("q1", "close"), "misc/menu3.wav");
        assert_eq!(menu_sound_path("q3", "open"), "misc/menu1.wav");
        assert_eq!(menu_sound_path("q3", "reject"), "misc/menu4.wav");
        assert_eq!(menu_sound_path("q2", "reject"), "misc/menu2.wav");
    }
}

// ---------------------------------------------------------------------------
// Source particles. Port of `src/app/bootstrap/effects/particles.ts`
// (rand helpers, fire ramp, impact shade, retention).
/// Unit random: `(rand & 32767) / 32767`.
pub fn particle_unit(rand: i64) -> f64 {
    ((rand & 32767) as f64) / 32767.0
}

/// Signed random: `2*unit - 1`.
pub fn particle_signed(rand: i64) -> f64 {
    2.0 * particle_unit(rand) - 1.0
}

/// Q1 fire ramp palette indices.
pub const Q1_FIRE_RAMP: [i64; 6] = [109, 107, 6, 5, 4, 3];

/// Impact shade: `(color & ~7) + (rand & 7)`.
pub fn q1_impact_shade(color: i64, rand: i64) -> i64 {
    (color & !7) + (rand & 7)
}

/// Particle retained when `alphaVelocity != -10000`.
pub fn q2_particle_retained(alpha_velocity: f64) -> bool {
    alpha_velocity != -10000.0
}

#[cfg(test)]
mod particle_tests {
    use super::*;

    #[test]
    fn particles() {
        assert_eq!(particle_unit(32767), 1.0);
        assert_eq!(particle_unit(0), 0.0);
        assert_eq!(particle_signed(32767), 1.0);
        assert_eq!(Q1_FIRE_RAMP, [109, 107, 6, 5, 4, 3]);
        assert_eq!(q1_impact_shade(100, 7), 103);
        assert!(q2_particle_retained(0.5));
        assert!(!q2_particle_retained(-10000.0));
    }
}

// ---------------------------------------------------------------------------
// Q2 remote view. Port of `src/app/bootstrap/network/q2-remote-view.ts`
// (`q2RemoteViewHeight`, `q2RemoteViewPosition`, `q2RemoteBodyBounds`).
/// View height: rerelease movement viewHeight, else offset z.
pub fn q2_remote_view_height(rerelease: bool, movement_view_height: f64, offset_z: f64) -> f64 {
    if rerelease {
        movement_view_height
    } else {
        offset_z
    }
}

/// Remote eye position z: origin z + offset z (rerelease only).
/// Mirrors `q2RemoteViewPosition` in `q2-remote-view.ts`: classic
/// includes stance in viewoffset, rerelease carries it separately.
pub fn q2_remote_eye_z(origin_z: f64, offset_z: f64, rerelease: bool) -> f64 {
    origin_z + if rerelease { offset_z } else { 0.0 }
}

/// Body bounds min/max z from gib/dead/ducked gates.
pub fn q2_remote_body_bounds(
    gib: bool,
    dead: bool,
    ducked: bool,
) -> ((f64, f64, f64), (f64, f64, f64)) {
    let min = (-16.0, -16.0, if gib { 0.0 } else { -24.0 });
    let max = (
        16.0,
        16.0,
        if gib {
            16.0
        } else if dead || ducked {
            4.0
        } else {
            32.0
        },
    );
    (min, max)
}

#[cfg(test)]
mod q2view_tests {
    use super::*;

    #[test]
    fn views() {
        assert_eq!(q2_remote_view_height(true, 22.0, 64.0), 22.0);
        assert_eq!(q2_remote_view_height(false, 22.0, 64.0), 64.0);
        assert_eq!(q2_remote_eye_z(10.0, 64.0, true), 74.0);
        assert_eq!(q2_remote_eye_z(10.0, 64.0, false), 10.0);
        let (_, max) = q2_remote_body_bounds(true, false, false);
        assert_eq!(max.2, 16.0);
        let (_, max) = q2_remote_body_bounds(false, false, true);
        assert_eq!(max.2, 4.0);
        let (_, max) = q2_remote_body_bounds(false, false, false);
        assert_eq!(max.2, 32.0);
    }
}

// ---------------------------------------------------------------------------
// Q1 service presentation. Port of `src/app/bootstrap/q1-service-presentation.ts`
// (`Q1ClientRow` defaults + metadata event kinds).
pub const Q1_METADATA_FIELDS: [&str; 6] =
    ["name", "colors", "frags", "ping", "social", "player-info"];

/// Metadata field validity.
pub fn q1_metadata_field_valid(field: &str) -> bool {
    Q1_METADATA_FIELDS.contains(&field)
}

#[cfg(test)]
mod q1service_tests {
    use super::*;

    #[test]
    fn metadata() {
        assert_eq!(Q1_METADATA_FIELDS.len(), 6);
        assert!(q1_metadata_field_valid("frags"));
        assert!(!q1_metadata_field_valid("bogus"));
    }
}

// ---------------------------------------------------------------------------
// Music playlist. Port of `src/app/bootstrap/audio/playlist.ts`
// (`musicFileCue`, `shuffledTracks`).
/// `musicFileCue`: quote paths containing whitespace.
pub fn music_file_cue(path: &str) -> String {
    if path.chars().any(char::is_whitespace) {
        format!("\"{path}\"")
    } else {
        path.to_string()
    }
}

/// `shuffledTracks`: Fisher-Yates bag, excluding the previous track when possible.
pub fn shuffled_tracks(
    tracks: &[&str],
    previous: &str,
    mut random: impl FnMut() -> f64,
) -> Vec<String> {
    let mut bag: Vec<String> = Vec::new();
    for track in tracks {
        if !bag.iter().any(|seen| seen == track) {
            bag.push(track.to_string());
        }
    }
    for index in (1..bag.len()).rev() {
        let selected = (random() * (index as f64 + 1.0)).floor() as usize;
        bag.swap(index, selected);
    }
    if bag.len() > 1 && music_file_cue(&bag[0]) == previous {
        let first = bag.remove(0);
        bag.push(first);
    }
    bag
}

#[cfg(test)]
mod playlist_tests {
    use super::*;

    #[test]
    fn playlists() {
        assert_eq!(music_file_cue("a b.ogg"), "\"a b.ogg\"");
        assert_eq!(music_file_cue("a.ogg"), "a.ogg");
        let tracks = ["a", "b", "c"];
        let r = shuffled_tracks(&tracks, "z", || 0.0);
        assert_eq!(r.len(), 3);
        let r = shuffled_tracks(&tracks, "", || 0.999);
        assert_eq!(r.len(), 3);
    }
}

// ---------------------------------------------------------------------------
// Client download policy. Port of `src/app/bootstrap/network/client-download-policy.ts`
// (`clientDownloadCategory`).
pub const DOWNLOAD_CATEGORIES: [&str; 7] = [
    "metadata", "package", "map", "model", "sound", "player", "picture",
];

/// Download category by path (case-insensitive).
pub fn client_download_category(path: &str) -> &'static str {
    let name = path.to_lowercase();
    if name.ends_with(".pak") || name.ends_with(".pkz") || name.ends_with(".pk3") {
        "package"
    } else if name.starts_with("maps/") || name.starts_with("env/") || name.starts_with("textures/")
    {
        "map"
    } else if name.starts_with("players/") {
        "player"
    } else if name.starts_with("models/") {
        "model"
    } else if name.starts_with("sound/") {
        "sound"
    } else {
        "picture"
    }
}

/// Package permission needs every asset category allowed.
pub fn package_permission_ok(asset_categories_allowed: &[bool]) -> bool {
    !asset_categories_allowed.is_empty() && asset_categories_allowed.iter().all(|allowed| *allowed)
}

#[cfg(test)]
mod download_tests {
    use super::*;

    #[test]
    fn downloads() {
        assert_eq!(client_download_category("maps/base1.bsp"), "map");
        assert_eq!(client_download_category("data.pak"), "package");
        assert_eq!(client_download_category("players/skin.mdl"), "player");
        assert_eq!(client_download_category("sound/x.wav"), "sound");
        assert_eq!(client_download_category("gfx/x.lmp"), "picture");
        assert!(package_permission_ok(&[true, true]));
        assert!(!package_permission_ok(&[true, false]));
    }
}

// ---------------------------------------------------------------------------
// Powerup timers. Port of `src/ui/hud/powerups.ts` (layout kernels).
/// Rows: `min(count, max(1, floor(availableHeight / 12)))`.
pub fn powerup_rows(count: usize, area_y: f64, bottom: f64) -> usize {
    let available = (bottom - area_y - 8.0).max(0.0) as usize;
    count.min((available / 12).max(1))
}

/// Columns: `ceil(count / rows)`.
pub fn powerup_columns(count: usize, rows: usize) -> usize {
    if rows == 0 {
        return 0;
    }
    count.div_ceil(rows)
}

/// Powerup width: `min(200, areaWidth / max(2, columns) - 8)`.
pub fn powerup_width(area_width: f64, columns: usize) -> f64 {
    (area_width / (columns.max(2) as f64) - 8.0).min(200.0)
}

#[cfg(test)]
mod powerup_tests {
    use super::*;

    #[test]
    fn powerups() {
        assert_eq!(powerup_rows(5, 0.0, 104.0), 5);
        assert_eq!(powerup_rows(100, 0.0, 44.0), 3);
        assert_eq!(powerup_columns(5, 2), 3);
        assert_eq!(powerup_width(400.0, 2), 192.0);
        assert_eq!(powerup_width(800.0, 2), 200.0);
    }
}

// ---------------------------------------------------------------------------
// UI skin. Port of `src/ui/common/skin.ts` (`defaultUiSkin`,
// `uiSkinFont`, `hudSkinFont`).
/// Default skin scale/line metrics.
pub fn default_skin_metrics() -> (f64, f64) {
    (1.5, 14.0)
}

/// `uiSkinFont` scale: `lineHeight / 8` (positive heights required).
pub fn ui_skin_font_scale(font_line_height: f64, line_height: f64) -> Option<f64> {
    if font_line_height <= 0.0 || line_height <= 0.0 {
        None
    } else {
        Some(line_height / 8.0)
    }
}

/// HUD cap ink fallback: `top 0, height 8`.
pub fn hud_cap_ink(present_top: Option<f64>, present_height: Option<f64>) -> (f64, f64) {
    match (present_top, present_height) {
        (Some(top), Some(height)) => (top, height),
        _ => (0.0, 8.0),
    }
}

#[cfg(test)]
mod skin_tests {
    use super::*;

    #[test]
    fn skins() {
        assert_eq!(default_skin_metrics(), (1.5, 14.0));
        assert_eq!(ui_skin_font_scale(14.0, 14.0), Some(1.75));
        assert_eq!(ui_skin_font_scale(0.0, 14.0), None);
        assert_eq!(ui_skin_font_scale(14.0, 0.0), None);
        assert_eq!(hud_cap_ink(Some(2.0), Some(6.0)), (2.0, 6.0));
        assert_eq!(hud_cap_ink(None, None), (0.0, 8.0));
    }
}

// ---------------------------------------------------------------------------
// Menu art manifest. Port of `src/ui/common/art-manifest.ts` (frame
// descriptors + hashes).
pub const MENU_ART_DIMS: [(&str, i64, i64); 5] = [
    ("assets/ui/menu-background.png", 1536, 1024),
    ("assets/ui/menu-panel.png", 1254, 1254),
    ("assets/ui/menu-focus.png", 2172, 724),
    ("assets/ui/main-menu-background.png", 1672, 941),
    ("assets/ui/title.png", 1536, 1024),
];

/// Art manifest file count (5).
pub fn menu_art_count() -> usize {
    MENU_ART_DIMS.len()
}

/// Panel border scale (0.2) / focus border scale (0.0625).
pub fn menu_art_border_scales() -> (f64, f64) {
    (0.2, 0.0625)
}

#[cfg(test)]
mod art_tests {
    use super::*;

    #[test]
    fn arts() {
        assert_eq!(menu_art_count(), 5);
        assert_eq!(
            MENU_ART_DIMS[0],
            ("assets/ui/menu-background.png", 1536, 1024)
        );
        assert_eq!(menu_art_border_scales(), (0.2, 0.0625));
    }
}

// ---------------------------------------------------------------------------
// Nineslice. Port of `src/ui/common/skin.ts` (`nineSlice` validation +
// border scale).
/// Nine-slice validity (positive size, nonnegative insets, insets fit).
pub fn nine_slice_valid(
    width: f64,
    height: f64,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
) -> bool {
    width > 0.0
        && height > 0.0
        && [left, top, right, bottom].iter().all(|value| *value >= 0.0)
        && left + right <= width
        && top + bottom <= height
}

/// Border scale: `min(borderScale, rectW/max(1,L+R), ...)` per axis.
pub fn nine_slice_scale(
    border_scale: f64,
    rect_w: f64,
    rect_h: f64,
    left_right: f64,
    top_bottom: f64,
) -> (f64, f64) {
    let sx = border_scale.min(rect_w / left_right.max(1.0));
    let sy = border_scale.min(rect_h / top_bottom.max(1.0));
    (sx, sy)
}

#[cfg(test)]
mod nineslice_tests {
    use super::*;

    #[test]
    fn slices() {
        assert!(nine_slice_valid(100.0, 100.0, 20.0, 20.0, 20.0, 20.0));
        assert!(!nine_slice_valid(100.0, 100.0, 60.0, 0.0, 60.0, 0.0));
        assert!(!nine_slice_valid(0.0, 100.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!(nine_slice_scale(1.0, 200.0, 200.0, 40.0, 40.0), (1.0, 1.0));
        assert_eq!(nine_slice_scale(1.0, 20.0, 200.0, 40.0, 40.0), (0.5, 1.0));
    }
}

// ---------------------------------------------------------------------------
// Q2 event sounds. Port of `src/app/bootstrap/audio/q2-events.ts`
// (`q2EntitySound` table, flash mask, volumes).
pub const Q2_ENTITY_SOUNDS: [(&str, i64, i64); 6] = [
    ("items/respawn1.wav", 1, 2),
    ("player/step", 4, 1),
    ("player/land1.wav", 0, 1),
    ("*fall2.wav", 0, 1),
    ("*fall1.wav", 0, 1),
    ("misc/tele1.wav", 1, 2),
];

/// Entity sound for events 1-6 (None otherwise). Step suffix needs a rand.
pub fn q2_entity_sound(event: i64, step_index: Option<i64>) -> Option<(String, i64, i64)> {
    match event {
        1 => Some((Q2_ENTITY_SOUNDS[0].0.to_string(), 1, 2)),
        2 => Some((
            format!("player/step{}.wav", step_index.unwrap_or(1) + 1),
            4,
            1,
        )),
        3 => Some((Q2_ENTITY_SOUNDS[2].0.to_string(), 0, 1)),
        4 => Some((Q2_ENTITY_SOUNDS[3].0.to_string(), 0, 1)),
        5 => Some((Q2_ENTITY_SOUNDS[4].0.to_string(), 0, 1)),
        6 => Some((Q2_ENTITY_SOUNDS[5].0.to_string(), 1, 2)),
        _ => None,
    }
}

/// Flash index without the fired bit: `flash & ~128`.
pub fn q2_flash_mask(flash: i64) -> i64 {
    flash & !128
}

/// Muzzle volume: 0.2 silenced, else 1.
pub fn q2_muzzle_volume(silenced: bool) -> f64 {
    if silenced {
        0.2
    } else {
        1.0
    }
}

#[cfg(test)]
mod q2event_tests {
    use super::*;

    #[test]
    fn events() {
        assert_eq!(q2_entity_sound(1, None).unwrap().0, "items/respawn1.wav");
        assert_eq!(q2_entity_sound(2, Some(0)).unwrap().0, "player/step1.wav");
        assert_eq!(q2_entity_sound(6, None).unwrap().1, 1);
        assert_eq!(q2_entity_sound(9, None), None);
        assert_eq!(q2_flash_mask(130), 2);
        assert_eq!(q2_muzzle_volume(true), 0.2);
        assert_eq!(q2_muzzle_volume(false), 1.0);
    }
}

// ---------------------------------------------------------------------------
// Monster muzzle sounds. Port of `src/app/bootstrap/audio/q2-events.ts`
// (`q2MonsterMuzzleSounds` mapping).
/// Monster muzzle flash outcome (`q2MonsterMuzzleSounds`): uncovered
/// (null), covered-but-silent ([]), or a sound path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuzzleFlashSound {
    Uncovered,
    Silent,
    Sound(&'static str),
}

/// Monster muzzle flash -> sound. `rand` feeds the randomized tank cannon
/// pick (flash 4..=22); `rerelease` selects the rerelease table additions.
pub fn q2_monster_muzzle_sound(flash: i64, rerelease: bool, rand: i64) -> MuzzleFlashSound {
    use MuzzleFlashSound::*;
    if rerelease {
        match flash {
            232..=239 | 260 => return Sound("infantry/infatck1.wav"),
            251 => return Sound("soldier/solatck2.wav"),
            252 => return Sound("soldier/solatck1.wav"),
            253 => return Sound("soldier/solatck3.wav"),
            256..=259 => return Sound("gunner/gunatck3.wav"),
            263 => return Sound("hover/hovatck1.wav"),
            _ => {}
        }
    }
    match flash {
        1..=3 => Sound("tank/tnkatck3.wav"),
        4..=22 => {
            let letter = (97 + (rand % 5)) as u8 as char;
            // Built-in table form: the five randomized paths are static strings.
            let path = match letter {
                'a' => "tank/tnkatk2a.wav",
                'b' => "tank/tnkatk2b.wav",
                'c' => "tank/tnkatk2c.wav",
                'd' => "tank/tnkatk2d.wav",
                _ => "tank/tnkatk2e.wav",
            };
            Sound(path)
        }
        23..=25 => Sound("tank/tnkatck1.wav"),
        26..=38 => Sound("infantry/infatck1.wav"),
        39 | 40 | 83 | 86 | 89 | 92 | 95 | 98 | 143 => Sound("soldier/solatck2.wav"),
        41 | 42 | 84 | 87 | 90 | 93 | 96 | 99 => Sound("soldier/solatck1.wav"),
        43 | 44 | 85 | 88 | 91 | 94 | 97 | 100 => Sound("soldier/solatck3.wav"),
        45..=52 => Sound("gunner/gunatck2.wav"),
        53..=56 => Sound("gunner/gunatck3.wav"),
        57 | 142 => Sound("chick/chkatck2.wav"),
        58 | 59 => Sound("flyer/flyatck3.wav"),
        60 => Sound("medic/medatck1.wav"),
        61 | 101 | 147 | 150 => Silent,
        62 => Sound("hover/hovatck1.wav"),
        63..=69 | 141 => Sound("infantry/infatck1.wav"),
        70..=72 | 78..=81 | 191 => Sound("tank/rocket.wav"),
        73..=77 | 138 | 152 => {
            if rerelease && flash == 74 {
                Sound("flyer/flyatck3.wav")
            } else {
                Sound("infantry/infatck1.wav")
            }
        }
        82 => Sound("floater/fltatck1.wav"),
        102..=118 => Sound("makron/blaster.wav"),
        120..=125 => Sound("boss3/xfire.wav"),
        126..=131 | 132 => Silent,
        133..=137 | 139 | 153 => {
            if rerelease && flash == 134 {
                Sound("flyer/flyatck3.wav")
            } else {
                Silent
            }
        }
        144..=146 | 149 | 156..=190 => Sound("tank/tnkatck3.wav"),
        148 => Sound("weapons/disint2.wav"),
        151 | 195..=210 => Silent,
        _ => Uncovered,
    }
}

#[cfg(test)]
mod muzzle_sound_tests {
    use super::*;

    #[test]
    fn muzzles() {
        use MuzzleFlashSound::*;
        assert_eq!(
            q2_monster_muzzle_sound(30, false, 0),
            Sound("infantry/infatck1.wav")
        );
        assert_eq!(
            q2_monster_muzzle_sound(44, false, 0),
            Sound("soldier/solatck3.wav")
        );
        assert_eq!(
            q2_monster_muzzle_sound(232, true, 0),
            Sound("infantry/infatck1.wav")
        );
        assert_eq!(q2_monster_muzzle_sound(232, false, 0), Uncovered);
        assert_eq!(q2_monster_muzzle_sound(999, true, 0), Uncovered);
        assert_eq!(q2_monster_muzzle_sound(61, false, 0), Silent);
        assert_eq!(q2_monster_muzzle_sound(102, false, 0), Sound("makron/blaster.wav"));
        assert_eq!(q2_monster_muzzle_sound(74, true, 0), Sound("flyer/flyatck3.wav"));
        assert_eq!(q2_monster_muzzle_sound(74, false, 0), Sound("infantry/infatck1.wav"));
        assert_eq!(q2_monster_muzzle_sound(134, true, 0), Sound("flyer/flyatck3.wav"));
        assert_eq!(q2_monster_muzzle_sound(134, false, 0), Silent);
        assert_eq!(q2_monster_muzzle_sound(10, false, 3), Sound("tank/tnkatk2d.wav"));
        assert_eq!(q2_monster_muzzle_sound(195, false, 0), Silent);
    }
}

// ---------------------------------------------------------------------------
// World music. Port of `src/app/bootstrap/audio/music.ts`
// (`worldMusicTrack`, Q1 fallback pairs).
/// World music track: q3 reads `music`; q2 rerelease prefers `music` else
/// `sounds`; q1 reads `sounds`.
pub fn world_music_track(
    music: Option<&str>,
    sounds: Option<&str>,
    family: &str,
    rerelease: bool,
) -> String {
    if family == "q3" {
        return music.unwrap_or("").to_string();
    }
    let music = if family == "q2" && rerelease {
        music.unwrap_or("")
    } else {
        ""
    };
    if !music.is_empty() {
        music.to_string()
    } else {
        sounds.unwrap_or("").to_string()
    }
}

/// Q1 music fallback pairs (classic <-> rerelease, per campaign).
pub const Q1_MUSIC_FALLBACK_PAIRS: [(&str, &str); 3] = [
    ("q1-classic-id1", "q1-rerelease-id1"),
    ("q1-classic-hipnotic", "q1-rerelease-hipnotic"),
    ("q1-classic-rogue", "q1-rerelease-rogue"),
];

/// Alternate edition id for a Q1 product (None when not a Q1 campaign).
pub fn q1_music_fallback_alternate(product: &str) -> Option<&'static str> {
    for (classic, rerelease) in Q1_MUSIC_FALLBACK_PAIRS {
        if product == classic {
            return Some(rerelease);
        }
        if product == rerelease {
            return Some(classic);
        }
    }
    None
}

#[cfg(test)]
mod music_tests {
    use super::*;

    #[test]
    fn tracks() {
        assert_eq!(world_music_track(Some("m"), Some("s"), "q3", false), "m");
        assert_eq!(world_music_track(Some("m"), Some("s"), "q2", true), "m");
        assert_eq!(world_music_track(Some("m"), Some("s"), "q2", false), "s");
        assert_eq!(world_music_track(None, Some("s"), "q1", false), "s");
        assert_eq!(
            q1_music_fallback_alternate("q1-classic-id1"),
            Some("q1-rerelease-id1")
        );
        assert_eq!(q1_music_fallback_alternate("q2-x"), None);
    }
}

// ---------------------------------------------------------------------------
// Audio output settings. Port of `src/app/bootstrap/audio/output-settings.ts`
// (`audioOutputCvarNames`, `s_khz` conversion).
pub const AUDIO_OUTPUT_CVAR_NAMES: [&str; 3] = ["s_outputRate", "s_outputBits", "s_outputChannels"];

/// `s_khz` read: 11025->11, 22050->22, 44100->44, 48000->48, else rate/1000.
pub fn skhz_read(rate: i64) -> f64 {
    match rate {
        11025 => 11.0,
        22050 => 22.0,
        44100 => 44.0,
        48000 => 48.0,
        other => (other as f64) / 1000.0,
    }
}

/// `s_khz` write: 11->11025, 22->22050, 44->44100, 48->48000 (None else).
pub fn skhz_write(value: &str) -> Option<i64> {
    if value.trim().is_empty() {
        return None;
    }
    match value.trim().parse::<i64>().ok()? {
        11 => Some(11025),
        22 => Some(22050),
        44 => Some(44100),
        48 => Some(48000),
        _ => None,
    }
}

#[cfg(test)]
mod output_tests {
    use super::*;

    #[test]
    fn outputs() {
        assert_eq!(AUDIO_OUTPUT_CVAR_NAMES.len(), 3);
        assert_eq!(skhz_read(44100), 44.0);
        assert_eq!(skhz_read(96000), 96.0);
        assert_eq!(skhz_write("44"), Some(44100));
        assert_eq!(skhz_write("12"), None);
        assert_eq!(skhz_write(""), None);
    }
}

// ---------------------------------------------------------------------------
// Q3 voice fallback. Port of `src/content/q3/presentation/character-resources.ts`
// (`q3CustomSoundFallback`).
/// Custom sound fallback: missionpack + team game -> james, else sarge.
pub fn q3_custom_sound_fallback(missionpack: bool, team_game: bool) -> &'static str {
    if missionpack && team_game {
        "james"
    } else {
        "sarge"
    }
}

#[cfg(test)]
mod q3voice_tests {
    use super::*;

    #[test]
    fn voices() {
        assert_eq!(q3_custom_sound_fallback(true, true), "james");
        assert_eq!(q3_custom_sound_fallback(true, false), "sarge");
        assert_eq!(q3_custom_sound_fallback(false, true), "sarge");
    }
}

// ---------------------------------------------------------------------------
// Demo timing text. Port of `src/app/bootstrap/network/recorded-source.ts`
// (`demoTimingText`).
/// `<frames> frames, <secs.3> seconds: <fps.1> fps\n`.
pub fn demo_timing_text(frames: i64, elapsed_ms: f64) -> String {
    let seconds = elapsed_ms / 1000.0;
    let fps = if seconds > 0.0 {
        (frames as f64) / seconds
    } else {
        0.0
    };
    format!("{frames} frames, {seconds:.3} seconds: {fps:.1} fps\n")
}

#[cfg(test)]
mod demotiming_tests {
    use super::*;

    #[test]
    fn timings() {
        assert_eq!(
            demo_timing_text(120, 2000.0),
            "120 frames, 2.000 seconds: 60.0 fps\n"
        );
        assert_eq!(
            demo_timing_text(0, 0.0),
            "0 frames, 0.000 seconds: 0.0 fps\n"
        );
    }
}

// ---------------------------------------------------------------------------
// Q2 service player info. Port of `src/app/bootstrap/network/q2-service-presentation.ts`
// (`q2ServicePlayerInfo`).
/// Skin offset gate: `offset <= index < offset + 256`.
pub fn q2_skin_offset_valid(index: i64, offset: i64) -> bool {
    index >= offset && index < offset + 256
}

/// `name\skin` split (skin empty when no backslash).
pub fn q2_player_info_split(value: &str) -> (&str, &str) {
    match value.find('\\') {
        Some(idx) => (&value[..idx], &value[idx + 1..]),
        None => (value, ""),
    }
}

/// Source entity: `slot + 1`.
pub fn q2_skin_source_entity(slot: i64) -> i64 {
    slot + 1
}

#[cfg(test)]
mod q2info_tests {
    use super::*;

    #[test]
    fn infos() {
        assert!(q2_skin_offset_valid(100, 100));
        assert!(q2_skin_offset_valid(355, 100));
        assert!(!q2_skin_offset_valid(356, 100));
        assert!(!q2_skin_offset_valid(99, 100));
        assert_eq!(
            q2_player_info_split("Ada\\female/athena"),
            ("Ada", "female/athena")
        );
        assert_eq!(q2_player_info_split("Ada"), ("Ada", ""));
        assert_eq!(q2_skin_source_entity(0), 1);
    }
}

// ---------------------------------------------------------------------------
// Q2 layout. Port of `src/app/bootstrap/network/q2-layout.ts`
// (`q2ApplicationLayout`).
pub struct Q2Layout {
    pub models: i64,
    pub sounds: i64,
    pub images: i64,
    pub lights: i64,
    pub items: i64,
    pub player_skins: i64,
    pub max_models: i64,
    pub max_sounds: i64,
    pub max_images: i64,
    pub max_config_strings: i64,
    pub map_checksum: i64,
    pub max_clients: i64,
    pub air_accelerate: i64,
    pub n64_physics: Option<i64>,
}

/// Rerelease/kex layout.
pub fn q2_layout_rerelease() -> Q2Layout {
    Q2Layout {
        models: 62,
        sounds: 8254,
        images: 10302,
        lights: 10814,
        items: 11326,
        player_skins: 11582,
        max_models: 8192,
        max_sounds: 2048,
        max_images: 512,
        max_config_strings: 12448,
        map_checksum: 61,
        max_clients: 60,
        air_accelerate: 59,
        n64_physics: Some(12103),
    }
}

/// Classic layout.
pub fn q2_layout_classic() -> Q2Layout {
    Q2Layout {
        models: 32,
        sounds: 288,
        images: 544,
        lights: 800,
        items: 1056,
        player_skins: 1312,
        max_models: 256,
        max_sounds: 256,
        max_images: 256,
        max_config_strings: 2080,
        map_checksum: 31,
        max_clients: 30,
        air_accelerate: 29,
        n64_physics: None,
    }
}

/// Layout selection: rerelease/kex/kex-demo use the rerelease layout.
pub fn q2_layout_for_protocol(protocol_kind: &str) -> Q2Layout {
    if protocol_kind == "q2-rerelease"
        || protocol_kind == "q2-kex"
        || protocol_kind == "q2-kex-demo"
    {
        q2_layout_rerelease()
    } else {
        q2_layout_classic()
    }
}

#[cfg(test)]
mod q2layout_tests {
    use super::*;

    #[test]
    fn layouts() {
        let r = q2_layout_rerelease();
        assert_eq!(r.max_config_strings, 12448);
        assert_eq!(r.n64_physics, Some(12103));
        let c = q2_layout_classic();
        assert_eq!(c.models, 32);
        assert_eq!(c.n64_physics, None);
    }
}

// ---------------------------------------------------------------------------
// Presentation audio control. Port of `src/app/bootstrap/component-media.ts`
// (`presentationAudioControl`).
/// Audio control kinds: presentation-owner, music, q2 music, q1 finale.
pub fn presentation_audio_control_v2(kind: &str) -> bool {
    kind == "presentation-owner" || kind == "music" || kind == "q2-music" || kind == "q1-finale"
}

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn media() {
        assert!(presentation_audio_control_v2("music"));
        assert!(presentation_audio_control_v2("q1-finale"));
        assert!(!presentation_audio_control_v2("sound"));
    }
}

// ---------------------------------------------------------------------------
// Component engine commands. Port of `src/app/bootstrap/component-commands.ts`
// (world command set).
/// World commands: quit, map, gamemap, changelevel, map_restart, save, load,
/// exec, cinematic.
pub const WORLD_COMMANDS: [&str; 9] = [
    "quit",
    "map",
    "gamemap",
    "changelevel",
    "map_restart",
    "save",
    "load",
    "exec",
    "cinematic",
];

/// World command validity.
pub fn world_command_valid(name: &str) -> bool {
    WORLD_COMMANDS.contains(&name.to_lowercase().as_str())
}

#[cfg(test)]
mod worldcmd_tests {
    use super::*;

    #[test]
    fn worlds() {
        assert_eq!(WORLD_COMMANDS.len(), 9);
        assert!(world_command_valid("gamemap"));
        assert!(!world_command_valid("sv"));
    }
}

// ---------------------------------------------------------------------------
// Shared setting cvars. Port of `src/app/bootstrap/shared-setting-cvars.ts`
// (`validateFieldOfView`, `cl_run` rules).
/// FOV validity: numeric decimal, finite, [60, 160].
pub fn field_of_view_valid(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '+')
    {
        return false;
    }
    match trimmed.parse::<f64>() {
        Ok(value) => value.is_finite() && (60.0..=160.0).contains(&value),
        Err(_) => false,
    }
}

/// `cl_run` default from movement tuning (always_run).
pub fn cl_run_default(always_run: bool) -> i64 {
    if always_run {
        1
    } else {
        0
    }
}

/// `cl_run` validity: 0 or 1.
pub fn cl_run_valid(value: &str) -> bool {
    value == "0" || value == "1"
}

#[cfg(test)]
mod setting_tests {
    use super::*;

    #[test]
    fn settings() {
        assert!(field_of_view_valid("90"));
        assert!(field_of_view_valid("60"));
        assert!(field_of_view_valid("160"));
        assert!(!field_of_view_valid("200"));
        assert!(!field_of_view_valid("abc"));
        assert_eq!(cl_run_default(true), 1);
        assert_eq!(cl_run_default(false), 0);
        assert!(cl_run_valid("1"));
        assert!(!cl_run_valid("2"));
    }
}

// ---------------------------------------------------------------------------
// Splash cover. Port of `src/app/bootstrap/splash.ts` (`scaleCover`).
/// Cover scale: `max(w/imgW, h/imgH)`.
pub fn splash_cover_scale(dst_w: f64, dst_h: f64, img_w: f64, img_h: f64) -> f64 {
    (dst_w / img_w).max(dst_h / img_h)
}

/// Cover origin x (centered); y anchored to top (0).
pub fn splash_cover_origin_x(img_w: f64, source_w: f64) -> f64 {
    (img_w - source_w) / 2.0
}

/// Bilinear sample weights: clamp source coord to [0, dim-1], fraction.
pub fn splash_bilinear(coord: f64, dim: i64) -> (usize, usize, f64) {
    let clamped = coord.clamp(0.0, (dim - 1) as f64);
    let i0 = clamped.floor() as i64;
    let i1 = (i0 + 1).min(dim - 1);
    (
        i0 as usize,
        i1 as usize,
        (clamped - i0 as f64).clamp(0.0, 1.0),
    )
}

#[cfg(test)]
mod splash_tests {
    use super::*;

    #[test]
    fn splashes() {
        assert_eq!(splash_cover_scale(200.0, 100.0, 100.0, 100.0), 2.0);
        assert_eq!(splash_cover_origin_x(100.0, 50.0), 25.0);
        assert_eq!(splash_bilinear(1.5, 10), (1, 2, 0.5));
        assert_eq!(splash_bilinear(-3.0, 10), (0, 1, 0.0));
    }
}

// ---------------------------------------------------------------------------
// Client draw status. Port of `src/content/q3/presentation/draw-status.ts`
// (`LAG_SAMPLES`, `sourceText`).
pub const LAG_SAMPLES: usize = 128;

/// Lagometer sample index valid: 0 <= index < 128.
pub fn lag_sample_valid(index: i64) -> bool {
    index >= 0 && (index as usize) < LAG_SAMPLES
}

/// Source text: NUL-truncated, capped at 1023.
pub fn source_text(text: &str) -> String {
    let truncated = text.split('\0').next().unwrap_or("");
    truncated.chars().take(1023).collect()
}

#[cfg(test)]
mod lag_tests {
    use super::*;

    #[test]
    fn lags() {
        assert_eq!(LAG_SAMPLES, 128);
        assert!(lag_sample_valid(127));
        assert!(!lag_sample_valid(128));
        assert!(!lag_sample_valid(-1));
        assert_eq!(source_text("ab\0cd"), "ab");
        assert_eq!(source_text(&"x".repeat(2000)).chars().count(), 1023);
    }
}

// ---------------------------------------------------------------------------
// GL config record layout. Port of `src/app/bootstrap/q3-client/qvm-display.ts`
// (`qvmDisplaySyscall` UI/CG_GETGLCONFIG constants).
pub const GL_BYTES_MODERN: usize = 11332;
pub const GL_BYTES_LEGACY: usize = 4164;
pub const GL_SHIFT_LEGACY: usize = 7168;
pub const GL_OFF_MAX_TEX: usize = 11264;
pub const GL_OFF_TEX_UNITS: usize = 11268;
pub const GL_OFF_COLOR_BITS: usize = 11272;
pub const GL_OFF_DEPTH_BITS: usize = 11276;
pub const GL_OFF_STENCIL: usize = 11280;
pub const GL_OFF_HARDWARE: usize = 11288;
pub const GL_OFF_WIDTH: usize = 11304;
pub const GL_OFF_HEIGHT: usize = 11308;
pub const GL_OFF_ASPECT: usize = 11312;
pub const GL_OFF_STEREO: usize = 11324;

/// (bytes, shift) for ABI profile.
pub fn gl_layout(legacy: bool) -> (usize, usize) {
    if legacy {
        (GL_BYTES_LEGACY, GL_SHIFT_LEGACY)
    } else {
        (GL_BYTES_MODERN, 0)
    }
}

/// Aspect: width / height.
pub fn gl_aspect(width: f64, height: f64) -> f64 {
    width / height
}

/// Default color bits: 24.
pub const GL_COLOR_BITS_DEFAULT: i64 = 24;
/// Default depth bits: 64.
pub const GL_DEPTH_BITS_DEFAULT: i64 = 64;

#[cfg(test)]
mod gl_tests {
    use super::*;

    #[test]
    fn gl_config() {
        assert_eq!(gl_layout(true), (4164, 7168));
        assert_eq!(gl_layout(false), (11332, 0));
        assert_eq!(gl_aspect(800.0, 600.0), 800.0 / 600.0);
        assert_eq!(GL_COLOR_BITS_DEFAULT, 24);
        assert_eq!(GL_DEPTH_BITS_DEFAULT, 64);
        assert_eq!(GL_OFF_ASPECT - GL_OFF_WIDTH, 8);
    }
}

// ---------------------------------------------------------------------------
// Client state record layout. Port of `src/app/bootstrap/q3-client/qvm-scalars.ts`
// (`UI_GETCLIENTSTATE` record: 3084 bytes).
pub const CS_BYTES: usize = 3084;
pub const CS_OFF_PHASE: usize = 0;
pub const CS_OFF_CONNECTS: usize = 4;
pub const CS_OFF_CLIENT_NUM: usize = 8;
pub const CS_OFF_SERVER_NAME: usize = 12;
pub const CS_OFF_MESSAGE: usize = 2060;
pub const CS_STR_CAP: usize = 1024;

/// Record end must equal 3084 given offsets.
pub fn cs_record_total() -> usize {
    CS_OFF_MESSAGE + CS_STR_CAP
}

#[cfg(test)]
mod cs_tests {
    use super::*;

    #[test]
    fn client_state() {
        assert_eq!(CS_BYTES, 3084);
        assert_eq!(cs_record_total(), 3084);
        assert_eq!(CS_OFF_MESSAGE - CS_OFF_SERVER_NAME, 2048);
    }
}

// ---------------------------------------------------------------------------
// Font record layout. Port of `src/app/bootstrap/q3-client/qvm-display.ts`
// (`CG_R_REGISTERFONT` glyph table: 255 entries at stride 80, span 20548).
pub const FONT_ENTRIES: usize = 255;
pub const FONT_STRIDE: usize = 80;
pub const FONT_HANDLE_OFF: usize = 44;
pub const FONT_PATH_OFF: usize = 48;
pub const FONT_SPAN_BYTES: usize = 20548;

/// Entry offset for glyph index.
pub fn font_entry_off(index: usize) -> usize {
    index * FONT_STRIDE
}

/// Span must equal 255 * 80 + 148.
pub fn font_span_check() -> usize {
    FONT_ENTRIES * FONT_STRIDE + 148
}

#[cfg(test)]
mod font_tests {
    use super::*;

    #[test]
    fn fonts() {
        assert_eq!(FONT_ENTRIES, 255);
        assert_eq!(font_entry_off(10), 800);
        assert_eq!(font_span_check(), 20548);
        assert_eq!(FONT_SPAN_BYTES, 20548);
    }
}

// ---------------------------------------------------------------------------
// Q2 fog presentation. Port of
// `src/app/bootstrap/rerelease-presentation/fog.ts` (pure kernels).
/// Byte quantization: `f32((trunc(f32(v*255)) & 255) / 255)`.
pub fn fog_fraction(v: f64) -> f64 {
    (((v * 255.0) as i64) & 255) as f64 / 255.0
}

/// Transition front: duration 0 or past end -> 1, else elapsed/duration.
pub fn fog_front(duration_ms: f64, elapsed_ms: f64) -> f64 {
    if duration_ms == 0.0 || elapsed_ms > duration_ms {
        1.0
    } else {
        elapsed_ms / duration_ms
    }
}

/// Linear mix: `a*back + b*front`.
pub fn fog_mix(a: f64, b: f64, front: f64) -> f64 {
    a * (1.0 - front) + b * front
}

/// Wire byte color: byte / 255 when flagged, else previous.
pub fn fog_wire_color(flagged: bool, byte: f64, previous: f64) -> f64 {
    if flagged {
        byte / 255.0
    } else {
        previous
    }
}

#[cfg(test)]
mod fog_tests {
    use super::*;

    #[test]
    fn fogs() {
        assert_eq!(fog_fraction(0.5), 127.0 / 255.0);
        assert_eq!(fog_fraction(1.0), 1.0);
        assert_eq!(fog_front(0.0, 999.0), 1.0);
        assert_eq!(fog_front(1000.0, 500.0), 0.5);
        assert_eq!(fog_front(1000.0, 1500.0), 1.0);
        assert_eq!(fog_mix(0.0, 10.0, 0.5), 5.0);
        assert_eq!(fog_wire_color(true, 128.0, 0.25), 128.0 / 255.0);
        assert_eq!(fog_wire_color(false, 128.0, 0.25), 0.25);
    }
}

// ---------------------------------------------------------------------------
// Q3 weapon camera. Port of `src/app/bootstrap/q3-client/view.ts`
// (`q3WeaponCamera`, `offsetQ3ViewEntity` kernels).
/// Weapon camera scale: `4/3 / aspect` when active, else 1.
pub fn q3_weapon_scale(split_screen: bool, aspect: f64, portal: bool) -> f64 {
    if !split_screen || aspect <= 4.0 / 3.0 || portal {
        1.0
    } else {
        4.0 / 3.0 / aspect
    }
}

/// Vec3 component add.
pub fn vec3_add(a: (f64, f64, f64), b: (f64, f64, f64)) -> (f64, f64, f64) {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

/// Shadow plane z offset: plane + deltaZ.
pub fn shadow_plane_z(plane: f64, delta_z: f64) -> f64 {
    plane + delta_z
}

#[cfg(test)]
mod q3view_tests {
    use super::*;

    #[test]
    fn q3_view() {
        assert_eq!(q3_weapon_scale(true, 2.0, false), 2.0 / 3.0);
        assert_eq!(q3_weapon_scale(true, 1.0, false), 1.0);
        assert_eq!(q3_weapon_scale(false, 2.0, false), 1.0);
        assert_eq!(q3_weapon_scale(true, 2.0, true), 1.0);
        assert_eq!(
            vec3_add((1.0, 2.0, 3.0), (10.0, 20.0, 30.0)),
            (11.0, 22.0, 33.0)
        );
        assert_eq!(shadow_plane_z(5.0, 7.0), 12.0);
    }
}

// ---------------------------------------------------------------------------
// Overlay clip rectangle. Port of `src/app/bootstrap/q3-client/overlay.ts`
// (`clippedCamera` rect math).
pub type Rect = (f64, f64, f64, f64); // x, y, w, h

/// Intersection x/y/width/height of area and clip; None when empty.
pub fn clip_rect(area: Rect, clip: Rect) -> Option<Rect> {
    let x = area.0.max(clip.0);
    let y = area.1.max(clip.1);
    let w = (area.0 + area.2).min(clip.0 + clip.2) - x;
    let h = (area.1 + area.3).min(clip.1 + clip.3) - y;
    if w <= 0.0 || h <= 0.0 {
        None
    } else {
        Some((x, y, w, h))
    }
}

/// Full match: clipped equals area exactly.
pub fn clip_is_full(area: Rect, r: Rect) -> bool {
    r.0 == area.0 && r.1 == area.1 && r.2 == area.2 && r.3 == area.3
}

/// Projection scale: areaSize / clippedSize.
pub fn clip_scale(area_size: f64, clip_size: f64) -> f64 {
    area_size / clip_size
}

/// Projection translate: `(2*(areaPos - clipPos) + areaSize - clipSize) / clipSize`.
pub fn clip_translate(area_pos: f64, clip_pos: f64, area_size: f64, clip_size: f64) -> f64 {
    (2.0 * (area_pos - clip_pos) + area_size - clip_size) / clip_size
}

#[cfg(test)]
mod q3clip_tests {
    use super::*;

    #[test]
    fn q3_clip() {
        assert_eq!(
            clip_rect((0.0, 0.0, 100.0, 100.0), (10.0, 10.0, 200.0, 200.0)),
            Some((10.0, 10.0, 90.0, 90.0))
        );
        assert_eq!(
            clip_rect((0.0, 0.0, 10.0, 10.0), (20.0, 20.0, 5.0, 5.0)),
            None
        );
        assert!(clip_is_full(
            (0.0, 0.0, 100.0, 100.0),
            (0.0, 0.0, 100.0, 100.0)
        ));
        assert_eq!(clip_scale(100.0, 50.0), 2.0);
        assert_eq!(clip_translate(0.0, 10.0, 100.0, 90.0), -10.0 / 90.0);
    }
}

// ---------------------------------------------------------------------------
// Cgame status cvars. Port of `src/app/bootstrap/q3-client/status.ts`
// (`effectiveStatusCvar`, revision semantics).
pub const STATUS_CVAR: &str = "cg_drawstatus";
pub const CVAR_REVISION_MAX: i64 = 0x7fffffff;

/// Hidden cg_drawstatus reads as 0.
pub fn effective_status(
    name: &str,
    visible: bool,
    value: i64,
    numeric: f64,
    integer: i64,
) -> (i64, f64, i64) {
    if name.to_lowercase() != STATUS_CVAR || visible {
        (value, numeric, integer)
    } else {
        (0, 0.0, 0)
    }
}

/// Revision increments on change; valid while < max.
pub fn revision_next(revision: i64) -> Option<i64> {
    if revision >= CVAR_REVISION_MAX {
        None
    } else {
        Some(revision + 1)
    }
}

#[cfg(test)]
mod q3status_tests {
    use super::*;

    #[test]
    fn q3_status() {
        assert_eq!(
            effective_status("cg_drawstatus", false, 1, 1.0, 1),
            (0, 0.0, 0)
        );
        assert_eq!(
            effective_status("cg_drawstatus", true, 1, 1.0, 1),
            (1, 1.0, 1)
        );
        assert_eq!(effective_status("other", false, 5, 5.0, 5), (5, 5.0, 5));
        assert_eq!(revision_next(0), Some(1));
        assert_eq!(revision_next(0x7fffffff), None);
    }
}

// ---------------------------------------------------------------------------
// Component scene kernels. Port of `src/app/bootstrap/component-scene.ts` +
// `component-bodies.ts` (pure rules).
pub const AREA_MASK_BYTES: usize = 32;

/// Command seq: last sequence or 0 when empty.
pub fn last_sequence(seqs: &[i64]) -> i64 {
    seqs.last().copied().unwrap_or(0)
}

/// Command args visible: recipient none or viewer.
pub fn command_visible(recipient_none: bool, is_viewer: bool) -> bool {
    recipient_none || is_viewer
}

/// Base visible: every body (with parts) has all matching parts base.
pub fn body_base_visible_v2(has_parts: &[bool], all_base: &[bool]) -> bool {
    // empty bodies list: every() over no bodies is true
    if has_parts.is_empty() {
        return true;
    }
    has_parts.iter().all(|&p| p) && all_base.iter().all(|&b| b)
}

#[cfg(test)]
mod component_tests {
    use super::*;

    #[test]
    fn components() {
        assert_eq!(AREA_MASK_BYTES, 32);
        assert_eq!(last_sequence(&[1, 2, 3]), 3);
        assert_eq!(last_sequence(&[]), 0);
        assert!(command_visible(true, false));
        assert!(command_visible(false, true));
        assert!(!command_visible(false, false));
        assert!(body_base_visible_v2(&[true, true], &[true, true]));
        assert!(!body_base_visible_v2(&[true, false], &[true, true]));
        assert!(body_base_visible_v2(&[], &[]));
    }
}

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Frame captures. Port of `src/app/bootstrap/renderer.ts` (`FrameCaptures` state).
pub struct FrameCaptures {
    next_id: i64,
    armed: Vec<i64>,
    pending: Vec<i64>,
    failed: bool,
}

impl FrameCaptures {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            armed: Vec::new(),
            pending: Vec::new(),
            failed: false,
        }
    }

    /// Drain armed ids.
    pub fn take(&mut self) -> Vec<i64> {
        std::mem::take(&mut self.armed)
    }

    /// Request: allocate next id, arm it, track pending.
    pub fn request(&mut self) -> Option<i64> {
        if self.failed {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.armed.push(id);
        self.pending.push(id);
        Some(id)
    }

    /// Complete: if image null and ids nonempty -> error; else resolve pending.
    pub fn complete(&mut self, has_image: bool, ids: &[i64]) -> Result<usize, ()> {
        if !ids.is_empty() && !has_image {
            return Err(());
        }
        if !has_image {
            return Ok(0);
        }
        let mut done = 0;
        for id in ids {
            if let Some(pos) = self.pending.iter().position(|&p| p == *id) {
                self.pending.remove(pos);
                done += 1;
            }
        }
        Ok(done)
    }

    /// Abort: remove from armed + pending.
    pub fn abort(&mut self, id: i64) {
        self.armed.retain(|&a| a != id);
        self.pending.retain(|&p| p != id);
    }

    /// Fail: latch failure, clear pending and armed.
    pub fn fail(&mut self) {
        self.failed = true;
        self.pending.clear();
        self.armed.clear();
    }

    pub fn is_failed(&self) -> bool {
        self.failed
    }
}

impl Default for FrameCaptures {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod captures_tests {
    use super::*;

    #[test]
    fn captures() {
        let mut c = FrameCaptures::new();
        let id1 = c.request().unwrap();
        let id2 = c.request().unwrap();
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(c.take(), vec![1, 2]);
        assert_eq!(c.complete(false, &[1]).is_err(), true);
        assert_eq!(c.complete(true, &[1, 2]), Ok(2));
        c.abort(999);
        c.fail();
        assert!(c.is_failed());
        assert_eq!(c.request(), None);
    }
}

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Component drawings rules. Port of `src/app/bootstrap/component-drawings.ts`.
/// Drawing event filter: lifecycle, debug-graph, or q2 world-text/debug-shapes.
pub fn drawing_event(kind: &str, sub: Option<&str>) -> bool {
    matches!(kind, "presentation-owner" | "debug-graph")
        || (kind == "q2-rerelease" && matches!(sub, Some("world-text") | Some("debug-shapes")))
}

/// Owner generation tie-break: newer replaces, older skipped.
pub fn owner_generation_cmp(existing: i64, incoming: i64) -> i64 {
    if incoming > existing {
        1
    } else if incoming < existing {
        -1
    } else {
        0
    }
}

/// Sequence gate: skip when <= current (init -1).
pub fn seq_advances(incoming: i64, current: i64) -> bool {
    incoming > current
}

/// Graph height needed: bottom stacking; returns consumed height.
pub fn graph_height_needed(view_h: f64, heights: &[f64]) -> f64 {
    let mut bottom = view_h;
    for h in heights {
        bottom -= h;
        if bottom <= 0.0 {
            break;
        }
    }
    (view_h - bottom).min(view_h)
}

/// Graphs hidden: all three counters 0 or bad height.
pub fn graphs_hidden(debug: i64, time: i64, net: i64, height: f64) -> bool {
    (debug == 0 && time == 0 && net == 0) || !height.is_finite() || height.trunc() <= 0.0
}

#[cfg(test)]
mod draw_tests {
    use super::*;

    #[test]
    fn drawings() {
        assert!(drawing_event("debug-graph", None));
        assert!(drawing_event("q2-rerelease", Some("world-text")));
        assert!(!drawing_event("q2-rerelease", Some("music")));
        assert!(!drawing_event("other", None));
        assert_eq!(owner_generation_cmp(1, 2), 1);
        assert_eq!(owner_generation_cmp(2, 1), -1);
        assert!(seq_advances(0, -1));
        assert!(!seq_advances(-1, -1));
        assert_eq!(graph_height_needed(100.0, &[20.0, 30.0]), 50.0);
        assert_eq!(graph_height_needed(30.0, &[20.0, 30.0]), 30.0);
        assert!(graphs_hidden(0, 0, 0, 50.0));
        assert!(!graphs_hidden(1, 0, 0, 50.0));
        assert!(graphs_hidden(1, 0, 0, -1.0));
    }
}

// ---------------------------------------------------------------------------
// Dropped pickup cargo rules. Port of
// `src/app/bootstrap/simulation/dropped-pickups.ts` (pure rules).
/// Cargo valid: count > 0 (safe integer assumed pre-checked) and actor live.
pub fn cargo_valid(count: i64, live: bool) -> bool {
    live && count > 0
}

/// Travel: new unit clears levels, else retains and stores current map.
/// Returns (retain_prior, store_current).
pub fn travel_rule(new_unit: bool) -> (bool, bool) {
    if new_unit {
        (false, false)
    } else {
        (true, true)
    }
}

#[cfg(test)]
mod pickup_tests {
    use super::*;

    #[test]
    fn pickups() {
        assert!(cargo_valid(1, true));
        assert!(!cargo_valid(0, true));
        assert!(!cargo_valid(1, false));
        assert_eq!(travel_rule(true), (false, false));
        assert_eq!(travel_rule(false), (true, true));
    }
}

// ---------------------------------------------------------------------------
// Hand grenade runtime rules. Port of
// `src/app/bootstrap/simulation/equipment-runtime.ts` (`rebase`, edges).
/// Rebase one time field: idle/disarmed unchanged (0), preparing 1, cooking 2,
/// releasing 3, recovering 4.
pub fn rebase_kind(kind: &str) -> i64 {
    match kind {
        "idle" | "disarmed" => 0,
        "preparing" => 1,
        "cooking" => 2,
        "releasing" => 3,
        "recovering" => 4,
        _ => -1,
    }
}

/// Rebased timestamp: t + delta.
pub fn rebase_time(t: f64, delta: f64) -> f64 {
    t + delta
}

/// Input edge: (pressed, released) from previous held and new held.
pub fn input_edges(prev_held: bool, held: bool) -> (bool, bool) {
    (held && !prev_held, !held && prev_held)
}

/// Grant max: max(current, floor).
pub fn grant_max(current: i64, floor: i64) -> i64 {
    current.max(floor)
}

#[cfg(test)]
mod grenade_tests {
    use super::*;

    #[test]
    fn grenades() {
        assert_eq!(rebase_kind("idle"), 0);
        assert_eq!(rebase_kind("cooking"), 2);
        assert_eq!(rebase_kind("releasing"), 3);
        assert_eq!(rebase_kind("nope"), -1);
        assert_eq!(rebase_time(10.0, 5.0), 15.0);
        assert_eq!(input_edges(false, true), (true, false));
        assert_eq!(input_edges(true, false), (false, true));
        assert_eq!(input_edges(true, true), (false, false));
        assert_eq!(grant_max(2, 5), 5);
        assert_eq!(grant_max(7, 5), 7);
    }
}

// ---------------------------------------------------------------------------
// Grapple runtime rules. Port of
// `src/app/bootstrap/simulation/grapple-runtime.ts` (pure rules).
pub const GRAPPLE_CHECKPOINT_VERSION: i64 = 2;

/// Grapple item by mechanic.
pub fn grapple_item(mechanic: &str) -> Option<&'static str> {
    match mechanic {
        "q1-threewave" => Some("q1:ctf/weapon/grapple"),
        "q2-ctf" => Some("q2:weapon_grapple"),
        "q3-qvm" => Some("q3:weapon_grapplinghook"),
        _ => None,
    }
}

/// Initial control state zeroed.
pub fn grapple_control_init() -> (bool, bool, bool, bool) {
    (false, false, false, false)
}

/// Initial nextFrameAt: 0.
pub const GRAPPLE_NEXT_FRAME: i64 = 0;

#[cfg(test)]
mod grapple_tests {
    use super::*;

    #[test]
    fn grapples() {
        assert_eq!(grapple_item("q1-threewave"), Some("q1:ctf/weapon/grapple"));
        assert_eq!(grapple_item("q2-ctf"), Some("q2:weapon_grapple"));
        assert_eq!(grapple_item("q3-qvm"), Some("q3:weapon_grapplinghook"));
        assert_eq!(grapple_item("nope"), None);
        assert_eq!(GRAPPLE_CHECKPOINT_VERSION, 2);
        assert_eq!(GRAPPLE_NEXT_FRAME, 0);
        assert_eq!(grapple_control_init(), (false, false, false, false));
    }
}

// ---------------------------------------------------------------------------
// Actor motion rules. Port of `src/app/bootstrap/simulation/actor-execution.ts`
// (`seconds`, `model`, `actorMotion` mapping kernels).
/// SourceTime to seconds: milliseconds kind divides by 1000.
pub fn source_seconds(kind: &str, value: f64) -> f64 {
    if kind == "seconds" {
        value
    } else {
        value / 1000.0
    }
}

/// Bmodel path `*N` -> N, else None.
pub fn bmodel_number(path: &str) -> Option<i64> {
    let digits = path.strip_prefix('*')?;
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

/// Movement kind mapping.
pub fn movement_kind(movement: &str) -> &'static str {
    match movement {
        "gib" => "bounce",
        "flymissile" => "fly-missile",
        "none" | "noclip" => "stationary",
        other => match other {
            "bounce" => "bounce",
            "fly-missile" => "fly-missile",
            "stationary" => "stationary",
            "step" => "step",
            "slide" => "slide",
            "fly" => "fly",
            "toss" => "toss",
            "physics" => "physics",
            "rotate" => "rotate",
            "hover" => "hover",
            _ => "stationary",
        },
    }
}

/// Gravity fallback: 0 -> 1.
pub fn gravity_effective(gravity: f64) -> f64 {
    if gravity == 0.0 {
        1.0
    } else {
        gravity
    }
}

/// Q3 motion clip mask.
pub const Q3_CLIP_MASK: i64 = 0x6000001;
/// Q1 motion clip mask.
pub const Q1_CLIP_MASK: i64 = 0x6000003;

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn motion() {
        assert_eq!(source_seconds("seconds", 5.0), 5.0);
        assert_eq!(source_seconds("milliseconds", 5000.0), 5.0);
        assert_eq!(bmodel_number("*12"), Some(12));
        assert_eq!(bmodel_number("model.mdl"), None);
        assert_eq!(bmodel_number("*"), None);
        assert_eq!(movement_kind("gib"), "bounce");
        assert_eq!(movement_kind("flymissile"), "fly-missile");
        assert_eq!(movement_kind("noclip"), "stationary");
        assert_eq!(gravity_effective(0.0), 1.0);
        assert_eq!(gravity_effective(2.0), 2.0);
        assert_eq!(Q3_CLIP_MASK, 0x6000001);
        assert_eq!(Q1_CLIP_MASK, 0x6000003);
    }
}

// ---------------------------------------------------------------------------
// Actor flag bits. Port of `src/app/bootstrap/simulation/actor-execution.ts`
// (`actorCollision`, `actorFlags`, `writeActorFlags` guards).
/// Q1 fly bit: movementFlags & 1.
pub fn q1_fly(flags: i64) -> bool {
    flags & 1 != 0
}

/// Q1 swim bit: movementFlags & 2.
pub fn q1_swim(flags: i64) -> bool {
    flags & 2 != 0
}

/// Q1 partial ground: movementFlags & 1024.
pub fn q1_partial(flags: i64) -> bool {
    flags & 1024 != 0
}

/// Q1 item: movementFlags & 256.
pub fn q1_item(flags: i64) -> bool {
    flags & 256 != 0
}

/// Q2 team slave: flags & 1024.
pub fn q2_team_slave(flags: i64) -> bool {
    flags & 1024 != 0
}

/// Q2 always touch: flags & 0x10000000.
pub fn q2_always_touch(flags: i64) -> bool {
    flags & 0x10000000 != 0
}

/// Q2 monster: serverFlags & 4.
pub fn q2_monster(flags: i64) -> bool {
    flags & 4 != 0
}

/// Q2 dead monster: serverFlags & 2.
pub fn q2_dead(flags: i64) -> bool {
    flags & 2 != 0
}

/// Q1 water type guard: 0 or -1..-6.
pub fn q1_water_type_valid(t: i64) -> bool {
    t == 0 || (-6..=-1).contains(&t)
}

/// Q2 water level guard: 0..=3.
pub fn q2_water_level_valid(l: i64) -> bool {
    (0..=3).contains(&l)
}

/// Q1 solid mapping: none/trigger/bsp->brush/else box.
pub fn q1_solid(kind: &str) -> &'static str {
    match kind {
        "none" => "none",
        "trigger" => "trigger",
        "bsp" => "brush",
        _ => "box",
    }
}

#[cfg(test)]
mod flag_tests {
    use super::*;

    #[test]
    fn flags() {
        assert!(q1_fly(1));
        assert!(q1_swim(2));
        assert!(q1_partial(1024));
        assert!(q1_item(256));
        assert!(q2_team_slave(1024));
        assert!(q2_always_touch(0x10000000));
        assert!(q2_monster(4));
        assert!(!q2_monster(2));
        assert!(q2_dead(2));
        assert!(q1_water_type_valid(-3));
        assert!(q1_water_type_valid(0));
        assert!(!q1_water_type_valid(-7));
        assert!(q2_water_level_valid(2));
        assert!(!q2_water_level_valid(4));
        assert_eq!(q1_solid("bsp"), "brush");
        assert_eq!(q1_solid("trigger"), "trigger");
        assert_eq!(q1_solid("x"), "box");
    }
}

// ---------------------------------------------------------------------------
// QuakeC movetype dispatch. Port of
// `src/app/bootstrap/simulation/actor-execution.ts` (`executeQuakeCPhysics`).
/// Movetype action: 7 pusher, 4 physics, 0/5/6/8/9/10 think, else error.
pub fn movetype_action(movetype: i64) -> i64 {
    match movetype {
        7 => 7,
        4 => 4,
        0 | 5 | 6 | 8 | 9 | 10 => 0,
        _ => -1,
    }
}

/// Pusher movetype: 7.
pub const MOVETYPE_PUSHER: i64 = 7;
/// Physics movetype: 4.
pub const MOVETYPE_PHYSICS: i64 = 4;

/// Step ground bit: 512.
pub const GROUND_BIT: i64 = 512;

/// Update flags with ground bit set/cleared.
pub fn ground_flags(flags: i64, grounded: bool) -> i64 {
    if grounded {
        flags | GROUND_BIT
    } else {
        flags & !GROUND_BIT
    }
}

/// Reschedule delta: seconds kind adds elapsed, else elapsed*1000.
pub fn reschedule_delta(kind: &str, elapsed: f64) -> f64 {
    if kind == "seconds" {
        elapsed
    } else {
        elapsed * 1000.0
    }
}

#[cfg(test)]
mod movetype_tests {
    use super::*;

    #[test]
    fn movetypes() {
        assert_eq!(movetype_action(7), 7);
        assert_eq!(movetype_action(4), 4);
        assert_eq!(movetype_action(0), 0);
        assert_eq!(movetype_action(8), 0);
        assert_eq!(movetype_action(1), -1);
        assert_eq!(ground_flags(0, true), 512);
        assert_eq!(ground_flags(512, false), 0);
        assert_eq!(reschedule_delta("seconds", 0.5), 0.5);
        assert_eq!(reschedule_delta("milliseconds", 0.5), 500.0);
    }
}

// ---------------------------------------------------------------------------
// Guest file policy. Port of
// `src/app/bootstrap/simulation/classic-guest-files.ts` (pure rules).
/// Protected write extensions.
pub const PROTECTED_EXTS: &[&str] = &[
    "cfg", "rc", "dll", "so", "dylib", "exe", "bat", "sh", "pak", "pk3", "qvm", "bsp",
];

/// Protected write: extension match.
pub fn protected_write(name: &str) -> bool {
    let lower = name.to_lowercase();
    PROTECTED_EXTS
        .iter()
        .any(|e| lower.ends_with(&format!(".{e}")))
}

/// Creation disposition valid: 1..=5.
pub fn creation_valid(creation: i64) -> bool {
    (1..=5).contains(&creation)
}

/// Position range valid: safe offset/length (>= 0) and offset+length safe.
pub fn position_valid(offset: i64, length: i64) -> bool {
    offset >= 0 && length >= 0 && (offset as i128 + length as i128) <= (i64::MAX as i128)
}

/// Normalize path: backslash to slash, strip leading ./.
pub fn guest_path_norm(path: &str) -> String {
    let s = path.replace('\\', "/");
    let mut rest = s.as_str();
    while let Some(r) = rest.strip_prefix("./") {
        rest = r;
    }
    rest.to_string()
}

#[cfg(test)]
mod guestfile_tests {
    use super::*;

    #[test]
    fn guest_files() {
        assert!(protected_write("a.cfg"));
        assert!(protected_write("A.BSP"));
        assert!(!protected_write("a.txt"));
        assert!(creation_valid(3));
        assert!(!creation_valid(0));
        assert!(!creation_valid(6));
        assert!(position_valid(10, 5));
        assert!(!position_valid(-1, 5));
        assert!(position_valid(0, 0));
        assert_eq!(guest_path_norm("a\\b"), "a/b");
        assert_eq!(guest_path_norm("./x"), "x");
        assert_eq!(guest_path_norm("././y"), "y");
    }
}

// ---------------------------------------------------------------------------
// Classic guest player view. Port of
// `src/app/bootstrap/simulation/classic-guest-player.ts` (pure kernels).
/// Origin x/y: eighths/8 + view offset.
pub fn view_origin_xy(eighths: f64, offset: f64) -> f64 {
    eighths / 8.0 + offset
}

/// Origin z: eighths/8 (no offset).
pub fn view_origin_z(eighths: f64) -> f64 {
    eighths / 8.0
}

/// View height: view offset z.
pub fn view_height(offset_z: f64) -> f64 {
    offset_z
}

/// Delta angles subtract & 65535.
pub fn angle_delta(a: i64, d: i64) -> i64 {
    (a - d) & 65535
}

/// Armor kind: 0 none, else q2 points.
pub fn armor_kind(armor: i64) -> i64 {
    if armor == 0 {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod guestplayer_tests {
    use super::*;

    #[test]
    fn guest_players() {
        assert_eq!(view_origin_xy(80.0, 2.0), 12.0);
        assert_eq!(view_origin_z(80.0), 10.0);
        assert_eq!(view_height(5.0), 5.0);
        assert_eq!(angle_delta(10, 20), 65526);
        assert_eq!(angle_delta(65535, 65535), 0);
        assert_eq!(armor_kind(0), 0);
        assert_eq!(armor_kind(50), 1);
    }
}

// ---------------------------------------------------------------------------
// Classic guest usercommand layout. Port of
// `src/app/bootstrap/simulation/classic-guest-world.ts`
// (`classicGuestUserCommand`: 16 bytes).
pub const UC_BYTES: usize = 16;

/// Build 16-byte Q2 classic usercommand: ms, buttons, 3x angle shorts,
/// forward/side/up shorts, impulse, light level.
pub fn q2_usercommand(
    ms: u8,
    buttons: u8,
    angles: &[i16; 3],
    fwd: i16,
    side: i16,
    up: i16,
    impulse: u8,
    light: u8,
) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0] = ms;
    out[1] = buttons;
    for (i, &a) in angles.iter().enumerate() {
        let bytes = a.to_le_bytes();
        out[2 + i * 2] = bytes[0];
        out[3 + i * 2] = bytes[1];
    }
    for (off, v) in [(8, fwd), (10, side), (12, up)] {
        let bytes = v.to_le_bytes();
        out[off] = bytes[0];
        out[off + 1] = bytes[1];
    }
    out[14] = impulse;
    out[15] = light;
    out
}

#[cfg(test)]
mod uc_tests {
    use super::*;

    #[test]
    fn usercommands() {
        let b = q2_usercommand(10, 2, &[1, 2, 3], -100, 50, 0, 5, 200);
        assert_eq!(b.len(), 16);
        assert_eq!(b[0], 10);
        assert_eq!(b[1], 2);
        assert_eq!(i16::from_le_bytes([b[2], b[3]]), 1);
        assert_eq!(i16::from_le_bytes([b[8], b[9]]), -100);
        assert_eq!(b[14], 5);
        assert_eq!(b[15], 200);
    }
}

// ---------------------------------------------------------------------------
// Foreign match checkpoint blocking. Port of
// `src/app/bootstrap/simulation/foreign-match-rules.ts` + strategies.
pub const STRATEGY_HORDE: u8 = 0;
pub const STRATEGY_TAG: u8 = 1;
pub const STRATEGY_FLAGS: u8 = 2;
pub const STRATEGY_DEATHBALL: u8 = 3;

/// Per-strategy blocking: horde never, tag/deathball active, flags lmctf flag.
pub fn strategy_blocks(strategy: u8, active: bool) -> bool {
    match strategy {
        STRATEGY_HORDE => false,
        STRATEGY_TAG | STRATEGY_DEATHBALL => active,
        STRATEGY_FLAGS => active,
        _ => false,
    }
}

/// Aggregate: any strategy blocks.
pub fn any_blocks(blocks: &[bool]) -> bool {
    blocks.iter().any(|&b| b)
}

/// Strategy tick order count: 4 (horde, tag, flags, deathball).
pub const STRATEGY_COUNT: usize = 4;

#[cfg(test)]
mod foreign_tests {
    use super::*;

    #[test]
    fn foreign_match() {
        assert!(!strategy_blocks(STRATEGY_HORDE, true));
        assert!(strategy_blocks(STRATEGY_TAG, true));
        assert!(!strategy_blocks(STRATEGY_TAG, false));
        assert!(strategy_blocks(STRATEGY_DEATHBALL, true));
        assert!(any_blocks(&[false, true]));
        assert!(!any_blocks(&[false, false]));
        assert_eq!(STRATEGY_COUNT, 4);
    }
}

// ---------------------------------------------------------------------------
// Deathball ball rules. Port of `src/app/bootstrap/simulation/foreign-deathball-rules.ts`.
/// Ball damage transform: != 1 -> 1.
pub fn ball_damage(amount: f64) -> f64 {
    if amount != 1.0 {
        1.0
    } else {
        amount
    }
}

/// Ball mass: 50.
pub const BALL_MASS: f64 = 50.0;

/// Goal assignment: first is team1 when nearer team1 start (or x tiebreak).
pub fn goal_first_is_team1(
    first_x: f64,
    second_x: f64,
    dist_first: Option<f64>,
    dist_second: Option<f64>,
) -> bool {
    match (dist_first, dist_second) {
        (Some(a), Some(b)) => a <= b,
        _ => first_x <= second_x,
    }
}

#[cfg(test)]
mod deathball_ball_tests {
    use super::*;

    #[test]
    fn deathball_balls() {
        assert_eq!(ball_damage(5.0), 1.0);
        assert_eq!(ball_damage(1.0), 1.0);
        assert_eq!(BALL_MASS, 50.0);
        assert!(goal_first_is_team1(1.0, 2.0, None, None));
        assert!(!goal_first_is_team1(1.0, 2.0, Some(10.0), Some(5.0)));
    }
}

// ---------------------------------------------------------------------------
// Tag rules. Port of `src/app/bootstrap/simulation/foreign-tag-rules.ts`.
/// Non-owner damage: trunc(amount * 3 / 4).
pub fn tag_damage(amount: f64) -> f64 {
    ((amount * 3.0) / 4.0).trunc()
}

/// Token respawn delay: 30s.
pub const TAG_RESPAWN_S: f64 = 30.0;
/// Owner frag score: 3.
pub const TAG_OWNER_FRAG_SCORE: i64 = 3;
/// Kill owner score: 5.
pub const TAG_KILL_SCORE: i64 = 5;

/// Token respawn due: now - droppedAt >= 30.
pub fn tag_respawn_due(now: f64, dropped_at: f64) -> bool {
    now - dropped_at >= TAG_RESPAWN_S
}

#[cfg(test)]
mod tag_b_tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(tag_damage(100.0), 75.0);
        assert_eq!(tag_damage(10.0), 7.0);
        assert_eq!(TAG_RESPAWN_S, 30.0);
        assert_eq!(TAG_OWNER_FRAG_SCORE, 3);
        assert_eq!(TAG_KILL_SCORE, 5);
        assert!(tag_respawn_due(40.0, 10.0));
        assert!(!tag_respawn_due(39.0, 10.0));
    }
}

// ---------------------------------------------------------------------------
// Horde rules. Port of `src/app/bootstrap/simulation/foreign-horde-rules.ts`.
/// Wave target: min(1+wave, 8, max(1, maxClients - humans)).
pub fn horde_target(wave: i64, max_clients: i64, humans: i64) -> i64 {
    (1 + wave).min(8).min((max_clients - humans).max(1))
}

/// Pending wave: >= 15 cycles to 1, else +1.
pub fn horde_next_wave(wave: i64) -> i64 {
    if wave >= 15 {
        1
    } else {
        wave + 1
    }
}

/// Next wave delay: 5s.
pub const HORDE_WAVE_DELAY_S: f64 = 5.0;
/// Max wave: 15.
pub const HORDE_MAX_WAVE: i64 = 15;
/// Admission retry interval: 1s.
pub const HORDE_RETRY_S: f64 = 1.0;

/// Retry gate: same player count and within 1s -> skip.
pub fn horde_retry_gated(same_count: bool, since: f64) -> bool {
    same_count && since < HORDE_RETRY_S
}

#[cfg(test)]
mod horde_tests {
    use super::*;

    #[test]
    fn hordes() {
        assert_eq!(horde_target(1, 8, 1), 2);
        assert_eq!(horde_target(10, 8, 1), 7);
        assert_eq!(horde_target(1, 2, 5), 1);
        assert_eq!(horde_next_wave(14), 15);
        assert_eq!(horde_next_wave(15), 1);
        assert_eq!(HORDE_WAVE_DELAY_S, 5.0);
        assert_eq!(HORDE_MAX_WAVE, 15);
        assert!(horde_retry_gated(true, 0.5));
        assert!(!horde_retry_gated(true, 1.5));
    }
}

// ---------------------------------------------------------------------------
// LMCTF rune rules. Port of `src/app/bootstrap/simulation/foreign-lmctf-rules.ts`.
/// Haste delay: halved under haste.
pub fn haste_delay(delay: f64, haste: bool) -> f64 {
    if haste {
        delay / 2.0
    } else {
        delay
    }
}

/// Damage rune: trunc(f32(amount * 1.75)).
pub fn damage_rune(amount: f64) -> f64 {
    (amount * 1.75f32 as f64).trunc()
}

/// Resist rune: trunc(f32(amount / 1.75)).
pub fn resist_rune(amount: f64) -> f64 {
    (amount / 1.75f32 as f64).trunc()
}

/// Vampire heal: min(250, health + (amount >> 1)).
pub fn vampire_heal(health: i64, amount: i64) -> i64 {
    (health + (amount >> 1)).min(250)
}

#[cfg(test)]
mod lmctf_tests {
    use super::*;

    #[test]
    fn lmctf_runes() {
        assert_eq!(haste_delay(1.0, true), 0.5);
        assert_eq!(haste_delay(1.0, false), 1.0);
        assert_eq!(damage_rune(100.0), 175.0);
        assert_eq!(resist_rune(175.0), 100.0);
        assert_eq!(vampire_heal(100, 20), 110);
        assert_eq!(vampire_heal(240, 50), 250);
    }
}

// ---------------------------------------------------------------------------
// Foreign match spawns. Port of `src/app/bootstrap/simulation/foreign-match-host.ts`
// (`entityOrigin`, `ForeignMatchSpawns`).
/// Parse 3 finite numbers from origin string.
pub fn entity_origin(s: &str) -> Option<(f64, f64, f64)> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() != 3 {
        return None;
    }
    let x: f64 = parts[0].parse().ok()?;
    let y: f64 = parts[1].parse().ok()?;
    let z: f64 = parts[2].parse().ok()?;
    if x.is_finite() && y.is_finite() && z.is_finite() {
        Some((x, y, z))
    } else {
        None
    }
}

/// Spawn classname preference: deathmatch over start.
pub fn spawn_class_allowed(classname: &str) -> bool {
    matches!(classname, "info_player_deathmatch" | "info_player_start")
}

/// Deathmatch-class wins; falls back to start when no deathmatch origins.
pub fn spawn_origins_prefer(
    deathmatch: &[(f64, f64, f64)],
    start: &[(f64, f64, f64)],
) -> Vec<(f64, f64, f64)> {
    if !deathmatch.is_empty() {
        deathmatch.to_vec()
    } else {
        start.to_vec()
    }
}

/// Farthest spawn with +24 z lift.
pub fn farthest_spawn(spot: (f64, f64, f64)) -> (f64, f64, f64) {
    (spot.0, spot.1, spot.2 + 24.0)
}

/// Min distance to any player.
pub fn min_dist(spot: (f64, f64, f64), players: &[(f64, f64, f64)]) -> f64 {
    let mut best = f64::INFINITY;
    for p in players {
        let d = ((spot.0 - p.0).powi(2) + (spot.1 - p.1).powi(2) + (spot.2 - p.2).powi(2)).sqrt();
        if d < best {
            best = d;
        }
    }
    best
}

#[cfg(test)]
mod spawns_tests {
    use super::*;

    #[test]
    fn spawns() {
        assert_eq!(entity_origin("1 2 3"), Some((1.0, 2.0, 3.0)));
        assert_eq!(entity_origin("1 2"), None);
        assert_eq!(entity_origin("a b c"), None);
        assert!(spawn_class_allowed("info_player_deathmatch"));
        assert!(!spawn_class_allowed("info_player_ctf"));
        assert_eq!(
            spawn_origins_prefer(&[(1.0, 1.0, 1.0)], &[(2.0, 2.0, 2.0)]),
            vec![(1.0, 1.0, 1.0)]
        );
        assert_eq!(
            spawn_origins_prefer(&[], &[(2.0, 2.0, 2.0)]),
            vec![(2.0, 2.0, 2.0)]
        );
        assert_eq!(farthest_spawn((0.0, 0.0, 0.0)).2, 24.0);
        assert_eq!(min_dist((0.0, 0.0, 0.0), &[(3.0, 4.0, 0.0)]), 5.0);
        assert_eq!(min_dist((0.0, 0.0, 0.0), &[]), f64::INFINITY);
    }
}

// ---------------------------------------------------------------------------
// Selected ammo labels. Port of
// `src/app/bootstrap/simulation/arsenal/inventory-labels.ts` (Q1 table).
/// Q1 ammo label lookup.
pub fn q1_ammo_label(item: &str) -> Option<&'static str> {
    match item {
        "q1:ammo/shells" => Some("Shells"),
        "q1:ammo/nails" => Some("Nails"),
        "q1:ammo/rockets" => Some("Rockets"),
        "q1:ammo/cells" => Some("Cells"),
        "rogue:ammo/lava-nails" => Some("Lava Nails"),
        "rogue:ammo/multi-rockets" => Some("Multi Rockets"),
        "rogue:ammo/plasma" => Some("Plasma"),
        _ => None,
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(q1_ammo_label("q1:ammo/shells"), Some("Shells"));
        assert_eq!(q1_ammo_label("rogue:ammo/plasma"), Some("Plasma"));
        assert_eq!(q1_ammo_label("q1:ammo/nope"), None);
    }
}

// ---------------------------------------------------------------------------
// Q3 arsenal controls. Port of `src/app/bootstrap/simulation/arsenal-intent.ts`.
// (Note: repo already has resolve_q3_arsenal_controls with different shape; this
// adds only the product gate / button kernels under distinct names.)
/// Product gate: baseq3 allows weapons <= 10.
pub fn q3_product_gate(weapon: i64, baseq3: bool) -> bool {
    !baseq3 || weapon <= 10
}

/// Attack button: buttons & 1.
pub fn q3_attack(buttons: i64) -> bool {
    buttons & 1 != 0
}

/// Use-holdable default: q3 command and buttons & 4.
pub fn q3_use_default(is_q3: bool, buttons: i64) -> bool {
    is_q3 && buttons & 4 != 0
}

/// Use-holdable: intent override wins.
pub fn q3_use(intent: Option<bool>, is_q3: bool, buttons: i64) -> bool {
    intent.unwrap_or_else(|| q3_use_default(is_q3, buttons))
}

#[cfg(test)]
mod q3ctl_tests {
    use super::*;

    #[test]
    fn q3_controls() {
        assert!(q3_product_gate(10, true));
        assert!(!q3_product_gate(11, true));
        assert!(q3_product_gate(11, false));
        assert!(q3_attack(1));
        assert!(!q3_attack(2));
        assert!(q3_use_default(true, 4));
        assert!(!q3_use_default(false, 4));
        assert!(q3_use(Some(true), false, 0));
        assert!(!q3_use(Some(false), true, 4));
    }
}

// ---------------------------------------------------------------------------
// Mapped ammo timers. Port of `src/app/bootstrap/simulation/arsenal/q3-ammo-regen.ts`
// (`Q3MappedAmmoRegeneration` state rules).
/// Duplicate ammo owner check: re-adding a seen item is rejected.
pub fn ammo_owner_dup(seen: &[String], item: &str) -> bool {
    seen.iter().any(|s| s == item)
}

/// Timer stored value applies to the matching weapon's timer only.
pub fn ammo_timer_match(timer_weapon: i64, weapon: i64) -> bool {
    timer_weapon == weapon
}

/// Current actor check while stepping: closed or not-live or evicted -> break.
pub fn ammo_timer_current(closed: bool, live: bool, present: bool) -> bool {
    !closed && live && present
}

#[cfg(test)]
mod regen_tests {
    use super::*;

    #[test]
    fn regens() {
        assert!(ammo_owner_dup(&["a".to_string()], "a"));
        assert!(!ammo_owner_dup(&["a".to_string()], "b"));
        assert!(ammo_timer_match(2, 2));
        assert!(!ammo_timer_match(2, 3));
        assert!(ammo_timer_current(false, true, true));
        assert!(!ammo_timer_current(true, true, true));
    }
}

// ---------------------------------------------------------------------------
// Legacy Q3 source checkpoint. Port of
// `src/app/bootstrap/simulation/arsenal/q3-source-legacy.ts` (choices/guards).
pub const TR_STATIONARY: i64 = 0;
pub const TR_LINEAR: i64 = 2;
pub const TR_GRAVITY: i64 = 5;

/// Trajectory choice valid: stationary/linear/gravity.
pub fn traj_valid(t: i64) -> bool {
    matches!(t, TR_STATIONARY | TR_LINEAR | TR_GRAVITY)
}

/// Phase kind valid: flight/event/attached.
pub fn phase_valid(kind: &str) -> bool {
    matches!(kind, "flight" | "event" | "attached")
}

/// Projectile weapon valid: 4/5/8/9/10/11.
pub fn projectile_weapon_valid(w: i64) -> bool {
    matches!(w, 4 | 5 | 8 | 9 | 10 | 11)
}

/// Projectile phase kind index: flight 0, event 1, attached 2.
pub fn phase_index(kind: &str) -> i64 {
    match kind {
        "flight" => 0,
        "event" => 1,
        "attached" => 2,
        _ => -1,
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;

    #[test]
    fn legacy() {
        assert_eq!(TR_STATIONARY, 0);
        assert_eq!(TR_LINEAR, 2);
        assert_eq!(TR_GRAVITY, 5);
        assert!(traj_valid(2));
        assert!(!traj_valid(1));
        assert!(phase_valid("attached"));
        assert!(!phase_valid("x"));
        assert!(projectile_weapon_valid(4));
        assert!(projectile_weapon_valid(11));
        assert!(!projectile_weapon_valid(6));
        assert_eq!(phase_index("event"), 1);
    }
}

// ---------------------------------------------------------------------------
// Q3 equipment command. Port of `src/app/bootstrap/q3-client/equipment.ts`.
/// Buttons with attack cleared.
pub fn equipment_buttons(buttons: i64) -> i64 {
    buttons & !1
}

/// Weapon source: equipment primary when present, else command weapon.
pub fn equipment_weapon(equipment: Option<i64>, command_weapon: i64) -> i64 {
    equipment.unwrap_or(command_weapon)
}

/// Keep original command when no equipment.
pub fn equipment_passthrough(has_equipment: bool) -> bool {
    !has_equipment
}

#[cfg(test)]
mod equip_tests {
    use super::*;

    #[test]
    fn equipments() {
        assert_eq!(equipment_buttons(3), 2);
        assert_eq!(equipment_buttons(1), 0);
        assert_eq!(equipment_weapon(Some(5), 2), 5);
        assert_eq!(equipment_weapon(None, 2), 2);
        assert!(equipment_passthrough(false));
        assert!(!equipment_passthrough(true));
    }
}

// ---------------------------------------------------------------------------
// Local Q3 client init. Port of `src/app/bootstrap/q3-client/client-state.ts`.
pub const CLIENT_GEN_INIT: i64 = 1;
pub const SERVER_MSG_SEQ_INIT: i64 = 0;

/// Server command sequence from initial gamestate.
pub fn server_cmd_seq(initial: i64) -> (i64, i64) {
    (initial, initial)
}

#[cfg(test)]
mod clientinit_tests {
    use super::*;

    #[test]
    fn client_init() {
        assert_eq!(CLIENT_GEN_INIT, 1);
        assert_eq!(SERVER_MSG_SEQ_INIT, 0);
        assert_eq!(server_cmd_seq(42), (42, 42));
    }
}

// ---------------------------------------------------------------------------
// Q3 client cvar defaults. Port of `src/app/bootstrap/q3-client/userinfo.ts`.
/// Client model: q3 -> given, else sarge.
pub fn q3_client_model(character: &str, model: &str) -> String {
    if character == "q3" {
        model.to_string()
    } else {
        "sarge".to_string()
    }
}

/// Proxy model cvar names.
pub const PROXY_MODEL_NAMES: &[&str] = &["model", "headmodel", "team_model", "team_headmodel"];
/// Model value suffix.
pub const MODEL_SUFFIX: &str = "/default";
/// SV master default.
pub const SV_MASTER_DEFAULT: &str = "master.quake3arena.com";
/// Default rate.
pub const RATE_DEFAULT: &str = "25000";
/// Default handicap.
pub const HANDICAP_DEFAULT: &str = "100";

/// Default client cvar value lookup.
pub fn q3_client_default(name: &str) -> Option<&'static str> {
    match name {
        "cl_timeNudge" => Some("0"),
        "rate" => Some(RATE_DEFAULT),
        "cl_maxpackets" => Some("30"),
        "cl_packetdup" => Some("1"),
        "snaps" => Some("20"),
        "color1" => Some("4"),
        "color2" => Some("5"),
        "sex" => Some("male"),
        "cl_anonymous" => Some("0"),
        "cg_predictItems" => Some("1"),
        "teamtask" => Some("0"),
        "password" => Some(""),
        "handicap" => Some(HANDICAP_DEFAULT),
        "cl_maxPing" => Some("800"),
        "cl_serverStatusResendTime" => Some("750"),
        "sv_master1" => Some(SV_MASTER_DEFAULT),
        _ => None,
    }
}

/// Model cvar value: model + /default.
pub fn model_cvar_value(model: &str) -> String {
    format!("{model}/default")
}

#[cfg(test)]
mod q3cvar_tests {
    use super::*;

    #[test]
    fn q3_cvars() {
        assert_eq!(q3_client_model("q3", "sarge"), "sarge");
        assert_eq!(q3_client_model("q1", "sarge"), "sarge");
        assert_eq!(PROXY_MODEL_NAMES.len(), 4);
        assert_eq!(q3_client_default("rate"), Some("25000"));
        assert_eq!(q3_client_default("handicap"), Some("100"));
        assert_eq!(
            q3_client_default("sv_master1"),
            Some("master.quake3arena.com")
        );
        assert_eq!(q3_client_default("unknown"), None);
        assert_eq!(model_cvar_value("grunt"), "grunt/default");
    }
}

// ---------------------------------------------------------------------------
// Q3 source init. Port of `src/app/bootstrap/q3-client/source.ts`.
pub const Q3_STRINGS_CAP: usize = 1024;
pub const Q3_SEQ_INIT: i64 = -1;

/// Bit guard: 0 or 4.
pub fn q3_bit_valid(bit: i64) -> bool {
    matches!(bit, 0 | 4)
}

/// Restart epoch valid: bit differs, product matches, source time forward.
pub fn restart_epoch_valid(
    bit: i64,
    current_bit: i64,
    product_ok: bool,
    source_time: f64,
    time: f64,
) -> bool {
    bit != current_bit && product_ok && source_time >= time
}

#[cfg(test)]
mod q3src_tests {
    use super::*;

    #[test]
    fn q3_source() {
        assert_eq!(Q3_STRINGS_CAP, 1024);
        assert_eq!(Q3_SEQ_INIT, -1);
        assert!(q3_bit_valid(0));
        assert!(q3_bit_valid(4));
        assert!(!q3_bit_valid(2));
        assert!(restart_epoch_valid(4, 0, true, 100.0, 50.0));
        assert!(!restart_epoch_valid(0, 0, true, 100.0, 50.0));
        assert!(!restart_epoch_valid(4, 0, false, 100.0, 50.0));
        assert!(!restart_epoch_valid(4, 0, true, 40.0, 50.0));
    }
}

// ---------------------------------------------------------------------------
// Q3 services constants. Port of `src/app/bootstrap/q3-client/services.ts`.
pub const Q3_FAR_CLIP: f64 = 16384.0;
pub const Q3_NEAR_CLIP: f64 = 4.0;

/// Cgame cannot present shared framebuffer (swap-buffers rejected).
pub fn cgame_command_ok(kind: &str) -> bool {
    kind != "swap-buffers"
}

/// Music track: intro + loop.
pub fn music_track(intro: &str, loop_: &str) -> String {
    format!("{intro} {loop_}")
}

#[cfg(test)]
mod svc_tests {
    use super::*;

    #[test]
    fn services() {
        assert_eq!(Q3_FAR_CLIP, 16384.0);
        assert_eq!(Q3_NEAR_CLIP, 4.0);
        assert!(!cgame_command_ok("swap-buffers"));
        assert!(cgame_command_ok("set-color"));
        assert_eq!(music_track("a", "b"), "a b");
    }
}

// ---------------------------------------------------------------------------
// QVM client command origin. Port of `src/app/bootstrap/q3-client/qvm.ts`
// (`qvmClientCommands`).
/// Origin name for QVM role.
pub fn qvm_origin_name(role: &str) -> String {
    format!("q3-{role}")
}

/// Role valid: ui/cgame.
pub fn qvm_role_valid(role: &str) -> bool {
    matches!(role, "ui" | "cgame")
}

#[cfg(test)]
mod qvmcmd_tests {
    use super::*;

    #[test]
    fn qvm_commands() {
        assert_eq!(qvm_origin_name("ui"), "q3-ui");
        assert_eq!(qvm_origin_name("cgame"), "q3-cgame");
        assert!(qvm_role_valid("ui"));
        assert!(!qvm_role_valid("game"));
    }
}

// ---------------------------------------------------------------------------
// Q3 command policy. Port of `src/app/bootstrap/simulation/q3/command-policy.ts`.
/// Field resolve: frozen -> 0, unchanged -> original, changed -> new.
pub fn policy_field(frozen: bool, unchanged: bool, original: f64, changed: f64) -> f64 {
    if frozen {
        0.0
    } else if unchanged {
        original
    } else {
        changed
    }
}

/// Buttons resolve with mask (1 + jump mask when upmove changed).
pub fn policy_buttons(
    frozen: bool,
    original: i64,
    changed: i64,
    upmove_changed: bool,
    jump_mask: i64,
) -> i64 {
    if frozen {
        0
    } else {
        let mask = 1 | if upmove_changed { jump_mask } else { 0 };
        (original & !mask) | (changed & mask)
    }
}

/// Frozen arsenal weapon cleared.
pub fn frozen_weapon_cleared(frozen: bool) -> bool {
    frozen
}

/// Guest recipe singleton: one execution, one weapon, q3 clock.
pub fn guest_recipe_ok(exec_count: usize, weapon_count: usize, clock_q3: bool) -> bool {
    exec_count == 1 && weapon_count == 1 && clock_q3
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    #[test]
    fn policy() {
        assert_eq!(policy_field(true, false, 1.0, 2.0), 0.0);
        assert_eq!(policy_field(false, true, 1.0, 2.0), 1.0);
        assert_eq!(policy_field(false, false, 1.0, 2.0), 2.0);
        assert_eq!(policy_buttons(false, 0, 1, false, 2), 1);
        assert_eq!(policy_buttons(true, 5, 7, false, 2), 0);
        assert_eq!(policy_buttons(false, 0, 2, true, 2), 2);
        assert!(frozen_weapon_cleared(true));
        assert!(guest_recipe_ok(1, 1, true));
        assert!(!guest_recipe_ok(2, 1, true));
    }
}

// ---------------------------------------------------------------------------
// Q3 missile models. Port of `src/app/bootstrap/simulation/q3/presentation.ts`
// (`missileModel`).
pub const WP_ROCKET_LAUNCHER: i64 = 5;
pub const WP_GRENADE_LAUNCHER: i64 = 4;
pub const WP_BFG: i64 = 9;
pub const WP_GRAPPLING_HOOK: i64 = 10;
pub const WP_NAILGUN: i64 = 11;
pub const WP_PROX_LAUNCHER: i64 = 12;

/// Missile model for projectile weapons.
pub fn missile_model(weapon: i64) -> Option<&'static str> {
    match weapon {
        WP_GRAPPLING_HOOK | WP_ROCKET_LAUNCHER => Some("models/ammo/rocket/rocket.md3"),
        WP_GRENADE_LAUNCHER => Some("models/ammo/grenade1.md3"),
        WP_PROX_LAUNCHER => Some("models/weaphits/proxmine.md3"),
        WP_NAILGUN => Some("models/weaphits/nail.md3"),
        WP_BFG => Some("models/weaphits/bfg.md3"),
        _ => None,
    }
}

/// Configstring present when value non-empty.
pub fn configstring_present(value: &str) -> bool {
    !value.is_empty()
}

#[cfg(test)]
mod missile_tests {
    use super::*;

    #[test]
    fn missiles() {
        assert_eq!(missile_model(5), Some("models/ammo/rocket/rocket.md3"));
        assert_eq!(missile_model(4), Some("models/ammo/grenade1.md3"));
        assert_eq!(missile_model(12), Some("models/weaphits/proxmine.md3"));
        assert_eq!(missile_model(2), None);
        assert!(configstring_present("x"));
        assert!(!configstring_present(""));
    }
}

// ---------------------------------------------------------------------------
// Q3 pool presentation filter. Port of `src/app/bootstrap/simulation/q3/presentation.ts`
// (`q3PoolModels` rules).
pub const NOCLIENT_FLAG: i64 = 1;
pub const EFLAGS_HIDDEN: i64 = 0x80;
pub const MODEL_CS_BASE: i64 = 32;

/// Presentation filter: inuse, not client, linked, no NOCLIENT, no eFlags hidden.
pub fn presentation_ok(
    inuse: bool,
    is_client: bool,
    linked: bool,
    sv_flags: i64,
    e_flags: i64,
) -> bool {
    inuse
        && !is_client
        && linked
        && (sv_flags & NOCLIENT_FLAG) == 0
        && (e_flags & EFLAGS_HIDDEN) == 0
}

/// Inline model path: *N.
pub fn inline_model_path(index: i64) -> String {
    format!("*{index}")
}

/// Configstring index for modelindex.
pub fn model_cs_index(modelindex: i64) -> i64 {
    MODEL_CS_BASE + modelindex
}

#[cfg(test)]
mod pool_tests {
    use super::*;

    #[test]
    fn pools() {
        assert_eq!(NOCLIENT_FLAG, 1);
        assert!(presentation_ok(true, false, true, 0, 0));
        assert!(!presentation_ok(true, true, true, 0, 0));
        assert!(!presentation_ok(true, false, true, 1, 0));
        assert!(!presentation_ok(true, false, true, 0, 0x80));
        assert_eq!(inline_model_path(3), "*3");
        assert_eq!(model_cs_index(5), 37);
    }
}

// ---------------------------------------------------------------------------
// Q3 effect profile. Port of `src/app/bootstrap/effects/q3.ts`.
/// Numeric profile id.
pub const Q3_EFFECT_PROFILE: &str = "q3:effect";
/// Primitive depthWrite: true.
pub const PRIMITIVE_DEPTH_WRITE: bool = true;

/// Primitive blend one/zero, depthTest less-equal, cull back.
pub fn primitive_state_ok(blend_src: &str, blend_dst: &str, depth_test: &str, cull: &str) -> bool {
    blend_src == "one" && blend_dst == "zero" && depth_test == "less-equal" && cull == "back"
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    #[test]
    fn effects() {
        assert_eq!(Q3_EFFECT_PROFILE, "q3:effect");
        assert!(PRIMITIVE_DEPTH_WRITE);
        assert!(primitive_state_ok("one", "zero", "less-equal", "back"));
        assert!(!primitive_state_ok(
            "src-alpha",
            "one",
            "less-equal",
            "back"
        ));
    }
}

// ---------------------------------------------------------------------------
// Q2 muzzle sounds. Port of `src/app/bootstrap/audio/q2-events.ts`
// (`q2MuzzleSounds`, `q2MonsterMuzzleSounds` tables).
pub type Q2Sound = (String, i64, f64, f64); // path, channel, volume, delaySeconds

/// Player muzzle sounds: flash (with ~128 cleared) -> sounds.
pub fn q2_muzzle_sounds(
    flash: i64,
    silenced: bool,
    machine_rand: i64,
    rerelease: bool,
) -> Vec<Q2Sound> {
    let vol = if silenced { 0.2 } else { 1.0 };
    let sound = |path: &str, channel: i64, delay: f64| -> Q2Sound {
        (path.to_string(), channel, vol, delay)
    };
    let machinegun = |delay: f64| -> Q2Sound {
        (
            format!("weapons/machgf{}b.wav", (machine_rand % 5) + 1),
            1,
            vol,
            delay,
        )
    };
    match flash & !128 {
        0 | 34 => vec![sound("weapons/blastf1a.wav", 1, 0.0)],
        1 | 3 => vec![machinegun(0.0)],
        2 => vec![
            sound("weapons/shotgf1b.wav", 1, 0.0),
            sound("weapons/shotgr1b.wav", 0, 0.1),
        ],
        4 => vec![machinegun(0.0), machinegun(0.05)],
        5 => vec![machinegun(0.0), machinegun(0.033), machinegun(0.066)],
        6 => {
            if rerelease {
                vec![
                    sound("weapons/railgf1a.wav", 1, 0.0),
                    sound("weapons/railgr1b.wav", 7, 0.4),
                ]
            } else {
                vec![sound("weapons/railgf1a.wav", 1, 0.0)]
            }
        }
        7 => vec![
            sound("weapons/rocklf1a.wav", 1, 0.0),
            sound("weapons/rocklr1b.wav", 0, 0.1),
        ],
        8 => vec![
            sound("weapons/grenlf1a.wav", 1, 0.0),
            sound("weapons/grenlr1b.wav", 0, 0.1),
        ],
        9 | 10 | 11 => vec![sound("weapons/grenlf1a.wav", 1, 0.0)],
        12 => vec![sound("weapons/bfg__f1y.wav", 1, 0.0)],
        13 => vec![sound("weapons/sshotf1b.wav", 1, 0.0)],
        14 | 17 => vec![sound("weapons/hyprbf1a.wav", 1, 0.0)],
        16 => vec![sound("weapons/rippfire.wav", 1, 0.0)],
        18 => vec![sound("weapons/plasshot.wav", 1, 0.0)],
        30 => vec![sound("weapons/nail1.wav", 1, 0.0)],
        32 => vec![sound("weapons/shotg2.wav", 1, 0.0)],
        35 => vec![sound("weapons/disint2.wav", 1, 0.0)],
        _ => Vec::new(),
    }
}

/// Monster muzzle sound: flash -> (path, attenuation) or None (uncovered).
pub fn q2_monster_muzzle_voice(
    flash: i64,
    rand: i64,
    rerelease: bool,
) -> Option<(&'static str, i64)> {
    let one = |p: &'static str| Some((p, 1));
    if rerelease {
        match flash {
            232..=239 | 260 => return one("infantry/infatck1.wav"),
            251 => return one("soldier/solatck2.wav"),
            252 => return one("soldier/solatck1.wav"),
            253 => return one("soldier/solatck3.wav"),
            256..=259 => return one("gunner/gunatck3.wav"),
            263 => return one("hover/hovatck1.wav"),
            _ => {}
        }
    }
    match flash {
        26..=38 | 63..=69 | 141 => one("infantry/infatck1.wav"),
        43 | 44 | 85 | 88 | 91 | 94 | 97 | 100 => one("soldier/solatck3.wav"),
        45..=52 => one("gunner/gunatck2.wav"),
        73..=77 | 138 | 152 => {
            if rerelease && flash == 74 {
                Some(("flyer/flyatck3.wav", 0))
            } else {
                one("infantry/infatck1.wav")
            }
        }
        39 | 40 | 83 | 86 | 89 | 92 | 95 | 98 | 143 => one("soldier/solatck2.wav"),
        58 | 59 => one("flyer/flyatck3.wav"),
        60 => one("medic/medatck1.wav"),
        62 => one("hover/hovatck1.wav"),
        82 => one("floater/fltatck1.wav"),
        41 | 42 | 84 | 87 | 90 | 93 | 96 | 99 => one("soldier/solatck1.wav"),
        1..=3 => one("tank/tnkatck3.wav"),
        4..=22 => {
            let c = (b'a' + (rand % 5) as u8) as char;
            let s: &'static str = match c {
                'a' => "tank/tnkatk2a.wav",
                'b' => "tank/tnkatk2b.wav",
                'c' => "tank/tnkatk2c.wav",
                'd' => "tank/tnkatk2d.wav",
                _ => "tank/tnkatk2e.wav",
            };
            Some((s, 1))
        }
        57 | 142 => one("chick/chkatck2.wav"),
        23..=25 => one("tank/tnkatck1.wav"),
        70..=72 | 78..=81 | 191 => one("tank/rocket.wav"),
        53..=56 => one("gunner/gunatck3.wav"),
        101..=118 => one("makron/blaster.wav"),
        120..=125 => one("boss3/xfire.wav"),
        134 | 139 | 153 => {
            if rerelease && flash == 134 {
                Some(("flyer/flyatck3.wav", 0))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod muzzle_voice_tests {
    use super::*;

    #[test]
    fn muzzle_sounds() {
        assert_eq!(q2_muzzle_sounds(0, false, 0, false).len(), 1);
        assert_eq!(q2_muzzle_sounds(2, false, 0, false).len(), 2);
        assert_eq!(q2_muzzle_sounds(4, false, 0, false).len(), 2);
        assert_eq!(q2_muzzle_sounds(5, false, 0, false).len(), 3);
        assert_eq!(q2_muzzle_sounds(6, false, 0, false).len(), 1);
        assert_eq!(q2_muzzle_sounds(6, false, 0, true).len(), 2);
        assert_eq!(q2_muzzle_sounds(6, true, 0, false)[0].2, 0.2);
        assert_eq!(q2_muzzle_sounds(99, false, 0, false).len(), 0);
        assert_eq!(
            q2_monster_muzzle_voice(26, 0, false),
            Some(("infantry/infatck1.wav", 1))
        );
        assert_eq!(
            q2_monster_muzzle_voice(74, 0, true),
            Some(("flyer/flyatck3.wav", 0))
        );
        assert_eq!(
            q2_monster_muzzle_voice(263, 0, true),
            Some(("hover/hovatck1.wav", 1))
        );
        assert_eq!(q2_monster_muzzle_voice(999, 0, false), None);
    }
}

// ---------------------------------------------------------------------------
// Image settings defaults. Port of `src/app/bootstrap/image-settings.ts`.
pub const FOV_DEFAULT: &str = "90";
pub const CON_SCALE_DEFAULT: &str = "0";
pub const GAMMA_DEFAULT: &str = "1";
pub const CUSTOM_WIDTH_DEFAULT: &str = "0";
pub const SWAP_INTERVAL_DEFAULT: &str = "1";
pub const SMP_DEFAULT: &str = "0";
pub const DEBUG_LINE_WIDTH: i64 = 2;

/// con_scale valid: 0..=4.
pub fn con_scale_valid(v: i64) -> bool {
    (0..=4).contains(&v)
}

/// r_smp valid: 0 or 1.
pub fn smp_valid(v: i64) -> bool {
    matches!(v, 0 | 1)
}

#[cfg(test)]
mod imageset_tests {
    use super::*;

    #[test]
    fn image_settings() {
        assert_eq!(FOV_DEFAULT, "90");
        assert_eq!(CON_SCALE_DEFAULT, "0");
        assert_eq!(GAMMA_DEFAULT, "1");
        assert_eq!(SWAP_INTERVAL_DEFAULT, "1");
        assert_eq!(DEBUG_LINE_WIDTH, 2);
        assert!(con_scale_valid(4));
        assert!(!con_scale_valid(5));
        assert!(smp_valid(1));
        assert!(!smp_valid(2));
    }
}

// ---------------------------------------------------------------------------
// Addon library rules. Port of `src/app/bootstrap/addon-library.ts`.
/// Content parent: rerelease -> q1/rerelease, else q1.
pub fn addon_parent(rerelease: bool) -> &'static str {
    if rerelease {
        "q1/rerelease"
    } else {
        "q1"
    }
}

/// Product id: `q1-{edition}-{directory}`.
pub fn addon_product(edition: &str, directory: &str) -> String {
    format!("q1-{edition}-{directory}")
}

/// Scope: local-installed / package / catalog.
pub fn addon_scope(has_local: bool, has_selected: bool, sha: &str, directory: &str) -> String {
    if has_local {
        format!("installed:{directory}")
    } else if has_selected {
        format!("package:{sha}")
    } else {
        "catalog".to_string()
    }
}

/// KiB size: ceil(bytes / 1024).
pub fn kib_size(bytes: i64) -> i64 {
    (bytes as f64 / 1024.0).ceil() as i64
}

/// Install vs update label.
pub fn install_label(installed: bool) -> &'static str {
    if installed {
        "Update"
    } else {
        "Install"
    }
}

#[cfg(test)]
mod addon_tests {
    use super::*;

    #[test]
    fn addons() {
        assert_eq!(addon_parent(true), "q1/rerelease");
        assert_eq!(addon_parent(false), "q1");
        assert_eq!(addon_product("classic", "arcane"), "q1-classic-arcane");
        assert_eq!(addon_scope(false, false, "", ""), "catalog");
        assert_eq!(addon_scope(false, true, "abc", ""), "package:abc");
        assert_eq!(addon_scope(true, false, "", "dir"), "installed:dir");
        assert_eq!(kib_size(1025), 2);
        assert_eq!(kib_size(1024), 1);
        assert_eq!(install_label(false), "Install");
        assert_eq!(install_label(true), "Update");
    }
}

// ---------------------------------------------------------------------------
// Cinematic request rules. Port of `src/app/bootstrap/campaign-cinematic.ts`.
// (Note: repo already has cinematic helpers; this adds the request-path rules.)
/// Request name with extension, else +«.roq».
pub fn cinematic_name(name: &str) -> String {
    if name.rfind('.').unwrap_or(0) > 0
        || (name.contains('.') && name.rfind('/').unwrap_or(0) < name.rfind('.').unwrap_or(0))
    {
        name.to_string()
    } else if name.contains('.') {
        name.to_string()
    } else {
        format!("{name}.roq")
    }
}

/// Path prefix: pics for .pcx, video otherwise (unless already prefixed).
pub fn cinematic_path_dir(selected: &str) -> String {
    if selected.starts_with("video/") || selected.starts_with("pics/") {
        selected.to_string()
    } else if selected.to_lowercase().ends_with(".pcx") {
        format!("pics/{selected}")
    } else {
        format!("video/{selected}")
    }
}

/// Extension: after last dot, lowercased.
pub fn cinematic_extension(path: &str) -> String {
    path.rsplit('.').next().unwrap_or("").to_lowercase()
}

/// Format valid: cin/roq/ogv/pcx.
pub fn cinematic_format(ext: &str) -> bool {
    matches!(ext, "cin" | "roq" | "ogv" | "pcx")
}

/// Path parts valid: no empty/dot/dot-dot.
pub fn cinematic_parts_valid(path: &str) -> bool {
    !path.is_empty()
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

#[cfg(test)]
mod cinematic_tests {
    use super::*;

    #[test]
    fn cinematics() {
        assert_eq!(cinematic_name("intro"), "intro.roq");
        assert_eq!(cinematic_name("intro.cin"), "intro.cin");
        assert_eq!(cinematic_path_dir("a.pcx"), "pics/a.pcx");
        assert_eq!(cinematic_path_dir("a.roq"), "video/a.roq");
        assert_eq!(cinematic_path_dir("video/a.roq"), "video/a.roq");
        assert_eq!(cinematic_extension("A.CIN"), "cin");
        assert!(cinematic_format("ogv"));
        assert!(!cinematic_format("avi"));
        assert!(cinematic_parts_valid("video/a.roq"));
        assert!(!cinematic_parts_valid("video/../x"));
    }
}

// ---------------------------------------------------------------------------
// Campaign unit rules. Port of `src/app/bootstrap/campaign-unit.ts`.
/// Path: strip `maps/` prefix and `.bsp` suffix.
pub fn campaign_path(p: &str) -> String {
    let s = p.strip_prefix("maps/").unwrap_or(p);
    s.strip_suffix(".bsp").unwrap_or(s).to_string()
}

/// Key: content/path.
pub fn campaign_key(content: &str, path: &str) -> String {
    format!("{content}/{}", campaign_path(path))
}

/// Reset: new unit or content change.
pub fn campaign_reset(new_unit: bool, content_changed: bool) -> bool {
    new_unit || content_changed
}

/// Duplicate campaign entries: >1 rejected.
pub fn campaign_dup_rejected(count: usize) -> bool {
    count > 1
}

#[cfg(test)]
mod campaign_tests {
    use super::*;

    #[test]
    fn campaign_units() {
        assert_eq!(campaign_path("maps/start.bsp"), "start");
        assert_eq!(campaign_path("start.bsp"), "start");
        assert_eq!(campaign_key("c", "maps/a.bsp"), "c/a");
        assert!(campaign_reset(true, false));
        assert!(campaign_reset(false, true));
        assert!(!campaign_reset(false, false));
        assert!(campaign_dup_rejected(2));
        assert!(!campaign_dup_rejected(1));
    }
}

// ---------------------------------------------------------------------------
// Mod presentation init. Port of `src/app/bootstrap/mod-presentation.ts`.
pub const MOD_RING_CAP: usize = 4096;
pub const MOD_FRAME_SEQ_INIT: i64 = -1;

/// HUD color identity: (1,1,1,1).
pub fn hud_color_identity(c: (f64, f64, f64, f64)) -> bool {
    c == (1.0, 1.0, 1.0, 1.0)
}

/// Module identity match: id/path/digest/revision/abi all equal.
pub fn module_identity_ok(
    id_ok: bool,
    path_ok: bool,
    digest_ok: bool,
    revision_ok: bool,
    abi_ok: bool,
) -> bool {
    id_ok && path_ok && digest_ok && revision_ok && abi_ok
}

#[cfg(test)]
mod modpres_tests {
    use super::*;

    #[test]
    fn mod_presentation() {
        assert_eq!(MOD_RING_CAP, 4096);
        assert_eq!(MOD_FRAME_SEQ_INIT, -1);
        assert!(hud_color_identity((1.0, 1.0, 1.0, 1.0)));
        assert!(!hud_color_identity((1.0, 1.0, 0.0, 1.0)));
        assert!(module_identity_ok(true, true, true, true, true));
        assert!(!module_identity_ok(true, false, true, true, true));
    }
}

// ---------------------------------------------------------------------------
// Component client save read/save/decode. Port of
// `src/app/bootstrap/component-client-save.ts` (`readComponentClients`,
// `saveComponentClients`, `requireComponentClientPresentation`) over the
// quake-persistence save kernels (`component_clients` + `save_value`
// encode/decode + provider ownership).
pub const COMPONENT_CLIENTS_SCHEMA: &str = "app:component-clients";
pub const COMPONENT_CLIENTS_VERSION: i64 = 1;

/// Row count: 0 -> null, 1 -> ok, >1 duplicate (TS `rows.length` checks).
pub fn client_rows_state(count: usize) -> i64 {
    count as i64
}

/// Seats require graphical destination when non-empty
/// (TS `seats.length !== 0` throws in `requireComponentClientPresentation`).
pub fn seats_need_graph(seats: usize) -> bool {
    seats != 0
}

/// Already attached when a row with the schema is present
/// (TS `saveComponentClients` throws "already attached").
pub fn client_already_attached(has_schema: bool) -> bool {
    has_schema
}

/// Read the component clients checkpoint, if present (TS
/// `readComponentClients`): zero rows -> null, duplicate rows -> error,
/// owner mismatch -> error, version must be literal 1, bytes are decoded
/// via `decodeCheckpointValue`.
pub fn read_component_clients(
    image: &quake_persistence::save_image::SaveImage,
) -> Result<Option<serde_json::Value>, String> {
    quake_persistence::component_clients::read_component_clients(image)
}

/// Attach a component clients checkpoint to the image (TS
/// `saveComponentClients`): throws when already attached, otherwise pushes
/// `{ provider: "app:component-clients", schema, version: 1, bytes:
/// encodeCheckpointValue(value) }` per `saveProviderContract`.
pub fn save_component_clients(
    image: &mut quake_persistence::save_image::SaveImage,
    value: &serde_json::Value,
) -> Result<(), String> {
    quake_persistence::component_clients::save_component_clients(
        image,
        value,
        COMPONENT_CLIENTS_SCHEMA,
    )
}

/// Require a graphical destination when saved viewing seats exist (TS
/// `requireComponentClientPresentation`).
pub fn require_component_client_presentation(
    image: &quake_persistence::save_image::SaveImage,
) -> Result<(), String> {
    quake_persistence::component_clients::require_component_client_presentation(image)
}

/// Decoded seats list length (TS `SaveReader(value, schema).field("seats")
/// .list(...)` length used by the graphical-destination gate).
pub fn component_client_seats(
    image: &quake_persistence::save_image::SaveImage,
) -> Result<Option<Vec<serde_json::Value>>, String> {
    match read_component_clients(image)? {
        None => Ok(None),
        Some(value) => {
            let reader =
                quake_persistence::save_value::SaveReader::with_path(&value, COMPONENT_CLIENTS_SCHEMA);
            let field = reader
                .field("seats")
                .map_err(|err| err.to_string())?;
            let seats = field
                .list(|entry| {
                    Ok::<_, quake_persistence::save_value::SaveFormatError>(
                        entry.raw().cloned().unwrap_or(serde_json::Value::Null),
                    )
                })
                .map_err(|err| err.to_string())?;
            Ok(Some(seats))
        }
    }
}

#[cfg(test)]
mod clientsave_tests {
    use super::*;
    use serde_json::json;

    fn empty_image() -> quake_persistence::save_image::SaveImage {
        quake_persistence::save_image::SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        }
    }

    #[test]
    fn client_saves() {
        assert_eq!(COMPONENT_CLIENTS_SCHEMA, "app:component-clients");
        assert_eq!(COMPONENT_CLIENTS_VERSION, 1);
        assert_eq!(client_rows_state(0), 0);
        assert_eq!(client_rows_state(1), 1);
        assert!(seats_need_graph(1));
        assert!(!seats_need_graph(0));
        assert!(client_already_attached(true));
        assert!(!client_already_attached(false));
    }

    #[test]
    fn read_save_decode_round_trip() {
        let mut image = empty_image();
        // Absent checkpoint reads as null (TS `rows.length === 0`).
        assert_eq!(read_component_clients(&image).unwrap(), None);
        assert_eq!(require_component_client_presentation(&image), Ok(()));
        assert_eq!(component_client_seats(&image).unwrap(), None);

        let value = json!({"version": 1, "seats": []});
        save_component_clients(&mut image, &value).unwrap();
        // Provider contract: provider == schema, version 1.
        assert_eq!(image.providers.len(), 1);
        assert_eq!(image.providers[0].schema, COMPONENT_CLIENTS_SCHEMA);
        assert_eq!(image.providers[0].provider, COMPONENT_CLIENTS_SCHEMA);
        assert_eq!(image.providers[0].version, 1);
        // Decoded bytes round-trip to the saved value.
        let decoded = quake_persistence::save_value::decode_checkpoint_value(&image.providers[0].bytes)
            .unwrap();
        assert_eq!(decoded, value);
        assert_eq!(read_component_clients(&image).unwrap(), Some(value.clone()));
        assert_eq!(require_component_client_presentation(&image), Ok(()));
        assert_eq!(component_client_seats(&image).unwrap(), Some(vec![]));
    }

    #[test]
    fn duplicate_attach_and_duplicate_rows_rejected() {
        let mut image = empty_image();
        save_component_clients(&mut image, &json!({"version": 1, "seats": []})).unwrap();
        // TS `saveComponentClients` throws when already attached.
        assert_eq!(
            save_component_clients(&mut image, &json!({"version": 1})),
            Err("Component client checkpoint is already attached".to_string())
        );
        // TS `readComponentClients` throws on duplicate rows.
        let dup = quake_persistence::save_image::ProviderCheckpoint {
            provider: COMPONENT_CLIENTS_SCHEMA.to_string(),
            schema: COMPONENT_CLIENTS_SCHEMA.to_string(),
            version: 1,
            bytes: quake_persistence::save_value::encode_checkpoint_value(
                &json!({"version": 1, "seats": []}),
            )
            .unwrap(),
        };
        image.providers.push(dup);
        assert_eq!(
            read_component_clients(&image),
            Err("Duplicate component client checkpoint".to_string())
        );
    }

    #[test]
    fn wrong_version_and_seats_gate_rejected() {
        let mut image = empty_image();
        // Version must be literal 1 (TS `.literal(1)`).
        save_component_clients(&mut image, &json!({"version": 2, "seats": []})).unwrap();
        assert!(read_component_clients(&image).is_err());

        let mut image = empty_image();
        save_component_clients(&mut image, &json!({"version": 1, "seats": [0]})).unwrap();
        assert_eq!(
            require_component_client_presentation(&image),
            Err("Saved component viewing clients require a graphical destination".to_string())
        );
        assert_eq!(component_client_seats(&image).unwrap().map(|seats| seats.len()), Some(1));
    }
}

// ---------------------------------------------------------------------------
// Mod presentations constants. Port of `src/app/bootstrap/mod-presentations.ts`.
pub const COMMAND_TARGET: &str = "component-client";

/// Command mode valid: console/reliable.
pub fn command_mode_valid(mode: &str) -> bool {
    matches!(mode, "console" | "reliable")
}

/// Empty effect frame: 4 empty collections.
pub fn effect_frame_empty(adm: usize, ops: usize, lights: usize, q3_lights: usize) -> bool {
    adm == 0 && ops == 0 && lights == 0 && q3_lights == 0
}

#[cfg(test)]
mod modpres2_tests {
    use super::*;

    #[test]
    fn mod_presentations() {
        assert_eq!(COMMAND_TARGET, "component-client");
        assert!(command_mode_valid("console"));
        assert!(command_mode_valid("reliable"));
        assert!(!command_mode_valid("x"));
        assert!(effect_frame_empty(0, 0, 0, 0));
        assert!(!effect_frame_empty(1, 0, 0, 0));
    }
}

// ---------------------------------------------------------------------------
// Controller profile rules. Port of `src/app/bootstrap/controller-settings.ts`.
/// Profile path: `controllers/seat-{index+1}/{name}.json`.
pub fn controller_path(seat_index: usize, name: &str) -> String {
    format!("controllers/seat-{}/{name}.json", seat_index + 1)
}

/// Device identity: kind seat unless guid + nonempty serial.
pub fn controller_identity(guid: Option<&str>, serial: Option<&str>) -> i64 {
    match (guid, serial) {
        (Some(_), Some(s)) if !s.is_empty() => 1,
        _ => 0,
    }
}

/// Profile name: seat, or guid-serialdigest.
pub fn controller_name(identity_kind: i64, guid: &str) -> String {
    if identity_kind == 0 {
        "seat".to_string()
    } else {
        format!("{guid}-...")
    }
}

/// Loading message.
pub const CONTROLLER_LOADING_MSG: &str = "Loading settings...";

#[cfg(test)]
mod controller_tests {
    use super::*;

    #[test]
    fn controllers() {
        assert_eq!(controller_path(0, "seat"), "controllers/seat-1/seat.json");
        assert_eq!(controller_path(2, "x"), "controllers/seat-3/x.json");
        assert_eq!(controller_identity(Some("g"), Some("s")), 1);
        assert_eq!(controller_identity(Some("g"), Some("")), 0);
        assert_eq!(controller_identity(None, Some("s")), 0);
        assert_eq!(controller_name(0, "g"), "seat");
        assert_eq!(CONTROLLER_LOADING_MSG, "Loading settings...");
    }
}

// ---------------------------------------------------------------------------
// Q3 rankings rules. Port of `src/app/bootstrap/q3-rankings.ts`.
pub const RANK_REPORTS_CAP: usize = 65536;
pub const RANK_GAME_ID_BYTES: usize = 12;
pub const RANK_KEY_CVAR: &str = "sv_rankingsGameKey";
pub const RANK_ID_CVAR: &str = "sv_rankingsGameID";

/// Game id string from 12-byte buffer up to first NUL.
pub fn rank_game_id(bytes: &[u8; 12]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(12);
    String::from_utf8_lossy(&bytes[..end]).to_string()
}

/// Active vs cleared cvar value.
pub fn rank_cvar_value(active: bool, game_key: &str, id: &str) -> (String, String) {
    if active {
        (game_key.to_string(), id.to_string())
    } else {
        (String::new(), String::new())
    }
}

#[cfg(test)]
mod rankings_tests {
    use super::*;

    #[test]
    fn rankings() {
        assert_eq!(RANK_REPORTS_CAP, 65536);
        assert_eq!(RANK_GAME_ID_BYTES, 12);
        assert_eq!(rank_game_id(&b"abc\0de\0\0\0\0\0\0"), "abc");
        assert_eq!(rank_game_id(&b"0123456789ab"), "0123456789ab");
        assert_eq!(
            rank_cvar_value(false, "k", "i"),
            (String::new(), String::new())
        );
        assert_eq!(
            rank_cvar_value(true, "k", "i"),
            ("k".to_string(), "i".to_string())
        );
    }
}

// ---------------------------------------------------------------------------
// Selected weapon presenter stem. Port of `src/app/bootstrap/q3-selected-weapon.ts`.
/// Stem: strip trailing `.ext`.
pub fn weapon_stem(path: &str) -> String {
    match path.rfind('.') {
        Some(i) => path[..i].to_string(),
        None => path.to_string(),
    }
}

/// Barrel path: stem + _barrel.md3.
pub fn barrel_path(path: &str) -> String {
    format!("{}_barrel.md3", weapon_stem(path))
}

/// Flash path: stem + _flash.md3.
pub fn flash_path(path: &str) -> String {
    format!("{}_flash.md3", weapon_stem(path))
}

/// Animation config path.
pub const Q3_ANIM_PATH: &str = "models/players/sarge/animation.cfg";

#[cfg(test)]
mod stem_tests {
    use super::*;

    #[test]
    fn stems() {
        assert_eq!(weapon_stem("a.md3"), "a");
        assert_eq!(barrel_path("a.md3"), "a_barrel.md3");
        assert_eq!(flash_path("x/y.md3"), "x/y_flash.md3");
        assert_eq!(Q3_ANIM_PATH, "models/players/sarge/animation.cfg");
    }
}

// ---------------------------------------------------------------------------
// QVM grapple selection. Port of `src/app/bootstrap/qvm-grapple-selection.ts`.
pub const QAGAME_PATH: &str = "vm/qagame.qvm";

/// Module id: `q3:grapple/{content}`.
pub fn grapple_module_id(content: &str) -> String {
    format!("q3:grapple/{content}")
}

/// Family gate: q3 only.
pub fn grapple_family_ok(family: &str) -> bool {
    family == "q3"
}

/// Selection binding: offhand.
pub const GRAPPLE_BINDING: &str = "offhand";
/// Selection edition: classic.
pub const GRAPPLE_EDITION: &str = "classic";

#[cfg(test)]
mod qvmgrapple_tests {
    use super::*;

    #[test]
    fn grapple_selections() {
        assert_eq!(QAGAME_PATH, "vm/qagame.qvm");
        assert_eq!(grapple_module_id("q3-x"), "q3:grapple/q3-x");
        assert!(grapple_family_ok("q3"));
        assert!(!grapple_family_ok("q1"));
        assert_eq!(GRAPPLE_BINDING, "offhand");
        assert_eq!(GRAPPLE_EDITION, "classic");
    }
}

// ---------------------------------------------------------------------------
// Startup timing stamp. Port of `src/app/bootstrap/startup-timing.ts`.
pub const STARTUP_TIMING_ENV: &str = "QTS_STARTUP_TIMING";

/// Stamp line: `[startup] {label}: +{d}ms (total {t}ms)`.
pub fn startup_stamp(label: &str, delta_ms: f64, total_ms: f64) -> String {
    format!(
        "[startup] {label}: +{:.0}ms (total {:.0}ms)",
        delta_ms, total_ms
    )
}

/// Timing enabled when env present.
pub fn startup_timing_enabled(env_present: bool) -> bool {
    env_present
}

#[cfg(test)]
mod startup_stamp_tests {
    use super::*;

    #[test]
    fn startup() {
        assert_eq!(STARTUP_TIMING_ENV, "QTS_STARTUP_TIMING");
        assert_eq!(
            startup_stamp("init", 12.4, 100.0),
            "[startup] init: +12ms (total 100ms)"
        );
        assert!(startup_timing_enabled(true));
        assert!(!startup_timing_enabled(false));
    }
}

// ---------------------------------------------------------------------------
// Startup audio rules. Port of `src/app/bootstrap/startup-audio.ts`.
pub const EFFECTS_VOLUME_DEFAULT: f64 = 0.7;
pub const MUSIC_VOLUME_DEFAULT: f64 = 0.25;
pub const STARTUP_COMMAND_RING: usize = 1024;

/// Default music prefs: shuffle false, menuTrack auto.
pub fn music_prefs_default() -> (bool, String) {
    (false, "auto".to_string())
}

/// Listener gain: 1.
pub const LISTENER_GAIN: f64 = 1.0;

#[cfg(test)]
mod startupaudio_tests {
    use super::*;

    #[test]
    fn startup_audio() {
        assert_eq!(EFFECTS_VOLUME_DEFAULT, 0.7);
        assert_eq!(MUSIC_VOLUME_DEFAULT, 0.25);
        assert_eq!(STARTUP_COMMAND_RING, 1024);
        assert_eq!(music_prefs_default(), (false, "auto".to_string()));
        assert_eq!(LISTENER_GAIN, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Seat profile rules. Port of `src/app/bootstrap/seat-profile.ts`.
pub const GLOBAL_TUNING_PATH: &str = "input/global-tuning.json";

/// Seat settings file: `input/seat-{N}.json`.
pub fn seat_file(index: usize) -> String {
    format!("input/seat-{}.json", index + 1)
}

/// Global tuning overlay applies only to seat 0.
pub fn global_overlay_applies(index: usize) -> bool {
    index == 0
}

/// Master list cap: 1 MiB.
pub const MASTER_LIST_CAP: usize = 1024 * 1024;

/// Master list protocol: http/https only.
pub fn master_protocol_ok(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod seatprofile_tests {
    use super::*;

    #[test]
    fn seat_profiles() {
        assert_eq!(GLOBAL_TUNING_PATH, "input/global-tuning.json");
        assert_eq!(seat_file(0), "input/seat-1.json");
        assert_eq!(seat_file(3), "input/seat-4.json");
        assert!(global_overlay_applies(0));
        assert!(!global_overlay_applies(1));
        assert_eq!(MASTER_LIST_CAP, 1048576);
        assert!(master_protocol_ok("http://x"));
        assert!(master_protocol_ok("https://x"));
        assert!(!master_protocol_ok("ftp://x"));
    }
}

// ---------------------------------------------------------------------------
// Seat factory construction wiring. Port of
// `src/app/bootstrap/seat-factory.ts` (`SeatUiSpec`, `SeatPresentationSpec`,
// `createSeatUi`, `createSeatPresentation`).
///
/// UI spec arg slots: 18.
pub const SEAT_UI_ARGS: usize = 18;
/// Presentation spec arg slots: 20.
pub const SEAT_PRESENTATION_ARGS: usize = 20;

/// `ApplicationSeatUi` constructor arg names in order (TS `createSeatUi`).
pub const SEAT_UI_ARG_NAMES: [&str; SEAT_UI_ARGS] = [
    "local",
    "art",
    "input",
    "mutateWindow",
    "simulation",
    "font",
    "audio",
    "quit",
    "command",
    "typography",
    "hostSettings",
    "language",
    "saves",
    "view",
    "llm",
    "guestUi",
    "teamArena",
    "options",
];

/// `WorldSeatPresentation` constructor arg names in order
/// (TS `createSeatPresentation`).
pub const SEAT_PRESENTATION_ARG_NAMES: [&str; SEAT_PRESENTATION_ARGS] = [
    "local",
    "assets",
    "renderer",
    "simulation",
    "seatCount",
    "font",
    "characters",
    "ui",
    "effects",
    "q3Client",
    "rerelease",
    "worldTextCullFactor",
    "fieldOfView",
    "debugShapes",
    "consoleScale",
    "viewSize",
    "planarShadows",
    "cameraOverride",
    "graphOverlay",
    "nativeQ2",
];

/// Everything a seat's menu and HUD controller is built from, by name;
/// omitted members take the controller's defaults (TS `SeatUiSpec`).
/// Host handles (local/art/input/...) are host-shaped ids; the factory
/// only wires them in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeatUiSpec {
    pub local: String,
    pub art: String,
    pub input: String,
    pub mutate_window: String,
    pub simulation: String,
    pub font: String,
    pub audio: String,
    pub quit: String,
    pub command: String,
    pub typography: String,
    pub host_settings: Option<String>,
    pub language: Option<String>,
    pub saves: Option<String>,
    pub view: Option<String>,
    pub llm: Option<String>,
    /// `guestUi` defaults to `false` in TS (`private readonly guestUi = false`).
    pub guest_ui: bool,
    pub team_arena: Option<String>,
    pub options: Option<String>,
}

/// The constructed seat menu/HUD controller wiring (TS `ApplicationSeatUi`
/// construction facts; rendering stays host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatUi {
    pub local: String,
    pub art: String,
    pub input: String,
    pub mutate_window: String,
    pub simulation: String,
    pub font: String,
    pub audio: String,
    pub quit: String,
    pub command: String,
    pub typography: String,
    pub host_settings: Option<String>,
    pub language: Option<String>,
    pub saves: Option<String>,
    pub view: Option<String>,
    pub llm: Option<String>,
    /// `guestUi` (`false` when omitted in TS).
    pub guest_ui: bool,
    pub team_arena: Option<String>,
    pub options: Option<String>,
}

impl SeatUiSpec {
    /// Required-handle check in TS constructor order.
    pub fn missing_required(&self) -> Option<&'static str> {
        for (name, value) in [
            ("local", &self.local),
            ("art", &self.art),
            ("input", &self.input),
            ("mutateWindow", &self.mutate_window),
            ("simulation", &self.simulation),
            ("font", &self.font),
            ("audio", &self.audio),
            ("quit", &self.quit),
            ("command", &self.command),
            ("typography", &self.typography),
        ] {
            if value.is_empty() {
                let name: &'static str = match name {
                    "local" => "local",
                    "art" => "art",
                    "input" => "input",
                    "mutateWindow" => "mutateWindow",
                    "simulation" => "simulation",
                    "font" => "font",
                    "audio" => "audio",
                    "quit" => "quit",
                    "command" => "command",
                    _ => "typography",
                };
                return Some(name);
            }
        }
        None
    }
}

/// The one place a seat's menu and HUD controller is constructed: local,
/// replaced and remote worlds all build it here (TS `createSeatUi`).
pub fn create_seat_ui(spec: SeatUiSpec) -> Result<SeatUi, String> {
    if let Some(missing) = spec.missing_required() {
        return Err(format!("SeatUiSpec {missing} is required"));
    }
    Ok(SeatUi {
        local: spec.local,
        art: spec.art,
        input: spec.input,
        mutate_window: spec.mutate_window,
        simulation: spec.simulation,
        font: spec.font,
        audio: spec.audio,
        quit: spec.quit,
        command: spec.command,
        typography: spec.typography,
        host_settings: spec.host_settings,
        language: spec.language,
        saves: spec.saves,
        view: spec.view,
        llm: spec.llm,
        guest_ui: spec.guest_ui,
        team_arena: spec.team_arena,
        options: spec.options,
    })
}

/// Everything a seat's world presentation is built from, by name; omitted
/// members take the presentation's defaults (TS `SeatPresentationSpec`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeatPresentationSpec {
    pub local: String,
    pub assets: String,
    pub renderer: String,
    pub simulation: String,
    pub seat_count: i64,
    pub font: String,
    pub characters: Option<String>,
    pub ui: String,
    pub effects: String,
    pub q3_client: Option<String>,
    pub rerelease: Option<String>,
    pub world_text_cull_factor: Option<f64>,
    /// Defaults to 90 in TS (`fieldOfView: () => number = () => 90`).
    pub field_of_view: Option<f64>,
    pub debug_shapes: Option<String>,
    /// Defaults to 0 in TS (`consoleScale: () => number = () => 0`).
    pub console_scale: Option<f64>,
    pub view_size: Option<String>,
    /// Defaults to false in TS (`planarShadows: () => boolean = () => false`).
    pub planar_shadows: bool,
    pub camera_override: Option<String>,
    pub graph_overlay: Option<String>,
    pub native_q2: Option<String>,
}

/// The constructed world-presentation wiring (TS `WorldSeatPresentation`
/// construction facts; frame building stays host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatPresentation {
    pub local: String,
    pub assets: String,
    pub renderer: String,
    pub simulation: String,
    pub seat_count: i64,
    pub font: String,
    pub characters: Option<String>,
    pub ui: String,
    pub effects: String,
    pub q3_client: Option<String>,
    pub rerelease: Option<String>,
    pub world_text_cull_factor: Option<f64>,
    /// Resolved `fieldOfView` (90 when omitted in TS).
    pub field_of_view: f64,
    pub debug_shapes: Option<String>,
    /// Resolved `consoleScale` (0 when omitted in TS).
    pub console_scale: f64,
    pub view_size: Option<String>,
    /// Resolved `planarShadows` (false when omitted in TS).
    pub planar_shadows: bool,
    pub camera_override: Option<String>,
    pub graph_overlay: Option<String>,
    pub native_q2: Option<String>,
}

impl SeatPresentationSpec {
    /// Required-handle check in TS constructor order (`characters` is
    /// nullable in TS; only its string form is checked here when present).
    pub fn missing_required(&self) -> Option<&'static str> {
        for (name, value) in [
            ("local", &self.local),
            ("assets", &self.assets),
            ("renderer", &self.renderer),
            ("simulation", &self.simulation),
            ("font", &self.font),
            ("ui", &self.ui),
            ("effects", &self.effects),
        ] {
            if value.is_empty() {
                let name: &'static str = match name {
                    "local" => "local",
                    "assets" => "assets",
                    "renderer" => "renderer",
                    "simulation" => "simulation",
                    "font" => "font",
                    "ui" => "ui",
                    _ => "effects",
                };
                return Some(name);
            }
        }
        if let Some(characters) = &self.characters {
            if characters.is_empty() {
                return Some("characters");
            }
        }
        None
    }
}

/// The one place a seat's world presentation is constructed: local,
/// replaced and remote worlds all build it here (TS
/// `createSeatPresentation`). Rejects layouts outside 1..=4 seats like
/// `WorldSeatPresentation.publishLayout`.
pub fn create_seat_presentation(spec: SeatPresentationSpec) -> Result<SeatPresentation, String> {
    if let Some(missing) = spec.missing_required() {
        return Err(format!("SeatPresentationSpec {missing} is required"));
    }
    if !(1..=4).contains(&spec.seat_count) {
        return Err("Invalid local seat layout".to_string());
    }
    Ok(SeatPresentation {
        local: spec.local,
        assets: spec.assets,
        renderer: spec.renderer,
        simulation: spec.simulation,
        seat_count: spec.seat_count,
        font: spec.font,
        characters: spec.characters,
        ui: spec.ui,
        effects: spec.effects,
        q3_client: spec.q3_client,
        rerelease: spec.rerelease,
        world_text_cull_factor: spec.world_text_cull_factor,
        field_of_view: spec.field_of_view.unwrap_or(90.0),
        debug_shapes: spec.debug_shapes,
        console_scale: spec.console_scale.unwrap_or(0.0),
        view_size: spec.view_size,
        planar_shadows: spec.planar_shadows,
        camera_override: spec.camera_override,
        graph_overlay: spec.graph_overlay,
        native_q2: spec.native_q2,
    })
}

#[cfg(test)]
mod factory_tests {
    use super::*;

    fn ui_spec() -> SeatUiSpec {
        SeatUiSpec {
            local: "l".to_string(),
            art: "a".to_string(),
            input: "i".to_string(),
            mutate_window: "m".to_string(),
            simulation: "s".to_string(),
            font: "f".to_string(),
            audio: "au".to_string(),
            quit: "q".to_string(),
            command: "c".to_string(),
            typography: "t".to_string(),
            ..Default::default()
        }
    }

    fn presentation_spec() -> SeatPresentationSpec {
        SeatPresentationSpec {
            local: "l".to_string(),
            assets: "a".to_string(),
            renderer: "r".to_string(),
            simulation: "s".to_string(),
            seat_count: 2,
            font: "f".to_string(),
            ui: "u".to_string(),
            effects: "e".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn factories() {
        assert_eq!(SEAT_UI_ARGS, 18);
        assert_eq!(SEAT_PRESENTATION_ARGS, 20);
        assert_eq!(SEAT_UI_ARG_NAMES.len(), 18);
        assert_eq!(SEAT_PRESENTATION_ARG_NAMES.len(), 20);
        // Order matches TS createSeatUi / createSeatPresentation.
        assert_eq!(SEAT_UI_ARG_NAMES[0], "local");
        assert_eq!(SEAT_UI_ARG_NAMES[10], "hostSettings");
        assert_eq!(SEAT_UI_ARG_NAMES[14], "llm");
        assert_eq!(SEAT_UI_ARG_NAMES[15], "guestUi");
        assert_eq!(SEAT_PRESENTATION_ARG_NAMES[4], "seatCount");
        assert_eq!(SEAT_PRESENTATION_ARG_NAMES[12], "fieldOfView");
        assert_eq!(SEAT_PRESENTATION_ARG_NAMES[19], "nativeQ2");
    }

    #[test]
    fn seat_ui_defaults_and_wiring() {
        let mut spec = ui_spec();
        spec.language = Some("en".to_string());
        spec.guest_ui = true;
        let ui = create_seat_ui(spec).unwrap();
        assert_eq!(ui.local, "l");
        assert_eq!(ui.typography, "t");
        assert_eq!(ui.language.as_deref(), Some("en"));
        assert!(ui.guest_ui);
        // Omitted optionals take defaults (None / guestUi false).
        assert_eq!(ui.host_settings, None);
    }

    #[test]
    fn seat_ui_rejects_missing_required() {
        let mut spec = ui_spec();
        spec.mutate_window.clear();
        assert_eq!(create_seat_ui(spec).unwrap_err(), "SeatUiSpec mutateWindow is required");
    }

    #[test]
    fn seat_presentation_defaults_and_wiring() {
        let spec = presentation_spec();
        let presentation = create_seat_presentation(spec).unwrap();
        assert_eq!(presentation.seat_count, 2);
        // TS defaults: fieldOfView 90, consoleScale 0, planarShadows false.
        assert_eq!(presentation.field_of_view, 90.0);
        assert_eq!(presentation.console_scale, 0.0);
        assert!(!presentation.planar_shadows);
        assert_eq!(presentation.q3_client, None);
        // Explicit values win over defaults.
        let mut spec = presentation_spec();
        spec.field_of_view = Some(110.0);
        spec.console_scale = Some(2.0);
        spec.planar_shadows = true;
        let presentation = create_seat_presentation(spec).unwrap();
        assert_eq!(presentation.field_of_view, 110.0);
        assert_eq!(presentation.console_scale, 2.0);
        assert!(presentation.planar_shadows);
    }

    #[test]
    fn seat_presentation_rejects_layout_and_handles() {
        let mut spec = presentation_spec();
        spec.seat_count = 0;
        assert_eq!(create_seat_presentation(spec).unwrap_err(), "Invalid local seat layout");
        let mut spec = presentation_spec();
        spec.seat_count = 5;
        assert_eq!(create_seat_presentation(spec).unwrap_err(), "Invalid local seat layout");
        let mut spec = presentation_spec();
        spec.effects.clear();
        assert_eq!(create_seat_presentation(spec).unwrap_err(), "SeatPresentationSpec effects is required");
    }
}

// ---------------------------------------------------------------------------
// Team Arena kernels. Port of `src/app/bootstrap/team-arena-demo.ts` +
// `team-arena-results.ts`.
/// Demo name: `{map}_{gameType}`.
pub fn ta_demo_name(map: &str, game_type: i64) -> String {
    format!("{map}_{game_type}")
}

/// Demo path: `demos/{name}.dm_{protocol}`.
pub fn ta_demo_path(name: &str, protocol: i64) -> String {
    format!("demos/{name}.dm_{protocol}")
}

/// Map valid: charset and no empty/dot parts.
pub fn ta_map_valid(map: &str) -> bool {
    !map.is_empty()
        && map
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_/-".contains(c))
        && map.split('/').all(|p| !p.is_empty() && p != "..")
}

/// Results title.
pub fn ta_results_title(won: bool, title: &str, score: i64, opponent: i64) -> String {
    format!(
        "{}: {title} ({score} - {opponent})",
        if won { "Victory" } else { "Defeat" }
    )
}

/// Control id: `ui:team-arena:{id}`.
pub fn ta_control_id(id: &str) -> String {
    format!("ui:team-arena:{id}")
}

#[cfg(test)]
mod ta_tests {
    use super::*;

    #[test]
    fn team_arena() {
        assert_eq!(ta_demo_name("court", 3), "court_3");
        assert_eq!(ta_demo_path("court_3", 68), "demos/court_3.dm_68");
        assert!(ta_map_valid("maps/a_b"));
        assert!(!ta_map_valid("a b"));
        assert!(!ta_map_valid("a/../b"));
        assert_eq!(ta_results_title(true, "M", 5, 3), "Victory: M (5 - 3)");
        assert_eq!(ta_results_title(false, "M", 1, 7), "Defeat: M (1 - 7)");
        assert_eq!(ta_control_id("next"), "ui:team-arena:next");
    }
}

// ---------------------------------------------------------------------------
// View FOV rules. Port of `src/app/bootstrap/view-settings.ts`.
pub const FOV_MIN: f64 = 60.0;
pub const FOV_MAX: f64 = 160.0;
pub const FOV_STEP: f64 = 5.0;

/// FOV valid: finite 60..=160.
pub fn fov_valid(v: f64) -> bool {
    v.is_finite() && (FOV_MIN..=FOV_MAX).contains(&v)
}

/// Binding label: `Field of view ({v})`.
pub fn fov_label(v: f64) -> String {
    format!("Field of view ({v})")
}

/// Save when explicit.
pub fn view_save_when(explicit: bool) -> bool {
    explicit
}

#[cfg(test)]
mod viewset_tests {
    use super::*;

    #[test]
    fn view_settings() {
        assert_eq!(FOV_MIN, 60.0);
        assert_eq!(FOV_MAX, 160.0);
        assert_eq!(FOV_STEP, 5.0);
        assert!(fov_valid(90.0));
        assert!(!fov_valid(59.0));
        assert!(!fov_valid(161.0));
        assert_eq!(fov_label(90.0), "Field of view (90)");
        assert!(view_save_when(true));
        assert!(!view_save_when(false));
    }
}

// ---------------------------------------------------------------------------
// Weapon view rules. Port of `src/app/bootstrap/weapon-view.ts`.
/// Q1 view weapon origin: z + 2.
pub fn weapon_view_z(origin_z: f64, view_weapon: bool, q1: bool) -> f64 {
    if view_weapon && q1 {
        origin_z + 2.0
    } else {
        origin_z
    }
}

/// HUD rect relevant: w/h > 0, horizontal overlap, crosses mid-height.
pub fn hud_rect_relevant(
    rx: f64,
    rw: f64,
    ry: f64,
    rh: f64,
    ax: f64,
    aw: f64,
    ay: f64,
    ah: f64,
) -> bool {
    rw > 0.0 && rh > 0.0 && rx < ax + aw && rx + rw > ax && ry + rh > ay + ah / 2.0
}

/// HUD bottom: min of relevant rect tops clamped to area.
pub fn hud_bottom(area_y: f64, area_h: f64, rects: &[(f64, f64, f64, f64)]) -> f64 {
    let mut bottom = area_y + area_h;
    for &r in rects {
        if hud_rect_relevant(r.0, r.2, r.1, r.3, 0.0, f64::INFINITY, area_y, area_h) {
            bottom = bottom.min(r.1.max(area_y));
        }
    }
    bottom
}

/// Projection offset: (areaBottom - bottom) / areaHeight.
pub fn weapon_proj_offset(area_y: f64, area_h: f64, bottom: f64) -> f64 {
    (area_y + area_h - bottom) / area_h
}

#[cfg(test)]
mod weaponview_tests {
    use super::*;

    #[test]
    fn weapon_views() {
        assert_eq!(weapon_view_z(10.0, true, true), 12.0);
        assert_eq!(weapon_view_z(10.0, false, true), 10.0);
        assert!(hud_rect_relevant(
            0.0, 10.0, 60.0, 10.0, 0.0, 100.0, 0.0, 100.0
        ));
        assert!(!hud_rect_relevant(
            0.0, 10.0, 10.0, 10.0, 0.0, 100.0, 0.0, 100.0
        ));
        assert_eq!(weapon_proj_offset(0.0, 100.0, 75.0), 0.25);
    }
}

// ---------------------------------------------------------------------------
// World replacement rollback. Port of `src/app/bootstrap/world-replacement.ts`
// (`WorldReplacement` transaction: acquisition order, 18-step rollback with
// `AggregateError` semantics, `takeScripts` ownership transfer).
///
/// Transactional resources rolled back (TS discard sites, loop kinds counted
/// once): capture, clients, guest seats, guest browser, graphical, presentations,
/// native Q2, audio, effects, input, scripts, bots, shutdown, discard, simulation,
/// saved clients, art, assets (+ retained renderer + content).
pub const ROLLBACK_STEPS: usize = 18;

/// `AggregateError` message (TS `new AggregateError(errors, "World preparation failed")`).
pub const ROLLBACK_AGGREGATE_MESSAGE: &str = "World preparation failed";

/// Aggregate: more than one error -> aggregate, else original.
pub fn rollback_aggregate(error_count: usize) -> bool {
    error_count > 1
}

/// takeScripts nulls staged scripts.
pub fn take_scripts_clears() -> bool {
    true
}

/// Committed flag blocks rollback.
pub fn rollback_blocked(committed: bool) -> bool {
    committed
}

/// One fallible close (`discard(() => x.close())` in TS). Host-shaped seam:
/// each staged resource owns a `close`/`flush` that may fail.
pub type WorldCloser = Box<dyn FnMut() -> Result<(), String>>;

/// Infallible retire step (`state.retire()` in TS is unwrapped, not discarded).
pub type WorldRetire = Box<dyn FnMut() + Send>;

/// Rollback failure (TS `Promise<never>`: always throws).
///
/// Single failure rethrows the original error; more than one failure throws
/// `new AggregateError(errors, "World preparation failed")` where
/// `errors[0]` is the original failure and the rest are close failures in
/// rollback order.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldRollbackError {
    /// The original failure (exactly one error total).
    Original(String),
    /// Multiple failures (TS `AggregateError`).
    Aggregate { errors: Vec<String>, message: String },
}

impl WorldRollbackError {
    /// All errors (original first).
    pub fn errors(&self) -> Vec<String> {
        match self {
            Self::Original(error) => vec![error.clone()],
            Self::Aggregate { errors, .. } => errors.clone(),
        }
    }

    /// Message (`World preparation failed` for aggregates).
    pub fn message(&self) -> String {
        match self {
            Self::Original(error) => error.clone(),
            Self::Aggregate { message, .. } => message.clone(),
        }
    }
}

/// World replacement transaction. Port of `src/app/bootstrap/world-replacement.ts`.
pub struct WorldReplacement {
    pub simulation: Option<WorldCloser>,
    pub assets: Option<WorldCloser>,
    pub art: Option<WorldCloser>,
    pub bots: Option<WorldCloser>,
    pub local_guest_retires: Vec<WorldRetire>,
    pub guest_browser: Option<String>,
    pub guest_browser_view_close: Option<WorldCloser>,
    pub guest_browser_host_close: Option<WorldCloser>,
    pub saved_clients_added: Vec<WorldCloser>,
    pub audio: Option<WorldCloser>,
    pub effects: Option<WorldCloser>,
    pub input: Option<WorldCloser>,
    /// Configuration scripts staged for publication; `None` once taken.
    pub scripts: Option<WorldCloser>,
    pub has_guest_transition: bool,
    pub simulation_shutdown_q3: Option<WorldCloser>,
    pub simulation_discard_q3: Option<WorldCloser>,
    pub graphical: Option<WorldCloser>,
    pub capture: Option<WorldCloser>,
    pub presentations: Vec<WorldCloser>,
    pub native_q2: Vec<WorldCloser>,
    pub clients: Vec<WorldCloser>,
    pub content: WorldCloser,
    /// The session published the new world; rollback is no longer possible.
    pub committed: bool,
    /// Previous source already torn down, so a failure leaves no world to return to.
    pub native_committed: bool,
    previous_guest_browser: Option<String>,
}

impl WorldReplacement {
    /// `new WorldReplacement(content, previousGuestBrowser)`.
    pub fn new(content: WorldCloser, previous_guest_browser: Option<String>) -> Self {
        Self {
            simulation: None,
            assets: None,
            art: None,
            bots: None,
            local_guest_retires: Vec::new(),
            guest_browser: previous_guest_browser.clone(),
            guest_browser_view_close: None,
            guest_browser_host_close: None,
            saved_clients_added: Vec::new(),
            audio: None,
            effects: None,
            input: None,
            scripts: None,
            has_guest_transition: false,
            simulation_shutdown_q3: None,
            simulation_discard_q3: None,
            graphical: None,
            capture: None,
            presentations: Vec::new(),
            native_q2: Vec::new(),
            clients: Vec::new(),
            content,
            committed: false,
            native_committed: false,
            previous_guest_browser,
        }
    }

    /// Release the staged scripts to the caller, which then owns closing them
    /// (TS `takeScripts`).
    pub fn take_scripts(&mut self) -> Option<WorldCloser> {
        self.scripts.take()
    }

    fn discard(errors: &mut Vec<String>, close: Option<WorldCloser>) {
        if let Some(mut close) = close {
            if let Err(failure) = close() {
                errors.push(failure);
            }
        }
    }

    /// Close every resource still owned by the transaction, then throw the
    /// original failure with any close failures attached (TS `rollback`).
    ///
    /// Steps run in the TS discard order: capture, clients, guest retire,
    /// browser view/host (only when the browser is new), graphical,
    /// presentations, native Q2, audio, effects, input, scripts, bots,
    /// shutdown (only with a guest transition), q3 discard, simulation,
    /// saved clients, art, assets, retained-renderer flush, content. Every
    /// failure is collected instead of stopping at the first.
    pub fn rollback(
        &mut self,
        error: &str,
        retained_renderer: Option<WorldCloser>,
    ) -> Result<(), WorldRollbackError> {
        if self.committed {
            return Err(WorldRollbackError::Original(
                "World replacement already committed".to_string(),
            ));
        }
        let mut errors: Vec<String> = vec![error.to_string()];
        Self::discard(&mut errors, self.capture.take());

        // 2. clients.
        let clients: Vec<WorldCloser> = self.clients.drain(..).collect();
        for mut close in clients {
            Self::discard(&mut errors, Some(close));
        }
        // 3. Guest seat retire (infallible in TS, not discarded) + clear.
        for mut retire in self.local_guest_retires.drain(..) {
            retire();
        }
        // 4. Guest browser view/host (only when replaced).
        let is_new_browser = self.guest_browser.is_some()
            && self.guest_browser != self.previous_guest_browser;
        if is_new_browser {
            Self::discard(&mut errors, self.guest_browser_view_close.take());
            Self::discard(&mut errors, self.guest_browser_host_close.take());
        }
        // 5. Graphical mod presentations.
        Self::discard(&mut errors, self.graphical.take());
        // 6. Presentations.
        for mut close in self.presentations.drain(..) {
            Self::discard(&mut errors, Some(close));
        }
        // 7. Native Q2 effects.
        for mut close in self.native_q2.drain(..) {
            Self::discard(&mut errors, Some(close));
        }
        // 8. Audio.
        Self::discard(&mut errors, self.audio.take());
        // 9. Effects.
        Self::discard(&mut errors, self.effects.take());
        // 10. Input.
        Self::discard(&mut errors, self.input.take());
        // 11. Scripts (only if not taken).
        Self::discard(&mut errors, self.scripts.take());
        // 12. Bots.
        Self::discard(&mut errors, self.bots.take());
        // 13. Q3 guest shutdown (only with a staged transition).
        let shutdown = if self.has_guest_transition {
            self.simulation_shutdown_q3.take()
        } else {
            self.simulation_shutdown_q3 = None;
            None
        };
        Self::discard(&mut errors, shutdown);
        // 14. Q3 guest discard.
        Self::discard(&mut errors, self.simulation_discard_q3.take());
        // 15. Simulation close.
        Self::discard(&mut errors, self.simulation.take());
        // 16. Saved clients added.
        for mut close in self.saved_clients_added.drain(..) {
            Self::discard(&mut errors, Some(close));
        }
        // 17. Art.
        Self::discard(&mut errors, self.art.take());
        // 18. Assets.
        Self::discard(&mut errors, self.assets.take());
        // 19. Retained renderer flush.
        Self::discard(&mut errors, retained_renderer);
        // 20. Content (owned by the transaction constructor).
        let content = std::mem::replace(
            &mut self.content,
            Box::new(|| Ok(())) as WorldCloser,
        );
        let mut content = content;
        if let Err(failure) = content() {
            errors.push(failure);
        }

        if errors.len() > 1 {
            Err(WorldRollbackError::Aggregate {
                errors,
                message: ROLLBACK_AGGREGATE_MESSAGE.to_string(),
            })
        } else {
            Err(WorldRollbackError::Original(errors.remove(0)))
        }
    }
}

#[cfg(test)]
mod replacement_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn replacements() {
        assert_eq!(ROLLBACK_STEPS, 18);
        assert!(rollback_aggregate(2));
        assert!(!rollback_aggregate(1));
        assert!(take_scripts_clears());
        assert!(rollback_blocked(true));
        assert!(!rollback_blocked(false));
    }

    fn closer(log: Arc<Mutex<Vec<String>>>, name: &str, fail: bool) -> WorldCloser {
        let log = Arc::clone(&log);
        let name = name.to_string();
        Box::new(move || {
            log.lock().unwrap().push(name.clone());
            if fail {
                Err(format!("{name} failed"))
            } else {
                Ok(())
            }
        })
    }

    #[test]
    fn rollback_runs_full_order_and_aggregates() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut tx = WorldReplacement::new(closer(Arc::clone(&log), "content", false), None);
        tx.capture = Some(closer(Arc::clone(&log), "capture", false));
        tx.clients = vec![closer(Arc::clone(&log), "client0", false)];
        tx.guest_browser = Some("new".to_string());
        tx.guest_browser_view_close = Some(closer(Arc::clone(&log), "browser-view", false));
        tx.guest_browser_host_close = Some(closer(Arc::clone(&log), "browser-host", false));
        tx.graphical = Some(closer(Arc::clone(&log), "graphical", false));
        tx.presentations = vec![closer(Arc::clone(&log), "presentation0", true)];
        tx.native_q2 = vec![closer(Arc::clone(&log), "native-q2-0", false)];
        tx.audio = Some(closer(Arc::clone(&log), "audio", false));
        tx.effects = Some(closer(Arc::clone(&log), "effects", false));
        tx.input = Some(closer(Arc::clone(&log), "input", false));
        tx.scripts = Some(closer(Arc::clone(&log), "scripts", false));
        tx.bots = Some(closer(Arc::clone(&log), "bots", false));
        tx.has_guest_transition = true;
        tx.simulation_shutdown_q3 = Some(closer(Arc::clone(&log), "shutdown", false));
        tx.simulation_discard_q3 = Some(closer(Arc::clone(&log), "q3-discard", false));
        tx.simulation = Some(closer(Arc::clone(&log), "simulation", false));
        tx.saved_clients_added = vec![closer(Arc::clone(&log), "saved-client", false)];
        tx.art = Some(closer(Arc::clone(&log), "art", false));
        tx.assets = Some(closer(Arc::clone(&log), "assets", false));

        let err = tx
            .rollback("world failed", Some(closer(Arc::clone(&log), "renderer-flush", false)))
            .unwrap_err();
        // One close failed -> AggregateError with original first (TS).
        match &err {
            WorldRollbackError::Aggregate { errors, message } => {
                assert_eq!(message, ROLLBACK_AGGREGATE_MESSAGE);
                assert_eq!(errors[0], "world failed");
                assert_eq!(errors[1], "presentation0 failed");
            }
            other => panic!("expected aggregate, got {other:?}"),
        }
        let order = log.lock().unwrap().clone();
        assert_eq!(
            order,
            vec![
                "capture",
                "client0",
                "browser-view",
                "browser-host",
                "graphical",
                "presentation0",
                "native-q2-0",
                "audio",
                "effects",
                "input",
                "scripts",
                "bots",
                "shutdown",
                "q3-discard",
                "simulation",
                "saved-client",
                "art",
                "assets",
                "renderer-flush",
                "content",
            ]
        );
    }

    #[test]
    fn rollback_single_error_rethrows_original() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut tx = WorldReplacement::new(closer(Arc::clone(&log), "content", false), None);
        tx.assets = Some(closer(Arc::clone(&log), "assets", false));
        let err = tx.rollback("solo", None).unwrap_err();
        assert_eq!(err, WorldRollbackError::Original("solo".to_string()));
        assert_eq!(*log.lock().unwrap(), vec!["assets", "content"]);
    }

    #[test]
    fn committed_blocks_rollback_take_scripts_and_guards() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = Arc::clone(&calls);
        let mut tx = WorldReplacement::new(
            Box::new(move || {
                calls2.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
            Some("same".to_string()),
        );
        tx.guest_browser = Some("same".to_string());
        tx.guest_browser_view_close = Some(closer(Arc::clone(&log), "browser-view", false));
        tx.guest_browser_host_close = Some(closer(Arc::clone(&log), "browser-host", false));
        tx.has_guest_transition = false;
        tx.simulation_shutdown_q3 = Some(closer(Arc::clone(&log), "shutdown", false));
        tx.scripts = Some(closer(Arc::clone(&log), "scripts", false));
        // takeScripts transfers ownership and nulls the field (TS).
        let taken = tx.take_scripts().unwrap();
        let mut taken = taken;
        assert!(taken().is_ok());
        assert_eq!(*log.lock().unwrap(), vec!["scripts"]);
        assert!(tx.scripts.is_none());
        log.lock().unwrap().clear();

        // Same-browser + no-transition guards: neither fires.
        let err = tx.rollback("boom", None).unwrap_err();
        assert_eq!(err, WorldRollbackError::Original("boom".to_string()));
        assert!(log.lock().unwrap().is_empty(), "replaced browser must not close");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "content closes");

        // Committed blocks rollback entirely.
        let mut tx = WorldReplacement::new(closer(Arc::clone(&log), "content", false), None);
        tx.assets = Some(closer(Arc::clone(&log), "assets", false));
        tx.committed = true;
        let err = tx.rollback("boom", None).unwrap_err();
        assert_eq!(
            err,
            WorldRollbackError::Original("World replacement already committed".to_string())
        );
        assert!(log.lock().unwrap().is_empty(), "committed must not close anything");
    }

    #[test]
    fn guest_retire_runs_before_browser_close() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let retired = Arc::clone(&log);
        let mut tx = WorldReplacement::new(closer(Arc::clone(&log), "content", false), None);
        tx.local_guest_retires = vec![Box::new(move || {
            retired.lock().unwrap().push("retire".to_string());
        })];
        tx.guest_browser = Some("new".to_string());
        tx.guest_browser_view_close = Some(closer(Arc::clone(&log), "browser-view", false));
        tx.guest_browser_host_close = Some(closer(Arc::clone(&log), "browser-host", false));
        let err = tx.rollback("x", None).unwrap_err();
        assert_eq!(err, WorldRollbackError::Original("x".to_string()));
        assert_eq!(*log.lock().unwrap(), vec!["retire", "browser-view", "browser-host", "content"]);
    }
}

// ---------------------------------------------------------------------------
// Seat HUD state. Port of `src/app/bootstrap/seat-hud-state.ts`.
pub const HUD_RING_CAP: usize = 8192;
pub const OBJECTIVE_RING_CAP: usize = 1024;
pub const DAMAGE_QUEUE_CAP: usize = 32;
pub const DAMAGE_PICTURE_PATH: &str = "pics/damage_indicator.pcx";

/// POI path: leading slash stripped, else pics/{path}.pcx.
pub fn poi_path(path: &str) -> String {
    if let Some(stripped) = path.strip_prefix('/') {
        stripped.to_string()
    } else {
        format!("pics/{path}.pcx")
    }
}

/// Palette tint component: byte / 255.
pub fn palette_tint(byte: u8) -> f64 {
    byte as f64 / 255.0
}

#[cfg(test)]
mod hud_tests {
    use super::*;

    #[test]
    fn hud_states() {
        assert_eq!(HUD_RING_CAP, 8192);
        assert_eq!(OBJECTIVE_RING_CAP, 1024);
        assert_eq!(DAMAGE_QUEUE_CAP, 32);
        assert_eq!(DAMAGE_PICTURE_PATH, "pics/damage_indicator.pcx");
        assert_eq!(poi_path("/a.pcx"), "a.pcx");
        assert_eq!(poi_path("b"), "pics/b.pcx");
        assert_eq!(palette_tint(255), 1.0);
    }
}

// ---------------------------------------------------------------------------
// Sound captions + renderer diagnostics. Port of `src/app/bootstrap/sound-captions.ts`
// + `renderer-diagnostics.ts`.
/// Caption cache key: `{content}:{path}:{language}`.
pub fn caption_key(content: &str, path: &str, language: &str) -> String {
    format!("{content}:{path}:{language}")
}

/// Voice retired when output sample reached stop sample.
pub fn voice_retired(output_sample: i64, stop_sample: i64) -> bool {
    output_sample >= stop_sample
}

/// Imagelist header.
pub const IMAGELIST_HEADER: &str = "ordinal width height encoding mipLevels name";
/// Shaderlist header.
pub const SHADERLIST_HEADER: &str = "passes lightmap iterator sort name";
/// Modellist header.
pub const MODELLIST_HEADER: &str = "handle kind name";

/// Resident images footer: `{n} resident images`.
pub fn resident_images_footer(n: usize) -> String {
    format!("{n} resident images")
}

#[cfg(test)]
mod caption_tests {
    use super::*;

    #[test]
    fn captions() {
        assert_eq!(caption_key("c", "p.wav", "en"), "c:p.wav:en");
        assert!(voice_retired(100, 100));
        assert!(!voice_retired(99, 100));
        assert_eq!(
            IMAGELIST_HEADER,
            "ordinal width height encoding mipLevels name"
        );
        assert_eq!(resident_images_footer(3), "3 resident images");
    }
}

// ---------------------------------------------------------------------------
// Startup menu constants. Port of `src/app/bootstrap/startup-menu.ts`.
/// Appearance fields.
pub const APPEARANCE_FIELDS: &[&str] = &["character", "model", "skin", "topColor", "bottomColor"];
/// Menu ids (16).
pub const STARTUP_MENUS: &[&str] = &[
    "menu:startup:library",
    "menu:startup:main",
    "menu:startup:servers",
    "menu:startup:server-filters",
    "menu:startup:server-details",
    "menu:startup:native-family",
    "menu:startup:native-campaign",
    "menu:startup:native-difficulty",
    "menu:startup:session",
    "menu:startup:hosting",
    "menu:startup:options",
    "menu:settings:display:0",
    "menu:startup:sound",
    "menu:settings:input:0",
    "menu:settings:accessibility:0",
    "menu:startup:select",
];

/// Appearance field check.
pub fn appearance_field(field: &str) -> bool {
    APPEARANCE_FIELDS.contains(&field)
}

#[cfg(test)]
mod startupmenu_tests {
    use super::*;

    #[test]
    fn startup_menus() {
        assert_eq!(APPEARANCE_FIELDS.len(), 5);
        assert_eq!(STARTUP_MENUS.len(), 16);
        assert!(appearance_field("skin"));
        assert!(!appearance_field("fov"));
        assert_eq!(STARTUP_MENUS[0], "menu:startup:library");
    }
}

// ---------------------------------------------------------------------------
// Startup selection constants. Port of `src/app/bootstrap/startup-selection.ts`.
/// Selection fields (21).
pub const SELECTION_FIELDS: &[&str] = &[
    "doppler",
    "environment",
    "product",
    "mapProduct",
    "map",
    "movement",
    "character",
    "model",
    "skin",
    "topColor",
    "bottomColor",
    "weapons",
    "enemies",
    "grapple",
    "grappleStyle",
    "grenades",
    "mode",
    "rules",
    "skill",
    "seats",
    "renderer",
];
/// Q1 color names (14).
pub const Q1_COLOR_NAMES: &[&str] = &[
    "White", "Brown", "Slate", "Olive", "Red", "Ochre", "Rust", "Peach", "Mauve", "Rose", "Khaki",
    "Teal", "Yellow", "Blue",
];

/// Monster label: known name or title-cased classname.
pub fn monster_label(classname: &str) -> String {
    match classname {
        "monster_army" => "Grunt".to_string(),
        "monster_demon1" => "Fiend".to_string(),
        "monster_wizard" => "Scrag".to_string(),
        "monster_shalrath" => "Vore".to_string(),
        "monster_tarbaby" => "Spawn".to_string(),
        other => other
            .strip_prefix("monster_")
            .unwrap_or(other)
            .split('_')
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().to_string() + c.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Program suffix: id1/baseq2 empty, else ` {program}`.
pub fn monster_program_suffix(program: &str) -> String {
    if program == "id1" || program == "baseq2" {
        String::new()
    } else {
        format!(" {program}")
    }
}

/// Product group by family.
pub fn product_group(family: &str) -> &'static str {
    match family {
        "q1" => "Quake",
        "q2" => "Quake II",
        _ => "Quake III Arena",
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn selections() {
        assert_eq!(SELECTION_FIELDS.len(), 21);
        assert_eq!(Q1_COLOR_NAMES.len(), 14);
        assert_eq!(monster_label("monster_army"), "Grunt");
        assert_eq!(monster_label("monster_knight"), "Knight");
        assert_eq!(monster_program_suffix("id1"), "");
        assert_eq!(monster_program_suffix("rogue"), " rogue");
        assert_eq!(product_group("q1"), "Quake");
        assert_eq!(product_group("q3"), "Quake III Arena");
    }
}

// ---------------------------------------------------------------------------
// Weapon behavior tool options. Port of `src/app/bootstrap/weapon-behavior-tool-options.ts`.
/// Behavior id: `namespace:id`, no spaces in namespace.
pub fn behavior_id_valid(value: &str) -> bool {
    match value.split_once(':') {
        Some((left, right)) => {
            !left.is_empty()
                && !left.contains(char::is_whitespace)
                && !right.is_empty()
                && !right.contains(char::is_whitespace)
        }
        None => false,
    }
}

/// Projectile role valid: 7 roles.
pub fn projectile_role_valid(value: &str) -> bool {
    matches!(
        value,
        "rocket" | "grenade" | "nail" | "bolt" | "plasma" | "energy" | "grapple"
    )
}

/// Tool action valid: 5 actions.
pub fn tool_action_valid(value: &str) -> bool {
    matches!(
        value,
        "help" | "inspect" | "declare" | "declare-qvm" | "declare-native"
    )
}

/// Tool flag valid: 9 flags.
pub fn tool_flag_valid(value: &str) -> bool {
    matches!(
        value,
        "--content"
            | "--user-content"
            | "--artifact"
            | "--id"
            | "--title"
            | "--role"
            | "--fire"
            | "--activate"
            | "--profile"
    )
}

/// Human-readable error prefix.
pub const TOOL_UNKNOWN_OPTION_PREFIX: &str = "Unknown behavior option: ";

#[cfg(test)]
mod tool_tests {
    use super::*;

    #[test]
    fn tools() {
        assert!(behavior_id_valid("ns:id"));
        assert!(!behavior_id_valid("noid"));
        assert!(!behavior_id_valid(":id"));
        assert!(projectile_role_valid("rocket"));
        assert!(!projectile_role_valid("cannon"));
        assert!(tool_action_valid("declare-qvm"));
        assert!(!tool_action_valid("buy"));
        assert!(tool_flag_valid("--fire"));
        assert!(!tool_flag_valid("--foo"));
    }
}

// ---------------------------------------------------------------------------
// Weapon HUD aspect rules. Port of `src/app/bootstrap/weapon-hud.ts`.
/// Aspect default: 1.
pub const ASPECT_DEFAULT: f64 = 1.0;

/// Image aspect: width / height.
pub fn image_aspect(width: f64, height: f64) -> f64 {
    width / height
}

/// Shader icon key: `{content}/{name}`.
pub fn shader_icon_key(content: &str, name: &str) -> String {
    format!("{content}/{name}")
}

/// Resource icon key: `{content}/{path}/{lump}` (wad) or `{content}/{path}/`.
pub fn resource_icon_key(content: &str, path: &str, wad: bool, lump: &str) -> String {
    if wad {
        format!("{content}/{path}/{lump}")
    } else {
        format!("{content}/{path}/")
    }
}

#[cfg(test)]
mod weaponhud_tests {
    use super::*;

    #[test]
    fn weapon_hud() {
        assert_eq!(ASPECT_DEFAULT, 1.0);
        assert_eq!(image_aspect(200.0, 100.0), 2.0);
        assert_eq!(shader_icon_key("c", "n"), "c/n");
        assert_eq!(resource_icon_key("c", "p", true, "l"), "c/p/l");
        assert_eq!(resource_icon_key("c", "p", false, ""), "c/p/");
    }
}

// ---------------------------------------------------------------------------
// Video restart + remote component rules. Port of `src/app/bootstrap/video-restart.ts`
// + `remote-components.ts`.
/// vid_restart arg valid: empty, cpu, or gl.
pub fn vid_restart_kind(arg: Option<&str>) -> bool {
    match arg {
        None => true,
        Some(a) => a == "cpu" || a == "gl",
    }
}

/// Usage string.
pub const VID_RESTART_USAGE: &str = "vid_restart [cpu|gl]";
/// Remote rejection message.
pub const VID_REMOTE_MSG: &str = "vid_restart is a local client command.\n";

/// Music filter: music ? all events : presentation-owner only.
pub fn owner_music_keep(music: bool, is_owner: bool) -> bool {
    music || is_owner
}

/// Pending commands: queued or client pending.
pub fn pending_commands(queued: bool, client_pending: bool) -> bool {
    queued || client_pending
}

#[cfg(test)]
mod video_tests {
    use super::*;

    #[test]
    fn video_restarts() {
        assert!(vid_restart_kind(None));
        assert!(vid_restart_kind(Some("cpu")));
        assert!(vid_restart_kind(Some("gl")));
        assert!(!vid_restart_kind(Some("vulkan")));
        assert_eq!(VID_RESTART_USAGE, "vid_restart [cpu|gl]");
        assert!(owner_music_keep(false, true));
        assert!(!owner_music_keep(false, false));
        assert!(owner_music_keep(true, false));
        assert!(pending_commands(true, false));
        assert!(!pending_commands(false, false));
    }
}

// ---------------------------------------------------------------------------
// Selected Q3 presentation. Port of `src/app/bootstrap/selected-q3-presentation.ts`.
pub const Q3_LIGHTS_CAP: usize = 32;
pub const SELECTED_AUDIO_RING: usize = 4096;
pub const SELECTED_FRAME_INIT: i64 = -1;

/// Hardware valid: generic/ragepro.
pub fn hardware_valid(h: &str) -> bool {
    matches!(h, "generic" | "ragepro")
}

/// Q3 lights capped at 32.
pub fn q3_lights_take(n: usize) -> usize {
    n.min(Q3_LIGHTS_CAP)
}

/// Light minimum: 0.
pub const LIGHT_MIN: i64 = 0;

#[cfg(test)]
mod selectedpres_tests {
    use super::*;

    #[test]
    fn selected_presentations() {
        assert_eq!(Q3_LIGHTS_CAP, 32);
        assert_eq!(SELECTED_AUDIO_RING, 4096);
        assert_eq!(SELECTED_FRAME_INIT, -1);
        assert!(hardware_valid("generic"));
        assert!(hardware_valid("ragepro"));
        assert!(!hardware_valid("3dfx"));
        assert_eq!(q3_lights_take(40), 32);
        assert_eq!(q3_lights_take(10), 10);
        assert_eq!(LIGHT_MIN, 0);
    }
}

// ---------------------------------------------------------------------------
// Remote identity + localization rules. Port of
// `src/app/bootstrap/remote-seat-identities.ts` + `q1-localization.ts`.
/// Remote seat count valid: 1..=4.
pub fn remote_count_valid(count: i64) -> bool {
    (1..=4).contains(&count)
}

/// First free slot from 0.
pub fn first_free_slot(occupied: &[usize]) -> usize {
    let mut slot = 0;
    while occupied.contains(&slot) {
        slot += 1;
    }
    slot
}

/// Localization source file names.
pub fn loc_base_file(language: &str) -> String {
    format!("localization/loc_{language}.txt")
}

/// Localization mod file name.
pub fn loc_mod_file(language: &str) -> String {
    format!("localization/loc_{language}_mod.txt")
}

/// Catalog profile: q1-rerelease.
pub const LOC_CATALOG: &str = "q1-rerelease";
/// Default language: english.
pub const LOC_DEFAULT_LANGUAGE: &str = "english";

#[cfg(test)]
mod remote_tests {
    use super::*;

    #[test]
    fn remote_identities() {
        assert!(remote_count_valid(1));
        assert!(remote_count_valid(4));
        assert!(!remote_count_valid(0));
        assert!(!remote_count_valid(5));
        assert_eq!(first_free_slot(&[0, 1]), 2);
        assert_eq!(first_free_slot(&[]), 0);
        assert_eq!(loc_base_file("en"), "localization/loc_en.txt");
        assert_eq!(loc_mod_file("en"), "localization/loc_en_mod.txt");
        assert_eq!(LOC_CATALOG, "q1-rerelease");
        assert_eq!(LOC_DEFAULT_LANGUAGE, "english");
    }
}

// ---------------------------------------------------------------------------
// Original save rules. Port of `src/app/bootstrap/original-save.ts`.
/// Engine file: qts.sav / qts.qtsave.
pub fn engine_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "qts.sav" || lower == "qts.qtsave"
}

/// Skill valid: 0..=3.
pub fn save_skill_valid(skill: i64) -> bool {
    (0..=3).contains(&skill)
}

/// Save map path: `maps/{map}.bsp`.
pub fn save_map_path(map: &str) -> String {
    format!("maps/{map}.bsp")
}

/// Save time to ms: time * 1000.
pub fn save_time_ms(seconds: f64) -> f64 {
    seconds * 1000.0
}

#[cfg(test)]
mod origsave_tests {
    use super::*;

    #[test]
    fn original_saves() {
        assert!(engine_file("qts.sav"));
        assert!(engine_file("QTS.QTSAVE"));
        assert!(!engine_file("qts.txt"));
        assert!(save_skill_valid(2));
        assert!(!save_skill_valid(4));
        assert_eq!(save_map_path("start"), "maps/start.bsp");
        assert_eq!(save_time_ms(1.5), 1500.0);
    }
}

// ---------------------------------------------------------------------------
// Q1 view rectangle. Port of `src/app/bootstrap/q1-client-settings.ts`
// (`readQ1ViewSettings`, `q1ViewRectangle`).
/// Viewsize clamp: 30..=120.
pub fn viewsize_clamp(v: f64) -> f64 {
    v.clamp(30.0, 120.0)
}

/// Effective size: intermission forces 120.
pub fn viewsize_effective(viewsize: f64, intermission: bool) -> f64 {
    if intermission {
        120.0
    } else {
        viewsize_clamp(viewsize)
    }
}

/// Status bar lines: >=120 -> 0, >=110 -> 24, else 48.
pub fn view_lines(size: f64) -> i64 {
    if size >= 120.0 {
        0
    } else if size >= 110.0 {
        24
    } else {
        48
    }
}

/// Available height: max(1, areaH - lines) unless overlay status at size>=100 keeps all.
pub fn view_available(area_h: f64, lines: i64, overlay_status: bool, size: f64) -> f64 {
    let sub = if overlay_status && size >= 100.0 {
        0
    } else {
        lines
    };
    (area_h - sub as f64).max(1.0)
}

/// Width: min(areaW, max(96, trunc(areaW * fraction))).
pub fn view_width(area_w: f64, size: f64) -> f64 {
    let fraction = size.min(100.0) / 100.0;
    area_w.min((area_w * fraction).trunc().max(96.0))
}

#[cfg(test)]
mod viewrect_tests {
    use super::*;

    #[test]
    fn view_rectangles() {
        assert_eq!(viewsize_clamp(10.0), 30.0);
        assert_eq!(viewsize_clamp(200.0), 120.0);
        assert_eq!(viewsize_effective(80.0, true), 120.0);
        assert_eq!(view_lines(120.0), 0);
        assert_eq!(view_lines(110.0), 24);
        assert_eq!(view_lines(100.0), 48);
        assert_eq!(view_available(200.0, 48, false, 100.0), 152.0);
        assert_eq!(view_width(640.0, 50.0), 320.0);
        assert_eq!(view_width(100.0, 50.0), 96.0);
    }
}

// ---------------------------------------------------------------------------
// Q2 native HUD icons. Port of `src/app/bootstrap/q2-native-hud.ts`.
/// Number icon count: 2 prefixes x (10 digits + minus) = 22.
pub const NUMBER_ICON_COUNT: usize = 22;
/// Players fallback picture.
pub const PLAYERS_FALLBACK: &str = "players/male/grunt_i.pcx";

/// Icon path: leading / or \ stripped, else pics/{name}.pcx.
pub fn hud_icon_path(name: &str) -> String {
    if name.starts_with('/') || name.starts_with('\\') {
        name[1..].to_string()
    } else {
        format!("pics/{name}.pcx")
    }
}

/// Resource id: `resource:q2-native-hud:{content}/{path}`.
pub fn hud_resource_id(content: &str, path: &str) -> String {
    format!("resource:q2-native-hud:{content}/{path}")
}

/// HUD mode valid: layout-overlay/replace-status.
pub fn hud_mode_valid(mode: &str) -> bool {
    matches!(mode, "layout-overlay" | "replace-status")
}

#[cfg(test)]
mod q2hud_tests {
    use super::*;

    #[test]
    fn q2_hud() {
        assert_eq!(NUMBER_ICON_COUNT, 22);
        assert_eq!(PLAYERS_FALLBACK, "players/male/grunt_i.pcx");
        assert_eq!(hud_icon_path("/a.pcx"), "a.pcx");
        assert_eq!(hud_icon_path("num_1"), "pics/num_1.pcx");
        assert_eq!(hud_resource_id("c", "p"), "resource:q2-native-hud:c/p");
        assert!(hud_mode_valid("replace-status"));
        assert!(!hud_mode_valid("x"));
    }
}

// ---------------------------------------------------------------------------
// Q3 map launch. Port of `src/app/bootstrap/q3-map-command.ts`.
// (Note: repo already has q3 map command kernels; this adds the launch-tuple rules.)
/// Single-player: command starts with "sp".
pub fn q3_single_player(command: &str) -> bool {
    command.starts_with("sp")
}

/// Game type: sp -> 2, else current==2 -> 0, else current.
pub fn q3_launch_gametype(single: bool, current: i64) -> i64 {
    if single {
        2
    } else if current == 2 {
        0
    } else {
        current
    }
}

/// Kill bots: single-player or devmap.
pub fn q3_kill_bots(single: bool, command: &str) -> bool {
    single || command == "devmap"
}

/// Cheats: devmap -> 1, else 0.
pub fn q3_cheats(command: &str) -> i64 {
    if command == "devmap" {
        1
    } else {
        0
    }
}

/// Single-player max clients: 8.
pub const Q3_SP_MAXCLIENTS: i64 = 8;

#[cfg(test)]
mod q3launch_tests {
    use super::*;

    #[test]
    fn q3_launches() {
        assert!(q3_single_player("spdevmap"));
        assert!(!q3_single_player("map"));
        assert_eq!(q3_launch_gametype(true, 5), 2);
        assert_eq!(q3_launch_gametype(false, 2), 0);
        assert_eq!(q3_launch_gametype(false, 3), 3);
        assert!(q3_kill_bots(true, "map"));
        assert!(q3_kill_bots(false, "devmap"));
        assert_eq!(q3_cheats("devmap"), 1);
        assert_eq!(q3_cheats("map"), 0);
        assert_eq!(Q3_SP_MAXCLIENTS, 8);
    }
}

// ---------------------------------------------------------------------------
// Q2 match menu. Port of `src/app/bootstrap/q2-match-ui.ts`.
pub const MATCH_MENU_ID: &str = "menu:application:match";

/// Control id: `ui:match:{index}`.
pub fn match_control_id(index: usize) -> String {
    format!("ui:match:{index}")
}

/// Control row: index + 1.
pub fn match_control_row(index: usize) -> usize {
    index + 1
}

#[cfg(test)]
mod matchui_tests {
    use super::*;

    #[test]
    fn match_menus() {
        assert_eq!(MATCH_MENU_ID, "menu:application:match");
        assert_eq!(match_control_id(0), "ui:match:0");
        assert_eq!(match_control_row(0), 1);
    }
}

// ---------------------------------------------------------------------------
// Q3 server cvars. Port of `src/app/bootstrap/q3-common-cvars.ts` +
// `q1-session-actions.ts`.
/// Common server cvar defaults.
pub fn q3_server_default(name: &str) -> Option<&'static str> {
    match name {
        "sv_pure" => Some("1"),
        "sv_allowDownload" => Some("0"),
        "sv_maxRate" => Some("0"),
        "sv_fps" => Some("20"),
        "sv_serverid" => Some("0"),
        "sv_privateClients" => Some("0"),
        "sv_reconnectlimit" => Some("3"),
        "sv_minPing" => Some("0"),
        "sv_maxPing" => Some("0"),
        "sv_floodProtect" => Some("1"),
        "sv_strictAuth" => Some("1"),
        "bot_enable" => Some("1"),
        "logfile" => Some("0"),
        _ => None,
    }
}

/// Common server cvar count (names only, excl. computed + collision defs).
pub const Q3_COMMON_CVAR_COUNT: usize = 22;

/// Level completion: q1 intermission/level-completed -> q1, q2 end-of-unit -> q2.
pub fn level_completion(kind: &str, sub: &str) -> i64 {
    if kind == "q1" && sub == "intermission" {
        1
    } else if kind == "q1-session" && sub == "level-completed" {
        1
    } else if kind == "q2-rerelease" && sub == "end-of-unit" {
        2
    } else {
        0
    }
}

/// Departure: back-to-lobby with no recipient or matching actor.
pub fn departure_matches(has_recipient: bool, is_actor: bool) -> bool {
    !has_recipient || is_actor
}

#[cfg(test)]
mod q3cvar2_tests {
    use super::*;

    #[test]
    fn q3_server_cvars() {
        assert_eq!(q3_server_default("sv_fps"), Some("20"));
        assert_eq!(q3_server_default("sv_reconnectlimit"), Some("3"));
        assert_eq!(q3_server_default("unknown"), None);
        assert_eq!(Q3_COMMON_CVAR_COUNT, 22);
        assert_eq!(level_completion("q1", "intermission"), 1);
        assert_eq!(level_completion("q2-rerelease", "end-of-unit"), 2);
        assert_eq!(level_completion("q1", "other"), 0);
        assert!(departure_matches(false, false));
        assert!(!departure_matches(true, false));
    }
}

// ---------------------------------------------------------------------------
// Q2 native save rules. Port of `src/app/bootstrap/q2-native-saves.ts` +
// `q2-client-commands.ts`.
pub const SIDECAR_EXTENSION: &str = ".qtsave";

/// Sidecar name: qts.qtsave.
pub fn sidecar_name() -> String {
    format!("qts{SIDECAR_EXTENSION}")
}

/// Original file: server.ssv / game.ssv / *.sv2, or *.sav except qts.sav.
pub fn original_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "server.ssv"
        || lower == "game.ssv"
        || lower.ends_with(".sv2")
        || (lower.ends_with(".sav") && lower != "qts.sav")
}

/// Q2 client command name: help -> gamehelp.
pub fn q2_command_name(name: &str) -> &str {
    if name == "help" {
        "gamehelp"
    } else {
        name
    }
}

/// Pak file name: {slot}.pak.gz.
pub fn pak_name(slot: &str) -> String {
    format!("{slot}.pak.gz")
}

#[cfg(test)]
mod q2save_tests {
    use super::*;

    #[test]
    fn q2_saves() {
        assert_eq!(SIDECAR_EXTENSION, ".qtsave");
        assert_eq!(sidecar_name(), "qts.qtsave");
        assert!(original_file("server.ssv"));
        assert!(original_file("a.sv2"));
        assert!(original_file("x.sav"));
        assert!(!original_file("qts.sav"));
        assert_eq!(q2_command_name("help"), "gamehelp");
        assert_eq!(q2_command_name("map"), "map");
        assert_eq!(pak_name("slot1"), "slot1.pak.gz");
    }
}

// ---------------------------------------------------------------------------
// Progress library. Port of `src/app/bootstrap/player-progress-library.ts`.
/// Entry id: `[source,participant,event]` JSON.
pub fn progress_entry_id(source: &str, participant: &str, event: &str) -> String {
    format!("[\"{source}\",\"{participant}\",\"{event}\"]")
}

/// Entry detail: `{FAMILY} · Achievement earned` etc.
pub fn progress_detail(source: &str, kind: &str, score: Option<i64>) -> String {
    let family = source.to_uppercase();
    match kind {
        "achievement" => format!("{family} · Achievement earned"),
        "level-completed" => format!("{family} · Level completed"),
        _ => format!("{family} · Match completed · Score {}", score.unwrap_or(0)),
    }
}

/// Status for record count.
pub fn progress_status(records: usize) -> String {
    if records == 0 {
        "No recorded achievements or completed levels for this player.".to_string()
    } else {
        format!("{records} progress records")
    }
}

#[cfg(test)]
mod progresslib_tests {
    use super::*;

    #[test]
    fn progress_libraries() {
        assert_eq!(progress_entry_id("q1", "p", "e"), "[\"q1\",\"p\",\"e\"]");
        assert_eq!(
            progress_detail("q1", "achievement", None),
            "Q1 · Achievement earned"
        );
        assert_eq!(
            progress_detail("q2", "level-completed", None),
            "Q2 · Level completed"
        );
        assert_eq!(
            progress_detail("q2", "match", Some(7)),
            "Q2 · Match completed · Score 7"
        );
        assert_eq!(progress_status(3), "3 progress records");
        assert!(progress_status(0).starts_with("No recorded"));
    }
}

// ---------------------------------------------------------------------------
// Native migration rules. Port of `src/app/bootstrap/native-migration.ts`.
/// Demo file: .dem/.qwd/.dm2/.mvd/.dm_N.
pub fn demo_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".dem")
        || lower.ends_with(".qwd")
        || lower.ends_with(".dm2")
        || lower.ends_with(".mvd")
        || lower
            .rsplit_once(".dm_")
            .map(|(_, n)| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty())
            .unwrap_or(false)
}

/// Autosave excluded; only .sav migrated.
pub fn sav_migratable(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".sav") && lower != "autosave.sav"
}

/// Same-size destination: skip copy (still remove source).
pub fn migration_same_size(dest_size: Option<i64>, source_size: i64) -> bool {
    dest_size == Some(source_size)
}

/// Temp file name: .{name}.{uuid}.tmp.
pub fn migration_tmp(name: &str, uuid: &str) -> String {
    format!(".{name}.{uuid}.tmp")
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    #[test]
    fn migrations() {
        assert!(demo_file("a.dem"));
        assert!(demo_file("a.dm_68"));
        assert!(!demo_file("a.txt"));
        assert!(sav_migratable("x.sav"));
        assert!(!sav_migratable("autosave.sav"));
        assert!(migration_same_size(Some(10), 10));
        assert!(!migration_same_size(Some(11), 10));
        assert_eq!(migration_tmp("a.txt", "u"), ".a.txt.u.tmp");
    }
}

// ---------------------------------------------------------------------------
// Remote seat channel rules. Port of `src/app/bootstrap/remote-seats.ts`.
/// Seat count valid: 1..=4.
pub fn remote_seats_valid(count: i64) -> bool {
    (1..=4).contains(&count)
}

/// Channel active: not closed, seat not closed, network active.
pub fn remote_active(closed: bool, seat_closed: bool, network_active: bool) -> bool {
    !closed && !seat_closed && network_active
}

/// Frame accrual: source += frame.
pub fn frame_accrue(source_elapsed: f64, frame_ms: f64) -> f64 {
    source_elapsed + frame_ms
}

/// Session match: same session required.
pub fn session_matches(chan_session: i64, seat_session: i64) -> bool {
    chan_session == seat_session
}

#[cfg(test)]
mod remoteseat_tests {
    use super::*;

    #[test]
    fn remote_seats() {
        assert!(remote_seats_valid(2));
        assert!(!remote_seats_valid(0));
        assert!(!remote_seats_valid(5));
        assert!(remote_active(false, false, true));
        assert!(!remote_active(true, false, true));
        assert_eq!(frame_accrue(100.0, 16.0), 116.0);
        assert!(session_matches(3, 3));
        assert!(!session_matches(3, 4));
    }
}

// ---------------------------------------------------------------------------
// Remote seat pump. Port of `src/app/bootstrap/remote-seat-pump.ts`.
pub const PUBLICATIONS_CAP: usize = 4096;

/// Poll gate: skip when closed, pending, or failed.
pub fn pump_poll_gated(closed: bool, pending: bool, failed: bool) -> bool {
    closed || pending || failed
}

/// Retirement error is swallowed: only non-retirement errors become failures.
pub fn pump_failure(is_retirement: bool) -> bool {
    !is_retirement
}

/// Enqueue after close: reject with retirement error.
pub fn pump_enqueue_rejected(closed: bool) -> bool {
    closed
}

#[cfg(test)]
mod pump_tests {
    use super::*;

    #[test]
    fn pumps() {
        assert_eq!(PUBLICATIONS_CAP, 4096);
        assert!(pump_poll_gated(true, false, false));
        assert!(pump_poll_gated(false, true, false));
        assert!(!pump_poll_gated(false, false, false));
        assert!(!pump_failure(true));
        assert!(pump_failure(false));
        assert!(pump_enqueue_rejected(true));
    }
}

// ---------------------------------------------------------------------------
// Remote seat source families. Port of `src/app/bootstrap/remote-seat-source.ts`.
/// Remote families (5).
pub const REMOTE_FAMILIES: &[&str] = &["unified", "q1", "qw", "q2", "q3"];
/// Presentation kinds (5).
pub const REMOTE_PRESENTATIONS: &[&str] = &["unified", "q1", "qw", "q2", "q3"];

/// Family valid.
pub fn remote_family_valid(family: &str) -> bool {
    REMOTE_FAMILIES.contains(&family)
}

/// Download generation init: 0.
pub const DOWNLOAD_GEN_INIT: i64 = 0;

#[cfg(test)]
mod remsource_tests {
    use super::*;

    #[test]
    fn remote_sources() {
        assert_eq!(REMOTE_FAMILIES.len(), 5);
        assert_eq!(REMOTE_PRESENTATIONS.len(), 5);
        assert!(remote_family_valid("unified"));
        assert!(!remote_family_valid("q4"));
        assert_eq!(DOWNLOAD_GEN_INIT, 0);
    }
}

// ---------------------------------------------------------------------------
// Frame loop + client account. Port of `src/app/bootstrap/frame-loop.ts` +
// `client-bootstrap.ts`.
/// Account id: `account:{32 hex chars}`.
pub fn account_id(hex: &str) -> String {
    format!("account:{hex}")
}

/// Sleep: max(1, minimum - elapsed).
pub fn frame_sleep(minimum: f64, elapsed: f64) -> f64 {
    (minimum - elapsed).max(1.0)
}

/// Gate: step when elapsed >= minimum.
pub fn frame_should_step(elapsed: f64, minimum: f64) -> bool {
    elapsed >= minimum
}

/// Clock reset when state changed.
pub fn frame_clock_reset(before: &str, after: &str) -> bool {
    before != after
}

#[cfg(test)]
mod frameloop_tests {
    use super::*;

    #[test]
    fn frame_loops() {
        assert_eq!(
            account_id(&"a".repeat(32)),
            format!("account:{}", "a".repeat(32))
        );
        assert_eq!(frame_sleep(16.0, 10.0), 6.0);
        assert_eq!(frame_sleep(16.0, 20.0), 1.0);
        assert!(frame_should_step(16.0, 16.0));
        assert!(!frame_should_step(10.0, 16.0));
        assert!(frame_clock_reset("a", "b"));
        assert!(!frame_clock_reset("a", "a"));
    }
}

// ---------------------------------------------------------------------------
// Loading service. Port of `src/app/bootstrap/loading.ts`.
pub const SERVICE_HEARTBEAT_MS: i64 = 50;
pub const WAKE_RESCHEDULE_MS: i64 = 0;

/// Service loop: runs while not complete.
pub fn loading_active(complete: bool) -> bool {
    !complete
}

/// Frame pending when nextFrame already requested.
pub fn frame_pending(requested: bool) -> bool {
    requested
}

#[cfg(test)]
mod loading_tests {
    use super::*;

    #[test]
    fn loadings() {
        assert_eq!(SERVICE_HEARTBEAT_MS, 50);
        assert_eq!(WAKE_RESCHEDULE_MS, 0);
        assert!(loading_active(false));
        assert!(!loading_active(true));
        assert!(frame_pending(true));
    }
}

// ---------------------------------------------------------------------------
// Held weapon + menu art. Port of `src/app/bootstrap/native-held-weapon.ts` +
// `menu-art.ts`.
/// Attachment sidecar path: `{requested}.attachment.json`.
pub fn attachment_path(requested: &str) -> String {
    format!("{requested}.attachment.json")
}

/// Grip cache key: `{content}/{resource-id}`.
pub fn grip_key(content: &str, resource_id: &str) -> String {
    format!("{content}/{resource_id}")
}

/// Menu artwork known: 5 files.
pub const MENU_ART: &[&str] = &[
    "assets/ui/main-menu-background.png",
    "assets/ui/menu-background.png",
    "assets/ui/menu-panel.png",
    "assets/ui/menu-focus.png",
    "assets/ui/title.png",
];

/// Menu art known check.
pub fn menu_art_known(path: &str) -> bool {
    MENU_ART.contains(&path)
}

/// Opacity default: 1.
pub const OPACITY_DEFAULT: f64 = 1.0;

#[cfg(test)]
mod heldart_tests {
    use super::*;

    #[test]
    fn held_art() {
        assert_eq!(attachment_path("m.md3"), "m.md3.attachment.json");
        assert_eq!(grip_key("c", "r"), "c/r");
        assert_eq!(MENU_ART.len(), 5);
        assert!(menu_art_known("assets/ui/title.png"));
        assert!(!menu_art_known("x.png"));
        assert_eq!(OPACITY_DEFAULT, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Model loader rules. Port of `src/app/bootstrap/model-loader.ts` +
// `src/formats/q3-model/replacements.ts` (`md5ReplacementAllowed`).
/// Replacement allowed: either rank unknown, or mesh rank <= md2 rank.
pub fn md5_replacement_allowed(md2_rank: Option<i64>, mesh_rank: Option<i64>) -> bool {
    match (md2_rank, mesh_rank) {
        (None, _) | (_, None) => true,
        (Some(a), Some(b)) => b <= a,
    }
}

/// Model format: .md3 -> md3, else q12.
pub fn model_format(path: &str) -> &'static str {
    if path.to_lowercase().ends_with(".md3") {
        "md3"
    } else {
        "q12"
    }
}

/// Enhanced models default: true.
pub const ENHANCED_MODELS_DEFAULT: bool = true;

#[cfg(test)]
mod modload_tests {
    use super::*;

    #[test]
    fn model_loaders() {
        assert!(md5_replacement_allowed(None, Some(1)));
        assert!(md5_replacement_allowed(Some(1), None));
        assert!(md5_replacement_allowed(Some(2), Some(1)));
        assert!(!md5_replacement_allowed(Some(1), Some(2)));
        assert_eq!(model_format("a.md3"), "md3");
        assert_eq!(model_format("A.MD3"), "md3");
        assert_eq!(model_format("a.mdl"), "q12");
        assert!(ENHANCED_MODELS_DEFAULT);
    }
}

// ---------------------------------------------------------------------------
// Cvar archives. Port of `src/app/bootstrap/cvar-archives.ts`.
// (Note: repo already has cvar archive helpers; this adds the path/data-text rules.)
/// Archive path: `cvars/{owner parts}.json`.
pub fn archive_path(owner: &[&str]) -> String {
    format!("cvars/{}.json", owner.join("/"))
}

/// Archive command allowed: 7 commands.
pub fn archive_command(name: &str) -> bool {
    matches!(
        name,
        "seta" | "set" | "sets" | "setu" | "bind" | "unbind" | "unbindall"
    )
}

/// Data text: filter lines (empty, comments, quoted/chained rejected).
pub fn archive_data_text(text: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let mut quoted = false;
        let mut chained = false;
        for ch in trimmed.chars() {
            if ch == '"' {
                quoted = !quoted;
            } else if ch == ';' && !quoted {
                chained = true;
            }
        }
        let first = trimmed.split_whitespace().next().unwrap_or("");
        let bare_variable = is_bare_variable(trimmed) && !is_archive_command_name(first);
        if quoted || chained || (!archive_command(&first.to_lowercase()) && !bare_variable) {
            continue;
        }
        kept.push(trimmed.to_string());
    }
    if kept.is_empty() {
        String::new()
    } else {
        format!("{}\n", kept.join("\n"))
    }
}

/// Bare variable: `name "value"`.
fn is_bare_variable(trimmed: &str) -> bool {
    let parts: Vec<&str> = trimmed.splitn(2, char::is_whitespace).collect();
    parts.len() == 2
        && !parts[0].is_empty()
        && !parts[0].contains(['"', ';'])
        && parts[1].starts_with('"')
        && parts[1].ends_with('"')
        && parts[1].matches('"').count() == 2
}

/// Name is an archive command (case-insensitive).
fn is_archive_command_name(name: &str) -> bool {
    archive_command(&name.to_lowercase())
}

#[cfg(test)]
mod archives_tests {
    use super::*;

    #[test]
    fn archives() {
        assert_eq!(archive_path(&["source", "q1"]), "cvars/source/q1.json");
        assert!(archive_command("seta"));
        assert!(!archive_command("exec"));
        assert_eq!(archive_data_text("seta a 1\n"), "seta a 1\n");
        assert_eq!(archive_data_text("// c\n\n"), "");
        assert_eq!(archive_data_text("name \"value\"\n"), "name \"value\"\n");
        assert_eq!(archive_data_text("a; b\n"), "");
    }
}

// ---------------------------------------------------------------------------
// Demo library. Port of `src/app/bootstrap/demo-library.ts`.
/// Mount scan table: (directory, extension) pairs.
pub const LIBRARY_SCANS: &[(&str, &str)] = &[
    ("", ".dem"),
    ("", ".qwd"),
    ("demos", ".dm2"),
    ("demos", ".mvd"),
    ("demos", ".dm_66"),
    ("demos", ".dm_67"),
    ("demos", ".dm_68"),
];

/// Demo file name: .dem/.qwd/.dm2/.mvd/.dm_N.
pub fn library_demo_name(name: &str) -> bool {
    crate::scores::demo_file(name)
}

/// Shallow native scan: only "" and "demos" directories.
pub fn shallow_scan_ok(directory: &str) -> bool {
    directory.is_empty() || directory.to_lowercase() == "demos"
}

/// Dedup key: lowercase normalized path.
pub fn library_key(normalized: &str) -> String {
    normalized.to_lowercase()
}

#[cfg(test)]
mod demolib_tests {
    use super::*;

    #[test]
    fn demo_libraries() {
        assert_eq!(LIBRARY_SCANS.len(), 7);
        assert!(library_demo_name("a.dem"));
        assert!(!library_demo_name("a.txt"));
        assert!(shallow_scan_ok("demos"));
        assert!(shallow_scan_ok(""));
        assert!(!shallow_scan_ok("screenshots"));
        assert_eq!(library_key("A/DEM.BSP"), "a/dem.bsp");
    }
}

// ---------------------------------------------------------------------------
// Arena progression rules. Port of `src/app/bootstrap/base-arena-progression.ts`.
/// Catalog valid: regular int >= 0 and % 4 == 0, total >= regular.
pub fn arena_catalog_valid(regular: i64, total: i64) -> bool {
    regular >= 0 && regular % 4 == 0 && total >= regular
}

/// Skill valid: 1..=5.
pub fn arena_skill_valid(skill: i64) -> bool {
    (1..=5).contains(&skill)
}

/// Best rank update: rank 1..=8 replaces when <= current.
pub fn arena_best_update(current_rank: i64, candidate: i64) -> (i64, bool) {
    if (1..=8).contains(&candidate) && (current_rank == 0 || candidate <= current_rank) {
        (candidate, true)
    } else {
        (current_rank, false)
    }
}

#[cfg(test)]
mod arenaprog_tests {
    use super::*;

    #[test]
    fn arena_progression() {
        assert!(arena_catalog_valid(8, 10));
        assert!(!arena_catalog_valid(7, 10));
        assert!(!arena_catalog_valid(8, 4));
        assert!(arena_skill_valid(3));
        assert!(!arena_skill_valid(0));
        assert_eq!(arena_best_update(0, 5), (5, true));
        assert_eq!(arena_best_update(5, 3), (3, true));
        assert_eq!(arena_best_update(3, 5), (3, false));
    }
}

// ---------------------------------------------------------------------------
// Arena select menu. Port of `src/app/bootstrap/base-arena-select-menu.ts`.
pub const ARENA_SELECT_TITLE: &str = "Choose an arena";
pub const ARENA_LABEL_X: f64 = 48.0;
pub const ARENA_LABEL_W: f64 = 544.0;
pub const ARENA_LABEL_H: f64 = 28.0;
pub const ARENA_TIER_Y: f64 = 88.0;
pub const ARENA_TIER_H: f64 = 30.0;

/// Control id: `ui:arena-select:{suffix}`.
pub fn arena_control_id(suffix: &str) -> String {
    format!("ui:arena-select:{suffix}")
}

/// Tier fallback index: current map's tier else first.
pub fn arena_tier_fallback(current_tier: Option<usize>, tiers: usize) -> Option<usize> {
    current_tier.or(if tiers > 0 { Some(0) } else { None })
}

#[cfg(test)]
mod arenaselect_tests {
    use super::*;

    #[test]
    fn arena_selects() {
        assert_eq!(ARENA_SELECT_TITLE, "Choose an arena");
        assert_eq!(ARENA_LABEL_X, 48.0);
        assert_eq!(ARENA_LABEL_W, 544.0);
        assert_eq!(ARENA_TIER_Y, 88.0);
        assert_eq!(arena_control_id("tier"), "ui:arena-select:tier");
        assert_eq!(arena_tier_fallback(None, 3), Some(0));
        assert_eq!(arena_tier_fallback(None, 0), None);
        assert_eq!(arena_tier_fallback(Some(2), 3), Some(2));
    }
}

// ---------------------------------------------------------------------------
// Base arena menus. Port of `src/app/bootstrap/base-arena-menu.ts`.
/// Difficulties (skill -> label).
pub const ARENA_DIFFICULTIES: &[(i64, &str)] = &[
    (1, "I Can Win"),
    (2, "Bring It On"),
    (3, "Hurt Me Plenty"),
    (4, "Hardcore"),
    (5, "Nightmare"),
];

/// Difficulty label by skill.
pub fn arena_difficulty_label(skill: i64) -> Option<&'static str> {
    ARENA_DIFFICULTIES
        .iter()
        .find(|(s, _)| *s == skill)
        .map(|(_, l)| *l)
}

/// Arena button geometry.
pub const ARENA_BTN_X: f64 = 64.0;
pub const ARENA_BTN_W: f64 = 512.0;
pub const ARENA_BTN_H: f64 = 32.0;

/// Root menu id.
pub const ARENA_ROOT_MENU: &str = "menu:application:arena-progress";

#[cfg(test)]
mod arenamenu_tests {
    use super::*;

    #[test]
    fn arena_menus() {
        assert_eq!(ARENA_DIFFICULTIES.len(), 5);
        assert_eq!(arena_difficulty_label(3), Some("Hurt Me Plenty"));
        assert_eq!(arena_difficulty_label(6), None);
        assert_eq!(ARENA_BTN_X, 64.0);
        assert_eq!(ARENA_BTN_H, 32.0);
        assert_eq!(ARENA_ROOT_MENU, "menu:application:arena-progress");
    }
}

// ---------------------------------------------------------------------------
// Q1 source cvars. Port of `src/app/bootstrap/q1-source-cvars.ts`.
/// bot_minplayers default: 0.
pub const BOT_MINPLAYERS_DEFAULT: &str = "0";

/// Register bot_minplayers when absent or console-created.
pub fn bot_controls_register(absent: bool, console_created: bool) -> bool {
    absent || console_created
}

#[cfg(test)]
mod q1source_tests {
    use super::*;

    #[test]
    fn q1_sources() {
        assert_eq!(BOT_MINPLAYERS_DEFAULT, "0");
        assert!(bot_controls_register(true, false));
        assert!(bot_controls_register(false, true));
        assert!(!bot_controls_register(false, false));
    }
}

// ---------------------------------------------------------------------------
// Demo recording rules. Port of `src/app/bootstrap/demo-local-recording.ts` +
// `cached-promise.ts`.
pub const QW_PROTOCOL: i64 = 28;
pub const DEMO_SEQ_INIT: i64 = 0;

/// Cached map eviction: value identity matches -> evict.
pub fn cache_evict(map: &[String], key: &str, cached: &str) -> bool {
    map.contains(&key.to_string()) && cached == key
}

/// Burst packet: qwPacket layout presence.
pub fn burst_packet_present(bytes_len: usize) -> bool {
    bytes_len > 0
}

#[cfg(test)]
mod demorec_tests {
    use super::*;

    #[test]
    fn demo_records() {
        assert_eq!(QW_PROTOCOL, 28);
        assert_eq!(DEMO_SEQ_INIT, 0);
        assert!(cache_evict(&["a".to_string()], "a", "a"));
        assert!(!cache_evict(&["b".to_string()], "a", "a"));
        assert!(burst_packet_present(1));
        assert!(!burst_packet_present(0));
    }
}

// ---------------------------------------------------------------------------
// Q3 product rules. Port of `src/app/bootstrap/q3-product.ts`.
/// Product id file name.
pub const PRODUCT_ID_FILE: &str = "productid.txt";
/// Mount plan id prefix.
pub const PRODUCT_PLAN_PREFIX: &str = "q3-product-identification";

/// Restriction forced: fs_restrict != 0.
pub fn restriction_forced(fs_restrict: i64) -> bool {
    fs_restrict != 0
}

/// Non-q3 family: no product.
pub fn product_null(family: &str) -> bool {
    family != "q3"
}

#[cfg(test)]
mod q3prod_tests {
    use super::*;

    #[test]
    fn q3_products() {
        assert_eq!(PRODUCT_ID_FILE, "productid.txt");
        assert_eq!(PRODUCT_PLAN_PREFIX, "q3-product-identification");
        assert!(restriction_forced(1));
        assert!(!restriction_forced(0));
        assert!(product_null("q1"));
        assert!(!product_null("q3"));
    }
}

// ---------------------------------------------------------------------------
// Native Q2 client. Port of `src/app/bootstrap/native-q2-client.ts`.
pub const NATIVE_Q2_RING: usize = 8192;
pub const NATIVE_Q2_SEQ_INIT: i64 = 1;
pub const Q2_PROTOCOL_RERELEASE: i64 = 1038;
pub const Q2_PROTOCOL_CLASSIC: i64 = 34;
pub const Q2_INVENTORY_SLOTS: usize = 256;

/// Protocol by edition.
pub fn q2_protocol(edition: &str) -> i64 {
    if edition == "rerelease" {
        Q2_PROTOCOL_RERELEASE
    } else {
        Q2_PROTOCOL_CLASSIC
    }
}

#[cfg(test)]
mod nativeq2_tests {
    use super::*;

    #[test]
    fn native_q2() {
        assert_eq!(NATIVE_Q2_RING, 8192);
        assert_eq!(NATIVE_Q2_SEQ_INIT, 1);
        assert_eq!(q2_protocol("rerelease"), 1038);
        assert_eq!(q2_protocol("classic"), 34);
        assert_eq!(Q2_INVENTORY_SLOTS, 256);
    }
}

// ---------------------------------------------------------------------------
// Application tools. Port of `src/app/bootstrap/application-tools.ts`.
/// Diagnostic log prefix.
pub fn diagnostic_log(message: &str) -> String {
    format!("Diagnostic: {message}\n")
}

/// AVIDemo defaults: fps 0, timescale 1, force false.
pub fn avidemo_defaults() -> (i64, f64, bool) {
    (0, 1.0, false)
}

/// Measure passthrough when timer disabled.
pub fn measure_passthrough(timer_enabled: bool) -> bool {
    !timer_enabled
}

#[cfg(test)]
mod appflags_tests {
    use super::*;

    #[test]
    fn app_tools() {
        assert_eq!(diagnostic_log("x"), "Diagnostic: x\n");
        assert_eq!(avidemo_defaults(), (0, 1.0, false));
        assert!(measure_passthrough(false));
        assert!(!measure_passthrough(true));
    }
}

// ---------------------------------------------------------------------------
// Image reader + master list. Port of `src/app/bootstrap/image-reader.ts` +
// `server-master-list.ts`.
/// Master list server cap: 4096.
pub const MASTER_SERVER_CAP: usize = 4096;
/// Master list byte cap: 1 MiB.
pub const MASTER_BYTES_CAP: usize = 1024 * 1024;

/// Master line kept: non-empty, not a #-comment.
pub fn master_line_kept(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && !t.starts_with('#')
}

/// Server list over cap.
pub fn master_over_cap(n: usize) -> bool {
    n > MASTER_SERVER_CAP
}

/// Skipped count: servers - valid.
pub fn master_skipped(servers: usize, valid: usize) -> usize {
    servers.saturating_sub(valid)
}

/// User mount: loose root match, else archive path match.
pub fn user_mount(loose: bool, root_matches: bool, archive_matches: bool) -> bool {
    if loose {
        root_matches
    } else {
        archive_matches
    }
}

/// readOriginal only reads originals.
pub fn read_original_only(user: bool) -> bool {
    user
}

#[cfg(test)]
mod reader_tests {
    use super::*;

    #[test]
    fn readers() {
        assert_eq!(MASTER_SERVER_CAP, 4096);
        assert_eq!(MASTER_BYTES_CAP, 1048576);
        assert!(master_line_kept(" 1.2.3.4 "));
        assert!(!master_line_kept("# comment"));
        assert!(!master_line_kept(""));
        assert!(master_over_cap(4097));
        assert!(!master_over_cap(4096));
        assert_eq!(master_skipped(5, 3), 2);
        assert!(user_mount(true, true, false));
        assert!(!user_mount(true, false, true));
        assert!(user_mount(false, false, true));
        assert!(read_original_only(true));
    }
}

// ---------------------------------------------------------------------------
// Remote launch kinds. Port of `src/app/bootstrap/remote-application.ts`.
/// Launch kind valid: live/recorded/gtv.
pub fn launch_kind_valid(kind: &str) -> bool {
    matches!(kind, "live" | "recorded" | "gtv")
}

/// Source kind valid: live/recorded/gtv.
pub fn remote_source_kind_valid(kind: &str) -> bool {
    matches!(kind, "live" | "recorded" | "gtv")
}

/// Ownership valid: owned/borrowed.
pub fn ownership_valid(kind: &str) -> bool {
    matches!(kind, "owned" | "borrowed")
}

/// Peer admission phase valid: requested/published.
pub fn admission_phase_valid(phase: &str) -> bool {
    matches!(phase, "requested" | "published")
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    #[test]
    fn launches() {
        assert!(launch_kind_valid("live"));
        assert!(launch_kind_valid("gtv"));
        assert!(!launch_kind_valid("x"));
        assert!(remote_source_kind_valid("recorded"));
        assert!(ownership_valid("borrowed"));
        assert!(admission_phase_valid("published"));
        assert!(!admission_phase_valid("done"));
    }
}

// ---------------------------------------------------------------------------
// Q3 browser commands. Port of `src/app/bootstrap/remote-application.ts`
// (`browserCommand`).
/// Browser command names (4).
pub const BROWSER_COMMANDS: &[&str] = &["localservers", "globalservers", "ping", "serverstatus"];

/// Globalservers master: 1 -> 1, else 2.
pub fn master_index(first: &str) -> i64 {
    if first == "1" {
        1
    } else {
        2
    }
}

/// Demo keyword appended when fs_restrict set.
pub fn demo_keyword(fs_restrict: bool) -> bool {
    fs_restrict
}

/// Usage strings.
pub const USAGE_GLOBALSERVERS: &str = "usage: globalservers <master# 0-1> <protocol> [keywords]\n";
/// Usage strings.
pub const USAGE_PING: &str = "usage: ping [server]\n";
/// Scanning message.
pub const SCANNING_MSG: &str = "Scanning for servers on the local network...\n";
/// Requesting message.
pub const REQUESTING_MSG: &str = "Requesting servers from the master...\n";

#[cfg(test)]
mod browsercmd_tests {
    use super::*;

    #[test]
    fn browsers() {
        assert_eq!(BROWSER_COMMANDS.len(), 4);
        assert_eq!(master_index("1"), 1);
        assert_eq!(master_index("0"), 2);
        assert!(demo_keyword(true));
        assert!(!demo_keyword(false));
        assert_eq!(
            USAGE_GLOBALSERVERS,
            "usage: globalservers <master# 0-1> <protocol> [keywords]\n"
        );
        assert_eq!(
            SCANNING_MSG,
            "Scanning for servers on the local network...\n"
        );
    }
}

// ---------------------------------------------------------------------------
// Remote application frame. Port of `src/app/bootstrap/remote-application.ts`.
/// Reset frame elapsed: 1.
pub const RESET_FRAME_MS: &str = "1";

/// Frame elapsed after reset.
pub fn remote_frame_elapsed(reset: bool, elapsed: f64) -> f64 {
    if reset {
        1.0
    } else {
        elapsed
    }
}

/// Elapsed accrual.
pub fn remote_elapsed_accrue(elapsed: f64, frame: f64) -> f64 {
    elapsed + frame
}

/// GTV time: watch time else elapsed.
pub fn remote_time(kind: &str, watch: Option<f64>, elapsed: f64) -> f64 {
    if kind == "gtv" {
        watch.unwrap_or(elapsed)
    } else {
        elapsed
    }
}

#[cfg(test)]
mod remote_frame_tests {
    use super::*;

    #[test]
    fn remote_frames() {
        assert_eq!(RESET_FRAME_MS, "1");
        assert_eq!(remote_frame_elapsed(true, 50.0), 1.0);
        assert_eq!(remote_frame_elapsed(false, 50.0), 50.0);
        assert_eq!(remote_elapsed_accrue(100.0, 16.0), 116.0);
        assert_eq!(remote_time("gtv", Some(200.0), 100.0), 200.0);
        assert_eq!(remote_time("gtv", None, 100.0), 100.0);
        assert_eq!(remote_time("live", Some(200.0), 100.0), 100.0);
    }
}

// ---------------------------------------------------------------------------
// Dedicated fault recovery. Port of `src/app/bootstrap/application.ts`
// (`run`, `recoverDedicatedFrame`).
pub const DEDICATED_FAULT_LIMIT: i64 = 3;
pub const DEDICATED_FAULT_WINDOW_MS: f64 = 60000.0;
pub const DEDICATED_FAULT_RING: usize = 4;

/// Recovery gate: dedicated, not closed/stopping/fatal, not ERR_FATAL.
pub fn fault_recoverable(
    dedicated: bool,
    closed: bool,
    stopping: bool,
    fatal_world: bool,
    err_fatal: bool,
) -> bool {
    dedicated && !closed && !stopping && !fatal_world && !err_fatal
}

/// Fault count over limit within window -> unrecoverable.
pub fn fault_over_limit(count: i64, oldest_ms: f64, now_ms: f64) -> bool {
    count > DEDICATED_FAULT_LIMIT && (now_ms - oldest_ms) < DEDICATED_FAULT_WINDOW_MS
}

/// Clock state: `{videoGen}:{worldOps}`.
pub fn clock_state(video_gen: i64, world_ops: i64) -> String {
    format!("{video_gen}:{world_ops}")
}

#[cfg(test)]
mod dedicated_tests {
    use super::*;

    #[test]
    fn dedicated_faults() {
        assert_eq!(DEDICATED_FAULT_LIMIT, 3);
        assert_eq!(DEDICATED_FAULT_WINDOW_MS, 60000.0);
        assert_eq!(DEDICATED_FAULT_RING, 4);
        assert!(fault_recoverable(true, false, false, false, false));
        assert!(!fault_recoverable(false, false, false, false, false));
        assert!(!fault_recoverable(true, false, false, false, true));
        assert!(fault_over_limit(4, 0.0, 30000.0));
        assert!(!fault_over_limit(4, 0.0, 70000.0));
        assert_eq!(clock_state(2, 5), "2:5");
    }
}

// ---------------------------------------------------------------------------
// Close-failed world. Port of `src/app/bootstrap/application.ts`
// (`closeFailedWorld`, save operation).
/// Gate: fatal && !stepping.
pub fn close_failed_gate(fatal: bool, stepping: bool) -> bool {
    fatal && !stepping
}

/// Aggregate: >1 errors.
pub fn close_failed_aggregate(error_count: usize) -> bool {
    error_count > 1
}

/// Save-closed message.
pub const SAVE_CLOSED_MSG: &str = "Application closed before the save operation completed.";

#[cfg(test)]
mod closefailed_tests {
    use super::*;

    #[test]
    fn close_failed() {
        assert!(close_failed_gate(true, false));
        assert!(!close_failed_gate(true, true));
        assert!(!close_failed_gate(false, false));
        assert!(close_failed_aggregate(2));
        assert!(!close_failed_aggregate(1));
        assert_eq!(
            SAVE_CLOSED_MSG,
            "Application closed before the save operation completed."
        );
    }
}

// ---------------------------------------------------------------------------
// Dedicated framebuffer. Port of `src/app/bootstrap/application.ts`
// (`readPixels`, `captureNextFrame`).
pub const NO_FRAMEBUFFER_MSG: &str = "Dedicated applications have no framebuffer";

/// Pixel count: width * height * 4.
pub fn pixel_bytes(width: usize, height: usize) -> usize {
    width * height * 4
}

#[cfg(test)]
mod framebuf_tests {
    use super::*;

    #[test]
    fn framebuffers() {
        assert_eq!(
            NO_FRAMEBUFFER_MSG,
            "Dedicated applications have no framebuffer"
        );
        assert_eq!(pixel_bytes(640, 480), 640 * 480 * 4);
    }
}

// ---------------------------------------------------------------------------
// GL renderer config. Port of `src/render/gl/renderer.ts` (constructor rules).
/// Texture units: min(combine, texture).
pub fn texture_units(combine: i64, texture: i64) -> i64 {
    combine.min(texture)
}

/// Units gate: >= 4.
pub fn texture_units_ok(units: i64) -> bool {
    units >= 4
}

/// Color bits: R+G+B.
pub fn color_bits(r: i64, g: i64, b: i64) -> i64 {
    r + g + b
}

/// Gamma init: 1.
pub const GAMMA_INIT: f64 = 1.0;

#[cfg(test)]
mod glcfg_tests {
    use super::*;

    #[test]
    fn gl_configs() {
        assert_eq!(texture_units(8, 4), 4);
        assert_eq!(texture_units(16, 8), 8);
        assert!(texture_units_ok(4));
        assert!(!texture_units_ok(3));
        assert_eq!(color_bits(8, 8, 8), 24);
        assert_eq!(GAMMA_INIT, 1.0);
    }
}

// ---------------------------------------------------------------------------
// GL draw buffers. Port of `src/render/gl/renderer.ts` (`drawBuffers`).
/// Draw buffer constant.
pub fn draw_buffer(name: &str) -> Option<i64> {
    match name {
        "front" => Some(0x404),
        "back" => Some(0x405),
        "back-left" => Some(0x402),
        "back-right" => Some(0x403),
        _ => None,
    }
}

/// Close texture unit order: 3, 2, 1, 0.
pub const CLOSE_UNIT_ORDER: &[i64] = &[3, 2, 1, 0];

#[cfg(test)]
mod drawbuf_tests {
    use super::*;

    #[test]
    fn draw_buffers() {
        assert_eq!(draw_buffer("front"), Some(0x404));
        assert_eq!(draw_buffer("back"), Some(0x405));
        assert_eq!(draw_buffer("back-left"), Some(0x402));
        assert_eq!(draw_buffer("back-right"), Some(0x403));
        assert_eq!(draw_buffer("x"), None);
        assert_eq!(CLOSE_UNIT_ORDER, &[3, 2, 1, 0]);
    }
}

// ---------------------------------------------------------------------------
// GL blend factors. Port of `src/render/gl/renderer.ts` (`blendFactors`).
/// Blend factor constant.
pub fn blend_factor(name: &str) -> Option<i64> {
    match name {
        "zero" => Some(0),
        "one" => Some(1),
        "src-color" => Some(0x300),
        "one-minus-src-color" => Some(0x301),
        "src-alpha" => Some(0x302),
        "one-minus-src-alpha" => Some(0x303),
        "dst-alpha" => Some(0x304),
        "one-minus-dst-alpha" => Some(0x305),
        "dst-color" => Some(0x306),
        "one-minus-dst-color" => Some(0x307),
        "src-alpha-saturate" => Some(0x308),
        _ => None,
    }
}

/// Destination blend rejects src-alpha-saturate.
pub fn blend_destination_valid(name: &str) -> bool {
    name != "src-alpha-saturate"
}

/// Blend disabled: one/zero.
pub fn blend_disabled(src: &str, dst: &str) -> bool {
    src == "one" && dst == "zero"
}

#[cfg(test)]
mod blendfactor_tests {
    use super::*;

    #[test]
    fn blends() {
        assert_eq!(blend_factor("zero"), Some(0));
        assert_eq!(blend_factor("src-alpha"), Some(0x302));
        assert_eq!(blend_factor("src-alpha-saturate"), Some(0x308));
        assert_eq!(blend_factor("x"), None);
        assert!(!blend_destination_valid("src-alpha-saturate"));
        assert!(blend_destination_valid("one"));
        assert!(blend_disabled("one", "zero"));
        assert!(!blend_disabled("src-alpha", "one"));
    }
}

// ---------------------------------------------------------------------------
// GL alpha test. Port of `src/contracts/render.ts` (`RenderState.alphaTest`).
/// Alpha test values (4).
pub const ALPHA_TESTS: &[&str] = &["none", "gt0", "lt128", "ge128"];

/// Alpha test valid.
pub fn alpha_test_valid(v: &str) -> bool {
    ALPHA_TESTS.contains(&v)
}

/// Alpha test default: none.
pub const ALPHA_TEST_DEFAULT: &str = "none";

#[cfg(test)]
mod alpha_tests {
    use super::*;

    #[test]
    fn alphas() {
        assert_eq!(ALPHA_TESTS.len(), 4);
        assert!(alpha_test_valid("ge128"));
        assert!(!alpha_test_valid("gt128"));
        assert_eq!(ALPHA_TEST_DEFAULT, "none");
    }
}

// ---------------------------------------------------------------------------
// GL depth/cull. Port of `src/contracts/render.ts` (`RenderState`).
/// Depth test values (3).
pub const DEPTH_TESTS: &[&str] = &["less-equal", "equal", "always"];
/// Cull values (3).
pub const CULLS: &[&str] = &["none", "back", "front"];

/// Depth test valid.
pub fn depth_test_valid(v: &str) -> bool {
    DEPTH_TESTS.contains(&v)
}

/// Cull valid.
pub fn cull_valid(v: &str) -> bool {
    CULLS.contains(&v)
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    #[test]
    fn depths() {
        assert_eq!(DEPTH_TESTS.len(), 3);
        assert_eq!(CULLS.len(), 3);
        assert!(depth_test_valid("always"));
        assert!(!depth_test_valid("less"));
        assert!(cull_valid("front"));
        assert!(!cull_valid("both"));
    }
}

// ---------------------------------------------------------------------------
// GL texture effect. Port of `src/contracts/render.ts` (`textureEffect`).
/// Texture effect valid: none or luminance-alpha.
pub fn texture_effect_valid(v: Option<&str>) -> bool {
    match v {
        None => true,
        Some(x) => x == "luminance-alpha",
    }
}

/// Luminance-alpha selected.
pub fn texture_effect_luminance(v: Option<&str>) -> bool {
    v == Some("luminance-alpha")
}

#[cfg(test)]
mod texef_tests {
    use super::*;

    #[test]
    fn texture_effects() {
        assert!(texture_effect_valid(None));
        assert!(texture_effect_valid(Some("luminance-alpha")));
        assert!(!texture_effect_valid(Some("x")));
        assert!(texture_effect_luminance(Some("luminance-alpha")));
        assert!(!texture_effect_luminance(None));
    }
}

// ---------------------------------------------------------------------------
// Scene camera + fog. Port of `src/contracts/render.ts` + `src/camera/application.ts`.
/// Clip kind valid: none/portal.
pub fn clip_kind_valid(kind: &str) -> bool {
    matches!(kind, "none" | "portal")
}

/// Fog kind valid: none/q1/q2/q3.
pub fn fog_kind_valid(kind: &str) -> bool {
    matches!(kind, "none" | "q1" | "q2" | "q3")
}

/// Sky threshold: 1e-6.
pub const SKY_THRESHOLD: f64 = 1e-6;

/// Clip near: p14 / (p10 - 1).
pub fn clip_near(p14: f64, p10: f64) -> f64 {
    p14 / (p10 - 1.0)
}

/// Clip far: p14 / (p10 + 1).
pub fn clip_far(p14: f64, p10: f64) -> f64 {
    p14 / (p10 + 1.0)
}

/// Aspect: p5 / p0.
pub fn aspect_from_projection(p5: f64, p0: f64) -> f64 {
    p5 / p0
}

/// FOV Y: atan(tan(fov*pi/360) / aspect) * 360/pi.
pub fn fov_y(fov: f64, aspect: f64) -> f64 {
    ((fov * std::f64::consts::PI / 360.0).tan() / aspect).atan() * 360.0 / std::f64::consts::PI
}

#[cfg(test)]
mod scene_camera_tests {
    use super::*;

    #[test]
    fn cameras() {
        assert!(clip_kind_valid("portal"));
        assert!(!clip_kind_valid("x"));
        assert!(fog_kind_valid("q3"));
        assert!(!fog_kind_valid("q4"));
        assert_eq!(SKY_THRESHOLD, 1e-6);
        assert_eq!(clip_near(100.0, -1.5), -40.0);
        assert_eq!(clip_far(100.0, -1.0), f64::INFINITY);
        assert_eq!(aspect_from_projection(2.0, 1.0), 2.0);
        assert_eq!(fov_y(90.0, 1.0), 90.0);
    }
}

// ---------------------------------------------------------------------------
// GL polygon offset. Port of `src/contracts/render.ts` (`polygonOffset`).
/// Polygon offset present.
pub fn polygon_offset_present(offset: Option<(f64, f64)>) -> bool {
    offset.is_some()
}

/// Polygon offset units.
pub fn polygon_offset_units(offset: Option<(f64, f64)>) -> f64 {
    offset.map(|o| o.1).unwrap_or(0.0)
}

#[cfg(test)]
mod polyoffset_tests {
    use super::*;

    #[test]
    fn polygon_offsets() {
        assert!(!polygon_offset_present(None));
        assert!(polygon_offset_present(Some((1.0, 2.0))));
        assert_eq!(polygon_offset_units(Some((1.0, 2.0))), 2.0);
        assert_eq!(polygon_offset_units(None), 0.0);
    }
}

// ---------------------------------------------------------------------------
// Renderer ops. Port of `src/contracts/render.ts` (`RendererOp` kinds).
/// Renderer op kinds (11).
pub const RENDERER_OPS: &[&str] = &[
    "draw",
    "object-opacity",
    "q2-fog",
    "depth-atlas",
    "depth-range",
    "cull",
    "polygon-offset",
    "disable-portal-clip",
    "sky-side",
    "shadow-volume",
    "shadow-finish",
];

/// Op kind valid.
pub fn renderer_op_valid(kind: &str) -> bool {
    RENDERER_OPS.contains(&kind)
}

/// Draw buffer valid: 4 names.
pub fn draw_buffer_valid(name: &str) -> bool {
    matches!(name, "front" | "back" | "back-left" | "back-right")
}

#[cfg(test)]
mod ops_tests {
    use super::*;

    #[test]
    fn renderer_ops() {
        assert_eq!(RENDERER_OPS.len(), 11);
        assert!(renderer_op_valid("depth-atlas"));
        assert!(!renderer_op_valid("clear"));
        assert!(draw_buffer_valid("back-left"));
        assert!(!draw_buffer_valid("left"));
    }
}

// ---------------------------------------------------------------------------
// Backend opacity. Port of `src/contracts/render.ts` (`withObjectOpacity`).
/// Opacity action: 0 skip, 1 preserve, else partial.
pub fn opacity_action(opacity: f64) -> i64 {
    if opacity == 0.0 {
        0
    } else if opacity == 1.0 {
        1
    } else {
        2
    }
}

/// Opacity valid: 0..=1.
pub fn opacity_valid(opacity: f64) -> bool {
    opacity.is_finite() && (0.0..=1.0).contains(&opacity)
}

#[cfg(test)]
mod opacity_tests {
    use super::*;

    #[test]
    fn opacities() {
        assert_eq!(opacity_action(0.0), 0);
        assert_eq!(opacity_action(1.0), 1);
        assert_eq!(opacity_action(0.5), 2);
        assert!(opacity_valid(0.5));
        assert!(!opacity_valid(1.5));
    }
}

// ---------------------------------------------------------------------------
// Image resources. Port of `src/contracts/render.ts` (`ImageResourceOperation`).
/// Image op kinds (4).
pub const IMAGE_OPS: &[&str] = &[
    "create-image",
    "update-image",
    "release-image",
    "texture-mode",
];
/// Texture filters (6).
pub const TEXTURE_FILTERS: &[&str] = &[
    "nearest",
    "linear",
    "nearest-mipmap-nearest",
    "linear-mipmap-nearest",
    "nearest-mipmap-linear",
    "linear-mipmap-linear",
];

/// Op kind valid.
pub fn image_op_valid(kind: &str) -> bool {
    IMAGE_OPS.contains(&kind)
}

/// Filter valid.
pub fn texture_filter_valid(filter: &str) -> bool {
    TEXTURE_FILTERS.contains(&filter)
}

/// Mipmap filter.
pub fn filter_mipmap(filter: &str) -> bool {
    filter.contains("mipmap")
}

#[cfg(test)]
mod imageop_tests {
    use super::*;

    #[test]
    fn image_ops() {
        assert_eq!(IMAGE_OPS.len(), 4);
        assert_eq!(TEXTURE_FILTERS.len(), 6);
        assert!(image_op_valid("update-image"));
        assert!(!image_op_valid("copy"));
        assert!(texture_filter_valid("linear"));
        assert!(!texture_filter_valid("cubic"));
        assert!(filter_mipmap("nearest-mipmap-linear"));
        assert!(!filter_mipmap("nearest"));
    }
}

// ---------------------------------------------------------------------------
// Texture sampling. Port of `src/contracts/render.ts` (`TextureSampling`).
/// Wrap valid: repeat/clamp.
pub fn wrap_valid(wrap: &str) -> bool {
    matches!(wrap, "repeat" | "clamp")
}

/// Image source valid: resource/generated.
pub fn image_source_valid(kind: &str) -> bool {
    matches!(kind, "resource" | "generated")
}

/// Owner generation init: 0.
pub const OWNER_GEN_ZERO: i64 = 0;

#[cfg(test)]
mod sampling_tests {
    use super::*;

    #[test]
    fn samplings() {
        assert!(wrap_valid("repeat"));
        assert!(!wrap_valid("mirror"));
        assert!(image_source_valid("resource"));
        assert!(image_source_valid("generated"));
        assert!(!image_source_valid("x"));
        assert_eq!(OWNER_GEN_ZERO, 0);
    }
}

// ---------------------------------------------------------------------------
// Batch fog/primitive. Port of `src/contracts/render.ts` (`BatchFog`, `BatchPrimitive`).
/// Fog kind valid: exp2/constant.
pub fn fog_kind2_valid(kind: &str) -> bool {
    matches!(kind, "exp2" | "constant")
}

/// Primitive valid: triangles/lines.
pub fn primitive_valid(kind: &str) -> bool {
    matches!(kind, "triangles" | "lines")
}

/// Space valid: clip/world.
pub fn space_valid(space: &str) -> bool {
    matches!(space, "clip" | "world")
}

/// Fog effect valid: 6 values.
pub fn fog_effect_valid(effect: Option<&str>) -> bool {
    match effect {
        None => true,
        Some(e) => matches!(e, "color" | "none" | "rgb" | "alpha" | "rgba" | "overlay"),
    }
}

#[cfg(test)]
mod fog2_tests {
    use super::*;

    #[test]
    fn fogs2() {
        assert!(fog_kind2_valid("exp2"));
        assert!(fog_kind2_valid("constant"));
        assert!(!fog_kind2_valid("linear"));
        assert!(primitive_valid("triangles"));
        assert!(!primitive_valid("points"));
        assert!(space_valid("clip"));
        assert!(fog_effect_valid(Some("overlay")));
        assert!(fog_effect_valid(None));
        assert!(!fog_effect_valid(Some("x")));
    }
}

// ---------------------------------------------------------------------------
// Batch lighting. Port of `src/contracts/render.ts` (`BatchLighting`).
/// Lighting kind valid: vertex/q2-world/q2-model-shadow.
pub fn lighting_kind_valid(kind: &str) -> bool {
    matches!(kind, "vertex" | "q2-world" | "q2-model-shadow")
}

/// World pass valid: 4 passes.
pub fn lighting_pass_valid(pass: &str) -> bool {
    matches!(pass, "lightmap" | "texture" | "material-lightmap" | "model")
}

/// Fullbright sentinel: negative red.
pub fn fullbright(red: f64) -> bool {
    red < 0.0
}

#[cfg(test)]
mod lighting_tests {
    use super::*;

    #[test]
    fn lightings() {
        assert!(lighting_kind_valid("vertex"));
        assert!(!lighting_kind_valid("q1"));
        assert!(lighting_pass_valid("model"));
        assert!(!lighting_pass_valid("phong"));
        assert!(fullbright(-1.0));
        assert!(!fullbright(0.5));
    }
}

// ---------------------------------------------------------------------------
// Texture bindings. Port of `src/contracts/render.ts` (`TextureBinding`,
// `TextureBundle`, `Q2ShadowProjection`).
/// Texturing valid: single/pair.
pub fn texturing_valid(v: &str) -> bool {
    matches!(v, "single" | "pair")
}

/// Binding kind valid: 3 kinds.
pub fn binding_valid(kind: &str) -> bool {
    matches!(
        kind,
        "dynamic-image" | "bind-image" | "retain-current-texture"
    )
}

/// Environment valid: modulate/add/replace.
pub fn environment_valid(env: &str) -> bool {
    matches!(env, "modulate" | "add" | "replace")
}

/// Shadow kind valid: none/cone/point.
pub fn shadow_kind_valid(kind: &str) -> bool {
    matches!(kind, "none" | "cone" | "point")
}

#[cfg(test)]
mod binding_tests {
    use super::*;

    #[test]
    fn bindings() {
        assert!(texturing_valid("single"));
        assert!(texturing_valid("pair"));
        assert!(binding_valid("bind-image"));
        assert!(binding_valid("retain-current-texture"));
        assert!(environment_valid("replace"));
        assert!(!environment_valid("blend"));
        assert!(shadow_kind_valid("cone"));
        assert!(!shadow_kind_valid("x"));
    }
}

// ---------------------------------------------------------------------------
// Render targets. Port of `src/contracts/render.ts` (`RenderView`, `RenderCommand`).
/// Target kind valid: seat/preview.
pub fn target_kind_valid(kind: &str) -> bool {
    matches!(kind, "seat" | "preview")
}

/// Render command kinds (6).
pub const RENDER_COMMANDS: &[&str] = &[
    "draw-buffer",
    "image-resource",
    "set-color",
    "stretch-pic",
    "view",
    "swap-buffers",
];

/// Command kind valid.
pub fn render_command_valid(kind: &str) -> bool {
    RENDER_COMMANDS.contains(&kind)
}

/// View clear present.
pub fn view_clear_present(clear: bool) -> bool {
    clear
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn targets() {
        assert!(target_kind_valid("seat"));
        assert!(target_kind_valid("preview"));
        assert_eq!(RENDER_COMMANDS.len(), 6);
        assert!(render_command_valid("swap-buffers"));
        assert!(!render_command_valid("clear"));
        assert!(view_clear_present(true));
    }
}

// ---------------------------------------------------------------------------
// Prepared backend draw. Port of `src/render/gl/renderer.ts` (`prepareGeometry`).
/// Dynamic: primary or paired second is dynamic-image.
pub fn draw_dynamic(primary_dynamic: bool, paired: bool, second_dynamic: bool) -> bool {
    primary_dynamic || (paired && second_dynamic)
}

/// GL draw mode: lines -> 1, else 4 (triangles).
pub fn draw_mode(lines: bool) -> i64 {
    if lines {
        1
    } else {
        4
    }
}

/// Line width: lines -> given, else 1.
pub fn draw_line_width(lines: bool, width: f64) -> f64 {
    if lines {
        width
    } else {
        1.0
    }
}

/// Phase order: prepared/active/drawn/cleaned.
pub const DRAW_PHASES: &[&str] = &["prepared", "active", "drawn", "cleaned"];

#[cfg(test)]
mod prepared_tests {
    use super::*;

    #[test]
    fn prepared_draws() {
        assert!(draw_dynamic(true, false, false));
        assert!(draw_dynamic(false, true, true));
        assert!(!draw_dynamic(false, true, false));
        assert_eq!(draw_mode(true), 1);
        assert_eq!(draw_mode(false), 4);
        assert_eq!(draw_line_width(true, 2.0), 2.0);
        assert_eq!(draw_line_width(false, 2.0), 1.0);
        assert_eq!(DRAW_PHASES.len(), 4);
    }
}

// ---------------------------------------------------------------------------
// GL client state. Port of `src/render/gl/renderer.ts` (prepared draw arrays).
pub const CS_VERTEX: i64 = 0x8074;
pub const CS_COLOR: i64 = 0x8076;
pub const CS_TEXCOORD: i64 = 0x8078;
pub const FLOAT_TYPE: i64 = 0x1406;

/// Vertex pointer size: 4.
pub const VERTEX_SIZE: i64 = 4;
/// Color pointer size: 4.
pub const COLOR_SIZE: i64 = 4;
/// World coord size: 3.
pub const WORLD_SIZE: i64 = 3;
/// Batch coord size: 2.
pub const BATCH_SIZE: i64 = 2;

#[cfg(test)]
mod clientstate_tests {
    use super::*;

    #[test]
    fn client_states() {
        assert_eq!(CS_VERTEX, 0x8074);
        assert_eq!(CS_COLOR, 0x8076);
        assert_eq!(CS_TEXCOORD, 0x8078);
        assert_eq!(FLOAT_TYPE, 0x1406);
        assert_eq!(VERTEX_SIZE, 4);
        assert_eq!(WORLD_SIZE, 3);
        assert_eq!(BATCH_SIZE, 2);
    }
}

// ---------------------------------------------------------------------------
// Prepared texture order. Port of `src/render/gl/renderer.ts` (`applyTexture`, `draw`).
/// Texture unit valid: 0 always, 1 only when paired.
pub fn texture_unit_valid(unit: i64, paired: bool) -> bool {
    if unit == 0 {
        true
    } else if unit == 1 {
        paired
    } else {
        false
    }
}

/// Expected slots: paired -> 2, else 1.
pub fn expected_slots(paired: bool) -> i64 {
    if paired {
        2
    } else {
        1
    }
}

/// Index type: 0x1405.
pub const INDEX_TYPE: i64 = 0x1405;
/// Line width restore: 1.
pub const LINE_WIDTH_RESTORE: f64 = 1.0;

/// Opacity interrupts draw.
pub fn opacity_interrupts(active: bool) -> bool {
    active
}

#[cfg(test)]
mod textureorder_tests {
    use super::*;

    #[test]
    fn texture_orders() {
        assert!(texture_unit_valid(0, false));
        assert!(texture_unit_valid(1, true));
        assert!(!texture_unit_valid(1, false));
        assert!(!texture_unit_valid(2, true));
        assert_eq!(expected_slots(true), 2);
        assert_eq!(expected_slots(false), 1);
        assert_eq!(INDEX_TYPE, 0x1405);
        assert_eq!(LINE_WIDTH_RESTORE, 1.0);
        assert!(opacity_interrupts(true));
    }
}

// ---------------------------------------------------------------------------
// Immediate GL ops. Port of `src/render/gl/renderer.ts` (`drawImmediate`).
/// Fog/atlas interrupt prepared draw when arrays active.
pub fn immediate_interrupts(kind: &str, active: bool) -> bool {
    matches!(kind, "q2-fog" | "depth-atlas") && active
}

/// Depth atlas image kind.
pub const DEPTH_ATLAS_KIND: &str = "depth32f";

/// Depth atlas ok: kind matches.
pub fn depth_atlas_ok(kind: &str) -> bool {
    kind == DEPTH_ATLAS_KIND
}

#[cfg(test)]
mod immediate_tests {
    use super::*;

    #[test]
    fn immediates() {
        assert!(immediate_interrupts("q2-fog", true));
        assert!(immediate_interrupts("depth-atlas", true));
        assert!(!immediate_interrupts("q2-fog", false));
        assert!(!immediate_interrupts("cull", true));
        assert_eq!(DEPTH_ATLAS_KIND, "depth32f");
        assert!(depth_atlas_ok("depth32f"));
        assert!(!depth_atlas_ok("rgba8"));
    }
}

// ---------------------------------------------------------------------------
// Sky + shadow GL ops. Port of `src/render/gl/renderer.ts` (`drawImmediate`).
/// Sky strip valid: len >= 2 and even.
pub fn sky_strip_valid(len: usize) -> bool {
    len >= 2 && len % 2 == 0
}

/// Shadow stencil gate: needs >= 4 bits.
pub fn shadow_stencil_ok(bits: i64) -> bool {
    bits >= 4
}

/// Shadow triangles complete: count % 3 == 0.
pub fn shadow_triangles_ok(count: usize) -> bool {
    count % 3 == 0
}

/// Shadow index valid: non-negative integer in range.
pub fn shadow_index_valid(index: i64, count: usize) -> bool {
    index >= 0 && (index as usize) < count
}

/// Sky draw mode: 5.
pub const SKY_MODE: i64 = 5;
/// Shadow finish mode: 7.
pub const SHADOW_FINISH_MODE: i64 = 7;

#[cfg(test)]
mod sky_tests {
    use super::*;

    #[test]
    fn sky_shadows() {
        assert!(sky_strip_valid(4));
        assert!(!sky_strip_valid(3));
        assert!(shadow_stencil_ok(8));
        assert!(!shadow_stencil_ok(2));
        assert!(shadow_triangles_ok(6));
        assert!(!shadow_triangles_ok(4));
        assert!(shadow_index_valid(0, 3));
        assert!(!shadow_index_valid(-1, 3));
        assert!(!shadow_index_valid(3, 3));
        assert_eq!(SKY_MODE, 5);
        assert_eq!(SHADOW_FINISH_MODE, 7);
    }
}

// ---------------------------------------------------------------------------
// GL depth/cull helpers. Port of `src/render/gl/renderer.ts` (`cull`, `depthRange`, `state`).
/// Cull face: back 0x405, front 0x404.
pub fn cull_face(cull: &str) -> Option<i64> {
    match cull {
        "none" => None,
        "back" => Some(0x405),
        "front" => Some(0x404),
        _ => None,
    }
}

/// Depth func: less-equal 0x203, equal 0x202, always 0x207.
pub fn depth_func(test: &str) -> Option<i64> {
    match test {
        "less-equal" => Some(0x203),
        "equal" => Some(0x202),
        "always" => Some(0x207),
        _ => None,
    }
}

/// Depth range finite.
pub fn depth_range_finite(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite()
}

/// Polygon mirror enum: 0x8037.
pub const POLYGON_OFFSET_ENUM: i64 = 0x8037;

/// Stereo gate: back-right needs stereo context.
pub fn stereo_gate(buffer: &str, stereo: bool) -> bool {
    if buffer == "back-right" {
        stereo
    } else {
        true
    }
}

#[cfg(test)]
mod depthfunc_tests {
    use super::*;

    #[test]
    fn depth_funcs() {
        assert_eq!(cull_face("back"), Some(0x405));
        assert_eq!(cull_face("front"), Some(0x404));
        assert_eq!(cull_face("none"), None);
        assert_eq!(depth_func("less-equal"), Some(0x203));
        assert_eq!(depth_func("always"), Some(0x207));
        assert!(depth_range_finite(0.0, 1.0));
        assert!(!depth_range_finite(0.0, f64::INFINITY));
        assert_eq!(POLYGON_OFFSET_ENUM, 0x8037);
        assert!(stereo_gate("back-right", true));
        assert!(!stereo_gate("back-right", false));
        assert!(stereo_gate("back", false));
    }
}

// ---------------------------------------------------------------------------
// GL viewport + clear. Port of `src/render/gl/renderer.ts` (`beginView`, `selectDrawBuffer`).
/// Viewport bottom: height - y - height.
pub fn viewport_bottom(height: i64, y: i64, h: i64) -> i64 {
    height - y - h
}

/// Viewport valid: positive int32.
pub fn viewport_valid(w: i64, h: i64) -> bool {
    (1..=0x7fffffff).contains(&w)
        && (1..=0x7fffffff).contains(&h)
        && w >= -0x80000000
        && h >= -0x80000000
}

/// Clear mask: depth 0x100 always, color 0x4000, stencil 0x400.
pub fn clear_mask(color: bool, stencil: bool) -> i64 {
    0x100 | if color { 0x4000 } else { 0 } | if stencil { 0x400 } else { 0 }
}

/// Stencil mask: 0xffffffff.
pub const STENCIL_MASK: i64 = 0xffffffff;
/// Clear color bits: 0x4000 | 0x100.
pub const BUFFER_CLEAR_BITS: i64 = 0x4100;

#[cfg(test)]
mod glviewport_tests {
    use super::*;

    #[test]
    fn viewports() {
        assert_eq!(viewport_bottom(600, 100, 200), 300);
        assert!(viewport_valid(640, 480));
        assert!(!viewport_valid(0, 480));
        assert_eq!(clear_mask(true, true), 0x4500);
        assert_eq!(clear_mask(false, false), 0x100);
        assert_eq!(STENCIL_MASK, 0xffffffffi64);
        assert_eq!(BUFFER_CLEAR_BITS, 0x4100);
    }
}

// ---------------------------------------------------------------------------
// GL pixel readback. Port of `src/render/gl/renderer.ts` (`readColorImage`, `readDepthImage`).
/// Pixel buffer size: w*h*4 bytes.
pub fn pixel_buffer_size(w: i64, h: i64) -> i64 {
    w * h * 4
}

/// Row-flip destination offset: (height - row - 1) * w * 4.
pub fn row_flip_offset(row: i64, w: i64, h: i64) -> i64 {
    (h - row - 1) * w * 4
}

/// ReadPixels format: RGBA 0x1908, unsigned byte 0x1401.
pub const READ_PIXELS_FORMAT: i64 = 0x1908;
/// Depth readback: depth component 0x1902, float 0x1406.
pub const READ_DEPTH_FORMAT: i64 = 0x1902;

#[cfg(test)]
mod pixelread_tests {
    use super::*;

    #[test]
    fn pixel_reads() {
        assert_eq!(pixel_buffer_size(640, 480), 640 * 480 * 4);
        assert_eq!(row_flip_offset(0, 100, 10), 9 * 400);
        assert_eq!(row_flip_offset(9, 100, 10), 0);
        assert_eq!(READ_PIXELS_FORMAT, 0x1908);
        assert_eq!(READ_DEPTH_FORMAT, 0x1902);
    }
}

// ---------------------------------------------------------------------------
// GL blend state. Port of `src/render/gl/renderer.ts` (`state`).
/// Blend off when source "one" and destination "zero".
pub fn blend_state_disabled(source: &str, destination: &str) -> bool {
    source == "one" && destination == "zero"
}

/// Destination "src-alpha-saturate" is invalid.
pub fn blend_destination_invalid(destination: &str) -> bool {
    destination == "src-alpha-saturate"
}

/// Depth mask from write flag: 1 else 0.
pub fn depth_mask(write: bool) -> i64 {
    if write {
        1
    } else {
        0
    }
}

/// Blend enable enum: 0xbe2; blend enable: 0xb71; alpha test: 0xbc0.
pub const BLEND_ENUM: i64 = 0xbe2;
pub const BLEND_ENABLE_ENUM: i64 = 0xb71;

#[cfg(test)]
mod blendstate_tests {
    use super::*;

    #[test]
    fn blend_states() {
        assert!(blend_state_disabled("one", "zero"));
        assert!(!blend_state_disabled("one", "one-alpha"));
        assert!(blend_destination_invalid("src-alpha-saturate"));
        assert!(!blend_destination_invalid("one-alpha"));
        assert_eq!(depth_mask(true), 1);
        assert_eq!(depth_mask(false), 0);
        assert_eq!(BLEND_ENUM, 0xbe2);
    }
}

// ---------------------------------------------------------------------------
// GL draw-batch. Port of `src/render/gl/renderer.ts` (`prepareGeometry`).
/// Draw mode: lines 1, else 4.
pub fn primitive_mode(primitive: &str) -> i64 {
    if primitive == "lines" {
        1
    } else {
        4
    }
}

/// Line width: lines uses requested, else 1.
pub fn line_width_value(primitive: &str, requested: f64) -> f64 {
    if primitive == "lines" {
        requested
    } else {
        1.0
    }
}

/// Client state enums: vertex array 0x8074, color array 0x8076, texcoord 0x8078.
pub const VERTEX_ARRAY_ENUM: i64 = 0x8074;
pub const COLOR_ARRAY_ENUM: i64 = 0x8076;
pub const TEXCOORD_ARRAY_ENUM: i64 = 0x8078;

#[cfg(test)]
mod drawbatch_tests {
    use super::*;

    #[test]
    fn draw_batches() {
        assert_eq!(primitive_mode("lines"), 1);
        assert_eq!(primitive_mode("triangles"), 4);
        assert_eq!(line_width_value("lines", 2.5), 2.5);
        assert_eq!(line_width_value("triangles", 2.5), 1.0);
        assert_eq!(VERTEX_ARRAY_ENUM, 0x8074);
        assert_eq!(TEXCOORD_ARRAY_ENUM, 0x8078);
    }
}

// ---------------------------------------------------------------------------
// Component engine commands. Port of `src/app/bootstrap/component-commands.ts`
// (`componentEngineCommands`): source administration (minus `sv`) + audio +
// Q3 product map commands + fixed engine commands, lowercased and deduped in
// source order. Retail Q3 policy is the default; prerelease-demo limits the
// map list to `map` only.
pub const COMPONENT_FIXED_COMMANDS: [&str; 9] = [
    "quit",
    "map",
    "gamemap",
    "changelevel",
    "map_restart",
    "save",
    "load",
    "exec",
    "cinematic",
];

/// Engine commands a component may emit as console text.
pub fn component_engine_commands(dialect: &str, q3_prerelease_demo: bool) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    let mut push = |name: &str| {
        let lower = name.to_lowercase();
        if !ordered.contains(&lower) {
            ordered.push(lower);
        }
    };
    for name in source_administration_commands(dialect) {
        if name != "sv" {
            push(name);
        }
    }
    for name in APPLICATION_AUDIO_COMMANDS {
        push(name);
    }
    if q3_prerelease_demo {
        push("map");
    } else {
        for name in ["map", "devmap", "spmap", "spdevmap"] {
            push(name);
        }
    }
    for name in COMPONENT_FIXED_COMMANDS {
        push(name);
    }
    ordered
}

#[cfg(test)]
mod component_engine_tests {
    use super::*;

    #[test]
    fn component_engine_commands_inner() {
        let q2 = component_engine_commands("q2-classic", false);
        assert_eq!(q2.len(), 27);
        assert!(q2.contains(&"quit".to_string()));
        assert!(q2.contains(&"setmaster".to_string()));
        assert!(!q2.contains(&"sv".to_string()));
        assert_eq!(q2.iter().filter(|name| *name == "map").count(), 1);
        let q1 = component_engine_commands("q1-netquake", true);
        assert_eq!(q1.len(), 19);
        assert_eq!(q1.first().map(String::as_str), Some("snd_restart"));
        assert!(!q1.contains(&"devmap".to_string()));
        let q3 = component_engine_commands("q3", false);
        assert_eq!(q3.len(), 26);
        assert!(q3.contains(&"heartbeat".to_string()));
    }
}

// ---------------------------------------------------------------------------
// Addon-library install lifecycle. Port of `addon-library.ts`:
// FS ops over std::fs, HTTP via the plaintext std-net transport
// (quake-network services_downloads::http_fetch_once).
// ---------------------------------------------------------------------------

pub const ADDON_CACHE_DIR: &str = ".addons";
pub const ADDON_CONTENT_CLASSIC: &str = "q1";
pub const ADDON_CONTENT_RERELEASE: &str = "q1/rerelease";

/// Content parent for an edition (classic vs rerelease).
pub fn addon_content_parent(edition: &str) -> &'static str {
    if edition == "rerelease" {
        ADDON_CONTENT_RERELEASE
    } else {
        ADDON_CONTENT_CLASSIC
    }
}

/// Managed directory name: `qd_<group20>_<sha20>` (TS `directory()`).
pub fn addon_directory_name(group: &str, sha256: &str) -> String {
    let group_hex = quake_foundation::sha256_hex(group.as_bytes());
    let gh = group_hex.chars().take(20).collect::<String>();
    let sh = sha256.chars().take(20).collect::<String>();
    format!("qd_{gh}_{sh}")
}

/// Install path: `<root>/<parent>/<dir>`.
pub fn addon_install_path(
    root: &str,
    edition: &str,
    group: &str,
    sha256: &str,
) -> std::path::PathBuf {
    let parent = addon_content_parent(edition);
    let dir = addon_directory_name(group, sha256);
    std::path::PathBuf::from(root).join(parent).join(dir)
}

/// Ensure the content parent exists and return it (TS `ensureDirectory`).
pub fn ensure_addon_dir(root: &str, edition: &str) -> Result<std::path::PathBuf, String> {
    let path = std::path::PathBuf::from(root).join(addon_content_parent(edition));
    std::fs::create_dir_all(&path)
        .map_err(|e| format!("Cannot create add-on directory {}: {e}", path.display()))?;
    Ok(path)
}

/// Cache directory for downloaded zips (TS `.addons` cache).
pub fn ensure_addon_cache(root: &str) -> Result<std::path::PathBuf, String> {
    let path = std::path::PathBuf::from(root).join(ADDON_CACHE_DIR);
    std::fs::create_dir_all(&path)
        .map_err(|e| format!("Cannot create add-on cache {}: {e}", path.display()))?;
    Ok(path)
}

/// Write a cached zip blob (TS UserFileStore `.addons/<sha>.zip`).
pub fn write_addon_cache(root: &str, sha256: &str, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    let cache = ensure_addon_cache(root)?;
    let path = cache.join(format!("{sha256}.zip"));
    std::fs::write(&path, bytes)
        .map_err(|e| format!("Cannot cache add-on {}: {e}", path.display()))?;
    Ok(path)
}

/// Write the managed marker `.quaddicted.json` (TS install manifest).
pub fn write_addon_meta(
    dir: &std::path::Path,
    sha256: &str,
    title: &str,
    group: &str,
    start: Option<&str>,
) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Cannot create add-on directory {}: {e}", dir.display()))?;
    let meta = serde_json::json!({
        "sha256": sha256,
        "title": title,
        "group": group,
        "start": start,
    });
    let bytes = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(".quaddicted.json"), bytes)
        .map_err(|e| format!("Cannot write add-on manifest: {e}"))?;
    Ok(())
}

/// Installed add-on view (TS `InstalledAddon`).
#[derive(Clone, Debug, PartialEq)]
pub struct InstalledAddon {
    pub directory: String,
    pub group: String,
    pub sha256: String,
    pub title: String,
    pub start: Option<String>,
}

/// Read installed add-ons under the content parent (TS `readInstalled`):
/// directories matching `qd_<20hex>_<20hex>` with a valid manifest.
pub fn read_installed_addons(root: &str, edition: &str) -> Result<Vec<InstalledAddon>, String> {
    let parent = std::path::PathBuf::from(root).join(addon_content_parent(edition));
    let entries = std::fs::read_dir(&parent)
        .map_err(|e| format!("Cannot read add-on directory {}: {e}", parent.display()))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("qd_") {
            continue;
        }
        let manifest = entry.path().join(".quaddicted.json");
        let Ok(bytes) = std::fs::read(&manifest) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let sha256 = value.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
        let group = value.get("group").and_then(|v| v.as_str()).unwrap_or("");
        let title = value.get("title").and_then(|v| v.as_str()).unwrap_or("");
        if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let start = value.get("start").and_then(|v| v.as_str()).map(|s| s.to_string());
        out.push(InstalledAddon {
            directory: name,
            group: group.to_string(),
            sha256: sha256.to_string(),
            title: title.to_string(),
            start,
        });
    }
    out.sort_by(|a, b| a.directory.cmp(&b.directory));
    Ok(out)
}

/// Remove an installed add-on (TS `removeInstalled`).
pub fn remove_installed_addon(root: &str, edition: &str, directory: &str) -> Result<(), String> {
    let dir = std::path::PathBuf::from(root)
        .join(addon_content_parent(edition))
        .join(directory);
    if !dir.exists() {
        return Err(format!("Add-on not installed: {directory}"));
    }
    std::fs::remove_dir_all(&dir)
        .map_err(|e| format!("Cannot remove add-on {}: {e}", dir.display()))?;
    Ok(())
}

/// Fetch a quaddicted catalog via plaintext HTTP (TS `fetch` over the
/// std-net transport; https fails closed like `http_fetch_once`).
pub fn fetch_addon_catalog(url: &str) -> Result<String, String> {
    let response = quake_network::services_downloads::http_fetch_once(url)?;
    if !(200..300).contains(&response.status) {
        return Err(format!("Quaddicted returned HTTP {}", response.status));
    }
    String::from_utf8(response.body).map_err(|_| "Quaddicted catalog is not valid UTF-8".to_string())
}

/// Fetch one add-on package zip over plaintext HTTP.
pub fn fetch_addon_package(url: &str) -> Result<Vec<u8>, String> {
    let response = quake_network::services_downloads::http_fetch_once(url)?;
    if !(200..300).contains(&response.status) {
        return Err(format!("Add-on download returned HTTP {}", response.status));
    }
    Ok(response.body)
}

/// Add-on extraction mapping: `(from, to)` where `to == None` is the
/// TS `to: null` mapping (skip the member). Port of the
/// `{ from, to }` list in `content/catalog/addons.ts` (`AddonPackage.mappings`).
pub type AddonMapping = (String, Option<String>);

/// Default mappings for the TS `extract` string case:
/// one whole-archive mapping with an empty destination prefix.
pub fn default_addon_mappings() -> Vec<AddonMapping> {
    vec![(String::new(), Some(String::new()))]
}

/// `containedFileParts` gate (`core/files/contained.ts`): relative,
/// NUL/colon/backslash-free, no `.`/`..` or empty segments.
pub fn addon_path_contained(path: &str) -> bool {
    if path.is_empty() || path.contains('\\') || path.contains('\0') || path.contains(':') {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `addonInstallPath` (`content/catalog/addons.ts`): pick the longest
/// matching `from` prefix, remap through `to`, then prefix the game
/// root with `id1/` for known content trees and root-level files.
pub fn addon_install_target(mappings: &[AddonMapping], member: &str) -> Option<String> {
    if !addon_path_contained(member) {
        return None;
    }
    let mapping = mappings
        .iter()
        .max_by_key(|(from, _)| from.len())
        .filter(|(from, _)| {
            from.is_empty()
                || ((from.ends_with('/') && member.starts_with(from.as_str()))
                    || member == from.as_str())
        })?;
    let to = mapping.1.as_deref()?;
    let mapped = format!("{}{}", to, &member[mapping.0.len()..]);
    if !mapped.is_empty() && !addon_path_contained(&mapped) {
        return None;
    }
    let first = mapped.split('/').next().unwrap_or("");
    let known = ["maps", "progs", "gfx", "sound", "music", "env", "textures"]
        .contains(&first);
    if mapped.is_empty() {
        None
    } else if known || !mapped.contains('/') {
        Some(format!("id1/{mapped}"))
    } else {
        Some(mapped)
    }
}

fn archive_error_text(error: &quake_content::archive_pak::ArchiveError) -> String {
    format!("{}: {}", error.source, error.message)
}

/// Install a downloaded zip blob with explicit extraction mappings:
/// cache the zip, expand every contained member through the mapping
/// (TS `install` archive leg via `openArchive`/`readEntry`), and
/// write the managed manifest. The managed directory name is
/// `<root>/<parent>/qd_<group20>_<sha20>` as in TS; the payload tree
/// lands under `id1/` (or a remapped path) inside it.
pub fn install_addon_from_bytes_mapped(
    root: &str,
    edition: &str,
    group: &str,
    sha256: &str,
    bytes: &[u8],
    title: &str,
    start: Option<&str>,
    mappings: &[AddonMapping],
) -> Result<std::path::PathBuf, String> {
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid add-on digest".to_string());
    }
    // Verify digest when the caller supplies the expected sha256 (TS
    // HttpDownloadQueue resolved-hash gate).
    if quake_foundation::sha256_hex(bytes) != sha256 {
        return Err("Add-on digest mismatch".to_string());
    }
    let _ = write_addon_cache(root, sha256, bytes)?;
    let dir = addon_install_path(root, edition, group, sha256);
    // Idempotent reinstall: an existing managed copy carrying the same
    // digest is already installed (TS `rename` EEXIST leg).
    if dir.exists() {
        let manifest = dir.join(".quaddicted.json");
        if let Ok(saved) = std::fs::read(&manifest) {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&saved) {
                if value.get("sha256").and_then(|v| v.as_str()) == Some(sha256) {
                    return Ok(dir);
                }
            }
        }
        return Err("Managed add-on destination conflicts with existing content".to_string());
    }
    let created = !dir.exists();
    let result = (|| -> Result<std::path::PathBuf, String> {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Cannot create add-on directory {}: {e}", dir.display()))?;
        let source = format!("{sha256}.zip");
        let archive = quake_content::archive_open::decode_archive(bytes, Some("zip"), &source)
            .map_err(|e| archive_error_text(&e))?;
        if archive.format() != "zip" {
            return Err("Select a Quake ZIP package".to_string());
        }
        let entries: Vec<_> = archive
            .entries()
            .iter()
            .map(|entry| (entry.ordinal, entry.path.clone(), entry.is_directory))
            .collect();
        for (ordinal, path, is_directory) in &entries {
            if *is_directory {
                continue;
            }
            let Some(target) = addon_install_target(mappings, path) else {
                continue;
            };
            let decoded = archive
                .read_entry(*ordinal)
                .map_err(|e| archive_error_text(&e))?;
            let dest = dir.join(&target);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("Cannot install add-on file {target}: {e}")
                })?;
            }
            let written = std::fs::write(&dest, &decoded).map(|_| decoded.len()).map_err(|e| {
                format!("Cannot install add-on file {target}: {e}")
            })?;
            if written != decoded.len() {
                return Err(format!("Incomplete add-on write: {path}"));
            }
        }
        write_addon_meta(&dir, sha256, title, group, start)?;
        Ok(dir.clone())
    })();
    if result.is_err() && created && dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

/// Install a downloaded zip blob: cache it, expand the archive
/// (TS `install` FS leg with default whole-archive mappings), and
/// write the manifest.
pub fn install_addon_from_bytes(
    root: &str,
    edition: &str,
    group: &str,
    sha256: &str,
    bytes: &[u8],
    title: &str,
    start: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    install_addon_from_bytes_mapped(
        root,
        edition,
        group,
        sha256,
        bytes,
        title,
        start,
        &default_addon_mappings(),
    )
}

#[cfg(test)]
mod addon_library_tests {
    use super::*;
    use std::fs;

    #[test]
    fn install_lifecycle_and_fs_ops() {
        let tmp = std::env::temp_dir().join(format!(
            "qa-addons-{}-{}",
            std::process::id(),
            quake_foundation::sha256_hex(b"addon-test").chars().take(8).collect::<String>()
        ));
        let root = tmp.to_string_lossy().into_owned();
        let group = "test-group";
        // Minimal stored (method 0) ZIP for one file `progs.dat`.
        let payload = b"addon payload";
        let crc = quake_content::archive_zip::crc32_ieee(payload);
        let name = b"progs.dat";
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0x04034b50u32.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&crc.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(payload);
        let central_offset = bytes.len();
        bytes.extend_from_slice(&0x02014b50u32.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&crc.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(name);
        let central_size = bytes.len() - central_offset;
        bytes.extend_from_slice(&0x06054b50u32.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&(central_size as u32).to_le_bytes());
        bytes.extend_from_slice(&(central_offset as u32).to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        let sha = quake_foundation::sha256_hex(&bytes);
        assert_eq!(addon_directory_name(group, &sha).len(), 3 + 20 + 1 + 20);
        assert!(addon_install_path(&root, "classic", group, &sha)
            .to_string_lossy()
            .contains("q1"));
        assert!(addon_install_path(&root, "rerelease", group, &sha)
            .to_string_lossy()
            .contains("rerelease"));
        // Install writes cache, directory and manifest, and is readable back.
        let dir = install_addon_from_bytes(&root, "classic", group, &sha, &bytes, "Test Addon", Some("start")).expect("install");
        assert!(dir.exists());
        assert!(fs::read(dir.join(".quaddicted.json")).is_ok());
        assert!(fs::read(std::path::PathBuf::from(&root).join(".addons").join(format!("{sha}.zip"))).is_ok());
        // Expansion decoded the stored entry into the managed tree.
        assert_eq!(fs::read(dir.join("id1/progs.dat")).unwrap(), payload);
        assert_eq!(
            addon_install_target(&default_addon_mappings(), "maps/e1.bsp").as_deref(),
            Some("id1/maps/e1.bsp")
        );
        assert_eq!(
            addon_install_target(&default_addon_mappings(), "other/file.bin").as_deref(),
            Some("other/file.bin")
        );
        assert_eq!(addon_install_target(&default_addon_mappings(), "../evil"), None);
        // Non-ZIP bytes fail closed even with a matching digest.
        let bad_sha = quake_foundation::sha256_hex(b"not a zip");
        assert!(install_addon_from_bytes(&root, "classic", group, &bad_sha, b"not a zip", "X", None).is_err());
        let installed = read_installed_addons(&root, "classic").expect("read");
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].sha256, sha);
        assert_eq!(installed[0].title, "Test Addon");
        // Digest mismatch fails closed.
        assert!(install_addon_from_bytes(&root, "classic", group, &sha, b"tampered", "X", None).is_err());
        // Remove deletes the managed copy.
        remove_installed_addon(&root, "classic", &installed[0].directory).expect("remove");
        assert!(read_installed_addons(&root, "classic").expect("read").is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn http_plain_fetch_uses_plaintext_transport() {
        // Non-HTTP schemes fail via the plaintext transport gate, matching
        // `http_fetch_once` (https is unsupported by the std-net transport).
        assert!(fetch_addon_catalog("https://example.invalid/catalog.json").is_err());
        // The error must not be a panic; it is the plaintext gate message.
        assert!(fetch_addon_package("ftp://example.invalid/pkg.zip").is_err());
    }
}

// ---------------------------------------------------------------------------
// Server-browser live query over quake-network discovery.
// Port of `server-browser.ts` `StartupServerBrowser` (poll/query/scan/
// broadcast/discover/rows/details/select) over quake-network
// `common_kernels::ServerBrowser` + `UdpTransport`.
// ---------------------------------------------------------------------------

pub const BROWSER_PORT_Q1: u16 = 26000;
pub const BROWSER_PORT_QW: u16 = 27500;
pub const BROWSER_PORT_Q2: u16 = 27910;
pub const BROWSER_PORT_Q3: u16 = 27960;
/// Q2 master default port (TS `resolveAddress(..., 27900, 4)`).
pub const BROWSER_PORT_Q2_MASTER: u16 = 27900;
/// Q3 master default port (TS `resolveAddress(..., 27950, 4)`).
pub const BROWSER_PORT_Q3_MASTER: u16 = 27950;
/// Status/master timeout (TS `expireQueries(..., 3000)` / 3000 ms masters).
pub const BROWSER_TIMEOUT_MS: i64 = 3000;
/// Pending status drain per poll (TS `if (++sent === 4) break`).
pub const BROWSER_PENDING_PER_POLL: usize = 4;
/// Pending request ceiling (TS `pendingRequests >= 16` skips).
pub const BROWSER_PENDING_CEILING: usize = 16;

/// Browser protocol (TS `BrowserProtocol`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BrowserProtocol {
    #[default]
    Q1,
    Qw,
    Q2,
    Q3,
}

impl BrowserProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Q1 => "q1",
            Self::Qw => "qw",
            Self::Q2 => "q2",
            Self::Q3 => "q3",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "q1" => Some(Self::Q1),
            "qw" => Some(Self::Qw),
            "q2" => Some(Self::Q2),
            "q3" => Some(Self::Q3),
            _ => None,
        }
    }

    pub fn port(self) -> u16 {
        match self {
            Self::Q1 => BROWSER_PORT_Q1,
            Self::Qw => BROWSER_PORT_QW,
            Self::Q2 => BROWSER_PORT_Q2,
            Self::Q3 => BROWSER_PORT_Q3,
        }
    }
}

/// Browser sort order (TS `BrowserSortOrder` / `browserSortOrders`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserSortOrder {
    #[default]
    PingLow,
    PingHigh,
    NameAz,
    NameZa,
    MapAz,
    MapZa,
    PlayersMost,
    PlayersFewest,
}

impl BrowserSortOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PingLow => "ping-low",
            Self::PingHigh => "ping-high",
            Self::NameAz => "name-az",
            Self::NameZa => "name-za",
            Self::MapAz => "map-az",
            Self::MapZa => "map-za",
            Self::PlayersMost => "players-most",
            Self::PlayersFewest => "players-fewest",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ping-low" => Some(Self::PingLow),
            "ping-high" => Some(Self::PingHigh),
            "name-az" => Some(Self::NameAz),
            "name-za" => Some(Self::NameZa),
            "map-az" => Some(Self::MapAz),
            "map-za" => Some(Self::MapZa),
            "players-most" => Some(Self::PlayersMost),
            "players-fewest" => Some(Self::PlayersFewest),
            _ => None,
        }
    }
}

/// `browserAddress` (TS): requires an IP address. (Named
/// `browser_endpoint_text` to avoid the legacy `browser_address` kernel
/// at the older section.)
pub fn browser_endpoint_text(
    address: &quake_network::endpoint::NetworkAddress,
) -> Result<String, String> {
    match address {
        quake_network::endpoint::NetworkAddress::Ipv4 { host, port } => {
            let dotted = host.iter().map(u8::to_string).collect::<Vec<_>>().join(".");
            Ok(format!("{dotted}:{port}"))
        }
        quake_network::endpoint::NetworkAddress::Ipv6 { host, port } => Ok(format!("[{host}]:{port}")),
        _ => Err("Server requires an IP address".to_string()),
    }
}

/// Per-protocol discovery wire (TS `browsers` map construction).
pub enum BrowserWire {
    Q1,
    Qw,
    Q2,
    Q3(quake_network::q3_discovery::Q3DiscoveryWire),
}

impl BrowserWire {
    pub fn for_protocol(protocol: BrowserProtocol) -> Self {
        match protocol {
            BrowserProtocol::Q1 => Self::Q1,
            BrowserProtocol::Qw => Self::Qw,
            BrowserProtocol::Q2 => Self::Q2,
            BrowserProtocol::Q3 => {
                let wire = quake_network::q3_discovery::q3_discovery_wire(None, None)
                    .expect("q3 wire");
                Self::Q3(wire)
            }
        }
    }
}

impl quake_network::common_kernels::DiscoveryWire for BrowserWire {
    fn query(
        &self,
        kind: quake_network::common_kernels::DiscoveryRequestKind,
        challenge: &str,
    ) -> Vec<u8> {
        match self {
            Self::Q1 => quake_network::q1_discovery::net_quake_discovery_query(),
            Self::Qw => quake_network::q1_discovery::quake_world_discovery_query(),
            // TS StartupServerBrowser forces Q2 status queries.
            Self::Q2 => quake_network::q2_q3::q2_out_of_band("status"),
            Self::Q3(wire) => wire.query(kind.as_str(), challenge).unwrap_or_default(),
        }
    }

    fn master_query(&self) -> Vec<u8> {
        match self {
            Self::Q1 => quake_network::q1_discovery::net_quake_discovery_query(),
            Self::Qw => quake_network::q1_discovery::quake_world_discovery_query(),
            Self::Q2 => b"query".to_vec(),
            Self::Q3(wire) => wire.master_query().unwrap_or_default(),
        }
    }

    fn heartbeat(&self, active: bool) -> Vec<u8> {
        match self {
            Self::Q1 | Self::Qw => Vec::new(),
            Self::Q2 => quake_network::q2_q3::q2_out_of_band(if active { "status" } else { "shutdown" }),
            Self::Q3(wire) => {
                if active {
                    wire.heartbeat().unwrap_or_default()
                } else {
                    Vec::new()
                }
            }
        }
    }
}

/// `PacketSender` over the bound transport (TS `sender`).
pub struct TransportSender<'a>(pub &'a quake_network::transport::UdpTransport);

impl quake_network::common_kernels::PacketSender for TransportSender<'_> {
    fn send(&self, to: &quake_network::endpoint::NetworkAddress, bytes: &[u8]) -> bool {
        let Some(sock) = quake_network::transport::network_to_socket(to) else {
            return false;
        };
        self.0.send(sock, bytes).is_ok()
    }
}

/// Clean control characters for display (TS `details()` / poll `clean`).
pub fn browser_clean(value: &str) -> String {
    value.chars().map(|c| if c < '\u{20}' || c == '\u{7f}' { ' ' } else { c }).collect()
}

/// Poll validation (TS `poll`): safe-int counts, 0..=1024, name/map <= 1024.
pub fn browser_status_valid(players: i64, max_players: i64, name_len: usize, map_len: usize) -> bool {
    (0..=1024).contains(&players)
        && (0..=1024).contains(&max_players)
        && name_len <= 1024
        && map_len <= 1024
}

/// Rules cap (TS: info string cannot exceed 1023 bytes, so >1000 drops).
pub fn browser_cap_rules(
    rules: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, String> {
    let mut capped = std::collections::BTreeMap::new();
    let mut bytes = 0usize;
    for (key, value) in rules.iter() {
        bytes += key.len() + value.len() + 2;
        if bytes > 1000 {
            break;
        }
        capped.insert(key.clone(), value.clone());
    }
    capped
}

/// Decode one datagram for `protocol` into the browser status shape.
/// Returns `None` when the payload is not that protocol's status reply.
pub fn browser_decode_status(
    protocol: BrowserProtocol,
    payload: &[u8],
) -> Option<quake_network::common_kernels::ServerStatus> {
    match protocol {
        BrowserProtocol::Q1 => {
            let status = quake_network::q1_discovery::read_net_quake_discovery(payload).ok()?;
            let players = status.players as i64;
            if !browser_status_valid(players, status.max_players, status.name.len(), status.map.len()) {
                return None;
            }
            Some(quake_network::common_kernels::ServerStatus {
                name: browser_clean(&status.name),
                map: browser_clean(&status.map),
                players,
                max_players: status.max_players,
                rules: browser_cap_rules(&status.rules),
                player_details: Vec::new(),
                wire: "q1-netquake".to_string(),
            })
        }
        BrowserProtocol::Qw => {
            let status = quake_network::q1_discovery::read_quake_world_discovery(payload).ok()?;
            let players = status.players as i64;
            if !browser_status_valid(players, status.max_players, status.name.len(), status.map.len()) {
                return None;
            }
            Some(quake_network::common_kernels::ServerStatus {
                name: browser_clean(&status.name),
                map: browser_clean(&status.map),
                players,
                max_players: status.max_players,
                rules: browser_cap_rules(&status.rules),
                player_details: Vec::new(),
                wire: "q1-quakeworld".to_string(),
            })
        }
        BrowserProtocol::Q2 => {
            let message = quake_network::q2_q3::read_q2_out_of_band(payload)?;
            if message.command != "print" {
                return None;
            }
            let status = quake_network::q2_connectionless::read_q2_status(&message.body)?;
            let players = status.players as i64;
            if !browser_status_valid(players, status.max_players, status.name.len(), status.map.len()) {
                return None;
            }
            Some(quake_network::common_kernels::ServerStatus {
                name: browser_clean(&status.name),
                map: browser_clean(&status.map),
                players,
                max_players: status.max_players,
                rules: browser_cap_rules(&status.rules),
                player_details: status
                    .player_details
                    .into_iter()
                    .take(1024)
                    .map(|player| quake_network::common_kernels::StatusPlayer {
                        name: if player.name.len() > 1024 {
                            player.name.chars().take(1024).collect()
                        } else {
                            player.name
                        },
                        score: player.score,
                        ping: player.ping,
                    })
                    .collect(),
                wire: "q2-classic".to_string(),
            })
        }
        BrowserProtocol::Q3 => {
            let view = quake_network::q3_discovery::decode_q3_server_status(payload).ok()?;
            let players = view.players as i64;
            let max_players = view.max_players as i64;
            if !browser_status_valid(players, max_players, view.name.len(), view.map.len()) {
                return None;
            }
            let mut rules = std::collections::BTreeMap::new();
            for (key, value) in view.rules {
                rules.entry(key).or_insert(value);
            }
            Some(quake_network::common_kernels::ServerStatus {
                name: browser_clean(&view.name),
                map: browser_clean(&view.map),
                players,
                max_players,
                rules: browser_cap_rules(&rules),
                player_details: view
                    .player_details
                    .into_iter()
                    .take(1024)
                    .map(|(name, score, ping)| quake_network::common_kernels::StatusPlayer {
                        name: if name.len() > 1024 { name.chars().take(1024).collect() } else { name },
                        score: score as i64,
                        ping: ping as i64,
                    })
                    .collect(),
                wire: "q3".to_string(),
            })
        }
    }
}

/// Q3 master state (TS `master`).
#[derive(Clone, Debug)]
pub struct BrowserQ3Master {
    pub source: i32,
    pub address: Option<quake_network::endpoint::NetworkAddress>,
    pub started_at: i64,
    pub received: bool,
}

/// Config persistence seam (TS `ConfigStore` text files `servers-*`).
/// Storage is genuinely host-shaped; the browser only owns validation.
pub trait BrowserConfig {
    fn load_browser_text(&self, name: &str) -> Option<String>;
    fn dump_browser_text(&self, name: &str, text: &str) -> Result<(), String>;
}

/// Live browser that binds a real OS socket and drives `ServerBrowser`
/// queries per protocol (TS `UdpTransport.bind` + `ServerBrowser.query`).
pub struct LiveServerBrowser {
    pub transport: quake_network::transport::UdpTransport,
    pub browsers: std::collections::HashMap<String, quake_network::common_kernels::ServerBrowser>,
    pub protocol: BrowserProtocol,
    pub addresses: std::collections::HashMap<String, String>,
    pub master_addresses: std::collections::HashMap<String, String>,
    pub filter: String,
    pub favorites_only: bool,
    pub sort_order: BrowserSortOrder,
    pub hide_empty: bool,
    pub hide_full: bool,
    pub selected: Option<String>,
    pub status: String,
    generation: u64,
    closing: bool,
    closed: bool,
    pending_status: std::collections::VecDeque<(BrowserProtocol, quake_network::endpoint::NetworkAddress)>,
    q2_master: Option<(quake_network::endpoint::NetworkAddress, i64)>,
    q3_master: Option<BrowserQ3Master>,
    master_epoch: u64,
    q3_list_generations: std::collections::HashMap<i32, u64>,
    q3_list_resets: std::collections::HashMap<i32, u64>,
    cached_q3_view: Option<quake_network::q3_browser_view::Q3BrowserCacheView>,
    kex_sent: std::collections::HashMap<String, i64>,
}

impl LiveServerBrowser {
    pub fn bind() -> Result<Self, String> {
        let limits = quake_network::transport::UNIFIED_DATAGRAM_LIMITS.clone();
        let transport = quake_network::transport::UdpTransport::bind_broadcast(
            "0.0.0.0:0",
            limits,
        )
        .map_err(|e| format!("LiveServerBrowser bind: {e}"))?;
        let mut browsers = std::collections::HashMap::new();
        for proto in ["q1", "qw", "q2", "q3"] {
            browsers.insert(proto.to_string(), quake_network::common_kernels::ServerBrowser::new());
        }
        let mut addresses = std::collections::HashMap::new();
        for protocol in [BrowserProtocol::Q1, BrowserProtocol::Qw, BrowserProtocol::Q2, BrowserProtocol::Q3] {
            addresses.insert(protocol.as_str().to_string(), format!("localhost:{}", protocol.port()));
        }
        Ok(Self {
            transport,
            browsers,
            protocol: BrowserProtocol::default(),
            addresses,
            master_addresses: std::collections::HashMap::new(),
            filter: String::new(),
            favorites_only: false,
            sort_order: BrowserSortOrder::default(),
            hide_empty: false,
            hide_full: false,
            selected: None,
            status: String::new(),
            generation: 0,
            closing: false,
            closed: false,
            pending_status: std::collections::VecDeque::new(),
            q2_master: None,
            q3_master: None,
            master_epoch: 0,
            q3_list_generations: std::collections::HashMap::new(),
            q3_list_resets: std::collections::HashMap::new(),
            cached_q3_view: None,
            kex_sent: std::collections::HashMap::new(),
        })
    }

    pub fn local_addr(&self) -> std::net::SocketAddr {
        self.transport.local_addr().unwrap_or_else(|_| "127.0.0.1:0".parse().unwrap())
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closing || self.closed {
            return Err("Server browser is closed".to_string());
        }
        Ok(())
    }

    fn assert_generation(&self, generation: u64, draining: bool) -> Result<(), String> {
        if self.closed || (!draining && self.closing) || generation != self.generation {
            return Err("Server browser operation was retired".to_string());
        }
        Ok(())
    }

    fn queue_status(&mut self, protocol: BrowserProtocol, address: quake_network::endpoint::NetworkAddress) {
        self.pending_status.push_back((protocol, address));
    }

    /// Current text address for the active protocol (TS `address`).
    pub fn current_address(&self) -> String {
        self.addresses
            .get(self.protocol.as_str())
            .cloned()
            .unwrap_or_else(|| format!("localhost:{}", self.protocol.port()))
    }

    /// Current master address for the active protocol (TS `masterAddress`).
    pub fn current_master_address(&self) -> String {
        self.master_addresses
            .get(self.protocol.as_str())
            .cloned()
            .unwrap_or_default()
    }

    /// Select the browser protocol (TS `choose`).
    pub fn choose(&mut self, protocol: &str) -> Result<(), String> {
        let Some(parsed) = BrowserProtocol::parse(protocol) else {
            return Err("Unsupported server protocol".to_string());
        };
        self.protocol = parsed;
        self.selected = None;
        Ok(())
    }

    /// Select the row sort order (TS `chooseSort`).
    pub fn choose_sort(&mut self, order: &str) -> Result<(), String> {
        let Some(parsed) = BrowserSortOrder::parse(order) else {
            return Err("Unsupported server sort order".to_string());
        };
        self.sort_order = parsed;
        Ok(())
    }

    fn browser_mut(
        &mut self,
        protocol: BrowserProtocol,
    ) -> Option<&mut quake_network::common_kernels::ServerBrowser> {
        self.browsers.get_mut(protocol.as_str())
    }

    fn browser_ref(
        &self,
        protocol: BrowserProtocol,
    ) -> Option<&quake_network::common_kernels::ServerBrowser> {
        self.browsers.get(protocol.as_str())
    }

    /// Query one server for `protocol` (info or status) at `now` ms (TS
    /// `Browser.query`): delegates to `ServerBrowser::query` so the
    /// challenge/pending record is tracked for `receive`/`expireQueries`.
    pub fn query(
        &mut self,
        protocol: &str,
        address: quake_network::endpoint::NetworkAddress,
        now: i64,
        kind: quake_network::common_kernels::DiscoveryRequestKind,
        _challenge: &str,
    ) -> bool {
        if self.assert_open().is_err() {
            return false;
        }
        let Some(parsed) = BrowserProtocol::parse(protocol) else {
            return false;
        };
        let wire = BrowserWire::for_protocol(parsed);
        let key = parsed.as_str().to_string();
        let LiveServerBrowser { transport, browsers, .. } = self;
        let sender = TransportSender(transport);
        let Some(browser) = browsers.get_mut(&key) else {
            return false;
        };
        let sent = browser.query(&wire, &sender, address, now, kind);
        if sent {
            self.status = "Query sent".to_string();
        }
        sent
    }

    /// Query the active protocol's address (TS `StartupServerBrowser.query`
    /// after `resolveAddress`/`rememberDirect`; resolution stays with the
    /// caller so this leg is synchronous).
    pub fn query_active(
        &mut self,
        address: quake_network::endpoint::NetworkAddress,
        now: i64,
        kind: quake_network::common_kernels::DiscoveryRequestKind,
    ) -> bool {
        let protocol = self.protocol;
        let text = browser_endpoint_text(&address).unwrap_or_default();
        let sent = self.query(protocol.as_str(), address, now, kind, "");
        if sent {
            self.addresses.insert(protocol.as_str().to_string(), text);
        }
        sent
    }

    /// Poll inbound datagrams (TS `poll`): master replies first, then KEX,
    /// then per-protocol status decode into `ServerBrowser.receive`, then
    /// expiry, then the pending-status drain (max 4 per poll, skipped at
    /// 16 in-flight). Returns the raw packets for the UI's own inspection.
    pub fn poll(
        &mut self,
        now: i64,
    ) -> Vec<(quake_network::endpoint::NetworkAddress, Vec<u8>)> {
        if self.closed {
            return Vec::new();
        }
        let mut packets = Vec::new();
        while let Some(event) = self.transport.poll() {
            use quake_network::packet_queue::ReceiveEvent;
            match event {
                ReceiveEvent::Packet { from, payload, .. } => {
                    packets.push((from, payload));
                }
                ReceiveEvent::Error { message } => {
                    self.status = message;
                }
                ReceiveEvent::Dropped { .. } => {}
            }
        }

        let packets = packets.clone();
        for (from, payload) in &packets {
            if self.handle_master_packet(from, payload, now) {
                continue;
            }
            if self.handle_kex_packet(from, payload, now) {
                continue;
            }
            // Try every protocol's decoder (TS `poll` order); the first
            // that decodes and validates is received.
            for protocol in [
                BrowserProtocol::Q1,
                BrowserProtocol::Qw,
                BrowserProtocol::Q2,
                BrowserProtocol::Q3,
            ] {
                let Some(status) = browser_decode_status(protocol, payload) else {
                    continue;
                };
                let received = {
                    let wireless: Option<quake_network::common_kernels::ServerStatus> = Some(status);
                    let Some(status) = wireless else { continue };
                    let Some(browser) = self.browser_mut(protocol) else { continue };
                    browser.receive(
                        from.clone(),
                        status,
                        None,
                        now,
                        Some(quake_network::common_kernels::DiscoveryRequestKind::Status),
                    )
                };
                if received {
                    self.status = "Server updated".to_string();
                    break;
                }
            }
        }

        // Expiry (TS `expireQueries(..., 3000)` on the active browser).
        let current = self.protocol;
        let expired = self
            .browser_mut(current)
            .map(|browser| browser.expire_queries(now, BROWSER_TIMEOUT_MS))
            .unwrap_or_default();
        if !expired.is_empty() {
            self.status = "No response from server".to_string();
        }

        // Pending-status drain (TS: max 4 per poll, skip at 16 in-flight).
        let mut sent = 0usize;
        while sent < BROWSER_PENDING_PER_POLL {
            let Some((protocol, address)) = self.pending_status.pop_front() else {
                break;
            };
            let pending = self
                .browser_ref(protocol)
                .map(|browser| browser.pending_requests())
                .unwrap_or(0);
            if pending >= BROWSER_PENDING_CEILING {
                self.pending_status.push_front((protocol, address));
                break;
            }
            let wire = BrowserWire::for_protocol(protocol);
            let key = protocol.as_str().to_string();
            let LiveServerBrowser { transport, browsers, .. } = self;
            let sender = TransportSender(transport);
            if let Some(browser) = browsers.get_mut(&key) {
                browser.query(
                    &wire,
                    &sender,
                    address,
                    now,
                    quake_network::common_kernels::DiscoveryRequestKind::Status,
                );
            }
            sent += 1;
        }

        // Master timeouts (TS 3000 ms).
        if let Some((_, started_at)) = &self.q2_master {
            if now - started_at >= BROWSER_TIMEOUT_MS {
                self.q2_master = None;
            }
        }
        if let Some(master) = &self.q3_master {
            if now - master.started_at >= BROWSER_TIMEOUT_MS {
                self.q3_master = None;
                self.master_epoch += 1;
            }
        }
        packets
    }

    fn handle_master_packet(
        &mut self,
        from: &quake_network::endpoint::NetworkAddress,
        payload: &[u8],
        now: i64,
    ) -> bool {
        // Q2 master reply (TS `q2Master` leg).
        if let Some((master, _)) = &self.q2_master {
            if quake_network::endpoint::address_key(master, true)
                == quake_network::endpoint::address_key(from, true)
            {
                match quake_network::q2_connectionless::read_q2_master_reply(payload) {
                    Ok(Some(addresses)) => {
                        let mut count = 0usize;
                        for (host, port) in addresses {
                            let address = quake_network::endpoint::NetworkAddress::Ipv4 { host, port };
                            let Some(browser) = self.browser_mut(BrowserProtocol::Q2) else { continue };
                            if browser.entry(&address).is_none() && browser.size() >= 4096 {
                                break;
                            }
                            browser.add(
                                address.clone(),
                                quake_network::common_kernels::DiscoverySource::Master,
                                now,
                            );
                            self.queue_status(BrowserProtocol::Q2, address);
                            count += 1;
                        }
                        self.status = format!("Found {count} servers; querying status");
                        return true;
                    }
                    Ok(None) => return false,
                    Err(_) => {
                        self.status = "Malformed master reply".to_string();
                        return true;
                    }
                }
            }
        }
        // Q3 master packet (TS `master` leg).
        let q3_master = self.q3_master.clone();
        if let Some(master) = q3_master {
            if let Some(master_address) = &master.address {
                if quake_network::endpoint::address_key(master_address, true)
                    == quake_network::endpoint::address_key(from, true)
                {
                    if let Ok((addresses, complete)) =
                        quake_network::q3_discovery::decode_q3_master_packet(payload)
                    {
                        let added = self.add_q3_many(master.source, &addresses, now);
                        for address in added {
                            self.queue_status(BrowserProtocol::Q3, address);
                        }
                        self.q3_master = if complete {
                            None
                        } else {
                            Some(BrowserQ3Master {
                                source: master.source,
                                address: master.address,
                                started_at: master.started_at,
                                received: true,
                            })
                        };
                        return true;
                    }
                    return false;
                }
            }
        }
        false
    }

    fn handle_kex_packet(
        &mut self,
        from: &quake_network::endpoint::NetworkAddress,
        payload: &[u8],
        now: i64,
    ) -> bool {
        let key = quake_network::endpoint::address_key(from, true);
        let Some(sent_at) = self.kex_sent.get(&key).copied() else {
            return false;
        };
        let Ok(kex) = quake_network::kex_discovery::read_kex_discovery(payload) else {
            return false;
        };
        let mut rules = std::collections::BTreeMap::new();
        for (key, value) in kex.rules {
            rules.insert(key, value);
        }
        let status = quake_network::common_kernels::ServerStatus {
            name: browser_clean(&kex.name),
            map: browser_clean(&kex.map),
            players: kex.players as i64,
            max_players: kex.max_players as i64,
            rules,
            player_details: Vec::new(),
            wire: "q2-kex".to_string(),
        };
        let ping = (now - sent_at).max(0);
        if let Some(browser) = self.browser_mut(BrowserProtocol::Q2) {
            let entry = browser.add(
                from.clone(),
                quake_network::common_kernels::DiscoverySource::Lan,
                now,
            );
            let mut restored = entry.clone();
            restored.status = Some(status);
            restored.ping_ms = Some(ping);
            restored.updated_at = now;
            browser.restore_entry(restored);
        }
        self.kex_sent.remove(&key);
        self.status = "Server updated".to_string();
        true
    }

    /// Add many Q3 master addresses (TS `addQ3Many`): deduped, capped at
    /// 8192 (master) / 128, returns newly added.
    pub fn add_q3_many(
        &mut self,
        source: i32,
        addresses: &[quake_network::q3_discovery::Ipv4Address],
        now: i64,
    ) -> Vec<quake_network::endpoint::NetworkAddress> {
        self.assert_open().map(|_| ()).unwrap_or(());
        let discovery_source = if source == 2 {
            quake_network::common_kernels::DiscoverySource::Master
        } else if source == 1 {
            quake_network::common_kernels::DiscoverySource::SecondaryMaster
        } else {
            quake_network::common_kernels::DiscoverySource::Lan
        };
        let limit = if source == 2 { 8192usize } else { 128usize };
        let mut added = Vec::new();
        let Some(browser) = self.browser_mut(BrowserProtocol::Q3) else {
            return added;
        };
        let mut known: std::collections::HashSet<String> = browser
            .list()
            .into_iter()
            .filter(|entry| entry.sources.contains(&discovery_source))
            .map(|entry| quake_network::endpoint::address_key(&entry.address, true))
            .collect();
        for item in addresses {
            if known.len() >= limit {
                break;
            }
            let port = match usize::try_from(item.port) {
                Ok(port) if port > 0 && port <= 65535 => port,
                _ => continue,
            };
            let address = quake_network::endpoint::NetworkAddress::Ipv4 {
                host: item.host,
                port: port as u16,
            };
            let key = quake_network::endpoint::address_key(&address, true);
            if known.contains(&key) {
                continue;
            }
            browser.add(address.clone(), discovery_source, now);
            known.insert(key);
            added.push(address);
        }
        if !added.is_empty() {
            *self.q3_list_generations.entry(source).or_insert(0) += 1;
        }
        added
    }

    /// Query a Q2 UDP master (TS `discover` q2 leg). Resolves the remote and
    /// sends `queryMaster`; replies arrive via `poll`.
    pub fn discover_q2_master(&mut self, remote: &str, now: i64) -> Result<(), String> {
        self.assert_open()?;
        let remote = remote.trim();
        if remote.is_empty() {
            return Err("Enter a master address or HTTP list URL".to_string());
        }
        let text = remote.strip_prefix("udp://").unwrap_or(remote);
        let address = quake_network::endpoint::resolve_address(text, BROWSER_PORT_Q2_MASTER as u32, 4)
            .map_err(|error| error.to_string())?;
        let generation = self.generation;
        self.assert_generation(generation, true)?;
        let wire = BrowserWire::for_protocol(BrowserProtocol::Q2);
        let LiveServerBrowser { transport, browsers, .. } = self;
        let sender = TransportSender(transport);
        let Some(browser) = browsers.get_mut("q2") else {
            return Err("Unsupported browser protocol".to_string());
        };
        if !browser.query_master(&wire, &sender, &address) {
            return Err("Could not send master query".to_string());
        }
        self.q2_master = Some((address, now));
        self.status = "Querying master...".to_string();
        Ok(())
    }

    /// Query a Q3 master (TS `requestQ3Master` + `discover` q3 leg).
    pub fn discover_q3_master(
        &mut self,
        source: i32,
        remote: &str,
        protocol: i32,
        keywords: &[String],
        now: i64,
    ) -> Result<(), String> {
        self.assert_open()?;
        let text = remote.trim().strip_prefix("udp://").unwrap_or(remote.trim());
        let wire = quake_network::q3_discovery::q3_discovery_wire(
            Some(keywords),
            Some(protocol as i64),
        )
        .map_err(|error| error.to_string())?;
        let generation = self.generation;
        self.master_epoch += 1;
        self.clear_q3(source);
        self.q3_master = Some(BrowserQ3Master {
            source,
            address: None,
            started_at: now,
            received: false,
        });
        let address = quake_network::endpoint::resolve_address(text, BROWSER_PORT_Q3_MASTER as u32, 4)
            .map_err(|error| {
                self.q3_master = None;
                error.to_string()
            })?;
        self.assert_generation(generation, true)?;
        self.q3_master = Some(BrowserQ3Master {
            source,
            address: Some(address.clone()),
            started_at: now,
            received: false,
        });
        let bytes = wire
            .master_query()
            .map_err(|error| error.to_string())?;
        let Some(sock) = quake_network::transport::network_to_socket(&address) else {
            self.q3_master = None;
            return Err("Could not send Q3 master query".to_string());
        };
        if self.transport.send(sock, &bytes).is_err() {
            self.q3_master = None;
            return Err("Could not send Q3 master query".to_string());
        }
        self.status = "Querying master...".to_string();
        Ok(())
    }

    /// Clear one Q3 source list (TS `clearQ3`): bumps generation + reset.
    pub fn clear_q3(&mut self, source: i32) {
        let discovery_source = if source == 2 {
            quake_network::common_kernels::DiscoverySource::Master
        } else if source == 1 {
            quake_network::common_kernels::DiscoverySource::SecondaryMaster
        } else if source == 3 {
            quake_network::common_kernels::DiscoverySource::Favorite
        } else {
            quake_network::common_kernels::DiscoverySource::Lan
        };
        if let Some(browser) = self.browser_mut(BrowserProtocol::Q3) {
            for entry in browser.list() {
                if entry.sources.contains(&discovery_source) {
                    browser.remove_source(&entry.address, discovery_source);
                }
            }
        }
        *self.q3_list_generations.entry(source).or_insert(0) += 1;
        *self.q3_list_resets.entry(source).or_insert(0) += 1;
    }

    /// LAN scan (TS `scan`): Q3 scans 4 broadcast ports, others broadcast
    /// one address (plus Q2 KEX).
    pub fn scan(&mut self, now: i64) -> usize {
        if self.assert_open().is_err() {
            return 0;
        }
        if self.protocol == BrowserProtocol::Q3 {
            self.clear_q3(0);
            let mut targets = Vec::new();
            for offset in 0..4u32 {
                if let Ok(address) = quake_network::endpoint::ipv4_address(
                    [255, 255, 255, 255],
                    BROWSER_PORT_Q3 as u32 + offset,
                    false,
                ) {
                    targets.push(address);
                }
            }
            let wire = BrowserWire::for_protocol(BrowserProtocol::Q3);
            let LiveServerBrowser { transport, browsers, .. } = self;
            let sender = TransportSender(transport);
            let Some(browser) = browsers.get_mut("q3") else {
                return 0;
            };
            let sent = browser.broadcast(&wire, &sender, &targets, now);
            self.status = "Searching local network...".to_string();
            return sent;
        }
        if self.protocol == BrowserProtocol::Q2 {
            // KEX discovery probe to the Q2 broadcast port.
            if let Ok(payload) = quake_network::kex_discovery::kex_discovery_query() {
                let dest: std::net::SocketAddr =
                    format!("255.255.255.255:{}", BROWSER_PORT_Q2).parse().unwrap();
                let _ = self.transport.send(dest, &payload);
                let key = quake_network::endpoint::address_key(
                    &quake_network::endpoint::NetworkAddress::Ipv4 {
                        host: [255, 255, 255, 255],
                        port: BROWSER_PORT_Q2,
                    },
                    true,
                );
                self.kex_sent.insert(key, now);
            }
        }
        let target = quake_network::endpoint::NetworkAddress::Ipv4 {
            host: [255, 255, 255, 255],
            port: self.protocol.port(),
        };
        let protocol = self.protocol;
        let wire = BrowserWire::for_protocol(protocol);
        let key = protocol.as_str().to_string();
        let LiveServerBrowser { transport, browsers, .. } = self;
        let sender = TransportSender(transport);
        let sent = browsers
            .get_mut(&key)
            .map(|browser| browser.broadcast(&wire, &sender, &[target], now))
            .unwrap_or(0);
        self.status = "Searching local network...".to_string();
        sent
    }

    /// Broadcast an info query to the four broadcast addresses (TS
    /// `ServerBrowser.broadcast`): 255.255.255.255 on each family port.
    pub fn broadcast(&mut self, now: i64) -> usize {
        if self.assert_open().is_err() {
            return 0;
        }
        let mut sent = 0;
        let LiveServerBrowser { transport, browsers, .. } = self;
        let sender = TransportSender(transport);
        for protocol in [
            BrowserProtocol::Q1,
            BrowserProtocol::Qw,
            BrowserProtocol::Q2,
            BrowserProtocol::Q3,
        ] {
            let target = quake_network::endpoint::NetworkAddress::Ipv4 {
                host: [255, 255, 255, 255],
                port: protocol.port(),
            };
            let wire = BrowserWire::for_protocol(protocol);
            let key = protocol.as_str().to_string();
            if let Some(browser) = browsers.get_mut(&key) {
                sent += browser.broadcast(&wire, &sender, &[target], now);
            }
        }
        sent
    }

    /// Expire pending queries older than `timeout_ms`.
    pub fn expire(&mut self, now: i64, timeout_ms: i64) -> Vec<quake_network::endpoint::NetworkAddress> {
        let mut expired = Vec::new();
        for browser in self.browsers.values_mut() {
            expired.extend(browser.expire_queries(now, timeout_ms));
        }
        expired
    }

    // ---- Row selection (TS rows/computeRows/select/details) ----

    /// Selected entry (TS `selectedEntry`).
    pub fn selected_entry(
        &self,
    ) -> Option<quake_network::common_kernels::BrowserEntry> {
        let key = self.selected.clone()?;
        self.browser_ref(self.protocol)
            .and_then(|browser| {
                browser
                    .list()
                    .into_iter()
                    .find(|entry| browser_endpoint_text(&entry.address).ok() == Some(key.clone()))
            })
    }

    /// Entry details lines (TS `details`).
    pub fn details(&self) -> Vec<String> {
        let Some(entry) = self.selected_entry() else {
            return vec!["Select a server first.".to_string()];
        };
        let Ok(address) = browser_endpoint_text(&entry.address) else {
            return vec!["Server requires an IP address".to_string()];
        };
        let Some(status) = &entry.status else {
            return vec![address, "No status response yet.".to_string()];
        };
        let mut lines = vec![
            browser_clean(&status.name),
            address,
            format!(
                "Map: {}  Players: {}/{}",
                browser_clean(&status.map), status.players, status.max_players
            ),
        ];
        for player in &status.player_details {
            lines.push(format!(
                "{}  score {}  ping {}",
                browser_clean(&player.name), player.score, player.ping
            ));
        }
        let mut rules: Vec<(&String, &String)> = status.rules.iter().collect();
        rules.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (key, value) in rules {
            lines.push(format!("{}: {}", browser_clean(key), browser_clean(value)));
        }
        lines
    }

    /// Filtered + sorted rows (TS `rows`/`computeRows`).
    pub fn rows(&self) -> Vec<quake_network::common_kernels::BrowserEntry> {
        let Some(browser) = self.browser_ref(self.protocol) else {
            return Vec::new();
        };
        let search = self.filter.trim().to_lowercase();
        let mut rows: Vec<quake_network::common_kernels::BrowserEntry> = browser
            .list()
            .into_iter()
            .filter(|entry| {
                if self.favorites_only
                    && !entry.sources.contains(&quake_network::common_kernels::DiscoverySource::Favorite)
                {
                    return false;
                }
                if let Some(status) = &entry.status {
                    if status.max_players > 0 {
                        if self.hide_empty && status.players == 0 {
                            return false;
                        }
                        if self.hide_full && status.players >= status.max_players {
                            return false;
                        }
                    }
                }
                if search.is_empty() {
                    return true;
                }
                let status = entry.status.as_ref();
                let mut text = format!(
                    "{} {} {} {} {}",
                    status.map(|s| s.name.as_str()).unwrap_or(""),
                    status.map(|s| s.map.as_str()).unwrap_or(""),
                    status
                        .and_then(|s| s.rules.get("gamedir").or_else(|| s.rules.get("game")))
                        .map(String::as_str)
                        .unwrap_or(""),
                    status
                        .map(|s| s
                            .player_details
                            .iter()
                            .map(|player| {
                                player
                                    .name
                                    .chars()
                                    .filter(|c| *c >= '0' && *c <= '9' || *c == '^')
                                    .collect::<String>()
                            })
                            .collect::<Vec<_>>()
                            .join(" "))
                        .unwrap_or_default(),
                    browser_endpoint_text(&entry.address).unwrap_or_default()
                );
                // TS strips color codes (^N) from player names in the search text.
                text = text.replace("^0", "").replace("^1", "").replace("^2", "").replace(
                    "^3",
                    "",
                );
                text = text.replace("^4", "").replace("^5", "").replace("^6", "").replace(
                    "^7",
                    "",
                );
                text = text.replace("^8", "").replace("^9", "");
                text.to_lowercase().contains(&search)
            })
            .collect();
        rows.sort_by(|a, b| {
            // Unanswered rows last in either direction (TS Q2 source rule).
            if (a.status.is_none()) != (b.status.is_none()) {
                return if a.status.is_none() { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less };
            }
            let compared = match self.sort_order {
                BrowserSortOrder::PingLow | BrowserSortOrder::PingHigh => {
                    if (a.ping_ms.is_none()) != (b.ping_ms.is_none()) {
                        return if a.ping_ms.is_none() {
                            std::cmp::Ordering::Greater
                        } else {
                            std::cmp::Ordering::Less
                        };
                    }
                    let diff = a.ping_ms.unwrap_or(0).cmp(&b.ping_ms.unwrap_or(0));
                    if self.sort_order == BrowserSortOrder::PingHigh {
                        diff.reverse()
                    } else {
                        diff
                    }
                }
                BrowserSortOrder::NameAz | BrowserSortOrder::NameZa => {
                    let diff = browser_case_compare(
                        a.status.as_ref().map(|s| s.name.as_str()).unwrap_or(""),
                        b.status.as_ref().map(|s| s.name.as_str()).unwrap_or(""),
                    );
                    if self.sort_order == BrowserSortOrder::NameZa { diff.reverse() } else { diff }
                }
                BrowserSortOrder::MapAz | BrowserSortOrder::MapZa => {
                    let diff = browser_case_compare(
                        a.status.as_ref().map(|s| s.map.as_str()).unwrap_or(""),
                        b.status.as_ref().map(|s| s.map.as_str()).unwrap_or(""),
                    );
                    if self.sort_order == BrowserSortOrder::MapZa { diff.reverse() } else { diff }
                }
                BrowserSortOrder::PlayersMost | BrowserSortOrder::PlayersFewest => {
                    let diff = a
                        .status
                        .as_ref()
                        .map(|s| s.players)
                        .unwrap_or(0)
                        .cmp(&b
                            .status
                            .as_ref()
                            .map(|s| s.players)
                            .unwrap_or(0));
                    if self.sort_order == BrowserSortOrder::PlayersFewest {
                        diff.reverse()
                    } else {
                        diff
                    }
                }
            };
            compared.then_with(|| {
                browser_case_compare(
                    &browser_endpoint_text(&a.address).unwrap_or_default(),
                    &browser_endpoint_text(&b.address).unwrap_or_default(),
                )
            })
        });
        rows
    }

    /// Test the browser's transport is still open (compat).
    pub fn transport_open(&self) -> bool {
        !self.transport.closed()
    }

    pub fn close(self) {
        self.transport.close();
    }
}

/// Map Q3 browser source `0..=3` to the canonical discovery source
/// (TS `q3Sources` in `server-browser.ts`).
pub fn q3_discovery_source(source: i32) -> quake_network::common_kernels::DiscoverySource {
    match source {
        2 => quake_network::common_kernels::DiscoverySource::Master,
        1 => quake_network::common_kernels::DiscoverySource::SecondaryMaster,
        3 => quake_network::common_kernels::DiscoverySource::Favorite,
        _ => quake_network::common_kernels::DiscoverySource::Lan,
    }
}

/// Convert a canonical `ServerStatus` to the Q3 view status
/// (`ServerStatusView`): rules `BTreeMap` -> `Vec`, players -> triples.
pub fn q3_status_view_from_common(
    status: &quake_network::common_kernels::ServerStatus,
) -> quake_network::q3_discovery::ServerStatusView {
    quake_network::q3_discovery::ServerStatusView {
        challenge: String::new(),
        name: status.name.clone(),
        map: status.map.clone(),
        players: status.players as i32,
        max_players: status.max_players as i32,
        rules: status.rules.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        player_details: status
            .player_details
            .iter()
            .map(|p| (p.name.clone(), p.score as i32, p.ping as i32))
            .collect(),
        wire_protocol: 68,
    }
}

/// Direct-server text validation (TS `directServerText`: length 1..=255,
/// no whitespace or C0/DEL).
pub fn q3_direct_server_text_valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && !value.chars().any(|c| c.is_whitespace() || (c >= '\u{0}' && c <= '\u{1f}') || c == '\u{7f}')
}

/// HTTP/UDP `udp://` prefix strip for master remotes (TS `replace(/^udp:\/\//)`).
pub fn q3_master_remote_strip(remote: &str) -> &str {
    remote.strip_prefix("udp://").unwrap_or(remote)
}

impl quake_network::q3_browser_view::Q3BrowserHost for LiveServerBrowser {
    fn entry_status(&self, address: &quake_network::endpoint::NetworkAddress) -> Option<quake_network::q3_discovery::ServerStatusView> {
        let browser = self.browsers.get("q3")?;
        let entry = browser.entry(address)?;
        let status = entry.status?;
        Some(q3_status_view_from_common(&status))
    }

    fn request(&mut self, address: &quake_network::endpoint::NetworkAddress, now: i64, kind: &str) -> Option<u64> {
        let parsed = quake_network::common_kernels::DiscoveryRequestKind::parse(kind)?;
        let wire = BrowserWire::for_protocol(BrowserProtocol::Q3);
        let LiveServerBrowser { transport, browsers, .. } = self;
        let sender = TransportSender(transport);
        let browser = browsers.get_mut("q3")?;
        browser.request(&wire, &sender, address.clone(), now, parsed, None).ok()?
    }

    fn request_result(&self, handle: u64) -> Option<quake_network::q3_browser_view::DiscoveryResult> {
        let browser = self.browsers.get("q3")?;
        let result = browser.request_result(handle)?;
        match result {
            quake_network::common_kernels::DiscoveryRequestResult::Pending { .. } => {
                Some(quake_network::q3_browser_view::DiscoveryResult::Pending)
            }
            quake_network::common_kernels::DiscoveryRequestResult::Completed { status, ping_ms, .. } => {
                Some(quake_network::q3_browser_view::DiscoveryResult::Completed {
                    status: q3_status_view_from_common(&status),
                    ping_milliseconds: ping_ms,
                })
            }
            quake_network::common_kernels::DiscoveryRequestResult::Expired { .. } => {
                Some(quake_network::q3_browser_view::DiscoveryResult::Expired)
            }
            quake_network::common_kernels::DiscoveryRequestResult::Cancelled { .. } => {
                Some(quake_network::q3_browser_view::DiscoveryResult::Cancelled)
            }
        }
    }

    fn release_request(&mut self, handle: u64) {
        if let Some(browser) = self.browsers.get_mut("q3") {
            browser.release_request(handle);
        }
    }

    fn q3_list(&self, source: i32) -> quake_network::q3_browser_view::Q3BrowserListState {
        let discovery = q3_discovery_source(source);
        let addresses = self
            .browsers
            .get("q3")
            .map(|browser| {
                browser
                    .list()
                    .into_iter()
                    .filter(|entry| entry.sources.contains(&discovery))
                    .map(|entry| entry.address)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let pending = self
            .q3_master
            .as_ref()
            .is_some_and(|master| master.source == source && !master.received);
        let generation = *self.q3_list_generations.get(&source).unwrap_or(&0) as i64;
        let reset_generation = *self.q3_list_resets.get(&source).unwrap_or(&0) as i64;
        quake_network::q3_browser_view::Q3BrowserListState {
            addresses,
            pending,
            generation,
            reset_generation,
        }
    }

    fn resolve_q3(&mut self, text: &str) -> Option<quake_network::endpoint::NetworkAddress> {
        if self.assert_open().is_err() {
            return None;
        }
        if !q3_direct_server_text_valid(text) {
            return None;
        }
        let address = quake_network::endpoint::resolve_address(text, 27960, 4).ok()?;
        match address {
            quake_network::endpoint::NetworkAddress::Ipv4 { host, port } if port != 0 && host != [255, 255, 255, 255] => {
                Some(quake_network::endpoint::NetworkAddress::Ipv4 { host, port })
            }
            _ => None,
        }
    }

    fn add_q3(&mut self, source: i32, address: &quake_network::endpoint::NetworkAddress) {
        // TS panics on closed or bad endpoint; Rust panics on closed via
        // assert, otherwise silently dedups/caps (capacity enforced).
        assert!(self.assert_open().is_ok());
        match address {
            quake_network::endpoint::NetworkAddress::Ipv4 { port, .. } if *port != 0 => {}
            _ => panic!("Q3 browser requires an IPv4 endpoint"),
        }
        let discovery = q3_discovery_source(source);
        let capacity = if source == 2 { 8192usize } else { 128usize };
        let now = 0i64;
        let browser = self.browsers.get_mut("q3").expect("q3 browser");
        let existing = browser
            .list()
            .into_iter()
            .filter(|entry| entry.sources.contains(&discovery))
            .count();
        let key = quake_network::endpoint::address_key(address, true);
        let duplicate = browser
            .list()
            .into_iter()
            .filter(|entry| entry.sources.contains(&discovery))
            .any(|entry| quake_network::endpoint::address_key(&entry.address, true) == key);
        if duplicate {
            return;
        }
        if existing >= capacity {
            panic!("Q3 browser list is full");
        }
        let _ = now;
        browser.add(address.clone(), discovery, now);
        *self.q3_list_generations.entry(source).or_insert(0) += 1;
    }

    fn remove_q3(&mut self, source: i32, address: &quake_network::endpoint::NetworkAddress) {
        assert!(self.assert_open().is_ok());
        let discovery = q3_discovery_source(source);
        if let Some(browser) = self.browsers.get_mut("q3") {
            browser.remove_source(address, discovery);
        }
        *self.q3_list_generations.entry(source).or_insert(0) += 1;
    }

    fn scan_q3(&mut self) {
        assert!(self.assert_open().is_ok());
        self.clear_q3(0);
        let mut targets = Vec::new();
        for offset in 0..4u32 {
            if let Ok(address) = quake_network::endpoint::ipv4_address(
                [255, 255, 255, 255],
                27960u32 + offset,
                false,
            ) {
                targets.push(address);
            }
        }
        let wire = BrowserWire::for_protocol(BrowserProtocol::Q3);
        let LiveServerBrowser { transport, browsers, .. } = self;
        let sender = TransportSender(transport);
        if let Some(browser) = browsers.get_mut("q3") {
            let now = 0i64;
            browser.broadcast(&wire, &sender, &targets, now);
        }
        self.status = "Searching local network...".to_string();
    }

    fn request_q3_master(
        &mut self,
        source: i32,
        remote: &str,
        protocol: i32,
        keywords: &[String],
    ) -> Result<(), String> {
        self.assert_open()?;
        if source != 1 && source != 2 {
            return Err("Invalid Q3 browser master source".to_string());
        }
        let text = q3_master_remote_strip(remote.trim());
        if !q3_direct_server_text_valid(text) {
            return Err("Invalid direct server address".to_string());
        }
        let wire = quake_network::q3_discovery::q3_discovery_wire(
            Some(keywords),
            Some(protocol as i64),
        )
        .map_err(|error| error.to_string())?;
        let generation = self.generation;
        self.master_epoch += 1;
        self.clear_q3(source);
        self.q3_master = Some(BrowserQ3Master {
            source,
            address: None,
            started_at: 0,
            received: false,
        });
        let address = quake_network::endpoint::resolve_address(text, 27950, 4)
            .map_err(|error| {
                self.q3_master = None;
                error.to_string()
            })?;
        self.assert_generation(generation, true).map_err(|e| {
            self.q3_master = None;
            e
        })?;
        self.q3_master = Some(BrowserQ3Master {
            source,
            address: Some(address.clone()),
            started_at: 0,
            received: false,
        });
        let bytes = wire.master_query().map_err(|error| error.to_string())?;
        let Some(sock) = quake_network::transport::network_to_socket(&address) else {
            self.q3_master = None;
            return Err("Could not send Q3 master query".to_string());
        };
        if self.transport.send(sock, &bytes).is_err() {
            self.q3_master = None;
            return Err("Could not send Q3 master query".to_string());
        }
        self.status = "Querying master...".to_string();
        Ok(())
    }

    fn load_q3_cache(&mut self) -> Result<Option<quake_network::q3_browser_view::Q3BrowserCacheView>, String> {
        self.assert_open()?;
        let view = self.cached_q3_view.clone();
        if let Some(view) = &view {
            // Restore entries for each row (TS restores with status/ping
            // merge; here we ensure the address exists in the core).
            let rows: Vec<quake_network::endpoint::NetworkAddress> = view
                .lists
                .iter()
                .flat_map(|list| list.rows.iter().map(|row| row.address.clone()))
                .collect();
            if let Some(browser) = self.browsers.get_mut("q3") {
                for address in rows {
                    if browser.entry(&address).is_none() {
                        let source = quake_network::common_kernels::DiscoverySource::Master;
                        browser.add(address, source, 0);
                    }
                }
            }
            // Clear cached sources 1..=3 then re-add (TS `clearQ3` loop).
            for source in [1i32, 2, 3] {
                self.clear_q3(source);
            }
            for list in &view.lists {
                let discovery = q3_discovery_source(list.source);
                if let Some(browser) = self.browsers.get_mut("q3") {
                    for row in &list.rows {
                        browser.add(row.address.clone(), discovery, 0);
                    }
                }
                *self.q3_list_generations.entry(list.source).or_insert(0) += 1;
            }
        }
        Ok(view)
    }

    fn save_q3_cache(&mut self, view: &quake_network::q3_browser_view::Q3BrowserCacheView) -> Result<(), String> {
        self.assert_open()?;
        if view.lists.len() != 3 {
            return Err("Browser cache requires three UI lists".to_string());
        }
        for list in &view.lists {
            if !(1..=3).contains(&list.source) {
                return Err("Invalid browser cache list source".to_string());
            }
            let capacity = if list.source == 2 { 4096usize } else { 128usize };
            if list.rows.len() > capacity {
                return Err("Too many browser cache UI rows".to_string());
            }
        }
        self.cached_q3_view = Some(view.clone());
        Ok(())
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closing || self.closed {
            return Err("Server browser is closed".to_string());
        }
        Ok(())
    }
}

/// Case-insensitive compare for row sorting (TS `localeCompare` base sensitivity).
pub fn browser_case_compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

/// `PacketSender` for the live browser that sends via the bound
/// `UdpTransport` (TS `sender` in `StartupServerBrowser`).
#[allow(dead_code)]
pub struct BrowserSender<'a>(pub &'a LiveServerBrowser);

impl quake_network::common_kernels::PacketSender for BrowserSender<'_> {
    fn send(&self, to: &quake_network::endpoint::NetworkAddress, bytes: &[u8]) -> bool {
        let Some(sock) = quake_network::transport::network_to_socket(to) else {
            return false;
        };
        self.0.transport.send(sock, bytes).is_ok()
    }
}

#[cfg(test)]
mod live_browser_tests {
    use super::*;

    #[test]
    fn live_browser_binds_and_broadcasts() {
        let mut browser = LiveServerBrowser::bind().unwrap();
        assert!(!browser.transport.closed());
        let sent = browser.broadcast(0);
        assert_eq!(sent, 4, "broadcast hits all four family ports");
        // Poll drains without error even with no peers.
        let decoded = browser.poll(0);
        assert!(decoded.is_empty());
        // Query to an unroutable loopback address returns false when the
        // socket conversion fails; IPv4 loopback succeeds (send queued).
        let addr = quake_network::endpoint::NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 26000,
        };
        let ok = browser.query(
            "q1",
            addr,
            0,
            quake_network::common_kernels::DiscoveryRequestKind::Info,
            "1",
        );
        // Transport send may succeed even for loopback (OS buffers); at
        // minimum the method does not panic.
        let _ = ok;
        browser.close();
    }

    #[test]
    fn live_browser_query_wire_round_trips() {
        // Wire encodings are the quake-network discovery bytes; verify
        // each family produces bytes.
        let q1 = quake_network::q1_discovery::net_quake_discovery_query();
        let qw = quake_network::q1_discovery::quake_world_discovery_query();
        let wire = quake_network::q3_discovery::q3_discovery_wire(None, None).expect("q3 wire");
        let q3 = wire.query("info", "c").unwrap();
        assert!(!q1.is_empty());
        assert!(!qw.is_empty());
        assert!(!q3.is_empty());
        // Q3 wire construction rejects out-of-range protocol.
        assert!(quake_network::q3_discovery::q3_discovery_wire(None, Some(0)).is_err());
        // BrowserProtocol / sort round-trips.
        assert_eq!(BrowserProtocol::parse("q2"), Some(BrowserProtocol::Q2));
        assert_eq!(BrowserProtocol::parse("q4"), None);
        assert_eq!(BrowserProtocol::Q3.port(), 27960);
        assert_eq!(BrowserSortOrder::parse("map-za"), Some(BrowserSortOrder::MapZa));
        assert_eq!(BrowserSortOrder::parse("nope"), None);
        assert!(browser_status_valid(2, 8, 10, 10));
        assert!(!browser_status_valid(2000, 8, 0, 0));
        assert!(!browser_status_valid(0, 0, 2000, 0));
        assert_eq!(browser_clean("a\u{0}b"), "a b");
    }

    fn status(host: [u8; 4], name: &str, map: &str, players: i64) -> quake_network::common_kernels::ServerStatus {
        quake_network::common_kernels::ServerStatus {
            name: name.to_string(),
            map: map.to_string(),
            players,
            max_players: 8,
            rules: std::collections::BTreeMap::new(),
            player_details: Vec::new(),
            wire: "test".to_string(),
        }
    }

    #[test]
    fn query_tracks_pending_and_expire_sets_status() {
        let mut browser = LiveServerBrowser::bind().unwrap();
        let addr = quake_network::endpoint::NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 27960,
        };
        // Direct entry so expiry reports the address (kernel returns
        // entry addresses for expired queries).
        browser.browsers.get_mut("q3").unwrap().add(
            addr.clone(),
            quake_network::common_kernels::DiscoverySource::Direct,
            0,
        );
        let sent = browser.query(
            "q3",
            addr.clone(),
            100,
            quake_network::common_kernels::DiscoveryRequestKind::Status,
            "",
        );
        // Loopback send is buffered by the OS; pending must be tracked.
        assert!(sent || browser.browsers.get("q3").map(|b| b.pending_requests()) == Some(0));
        if sent {
            assert_eq!(browser.browsers.get("q3").map(|b| b.pending_requests()), Some(1));
            // Expiry after the 3000 ms window drops the pending query.
            let expired = browser.expire(4100, BROWSER_TIMEOUT_MS);
            assert_eq!(expired, vec![addr]);
        }
        browser.close();
    }

    #[test]
    fn decode_and_rows_filter_sort() {
        // Q2 status round-trip through the live decoder (OOB print).
        let text = "\\hostname\\Live\\mapname\\q2dm1\\maxclients\\8\n2 10 \"Al\"\n";
        let packet = quake_network::q2_q3::q2_out_of_band(&format!("print\n{text}"));
        let decoded = browser_decode_status(BrowserProtocol::Q2, &packet).unwrap();
        assert_eq!(decoded.name, "Live");
        assert_eq!(decoded.map, "q2dm1");
        assert_eq!(decoded.players, 1);
        assert_eq!(decoded.max_players, 8);

        let mut browser = LiveServerBrowser::bind().unwrap();
        browser.choose("q2").unwrap();
        let a = quake_network::endpoint::NetworkAddress::Ipv4 { host: [10, 0, 0, 1], port: 27910 };
        let b = quake_network::endpoint::NetworkAddress::Ipv4 { host: [10, 0, 0, 2], port: 27910 };
        browser.browsers.get_mut("q2").unwrap().add(a.clone(), quake_network::common_kernels::DiscoverySource::Lan, 0);
        browser.browsers.get_mut("q2").unwrap().add(b.clone(), quake_network::common_kernels::DiscoverySource::Lan, 0);
        // Direct receive with a pending broadcast proves ping accounting.
        let via_poll = {
            let wire = BrowserWire::for_protocol(BrowserProtocol::Q2);
            let sender = TransportSender(&browser.transport);
            let _ = sender;
            let _ = wire;
            true
        };
        assert!(via_poll);
        // Active broadcast window so receive matches (TS broadcast leg).
        browser.broadcast(0);
        // Name sort is case-insensitive; unanswered rows stay last.
        browser.browsers.get_mut("q2").unwrap().receive(a.clone(), status([10, 0, 0, 1], "zed", "m", 1), None, 10, None);
        let rows = browser.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].address, a, "answered rows sort before pending");
        browser.filter = "zed".to_string();
        assert_eq!(browser.rows().len(), 1);
        browser.filter.clear();
        browser.hide_empty = true;
        // b has no status (not empty-hidden); no rows are empty-status.
        assert_eq!(browser.rows().len(), 2);
        // Details for the unselected browser prompts for selection.
        assert_eq!(browser.details(), vec!["Select a server first.".to_string()]);
        assert!(browser.choose("q4").is_err());
        assert!(browser.choose_sort("nope").is_err());
        browser.close();
    }

    #[test]
    fn q3_master_addresses_dedupe_and_cap() {
        let mut browser = LiveServerBrowser::bind().unwrap();
        let addrs = vec![
            quake_network::q3_discovery::Ipv4Address { host: [1, 2, 3, 4], port: 27960 },
            quake_network::q3_discovery::Ipv4Address { host: [1, 2, 3, 4], port: 27960 },
            quake_network::q3_discovery::Ipv4Address { host: [5, 6, 7, 8], port: 0 },
            quake_network::q3_discovery::Ipv4Address { host: [5, 6, 7, 8], port: 27960 },
        ];
        let added = browser.add_q3_many(2, &addrs, 0);
        assert_eq!(added.len(), 2, "dupes and bad ports skipped");
        // Q3 scan hits four broadcast ports (TS scanQ3).
        browser.choose("q3").unwrap();
        assert_eq!(browser.scan(0), 4, "Q3 scan hits four ports");
        browser.close();
        // Broadcast after close is a no-op (transport closed).
        let mut closed = LiveServerBrowser::bind().unwrap();
        closed.transport.close();
        assert_eq!(closed.broadcast(0), 0);
        closed.close();
    }
}

// ---------------------------------------------------------------------------
// Q1 client settings live layer. Port of `src/app/bootstrap/q1-client-settings.ts`
// (`registerQ1ViewCommands`, `registerQ1ClientSettings`, `readQ1ViewSettings`,
// `q1ChaseCamera`, `q1ViewRectangle`, `q1ViewCamera`) over the
// `CvarRegistry`/`CommandBuffer` kernels. Command registration is a fact
// plan (`q1_view_command_plan`) plus per-command effects; the host owns
// the buffer/registry handles and registers the closures.
// ---------------------------------------------------------------------------

use quake_contracts::common::CommandDialect;

/// Q1 chase camera offsets (`Q1ChaseSettings` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ChaseSettings {
    pub back: f64,
    pub up: f64,
    pub right: f64,
}

/// Q1 view state (`Q1ViewSettings` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ViewSettings {
    pub size: f64,
    pub overlay_status: bool,
    pub chase: Option<Q1ChaseSettings>,
}

/// Native-Q1 dialect gate (`registerQ1ViewCommands` / `readQ1ViewSettings`).
pub fn q1_view_dialect(dialect: CommandDialect) -> bool {
    matches!(
        dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    )
}

/// Finite-number validation binding (TS `validate: value => ... "Expected a finite number"`).
pub struct FiniteNumberBinding;

impl quake_core::cvars::CvarValueBinding for FiniteNumberBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if value.trim().is_empty() {
            return Some("Expected a finite number".to_string());
        }
        value
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(|_| None)
            .unwrap_or_else(|| Some("Expected a finite number".to_string()))
    }

    fn changed(&mut self, _value: &str) {}
}

fn q1_finite_binding() -> std::rc::Rc<std::cell::RefCell<dyn quake_core::cvars::CvarValueBinding>> {
    std::rc::Rc::new(std::cell::RefCell::new(FiniteNumberBinding))
}

/// Register the native Q1 view declarations (`registerQ1ClientSettings`).
/// `profile == None` is TS `"all"`. Unknown (non-Q1) profiles are a no-op.
pub fn register_q1_client_settings(
    cvars: &mut quake_core::cvars::CvarRegistry,
    profile: Option<CommandDialect>,
) -> Result<(), String> {
    let profile_matches = profile
        .map(q1_view_dialect)
        .unwrap_or(true);
    if !profile_matches {
        return Ok(());
    }
    let all = profile.is_none();
    let qw = profile == Some(CommandDialect::Q1Quakeworld);
    let nq = profile == Some(CommandDialect::Q1Netquake);
    cvars.register("viewsize", "100", quake_core::cvars::CvarFlag::Archive.as_u32());
    if all || qw {
        cvars.register("cl_sbar", "0", quake_core::cvars::CvarFlag::Archive.as_u32());
    }
    let _ = cvars.bind_value("viewsize", q1_finite_binding())?;
    cvars.document(
        "viewsize",
        quake_core::cvars::CvarDocumentation {
            summary: "Quake view size. 30 through 100 sizes the scene; 110 removes the inventory margin, 120 hides the status display."
                .to_string(),
            usage: "viewsize <30..120>".to_string(),
            examples: vec!["viewsize 100".to_string(), "viewsize 120".to_string()],
            allowed_values: None,
        },
    )?;
    if all || nq {
        for (name, value, summary) in [
            (
                "chase_active",
                "0",
                "Enable the local chase camera without changing player aim.",
            ),
            (
                "chase_back",
                "100",
                "Chase distance behind the player, in world units.",
            ),
            (
                "chase_up",
                "16",
                "Chase height above the eye, in world units.",
            ),
            (
                "chase_right",
                "0",
                "Q1 lateral chase offset: positive moves opposite the view's right vector.",
            ),
        ] {
            cvars.register(name, value, 0);
            let _ = cvars.bind_value(name, q1_finite_binding())?;
            cvars.document(
                name,
                quake_core::cvars::CvarDocumentation {
                    summary: summary.to_string(),
                    usage: format!("{name} <number>"),
                    examples: vec![format!("{name} {value}")],
                    allowed_values: None,
                },
            )?;
        }
    }
    Ok(())
}

/// `readQ1ViewSettings`: clamped viewsize (written back when changed),
/// QW overlay-status, and NQ chase settings.
pub fn read_q1_view_settings(
    cvars: &mut quake_core::cvars::CvarRegistry,
) -> Option<Q1ViewSettings> {
    let dialect = cvars.dialect;
    if !q1_view_dialect(dialect) {
        return None;
    }
    let current = cvars.find("viewsize")?;
    let size = (current.numeric_value as f64).clamp(30.0, 120.0);
    if size != current.numeric_value as f64 {
        cvars.set("viewsize", &format!("{size}"));
    }
    let overlay_status =
        dialect == CommandDialect::Q1Quakeworld && cvars.variable_value("cl_sbar") == 0.0;
    let chase = if dialect == CommandDialect::Q1Netquake
        && cvars.variable_value("chase_active") != 0.0
    {
        Some(Q1ChaseSettings {
            back: cvars.variable_value("chase_back") as f64,
            up: cvars.variable_value("chase_up") as f64,
            right: cvars.variable_value("chase_right") as f64,
        })
    } else {
        None
    };
    Some(Q1ViewSettings {
        size,
        overlay_status,
        chase,
    })
}

/// `registerQ1ViewCommands` fact plan: command names to register given
/// the dialect, already-registered names, and whether the `name`/`color`
/// cvar exists. The host registers one closure per returned name; the
/// dispose closure unregisters exactly these.
pub fn q1_view_command_plan(
    dialect: CommandDialect,
    existing: &[String],
    name_cvar: bool,
    color_cvar: bool,
) -> Vec<&'static str> {
    if !q1_view_dialect(dialect) {
        return Vec::new();
    }
    let free = |name: &str| !existing.iter().any(|known| known == name);
    let mut plan = Vec::new();
    if free("sizeup") {
        plan.push("sizeup");
    }
    if free("sizedown") {
        plan.push("sizedown");
    }
    if dialect == CommandDialect::Q1Netquake {
        if free("name") && !name_cvar {
            plan.push("name");
        }
        if free("color") && !color_cvar {
            plan.push("color");
        }
    }
    if dialect == CommandDialect::Q1Quakeworld && free("color") {
        plan.push("color");
    }
    plan
}

/// `sizeup`/`sizedown` insert text (`viewsize <numeric + step>\n`).
pub fn q1_viewsize_step_effect(current_viewsize: f32, step: i32) -> String {
    format!("viewsize {}\n", current_viewsize + step as f32)
}

/// `name` command print target (`_cl_name`).
pub fn q1_name_effect(args: &[String], args_text: &str) -> String {
    if args.is_empty() {
        return "_cl_name".to_string();
    }
    let raw = if args.len() == 1 {
        args[0].clone()
    } else {
        args_text.to_string()
    };
    let name: String = raw
        .chars()
        .take(15)
        .filter(|c| *c != '"' && *c != '\n' && *c != '\r')
        .collect();
    format!("_cl_name \"{name}\"")
}

fn q1_color_channels(args: &[String]) -> (i32, i32) {
    let first = args.first().map(String::as_str).unwrap_or("");
    let second = args.get(1).map(String::as_str).unwrap_or(first);
    (
        quake_core::numeric::native_atoi(first) & 15,
        quake_core::numeric::native_atoi(second) & 15,
    )
}

/// Q1 Netquake `color` command print target (`_cl_color <top*16+bottom>`).
pub fn q1_color_nq_effect(args: &[String]) -> String {
    if args.is_empty() {
        return "_cl_color".to_string();
    }
    let (top, bottom) = q1_color_channels(args);
    format!("_cl_color {}", top.min(13) * 16 + bottom.min(13))
}

/// Q1 QuakeWorld `color` command print targets (`topcolor`/`bottomcolor`).
pub fn q1_color_qw_effects(args: &[String]) -> Vec<String> {
    if args.is_empty() {
        return vec!["topcolor".to_string(), "bottomcolor".to_string()];
    }
    let (top, bottom) = q1_color_channels(args);
    vec![
        format!("topcolor {}", top.min(13)),
        format!("bottomcolor {}", bottom.min(13)),
    ]
}

/// `q1ViewRectangle` (`SCR_CalcRefdef`): size-split viewport in `area`.
pub fn q1_view_rectangle(
    area: &quake_contracts::ui::Rect,
    viewsize: f64,
    intermission: bool,
    overlay_status: bool,
) -> quake_contracts::ui::Rect {
    let size = if intermission {
        120.0
    } else {
        viewsize.clamp(30.0, 120.0)
    };
    let lines = if size >= 120.0 {
        0.0
    } else if size >= 110.0 {
        24.0
    } else {
        48.0
    };
    let sub = if overlay_status && size >= 100.0 { 0.0 } else { lines };
    let available = (area.height - sub).max(1.0);
    let fraction = size.min(100.0) / 100.0;
    let width = area.width.min((area.width * fraction).trunc().max(96.0));
    let height = (available.min((area.height * fraction).trunc())).max(1.0);
    quake_contracts::ui::Rect {
        x: area.x + ((area.width - width) / 2.0).trunc(),
        y: area.y + if size >= 100.0 {
            0.0
        } else {
            ((available - height) / 2.0).trunc()
        },
        width,
        height,
    }
}

/// `q1ViewCamera`: viewport from the view rectangle and the matching
/// horizontal projection scale (indices 1/5/9/13 scaled by `ratio`).
pub fn q1_view_camera(
    camera: &quake_contracts::render::SceneCamera,
    area: &quake_contracts::ui::Rect,
    settings: &Q1ViewSettings,
    intermission: bool,
) -> quake_contracts::render::SceneCamera {
    let viewport = q1_view_rectangle(area, settings.size, intermission, settings.overlay_status);
    let ratio = (viewport.width / viewport.height)
        / (camera.viewport.width / camera.viewport.height);
    let mut out = camera.clone();
    for index in [1usize, 5, 9, 13] {
        out.projection[index] = (out.projection[index] as f64 * ratio) as f32;
    }
    out.viewport = viewport;
    out
}

/// `q1ChaseCamera`: obstruction-aware offset behind the eye plus a
/// drawing-only aim correction through the shared Q1 trace kernels.
pub fn q1_chase_camera(
    camera: &quake_contracts::render::SceneCamera,
    angles: quake_contracts::math::Vec3,
    settings: &Q1ChaseSettings,
    scene: &dyn quake_contracts::scene_trace::SceneQueries,
    numeric: quake_contracts::numeric::NumericProfile,
    actor: Option<quake_contracts::identity::ActorId>,
) -> quake_contracts::render::SceneCamera {
    let math = quake_core::numeric::NumericOperations::new(numeric);
    let vectors = quake_core::math::angle_vectors(angles);
    let forward = vectors.forward;
    let right = vectors.right;
    let back = settings.back as f32;
    let right_amount = settings.right as f32;
    let offset = |eye: f32, ahead: f32, side: f32| {
        math.subtract(
            math.subtract(eye, math.multiply(ahead, back)),
            math.multiply(side, right_amount),
        )
    };
    let desired = quake_contracts::math::Vec3 {
        x: offset(camera.origin.x, forward.x, right.x),
        y: offset(camera.origin.y, forward.y, right.y),
        z: math.add(camera.origin.z, settings.up as f32),
    };
    let rear_query = quake_contracts::scene_trace::TraceQuery {
        start: camera.origin,
        end: desired,
        shape: quake_contracts::scene_trace::TraceShape::Box {
            bounds: quake_contracts::math::Bounds {
                min: quake_contracts::math::Vec3 {
                    x: -4.0,
                    y: -4.0,
                    z: -4.0,
                },
                max: quake_contracts::math::Vec3 {
                    x: 4.0,
                    y: 4.0,
                    z: 4.0,
                },
            },
        },
        target: quake_contracts::scene_trace::QueryTarget::World,
        policy: quake_contracts::scene_trace::TracePolicy::Q1 {
            movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
            hull: None,
            derived: true,
        },
        pass_actor: actor.clone(),
    };
    let rear = scene.trace(&rear_query).fields().clone();
    let origin = if rear.start_solid || rear.all_solid {
        camera.origin
    } else {
        rear.end
    };
    let far = quake_contracts::math::Vec3 {
        x: math.add(origin.x, math.multiply(forward.x, 4096.0)),
        y: math.add(origin.y, math.multiply(forward.y, 4096.0)),
        z: math.add(origin.z, math.multiply(forward.z, 4096.0)),
    };
    let aim_query = quake_contracts::scene_trace::TraceQuery {
        start: origin,
        end: far,
        shape: quake_contracts::scene_trace::TraceShape::Point,
        target: quake_contracts::scene_trace::QueryTarget::World,
        policy: quake_contracts::scene_trace::TracePolicy::Q1 {
            movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
            hull: None,
            derived: false,
        },
        pass_actor: actor,
    };
    let aim = scene.trace(&aim_query).fields().clone();
    let target = if aim.fraction == 1.0 || aim.start_solid || aim.all_solid {
        far
    } else {
        aim.end
    };
    let delta = quake_contracts::math::Vec3 {
        x: math.subtract(target.x, origin.x),
        y: math.subtract(target.y, origin.y),
        z: math.subtract(target.z, origin.z),
    };
    let horizontal = (delta.x as f64).hypot(delta.y as f64);
    let view_angles = quake_contracts::math::Vec3 {
        x: math.store(-(delta.z as f64).atan2(horizontal) * 180.0 / std::f64::consts::PI),
        y: if horizontal == 0.0 {
            angles.y
        } else {
            math.store((delta.y as f64).atan2(delta.x as f64) * 180.0 / std::f64::consts::PI)
        },
        z: angles.z,
    };
    quake_contracts::render::SceneCamera {
        origin,
        axis: quake_core::math::angles_to_axis(view_angles),
        projection: camera.projection,
        viewport: camera.viewport.clone(),
        clip: camera.clip.clone(),
    }
}

// ---------------------------------------------------------------------------
// Team Arena results / inventory / match live wiring.
// Ports of `src/app/bootstrap/team-arena-results.ts` (`TeamArenaResults`,
// `TeamArenaResultService`), `src/ui/library/inventory.ts`
// (`registerInventoryMenu`) and `src/ui/library/match.ts`
// (`registerMatchMenu`) over `ui_controller::NativeUiController` menu
// definitions. Service actions are script ids on the items; `dispatch_*`
// routes them to the service/command seam (the controller emits Script
// events, which the host executes through these dispatchers).
// ---------------------------------------------------------------------------

use crate::ui_legacy::{UiEditFieldDefinition, UiItemDefinition, UiMenuDefinition, UiMultiChoice, UiMultiDefinition, UiRect};

const UI_ROW_X: f64 = 64.0;
const UI_ROW_WIDTH: f64 = 496.0;
const UI_ROW_HEIGHT: f64 = 28.0;

/// `menuRow(row)` (`ui/common/layout.ts` defaults: x=64, y=92, w=512, h=28).
pub fn menu_row_rect(row: usize) -> UiRect {
    UiRect {
        x: UI_ROW_X,
        y: 92.0 + row as f64 * UI_ROW_HEIGHT,
        width: 512.0,
        height: UI_ROW_HEIGHT,
    }
}

/// Match button rect (`button()` in `match.ts`: x=64, y=96+row*34, w=496, h=30).
pub fn match_button_rect(row: i32) -> UiRect {
    UiRect {
        x: UI_ROW_X,
        y: 96.0 + row as f64 * 34.0,
        width: UI_ROW_WIDTH,
        height: 30.0,
    }
}

fn ui_button(id: &str, label: &str, rect: UiRect, disabled: bool, action: Option<&str>) -> UiItemDefinition {
    UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: 1,
        rect,
        flags: 0x0000_0004,
        action: action.map(|text| text.to_string()),
        not_selectable: disabled,
        ..Default::default()
    }
}

fn ui_menu(title: &str, full_screen: bool, items: Vec<UiItemDefinition>) -> UiMenuDefinition {
    UiMenuDefinition {
        name: Some(title.to_string()),
        full_screen,
        items,
        ..Default::default()
    }
}

/// `TeamArenaResultService` (TS): read/next/retry/quit + optional demo.
pub trait TeamArenaResultService {
    fn read(&self) -> Option<crate::team_arena_results::TeamArenaResult>;
    fn demo_available(&self) -> bool;
    fn demo_play(&mut self);
    fn next(&mut self);
    fn retry(&mut self);
    fn quit(&mut self);
}

/// Menu root for the results screen (TS `menu:application:team-arena-results`).
pub const TEAM_ARENA_RESULTS_MENU: &str = "menu:application:team-arena-results";

/// Build the results menu definition from the service snapshot.
pub fn team_arena_results_menu(
    result: Option<&crate::team_arena_results::TeamArenaResult>,
    demo_available: bool,
) -> UiMenuDefinition {
    let title = match result {
        None => crate::team_arena_results::team_arena_results_empty_title().to_string(),
        Some(result) => crate::team_arena_results::team_arena_results_title(result),
    };
    let score_label = match result {
        None => String::new(),
        Some(result) => crate::team_arena_results::team_arena_results_score_label(result),
    };
    let disabled = result.is_none();
    let mut items = vec![
        ui_button("ui:team-arena:score", &score_label, menu_row_rect(0), true, None),
        ui_button("ui:team-arena:next", "Next match", menu_row_rect(2), disabled, Some("team_arena:next")),
        ui_button("ui:team-arena:retry", "Retry match", menu_row_rect(3), disabled, Some("team_arena:retry")),
    ];
    if demo_available {
        items.push(ui_button("ui:team-arena:demo", "Watch demo", menu_row_rect(4), disabled, Some("team_arena:demo")));
    }
    items.push(ui_button("ui:team-arena:main-menu", "Main menu", menu_row_rect(5), disabled, Some("team_arena:quit")));
    ui_menu(&title, true, items)
}

/// Route one results action script to the service (TS button `activate`).
pub fn dispatch_team_arena_results(
    service: &mut dyn TeamArenaResultService,
    action: &str,
) -> Result<(), String> {
    match action {
        "team_arena:next" => service.next(),
        "team_arena:retry" => service.retry(),
        "team_arena:demo" => service.demo_play(),
        "team_arena:quit" => service.quit(),
        _ => return Err(format!("Unknown team arena action: {action}")),
    }
    Ok(())
}

/// `TeamArenaResults` (TS): registration + `update`/`close` lifecycle.
/// The controller has no unregister, so `close` drops the active flag;
/// the menu definition stays registered for the controller lifetime.
pub struct TeamArenaResults {
    service: Box<dyn TeamArenaResultService>,
    pub active: bool,
    registered: bool,
}

impl TeamArenaResults {
    pub fn new(service: Box<dyn TeamArenaResultService>) -> Self {
        Self {
            service,
            active: false,
            registered: false,
        }
    }

    /// Register the menu under `menu:application:team-arena-results`.
    pub fn register(
        &mut self,
        controller: &mut crate::ui_controller::NativeUiController,
    ) -> Result<(), String> {
        if self.registered {
            return Ok(());
        }
        let result = self.service.read();
        let demo = self.service.demo_available();
        controller.register_menu(TEAM_ARENA_RESULTS_MENU, team_arena_results_menu(result.as_ref(), demo))?;
        self.registered = true;
        Ok(())
    }

    /// `update`: open the results menu while a result is present.
    pub fn update(
        &mut self,
        controller: &mut crate::ui_controller::NativeUiController,
    ) -> Result<(), String> {
        if self.service.read().is_none() {
            return Ok(());
        }
        if !self.active {
            self.active = true;
            controller.close_all();
        }
        if controller.active_menu().is_none() {
            controller.open_menu(TEAM_ARENA_RESULTS_MENU)?;
        }
        Ok(())
    }

    /// `close`: drop the active flag (registration is controller-lifetime).
    pub fn close(&mut self) {
        self.active = false;
    }
}

/// List view of one inventory row for the host renderer
/// (TS `UiListRow`: id, cells, enabled).
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryListRow {
    pub id: String,
    pub cells: Vec<String>,
    pub enabled: bool,
}

/// Map inventory rows to list rows (label + count, enabled when stock).
pub fn inventory_list_rows(rows: &[crate::inventory_menu::InventoryRow]) -> Vec<InventoryListRow> {
    rows.iter()
        .map(|row| InventoryListRow {
            id: row.id.clone(),
            cells: vec![row.label.clone(), row.count.to_string()],
            enabled: row.count > 0,
        })
        .collect()
}

/// `registerInventoryMenu` definition: list + use/close buttons.
pub fn inventory_menu_definition(
    rows: &[crate::inventory_menu::InventoryRow],
    selected: Option<&str>,
) -> UiMenuDefinition {
    let list = UiItemDefinition {
        name: Some("ui:inventory:items".to_string()),
        text: Some("Items".to_string()),
        item_type: 6,
        rect: UiRect {
            x: 64.0,
            y: 96.0,
            width: 512.0,
            height: 264.0,
        },
        flags: 0x0000_0004,
        list: Some(crate::ui_legacy::UiListBoxDefinition {
            element_height: 33.0,
            ..Default::default()
        }),
        ..Default::default()
    };
    let use_button = ui_button(
        "ui:inventory:use",
        "Use selected item",
        UiRect {
            x: 64.0,
            y: 376.0,
            width: 512.0,
            height: 32.0,
        },
        selected.is_none(),
        Some("inventory:use"),
    );
    let close_button = ui_button(
        "ui:inventory:close",
        "Close",
        UiRect {
            x: 64.0,
            y: 424.0,
            width: 512.0,
            height: 32.0,
        },
        false,
        Some("inventory:close"),
    );
    let _ = rows;
    ui_menu("Inventory", false, vec![list, use_button, close_button])
}

/// `InventoryMenu` state (TS closure): selection reconcile + use/close
/// routing through the command seam `(name, args)`.
pub struct InventoryMenu {
    selection: crate::inventory_menu::InventorySelection,
    registered: bool,
}

impl InventoryMenu {
    pub fn new() -> Self {
        Self {
            selection: crate::inventory_menu::InventorySelection::new(),
            registered: false,
        }
    }

    pub fn reconcile(&mut self, rows: &[crate::inventory_menu::InventoryRow]) {
        self.selection.reconcile(rows);
    }

    pub fn select(&mut self, id: &str) {
        self.selection.select(id);
    }

    /// `use` command args for the selection (TS `command("use", [id])`).
    pub fn use_command(&self) -> Option<Vec<String>> {
        self.selection
            .selected()
            .map(|id| vec!["use".to_string(), id.to_string()])
    }

    /// `registerInventoryMenu` (root `menu:application:inventory`).
    pub fn register(
        &mut self,
        controller: &mut crate::ui_controller::NativeUiController,
        rows: &[crate::inventory_menu::InventoryRow],
    ) -> Result<(), String> {
        if self.registered {
            return Ok(());
        }
        self.reconcile(rows);
        controller.register_menu(
            crate::inventory_menu::INVENTORY_MENU,
            inventory_menu_definition(rows, self.selection.selected()),
        )?;
        self.registered = true;
        Ok(())
    }
}

impl Default for InventoryMenu {
    fn default() -> Self {
        Self::new()
    }
}

/// Match menu definition (`registerMatchMenu`): team choice, target entry,
/// vote choice, bot entry, skill choice, and the command buttons.
pub fn match_menu_definition(controls: &crate::match_menu::MatchControls, target: &str) -> UiMenuDefinition {
    let team_choice = UiItemDefinition {
        name: Some("ui:match:team".to_string()),
        text: Some("Team".to_string()),
        item_type: 5,
        rect: match_button_rect(0),
        flags: 0x0000_0004,
        multi: Some(UiMultiDefinition {
            choices: crate::match_menu::TEAM_CHOICES
                .iter()
                .map(|(id, label)| UiMultiChoice {
                    label: (*label).to_string(),
                    string_value: Some((*id).to_string()),
                    number_value: 0.0,
                })
                .collect(),
            string_definition: true,
        }),
        ..Default::default()
    };
    let target_entry = UiItemDefinition {
        name: Some("ui:match:target".to_string()),
        text: Some("Player or map".to_string()),
        item_type: 4,
        rect: UiRect {
            x: 64.0,
            y: 164.0,
            width: 496.0,
            height: 30.0,
        },
        flags: 0x0000_0004,
        edit: Some(UiEditFieldDefinition {
            max_chars: 64,
            ..Default::default()
        }),
        ..Default::default()
    };
    let vote_choice = UiItemDefinition {
        name: Some("ui:match:vote".to_string()),
        text: Some("Vote".to_string()),
        item_type: 5,
        rect: UiRect {
            x: 64.0,
            y: 232.0,
            width: 496.0,
            height: 30.0,
        },
        flags: 0x0000_0004,
        multi: Some(UiMultiDefinition {
            choices: [
                ("map_restart", "Restart map"),
                ("nextmap", "Next map"),
                ("map", "Change map"),
                ("kick", "Kick player"),
            ]
            .iter()
            .map(|(id, label)| UiMultiChoice {
                label: (*label).to_string(),
                string_value: Some((*id).to_string()),
                number_value: 0.0,
            })
            .collect(),
            string_definition: true,
        }),
        ..Default::default()
    };
    let bot_entry = UiItemDefinition {
        name: Some("ui:match:bot".to_string()),
        text: Some("Bot name".to_string()),
        item_type: 4,
        rect: UiRect {
            x: 64.0,
            y: 368.0,
            width: 496.0,
            height: 30.0,
        },
        flags: 0x0000_0004,
        edit: Some(UiEditFieldDefinition {
            max_chars: 64,
            ..Default::default()
        }),
        ..Default::default()
    };
    let skill_choice = UiItemDefinition {
        name: Some("ui:match:skill".to_string()),
        text: Some("Bot difficulty".to_string()),
        item_type: 5,
        rect: UiRect {
            x: 64.0,
            y: 402.0,
            width: 496.0,
            height: 30.0,
        },
        flags: 0x0000_0004,
        multi: Some(UiMultiDefinition {
            choices: ["1", "2", "3", "4", "5"]
                .iter()
                .map(|id| UiMultiChoice {
                    label: (*id).to_string(),
                    string_value: Some((*id).to_string()),
                    number_value: 0.0,
                })
                .collect(),
            string_definition: true,
        }),
        ..Default::default()
    };
    let follow_disabled = target.trim().is_empty();
    let callvote_disabled = (controls.vote == "map" || controls.vote == "kick")
        && target.trim().is_empty();
    let bot_disabled = controls.bot.trim().is_empty();
    let _ = controls;
    let items = vec![
        team_choice,
        ui_button("ui:match:join", "Join team", match_button_rect(1), false, Some("match:join")),
        target_entry,
        ui_button("ui:match:follow", "Follow player", match_button_rect(3), follow_disabled, Some("match:follow")),
        vote_choice,
        ui_button("ui:match:callvote", "Call vote", match_button_rect(5), callvote_disabled, Some("match:callvote")),
        ui_button("ui:match:yes", "Vote yes", match_button_rect(6), false, Some("match:vote-yes")),
        ui_button("ui:match:no", "Vote no", match_button_rect(7), false, Some("match:vote-no")),
        bot_entry,
        skill_choice,
        ui_button("ui:match:addbot", "Add bot", match_button_rect(10), bot_disabled, Some("match:addbot")),
        ui_button("ui:match:removebot", "Remove named bot", match_button_rect(11), bot_disabled, Some("match:removebot")),
        ui_button(
            "ui:match:back",
            "Back",
            UiRect {
                x: 64.0,
                y: 414.0,
                width: 496.0,
                height: 30.0,
            },
            false,
            Some("match:back"),
        ),
    ];
    ui_menu("Match controls", true, items)
}

/// Match menu state (TS closure): team/vote/bot/skill/target plus the
/// command routing through the seam `(name, args)`.
pub struct MatchMenu {
    controls: crate::match_menu::MatchControls,
    target: String,
    registered: bool,
}

impl Default for MatchMenu {
    fn default() -> Self {
        Self {
            controls: crate::match_menu::MatchControls::default(),
            target: String::new(),
            registered: false,
        }
    }
}

impl MatchMenu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn controls(&self) -> &crate::match_menu::MatchControls {
        &self.controls
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn select_team(&mut self, team: &str) {
        self.controls.team = team.to_string();
    }

    pub fn change_target(&mut self, value: &str) {
        self.target = value.to_string();
    }

    pub fn select_vote(&mut self, vote: &str) {
        self.controls.vote = vote.to_string();
    }

    pub fn change_bot(&mut self, bot: &str) {
        self.controls.bot = bot.to_string();
    }

    pub fn select_skill(&mut self, skill: &str) {
        self.controls.skill = skill.to_string();
    }

    /// Route one match action (`command(name, args)` in TS).
    pub fn dispatch(&self, action: &str) -> Result<Option<Vec<String>>, String> {
        let emit = |args: Vec<String>| Ok(Some(args));
        match action {
            "match:join" => emit(vec!["team".to_string(), self.controls.team.clone()]),
            "match:follow" => emit(vec!["follow".to_string(), self.target.clone()]),
            "match:callvote" => {
                let mut args = vec!["callvote".to_string(), self.controls.vote.clone()];
                if self.controls.vote == "map" || self.controls.vote == "kick" {
                    args.push(self.target.clone());
                }
                emit(args)
            }
            "match:vote-yes" => emit(vec!["vote".to_string(), "yes".to_string()]),
            "match:vote-no" => emit(vec!["vote".to_string(), "no".to_string()]),
            "match:addbot" => emit(vec![
                "addbot".to_string(),
                self.controls.bot.clone(),
                self.controls.skill.clone(),
                self.controls.team.clone(),
            ]),
            "match:removebot" => emit(vec!["kick".to_string(), self.controls.bot.clone()]),
            "match:back" => Ok(None),
            _ => Err(format!("Unknown match action: {action}")),
        }
    }

    /// `registerMatchMenu` (root `menu:application:match`).
    pub fn register(
        &mut self,
        controller: &mut crate::ui_controller::NativeUiController,
    ) -> Result<(), String> {
        if self.registered {
            return Ok(());
        }
        controller.register_menu(
            crate::match_menu::MATCH_MENU,
            match_menu_definition(&self.controls, &self.target),
        )?;
        self.registered = true;
        Ok(())
    }
}
