// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease entities kernels. Pure core of
//! `src/content/q2/rerelease/entities.ts`: flare flags, sky defaults,
//! flashlight gating, fog transitions, coop relay timing, POI stage,
//! autosave, and health-bar fractions.

/// Flare render flag base.
pub const FLARE_FLAGS: i32 = 0x200000;
/// Flare style flag / image flag.
pub const FLARE_IMAGE: i32 = 256;
/// Flashlight entity flag.
pub const FL_FLASHLIGHT: i32 = 0x400000;
/// Flashlight velocity threshold (squared).
pub const FLASHLIGHT_SPEED2: f64 = 32.0;
/// Fog transition cap (ms).
pub const FOG_TRANSITION_CAP: f64 = 65535.0;
/// Default sky name.
pub const DEFAULT_SKY: &str = "unit1_";
/// Default sky axis.
pub const DEFAULT_SKY_AXIS: [f64; 3] = [0.0, 0.0, 1.0];
/// Autosave minimum (TS `autoSaveMinimumTime` default).
pub const AUTOSAVE_MIN: f64 = 60.0;
/// Health-bar slots.
pub const HEALTH_BAR_SLOTS: usize = 2;

/// Flare render flags from spawnflags/image presence.
pub fn flare_flags(spawnflags: i32, has_image: bool) -> i32 {
    let mut flags = FLARE_FLAGS | ((spawnflags & 7) << 10);
    if (spawnflags & 8) != 0 {
        flags |= 1;
    }
    if has_image {
        flags |= FLARE_IMAGE;
    }
    flags
}

/// Flare bounds half-extent.
pub const FLARE_BOUNDS: f64 = 32.0;

/// Sky name default.
pub fn sky_name(name: Option<&str>) -> String {
    name.unwrap_or(DEFAULT_SKY).to_string()
}

/// Sky autorotate default.
pub fn sky_autorotate(value: Option<i32>) -> bool {
    value.unwrap_or(1) != 0
}

/// Fog transition milliseconds for a non-instant transition.
pub fn fog_transition_ms(seconds: f64) -> i32 {
    (0.0f64.max(seconds * 1000.0).min(FOG_TRANSITION_CAP)).trunc() as i32
}

/// Fog touch gating: timestamp in the future blocks.
pub fn fog_gated(timestamp: f64, now: f64) -> bool {
    timestamp > now
}

/// Flashlight touch: style 1 on, style 2 off, else velocity-facing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlashlightTouch {
    On,
    Off,
    Face,
    None,
}

/// Flashlight touch decision from style/velocity facing.
pub fn flashlight_touch(style: i32, speed2: f64, facing: f64) -> FlashlightTouch {
    if style == 1 {
        FlashlightTouch::On
    } else if style == 2 {
        FlashlightTouch::Off
    } else if speed2 > FLASHLIGHT_SPEED2 {
        if facing > 0.0 {
            FlashlightTouch::On
        } else {
            FlashlightTouch::Off
        }
    } else {
        FlashlightTouch::None
    }
}

/// Coop relay centerprint throttle.
pub const RELAY_THROTTLE: f64 = 5.0;

/// POI stage gating: stage above count blocks.
pub fn poi_blocked(stage: i32, count: i32) -> bool {
    count != 0 && stage > count
}

/// POI nearest master flag.
pub const POI_NEAREST: i32 = 1;
/// POI dynamic selection flag.
pub const POI_DYNAMIC: i32 = 2;
/// POI fallback flag.
pub const POI_FALLBACK: i32 = 4;

/// Autosave eligibility.
pub fn autosave_due(now: f64, last: f64, minimum: f64) -> bool {
    now - last > minimum
}

/// Cross-unit thought trigger: all target flags set.
pub fn cross_unit_fires(spawnflags: i32, flags: i32) -> bool {
    spawnflags == (flags & 0xff00ff & spawnflags)
}

/// Health-bar fraction: clamp(health / maxHealth, 0, 1).
pub fn health_fraction(health: f64, max_health: f64) -> f64 {
    if max_health == 0.0 {
        0.0
    } else {
        (health / max_health).clamp(0.0, 1.0)
    }
}

/// Health-bar empty state.
pub fn health_empty(health: f64, dead_until: Option<f64>) -> bool {
    dead_until.is_some() || health <= 0.0
}

/// World-text color table index 0..7.
pub fn world_text_color(sounds: i32) -> Option<[f64; 4]> {
    match sounds {
        0 => Some([1.0, 1.0, 1.0, 1.0]),
        1 => Some([1.0, 0.0, 0.0, 1.0]),
        2 => Some([0.0, 0.0, 1.0, 1.0]),
        3 => Some([0.0, 1.0, 0.0, 1.0]),
        4 => Some([1.0, 1.0, 0.0, 1.0]),
        5 => Some([0.0, 0.0, 0.0, 1.0]),
        6 => Some([0.0, 1.0, 1.0, 1.0]),
        7 => Some([116.0 / 255.0, 61.0 / 255.0, 50.0 / 255.0, 1.0]),
        _ => None,
    }
}

/// World-text yaw: angleMod(y) + 180, wrapped at 360.
pub fn world_text_yaw(y: f64) -> f64 {
    let mut yaw = y % 360.0;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    yaw += 180.0;
    if yaw > 360.0 {
        yaw - 360.0
    } else {
        yaw
    }
}

/// World-text size: radius 0 -> 0.2.
pub fn world_text_size(radius: f64) -> f64 {
    if radius == 0.0 {
        0.2
    } else {
        radius
    }
}

/// Server flag clear on `*` changelevel maps.
pub fn server_flags_cleared(map: &str, flags: i32) -> i32 {
    if map.contains('*') {
        flags & 0x0000ff00
    } else {
        flags
    }
}

// ---------------------------------------------------------------------------
// Live dispatch: `Q2RereleaseEntities::spawn` switch and the
// `Q2RereleaseModule` callback merges (`rerelease/entities.ts`,
// `rerelease/index.ts`). Kernels above supply the formulas; this layer
// owns registration order and fail-closed spawn dispatch.
// ---------------------------------------------------------------------------

/// Spawn classnames handled by `Q2RereleaseEntities::spawn` (TS switch).
/// `worldspawn` is host-owned (fog/sky capture returns false, not handled).
pub const RERELEASE_ENTITY_CLASSNAMES: &[&str] = &[
    "misc_flare",
    "info_world_text",
    "trigger_flashlight",
    "trigger_fog",
    "trigger_coop_relay",
    "target_poi",
    "target_music",
    "target_changelevel",
    "target_sky",
    "target_crossunit_trigger",
    "target_crossunit_target",
    "target_autosave",
    "target_achievement",
    "target_story",
    "target_healthbar",
    "func_animation",
    "info_nav_lock",
    "misc_hologram",
    "misc_lavaball",
    "misc_player_mannequin",
    "misc_model",
];

/// Deathmatch-removed entity classnames (`Q2RereleaseEntities::spawn`).
pub const DEATHMATCH_REMOVED: &[&str] = &[
    "target_poi",
    "target_crossunit_trigger",
    "target_crossunit_target",
    "target_autosave",
    "target_achievement",
    "target_story",
    "target_healthbar",
];

/// Whether `Q2RereleaseEntities::spawn` handles a classname (host falls
/// through on false, including `worldspawn`).
pub fn rerelease_entity_spawn(classname: &str, deathmatch: bool) -> bool {
    if !RERELEASE_ENTITY_CLASSNAMES.contains(&classname) {
        return false;
    }
    if deathmatch && DEATHMATCH_REMOVED.contains(&classname) {
        // Handled but immediately removed in deathmatch; the host treats
        // this as consumed (returns true from TS spawn).
        return true;
    }
    true
}

/// Whether the spawn is removed instead of created (deathmatch removals).
pub fn rerelease_entity_removed(classname: &str, deathmatch: bool) -> bool {
    deathmatch && DEATHMATCH_REMOVED.contains(&classname)
}

/// `SP_misc_model` (`g_misc.cpp:2533-2537` / `g_spawn.cpp:2376`):
/// static decorative model bound from `ent->model` and linked into the world.
pub fn misc_model_spawn(model: Option<&str>) -> Option<&str> {
    model.filter(|m| !m.is_empty())
}

/// Think callback names for rerelease entities (world-text driven).
pub const ENTITY_THINK: &[&str] = &["info_world_text_think", "target_healthbar_check"];
/// Touch callback names for rerelease entities.
pub const ENTITY_TOUCH: &[&str] = &["trigger_flashlight_touch", "trigger_fog_touch"];
/// Use callback names for rerelease entities.
pub const ENTITY_USE: &[&str] = &[
    "misc_flare_use",
    "info_world_text_use",
    "target_poi_setup",
    "target_music_use",
    "target_changelevel_use",
    "target_sky_use",
    "target_crossunit_use",
    "target_crossunit_think",
    "target_autosave_use",
    "target_achievement_use",
    "target_story_use",
    "target_healthbar_use",
];

// ---------------------------------------------------------------------------
// Live spawn/think/use/touch detail (`rerelease/entities.ts`
// `Q2RereleaseEntities`): flare/world_text/flashlight/fog/poi/music,
// coop relay, health-bar, sky, crossunit, autosave, achievement, story,
// and changelevel. Pure decision kernels; the host owns mutation,
// scheduling, and emission. Existing short tables above are preserved
// for registered callers; the `rr.*` tables below are the exact TS
// `callbacks` keys.
// ---------------------------------------------------------------------------

/// `Q2RereleaseEntities::callbacks` think keys (TS order + rerelease/q64 entities).
pub const ENTITY_THINK_FULL: &[&str] = &[
    "rr.info_world_text_think",
    "rr.target_poi_setup",
    "rr.trigger_coop_relay_think",
    "rr.target_crossunit_target_think",
    "rr.check_target_healthbar",
    "rr.misc_hologram_think",
    "rr.fire_fly",
    "rr.misc_player_mannequin_think",
];
/// `Q2RereleaseEntities::callbacks` touch keys (TS order + lavaball touch).
pub const ENTITY_TOUCH_FULL: &[&str] = &[
    "rr.trigger_flashlight_touch",
    "rr.trigger_fog_touch",
    "rr.fire_touch",
];
/// `Q2RereleaseEntities::callbacks` use keys (TS order + rerelease entities).
pub const ENTITY_USE_FULL: &[&str] = &[
    "rr.misc_flare_use",
    "rr.info_world_text_use",
    "rr.trigger_coop_relay_use",
    "rr.target_poi_use",
    "rr.use_target_music",
    "rr.use_target_sky",
    "rr.trigger_crossunit_trigger_use",
    "rr.use_target_autosave",
    "rr.use_target_achievement",
    "rr.use_target_story",
    "rr.use_target_healthbar",
    "rr.use_target_changelevel",
    "rr.func_animation_use",
    "rr.info_nav_lock_use",
    "rr.misc_player_mannequin_use",
];

