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
/// Autosave minimum.
pub const AUTOSAVE_MIN: f64 = 0.0;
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
