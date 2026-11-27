// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease obituary, light kernels, and the `Q2RereleaseLights`
//! live layer. Pure core + spawn/use/flicker/think orchestration of
//! `src/content/q2/rerelease/obituary.ts` and `lights.ts`; the host owns
//! `pickTarget`, `random`, `link`, `schedule`, `cancel` and `dynamic-light`
//! emission, which the `*_exec` return values feed.

use crate::q2_entities::{number_field, Q2SpawnFields};
use quake_core::numeric::{native_atof, native_atoi};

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
    let tokens: Vec<&str> = value.split_whitespace().collect();
    let fallbacks = [0.0f64, 0.0, 0.0, 1.0];
    let components: [f64; 4] = [
        tokens
            .first()
            .map(|t| native_atof(t))
            .unwrap_or(fallbacks[0]),
        tokens
            .get(1)
            .map(|t| native_atof(t))
            .unwrap_or(fallbacks[1]),
        tokens
            .get(2)
            .map(|t| native_atof(t))
            .unwrap_or(fallbacks[2]),
        tokens
            .get(3)
            .map(|t| native_atof(t))
            .unwrap_or(fallbacks[3]),
    ];
    let multiplier = if components.iter().any(|c| *c > 1.0) {
        1.0
    } else {
        255.0
    };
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

// ---------------------------------------------------------------------------
// Live `Q2RereleaseLights` orchestration (`rerelease/lights.ts`): `spawn` /
// `use` / `flicker` / `think` over an entity view. Like
// `q2_foundation_lights` the functions are pure: they return the stored
// field writes plus the `dynamic-light` emit payload and the schedule /
// cancel decision, and the host applies them (`pickTarget` resolves
// `entity.target` into `chain`; `random` feeds the flicker gates;
// `lightStyle` output passes through `light_style_or_default`).
// ---------------------------------------------------------------------------

/// Think callback for the chain leg (`rr.target_light_think`).
pub const LIGHT_THINK_CALLBACK: &str = "rr.target_light_think";
/// Think callback for the flicker leg (`rr.target_light_flicker_think`).
pub const LIGHT_FLICKER_CALLBACK: &str = "rr.target_light_flicker_think";
/// Use callback (`rr.target_light_use`).
pub const LIGHT_USE_CALLBACK: &str = "rr.target_light_use";

/// Entity view read by `Q2RereleaseLights` orchestration: the `Q2Entity`
/// fields the TS touches plus the body origin (`game.body(entity).origin`)
/// and the spawn fields (`"radius"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetLightEntity<'a> {
    pub actor: u32,
    pub classname: &'a str,
    pub target: &'a str,
    pub spawnflags: i32,
    pub server_flags: i32,
    pub skin: i32,
    pub count: i32,
    pub frame: i32,
    pub speed: f64,
    pub delay: f64,
    pub style: i32,
    pub chain: Option<u32>,
    pub origin: [f64; 3],
    pub spawn: &'a Q2SpawnFields,
}

/// `dynamic-light` emit payload (`Q2RereleaseEvent` `kind: "dynamic-light"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicLightEmit {
    pub actor: u32,
    pub origin: [f64; 3],
    pub radius: i32,
    pub color: [f64; 3],
    pub visible: bool,
}

/// `show` (`visible` from server flag 1; emit the payload).
pub fn target_light_show(entity: &TargetLightEntity) -> DynamicLightEmit {
    DynamicLightEmit {
        actor: entity.actor,
        origin: entity.origin,
        radius: entity.frame,
        color: light_color(entity.skin),
        visible: light_visible(entity.server_flags),
    }
}

/// `spawn` result: `None` for a non-`target_light` classname. `has_use` is
/// always set; `link` is always set; `immediate_use` runs `use` when
/// spawnflag 1 is set (its emit + schedule decision are separate from the
/// closing `show` emit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetLightSpawnExec {
    pub visible: bool,
    pub server_flags: i32,
    pub frame: i32,
    pub count: i32,
    pub chain: Option<u32>,
    pub speed: f64,
    pub style: i32,
    pub link: bool,
    pub emitted: DynamicLightEmit,
    pub immediate_use: Option<TargetLightUseExec>,
}

/// `spawn`: hide, stamp flag 1, frame from `"radius"` (0 -> 150), count
/// from skin, `chain` from `pickTarget` (ignored for an empty target),
/// immediate `use` on spawnflag 1 before the speed transform and the N64
/// style offset. `chain` / `is_n64` are the host-resolved values.
pub fn target_light_spawn(
    entity: &TargetLightEntity,
    chain: Option<u32>,
    is_n64: bool,
) -> Option<TargetLightSpawnExec> {
    if entity.classname != LIGHT_CLASSNAME {
        return None;
    }
    let mut server_flags = entity.server_flags | 1;
    let frame = light_radius(number_field(entity.spawn, "radius", 0.0) as i32);
    let count = entity.skin;
    let chain = if entity.target.is_empty() {
        None
    } else {
        chain
    };
    let mut post = *entity;
    post.server_flags = server_flags;
    post.count = count;
    post.frame = frame;
    post.chain = chain;
    let immediate_use = if light_immediate_use(entity.spawnflags) {
        let use_exec = target_light_use(&post, false);
        server_flags = use_exec.server_flags;
        Some(use_exec)
    } else {
        None
    };
    let speed = light_speed(entity.speed);
    let style = light_n64_style(entity.style, is_n64);
    let mut emitted_view = post;
    emitted_view.server_flags = server_flags;
    let emitted = target_light_show(&emitted_view);
    Some(TargetLightSpawnExec {
        visible: emitted.visible,
        server_flags,
        frame,
        count,
        chain,
        speed,
        style,
        link: true,
        emitted,
        immediate_use,
    })
}