/// World-text billboard yaw sentinel (`body.angles.y === -3`).
pub const WORLD_TEXT_YAW_NULL: f64 = -3.0;
/// World-text fallback color when `sounds` is out of range.
pub const WORLD_TEXT_FALLBACK: [f64; 4] = [1.0, 1.0, 1.0, 1.0];
/// Coop-relay message default.
pub const COOP_RELAY_MESSAGE: &str = "$g_coop_wait_for_players";
/// Coop-relay centerprint default.
pub const COOP_RELAY_MAP: &str = "$g_coop_players_waiting_for_you";
/// Coop-relay think/interval wait default.
pub const COOP_RELAY_WAIT_DEFAULT: f64 = 1.0;
/// POI setup delay.
pub const POI_SETUP_DELAY: f64 = 0.001;
/// Health-bar check delay.
pub const HEALTHBAR_CHECK_DELAY: f64 = 0.025;
/// POI fallback image.
pub const POI_DEFAULT_IMAGE: &str = "friend";
/// Fog spawn delay default (`entity.delay ||= 0.5`).
pub const FOG_DELAY_DEFAULT: f64 = 0.5;
/// Crossunit-target delay default (`entity.delay ||= 1`).
pub const CROSSUNIT_DELAY_DEFAULT: f64 = 1.0;
/// End-of-unit button lead (seconds).
pub const END_OF_UNIT_LEAD: f64 = 5.0;
/// Flashlight on/off sounds.
pub const FLASHLIGHT_ON_SOUND: &str = "items/flashlight_on.wav";
/// Flashlight off sound.
pub const FLASHLIGHT_OFF_SOUND: &str = "items/flashlight_off.wav";
/// Flashlight touch velocity epsilon for fog selection (`0.0001`).
pub const FOG_VELOCITY_EPS: f64 = 0.0001;

/// `Q2RereleaseEntities::trigger` movedir yaw: `0` becomes `360`.
pub fn trigger_movedir_yaw(y: f64) -> f64 {
    if y == 0.0 {
        360.0
    } else {
        y
    }
}

/// Trigger-hidden server flag (`serverFlags |= 1`).
pub fn trigger_hidden_flags(server_flags: i32) -> i32 {
    server_flags | 1
}

/// Flare spawn: `use` is bound only when `targetname != ""`.
pub fn flare_use_bound(has_targetname: bool) -> bool {
    has_targetname
}

/// Flare spawn scale is the `radius` spawnfield verbatim.
pub fn flare_scale(radius: f64) -> f64 {
    radius
}

/// Flare `use`: toggles the hidden bit (`serverFlags ^= 1`).
pub fn flare_toggle(server_flags: i32) -> i32 {
    server_flags ^ 1
}

/// `info_world_text` spawn is removed when `message` is absent.
pub fn world_text_removed(has_message: bool) -> bool {
    !has_message
}

/// `info_world_text` auto-start: `spawnflags & 1 == 0` schedules the think.
pub fn world_text_auto_start(spawnflags: i32) -> bool {
    (spawnflags & 1) == 0
}

/// `worldTextThink` emits only when `radius >= 0` (`< 0` reschedules).
pub fn world_text_should_emit(radius: f64) -> bool {
    radius >= 0.0
}

/// `worldTextThink` fixed orientation: `None` is a billboard (`y == -3`).
pub fn world_text_angles(yaw_y: f64, yaw: f64) -> Option<[f64; 3]> {
    if yaw_y == WORLD_TEXT_YAW_NULL {
        None
    } else {
        Some([0.0, if yaw > 360.0 { yaw - 360.0 } else { yaw }, 0.0])
    }
}

/// `worldTextUse` next state: `Start` sets the activator, `Stop` cancels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldTextUse {
    Start,
    Stop,
}

/// `worldTextUse` transition from activator presence.
pub fn world_text_use_action(activator_null: bool) -> WorldTextUse {
    if activator_null {
        WorldTextUse::Start
    } else {
        WorldTextUse::Stop
    }
}

/// `worldTextUse` one-shot gate (`spawnflags & 2` clears `use`).
pub fn world_text_use_one_shot(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// `worldTextUse` self-remove gate (`spawnflags & 4`).
pub fn world_text_use_removed(spawnflags: i32) -> bool {
    (spawnflags & 4) != 0
}

/// Flashlight touch with player/clip gates before the style/velocity core.
pub fn flashlight_touch_gated(
    is_player: bool,
    clip_ok: bool,
    spawnflags: i32,
    style: i32,
    speed2: f64,
    facing: f64,
) -> FlashlightTouch {
    if !is_player {
        return FlashlightTouch::None;
    }
    if (spawnflags & 1) != 0 && !clip_ok {
        return FlashlightTouch::None;
    }
    flashlight_touch(style, speed2, facing)
}

/// `toggleFlashlight` flag write for the enabled state.
pub fn toggle_flashlight_flags(flags: i32, enabled: bool) -> i32 {
    if enabled {
        flags | FL_FLASHLIGHT
    } else {
        flags & !FL_FLASHLIGHT
    }
}

/// `toggleFlashlight` early return when the state already matches.
pub fn toggle_flashlight_noop(current: bool, enabled: bool) -> bool {
    current == enabled
}

/// `toggleFlashlight` sound path.
pub fn flashlight_sound(enabled: bool) -> &'static str {
    if enabled {
        FLASHLIGHT_ON_SOUND
    } else {
        FLASHLIGHT_OFF_SOUND
    }
}

/// Fog spawn delay default (`entity.delay ||= 0.5`).
pub fn fog_spawn_delay(delay: f64) -> f64 {
    if delay == 0.0 {
        FOG_DELAY_DEFAULT
    } else {
        delay
    }
}

/// Fog spawn diagnostic when neither fog nor height fog is affected.
pub fn fog_needs_diagnostic(spawnflags: i32) -> bool {
    (spawnflags & 3) == 0
}

/// Fog `use` / `touch` instant transition: `instant` zeroes the delay.
pub fn fog_transition_for(fog_transition: f64, instant: bool) -> f64 {
    if instant {
        0.0
    } else {
        fog_transition
    }
}

fn fog_vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn fog_vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn fog_vec_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn fog_vec_length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Flag-16 fog interpolation fraction (`trigger_fog_touch`): clamped
/// `length(distance - start) / length(start - end)` over the trigger
/// and body bounds. `bounds_min/max` are the trigger's relative bounds;
/// the center is their absolute midpoint. Returns `0.0` when degenerate.
pub fn fog_fraction(
    body_origin: [f64; 3],
    trigger_origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    movedir: [f64; 3],
    body_bounds_min: [f64; 3],
    body_bounds_max: [f64; 3],
) -> f64 {
    let absolute_min = fog_vec_add(trigger_origin, bounds_min);
    let absolute_max = fog_vec_add(trigger_origin, bounds_max);
    let center = fog_vec_scale(fog_vec_add(absolute_min, absolute_max), 0.5);
    let size = fog_vec_scale(
        fog_vec_add(
            fog_vec_sub(bounds_max, bounds_min),
            fog_vec_sub(body_bounds_max, body_bounds_min),
        ),
        0.5,
    );
    let start = [
        -movedir[0] * size[0],
        -movedir[1] * size[1],
        -movedir[2] * size[2],
    ];
    let end = fog_vec_scale(start, -1.0);
    let relative = fog_vec_sub(body_origin, center);
    let distance = [
        relative[0] * movedir[0].abs(),
        relative[1] * movedir[1].abs(),
        relative[2] * movedir[2].abs(),
    ];
    let denom = fog_vec_length(fog_vec_sub(start, end));
    if denom == 0.0 {
        return 0.0;
    }
    (fog_vec_length(fog_vec_sub(distance, start)) / denom).clamp(0.0, 1.0)
}

/// Fog enter/exit selection (`trigger_fog_touch` non-interpolated path):
/// `Some(on)` when the touch applies, `None` when it returns early.
pub fn fog_selection(spawnflags: i32, velocity_len: f64, facing: f64) -> Option<bool> {
    if (spawnflags & 8) != 0 {
        Some(true)
    } else if velocity_len <= FOG_VELOCITY_EPS {
        None
    } else {
        Some(facing > 0.0)
    }
}

