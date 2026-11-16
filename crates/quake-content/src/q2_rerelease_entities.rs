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

/// `Q2RereleaseEntities::callbacks` think keys (TS order).
pub const ENTITY_THINK_FULL: &[&str] = &[
    "rr.info_world_text_think",
    "rr.target_poi_setup",
    "rr.trigger_coop_relay_think",
    "rr.target_crossunit_target_think",
    "rr.check_target_healthbar",
];
/// `Q2RereleaseEntities::callbacks` touch keys (TS order).
pub const ENTITY_TOUCH_FULL: &[&str] = &["rr.trigger_flashlight_touch", "rr.trigger_fog_touch"];
/// `Q2RereleaseEntities::callbacks` use keys (TS order).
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
    if enabled { FLASHLIGHT_ON_SOUND } else { FLASHLIGHT_OFF_SOUND }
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
        fog_vec_add(fog_vec_sub(bounds_max, bounds_min), fog_vec_sub(body_bounds_max, body_bounds_min)),
        0.5,
    );
    let start = [-movedir[0] * size[0], -movedir[1] * size[1], -movedir[2] * size[2]];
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
    value.map(str::to_string).unwrap_or_else(|| current.to_string())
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

#[cfg(test)]
mod q2_rerelease_entities_tests {
    use super::*;

    #[test]
    fn flares_and_sky() {
        assert_eq!(flare_flags(0, false), 0x200000);
        assert_eq!(flare_flags(8, true), 0x200001 | 256);
        assert_eq!(flare_flags(7, false), 0x200000 | (7 << 10));
        assert_eq!(sky_name(None), "unit1_");
        assert_eq!(sky_name(Some("unit2_")), "unit2_");
        assert!(sky_autorotate(None));
        assert!(!sky_autorotate(Some(0)));
        assert_eq!(DEFAULT_SKY_AXIS, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn gating_and_fog() {
        assert_eq!(fog_transition_ms(1.5), 1500);
        assert_eq!(fog_transition_ms(100.0), 65535);
        assert_eq!(fog_transition_ms(-1.0), 0);
        assert!(fog_gated(11.0, 10.0));
        assert!(!fog_gated(9.0, 10.0));
        assert_eq!(flashlight_touch(1, 0.0, 0.0), FlashlightTouch::On);
        assert_eq!(flashlight_touch(2, 0.0, 0.0), FlashlightTouch::Off);
        assert_eq!(flashlight_touch(0, 100.0, 0.5), FlashlightTouch::On);
        assert_eq!(flashlight_touch(0, 100.0, -0.5), FlashlightTouch::Off);
        assert_eq!(flashlight_touch(0, 10.0, 0.5), FlashlightTouch::None);
        assert_eq!(RELAY_THROTTLE, 5.0);
        assert!(poi_blocked(10, 5));
        assert!(!poi_blocked(3, 5));
        assert!(!poi_blocked(10, 0));
        assert!(autosave_due(10.0, 0.0, 5.0));
        assert!(!autosave_due(4.0, 0.0, 5.0));
        assert!(cross_unit_fires(0x0001, 0xff00ff));
        assert!(!cross_unit_fires(0xff00, 0xff00ff));
        assert_eq!(health_fraction(50.0, 100.0), 0.5);
        assert_eq!(health_fraction(200.0, 100.0), 1.0);
        assert_eq!(health_fraction(-5.0, 100.0), 0.0);
        assert!(health_empty(0.0, None));
        assert!(health_empty(100.0, Some(5.0)));
        assert!(!health_empty(100.0, None));
    }

    #[test]
    fn live_dispatch() {
        assert_eq!(RERELEASE_ENTITY_CLASSNAMES.len(), 15);
        assert!(rerelease_entity_spawn("misc_flare", false));
        assert!(rerelease_entity_spawn("target_poi", false));
        assert!(rerelease_entity_spawn("target_poi", true));
        assert!(rerelease_entity_removed("target_poi", true));
        assert!(!rerelease_entity_removed("misc_flare", true));
        assert!(!rerelease_entity_spawn("worldspawn", false));
        assert!(!rerelease_entity_spawn("monster_berserk", false));
        assert_eq!(ENTITY_THINK.len(), 2);
        assert_eq!(ENTITY_TOUCH.len(), 2);
        assert!(!ENTITY_USE.is_empty());
    }

    #[test]
    fn text_and_flags() {
        assert_eq!(world_text_color(0), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(
            world_text_color(7),
            Some([116.0 / 255.0, 61.0 / 255.0, 50.0 / 255.0, 1.0])
        );
        assert_eq!(world_text_color(9), None);
        assert_eq!(world_text_yaw(0.0), 180.0);
        assert_eq!(world_text_yaw(200.0), 20.0);
        assert_eq!(world_text_size(0.0), 0.2);
        assert_eq!(world_text_size(3.0), 3.0);
        assert_eq!(server_flags_cleared("map*2", 0x0000ffff), 0x0000ff00);
        assert_eq!(server_flags_cleared("map", 0x0000ffff), 0x0000ffff);
        assert_eq!(FL_FLASHLIGHT, 0x400000);
        assert_eq!(HEALTH_BAR_SLOTS, 2);
    }
}
