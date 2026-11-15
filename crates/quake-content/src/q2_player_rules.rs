// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player rules and state defaults. Port of
//! `src/content/q2/base/player/types.ts` (`createQ2PlayerRules`, `Q2PlayerState`
//! field defaults).

#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerRules {
    pub password: String,
    pub spectator_password: String,
    pub max_spectators: i32,
    pub cheats: bool,
    pub time_limit_minutes: f64,
    pub frag_limit: i32,
    pub map_list: Vec<String>,
    pub map_list_shuffle: bool,
    pub next_map: String,
    pub spawn_point: String,
    pub flood_messages: i32,
    pub flood_seconds: f64,
    pub flood_wait_seconds: f64,
    pub roll_speed: f64,
    pub roll_angle: f64,
    pub run_pitch: f64,
    pub run_roll: f64,
    pub bob_up: f64,
    pub bob_pitch: f64,
    pub bob_roll: f64,
    pub gun_offset: [f64; 3],
}

impl Default for Q2PlayerRules {
    fn default() -> Self {
        Q2PlayerRules {
            password: String::new(),
            spectator_password: String::new(),
            max_spectators: 4,
            cheats: false,
            time_limit_minutes: 0.0,
            frag_limit: 0,
            map_list: Vec::new(),
            map_list_shuffle: false,
            next_map: String::new(),
            spawn_point: String::new(),
            flood_messages: 4,
            flood_seconds: 4.0,
            flood_wait_seconds: 10.0,
            roll_speed: 200.0,
            roll_angle: 2.0,
            run_pitch: 0.002,
            run_roll: 0.005,
            bob_up: 0.005,
            bob_pitch: 0.002,
            bob_roll: 0.002,
            gun_offset: [0.0, 0.0, 0.0],
        }
    }
}