/// Fog desired-state masks: flag 1 selects fog, flag 2 selects height fog.
pub fn fog_affects_fog(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// Fog desired-state masks: flag 2 selects height fog.
pub fn fog_affects_height_fog(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// Eligible-player filter for coop relay (`Q2RereleaseEntities`).
pub fn eligible_player(dead: bool, spectator: bool, noclip: bool, health: f64) -> bool {
    !dead && !spectator && !noclip && health > 0.0
}

/// Coop-relay message default (`entity.message ||= ...`).
pub fn coop_relay_message(message: &str) -> &str {
    if message.is_empty() {
        COOP_RELAY_MESSAGE
    } else {
        message
    }
}

/// Coop-relay centerprint default (`entity.map ||= ...`).
pub fn coop_relay_map(map: &str) -> &str {
    if map.is_empty() {
        COOP_RELAY_MAP
    } else {
        map
    }
}

/// Coop-relay wait default (`entity.wait ||= 1`).
pub fn coop_relay_wait(wait: f64) -> f64 {
    if wait == 0.0 {
        COOP_RELAY_WAIT_DEFAULT
    } else {
        wait
    }
}

/// Coop-relay spawn branch: flag 1 schedules the think, else `use`.
pub fn coop_relay_schedule(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// Coop-relay `use` fires when not in coop or nobody is outside.
pub fn coop_relay_use_fires(is_coop: bool, outside_empty: bool) -> bool {
    !is_coop || outside_empty
}

/// Coop-relay `think` fires when everyone eligible is inside.
pub fn coop_relay_think_fires(inside: usize, active: usize) -> bool {
    inside == active
}

/// Coop-relay `think` prints when someone is inside and the throttle expired.
pub fn coop_relay_think_prints(inside_nonempty: bool, timestamp: f64, now: f64) -> bool {
    inside_nonempty && timestamp < now
}

/// Relay throttle deadline (`now + 5`).
pub fn coop_relay_deadline(now: f64) -> f64 {
    now + RELAY_THROTTLE
}

/// POI `use` first step: clears the consumed flag (`spawnflags &= ~8`).
pub fn poi_clear_flag8(spawnflags: i32) -> i32 {
    spawnflags & !8
}

/// POI setup propagation (`poiSetup`): team members gain flags 1/2 of the master.
pub fn poi_propagate_flags(member_flags: i32, master_flags: i32) -> i32 {
    member_flags | (master_flags & 5)
}

/// POI single-member team when the `team` value is absent or empty.
pub fn poi_single_team(team: Option<&str>) -> bool {
    match team {
        None => true,
        Some(name) => name.is_empty(),
    }
}

/// POI selected-member image default (`image ?? "friend"`).
pub fn poi_image(image: Option<&str>) -> &str {
    image.unwrap_or(POI_DEFAULT_IMAGE)
}

/// POI dynamic-selection flag check (spawnflag 4).
pub fn poi_dynamic_flag(spawnflags: i32) -> bool {
    (spawnflags & POI_FALLBACK) != 0
}

/// POI dynamic member flag check (spawnflag 2).
pub fn poi_member_flag(spawnflags: i32) -> bool {
    (spawnflags & POI_DYNAMIC) != 0
}

/// POI nearest-selection flag check (spawnflag 1).
pub fn poi_nearest_flag(spawnflags: i32) -> bool {
    (spawnflags & POI_NEAREST) != 0
}

/// POI spawn `use` binding delay (seconds).
pub fn poi_spawn_delay() -> f64 {
    POI_SETUP_DELAY
}

/// Music `use` track (`sounds ?? "0"`).
pub fn music_track(sounds: Option<&str>) -> &str {
    sounds.unwrap_or("0")
}

/// Sky `use` name fallback: keeps the current sky when absent.
pub fn sky_name_or(value: Option<&str>, current: &str) -> String {
    value
        .map(str::to_string)
        .unwrap_or_else(|| current.to_string())
}

/// Sky `use` autorotate: keeps the current value when the spawnfield is absent.
pub fn sky_autorotate_use(value: Option<i32>, current: bool) -> bool {
    match value {
        Some(raw) => raw != 0,
        None => current,
    }
}

/// Sky `use` axis fallback: keeps the current axis when absent.
pub fn sky_axis_use(has_value: bool, value: [f64; 3], current: [f64; 3]) -> [f64; 3] {
    if has_value {
        value
    } else {
        current
    }
}

/// Crossunit `use`: ORs the spawnflags into the campaign flags.
pub fn crossunit_accumulate(current: i32, spawnflags: i32) -> i32 {
    current | spawnflags
}

/// Crossunit-target delay default (`entity.delay ||= 1`).
pub fn crossunit_delay(delay: f64) -> f64 {
    if delay == 0.0 {
        CROSSUNIT_DELAY_DEFAULT
    } else {
        delay
    }
}

/// Achievement `use` id fallback (`achievement ?? ""`).
pub fn achievement_id(achievement: Option<&str>) -> &str {
    achievement.unwrap_or("")
}

/// Health-bar spawn gate: requires both `target` and `message`.
pub fn healthbar_needs_fields(target: &str, message: &str) -> bool {
    target.is_empty() || message.is_empty()
}

/// Health-bar check: a monster target is required (else removed).
pub fn healthbar_check_ok(has_target: bool, is_monster: bool) -> bool {
    has_target && is_monster
}

/// Health-bar free slot (first empty slot of the two, if any).
pub fn healthbar_free_slot(slots: &[bool]) -> Option<usize> {
    slots.iter().position(|occupied| !*occupied)
}

/// Health-bar death deadline (`now + delay`).
pub fn healthbar_deadline(now: f64, delay: f64) -> f64 {
    now + delay
}

/// Health-bar visibility: empty, or no-PVS-check flag, or in PVS.
pub fn healthbar_visible(spawnflags: i32, empty: bool, in_pvs: bool) -> bool {
    empty || (spawnflags & 1) == 0 || in_pvs
}

/// Health-bar emitted fraction: `0` when empty or targetless, else clamped.
pub fn healthbar_fraction(empty: bool, has_target: bool, health: f64, max_health: f64) -> f64 {
    if empty || !has_target {
        0.0
    } else {
        health_fraction(health, max_health)
    }
}

/// Changelevel spawn gate: `map == ""` is removed with a diagnostic.
pub fn changelevel_removed(map: &str) -> bool {
    map.is_empty()
}

/// Changelevel deathmatch exit block (`!allowExit && other != world`).
pub fn changelevel_deathmatch_blocks(allow_exit: bool, other_is_world: bool) -> bool {
    !allow_exit && !other_is_world
}

/// Changelevel deathmatch time gate (`now < 10` returns).
pub fn changelevel_time_ok(now: f64) -> bool {
    now >= 10.0
}

/// Changelevel singleplayer host gate: slot-0 exists and is alive.
pub fn changelevel_has_live_host(found: bool, health: f64) -> bool {
    found && health > 0.0
}

/// End-of-unit button time (`now + 5`).
pub fn end_of_unit_button_time(now: f64) -> f64 {
    now + END_OF_UNIT_LEAD
}

// ---------------------------------------------------------------------------
// Live execution (`entities.ts` `Q2RereleaseEntities` spawn / think / emit
// over the base seams): world state machine mirroring the module fields
// (`worldFog` handled host-side via [`fog_transition_ms`], `story`,
// `sky`, `poi`, `poiStage`, `lastAutoSave`, `healthBars`,
// `healthTargets`). Every decision delegates to the kernels above; the
// host owns entity mutation, scheduling and emission.
// ---------------------------------------------------------------------------

/// Spawn disposition for [`EntitiesMachine::spawn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnOutcome {
    /// Host falls through (unknown classname or `worldspawn`).
    FallThrough,
    /// Host creates the entity.
    Create,
    /// Host removes the entity immediately.
    Remove,
}

/// One health-bar slot (`HealthBar`).
#[derive(Clone, Debug, PartialEq)]
pub struct HealthBarSlot {
    /// Controller actor slot.
    pub controller: i32,
    /// Target actor slot.
    pub target: i32,
    /// Linger deadline after target death.
    pub dead_until: Option<f64>,
}

/// World state machine (`Q2RereleaseEntities` module fields).
#[derive(Clone, Debug, PartialEq)]
pub struct EntitiesMachine {
    /// `story`.
    pub story: String,
    /// `sky.name`.
    pub sky_name: String,
    /// `sky.rotation`.
    pub sky_rotation: f64,
    /// `sky.autoRotate`.
    pub sky_auto_rotate: bool,
    /// `sky.axis`.
    pub sky_axis: [f64; 3],
    /// `poi` presence + origin/image/dynamic.
    pub poi_actor: Option<i32>,
    pub poi_origin: [f64; 3],
    pub poi_image: String,
    pub poi_dynamic: Option<i32>,
    /// `poiStage`.
    pub poi_stage: i32,
    /// `lastAutoSave`.
    pub last_auto_save: f64,
    /// `healthBars` (two slots).
    pub health_bars: [Option<HealthBarSlot>; HEALTH_BAR_SLOTS],
    /// `healthTargets`: (controller slot, target slot).
    pub health_targets: Vec<(i32, i32)>,
    /// Flashlight state per actor slot (`toggleFlashlight`).
    pub flashlights: Vec<(i32, bool)>,
    /// Coop-relay timestamp (`entity.timestamp`).
    pub relay_timestamp: f64,
    /// Campaign crossunit flags.
    pub crossunit_flags: i32,
}

impl Default for EntitiesMachine {
    fn default() -> Self {
        EntitiesMachine {
            story: String::new(),
            sky_name: DEFAULT_SKY.to_string(),
            sky_rotation: 0.0,
            sky_auto_rotate: true,
            sky_axis: DEFAULT_SKY_AXIS,
            poi_actor: None,
            poi_origin: [0.0, 0.0, 0.0],
            poi_image: String::new(),
            poi_dynamic: None,
            poi_stage: 0,
            last_auto_save: 0.0,
            health_bars: [None, None],
            health_targets: Vec::new(),
            flashlights: Vec::new(),
            relay_timestamp: 0.0,
            crossunit_flags: 0,
        }
    }
}

impl EntitiesMachine {
    /// `spawn` dispatch: deathmatch removals and field gates decide
    /// between create / remove / fall-through.
    pub fn spawn(
        &self,
        classname: &str,
        deathmatch: bool,
        has_message: bool,
        target: &str,
        message: &str,
    ) -> SpawnOutcome {
        if !rerelease_entity_spawn(classname, deathmatch) {
            return SpawnOutcome::FallThrough;
        }
        if rerelease_entity_removed(classname, deathmatch) {
            return SpawnOutcome::Remove;
        }
        if classname == "info_world_text" && world_text_removed(has_message) {
            return SpawnOutcome::Remove;
        }
        if classname == "target_healthbar" && healthbar_needs_fields(target, message) {
            return SpawnOutcome::Remove;
        }
        SpawnOutcome::Create
    }

    /// `worldspawn` sky capture (host returns `false` from spawn).
    pub fn capture_worldspawn(
        &mut self,
        sky: Option<&str>,
        skyrotate: f64,
        skyautorotate: Option<i32>,
        skyaxis: [f64; 3],
        has_skyaxis: bool,
    ) {
        self.sky_name = sky_name(sky);
        self.sky_rotation = skyrotate;
        self.sky_auto_rotate = sky_autorotate(skyautorotate);
        if has_skyaxis {
            self.sky_axis = skyaxis;
        } else {
            self.sky_axis = DEFAULT_SKY_AXIS;
        }
    }

    /// `worldTextThink` emit leg: radius gates emission (`< 0`
    /// reschedules).
    pub fn world_text_emit(&self, radius: f64) -> bool {
        world_text_should_emit(radius)
    }

    /// `worldTextUse` transition + one-shot / self-remove gates.
    pub fn world_text_use(
        &self,
        activator_null: bool,
        spawnflags: i32,
    ) -> (WorldTextUse, bool, bool) {
        (
            world_text_use_action(activator_null),
            world_text_use_one_shot(spawnflags),
            world_text_use_removed(spawnflags),
        )
    }

    /// `toggleFlashlight` over the stored per-actor state. Returns
    /// `Some(sound)` when the state flips (host writes the flags and
    /// emits the sound), `None` when already in the desired state.
    pub fn toggle_flashlight(&mut self, actor: i32, enabled: bool) -> Option<&'static str> {
        let current = self
            .flashlights
            .iter()
            .find(|(a, _)| *a == actor)
            .map(|(_, v)| *v)
            .unwrap_or(false);
        if toggle_flashlight_noop(current, enabled) {
            return None;
        }
        if let Some(entry) = self.flashlights.iter_mut().find(|(a, _)| *a == actor) {
            entry.1 = enabled;
        } else {
            self.flashlights.push((actor, enabled));
        }
        Some(flashlight_sound(enabled))
    }

    /// `flashlightTouch` gated decision.
    pub fn flashlight_touch(
        &self,
        is_player: bool,
        clip_ok: bool,
        spawnflags: i32,
        style: i32,
        speed2: f64,
        facing: f64,
    ) -> FlashlightTouch {
        flashlight_touch_gated(is_player, clip_ok, spawnflags, style, speed2, facing)
    }

    /// `fogTouch` gating: timestamp in the future blocks.
    pub fn fog_touch_gated(&self, timestamp: f64, now: f64) -> bool {
        fog_gated(timestamp, now)
    }

    /// `forceFog` emit leg: transition ms for the host event.
    pub fn fog_transition(&self, transition: f64, instant: bool) -> i32 {
        fog_transition_ms(fog_transition_for(transition, instant))
    }

    /// `coopRelayUse` fire leg: not coop, or nobody outside the bounds.
    pub fn coop_relay_use(&self, is_coop: bool, outside_empty: bool) -> bool {
        coop_relay_use_fires(is_coop, outside_empty)
    }

    /// `coopRelayThink` fire leg: everyone eligible is inside.
    pub fn coop_relay_think(&self, inside: usize, active: usize) -> bool {
        coop_relay_think_fires(inside, active)
    }

    /// `coopRelayThink` print leg + throttle deadline write.
    pub fn coop_relay_print(&mut self, inside_nonempty: bool, now: f64) -> bool {
        let prints = coop_relay_think_prints(inside_nonempty, self.relay_timestamp, now);
        if prints {
            self.relay_timestamp = coop_relay_deadline(now);
        }
        prints
    }

    /// `coopRelayUse` print leg + **unconditional** throttle write:
    /// prints when the throttle expired; the deadline (`now + 5`) is
    /// rewritten on every non-firing use, even when throttled. The
    /// think leg above writes only when it prints; the `use` leg does
    /// not gate the write on the print check.
    pub fn coop_relay_use_print(&mut self, now: f64) -> bool {
        let prints = self.relay_timestamp < now;
        self.relay_timestamp = coop_relay_deadline(now);
        prints
    }

    /// `poiSetup` propagation leg.
    pub fn poi_setup(&self, member_flags: i32, master_flags: i32) -> i32 {
        poi_propagate_flags(member_flags, master_flags)
    }

    /// `poiUse` stage gate.
    pub fn poi_blocked_stage(&self, count: i32) -> bool {
        poi_blocked(self.poi_stage, count)
    }

    /// `poiUse` selected-member commit: image default + stage write.
    pub fn poi_commit(
        &mut self,
        actor: i32,
        origin: [f64; 3],
        image: Option<&str>,
        count: i32,
        dynamic: Option<i32>,
    ) {
        self.poi_actor = Some(actor);
        self.poi_origin = origin;
        self.poi_image = poi_image(image).to_string();
        self.poi_dynamic = dynamic;
        if count != 0 {
            self.poi_stage = count;
        }
    }

    /// `musicUse` track.
    pub fn music_track<'a>(&self, sounds: Option<&'a str>) -> &'a str {
        music_track(sounds)
    }

    /// `skyUse`: name/autorotate/axis fallback against the stored sky.
    pub fn sky_use(
        &mut self,
        name: Option<&str>,
        rotation: Option<f64>,
        autorotate: Option<i32>,
        axis: Option<[f64; 3]>,
    ) {
        self.sky_name = sky_name_or(name, &self.sky_name.clone());
        if let Some(rotation) = rotation {
            self.sky_rotation = rotation;
        }
        self.sky_auto_rotate = sky_autorotate_use(autorotate, self.sky_auto_rotate);
        if let Some(axis) = axis {
            self.sky_axis = sky_axis_use(true, axis, self.sky_axis);
        }
    }

    /// `crossUnitThink` fire leg.
    pub fn crossunit_fires(&self, spawnflags: i32) -> bool {
        cross_unit_fires(spawnflags, self.crossunit_flags)
    }

    /// `crossUnitUse` accumulate leg.
    pub fn crossunit_accumulate(&mut self, spawnflags: i32) {
        self.crossunit_flags = crossunit_accumulate(self.crossunit_flags, spawnflags);
    }

    /// `autosaveUse`: fires when the minimum elapsed; writes the
    /// deadline on fire.
    pub fn autosave_use(&mut self, now: f64, minimum: f64) -> bool {
        let fires = autosave_due(now, self.last_auto_save, minimum);
        if fires {
            self.last_auto_save = now;
        }
        fires
    }

    /// `achievementUse` id fallback.
    pub fn achievement_use<'a>(&self, achievement: Option<&'a str>) -> &'a str {
        achievement_id(achievement)
    }

    /// `storyUse`: stores the message as the story text.
    pub fn story_use(&mut self, message: &str) {
        self.story = message.to_string();
    }

    /// `healthbarCheck`: monster target required (else removed).
    pub fn healthbar_check(&self, has_target: bool, is_monster: bool) -> bool {
        healthbar_check_ok(has_target, is_monster)
    }

    /// `healthbarCheck` registration leg.
    pub fn healthbar_register(&mut self, controller: i32, target: i32) {
        if let Some(entry) = self
            .health_targets
            .iter_mut()
            .find(|(c, _)| *c == controller)
        {
            entry.1 = target;
        } else {
            self.health_targets.push((controller, target));
        }
    }

    /// `healthbarUse`: allocate the first free slot.
    pub fn healthbar_use(&mut self, controller: i32, target: i32) -> Option<usize> {
        let slot =
            healthbar_free_slot(&[self.health_bars[0].is_some(), self.health_bars[1].is_some()])?;
        self.health_bars[slot] = Some(HealthBarSlot {
            controller,
            target,
            dead_until: None,
        });
        Some(slot)
    }

    /// `endPlayerFrame` health-bar emit leg: empty state, visibility,
    /// and the emitted fraction for one slot.
    pub fn healthbar_emit(
        &self,
        slot: usize,
        spawnflags: i32,
        health: f64,
        dead_until: Option<f64>,
        has_target: bool,
        max_health: f64,
        in_pvs: bool,
    ) -> (f64, bool) {
        let _ = slot;
        let empty = health_empty(health, dead_until);
        (
            healthbar_fraction(empty, has_target, health, max_health),
            healthbar_visible(spawnflags, empty, in_pvs),
        )
    }

    /// Health-bar linger deadline after target death.
    pub fn healthbar_linger(&mut self, slot: usize, now: f64, delay: f64) {
        if let Some(bar) = self.health_bars[slot].as_mut() {
            if bar.dead_until.is_none() {
                let deadline = healthbar_deadline(now, delay);
                bar.dead_until = Some(deadline);
            }
        }
    }

    /// `flareUse` visibility toggle write.
    pub fn flare_use(&self, server_flags: i32) -> i32 {
        flare_toggle(server_flags)
    }
}