/// `use` result: toggled active / server flags, the re-emit, and the
/// follow-up (`Cancel` / `Think` / `Flicker` / `None`, `LIGHT_STEP` later).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetLightUseExec {
    pub active: bool,
    pub server_flags: i32,
    pub visible: bool,
    pub emitted: DynamicLightEmit,
    pub next: LightUseNext,
    pub schedule_delay: Option<f64>,
    pub think_callback: Option<&'static str>,
}

/// `use`: flip the active map entry, rewrite flag 1, re-emit, then cancel
/// when off, schedule `think` with a chain, or schedule `flicker` on
/// spawnflag 4. `active` is the map entry before the toggle.
pub fn target_light_use(entity: &TargetLightEntity, active: bool) -> TargetLightUseExec {
    let active = light_use_active(active);
    let server_flags = light_use_server_flags(entity.server_flags, active);
    let mut shown = *entity;
    shown.server_flags = server_flags;
    let emitted = target_light_show(&shown);
    let next = light_use_next(active, entity.chain.is_some(), entity.spawnflags);
    let (schedule_delay, think_callback) = match next {
        LightUseNext::Cancel | LightUseNext::None => (None, None),
        LightUseNext::Think => (Some(LIGHT_STEP), Some(LIGHT_THINK_CALLBACK)),
        LightUseNext::Flicker => (Some(LIGHT_STEP), Some(LIGHT_FLICKER_CALLBACK)),
    };
    TargetLightUseExec {
        active,
        server_flags,
        visible: emitted.visible,
        emitted,
        next,
        schedule_delay,
        think_callback,
    }
}

/// `flicker` result: toggled flag 1 (on a winning draw), the re-emit, and
/// the unconditional re-schedule of `flicker` `LIGHT_STEP` later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetLightFlickerExec {
    pub server_flags: i32,
    pub visible: bool,
    pub emitted: DynamicLightEmit,
    pub reschedule: bool,
}

/// `flicker`: flip flag 1 on a winning random draw and re-schedule itself.
pub fn target_light_flicker(entity: &TargetLightEntity, random: f64) -> TargetLightFlickerExec {
    let server_flags = light_flicker_flags(entity.server_flags, random);
    let mut shown = *entity;
    shown.server_flags = server_flags;
    let emitted = target_light_show(&shown);
    TargetLightFlickerExec {
        server_flags,
        visible: emitted.visible,
        emitted,
        reschedule: true,
    }
}

/// `think` result: the flicker-gated flag, accumulated delay, lerped skin,
/// the re-emit, and the re-schedule of `think` `LIGHT_STEP` later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetLightThinkExec {
    pub server_flags: i32,
    pub delay: f64,
    pub skin: i32,
    pub visible: bool,
    pub emitted: DynamicLightEmit,
    pub reschedule: bool,
}

/// `think`: flicker gate, `"m"`-fallback style, `delay += speed`, lerp the
/// target-into-source skin, re-emit, re-schedule itself. `style` is the
/// host `lightStyle` result; `target_skin` is `None` when the chain target
/// died (`None` stands for the TS throw `"target_light lost its source
/// color target"`). Styles are ASCII (one `charCodeAt` per byte).
pub fn target_light_think(
    entity: &TargetLightEntity,
    style: &str,
    target_skin: Option<i32>,
    random: f64,
) -> Option<TargetLightThinkExec> {
    let server_flags = if light_think_flicker(entity.spawnflags, random) {
        entity.server_flags ^ 1
    } else {
        entity.server_flags
    };
    let target_skin = target_skin?;
    let style = light_style_or_default(style);
    let delay = light_think_delay(entity.delay, entity.speed);
    let bytes = style.as_bytes();
    let index = light_think_index(delay, bytes.len());
    let current = style_position(bytes[index] as i32);
    let fraction = light_think_fraction(delay);
    let next = style_position(bytes[(index + 1) % bytes.len()] as i32);
    let lerp = light_think_lerp(entity.spawnflags, current, next, fraction);
    let skin = light_think_skin(target_skin, entity.count, lerp);
    let mut shown = *entity;
    shown.server_flags = server_flags;
    shown.skin = skin;
    let emitted = target_light_show(&shown);
    Some(TargetLightThinkExec {
        server_flags,
        delay,
        skin,
        visible: emitted.visible,
        emitted,
        reschedule: true,
    })
}
