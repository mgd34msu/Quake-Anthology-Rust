// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 target/trigger entities. Port of the pure core of
//! `src/content/q2/foundation/targets.ts` (g_trigger.c, g_target.c, g_misc.c).
//! Use/touch callbacks are host wiring; the spawn/threshold math is exact.

/// Key-flag spawnflag bits.
pub const KEYFLAG_NOEFFECT: i32 = 1;
pub const KEYFLAG_MOUSEONCE: i32 = 2;
pub const KEYFLAG_MONSTER: i32 = 4;

/// Inverse of `rotateQ2Landmark` (landmark carry): negate angles, same order.
pub fn unrotate_q2_landmark(vector: [f64; 3], angles: [f64; 3]) -> [f64; 3] {
    crate::q2_environment::rotate_q2_landmark(vector, [-angles[0], -angles[1], -angles[2]])
}

/// trigger_multiple setup: trigger_once flips flag 1 into flag 4 and waits
/// forever; wait defaults to 0.2; rotated brushes get movedir; solid is
/// none when flag 4 is set.
pub fn trigger_multiple_setup(
    is_once: bool,
    spawnflags: i32,
    wait: f64,
    rotated: bool,
) -> (i32, f64, bool, bool) {
    let (flags, wait) = if is_once {
        ((spawnflags & !1) | 4, -1.0)
    } else if wait == 0.0 {
        (spawnflags, 0.2)
    } else {
        (spawnflags, wait)
    };
    (flags, wait, rotated, flags & 4 != 0)
}

/// Touch_Multi gating: solid trigger only; players blocked by flag 2,
/// monsters blocked by flag 1 clear; opposing movedir blocks.
pub fn touch_multi_allowed(
    solid_is_trigger: bool,
    is_player: bool,
    is_monster: bool,
    spawnflags: i32,
    contact_dot: f64,
) -> bool {
    if !solid_is_trigger {
        return false;
    }
    if is_player {
        if spawnflags & 2 != 0 {
            return false;
        }
    } else if is_monster {
        if spawnflags & 1 == 0 {
            return false;
        }
    } else {
        return false;
    }
    contact_dot >= 0.0
}

/// Speaker noise: append .wav when missing; volume default 1; attenuation
/// -1 means author-loop (rerelease loop flags give -1 else 0), else the
/// authored value or rerelease-loop 3 / classic 1. Initial sound plays when
/// flag 1 is set.
pub fn speaker_setup(
    noise: &str,
    volume: f64,
    attenuation: f64,
    rerelease: bool,
    spawnflags: i32,
) -> (String, f64, f64, bool) {
    let noise = if noise.contains(".wav") {
        noise.to_string()
    } else {
        format!("{}.wav", noise)
    };
    let rerelease_loop = rerelease && spawnflags & 3 != 0;
    let attenuation = if attenuation == -1.0 {
        if rerelease_loop {
            -1.0
        } else {
            0.0
        }
    } else if attenuation != 0.0 {
        attenuation
    } else if rerelease_loop {
        3.0
    } else {
        1.0
    };
    let volume = if volume != 0.0 { volume } else { 1.0 };
    (noise, volume, attenuation, spawnflags & 1 != 0)
}

/// Shared loop attenuation: classic 1; rerelease -1 -> 0, positive non-3
/// scaled by /5, else 1.
pub fn speaker_loop_attenuation(rerelease: bool, attenuation: f64) -> f64 {
    if !rerelease {
        return 1.0;
    }
    if attenuation == -1.0 {
        0.0
    } else if attenuation > 0.0 && attenuation != 3.0 {
        attenuation / 5.0
    } else {
        1.0
    }
}

/// func_timer: wait default 1, random capped below wait - frame.
pub fn timer_wait(wait: f64, random: f64, frame: f64) -> (f64, f64) {
    let wait = if wait != 0.0 { wait } else { 1.0 };
    (wait, random.min(wait - frame))
}