// ---------------------------------------------------------------------------
// Live execution tail (`entities.ts` `Q2RereleaseEntities` orchestration
// layer): diagnostics, bounds, trigger/flashlight setup, health-bar
// transfer, end-of-unit timing, relay fire, POI selection, health-bar
// frame decisions, changelevel landmark, world-text emit, and spawn
// callback bindings. Decision kernels above are reused verbatim; hosts
// own entity mutation, scheduling, trace/navigation, and emission
// (documented at each seam). `forceFog` / world fog capture live in
// `q2_fog`; `unrotateQ2Landmark` lives in `q2_targets`; campaign
// update/report live in `q2_rerelease_campaign`; the navigation outcome
// lives in `q2_rerelease`; `movedir` lives in `q2_entities`.
// ---------------------------------------------------------------------------

/// Spawn diagnostic: `info_world_text` without `message` (removed).
pub const INFO_WORLD_TEXT_NO_MESSAGE: &str = "info_world_text: no message";
/// Spawn diagnostic: `info_world_text` with an out-of-range `sounds` color.
pub const INFO_WORLD_TEXT_INVALID_COLOR: &str = "info_world_text: invalid color";
/// Spawn diagnostic: `target_healthbar` without `target`/`message` (removed).
pub const HEALTHBAR_NEEDS_FIELDS_DIAG: &str = "target_healthbar requires target and message";
/// Spawn diagnostic: health-bar slot table full (removed).
pub const HEALTHBAR_TOO_MANY_DIAG: &str = "target_healthbar: too many health bars";
/// Spawn diagnostic: `target_changelevel` without `map` (removed).
pub const CHANGELEVEL_NO_MAP_DIAG: &str = "target_changelevel has no map";

// `trigger_fog` diagnostic lives in `q2_fog::FOG_NO_AFFECT_DIAGNOSTIC`
// (`q2_fog::fog_touch_exec` / `spawn_trigger_fog_exec`); not duplicated here.

