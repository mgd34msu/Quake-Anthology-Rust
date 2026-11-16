// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease obituary + light kernels. Pure core of
//! `src/content/q2/rerelease/obituary.ts` and `lights.ts`.

use quake_core::numeric::{native_atoi, native_atof};

/// Friendly bit (0x8000000).
pub const FRIENDLY_BIT: i32 = 0x8000000;
/// Target light default radius.
pub const LIGHT_DEFAULT_RADIUS: i32 = 150;
/// Dynamic light color channels.
pub const LIGHT_CHANNEL_DIVISOR: i32 = 255;

/// Generic obituary table.
pub fn generic_obituary(means: i32) -> Option<&'static str> {
    match means {
        23 => Some("suicide"),
        22 => Some("falling"),
        20 => Some("crush"),
        17 => Some("water"),
        18 => Some("slime"),
        19 => Some("lava"),
        25 => Some("explosive"),
        26 => Some("explosive"),
        28 => Some("exit"),
        30 => Some("laser"),
        33 => Some("blaster"),
        27 => Some("hurt"),
        29 => Some("hurt"),
        31 => Some("hurt"),
        38 => Some("gekk"),
        36 => Some("gekk"),
        _ => None,
    }
}

/// Self-kill obituary table.
pub fn self_obituary(means: i32) -> Option<&'static str> {
    match means {
        24 => Some("held_grenade"),
        16 => Some("grenade_splash"),
        7 => Some("grenade_splash"),
        9 => Some("rocket_splash"),
        13 => Some("bfg_blast"),
        39 => Some("trap"),
        53 => Some("dopple_explode"),
        _ => None,
    }
}

/// Kill obituary table.
pub fn kill_obituary(means: i32) -> Option<&'static str> {
    match means {
        1 => Some("blaster"),
        2 => Some("shotgun"),
        3 => Some("sshotgun"),
        4 => Some("machinegun"),
        5 => Some("chaingun"),
        6 => Some("grenade"),
        7 => Some("grenade_splash"),
        8 => Some("rocket"),
        9 => Some("rocket_splash"),
        10 => Some("hyperblaster"),
        11 => Some("railgun"),
        12 => Some("bfg_laser"),
        13 => Some("bfg_blast"),
        14 => Some("bfg_effect"),
        15 => Some("handgrenade"),
        16 => Some("handgrenade_splash"),
        24 => Some("held_grenade"),
        21 => Some("telefrag"),
        57 => Some("telefrag"),
        34 => Some("ripper"),
        35 => Some("phalanx"),
        39 => Some("trap"),
        40 => Some("chainfist"),
        41 => Some("disintegrator"),
        42 => Some("etf_rifle"),
        44 => Some("heatbeam"),
        45 => Some("tesla"),
        46 => Some("prox"),
        47 => Some("nuke"),
        48 => Some("vengeance_sphere"),
        49 => Some("hunter_sphere"),
        50 => Some("defender_sphere"),
        51 => Some("tracker"),
        53 => Some("dopple_explode"),
        54 => Some("dopple_vengeance"),
        55 => Some("dopple_hunter"),
        56 => Some("grapple"),
        _ => None,
    }
}

/// Obituary text template kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObituaryText {
    Own,
    Generic,
    Kill,
    GenericDied,
}

/// Score change for an obituary (victim, attacker, self, friendly).
pub fn obituary_score(
    deathmatch: bool,
    coop: bool,
    self_kill: bool,
    has_attacker: bool,
    friendly: bool,
    no_point_loss: bool,
) -> (i32, i32) {
    if self_kill {
        return (0, 0);
    }
    if has_attacker {
        if deathmatch {
            if !friendly {
                return (0, 1);
            }
            return if no_point_loss { (0, 0) } else { (0, -1) };
        }
        if !coop {
            return (-1, 0);
        }
        return (0, 0);
    }
    if deathmatch && !no_point_loss {
        return (-1, 0);
    }
    (0, 0)
}

/// `q2RereleaseColor` in `content/q2/rerelease/lights.ts` (`ED_LoadColor`):
/// packed integers, float RGBA, or byte RGBA.
pub fn q2_rerelease_color(value: &str) -> i32 {
    if !value.contains(' ') {
        return native_atoi(value);
    }
    let tokens: Vec<&str> = value.trim().split_whitespace().collect();
    let fallbacks = [0.0f64, 0.0, 0.0, 1.0];
    let components: [f64; 4] = [
        tokens.first().map(|t| native_atof(t)).unwrap_or(fallbacks[0]),
        tokens.get(1).map(|t| native_atof(t)).unwrap_or(fallbacks[1]),
        tokens.get(2).map(|t| native_atof(t)).unwrap_or(fallbacks[2]),
        tokens.get(3).map(|t| native_atof(t)).unwrap_or(fallbacks[3]),
    ];
    let multiplier = if components.iter().any(|c| *c > 1.0) { 1.0 } else { 255.0 };
    let channel = |index: usize| (components[index] * multiplier) as i32;
    channel(3) | (channel(2) << 8) | (channel(1) << 16) | (channel(0) << 24)
}