/// Changelevel map split: `map$spawnpoint` -> (map, spawnpoint); `*` in the
/// map clears the low server flags byte.
pub fn changelevel_split(map: &str) -> (&str, &str, bool) {
    let clear_flags = map.contains('*');
    match map.find('$') {
        None => (map, "", clear_flags),
        Some(sep) => (&map[..sep], &map[sep + 1..], clear_flags),
    }
}

/// fact1 -> fact3 gets its secret suffix.
pub fn changelevel_map(from: &str, to: &str) -> String {
    if from.eq_ignore_ascii_case("fact1") && to.eq_ignore_ascii_case("fact3") {
        "fact3$secret1".to_string()
    } else {
        to.to_string()
    }
}

/// Worldspawn lightstyle patterns (12, styles 0..11).
pub const WORLD_LIGHTSTYLES: [&str; 12] = [
    "m",
    "mmnmmommommnonmmonqnmmo",
    "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
    "mmmmmaaaaammmmmaaaaaabcdefgabcdefg",
    "mamamamamama",
    "jklmnopqrstuvwxyzyxwvutsrqponmlkj",
    "nmonqnmomnmomomno",
    "mmmaaaabcdefgmmmmaaaammmaamm",
    "mmmaaammmaaammmabcdefaaaammmmabcdefmmmaaaa",
    "aaaaaaaazzzzzzzz",
    "mmamammmmammamamaaamammma",
    "abcdefghijklmnopqrrqponmlkjihgfedcba",
];

/// Light pattern: flag 1 gives "a", else "m".
pub fn light_pattern(spawnflags: i32) -> &'static str {
    if spawnflags & 1 != 0 {
        "a"
    } else {
        "m"
    }
}

/// Target delay schedule delay: max(0, wait).
pub fn target_delay(wait: f64) -> f64 {
    wait.max(0.0)
}

/// Explosion radius: damage + 40 (means 25), splash means count default 32.
pub fn explosion_radius(damage: f64) -> f64 {
    damage + 40.0
}
pub const EXPLOSION_MEANS: i32 = 25;
pub const TARGET_SPLASH_DEFAULT_COUNT: i32 = 32;
pub const SPLASH_MEANS: i32 = 29;

/// Teleport touch: flag 1 restricts to players; needs health >= 1.
pub fn teleport_allowed(spawnflags: i32, is_player: bool, health: f64) -> bool {
    if spawnflags & 1 != 0 && !is_player {
        return false;
    }
    health >= 1.0
}

/// Counter centerprint: "N more to go..." while counting, completion text at 0.
pub fn counter_text(count: i32) -> String {
    if count == 0 {
        "Sequence completed!".to_string()
    } else {
        format!("{} more to go...", count)
    }
}

/// Key retry cooldown: 5s.
pub const KEY_RETRY_COOLDOWN: f64 = 5.0;

/// Help button slot: flag 1 -> slot 1, else slot 2.
pub fn help_slot(spawnflags: i32) -> i32 {
    if spawnflags & 1 != 0 {
        1
    } else {
        2
    }
}

// ---------------------------------------------------------------------------
// `createQ2TargetModule` factory (`src/content/q2/foundation/targets.ts`)
// ---------------------------------------------------------------------------

/// `createQ2TargetModule` spawn route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSpawn {
    Worldspawn,
    Info,
    Remove,
    Light,
    DynamicLight,
    Speaker,
    Timer,
    TriggerMultiple,
    Relay,
    Teleport,
    Delay,
    Static,
    Portal,
    Always,
    Counter,
    Key,
    Help,
    SecretOrGoal,
    ChangeLevel,
    Explosion,
    Splash,
    Poi,
    Areaportal,
}