/// AABB overlap (`intersects` in `entities.ts`): inclusive min/max test.
pub fn bounds_intersects(
    a_min: [f64; 3],
    a_max: [f64; 3],
    b_min: [f64; 3],
    b_max: [f64; 3],
) -> bool {
    a_min[0] <= b_max[0]
        && a_max[0] >= b_min[0]
        && a_min[1] <= b_max[1]
        && a_max[1] >= b_min[1]
        && a_min[2] <= b_max[2]
        && a_max[2] >= b_min[2]
}

/// Absolute bounds (`absoluteBounds`): origin + relative bounds.
pub fn absolute_bounds(
    origin: [f64; 3],
    rel_min: [f64; 3],
    rel_max: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    (
        [
            origin[0] + rel_min[0],
            origin[1] + rel_min[1],
            origin[2] + rel_min[2],
        ],
        [
            origin[0] + rel_max[0],
            origin[1] + rel_max[1],
            origin[2] + rel_max[2],
        ],
    )
}

/// `trigger_flashlight` spawn movedir z override (`numberField(height)`).
pub fn flashlight_movedir_z(height: f64) -> f64 {
    height
}

/// Generic trigger setup (`trigger` in `entities.ts`): movedir from the
/// angles with yaw `0` promoted to `360`, hidden (invisible + server bit
/// 1). Host remainder: zero-angle move, `solid "trigger"`, link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerSetup {
    pub movedir: [f64; 3],
    pub visible: bool,
    pub server_flags_or: i32,
}

/// Build the trigger setup for `angles`.
pub fn trigger_setup(angles: [f64; 3]) -> TriggerSetup {
    let yaw = trigger_movedir_yaw(angles[1]);
    TriggerSetup {
        movedir: crate::q2_entities::movedir([angles[0], yaw, angles[2]]),
        visible: false,
        server_flags_or: 1,
    }
}

/// `transferHealthbarTarget` match: bar target equals the old actor.
pub fn healthbar_transfer_applies(bar_target: i32, old_actor: i32) -> bool {
    bar_target == old_actor
}

/// `fireRelay` message leg: the message fired via `useTargets` is the
/// current message; the host clears it before firing and restores it
/// after (host entity write).
pub fn fire_relay_message(message: &str) -> String {
    message.to_string()
}

/// One POI team member (`poiUse` loop entry). `classname` is the member
/// classname (`"target_poi"` drives the validity gate); `image` is the
/// raw `image` spawn value (`None` commits [`POI_DEFAULT_IMAGE`]).
#[derive(Clone, Debug, PartialEq)]
pub struct PoiMember<'a> {
    pub actor: i32,
    pub spawnflags: i32,
    pub count: i32,
    pub style: i32,
    pub origin: [f64; 3],
    pub classname: &'a str,
    pub image: Option<&'a str>,
}

/// `poiUse` navigation distance (`hooks.navigation` result mapping):
/// `path` carries `distanceSquared`, `no-navigation` is the squared
/// origin-destination delta, anything else is `Infinity`. The host calls
/// `hooks.navigation(origin, destination, activator)` per member and
/// passes the outcome here.
pub fn poi_navigation_distance(
    nav: &crate::q2_rerelease::RereleaseNavigation,
    origin: [f64; 3],
    destination: [f64; 3],
) -> f64 {
    match nav {
        crate::q2_rerelease::RereleaseNavigation::Path {
            distance_squared, ..
        } => *distance_squared,
        crate::q2_rerelease::RereleaseNavigation::NoNavigation => {
            let dx = destination[0] - origin[0];
            let dy = destination[1] - origin[1];
            let dz = destination[2] - origin[2];
            dx * dx + dy * dy + dz * dz
        }
        crate::q2_rerelease::RereleaseNavigation::Unreachable => f64::INFINITY,
    }
}

/// Whether the source carries a `team` value (team selection loop runs).
/// TS gates on key presence (`source.spawn.values.has("team")`): an
/// absent key commits the source member directly, while even a
/// present-but-empty value still runs the selection loop over the
/// single-member team (`team()` returns `[entity]` for `""`).
pub fn poi_has_team(team: Option<&str>) -> bool {
    team.is_some()
}

/// Selected-member validity (`poiUse` early return): a `target_poi`
/// with spawnflag 2 but not 4 never commits.
pub fn poi_selection_valid(classname: &str, spawnflags: i32) -> bool {
    !(classname == "target_poi" && poi_member_flag(spawnflags) && !poi_dynamic_flag(spawnflags))
}

/// First team member carrying spawnflag 2 (dynamic lookup target).
pub fn poi_dynamic_lookup(members: &[PoiMember<'_>]) -> Option<usize> {
    members
        .iter()
        .position(|member| poi_member_flag(member.spawnflags))
}

/// `poiUse` team selection loop: nearest (`master_flags & 1`) vs style
/// ordering with the fallback flag-4 leg. `distances` is aligned with
/// `members` (host-computed via [`poi_navigation_distance`]). Returns
/// the selected member index, if any.
pub fn poi_select(
    members: &[PoiMember<'_>],
    master_flags: i32,
    poi_stage: i32,
    distances: &[f64],
) -> Option<usize> {
    let nearest = poi_nearest_flag(master_flags);
    let mut selected: Option<usize> = None;
    let mut fallback: Option<usize> = None;
    let mut best_distance = f64::INFINITY;
    let mut best_style: i32 = 2147483647;
    for (index, member) in members.iter().enumerate() {
        if (member.spawnflags & 8) != 0 {
            continue;
        }
        if poi_member_flag(member.spawnflags) {
            fallback = Some(index);
            continue;
        }
        if (member.count != 0 && poi_stage > member.count) || member.style > best_style {
            continue;
        }
        let distance = distances.get(index).copied().unwrap_or(f64::INFINITY);
        if nearest && selected.is_some() && distance > best_distance {
            continue;
        }
        if member.style < best_style {
            if nearest && distance.is_infinite() {
                continue;
            }
            best_style = member.style;
            if nearest {
                best_distance = distance;
            }
            selected = Some(index);
        } else if !nearest || distance < best_distance {
            best_distance = distance;
            selected = Some(index);
        }
    }
    if selected.is_none() {
        if let Some(fallback_index) = fallback {
            if poi_dynamic_flag(members[fallback_index].spawnflags) {
                selected = Some(fallback_index);
            }
        }
    }
    selected
}

/// `endPlayerFrame` health-bar death transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HealthbarDeath {
    Noop,
    RemoveImmediately,
    Linger { deadline: f64 },
}

/// `endPlayerFrame` removal gate: the controller is gone, or the linger
/// deadline has passed. Removal clears the slot and emits hidden bars
/// to every player (host remainder).
pub fn healthbar_should_remove(controller_null: bool, dead_until: Option<f64>, now: f64) -> bool {
    controller_null || dead_until.map(|dead| dead < now).unwrap_or(false)
}

/// `endPlayerFrame` death transition: a dead target without a linger
/// either removes immediately (delay `0`) or starts the linger
/// (`now + delay`). `holds` is `hooks.monsterHoldsHealthBar(target)`
/// (host hook; default `false` in `q2_rerelease::Q2RereleaseHooks`).
pub fn healthbar_death_transition(
    health: f64,
    dead_until: Option<f64>,
    holds: bool,
    delay: f64,
    now: f64,
) -> HealthbarDeath {
    if health <= 0.0 && dead_until.is_none() && !holds {
        if delay == 0.0 {
            HealthbarDeath::RemoveImmediately
        } else {
            HealthbarDeath::Linger {
                deadline: healthbar_deadline(now, delay),
            }
        }
    } else {
        HealthbarDeath::Noop
    }
}

/// `healthbarUse` alignment gate: the picked target must match the
/// `healthbarCheck` registration (else removed).
pub fn healthbar_use_registered(registered: Option<i32>, target: Option<i32>) -> bool {
    registered.is_some() && target.is_some() && registered == target
}

/// `endPlayerFrame` health-bar step outcome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HealthbarFrame {
    pub removed: bool,
    pub fraction: f64,
    pub visible: bool,
}

/// `changeLevelUse` intermission gate: only while playing.
pub fn changelevel_playing(is_playing: bool) -> bool {
    is_playing
}

/// `changeLevelUse` landmark carry (`Q2LandmarkCarry` legs): the body
/// origin delta and view velocity unrotated by the reference angles,
/// the view angles minus the reference. `unrotateQ2Landmark` lives in
/// `q2_targets`; the landmark plumbing (pickTarget, body/view reads,
/// `beginRereleaseIntermission`) stays host-owned.
pub fn changelevel_landmark(
    body_origin: [f64; 3],
    old_velocity: [f64; 3],
    view_angles: [f64; 3],
    reference_origin: [f64; 3],
    reference_angles: [f64; 3],
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let delta = [
        body_origin[0] - reference_origin[0],
        body_origin[1] - reference_origin[1],
        body_origin[2] - reference_origin[2],
    ];
    let relative_origin = crate::q2_targets::unrotate_q2_landmark(delta, reference_angles);
    let relative_velocity = crate::q2_targets::unrotate_q2_landmark(old_velocity, reference_angles);
    let relative_view_angles = [
        view_angles[0] - reference_angles[0],
        view_angles[1] - reference_angles[1],
        view_angles[2] - reference_angles[2],
    ];
    (relative_origin, relative_velocity, relative_view_angles)
}

/// `worldTextThink` emit payload: color (fallback white when `sounds`
/// is out of range; the host emits `INFO_WORLD_TEXT_INVALID_COLOR`),
/// fixed-orientation angles (`None` is a billboard), and size. Host
/// remainder: lifetime `frameSeconds()`, text `entity.message`,
/// `depthTest == true`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldTextEmit {
    pub color: [f64; 4],
    pub angles: Option<[f64; 3]>,
    pub size: f64,
}

/// `worldTextThink` emit plan: `None` means `radius < 0` (reschedule
/// only). `yaw_y` is `body.angles.y`; yaw derives via
/// [`world_text_yaw`].
pub fn world_text_emit_plan(sounds: i32, yaw_y: f64, radius: f64) -> Option<WorldTextEmit> {
    if !world_text_should_emit(radius) {
        return None;
    }
    let color = world_text_color(sounds).unwrap_or(WORLD_TEXT_FALLBACK);
    let yaw = world_text_yaw(yaw_y);
    Some(WorldTextEmit {
        color,
        angles: world_text_angles(yaw_y, yaw),
        size: world_text_size(radius),
    })
}