/// Light default radius: 0 -> 150.
pub fn light_radius(radius: i32) -> i32 {
    if radius == 0 {
        LIGHT_DEFAULT_RADIUS
    } else {
        radius
    }
}

/// Light speed: 0 -> 1, else 0.1 / speed.
pub fn light_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        1.0
    } else {
        0.1 / speed
    }
}

/// Light style position: (charCode - 97) / 25.
pub fn style_position(char_code: i32) -> f64 {
    (char_code - 97) as f64 / 25.0
}

/// Light color lerp channel between two packed colors.
pub fn light_channel(target: i32, source: i32, lerp: f64, shift: i32) -> i32 {
    (((target >> shift) & 255) as f64 * lerp + ((source >> shift) & 255) as f64 * (1.0 - lerp))
        as i32
}

/// Dynamic light color component (0..255 -> 0..1).
pub fn light_component(channel: i32) -> f64 {
    ((channel >> 24) & 255) as f64 / LIGHT_CHANNEL_DIVISOR as f64
}

/// Packed light color from a UI32 value.
pub fn light_color(value: i32) -> [f64; 3] {
    [
        (((value >> 24) & 255) as f64) / 255.0,
        (((value >> 16) & 255) as f64) / 255.0,
        (((value >> 8) & 255) as f64) / 255.0,
    ]
}

// ---------------------------------------------------------------------------
// Live spawn/use/flicker/think (`rerelease/lights.ts`
// `Q2RereleaseLights`): `target_light` spawn, `show`, `use`, `flicker`,
// and `think`. Pure decision kernels; the host owns mutation,
// scheduling, and emission. `q2_rerelease_color` above is the TS
// `q2RereleaseColor` (`ED_LoadColor`). Light style strings come from
// the host `lightStyle` hook; the think kernels here consume the
// resolved style verbatim.
// ---------------------------------------------------------------------------

/// Spawn classname handled by `Q2RereleaseLights::spawn`.
pub const LIGHT_CLASSNAME: &str = "target_light";
/// Spawn classnames handled by the lights sub-module.
pub const LIGHT_CLASSNAMES: &[&str] = &[LIGHT_CLASSNAME];
/// Think callback keys (`Q2RereleaseLights::callbacks`), TS order.
pub const LIGHT_THINK: &[&str] = &["rr.target_light_think", "rr.target_light_flicker_think"];
/// Use callback keys (`Q2RereleaseLights::callbacks`).
pub const LIGHT_USE: &[&str] = &["rr.target_light_use"];
/// `use` / `flicker` / `think` step (seconds).
pub const LIGHT_STEP: f64 = 0.1;
/// N64 style offset (`entity.style += 10` on `q64/` maps).
pub const LIGHT_N64_STYLE_OFFSET: i32 = 10;
/// Unseeded style fallback (`hooks.lightStyle(...) || "m"`).
pub const LIGHT_STYLE_FALLBACK: &str = "m";
/// Flicker toggle probability (`random() < 0.5`).
pub const LIGHT_FLICKER_CHANCE: f64 = 0.5;

/// Whether the lights sub-module handles a classname.
pub fn light_spawn(classname: &str) -> bool {
    classname == LIGHT_CLASSNAME
}

/// Spawn interval: `use` fires immediately when spawnflag 1 is set.
pub fn light_immediate_use(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// N64 style offset (`style + 10` on `q64/` maps, else verbatim).
pub fn light_n64_style(style: i32, is_n64: bool) -> i32 {
    if is_n64 {
        style + LIGHT_N64_STYLE_OFFSET
    } else {
        style
    }
}

/// `show` visibility (`(serverFlags & 1) == 0`).
pub fn light_visible(server_flags: i32) -> bool {
    (server_flags & 1) == 0
}

/// `use` toggle: `active = !(active ?? false)`.
pub fn light_use_active(current: bool) -> bool {
    !current
}

/// `use` server-flag write for the toggled state.
pub fn light_use_server_flags(server_flags: i32, active: bool) -> i32 {
    if active {
        server_flags & !1
    } else {
        server_flags | 1
    }
}

/// `use` follow-up after the toggle and `show`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightUseNext {
    Cancel,
    Think,
    Flicker,
    None,
}

