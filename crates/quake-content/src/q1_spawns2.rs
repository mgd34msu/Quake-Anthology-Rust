// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 spawn dispatch kernels. Pure core of
//! `src/content/q1/foundation/spawns.ts`: the spawn classname table,
//! fog, and teledeath timing.

/// Spawn classname dispatch table (unknown names throw).
pub const SPAWN_CLASSNAMES: [&str; 54] = [
    "worldspawn",
    "func_door",
    "func_button",
    "func_door_secret",
    "func_plat",
    "func_wall",
    "trigger_once",
    "trigger_multiple",
    "trigger_secret",
    "trigger_activate_coop_spawns",
    "trigger_counter",
    "trigger_relay",
    "trigger_teleport",
    "trigger_changelevel",
    "trigger_hurt",
    "trigger_push",
    "misc_teleporter_dest",
    "target_speaker",
    "target_relay",
    "target_delay",
    "target_remove_powerups",
    "func_timer",
    "trigger_always",
    "func_static",
    "func_bobbing",
    "misc_portal_surface",
    "misc_portal_camera",
    "info_teleport_destination",
    "testplayerstart",
    "info_player_start",
    "info_player_coop",
    "info_player_deathmatch",
    "info_player_start2",
    "info_intermission",
    "info_notnull",
    "target_location",
    "target_position",
    "info_null",
    "info_player_intermission",
    "info_player_team1",
    "info_player_team2",
    "info_player_single",
    "info_spectator",
    "info_camp",
    "info_podium",
    "misc_model",
    "path_corner",
    "light",
    "light_fluoro",
    "light_fluorospark",
    "ambient_comp_hum",
    "ambient_drone",
    "misc_explobox",
    "misc_explobox2",
];

/// Teleport fog lifetime.
pub const FOG_DELAY: f64 = 0.2;
/// Teledeath lifetime.
pub const TELEDEATH_DELAY: f64 = 0.2;
/// Teledeath force-retouch level.
pub const TELEDEATH_RETOUCH: i32 = 2;
/// Teledeath bounds padding.
pub const TELEDEATH_PAD: f64 = 1.0;
/// Place-item delay.
pub const PLACE_DELAY: f64 = 0.2;

/// Spawn name validity for the dispatch table.
pub fn known_spawn(classname: &str) -> bool {
    SPAWN_CLASSNAMES.contains(&classname)
}

/// Telefog: schedule + effect at the origin.
pub fn fog_schedule() -> f64 {
    FOG_DELAY
}

/// Teledeath bounds: padded body bounds.
pub fn teledeath_bounds(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [
            bounds_min[0] - TELEDEATH_PAD,
            bounds_min[1] - TELEDEATH_PAD,
            bounds_min[2] - TELEDEATH_PAD,
        ],
        [
            bounds_max[0] + TELEDEATH_PAD,
            bounds_max[1] + TELEDEATH_PAD,
            bounds_max[2] + TELEDEATH_PAD,
        ],
    )
}

#[cfg(test)]
mod q1_spawns_tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(SPAWN_CLASSNAMES.len(), 54);
        assert_eq!(SPAWN_CLASSNAMES[0], "worldspawn");
        assert_eq!(SPAWN_CLASSNAMES[1], "func_door");
        assert!(known_spawn("func_wall"));
        assert!(known_spawn("trigger_relay"));
        assert!(!known_spawn("unknown_thing"));
        assert_eq!(FOG_DELAY, 0.2);
        assert_eq!(TELEDEATH_DELAY, 0.2);
        assert_eq!(TELEDEATH_RETOUCH, 2);
        assert_eq!(fog_schedule(), 0.2);
        let (min, max) = teledeath_bounds([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
        assert_eq!(min, [-17.0, -17.0, -25.0]);
        assert_eq!(max, [17.0, 17.0, 33.0]);
    }
}