/// Spawn callback bindings for one `Q2RereleaseEntities::spawn` call:
/// the `rr.*` think/touch/use handles the host binds, the initial
/// schedule delay, the hidden write, and any diagnostic/removal. Pure
/// decision: the host performs the entity writes, binds, and schedules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnBinding {
    pub outcome: SpawnOutcome,
    pub hidden: bool,
    pub use_callback: Option<&'static str>,
    pub think_callback: Option<&'static str>,
    pub think_scheduled: bool,
    pub think_delay: f64,
    pub touch_callback: Option<&'static str>,
    pub diagnostic: Option<&'static str>,
}

/// `Q2RereleaseEntities::spawn` callback bindings for `classname`.
/// `worldspawn` captures fog/sky host-side (world fog via `q2_fog`,
/// sky via [`EntitiesMachine::capture_worldspawn`]) and falls through.
/// Think delays mirror TS: `0.001` / `0.025` constants, relay
/// [`coop_relay_wait`], crossunit [`crossunit_delay`]; world-text
/// auto-scheduling uses the host `frameSeconds()` (`think_delay` 0).
pub fn spawn_binding(
    classname: &str,
    deathmatch: bool,
    spawnflags: i32,
    has_message: bool,
    target: &str,
    message: &str,
    map: &str,
    has_targetname: bool,
    wait: f64,
    delay: f64,
) -> SpawnBinding {
    let empty = SpawnBinding {
        outcome: SpawnOutcome::FallThrough,
        hidden: false,
        use_callback: None,
        think_callback: None,
        think_scheduled: false,
        think_delay: 0.0,
        touch_callback: None,
        diagnostic: None,
    };
    if classname == "worldspawn" {
        return empty;
    }
    if !rerelease_entity_spawn(classname, deathmatch) {
        return empty;
    }
    if rerelease_entity_removed(classname, deathmatch) {
        return SpawnBinding {
            outcome: SpawnOutcome::Remove,
            ..empty
        };
    }
    match classname {
        "misc_flare" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            use_callback: if flare_use_bound(has_targetname) {
                Some("rr.misc_flare_use")
            } else {
                None
            },
            ..empty
        },
        "info_world_text" => {
            if world_text_removed(has_message) {
                return SpawnBinding {
                    outcome: SpawnOutcome::Remove,
                    diagnostic: Some(INFO_WORLD_TEXT_NO_MESSAGE),
                    ..empty
                };
            }
            SpawnBinding {
                outcome: SpawnOutcome::Create,
                use_callback: Some("rr.info_world_text_use"),
                think_callback: Some("rr.info_world_text_think"),
                think_scheduled: world_text_auto_start(spawnflags),
                ..empty
            }
        }
        "trigger_flashlight" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            touch_callback: Some("rr.trigger_flashlight_touch"),
            ..empty
        },
        "trigger_fog" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            touch_callback: Some("rr.trigger_fog_touch"),
            diagnostic: if fog_needs_diagnostic(spawnflags) {
                Some(crate::q2_fog::FOG_NO_AFFECT_DIAGNOSTIC)
            } else {
                None
            },
            ..empty
        },
        "trigger_coop_relay" => {
            if coop_relay_schedule(spawnflags) {
                SpawnBinding {
                    outcome: SpawnOutcome::Create,
                    hidden: true,
                    think_callback: Some("rr.trigger_coop_relay_think"),
                    think_scheduled: true,
                    think_delay: coop_relay_wait(wait),
                    ..empty
                }
            } else {
                SpawnBinding {
                    outcome: SpawnOutcome::Create,
                    hidden: true,
                    use_callback: Some("rr.trigger_coop_relay_use"),
                    ..empty
                }
            }
        }
        "target_poi" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            use_callback: Some("rr.target_poi_use"),
            think_callback: Some("rr.target_poi_setup"),
            think_scheduled: true,
            think_delay: POI_SETUP_DELAY,
            ..empty
        },
        "target_music" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            use_callback: Some("rr.use_target_music"),
            ..empty
        },
        "target_changelevel" => {
            if changelevel_removed(map) {
                return SpawnBinding {
                    outcome: SpawnOutcome::Remove,
                    diagnostic: Some(CHANGELEVEL_NO_MAP_DIAG),
                    ..empty
                };
            }
            SpawnBinding {
                outcome: SpawnOutcome::Create,
                hidden: true,
                use_callback: Some("rr.use_target_changelevel"),
                ..empty
            }
        }
        "target_sky" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            use_callback: Some("rr.use_target_sky"),
            ..empty
        },
        "target_crossunit_trigger" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            use_callback: Some("rr.trigger_crossunit_trigger_use"),
            ..empty
        },
        "target_crossunit_target" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            think_callback: Some("rr.target_crossunit_target_think"),
            think_scheduled: true,
            think_delay: crossunit_delay(delay),
            ..empty
        },
        "target_autosave" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            use_callback: Some("rr.use_target_autosave"),
            ..empty
        },
        "target_achievement" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            use_callback: Some("rr.use_target_achievement"),
            ..empty
        },
        "target_story" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            hidden: true,
            use_callback: Some("rr.use_target_story"),
            ..empty
        },
        "target_healthbar" => {
            if healthbar_needs_fields(target, message) {
                return SpawnBinding {
                    outcome: SpawnOutcome::Remove,
                    diagnostic: Some(HEALTHBAR_NEEDS_FIELDS_DIAG),
                    ..empty
                };
            }
            SpawnBinding {
                outcome: SpawnOutcome::Create,
                hidden: true,
                use_callback: Some("rr.use_target_healthbar"),
                think_callback: Some("rr.check_target_healthbar"),
                think_scheduled: true,
                think_delay: HEALTHBAR_CHECK_DELAY,
                ..empty
            }
        }
        "func_animation" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            use_callback: Some("rr.func_animation_use"),
            ..empty
        },
        "info_nav_lock" => {
            if !has_targetname || target.is_empty() {
                return SpawnBinding {
                    outcome: SpawnOutcome::Remove,
                    diagnostic: Some(if !has_targetname {
                        NAV_LOCK_MISSING_TARGETNAME_DIAG
                    } else {
                        NAV_LOCK_MISSING_TARGET_DIAG
                    }),
                    ..empty
                };
            }
            SpawnBinding {
                outcome: SpawnOutcome::Create,
                hidden: true,
                use_callback: Some("rr.info_nav_lock_use"),
                ..empty
            }
        }
        "misc_hologram" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            think_callback: Some("rr.misc_hologram_think"),
            think_scheduled: true,
            ..empty
        },
        "misc_lavaball" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            think_callback: Some("rr.fire_fly"),
            think_scheduled: true,
            think_delay: LAVABALL_MAX_DELAY,
            ..empty
        },
        "misc_player_mannequin" => SpawnBinding {
            outcome: SpawnOutcome::Create,
            use_callback: if has_targetname {
                Some("rr.misc_player_mannequin_use")
            } else {
                None
            },
            think_callback: Some("rr.misc_player_mannequin_think"),
            think_scheduled: true,
            ..empty
        },
        _ => empty,
    }
}

/// Register the `rr.*` callback tables into the live registry
/// (mirrors the TS `callbacks` getter order). Fail-closed like the
/// sibling `q2_missionpack_entities_live` registrars.
pub fn register_rerelease_entities_live(
    registry: &mut crate::q2_live_callbacks::Q2LiveCallbacks,
) -> Result<(), String> {
    for name in ENTITY_THINK_FULL {
        registry.register_family(
            crate::q2_callbacks::CallbackFamily::Think,
            &[(*name, *name)],
        )?;
    }
    for name in ENTITY_TOUCH_FULL {
        registry.register_family(
            crate::q2_callbacks::CallbackFamily::Touch,
            &[(*name, *name)],
        )?;
    }
    for name in ENTITY_USE_FULL {
        registry.register_family(crate::q2_callbacks::CallbackFamily::Use, &[(*name, *name)])?;
    }
    Ok(())
}

impl EntitiesMachine {
    /// `endOfUnit` button time (`now + 5`). Host remainder: the
    /// campaign level update (`q2_rerelease_campaign::CampaignState`
    /// `update_level`) and the `EndOfUnit` emit with the unit report.
    pub fn end_of_unit(&self, now: f64) -> f64 {
        end_of_unit_button_time(now)
    }

    /// `transferHealthbarTarget`: retarget every bar pointing at the old
    /// actor. Returns the retarget count. Host remainder: the matched
    /// controllers' `enemy` writes (host entity mutation).
    pub fn transfer_healthbar_target(&mut self, old_actor: i32, new_actor: i32) -> usize {
        let mut count = 0;
        for bar in self.health_bars.iter_mut() {
            if let Some(slot) = bar.as_mut() {
                if healthbar_transfer_applies(slot.target, old_actor) {
                    slot.target = new_actor;
                    count += 1;
                }
            }
        }
        count
    }

    /// `trigger` setup for `angles` ([`trigger_setup`]).
    pub fn trigger_setup(&self, angles: [f64; 3]) -> TriggerSetup {
        trigger_setup(angles)
    }

    /// `trigger_flashlight` movedir z ([`flashlight_movedir_z`]).
    pub fn flashlight_movedir_z(&self, height: f64) -> f64 {
        flashlight_movedir_z(height)
    }

    /// `fireRelay` message to fire ([`fire_relay_message`]).
    pub fn fire_relay_message(&self, message: &str) -> String {
        fire_relay_message(message)
    }