/// Float view rules for the built view (run/bob/gun constants).
pub fn view_rules(rules: &Q2PlayerRules) -> (f64, f64, f64, f64, f64, [f64; 3]) {
    (
        rules.run_pitch,
        rules.run_roll,
        rules.bob_pitch,
        rules.bob_roll,
        rules.bob_up,
        rules.gun_offset,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerState {
    pub slot: i32,
    pub entered_at: f64,
    pub use_q2_weapons: bool,
    pub use_q2_inventory: bool,
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub gender: String,
    pub fov: f64,
    pub hand: String,
    pub spectator: bool,
    pub requested_spectator: bool,
    pub connected: bool,
    pub dead: bool,
    pub gibbed: bool,
    pub noclip: bool,
    pub god: bool,
    pub notarget: bool,
    pub score: i32,
    pub ping: i32,
    pub respawn_time: f64,
    pub air_finished: f64,
    pub next_drown_time: f64,
    pub drown_damage: i32,
    pub old_water_level: i32,
    pub breather_sound: i32,
    pub pain_debounce: f64,
    pub damage_blood: f64,
    pub damage_armor: f64,
    pub damage_power_armor: f64,
    pub damage_knockback: f64,
    pub damage_from: [f64; 3],
    pub damage_blend: [f64; 3],
    pub damage_alpha: f64,
    pub bonus_alpha: f64,
    pub damage_pitch: f64,
    pub damage_roll: f64,
    pub damage_time: f64,
    pub power_armor_time: f64,
    pub fall_time: f64,
    pub fall_value: f64,
    pub help_changed: i32,
    pub game_help_changed: i32,
    pub landmark_free_fall: bool,
    pub landmark_noise_time: f64,
    pub old_velocity: [f64; 3],
    pub old_view_angles: [f64; 3],
    pub killer_yaw: f64,
    pub buttons: i32,
    pub latched_buttons: i32,
    pub weapon_thunk: bool,
    pub bob_time: f64,
    pub bob_move: f64,
    pub event: String,
    pub animation_priority: i32,
    pub animation_end: i32,
    pub animation_duck: bool,
    pub animation_run: bool,
    pub loop_sound: String,
    pub selected_item: Option<String>,
    pub jump_held: bool,
    pub show_scores: bool,
    pub show_inventory: bool,
    pub show_help: bool,
    pub flood_lock_until: f64,
}

impl Q2PlayerState {
    pub fn new(slot: i32, entered_at: f64) -> Self {
        Q2PlayerState {
            slot,
            entered_at,
            use_q2_weapons: true,
            use_q2_inventory: true,
            userinfo: String::new(),
            name: String::new(),
            skin: "male/grunt".to_string(),
            gender: "male".to_string(),
            fov: 90.0,
            hand: "right".to_string(),
            spectator: false,
            requested_spectator: false,
            connected: true,
            dead: false,
            gibbed: false,
            noclip: false,
            god: false,
            notarget: false,
            score: 0,
            ping: 0,
            respawn_time: 0.0,
            air_finished: 0.0,
            next_drown_time: 0.0,
            drown_damage: 2,
            old_water_level: 0,
            breather_sound: 0,
            pain_debounce: 0.0,
            damage_blood: 0.0,
            damage_armor: 0.0,
            damage_power_armor: 0.0,
            damage_knockback: 0.0,
            damage_from: [0.0, 0.0, 0.0],
            damage_blend: [0.0, 0.0, 0.0],
            damage_alpha: 0.0,
            bonus_alpha: 0.0,
            damage_pitch: 0.0,
            damage_roll: 0.0,
            damage_time: 0.0,
            power_armor_time: 0.0,
            fall_time: 0.0,
            fall_value: 0.0,
            help_changed: 0,
            game_help_changed: 0,
            landmark_free_fall: false,
            landmark_noise_time: 0.0,
            old_velocity: [0.0, 0.0, 0.0],
            old_view_angles: [0.0, 0.0, 0.0],
            killer_yaw: 0.0,
            buttons: 0,
            latched_buttons: 0,
            weapon_thunk: false,
            bob_time: 0.0,
            bob_move: 0.0,
            event: String::new(),
            animation_priority: 0,
            animation_end: 39,
            animation_duck: false,
            animation_run: false,
            loop_sound: String::new(),
            selected_item: Some("q2:weapon_blaster".to_string()),
            jump_held: false,
            show_scores: false,
            show_inventory: false,
            show_help: false,
            flood_lock_until: 0.0,
        }
    }
}

#[cfg(test)]
mod rules_tests {
    use super::*;

    #[test]
    fn rules_defaults() {
        let rules = Q2PlayerRules::default();
        assert_eq!(rules.max_spectators, 4);
        assert!(!rules.cheats);
        assert_eq!(
            (
                rules.flood_messages,
                rules.flood_seconds,
                rules.flood_wait_seconds
            ),
            (4, 4.0, 10.0)
        );
        assert_eq!((rules.roll_speed, rules.roll_angle), (200.0, 2.0));
        assert_eq!((rules.run_pitch, rules.run_roll), (0.002, 0.005));
        assert_eq!(
            (rules.bob_up, rules.bob_pitch, rules.bob_roll),
            (0.005, 0.002, 0.002)
        );
        let (rp, rr, bp, br, bu, go) = view_rules(&rules);
        assert_eq!((rp, rr, bp, br, bu), (0.002, 0.005, 0.002, 0.002, 0.005));
        assert_eq!(go, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn state_defaults() {
        let state = Q2PlayerState::new(3, 100.0);
        assert_eq!(state.slot, 3);
        assert_eq!(state.skin, "male/grunt");
        assert_eq!(state.fov, 90.0);
        assert!(state.connected && !state.dead && !state.gibbed);
        assert_eq!(state.drown_damage, 2);
        assert_eq!(state.animation_end, 39);
        assert_eq!(state.selected_item.as_deref(), Some("q2:weapon_blaster"));
        assert!(state.use_q2_weapons && state.use_q2_inventory);
        assert!(!state.show_scores && !state.show_inventory && !state.show_help);
    }
}