/// `createQ2TargetModule` classname dispatch (`None` = unhandled).
pub fn target_spawn_route(classname: &str, rerelease: bool) -> Option<TargetSpawn> {
    match classname {
        "worldspawn" => Some(TargetSpawn::Worldspawn),
        "info_player_start" | "info_player_coop" | "info_player_deathmatch"
        | "info_player_intermission" | "info_notnull" | "info_landmark"
        | "func_group" | "target_location" | "target_position"
        | "info_player_team1" | "info_player_team2" | "info_player_single"
        | "info_spectator" | "info_camp" | "info_podium" => Some(TargetSpawn::Info),
        "info_null" => Some(TargetSpawn::Remove),
        "light" => Some(TargetSpawn::Light),
        "dynamic_light" => Some(TargetSpawn::DynamicLight),
        "target_speaker" => Some(TargetSpawn::Speaker),
        "func_timer" => Some(TargetSpawn::Timer),
        "trigger_once" | "trigger_multiple" => Some(TargetSpawn::TriggerMultiple),
        "trigger_relay" | "target_relay" => Some(TargetSpawn::Relay),
        "trigger_teleport" => Some(TargetSpawn::Teleport),
        "target_delay" => Some(TargetSpawn::Delay),
        "func_static" => Some(TargetSpawn::Static),
        "misc_portal_surface" | "misc_portal_camera" => Some(TargetSpawn::Portal),
        "trigger_always" => Some(TargetSpawn::Always),
        "trigger_counter" => Some(TargetSpawn::Counter),
        "trigger_key" => Some(TargetSpawn::Key),
        "target_help" => Some(TargetSpawn::Help),
        "target_secret" | "target_goal" => Some(TargetSpawn::SecretOrGoal),
        "target_changelevel" => Some(TargetSpawn::ChangeLevel),
        "target_explosion" => Some(TargetSpawn::Explosion),
        "target_splash" => Some(TargetSpawn::Splash),
        "target_poi" if rerelease => Some(TargetSpawn::Poi),
        "func_areaportal" => Some(TargetSpawn::Areaportal),
        _ => None,
    }
}

/// `targetCallbacks` think/use/touch registration names.
pub const TARGET_THINKS: [&str; 4] = ["multi_wait", "func_timer_think", "target_explosion_explode", "target_delay_fire"];
/// `targetCallbacks` use names.
pub const TARGET_USES: [&str; 17] = [
    "dynamic_light_use",
    "Use_Multi",
    "Use_Target_Speaker",
    "func_timer_use",
    "use_target_changelevel",
    "light_use",
    "trigger_relay_use",
    "trigger_counter_use",
    "trigger_key_use",
    "use_target_help",
    "use_target_secret_or_goal",
    "use_target_explosion",
    "use_target_splash",
    "use_target_poi",
    "Use_Areaportal",
    "target_delay_use",
    "func_static_use",
];
/// `targetCallbacks` touch names.
pub const TARGET_TOUCHES: [&str; 2] = ["touch_multi", "teleport_touch"];

/// Worldspawn body-queue count (8 invisible `bodyque` entities).
pub const WORLDSPAWN_BODYQUE_COUNT: usize = 8;

/// `light` spawn: styled light keeps the entity; otherwise removed.
pub fn light_kept(targetname_empty: bool, deathmatch: bool) -> bool {
    !targetname_empty && !deathmatch
}

/// `trigger_always` delay floor: `max(delay, 0.2)`.
pub fn trigger_always_delay(delay: f64) -> f64 {
    delay.max(0.2)
}

/// `trigger_counter` pre-count default (`count || 2`).
pub fn trigger_counter_count(count: i32) -> i32 {
    if count != 0 {
        count
    } else {
        2
    }
}

/// `target_splash` count default (`count || 32`).
pub fn target_splash_count(count: i32) -> i32 {
    if count != 0 {
        count
    } else {
        TARGET_SPLASH_DEFAULT_COUNT
    }
}

/// `target_delay` use: schedule after `max(0, wait)` (fire-and-forget).
pub fn target_delay_fire(wait: f64) -> bool {
    let _ = wait;
    true
}