    /// `poiUse` team selection against the stored stage
    /// ([`poi_select`]). The caller builds `members` from the team and
    /// `distances` via [`poi_navigation_distance`].
    pub fn poi_select(
        &self,
        members: &[PoiMember<'_>],
        master_flags: i32,
        distances: &[f64],
    ) -> Option<usize> {
        poi_select(members, master_flags, self.poi_stage, distances)
    }

    /// `poiUse` dynamic lookup: the first member's actor carrying
    /// spawnflag 2, if any (only when the selected member carries
    /// spawnflag 4; the caller checks that leg).
    pub fn poi_dynamic_actor(&self, members: &[PoiMember<'_>]) -> Option<i32> {
        poi_dynamic_lookup(members).map(|index| members[index].actor)
    }

    /// `poiUse` full orchestration: stage gate, team selection,
    /// validity, dynamic lookup, commit. The caller clears the source
    /// flag 8 (`spawnflags &= ~8` host write) before building `members`
    /// (the source member carries the cleared flags when a team is
    /// present); `master_flags` is `team[0].spawnflags ?? source` and
    /// `team` is the raw `team` spawn value. Returns `true` when a POI
    /// commits.
    pub fn poi_use(
        &mut self,
        source_actor: i32,
        source_origin: [f64; 3],
        source_image: Option<&str>,
        source_count: i32,
        source_spawnflags: i32,
        source_classname: &str,
        master_flags: i32,
        team: Option<&str>,
        members: &[PoiMember<'_>],
        distances: &[f64],
    ) -> bool {
        let cleared = poi_clear_flag8(source_spawnflags);
        if poi_blocked(self.poi_stage, source_count) {
            return false;
        }
        let (sel_actor, sel_origin, sel_image, sel_count, sel_flags, sel_classname) =
            if poi_has_team(team) {
                let selected = match self.poi_select(members, master_flags, distances) {
                    Some(index) => index,
                    None => return false,
                };
                let member = &members[selected];
                (
                    member.actor,
                    member.origin,
                    member.image,
                    member.count,
                    member.spawnflags,
                    member.classname,
                )
            } else {
                (
                    source_actor,
                    source_origin,
                    source_image,
                    source_count,
                    cleared,
                    source_classname,
                )
            };
        if !poi_selection_valid(sel_classname, sel_flags) {
            return false;
        }
        let dynamic = if poi_dynamic_flag(sel_flags) {
            self.poi_dynamic_actor(members)
        } else {
            None
        };
        self.poi_commit(sel_actor, sel_origin, sel_image, sel_count, dynamic);
        true
    }

    /// `healthbarUse` alignment gate: the controller's `healthbarCheck`
    /// registration must match the picked target (else removed).
    pub fn healthbar_use_ok(&self, controller: i32, target: Option<i32>) -> bool {
        let registered = self
            .health_targets
            .iter()
            .find(|(entry, _)| *entry == controller)
            .map(|(_, value)| *value);
        healthbar_use_registered(registered, target)
    }

    /// `endPlayerFrame` health-bar step for one slot: removal,
    /// linger, and the emit leg. The host emits the hidden/visible
    /// health-bar events (removal emits hidden to every player).
    pub fn healthbar_step(
        &mut self,
        slot: usize,
        now: f64,
        controller_null: bool,
        health: f64,
        holds: bool,
        delay: f64,
        spawnflags: i32,
        has_target: bool,
        max_health: f64,
        in_pvs: bool,
    ) -> HealthbarFrame {
        let dead_until = self.health_bars[slot]
            .as_ref()
            .and_then(|bar| bar.dead_until);
        if healthbar_should_remove(controller_null, dead_until, now) {
            self.health_bars[slot] = None;
            return HealthbarFrame {
                removed: true,
                fraction: 0.0,
                visible: false,
            };
        }
        match healthbar_death_transition(health, dead_until, holds, delay, now) {
            HealthbarDeath::RemoveImmediately => {
                self.health_bars[slot] = None;
                return HealthbarFrame {
                    removed: true,
                    fraction: 0.0,
                    visible: false,
                };
            }
            HealthbarDeath::Linger { deadline } => {
                if let Some(bar) = self.health_bars[slot].as_mut() {
                    bar.dead_until = Some(deadline);
                }
            }
            HealthbarDeath::Noop => {}
        }
        let dead_until = self.health_bars[slot]
            .as_ref()
            .and_then(|bar| bar.dead_until);
        let empty = health_empty(health, dead_until);
        HealthbarFrame {
            removed: false,
            fraction: healthbar_fraction(empty, has_target, health, max_health),
            visible: healthbar_visible(spawnflags, empty, in_pvs),
        }
    }

    /// `changeLevelUse` landmark carry ([`changelevel_landmark`]).
    pub fn changelevel_landmark(
        &self,
        body_origin: [f64; 3],
        old_velocity: [f64; 3],
        view_angles: [f64; 3],
        reference_origin: [f64; 3],
        reference_angles: [f64; 3],
    ) -> ([f64; 3], [f64; 3], [f64; 3]) {
        changelevel_landmark(
            body_origin,
            old_velocity,
            view_angles,
            reference_origin,
            reference_angles,
        )
    }

    /// `changeLevelUse` intermission gate ([`changelevel_playing`]).
    pub fn changelevel_playing(&self, is_playing: bool) -> bool {
        changelevel_playing(is_playing)
    }

    /// `worldTextThink` emit plan ([`world_text_emit_plan`]).
    pub fn world_text_emit_plan(
        &self,
        sounds: i32,
        yaw_y: f64,
        radius: f64,
    ) -> Option<WorldTextEmit> {
        world_text_emit_plan(sounds, yaw_y, radius)
    }

    /// Spawn callback bindings ([`spawn_binding`]).
    pub fn spawn_binding(
        &self,
        classname: &str,
        deathmatch: bool,
        spawnflags: i32,
        has_message: bool,
        target: &str,
        message: &str,
        map: &str,
        has_targetname: bool,
        wait: f64,
        delay: f64,
    ) -> SpawnBinding {
        spawn_binding(
            classname,
            deathmatch,
            spawnflags,
            has_message,
            target,
            message,
            map,
            has_targetname,
            wait,
            delay,
        )
    }
}

// ---------------------------------------------------------------------------
// Missing KEX Rerelease / Q64 entities (`g_misc.cpp`, `bots/bot_utils.cpp`):
// `func_animation`, `info_nav_lock`, `misc_hologram`, `misc_lavaball`,
// `misc_player_mannequin`.
// ---------------------------------------------------------------------------

/// `func_animation` start-on spawnflag (`SPAWNFLAG_ANIMATION_START_ON = 1`).
pub const SPAWNFLAG_ANIMATION_START_ON: i32 = 1;
/// `info_nav_lock` diagnostics (`bot_utils.cpp:399-409`).
pub const NAV_LOCK_MISSING_TARGETNAME_DIAG: &str = "info_nav_lock missing targetname\n";
pub const NAV_LOCK_MISSING_TARGET_DIAG: &str = "info_nav_lock missing target\n";
/// `SVF_DOOR` server flag checked by `info_nav_lock_use` (`bot_utils.cpp:386`).
pub const SVF_DOOR: i32 = 0x0000_0200;
/// `FL_LOCKED` flag toggled by `info_nav_lock_use` (`bot_utils.cpp:391`).
pub const FL_LOCKED: i32 = 0x0001_0000;
/// `misc_hologram` constants (`g_misc.cpp:2175-2193`).
pub const HOLOGRAM_MODEL: &str = "models/ships/strogg1/tris.md2";
pub const HOLOGRAM_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, 0.0], [16.0, 16.0, 32.0]);
pub const HOLOGRAM_SCALE: f64 = 0.75;
/// `EF_HOLOGRAM` effect bit (`g_misc.cpp:2187`).
pub const EF_HOLOGRAM: i32 = 0x2000_0000;
/// `misc_lavaball` constants (`g_misc.cpp:2201-2250`).
pub const SPAWNFLAG_LAVABALL_NO_EXPLODE: i32 = 1;
pub const LAVABALL_DEFAULT_SPEED: f64 = 185.0;
pub const LAVABALL_DAMAGE: f64 = 20.0;
pub const LAVABALL_MAX_DELAY: f64 = 5.0;
pub const LAVABALL_LIFETIME: f64 = 5.0;
pub const LAVABALL_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
pub const EF_FIREBALL: i32 = 0x0800_0000;
pub const RF_MINLIGHT: i32 = 1;
pub const CONTENTS_LAVA: i32 = 8;
/// `misc_player_mannequin` gesture constants (`g_misc.cpp:2365-2529`).
pub const MANNEQUIN_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
pub const MANNEQUIN_YAW_SPEED: f64 = 30.0;
pub const MANNEQUIN_STAND_FIRST: i32 = 0;
pub const MANNEQUIN_STAND_LAST: i32 = 39;

/// `func_animation` bmodel animation state (`SP_func_animation`, `g_misc.cpp:786-815`,
/// `G_RunBmodelAnimation`, `g_phys.cpp:880`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FuncAnimationState {
    pub enabled: bool,
    pub alternate: bool,
    pub start: i32,
    pub end: i32,
    pub alt_start: i32,
    pub alt_end: i32,
    pub speed_ms: f64,
    pub alt_speed_ms: f64,
    pub nowait: bool,
    pub alt_nowait: bool,
    pub frame: i32,
    pub next_change: f64,
}

impl FuncAnimationState {
    /// `SP_func_animation`: returns `None` when `!enabled` (entity freed).
    pub fn spawn(
        enabled: bool,
        spawnflags: i32,
        start: i32,
        end: i32,
        alt_start: i32,
        alt_end: i32,
        speed_ms: f64,
        alt_speed_ms: f64,
        nowait: bool,
        alt_nowait: bool,
    ) -> Option<Self> {
        if !enabled {
            return None;
        }
        let alternate = (spawnflags & SPAWNFLAG_ANIMATION_START_ON) != 0;
        let frame = if alternate { alt_start } else { start };
        Some(Self {
            enabled,
            alternate,
            start,
            end,
            alt_start,
            alt_end,
            speed_ms,
            alt_speed_ms,
            nowait,
            alt_nowait,
            frame,
            next_change: 0.0,
        })
    }

    /// `func_animation_use` (`g_misc.cpp:788-791`): toggles primary/alternate animation track.
    pub fn use_toggle(&mut self) {
        self.alternate = !self.alternate;
    }

    /// `G_RunBmodelAnimation`: advance `frame` along the active track when `now >= next_change`.
    pub fn step(&mut self, now: f64) -> i32 {
        if !self.enabled || now < self.next_change {
            return self.frame;
        }
        let (first, last, speed, nowait) = if self.alternate {
            (
                self.alt_start,
                self.alt_end,
                self.alt_speed_ms,
                self.alt_nowait,
            )
        } else {
            (self.start, self.end, self.speed_ms, self.nowait)
        };
        if self.frame < first || self.frame >= last {
            self.frame = first;
        } else {
            self.frame += 1;
        }
        let step_s = if speed > 0.0 {
            speed / 1000.0
        } else if nowait {
            0.0
        } else {
            0.1
        };
        self.next_change = now + step_s;
        self.frame
    }
}