/// `use` follow-up: off cancels, on chains to `think`, else flicker.
pub fn light_use_next(active: bool, has_chain: bool, spawnflags: i32) -> LightUseNext {
    if !active {
        LightUseNext::Cancel
    } else if has_chain {
        LightUseNext::Think
    } else if (spawnflags & 4) != 0 {
        LightUseNext::Flicker
    } else {
        LightUseNext::None
    }
}

/// Flicker toggle (`random() < 0.5` flips the hidden bit).
pub fn light_flicker_flags(server_flags: i32, random: f64) -> i32 {
    if random < LIGHT_FLICKER_CHANCE {
        server_flags ^ 1
    } else {
        server_flags
    }
}

/// `think` flicker gate: spawnflag 4 plus a winning random draw.
pub fn light_think_flicker(spawnflags: i32, random: f64) -> bool {
    (spawnflags & 4) != 0 && random < LIGHT_FLICKER_CHANCE
}

/// Resolved style fallback: empty strings become `"m"`.
pub fn light_style_or_default(style: &str) -> &str {
    if style.is_empty() {
        LIGHT_STYLE_FALLBACK
    } else {
        style
    }
}

/// `think` style index: `trunc(delay) % style.len()` (guarded).
pub fn light_think_index(delay: f64, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let truncated = delay.trunc() as i64;
    truncated.rem_euclid(len as i64) as usize
}

/// `think` lerp fraction: fractional part of the accumulated delay.
pub fn light_think_fraction(delay: f64) -> f64 {
    delay.rem_euclid(1.0)
}

/// `think` lerp: spawnflag 2 holds, else blends toward the next value.
pub fn light_think_lerp(spawnflags: i32, current: f64, next: f64, fraction: f64) -> f64 {
    if (spawnflags & 2) != 0 {
        current
    } else {
        next * fraction + current * (1.0 - fraction)
    }
}

/// `think` accumulated delay (`delay += speed`).
pub fn light_think_delay(delay: f64, speed: f64) -> f64 {
    delay + speed
}

/// `think` skin from target and source colors at a lerp.
pub fn light_think_skin(target_skin: i32, source_skin: i32, lerp: f64) -> i32 {
    (light_channel(target_skin, source_skin, lerp, 8) << 8)
        | (light_channel(target_skin, source_skin, lerp, 16) << 16)
        | (light_channel(target_skin, source_skin, lerp, 24) << 24)
}

#[cfg(test)]
mod q2_rerelease_lights_tests {
    use super::*;

    #[test]
    fn obituary_tables() {
        assert_eq!(generic_obituary(23), Some("suicide"));
        assert_eq!(generic_obituary(19), Some("lava"));
        assert_eq!(generic_obituary(36), Some("gekk"));
        assert_eq!(generic_obituary(1), None);
        assert_eq!(self_obituary(24), Some("held_grenade"));
        assert_eq!(self_obituary(53), Some("dopple_explode"));
        assert_eq!(self_obituary(1), None);
        assert_eq!(kill_obituary(1), Some("blaster"));
        assert_eq!(kill_obituary(56), Some("grapple"));
        assert_eq!(kill_obituary(43), None);
        assert_eq!(FRIENDLY_BIT, 0x8000000);
        let (v, a) = obituary_score(true, false, false, true, false, false);
        assert_eq!((v, a), (0, 1));
        let (v, a) = obituary_score(true, false, false, true, true, false);
        assert_eq!((v, a), (0, -1));
        let (v, a) = obituary_score(false, false, false, false, false, false);
        assert_eq!((v, a), (0, 0));
    }

    #[test]
    fn lights() {
        assert_eq!(light_radius(0), 150);
        assert_eq!(light_radius(200), 200);
        assert_eq!(light_speed(0.0), 1.0);
        assert!((light_speed(2.0) - 0.05).abs() < 1e-9);
        assert!((style_position(122) - 1.0).abs() < 1e-9);
        assert_eq!(light_channel(0xff000000u32 as i32, 0, 0.5, 24), 127);
        assert_eq!(
            light_color(0xff804020u32 as i32),
            [1.0, 0x80 as f64 / 255.0, 0x40 as f64 / 255.0]
        );
        assert_eq!(light_component(0x00000000u32 as i32), 0.0);
    }

    #[test]
    fn color_decode() {
        assert_eq!(q2_rerelease_color("123"), 123);
        assert_eq!(q2_rerelease_color("1 0.5 0 1"), 0xFF7F00FFu32 as i32);
        assert_eq!(q2_rerelease_color("2 0 0 1"), 0x02000001u32 as i32);
        assert_eq!(q2_rerelease_color("1 0"), 0xFF0000FFu32 as i32);
    }
}