#[cfg(test)]
mod target_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn landmark_cases() {
        // unrotate uses the same pitch/roll/yaw order with negated angles:
        // for a single 90-degree axis it equals the negated-axis rotate
        let u = unrotate_q2_landmark([1.0, 0.0, 0.0], [0.0, 90.0, 0.0]);
        assert!(near(u[0], 0.0) && near(u[1], -1.0));
        let u = unrotate_q2_landmark([0.0, 1.0, 0.0], [90.0, 0.0, 0.0]);
        assert!(near(u[1], 0.0) && near(u[2], -1.0));
    }

    #[test]
    fn multi_cases() {
        let (f, w, _, solid) = trigger_multiple_setup(true, 1, 0.0, false);
        assert_eq!((f, w, solid), (4, -1.0, true));
        let (_, w, _, solid) = trigger_multiple_setup(false, 0, 0.0, true);
        assert!(near(w, 0.2) && !solid);
        assert!(touch_multi_allowed(true, true, false, 0, 0.0));
        assert!(!touch_multi_allowed(true, true, false, 2, 0.0));
        assert!(touch_multi_allowed(true, false, true, 1, 0.0));
        assert!(!touch_multi_allowed(true, false, true, 0, 0.0));
        assert!(!touch_multi_allowed(true, false, false, 0, 0.0));
        assert!(!touch_multi_allowed(false, true, false, 0, 0.0));
        assert!(!touch_multi_allowed(true, true, false, 0, -0.5));
    }

    #[test]
    fn speaker_timer_cases() {
        let (n, v, a, s) = speaker_setup("ambient", 0.0, -1.0, true, 1);
        assert_eq!(n, "ambient.wav");
        assert!(near(v, 1.0) && near(a, -1.0) && s);
        let (_, _, a, _) = speaker_setup("x.wav", 2.0, 5.0, true, 0);
        assert!(near(a, 5.0));
        let (_, _, a, _) = speaker_setup("x.wav", 2.0, 0.0, true, 1);
        assert!(near(a, 3.0));
        let (_, _, a, _) = speaker_setup("x.wav", 2.0, 0.0, false, 1);
        assert!(near(a, 1.0));
        assert!(near(speaker_loop_attenuation(false, -1.0), 1.0));
        assert!(near(speaker_loop_attenuation(true, -1.0), 0.0));
        assert!(near(speaker_loop_attenuation(true, 10.0), 2.0));
        assert!(near(speaker_loop_attenuation(true, 3.0), 1.0));
        let (w, r) = timer_wait(0.0, 2.0, 0.1);
        assert!(near(w, 1.0) && near(r, 0.9));
    }

    #[test]
    fn level_light_cases() {
        assert_eq!(changelevel_split("mymap"), ("mymap", "", false));
        assert_eq!(changelevel_split("a$b"), ("a", "b", false));
        assert_eq!(changelevel_split("*hub"), ("*hub", "", true));
        assert_eq!(changelevel_map("fact1", "fact3"), "fact3$secret1");
        assert_eq!(changelevel_map("fact1", "other"), "other");
        assert_eq!(WORLD_LIGHTSTYLES.len(), 12);
        assert_eq!(light_pattern(1), "a");
        assert_eq!(light_pattern(0), "m");
        assert!(near(target_delay(-1.0), 0.0) && near(target_delay(0.5), 0.5));
        assert!(near(explosion_radius(100.0), 140.0));
        assert!(teleport_allowed(0, false, 100.0));
        assert!(!teleport_allowed(1, false, 100.0));
        assert!(!teleport_allowed(0, true, 0.0));
        assert_eq!(counter_text(0), "Sequence completed!");
        assert_eq!(counter_text(3), "3 more to go...");
        assert_eq!(help_slot(1), 1);
        assert_eq!(help_slot(0), 2);
    }
}