/// `info_nav_lock_use` (`bot_utils.cpp:382-393`): toggle `FL_LOCKED` on a targeted entity
/// only if `SVF_DOOR` is set; returns `Err` diagnostic for non-door targets.
pub fn nav_lock_toggle_door(svflags: i32, flags: i32) -> Result<i32, &'static str> {
    if (svflags & SVF_DOOR) == 0 {
        return Err("info_nav_lock tried targeting a non-SVF_DOOR");
    }
    Ok(flags ^ FL_LOCKED)
}

/// `misc_hologram` alpha flicker (`frandom(0.2f, 0.6f)`, `g_misc.cpp:2175, 2190`).
pub fn hologram_alpha(unit_random: f64) -> f64 {
    0.2 + unit_random.clamp(0.0, 1.0) * 0.4
}

/// `misc_hologram` think step (`g_misc.cpp:2170-2176`): updates yaw (+100 deg/s * dt) and alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HologramStep {
    pub yaw: f64,
    pub alpha: f64,
}

pub fn misc_hologram_think(yaw: f64, frame_seconds: f64, unit_random: f64) -> HologramStep {
    HologramStep {
        yaw: (yaw + 100.0 * frame_seconds) % 360.0,
        alpha: hologram_alpha(unit_random),
    }
}

/// Spawned fireball parameters emitted by `misc_lavaball` `fire_fly` (`g_misc.cpp:2220-2241`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LavaballShot {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub avelocity: [f64; 3],
    pub spawnflags: i32,
    pub model: &'static str,
    pub effects: i32,
    pub renderfx: i32,
    pub lifetime: f64,
    pub next_spawner_delay: f64,
}

/// `SP_misc_lavaball` speed default (`g_misc.cpp:2248-2249`).
pub fn lavaball_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        LAVABALL_DEFAULT_SPEED
    } else {
        speed
    }
}

/// `fire_fly` (`g_misc.cpp:2220-2241`): `crandoms` are five `[-1, 1]` draws,
/// `unit_vel_z` and `unit_next_delay` are `[0, 1]` draws.
pub fn lavaball_fire_fly(
    origin: [f64; 3],
    speed: f64,
    spawnflags: i32,
    crandom_vx: f64,
    crandom_vy: f64,
    crandom_avel: [f64; 3],
    unit_vel_z: f64,
    unit_next_delay: f64,
) -> LavaballShot {
    let eff_speed = lavaball_speed(speed);
    LavaballShot {
        origin,
        velocity: [
            crandom_vx * 50.0,
            crandom_vy * 50.0,
            eff_speed * 1.75 + unit_vel_z * 200.0,
        ],
        avelocity: [
            crandom_avel[0] * 360.0,
            crandom_avel[1] * 360.0,
            crandom_avel[2] * 360.0,
        ],
        spawnflags,
        model: LAVABALL_MODEL,
        effects: EF_FIREBALL,
        renderfx: RF_MINLIGHT,
        lifetime: LAVABALL_LIFETIME,
        next_spawner_delay: unit_next_delay * LAVABALL_MAX_DELAY,
    }
}

/// `fire_touch` outcome (`g_misc.cpp:2203-2218`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LavaballTouchOutcome {
    pub damage: f64,
    pub explode: bool,
    pub free: bool,
}

/// `fire_touch`: `NO_EXPLODE` frees immediately; otherwise deals 20 dmg if `other_takedamage`,
/// frees silently in `CONTENTS_LAVA`, else explodes (`BecomeExplosion1`).
pub fn lavaball_touch(
    spawnflags: i32,
    other_takedamage: bool,
    point_contents: i32,
) -> LavaballTouchOutcome {
    if (spawnflags & SPAWNFLAG_LAVABALL_NO_EXPLODE) != 0 {
        return LavaballTouchOutcome {
            damage: 0.0,
            explode: false,
            free: true,
        };
    }
    let damage = if other_takedamage {
        LAVABALL_DAMAGE
    } else {
        0.0
    };
    let in_lava = (point_contents & CONTENTS_LAVA) != 0;
    LavaballTouchOutcome {
        damage,
        explode: !in_lava,
        free: true,
    }
}

/// `SetupMannequinModel` resolved paths (`g_misc.cpp:2427-2480`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MannequinModelSetup {
    pub skinnum: i32,
    pub model: String,
    pub weapon_model: String,
    pub skin_configstring: String,
}

/// Resolve `misc_player_mannequin` model, weapon, skin configstring, and skinnum
/// (`g_misc.cpp:2427-2480`, `max_clients` defaults to 256 in rerelease).
pub fn setup_mannequin_model(
    model_type: i32,
    weapon: Option<&str>,
    skin: Option<&str>,
    max_clients: i32,
) -> MannequinModelSetup {
    let (skinnum, model_name, default_skin) = match model_type {
        2 => (max_clients - 2, "male", "rampage"),
        3 => (max_clients - 3, "cyborg", "oni911"),
        _ => (max_clients - 1, "female", "venus"),
    };
    let weapon_name = weapon.filter(|s| !s.is_empty()).unwrap_or("w_hyperblaster");
    let skin_name = skin.filter(|s| !s.is_empty()).unwrap_or(default_skin);
    MannequinModelSetup {
        skinnum,
        model: format!("players/{model_name}/tris.md2"),
        weapon_model: format!("players/{model_name}/{weapon_name}.md2"),
        skin_configstring: format!("mannequin\\{model_name}/{skin_name}"),
    }
}

/// Gesture frame ranges for `misc_player_mannequin_use` (`g_misc.cpp:2365-2397`).
pub fn mannequin_gesture_range(gesture: i32) -> Option<(i32, i32)> {
    match gesture {
        0 => Some((72, 83)),   // GESTURE_FLIP_OFF (FRAME_flip01..=FRAME_flip12)
        1 => Some((84, 94)),   // GESTURE_SALUTE (FRAME_salute01..=FRAME_salute11)
        2 => Some((95, 111)),  // GESTURE_TAUNT (FRAME_taunt01..=FRAME_taunt17)
        3 => Some((112, 122)), // GESTURE_WAVE (FRAME_wave01..=FRAME_wave11)
        4 => Some((123, 134)), // GESTURE_POINT (FRAME_point01..=FRAME_point12)
        _ => None,
    }
}

/// Live state machine for `misc_player_mannequin` (`g_misc.cpp:2399-2529`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerMannequinState {
    pub frame: i32,
    pub next_frame: i32,
    pub gesture_active: bool,
    pub gesture_kind: i32,
    pub teleport_time: f64,
    pub scale: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub yaw: f64,
    pub ideal_yaw: f64,
    pub enemy: Option<i32>,
    pub setup: MannequinModelSetup,
}

impl PlayerMannequinState {
    /// `SP_misc_player_mannequin` (`g_misc.cpp:2494-2529`).
    pub fn spawn(
        now: f64,
        model_type: i32,
        gesture_kind: i32,
        weapon: Option<&str>,
        skin: Option<&str>,
        radius_scale: f64,
        ai_model_scale: f64,
        max_clients: i32,
    ) -> Self {
        let scale = if ai_model_scale > 0.0 {
            ai_model_scale
        } else if radius_scale > 0.0 {
            radius_scale
        } else {
            1.0
        };
        let bounds_min = [
            MANNEQUIN_BOUNDS.0[0] * scale,
            MANNEQUIN_BOUNDS.0[1] * scale,
            MANNEQUIN_BOUNDS.0[2] * scale,
        ];
        let bounds_max = [
            MANNEQUIN_BOUNDS.1[0] * scale,
            MANNEQUIN_BOUNDS.1[1] * scale,
            MANNEQUIN_BOUNDS.1[2] * scale,
        ];
        Self {
            frame: MANNEQUIN_STAND_FIRST,
            next_frame: MANNEQUIN_STAND_LAST,
            gesture_active: false,
            gesture_kind,
            teleport_time: now + 0.1,
            scale,
            bounds_min,
            bounds_max,
            yaw: 0.0,
            ideal_yaw: 0.0,
            enemy: None,
            setup: setup_mannequin_model(model_type, weapon, skin, max_clients),
        }
    }

    /// `misc_player_mannequin_use`: trigger gesture and turn toward `activator`.
    pub fn trigger(&mut self, activator: Option<i32>) {
        if let Some((start, end)) = mannequin_gesture_range(self.gesture_kind) {
            self.frame = start;
            self.next_frame = end;
            self.gesture_active = true;
            self.enemy = activator;
        }
    }

    /// `misc_player_mannequin_think`: advances animation at 10Hz and faces `enemy`.
    pub fn think(&mut self, now: f64, self_origin: [f64; 3], enemy_origin: Option<[f64; 3]>) {
        if self.teleport_time <= now {
            self.frame += 1;
            if !self.gesture_active {
                if self.frame > MANNEQUIN_STAND_LAST {
                    self.frame = MANNEQUIN_STAND_FIRST;
                }
            } else if self.frame > self.next_frame {
                self.frame = MANNEQUIN_STAND_FIRST;
                self.gesture_active = false;
                self.enemy = None;
            }
            self.teleport_time = now + 0.1;
        }
        if let (Some(_), Some(target)) = (self.enemy, enemy_origin) {
            let dx = target[0] - self_origin[0];
            let dy = target[1] - self_origin[1];
            let mut yaw = dy.atan2(dx).to_degrees();
            if yaw < 0.0 {
                yaw += 360.0;
            }
            self.ideal_yaw = yaw;
            let mut diff = self.ideal_yaw - self.yaw;
            while diff > 180.0 {
                diff -= 360.0;
            }
            while diff < -180.0 {
                diff += 360.0;
            }
            let step = diff.clamp(-MANNEQUIN_YAW_SPEED, MANNEQUIN_YAW_SPEED);
            self.yaw = (self.yaw + step).rem_euclid(360.0);
        }
    }
}
