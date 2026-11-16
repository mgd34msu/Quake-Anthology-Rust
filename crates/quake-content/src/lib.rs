// SPDX-License-Identifier: GPL-2.0-or-later
//! Content discovery and catalog: game roots, products, mods.
//! Port of `src/content/roots.ts` + `src/content/catalog/` (subset).

pub mod catalog_index;
pub mod legacy_script_preprocessor;
pub mod q3_guest_catalog;
pub mod catalog_products;
pub mod catalog_timing;
pub mod catalog_weapon_resources;
pub mod user_data;
pub mod archive_paths;
pub mod archive_open;
pub mod archive_pak;
pub mod archive_zip;
pub mod addon_path;
pub mod weapon_hud;
pub mod launch_select;
pub mod remote_content;
pub mod qvm_combat;
pub mod qvm_inventory;
pub mod monster_catalog;
pub mod q3_weapon_items;
pub mod expansion_supply;
pub mod sphere_points;
pub mod horde_squads;
pub mod equipment_timing;
pub mod game_state;
pub mod paths;
pub mod armor_points;
pub mod inventory_labels;
pub mod lavasuit_frame;
pub mod loose_entry;
pub mod q1_addon_bosses;
pub mod q1_addon_commands;
pub mod q1_addon_ctf;
pub mod q1_addon_heavy;
pub mod q1_addon_kernels;
pub mod q1_addon_monsters;
pub mod q1_addon_oldnew;
pub mod q1_addon_triggers;
pub mod q1_backpack;
pub mod q1_base_grunt;
pub mod monster_roster;
pub mod monster_target;
pub mod q1_base_monsters;
pub mod q1_callbacks;
pub mod q1_character;
pub mod q1_charmed;
pub mod q1_checkpoint;
pub mod q1_checkpoint_kernels;
pub mod q1_composition;
pub mod q1_doors;
pub mod q1_extensions;
pub mod q1_eel;
pub mod authored_monsters;
pub mod q2_chick_heat;
pub mod q2_dabeam;
pub mod q2_rogue_hints;
pub mod q2_rogue_moves;
pub mod q2_rogue_gunner;
pub mod q2_rogue_infantry;
pub mod q2_rogue_soldier;
pub mod q1_lavaman;
pub mod q1_armagon;
pub mod q1_decoy;
pub mod q1_mummy;
pub mod q1_sword;
pub mod q1_entity;
pub mod q1_entity_services;
pub mod q1_finales;
pub mod q1_finales_far;
pub mod q1_q2_supply;
pub mod q1_shambler_damage;
pub mod hipnotic_overlay;
pub mod expansion_source_supply;
pub mod hipnotic_supply;
pub mod q1_q3_supply;
pub mod q2_q1_supply;
pub mod q2_chat_rules;
pub mod q2_damage_causes;
pub mod q2_fog;
pub mod q2_weapon_presentation;
pub mod q2_weapon_attachments;
pub mod hipnotic_holes;
pub mod random_body_point;
pub mod q2_q3_items;
pub mod q3_q2_supply;
pub mod q2_q3_supply;
pub mod q1_foundation_small;
pub mod q1_grunt;
pub mod q1_hazards;
pub mod q1_hipnotic;
pub mod q1_infected;
pub mod q1_messages;
pub mod q1_text;
pub mod q1_misc;
pub mod q1_missiles;
pub mod q1_missionpack_campaign;
pub mod q1_missionpack_frames;
pub mod q1_missionpack_hazards;
pub mod q1_missionpack_helpers;
pub mod q1_missionpack_messages;
pub mod q1_missionpack_misc_world;
pub mod q1_missionpack_pendulum;
pub mod q1_missionpack_rotate;
pub mod q1_missionpack_runes;
pub mod q1_missionpack_shooters;
pub mod q1_missionpack_tag_time;
pub mod q1_missionpack_world;
pub mod q1_missionpacks;
pub mod q1_missionpacks_mp;
pub mod q1_monster_actions;
pub mod q1_monster_frames;
pub mod q1_monsters;
pub mod q1_movers;
pub mod q1_movers2;
pub mod q1_mp_commands;
pub mod q1_mp_player;
pub mod q1_names;
pub mod q1_pickups;
pub mod q1_pickups2;
pub mod q1_player_anims;
pub mod q1_player_life;
pub mod q1_precache;
pub mod q1_projectiles;
pub mod q1_quakec;
pub mod q1_rogue_ending;
pub mod q1_rogue_teams;
pub mod q1_rogue_weapons;
pub mod q1_rogue_world;
pub mod q1_rules;
pub mod q1_selection;
pub mod q1_spawns;
pub mod q1_spawns2;
pub mod q1_spawns_kernels;
pub mod q1_species;
pub mod q1_species_precache;
pub mod q1_threewave;
pub mod q1_mission_weapons;
pub mod q1_travel;
pub mod q1_types;
pub mod q1_vectors;
pub mod q1_weapons;
pub mod q1_map_entities;
pub mod q1_mission_selection;
pub mod q1_give;
pub mod q1_weapon_impulse;
pub mod q1_weapons2;
pub mod q1_weapon_names;
pub mod q2_alternate_fly;
pub mod q2_attachments;
pub mod q2_base_common;
pub mod q2_base_items;
pub mod q2_base_monsters;
pub mod q2_base_scenery;
pub mod q2_callbacks;
pub mod q2_character;
pub mod q2_character_resources;
pub mod q2_checkpoint;
pub mod q2_commands;
pub mod q2_ctf;
pub mod q2_ctf_grapple;
pub mod q2_ctf_match;
pub mod q2_ctf_presentation;
pub mod q2_ctf_techs;
pub mod q2_damage;
pub mod q2_deathball;
pub mod q2_doppleganger;
pub mod q2_entities;
pub mod q2_entity_services;
pub mod q2_environment;
pub mod q2_fields_masks;
pub mod q2_fly;
pub mod q2_foundation;
pub mod q2_foundation_far;
pub mod q2_foundation_frames;
pub mod q2_foundation_gibs;
pub mod q2_foundation_infantry;
pub mod q2_foundation_lights;
pub mod q2_foundation_movers;
pub mod q2_foundation_moves;
pub mod q2_foundation_muzzle;
pub mod q2_foundation_perception;
pub mod q2_generic_frame;
pub mod q2_gibs;
pub mod q2_grapple;
pub mod q2_hand_grenade;
pub mod q2_held_weapons;
pub mod q3_held_weapons;
pub mod q2_landmarks;
pub mod q2_horde;
pub mod q2_lmctf_presentation;
pub mod q2_lmctf_match;
pub mod q2_gladb;
pub mod q2_monster_moves;
pub mod q2_monster_checkpoint;
pub mod q2_rogue_flyer;
pub mod q2_rogue_heal;
pub mod q3_world_adapter;
pub mod q2_widow;
pub mod q2_rerelease_equipment;
pub mod q2_rerelease_messages;
pub mod q2_rerelease_sounds;
pub mod q2_world_text;
pub mod q2_lmctf_vote;
pub mod q2_infantry;
pub mod q2_items;
pub mod q2_lmctf_flags;
pub mod q2_lmctf_grapple;
pub mod q2_lmctf_runes;
pub mod q2_lmctf_runtime;
pub mod q2_lmctf_spawns;
pub mod q2_lmctf_types;
pub mod q2_lmctf_weapons;
pub mod q2_match_selection;
pub mod q2_mines;
pub mod q2_missionpack_bosses;
pub mod q2_missionpack_damage;
pub mod q2_missionpack_entities;
pub mod q2_missionpack_frames;
pub mod q2_missionpack_gekk;
pub mod q2_missionpack_hounds;
pub mod q2_missionpack_items;
pub mod q2_missionpack_modes;
pub mod q2_missionpack_projectiles;
pub mod q2_missionpack_rogue;
pub mod q2_monster_ai;
pub mod q2_monster_types;
pub mod q2_missionpack_soldier;
pub mod q2_missionpack_spawn;
pub mod q2_missionpack_species;
pub mod q2_missionpack_support;
pub mod q2_missionpack_weapons;
pub mod q2_missionpacks;
pub mod q2_motion;
pub mod q2_motion_kernels;
pub mod q2_movers;
pub mod q2_mp_causes;
pub mod q2_mp_ctf;
pub mod q2_nuke;
pub mod q2_obituary;
pub mod q2_player;
pub mod q2_player_index;
pub mod q2_player_rules;
pub mod q2_presentation_far;
pub mod q2_q64;
pub mod q2_random_items;
pub mod q2_rerelease;
pub mod q2_rerelease_beam;
pub mod q2_rerelease_berserk;
pub mod q2_rerelease_campaign;
pub mod q2_rerelease_common;
pub mod q2_rerelease_entities;
pub mod q2_rerelease_environment;
pub mod q2_rerelease_frames;
pub mod q2_rerelease_guncmdr;
pub mod q2_rerelease_gunner;
pub mod q2_rerelease_lights;
pub mod q2_rerelease_players;
pub mod q2_rerelease_spawns;
pub mod q2_rerelease_species;
pub mod q2_rerelease_supertank;
pub mod q2_rerelease_tank;
pub mod q2_rerelease_triggers;
pub mod q2_rerelease_view;
pub mod q2_rerelease_world;
pub mod q2_resources;
pub mod shadow_lights;
pub mod q2_save;
pub mod q2_scenery;
pub mod q2_soldier_variants;
pub mod q2_spawns;
pub mod q2_spheres;
pub mod q2_tag;
pub mod q2_targets;
pub mod q2_targets_far;
pub mod q2_trap;
pub mod q2_triggers;
pub mod q2_turrets;
pub mod q2_view;
pub mod quakec_character_animation;
pub mod q2_weapon_defs;
pub mod q2_weapon_fire;
pub mod q2_weapon_models;
pub mod q2_weapon_pauses;
pub mod q2_weapon_turn;
pub mod q2_weapons;
pub mod q2_weapon_definitions;
pub mod q2_weapon_frames;
pub mod q3_animation;
pub mod q3_animation_config;
pub mod q3_arenas;
pub mod q3arena_client;
pub mod q3_arsenal;
pub mod q3_voice_fallback;
pub mod q3_assets;
pub mod q3_body_profile;
pub mod q3_character_events;
pub mod q3_client_admission;
pub mod q3_client_effects;
pub mod q3_client_info;
pub mod q3_client_events;
pub mod q3_client_policy;
pub mod q3_client_spawn;
pub mod q3_client_think;
pub mod q3_combat;
pub mod q3_commands;
pub mod q3_config;
pub mod q3_console;
pub mod q3_death;
pub mod q3_def;
pub mod q3_definitions;
pub mod q3_direction_byte;
pub mod q3_draw_icons;
pub mod q3_draw_status;
pub mod q3_draw_tools;
pub mod q3_effects;
pub mod q3_entities;
pub mod q3_entities_pool;
pub mod q3_entity_shared;
pub mod q3_equipment;
pub mod q3_events;
pub mod q3_format;
pub mod q3_frame;
pub mod q3_frame_audio;
pub mod q3_game_state;
pub mod q3_grapple;
pub mod q3_grapple_profile;
pub mod q3_lrctf_grapple_profile;
pub mod q3_combat_profile;
pub mod q3_equipment_presentation;
pub mod q3_bot_debug;
pub mod q3_inventory_profile;
pub mod q3_pickup_profile;
pub mod q3_ground;
pub mod q3_hitscan;
pub mod q3_hud;
pub mod q3_input_profile;
pub mod q3_item_lifecycle;
pub mod q3_item_motion;
pub mod q3_item_pickup;
pub mod q3_items;
pub mod q3_jump_pad;
pub mod q3_loading_info;
pub mod q3_local_entities;
pub mod q3_map_spawns;
pub mod q3_mark_projector;
pub mod q3_marks;
pub mod q3_model_access;
pub mod q3_scene;
pub mod q3_match;
pub mod q3_media;
pub mod q3_memory;
pub mod q3_misc;
pub mod q3_misc_spawn;
pub mod q3_missile;
pub mod q3_mover;
pub mod q3_mover_spawn;
pub mod q3_objectives;
pub mod q3_personal_portal;
pub mod q3_player_state;
pub mod q3_players;
pub mod q3_pose;
pub mod q3_prediction;
pub mod q3_presentation;
pub mod q3_presentation_audio;
pub mod q3_presentation_far;
pub mod q3_presentation_media;
pub mod q3_presentation_player_state;
pub mod q3_presentation_server_commands;
pub mod q3_presentation_scores;
pub mod q3_presentation_state;
pub mod q3_profiles;
pub mod q3_projectile;
pub mod q3_rankings;
pub mod q3_ref_entity;
pub mod q3_refdef;
pub mod q3_resources;
pub mod q3_save_callbacks;
pub mod q3_save_level;
pub mod q3_save_reader;
pub mod q3_save_state;
pub mod q3_save_values;
pub mod q3_scoreboard;
pub mod q3_server_commands;
pub mod q3_session;
pub mod q3_shader_remaps;
pub mod q3_snapshot_state;
pub mod q3_snapshot_windows;
pub mod q3_snapshots;
pub mod q3_spawn;
pub mod q3_targets;
pub mod q3_team;
pub mod q3_team_scoring;
pub mod q3_team_pick;
pub mod q3_triggers;
pub mod q3_utilities;
pub mod q3_view;
pub mod q3_weapon;
pub mod q3_weapon_pose;
pub mod q3_weapons;
pub mod q_catalog_addons;
pub mod qvm_kernels;
pub mod model_attachment;
pub mod q3_q1_supply;
pub mod start_maps;
pub mod weapon_behavior_catalog;
pub mod q2_native_damage;
mod roots;

pub use paths::{model_image_path, normalize_resource_path};
pub use roots::{
    game_family_directory, game_family_for_directory, game_relative_path, game_root_in,
    has_game_anchor, is_install_root, resolve_game_roots,
};

/// Shared Q3 product definitions. Port of
/// `src/content/q3/base/shared/definitions.ts`.

pub const DEFAULT_GRAVITY: f64 = 800.0;
pub const GIB_HEALTH: f64 = -40.0;
pub const ARMOR_PROTECTION: f64 = 0.66;
pub const MAX_ITEMS: usize = 256;
pub const EVENT_VALID_MSEC: i32 = 300;
pub const EV_EVENT_BIT1: i32 = 0x100;
pub const EV_EVENT_BITS: i32 = 0x300;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatSchema {
    pub health: usize,
    pub holdable_item: usize,
    pub weapons: usize,
    pub armor: usize,
    pub dead_yaw: usize,
    pub clients_ready: usize,
    pub max_health: usize,
    pub persistent_powerup: Option<usize>,
}

pub fn stat_schema(product: &str) -> StatSchema {
    if product == "baseq3" {
        StatSchema {
            health: 0,
            holdable_item: 1,
            weapons: 2,
            armor: 3,
            dead_yaw: 4,
            clients_ready: 5,
            max_health: 6,
            persistent_powerup: None,
        }
    } else {
        StatSchema {
            health: 0,
            holdable_item: 1,
            weapons: 3,
            armor: 4,
            dead_yaw: 5,
            clients_ready: 6,
            max_health: 7,
            persistent_powerup: Some(2),
        }
    }
}

/// `weaponCount`: 11 baseq3 / 14 missionpack.
pub fn weapon_count(product: &str) -> i32 {
    if product == "baseq3" {
        11
    } else {
        14
    }
}

#[cfg(test)]
mod tests_definitions {
    use super::*;

    #[test]
    fn schema_switches() {
        assert_eq!(stat_schema("baseq3").weapons, 2);
        assert_eq!(stat_schema("missionpack").weapons, 3);
        assert_eq!(stat_schema("missionpack").persistent_powerup, Some(2));
        assert_eq!(weapon_count("baseq3"), 11);
        assert_eq!(weapon_count("missionpack"), 14);
    }
}

// ---------------------------------------------------------------------------
// Player state. Port of `src/content/q3/base/shared/player-state.ts`
// (`PlayerStateSlots`, `PlayerStateRecord`, `PlayerState`,
// `createPlayerState`). `addEvent` debug output stays unstaged
// (no engine print route here).
/// Fixed source array with checked access.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerStateSlots {
    values: Vec<i32>,
}

impl PlayerStateSlots {
    pub fn new(length: usize) -> Self {
        PlayerStateSlots {
            values: vec![0; length],
        }
    }

    pub fn from_source(length: usize, source: Option<&[i32]>) -> Self {
        match source {
            Some(values) => {
                assert_eq!(
                    values.len(),
                    length,
                    "Player state source slots require {length} values, got {}",
                    values.len()
                );
                PlayerStateSlots {
                    values: values.to_vec(),
                }
            }
            None => PlayerStateSlots::new(length),
        }
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &i32> {
        self.values.iter()
    }

    pub fn get(&self, index: usize) -> i32 {
        self.values[index]
    }

    pub fn set(&mut self, index: usize, value: i32) {
        if index >= self.values.len() {
            panic!("Player state slot {index} outside {}", self.values.len());
        }
        self.values[index] = value;
    }

    pub fn copy(&self) -> Vec<i32> {
        self.values.clone()
    }
}

/// One predictable event frame (`addEvent` return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PredictableEvent {
    pub sequence: i32,
    pub event: i32,
    pub parameter: i32,
}

/// Owned `playerState_t` storage; the engine transports
/// game-defined integer words unchanged. Generic over the
/// product's move/weapon/state enums in TS; RS uses i32 words.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerStateRecord {
    pub product: String,
    pub command_time: i32,
    pub pm_type: i32,
    pub bob_cycle: i32,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub origin: quake_contracts::math::Vec3,
    pub velocity: quake_contracts::math::Vec3,
    pub weapon_time: i32,
    pub gravity: i32,
    pub speed: i32,
    pub delta_angles: quake_contracts::math::Vec3,
    pub ground_entity_num: i32,
    pub legs_timer: i32,
    pub legs_anim: i32,
    pub torso_timer: i32,
    pub torso_anim: i32,
    pub movement_dir: i32,
    pub grapple_point: quake_contracts::math::Vec3,
    pub e_flags: i32,
    pub event_sequence: i32,
    pub events: PlayerStateSlots,
    pub event_parms: PlayerStateSlots,
    pub external_event: i32,
    pub external_event_parm: i32,
    pub external_event_time: i32,
    pub client_num: i32,
    pub weapon: i32,
    pub weapon_state: i32,
    pub viewangles: quake_contracts::math::Vec3,
    pub viewheight: i32,
    pub damage_event: i32,
    pub damage_yaw: i32,
    pub damage_pitch: i32,
    pub damage_count: i32,
    pub stats: PlayerStateSlots,
    pub persistant: PlayerStateSlots,
    pub powerups: PlayerStateSlots,
    pub ammo: PlayerStateSlots,
    pub generic1: i32,
    pub loop_sound: i32,
    pub jumppad_ent: i32,
    pub ping: i32,
    pub pmove_framecount: i32,
    pub jumppad_frame: i32,
    pub entity_event_sequence: i32,
}

impl PlayerStateRecord {
    pub fn new(product: &str, pm_type: i32, weapon: i32, weapon_state: i32) -> Self {
        PlayerStateRecord {
            product: product.to_string(),
            command_time: 0,
            pm_type,
            bob_cycle: 0,
            pm_flags: 0,
            pm_time: 0,
            origin: quake_contracts::math::Vec3::default(),
            velocity: quake_contracts::math::Vec3::default(),
            weapon_time: 0,
            gravity: 0,
            speed: 0,
            delta_angles: quake_contracts::math::Vec3::default(),
            ground_entity_num: 0,
            legs_timer: 0,
            legs_anim: 0,
            torso_timer: 0,
            torso_anim: 0,
            movement_dir: 0,
            grapple_point: quake_contracts::math::Vec3::default(),
            e_flags: 0,
            event_sequence: 0,
            events: PlayerStateSlots::new(2),
            event_parms: PlayerStateSlots::new(2),
            external_event: 0,
            external_event_parm: 0,
            external_event_time: 0,
            client_num: 0,
            weapon,
            weapon_state,
            viewangles: quake_contracts::math::Vec3::default(),
            viewheight: 0,
            damage_event: 0,
            damage_yaw: 0,
            damage_pitch: 0,
            damage_count: 0,
            stats: PlayerStateSlots::new(16),
            persistant: PlayerStateSlots::new(16),
            powerups: PlayerStateSlots::new(16),
            ammo: PlayerStateSlots::new(16),
            generic1: 0,
            loop_sound: 0,
            jumppad_ent: 0,
            ping: 0,
            pmove_framecount: 0,
            jumppad_frame: 0,
            entity_event_sequence: 0,
        }
    }

    pub fn copy(&self) -> Self {
        let mut result = self.clone();
        result
    }

    pub fn copy_from(&mut self, source: &Self) {
        self.product = source.product.clone();
        self.command_time = source.command_time;
        self.pm_type = source.pm_type;
        self.bob_cycle = source.bob_cycle;
        self.pm_flags = source.pm_flags;
        self.pm_time = source.pm_time;
        self.origin = source.origin;
        self.velocity = source.velocity;
        self.weapon_time = source.weapon_time;
        self.gravity = source.gravity;
        self.speed = source.speed;
        self.delta_angles = source.delta_angles;
        self.ground_entity_num = source.ground_entity_num;
        self.legs_timer = source.legs_timer;
        self.legs_anim = source.legs_anim;
        self.torso_timer = source.torso_timer;
        self.torso_anim = source.torso_anim;
        self.movement_dir = source.movement_dir;
        self.grapple_point = source.grapple_point;
        self.e_flags = source.e_flags;
        self.event_sequence = source.event_sequence;
        for index in 0..self.events.len() {
            self.events.set(index, source.events.get(index));
            self.event_parms.set(index, source.event_parms.get(index));
        }
        self.external_event = source.external_event;
        self.external_event_parm = source.external_event_parm;
        self.external_event_time = source.external_event_time;
        self.client_num = source.client_num;
        self.weapon = source.weapon;
        self.weapon_state = source.weapon_state;
        self.viewangles = source.viewangles;
        self.viewheight = source.viewheight;
        self.damage_event = source.damage_event;
        self.damage_yaw = source.damage_yaw;
        self.damage_pitch = source.damage_pitch;
        self.damage_count = source.damage_count;
        for index in 0..self.stats.len() {
            self.stats.set(index, source.stats.get(index));
        }
        for index in 0..self.persistant.len() {
            self.persistant.set(index, source.persistant.get(index));
            self.powerups.set(index, source.powerups.get(index));
            self.ammo.set(index, source.ammo.get(index));
        }
        self.generic1 = source.generic1;
        self.loop_sound = source.loop_sound;
        self.jumppad_ent = source.jumppad_ent;
        self.ping = source.ping;
        self.pmove_framecount = source.pmove_framecount;
        self.jumppad_frame = source.jumppad_frame;
        self.entity_event_sequence = source.entity_event_sequence;
    }

    pub fn health(&self) -> i32 {
        self.stats.get(stat_schema(&self.product).health)
    }

    pub fn set_health(&mut self, value: i32) {
        let health = stat_schema(&self.product).health;
        self.stats.set(health, value);
    }

    pub fn add_event(&mut self, event: i32, parameter: i32) -> PredictableEvent {
        let sequence = self.event_sequence;
        self.events.set((sequence & 1) as usize, event);
        self.event_parms.set((sequence & 1) as usize, parameter);
        self.event_sequence = sequence.wrapping_add(1);
        PredictableEvent {
            sequence,
            event,
            parameter,
        }
    }
}

/// `PlayerState`: retail creation is source memset-zero
/// (`PM_NORMAL`/`WP_NONE`/`WEAPON_READY`).
pub struct PlayerState {
    pub record: PlayerStateRecord,
}

impl PlayerState {
    pub fn new(product: &str) -> Self {
        PlayerState {
            record: PlayerStateRecord::new(product, 0, 0, 0),
        }
    }

    pub fn create(product: &str) -> Self {
        PlayerState::new(product)
    }
}

#[cfg(test)]
mod tests_player_state {
    use super::*;

    #[test]
    fn slots_checked() {
        let mut slots = PlayerStateSlots::new(2);
        slots.set(1, 42);
        assert_eq!(slots.get(1), 42);
        assert_eq!(slots.copy(), vec![0, 42]);
    }

    #[test]
    fn record_events_and_health() {
        let mut ps = PlayerState::create("baseq3");
        ps.record.viewheight = 56;
        let ev = ps.record.add_event(60, 5);
        assert_eq!(ev.sequence, 0);
        assert_eq!(ps.record.events.get(0), 60);
        assert_eq!(ps.record.event_parms.get(0), 5);
        ps.record.set_health(125);
        assert_eq!(ps.record.health(), 125);
        let copy = ps.record.copy();
        assert_eq!(copy.health(), 125);
    }
}

// ---------------------------------------------------------------------------
// Shared definitions + trajectory. Port of
// `src/content/q3/base/shared/definitions.ts` (enums) and
// `src/content/q3/base/shared/trajectory.ts` (BG trajectory eval).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameType {
    Ffa = 0,
    Tournament = 1,
    SinglePlayer = 2,
    Team = 3,
    Ctf = 4,
    OneFlagCtf = 5,
    Obelisk = 6,
    Harvester = 7,
    MaxGameType = 8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Team {
    Free = 0,
    Red = 1,
    Blue = 2,
    Spectator = 3,
    NumTeams = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemType {
    Bad = 0,
    Weapon = 1,
    Ammo = 2,
    Armor = 3,
    Health = 4,
    Powerup = 5,
    Holdable = 6,
    PersistantPowerup = 7,
    Team = 8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityType {
    General = 0,
    Player = 1,
    Item = 2,
    Missile = 3,
    Mover = 4,
    Beam = 5,
    Portal = 6,
    Speaker = 7,
    PushTrigger = 8,
    TeleportTrigger = 9,
    Invisible = 10,
    Grapple = 11,
    Team = 12,
    Events = 13,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistentIndex {
    Score = 0,
    Hits = 1,
    Rank = 2,
    Team = 3,
    SpawnCount = 4,
    PlayerEvents = 5,
    Attacker = 6,
    AttackeeArmor = 7,
    Killed = 8,
    ImpressiveCount = 9,
    ExcellentCount = 10,
    DefendCount = 11,
    AssistCount = 12,
    GauntletFragCount = 13,
    Captures = 14,
}

pub fn weapon_available(product: &str, weapon: i32) -> bool {
    weapon > 0 && weapon < weapon_count(product)
}

/// `trType_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrajectoryType {
    Stationary = 0,
    Interpolate = 1,
    Linear = 2,
    LinearStop = 3,
    Sine = 4,
    Gravity = 5,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trajectory {
    pub tr_type: TrajectoryType,
    pub time: i32,
    pub duration: i32,
    pub base: quake_contracts::math::Vec3,
    pub delta: quake_contracts::math::Vec3,
}

fn seconds(milliseconds: i32) -> f32 {
    ((milliseconds as f32) * 0.001f32)
}

fn periodic_radians(time: i32, duration: i32, at_time: i32) -> f32 {
    let fraction = ((at_time - time) as f32) / (duration as f32);
    fraction * std::f32::consts::PI * 2.0
}

/// `BG_EvaluateTrajectory`.
pub fn evaluate_trajectory(tr: &Trajectory, at_time: i32) -> quake_contracts::math::Vec3 {
    use quake_core::math::{add3, scale3};
    match tr.tr_type {
        TrajectoryType::Stationary | TrajectoryType::Interpolate => tr.base,
        TrajectoryType::Linear => {
            let delta_time = seconds(at_time - tr.time);
            add3(tr.base, scale3(tr.delta, delta_time as f32))
        }
        TrajectoryType::Sine => {
            let phase = periodic_radians(tr.time, tr.duration, at_time).sin();
            add3(tr.base, scale3(tr.delta, phase))
        }
        TrajectoryType::LinearStop => {
            let end = tr.time + tr.duration;
            let time = if at_time > end { end } else { at_time };
            let delta_time = seconds(time - tr.time).max(0.0);
            add3(tr.base, scale3(tr.delta, delta_time as f32))
        }
        TrajectoryType::Gravity => {
            let delta_time = seconds(at_time - tr.time);
            let result = add3(tr.base, scale3(tr.delta, delta_time as f32));
            let fall = 0.5f32 * DEFAULT_GRAVITY as f32 * delta_time * delta_time;
            quake_contracts::math::Vec3 {
                x: result.x,
                y: result.y,
                z: result.z - fall,
            }
        }
    }
}

/// `BG_EvaluateTrajectoryDelta`.
pub fn evaluate_trajectory_delta(tr: &Trajectory, at_time: i32) -> quake_contracts::math::Vec3 {
    use quake_core::math::scale3;
    match tr.tr_type {
        TrajectoryType::Stationary | TrajectoryType::Interpolate => {
            quake_contracts::math::Vec3::default()
        }
        TrajectoryType::Linear => tr.delta,
        TrajectoryType::Sine => {
            let phase = periodic_radians(tr.time, tr.duration, at_time).cos() * 0.5;
            scale3(tr.delta, phase)
        }
        TrajectoryType::LinearStop => {
            if at_time > (tr.time + tr.duration) {
                quake_contracts::math::Vec3::default()
            } else {
                tr.delta
            }
        }
        TrajectoryType::Gravity => {
            let delta_time = seconds(at_time - tr.time);
            quake_contracts::math::Vec3 {
                x: tr.delta.x,
                y: tr.delta.y,
                z: tr.delta.z - (DEFAULT_GRAVITY as f32 * delta_time),
            }
        }
    }
}

#[cfg(test)]
mod tests_shared {
    use super::*;

    #[test]
    fn trajectory_eval() {
        let tr = Trajectory {
            tr_type: TrajectoryType::Linear,
            time: 100,
            duration: 1000,
            base: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            delta: quake_contracts::math::Vec3 {
                x: 100.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let p = evaluate_trajectory(&tr, 200);
        assert!((p.x - 10.0).abs() < 0.01);
        let d = evaluate_trajectory_delta(&tr, 200);
        assert_eq!(d.x, 100.0);
        assert!(weapon_available("baseq3", 5));
        assert!(!weapon_available("baseq3", 11));
    }
}

// ---------------------------------------------------------------------------
// Items. Port of `src/content/q3/base/shared/items.ts` (bg_misc.c
// item list + BG_CanItemBeGrabbed/playerTouchesItem).
/// One `bg_itemlist` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemDefinition {
    pub class_name: Option<&'static str>,
    pub pickup_sound: Option<&'static str>,
    pub world_models: [Option<&'static str>; 4],
    pub icon: Option<&'static str>,
    pub pickup_name: Option<&'static str>,
    pub quantity: i32,
    pub item_type: ItemType,
    pub tag: i32,
    pub precaches: &'static str,
    pub sounds: &'static str,
}
pub const ITEM_DEFINITIONS: [ItemDefinition; 52] = [
    ItemDefinition {
        class_name: None,
        pickup_sound: None,
        world_models: [None, None, None, None],
        icon: None,
        pickup_name: None,
        quantity: 0,
        item_type: ItemType::Bad,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_armor_shard"),
        pickup_sound: Some("sound/misc/ar1_pkup.wav"),
        world_models: [
            Some("models/powerups/armor/shard.md3"),
            Some("models/powerups/armor/shard_sphere.md3"),
            None,
            None,
        ],
        icon: Some("icons/iconr_shard"),
        pickup_name: Some("Armor Shard"),
        quantity: 5,
        item_type: ItemType::Armor,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_armor_combat"),
        pickup_sound: Some("sound/misc/ar2_pkup.wav"),
        world_models: [
            Some("models/powerups/armor/armor_yel.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconr_yellow"),
        pickup_name: Some("Armor"),
        quantity: 50,
        item_type: ItemType::Armor,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_armor_body"),
        pickup_sound: Some("sound/misc/ar2_pkup.wav"),
        world_models: [
            Some("models/powerups/armor/armor_red.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconr_red"),
        pickup_name: Some("Heavy Armor"),
        quantity: 100,
        item_type: ItemType::Armor,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_health_small"),
        pickup_sound: Some("sound/items/s_health.wav"),
        world_models: [
            Some("models/powerups/health/small_cross.md3"),
            Some("models/powerups/health/small_sphere.md3"),
            None,
            None,
        ],
        icon: Some("icons/iconh_green"),
        pickup_name: Some("5 Health"),
        quantity: 5,
        item_type: ItemType::Health,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_health"),
        pickup_sound: Some("sound/items/n_health.wav"),
        world_models: [
            Some("models/powerups/health/medium_cross.md3"),
            Some("models/powerups/health/medium_sphere.md3"),
            None,
            None,
        ],
        icon: Some("icons/iconh_yellow"),
        pickup_name: Some("25 Health"),
        quantity: 25,
        item_type: ItemType::Health,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_health_large"),
        pickup_sound: Some("sound/items/l_health.wav"),
        world_models: [
            Some("models/powerups/health/large_cross.md3"),
            Some("models/powerups/health/large_sphere.md3"),
            None,
            None,
        ],
        icon: Some("icons/iconh_red"),
        pickup_name: Some("50 Health"),
        quantity: 50,
        item_type: ItemType::Health,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_health_mega"),
        pickup_sound: Some("sound/items/m_health.wav"),
        world_models: [
            Some("models/powerups/health/mega_cross.md3"),
            Some("models/powerups/health/mega_sphere.md3"),
            None,
            None,
        ],
        icon: Some("icons/iconh_mega"),
        pickup_name: Some("Mega Health"),
        quantity: 100,
        item_type: ItemType::Health,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_gauntlet"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/gauntlet/gauntlet.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_gauntlet"),
        pickup_name: Some("Gauntlet"),
        quantity: 0,
        item_type: ItemType::Weapon,
        tag: 1,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_shotgun"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/shotgun/shotgun.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_shotgun"),
        pickup_name: Some("Shotgun"),
        quantity: 10,
        item_type: ItemType::Weapon,
        tag: 3,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_machinegun"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/machinegun/machinegun.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_machinegun"),
        pickup_name: Some("Machinegun"),
        quantity: 40,
        item_type: ItemType::Weapon,
        tag: 2,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_grenadelauncher"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/grenadel/grenadel.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_grenade"),
        pickup_name: Some("Grenade Launcher"),
        quantity: 10,
        item_type: ItemType::Weapon,
        tag: 4,
        precaches: "",
        sounds: "sound/weapons/grenade/hgrenb1a.wav sound/weapons/grenade/hgrenb2a.wav",
    },
    ItemDefinition {
        class_name: Some("weapon_rocketlauncher"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/rocketl/rocketl.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_rocket"),
        pickup_name: Some("Rocket Launcher"),
        quantity: 10,
        item_type: ItemType::Weapon,
        tag: 5,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_lightning"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/lightning/lightning.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_lightning"),
        pickup_name: Some("Lightning Gun"),
        quantity: 100,
        item_type: ItemType::Weapon,
        tag: 6,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_railgun"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/railgun/railgun.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_railgun"),
        pickup_name: Some("Railgun"),
        quantity: 10,
        item_type: ItemType::Weapon,
        tag: 7,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_plasmagun"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [Some("models/weapons2/plasma/plasma.md3"), None, None, None],
        icon: Some("icons/iconw_plasma"),
        pickup_name: Some("Plasma Gun"),
        quantity: 50,
        item_type: ItemType::Weapon,
        tag: 8,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_bfg"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [Some("models/weapons2/bfg/bfg.md3"), None, None, None],
        icon: Some("icons/iconw_bfg"),
        pickup_name: Some("BFG10K"),
        quantity: 20,
        item_type: ItemType::Weapon,
        tag: 9,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_grapplinghook"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons2/grapple/grapple.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_grapple"),
        pickup_name: Some("Grappling Hook"),
        quantity: 0,
        item_type: ItemType::Weapon,
        tag: 10,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_shells"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/shotgunam.md3"), None, None, None],
        icon: Some("icons/icona_shotgun"),
        pickup_name: Some("Shells"),
        quantity: 10,
        item_type: ItemType::Ammo,
        tag: 3,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_bullets"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [
            Some("models/powerups/ammo/machinegunam.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/icona_machinegun"),
        pickup_name: Some("Bullets"),
        quantity: 50,
        item_type: ItemType::Ammo,
        tag: 2,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_grenades"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/grenadeam.md3"), None, None, None],
        icon: Some("icons/icona_grenade"),
        pickup_name: Some("Grenades"),
        quantity: 5,
        item_type: ItemType::Ammo,
        tag: 4,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_cells"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/plasmaam.md3"), None, None, None],
        icon: Some("icons/icona_plasma"),
        pickup_name: Some("Cells"),
        quantity: 30,
        item_type: ItemType::Ammo,
        tag: 8,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_lightning"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [
            Some("models/powerups/ammo/lightningam.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/icona_lightning"),
        pickup_name: Some("Lightning"),
        quantity: 60,
        item_type: ItemType::Ammo,
        tag: 6,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_rockets"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/rocketam.md3"), None, None, None],
        icon: Some("icons/icona_rocket"),
        pickup_name: Some("Rockets"),
        quantity: 5,
        item_type: ItemType::Ammo,
        tag: 5,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_slugs"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/railgunam.md3"), None, None, None],
        icon: Some("icons/icona_railgun"),
        pickup_name: Some("Slugs"),
        quantity: 10,
        item_type: ItemType::Ammo,
        tag: 7,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_bfg"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/bfgam.md3"), None, None, None],
        icon: Some("icons/icona_bfg"),
        pickup_name: Some("Bfg Ammo"),
        quantity: 15,
        item_type: ItemType::Ammo,
        tag: 9,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("holdable_teleporter"),
        pickup_sound: Some("sound/items/holdable.wav"),
        world_models: [
            Some("models/powerups/holdable/teleporter.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/teleporter"),
        pickup_name: Some("Personal Teleporter"),
        quantity: 60,
        item_type: ItemType::Holdable,
        tag: 1,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("holdable_medkit"),
        pickup_sound: Some("sound/items/holdable.wav"),
        world_models: [
            Some("models/powerups/holdable/medkit.md3"),
            Some("models/powerups/holdable/medkit_sphere.md3"),
            None,
            None,
        ],
        icon: Some("icons/medkit"),
        pickup_name: Some("Medkit"),
        quantity: 60,
        item_type: ItemType::Holdable,
        tag: 2,
        precaches: "",
        sounds: "sound/items/use_medkit.wav",
    },
    ItemDefinition {
        class_name: Some("item_quad"),
        pickup_sound: Some("sound/items/quaddamage.wav"),
        world_models: [
            Some("models/powerups/instant/quad.md3"),
            Some("models/powerups/instant/quad_ring.md3"),
            None,
            None,
        ],
        icon: Some("icons/quad"),
        pickup_name: Some("Quad Damage"),
        quantity: 30,
        item_type: ItemType::Powerup,
        tag: 1,
        precaches: "",
        sounds: "sound/items/damage2.wav sound/items/damage3.wav",
    },
    ItemDefinition {
        class_name: Some("item_enviro"),
        pickup_sound: Some("sound/items/protect.wav"),
        world_models: [
            Some("models/powerups/instant/enviro.md3"),
            Some("models/powerups/instant/enviro_ring.md3"),
            None,
            None,
        ],
        icon: Some("icons/envirosuit"),
        pickup_name: Some("Battle Suit"),
        quantity: 30,
        item_type: ItemType::Powerup,
        tag: 2,
        precaches: "",
        sounds: "sound/items/airout.wav sound/items/protect3.wav",
    },
    ItemDefinition {
        class_name: Some("item_haste"),
        pickup_sound: Some("sound/items/haste.wav"),
        world_models: [
            Some("models/powerups/instant/haste.md3"),
            Some("models/powerups/instant/haste_ring.md3"),
            None,
            None,
        ],
        icon: Some("icons/haste"),
        pickup_name: Some("Speed"),
        quantity: 30,
        item_type: ItemType::Powerup,
        tag: 3,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_invis"),
        pickup_sound: Some("sound/items/invisibility.wav"),
        world_models: [
            Some("models/powerups/instant/invis.md3"),
            Some("models/powerups/instant/invis_ring.md3"),
            None,
            None,
        ],
        icon: Some("icons/invis"),
        pickup_name: Some("Invisibility"),
        quantity: 30,
        item_type: ItemType::Powerup,
        tag: 4,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_regen"),
        pickup_sound: Some("sound/items/regeneration.wav"),
        world_models: [
            Some("models/powerups/instant/regen.md3"),
            Some("models/powerups/instant/regen_ring.md3"),
            None,
            None,
        ],
        icon: Some("icons/regen"),
        pickup_name: Some("Regeneration"),
        quantity: 30,
        item_type: ItemType::Powerup,
        tag: 5,
        precaches: "",
        sounds: "sound/items/regen.wav",
    },
    ItemDefinition {
        class_name: Some("item_flight"),
        pickup_sound: Some("sound/items/flight.wav"),
        world_models: [
            Some("models/powerups/instant/flight.md3"),
            Some("models/powerups/instant/flight_ring.md3"),
            None,
            None,
        ],
        icon: Some("icons/flight"),
        pickup_name: Some("Flight"),
        quantity: 60,
        item_type: ItemType::Powerup,
        tag: 6,
        precaches: "",
        sounds: "sound/items/flight.wav",
    },
    ItemDefinition {
        class_name: Some("team_CTF_redflag"),
        pickup_sound: None,
        world_models: [Some("models/flags/r_flag.md3"), None, None, None],
        icon: Some("icons/iconf_red1"),
        pickup_name: Some("Red Flag"),
        quantity: 0,
        item_type: ItemType::Team,
        tag: 7,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("team_CTF_blueflag"),
        pickup_sound: None,
        world_models: [Some("models/flags/b_flag.md3"), None, None, None],
        icon: Some("icons/iconf_blu1"),
        pickup_name: Some("Blue Flag"),
        quantity: 0,
        item_type: ItemType::Team,
        tag: 8,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("holdable_kamikaze"),
        pickup_sound: Some("sound/items/holdable.wav"),
        world_models: [Some("models/powerups/kamikazi.md3"), None, None, None],
        icon: Some("icons/kamikaze"),
        pickup_name: Some("Kamikaze"),
        quantity: 60,
        item_type: ItemType::Holdable,
        tag: 3,
        precaches: "",
        sounds: "sound/items/kamikazerespawn.wav",
    },
    ItemDefinition {
        class_name: Some("holdable_portal"),
        pickup_sound: Some("sound/items/holdable.wav"),
        world_models: [
            Some("models/powerups/holdable/porter.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/portal"),
        pickup_name: Some("Portal"),
        quantity: 60,
        item_type: ItemType::Holdable,
        tag: 4,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("holdable_invulnerability"),
        pickup_sound: Some("sound/items/holdable.wav"),
        world_models: [
            Some("models/powerups/holdable/invulnerability.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/invulnerability"),
        pickup_name: Some("Invulnerability"),
        quantity: 60,
        item_type: ItemType::Holdable,
        tag: 5,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_nails"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/ammo/nailgunam.md3"), None, None, None],
        icon: Some("icons/icona_nailgun"),
        pickup_name: Some("Nails"),
        quantity: 20,
        item_type: ItemType::Ammo,
        tag: 11,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_mines"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [
            Some("models/powerups/ammo/proxmineam.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/icona_proxlauncher"),
        pickup_name: Some("Proximity Mines"),
        quantity: 10,
        item_type: ItemType::Ammo,
        tag: 12,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("ammo_belt"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [
            Some("models/powerups/ammo/chaingunam.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/icona_chaingun"),
        pickup_name: Some("Chaingun Belt"),
        quantity: 100,
        item_type: ItemType::Ammo,
        tag: 13,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_scout"),
        pickup_sound: Some("sound/items/scout.wav"),
        world_models: [Some("models/powerups/scout.md3"), None, None, None],
        icon: Some("icons/scout"),
        pickup_name: Some("Scout"),
        quantity: 30,
        item_type: ItemType::PersistantPowerup,
        tag: 10,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_guard"),
        pickup_sound: Some("sound/items/guard.wav"),
        world_models: [Some("models/powerups/guard.md3"), None, None, None],
        icon: Some("icons/guard"),
        pickup_name: Some("Guard"),
        quantity: 30,
        item_type: ItemType::PersistantPowerup,
        tag: 11,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_doubler"),
        pickup_sound: Some("sound/items/doubler.wav"),
        world_models: [Some("models/powerups/doubler.md3"), None, None, None],
        icon: Some("icons/doubler"),
        pickup_name: Some("Doubler"),
        quantity: 30,
        item_type: ItemType::PersistantPowerup,
        tag: 12,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_ammoregen"),
        pickup_sound: Some("sound/items/ammoregen.wav"),
        world_models: [Some("models/powerups/ammo.md3"), None, None, None],
        icon: Some("icons/ammo_regen"),
        pickup_name: Some("Ammo Regen"),
        quantity: 30,
        item_type: ItemType::PersistantPowerup,
        tag: 13,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("team_CTF_neutralflag"),
        pickup_sound: None,
        world_models: [Some("models/flags/n_flag.md3"), None, None, None],
        icon: Some("icons/iconf_neutral1"),
        pickup_name: Some("Neutral Flag"),
        quantity: 0,
        item_type: ItemType::Team,
        tag: 9,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_redcube"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/orb/r_orb.md3"), None, None, None],
        icon: Some("icons/iconh_rorb"),
        pickup_name: Some("Red Cube"),
        quantity: 0,
        item_type: ItemType::Team,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("item_bluecube"),
        pickup_sound: Some("sound/misc/am_pkup.wav"),
        world_models: [Some("models/powerups/orb/b_orb.md3"), None, None, None],
        icon: Some("icons/iconh_borb"),
        pickup_name: Some("Blue Cube"),
        quantity: 0,
        item_type: ItemType::Team,
        tag: 0,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_nailgun"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [Some("models/weapons/nailgun/nailgun.md3"), None, None, None],
        icon: Some("icons/iconw_nailgun"),
        pickup_name: Some("Nailgun"),
        quantity: 10,
        item_type: ItemType::Weapon,
        tag: 11,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_prox_launcher"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [
            Some("models/weapons/proxmine/proxmine.md3"),
            None,
            None,
            None,
        ],
        icon: Some("icons/iconw_proxlauncher"),
        pickup_name: Some("Prox Launcher"),
        quantity: 5,
        item_type: ItemType::Weapon,
        tag: 12,
        precaches: "",
        sounds: "",
    },
    ItemDefinition {
        class_name: Some("weapon_chaingun"),
        pickup_sound: Some("sound/misc/w_pkup.wav"),
        world_models: [Some("models/weapons/vulcan/vulcan.md3"), None, None, None],
        icon: Some("icons/iconw_chaingun"),
        pickup_name: Some("Chaingun"),
        quantity: 80,
        item_type: ItemType::Weapon,
        tag: 13,
        precaches: "",
        sounds: "sound/weapons/vulcan/wvulwind.wav",
    },
];

/// `itemList`: baseq3 gets the first 36 rows.
pub fn item_list(product: &str) -> &'static [ItemDefinition] {
    if product == "baseq3" {
        &ITEM_DEFINITIONS[..36]
    } else {
        &ITEM_DEFINITIONS[..]
    }
}

/// `itemAt`.
pub fn item_at(product: &str, index: usize) -> &'static ItemDefinition {
    let list = item_list(product);
    match list.get(index) {
        Some(item) => item,
        None => panic!("Item index out of range: {index}"),
    }
}

fn fold(text: &str) -> String {
    text.chars()
        .map(|c| {
            if ('A'..='Z').contains(&c) {
                char::from_u32(c as u32 + 32).expect("ascii")
            } else {
                c
            }
        })
        .collect()
}

/// `findItem` (folded pickup-name match).
pub fn find_item(product: &str, pickup_name: &str) -> Option<&'static ItemDefinition> {
    let folded = fold(pickup_name);
    item_list(product)
        .iter()
        .find(|item| item.pickup_name.is_some_and(|name| fold(name) == folded))
}

/// `findItemForPowerup`.
pub fn find_item_for_powerup(product: &str, powerup: i32) -> Option<&'static ItemDefinition> {
    item_list(product).iter().find(|item| {
        matches!(
            item.item_type,
            ItemType::Powerup | ItemType::Team | ItemType::PersistantPowerup
        ) && item.tag == powerup
    })
}

/// `findItemForHoldable`.
pub fn find_item_for_holdable(product: &str, holdable: i32) -> &'static ItemDefinition {
    item_list(product)
        .iter()
        .find(|item| item.item_type == ItemType::Holdable && item.tag == holdable)
        .expect("HoldableItem not found")
}

/// `findItemForWeapon`.
pub fn find_item_for_weapon(product: &str, weapon: i32) -> &'static ItemDefinition {
    item_list(product)
        .iter()
        .find(|item| item.item_type == ItemType::Weapon && item.tag == weapon)
        .unwrap_or_else(|| panic!("Couldn't find item for weapon {weapon}"))
}

/// `PickupEntity` subset for `can_item_be_grabbed`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickupEntity {
    pub model_index: i32,
    pub model_index2: i32,
    pub generic1: i32,
}

/// Player inventory view for the grab checks (TS `Inventory`).
pub trait PickupInventory {
    fn product(&self) -> &str;
    fn health(&self) -> i32;
    fn armor(&self) -> i32;
    fn max_health(&self) -> i32;
    fn holdable_item(&self) -> i32;
    fn team(&self) -> i32;
    fn ammo(&self, weapon: i32) -> i32;
    fn powerup(&self, powerup: i32) -> i32;
    fn persistent_powerup_index(&self) -> i32 {
        0
    }
}

/// `canQ3ArmorBeGrabbed`.
pub fn can_q3_armor_be_grabbed(ps: &impl PickupInventory) -> bool {
    if ps.product() == "missionpack" {
        let index = ps.persistent_powerup_index();
        let tag = item_at(ps.product(), index as usize).tag;
        if tag == 10 {
            return false;
        }
        let upper_bound = if tag == 11 {
            ps.max_health()
        } else {
            ps.max_health() * 2
        };
        return ps.armor() < upper_bound;
    }
    ps.armor() < ps.max_health() * 2
}

/// `canItemBeGrabbed` (`BG_CanItemBeGrabbed`).
pub fn can_item_be_grabbed(gametype: i32, ent: &PickupEntity, ps: &impl PickupInventory) -> bool {
    let list = item_list(ps.product());
    if ent.model_index < 1 || ent.model_index >= list.len() as i32 {
        panic!("BG_CanItemBeGrabbed: index out of range");
    }
    let item = item_at(ps.product(), ent.model_index as usize);
    match item.item_type {
        ItemType::Weapon => true,
        ItemType::Ammo => ps.ammo(item.tag) < 200,
        ItemType::Armor => can_q3_armor_be_grabbed(ps),
        ItemType::Health => {
            if ps.product() == "missionpack" {
                let tag = item_at(ps.product(), ps.persistent_powerup_index() as usize).tag;
                if tag == 11 {
                    return ps.health() < ps.max_health();
                }
            }
            ps.health()
                < ps.max_health()
                    * if item.quantity == 5 || item.quantity == 100 {
                        2
                    } else {
                        1
                    }
        }
        ItemType::Powerup => true,
        ItemType::PersistantPowerup => {
            if ps.product() == "baseq3" || ps.persistent_powerup_index() != 0 {
                return false;
            }
            if (ent.generic1 & 2) != 0 && ps.team() != Team::Red as i32 {
                return false;
            }
            if (ent.generic1 & 4) != 0 && ps.team() != Team::Blue as i32 {
                return false;
            }
            true
        }
        ItemType::Team => {
            if ps.product() == "missionpack" && gametype == GameType::OneFlagCtf as i32 {
                if item.tag == 9 {
                    return true;
                }
                if ps.team() == Team::Red as i32 && item.tag == 8 && ps.powerup(9) != 0 {
                    return true;
                }
                if ps.team() == Team::Blue as i32 && item.tag == 7 && ps.powerup(9) != 0 {
                    return true;
                }
            }
            if gametype == GameType::Ctf as i32 {
                if ps.team() == Team::Red as i32 {
                    return item.tag == 8
                        || (item.tag == 7 && (ent.model_index2 != 0 || ps.powerup(8) != 0));
                }
                if ps.team() == Team::Blue as i32 {
                    return item.tag == 7
                        || (item.tag == 8 && (ent.model_index2 != 0 || ps.powerup(7) != 0));
                }
            }
            ps.product() == "missionpack" && gametype == GameType::Harvester as i32
        }
        ItemType::Holdable => ps.holdable_item() == 0,
        ItemType::Bad => panic!("BG_CanItemBeGrabbed: IT_BAD"),
    }
}

/// `playerTouchesItem`.
pub fn player_touches_item(
    player_origin: quake_contracts::math::Vec3,
    item_position: &Trajectory,
    at_time: i32,
) -> bool {
    fn f(v: f32) -> f32 {
        (v as f32) as f32
    }
    let origin = evaluate_trajectory(item_position, at_time);
    let x = f(player_origin.x - origin.x);
    let y = f(player_origin.y - origin.y);
    let z = f(player_origin.z - origin.z);
    !(x > 44.0 || x < -50.0 || y > 36.0 || y < -36.0 || z > 36.0 || z < -36.0)
}

#[cfg(test)]
mod tests_items {
    use super::*;

    struct Inv {
        health: i32,
        armor: i32,
        max_health: i32,
        team: i32,
    }

    impl PickupInventory for Inv {
        fn product(&self) -> &str {
            "baseq3"
        }
        fn health(&self) -> i32 {
            self.health
        }
        fn armor(&self) -> i32 {
            self.armor
        }
        fn max_health(&self) -> i32 {
            self.max_health
        }
        fn holdable_item(&self) -> i32 {
            0
        }
        fn team(&self) -> i32 {
            self.team
        }
        fn ammo(&self, _weapon: i32) -> i32 {
            0
        }
        fn powerup(&self, _powerup: i32) -> i32 {
            0
        }
    }

    #[test]
    fn list_lookup() {
        assert_eq!(item_list("baseq3").len(), 36);
        assert_eq!(item_list("missionpack").len(), 52);
        assert_eq!(item_at("baseq3", 1).class_name, Some("item_armor_shard"));
        assert!(find_item("baseq3", "armor shard").is_some());
        assert!(find_item("baseq3", "nope").is_none());
        assert!(find_item_for_weapon("baseq3", 1).class_name.is_some());
        assert!(find_item_for_holdable("missionpack", 4)
            .class_name
            .is_some());
    }

    #[test]
    fn grab() {
        let inv = Inv {
            health: 50,
            armor: 250,
            max_health: 100,
            team: 1,
        };
        // Armor shard: 250 >= 2*100 -> not grabbable.
        assert!(!can_q3_armor_be_grabbed(&inv));
        let ent = PickupEntity {
            model_index: 1,
            model_index2: 0,
            generic1: 0,
        };
        assert!(!can_item_be_grabbed(0, &ent, &inv));
        let healthy = Inv {
            health: 50,
            armor: 50,
            max_health: 100,
            team: 1,
        };
        assert!(can_item_be_grabbed(0, &ent, &healthy));
        // Health: 50 < 100 for 25-health item (x1).
        let health_ent = PickupEntity {
            model_index: 5,
            model_index2: 0,
            generic1: 0,
        };
        assert!(can_item_be_grabbed(0, &health_ent, &healthy));
    }
}

// ---------------------------------------------------------------------------
// Jump pad. Port of `src/content/q3/base/shared/jump-pad.ts`
// (`BG_TouchJumpPad`).
/// Minimal entity view for the pad touch (full `entityState_t`
/// lives in quake-network).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JumpPadEntity {
    pub number: i32,
    pub origin2: quake_contracts::math::Vec3,
}

/// `touchJumpPad`.
pub fn touch_jump_pad(state: &mut PlayerStateRecord, jump_pad: &JumpPadEntity) {
    // MoveType::PM_NORMAL = 0; Powerup::PW_FLIGHT = 6.
    if state.pm_type != 0 || state.powerups.get(6) != 0 {
        return;
    }
    if state.jumppad_ent != jump_pad.number {
        let pitch = (quake_core::math::vector_to_angles(jump_pad.origin2).x as f64).abs();
        let pitch = if pitch > 180.0 { 360.0 - pitch } else { pitch };
        // EntityEvent::EV_JUMP_PAD = 13.
        state.add_event(13, if pitch < 45.0 { 0 } else { 1 });
    }
    state.jumppad_ent = jump_pad.number;
    state.jumppad_frame = state.pmove_framecount;
    state.velocity = jump_pad.origin2;
}

#[cfg(test)]
mod tests_jumppad {
    use super::*;

    #[test]
    fn pad_touch() {
        let mut ps = PlayerState::create("baseq3");
        ps.record.viewheight = 56;
        let pad = JumpPadEntity {
            number: 7,
            origin2: quake_contracts::math::Vec3 {
                x: 10.0,
                y: 20.0,
                z: 30.0,
            },
        };
        touch_jump_pad(&mut ps.record, &pad);
        assert_eq!(ps.record.jumppad_ent, 7);
        assert_eq!(ps.record.velocity.x, 10.0);
        assert_eq!(ps.record.event_sequence, 1);
        // PM_NONPHYSIC or flight: no-op.
        ps.record.pm_type = 5;
        let seq = ps.record.event_sequence;
        touch_jump_pad(&mut ps.record, &pad);
        assert_eq!(ps.record.event_sequence, seq);
    }
}
// ---------------------------------------------------------------------------
// Direction byte. Port of `src/content/q3/base/shared/direction-byte.ts`
// (162 vertex normals + `directionToByte`/`byteToDirection`).
pub const NUM_VERTEX_NORMALS: usize = 162;

pub const BYTE_DIRECTIONS: [quake_contracts::math::Vec3; 162] = [
    quake_contracts::math::Vec3 {
        x: -0.525731,
        y: 0.0,
        z: 0.850651,
    },
    quake_contracts::math::Vec3 {
        x: -0.442863,
        y: 0.238856,
        z: 0.864188,
    },
    quake_contracts::math::Vec3 {
        x: -0.295242,
        y: 0.0,
        z: 0.955423,
    },
    quake_contracts::math::Vec3 {
        x: -0.309017,
        y: 0.5,
        z: 0.809017,
    },
    quake_contracts::math::Vec3 {
        x: -0.16246,
        y: 0.262866,
        z: 0.951056,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.850651,
        z: 0.525731,
    },
    quake_contracts::math::Vec3 {
        x: -0.147621,
        y: 0.716567,
        z: 0.681718,
    },
    quake_contracts::math::Vec3 {
        x: 0.147621,
        y: 0.716567,
        z: 0.681718,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.525731,
        z: 0.850651,
    },
    quake_contracts::math::Vec3 {
        x: 0.309017,
        y: 0.5,
        z: 0.809017,
    },
    quake_contracts::math::Vec3 {
        x: 0.525731,
        y: 0.0,
        z: 0.850651,
    },
    quake_contracts::math::Vec3 {
        x: 0.295242,
        y: 0.0,
        z: 0.955423,
    },
    quake_contracts::math::Vec3 {
        x: 0.442863,
        y: 0.238856,
        z: 0.864188,
    },
    quake_contracts::math::Vec3 {
        x: 0.16246,
        y: 0.262866,
        z: 0.951056,
    },
    quake_contracts::math::Vec3 {
        x: -0.681718,
        y: 0.147621,
        z: 0.716567,
    },
    quake_contracts::math::Vec3 {
        x: -0.809017,
        y: 0.309017,
        z: 0.5,
    },
    quake_contracts::math::Vec3 {
        x: -0.587785,
        y: 0.425325,
        z: 0.688191,
    },
    quake_contracts::math::Vec3 {
        x: -0.850651,
        y: 0.525731,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.864188,
        y: 0.442863,
        z: 0.238856,
    },
    quake_contracts::math::Vec3 {
        x: -0.716567,
        y: 0.681718,
        z: 0.147621,
    },
    quake_contracts::math::Vec3 {
        x: -0.688191,
        y: 0.587785,
        z: 0.425325,
    },
    quake_contracts::math::Vec3 {
        x: -0.5,
        y: 0.809017,
        z: 0.309017,
    },
    quake_contracts::math::Vec3 {
        x: -0.238856,
        y: 0.864188,
        z: 0.442863,
    },
    quake_contracts::math::Vec3 {
        x: -0.425325,
        y: 0.688191,
        z: 0.587785,
    },
    quake_contracts::math::Vec3 {
        x: -0.716567,
        y: 0.681718,
        z: -0.147621,
    },
    quake_contracts::math::Vec3 {
        x: -0.5,
        y: 0.809017,
        z: -0.309017,
    },
    quake_contracts::math::Vec3 {
        x: -0.525731,
        y: 0.850651,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.850651,
        z: -0.525731,
    },
    quake_contracts::math::Vec3 {
        x: -0.238856,
        y: 0.864188,
        z: -0.442863,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.955423,
        z: -0.295242,
    },
    quake_contracts::math::Vec3 {
        x: -0.262866,
        y: 0.951056,
        z: -0.16246,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.955423,
        z: 0.295242,
    },
    quake_contracts::math::Vec3 {
        x: -0.262866,
        y: 0.951056,
        z: 0.16246,
    },
    quake_contracts::math::Vec3 {
        x: 0.238856,
        y: 0.864188,
        z: 0.442863,
    },
    quake_contracts::math::Vec3 {
        x: 0.262866,
        y: 0.951056,
        z: 0.16246,
    },
    quake_contracts::math::Vec3 {
        x: 0.5,
        y: 0.809017,
        z: 0.309017,
    },
    quake_contracts::math::Vec3 {
        x: 0.238856,
        y: 0.864188,
        z: -0.442863,
    },
    quake_contracts::math::Vec3 {
        x: 0.262866,
        y: 0.951056,
        z: -0.16246,
    },
    quake_contracts::math::Vec3 {
        x: 0.5,
        y: 0.809017,
        z: -0.309017,
    },
    quake_contracts::math::Vec3 {
        x: 0.850651,
        y: 0.525731,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.716567,
        y: 0.681718,
        z: 0.147621,
    },
    quake_contracts::math::Vec3 {
        x: 0.716567,
        y: 0.681718,
        z: -0.147621,
    },
    quake_contracts::math::Vec3 {
        x: 0.525731,
        y: 0.850651,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.425325,
        y: 0.688191,
        z: 0.587785,
    },
    quake_contracts::math::Vec3 {
        x: 0.864188,
        y: 0.442863,
        z: 0.238856,
    },
    quake_contracts::math::Vec3 {
        x: 0.688191,
        y: 0.587785,
        z: 0.425325,
    },
    quake_contracts::math::Vec3 {
        x: 0.809017,
        y: 0.309017,
        z: 0.5,
    },
    quake_contracts::math::Vec3 {
        x: 0.681718,
        y: 0.147621,
        z: 0.716567,
    },
    quake_contracts::math::Vec3 {
        x: 0.587785,
        y: 0.425325,
        z: 0.688191,
    },
    quake_contracts::math::Vec3 {
        x: 0.955423,
        y: 0.295242,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.951056,
        y: 0.16246,
        z: 0.262866,
    },
    quake_contracts::math::Vec3 {
        x: 0.850651,
        y: -0.525731,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.955423,
        y: -0.295242,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.864188,
        y: -0.442863,
        z: 0.238856,
    },
    quake_contracts::math::Vec3 {
        x: 0.951056,
        y: -0.16246,
        z: 0.262866,
    },
    quake_contracts::math::Vec3 {
        x: 0.809017,
        y: -0.309017,
        z: 0.5,
    },
    quake_contracts::math::Vec3 {
        x: 0.681718,
        y: -0.147621,
        z: 0.716567,
    },
    quake_contracts::math::Vec3 {
        x: 0.850651,
        y: 0.0,
        z: 0.525731,
    },
    quake_contracts::math::Vec3 {
        x: 0.864188,
        y: 0.442863,
        z: -0.238856,
    },
    quake_contracts::math::Vec3 {
        x: 0.809017,
        y: 0.309017,
        z: -0.5,
    },
    quake_contracts::math::Vec3 {
        x: 0.951056,
        y: 0.16246,
        z: -0.262866,
    },
    quake_contracts::math::Vec3 {
        x: 0.525731,
        y: 0.0,
        z: -0.850651,
    },
    quake_contracts::math::Vec3 {
        x: 0.681718,
        y: 0.147621,
        z: -0.716567,
    },
    quake_contracts::math::Vec3 {
        x: 0.681718,
        y: -0.147621,
        z: -0.716567,
    },
    quake_contracts::math::Vec3 {
        x: 0.850651,
        y: 0.0,
        z: -0.525731,
    },
    quake_contracts::math::Vec3 {
        x: 0.809017,
        y: -0.309017,
        z: -0.5,
    },
    quake_contracts::math::Vec3 {
        x: 0.864188,
        y: -0.442863,
        z: -0.238856,
    },
    quake_contracts::math::Vec3 {
        x: 0.951056,
        y: -0.16246,
        z: -0.262866,
    },
    quake_contracts::math::Vec3 {
        x: 0.147621,
        y: 0.716567,
        z: -0.681718,
    },
    quake_contracts::math::Vec3 {
        x: 0.309017,
        y: 0.5,
        z: -0.809017,
    },
    quake_contracts::math::Vec3 {
        x: 0.425325,
        y: 0.688191,
        z: -0.587785,
    },
    quake_contracts::math::Vec3 {
        x: 0.442863,
        y: 0.238856,
        z: -0.864188,
    },
    quake_contracts::math::Vec3 {
        x: 0.587785,
        y: 0.425325,
        z: -0.688191,
    },
    quake_contracts::math::Vec3 {
        x: 0.688191,
        y: 0.587785,
        z: -0.425325,
    },
    quake_contracts::math::Vec3 {
        x: -0.147621,
        y: 0.716567,
        z: -0.681718,
    },
    quake_contracts::math::Vec3 {
        x: -0.309017,
        y: 0.5,
        z: -0.809017,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.525731,
        z: -0.850651,
    },
    quake_contracts::math::Vec3 {
        x: -0.525731,
        y: 0.0,
        z: -0.850651,
    },
    quake_contracts::math::Vec3 {
        x: -0.442863,
        y: 0.238856,
        z: -0.864188,
    },
    quake_contracts::math::Vec3 {
        x: -0.295242,
        y: 0.0,
        z: -0.955423,
    },
    quake_contracts::math::Vec3 {
        x: -0.16246,
        y: 0.262866,
        z: -0.951056,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: -1.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.295242,
        y: 0.0,
        z: -0.955423,
    },
    quake_contracts::math::Vec3 {
        x: 0.16246,
        y: 0.262866,
        z: -0.951056,
    },
    quake_contracts::math::Vec3 {
        x: -0.442863,
        y: -0.238856,
        z: -0.864188,
    },
    quake_contracts::math::Vec3 {
        x: -0.309017,
        y: -0.5,
        z: -0.809017,
    },
    quake_contracts::math::Vec3 {
        x: -0.16246,
        y: -0.262866,
        z: -0.951056,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -0.850651,
        z: -0.525731,
    },
    quake_contracts::math::Vec3 {
        x: -0.147621,
        y: -0.716567,
        z: -0.681718,
    },
    quake_contracts::math::Vec3 {
        x: 0.147621,
        y: -0.716567,
        z: -0.681718,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -0.525731,
        z: -0.850651,
    },
    quake_contracts::math::Vec3 {
        x: 0.309017,
        y: -0.5,
        z: -0.809017,
    },
    quake_contracts::math::Vec3 {
        x: 0.442863,
        y: -0.238856,
        z: -0.864188,
    },
    quake_contracts::math::Vec3 {
        x: 0.16246,
        y: -0.262866,
        z: -0.951056,
    },
    quake_contracts::math::Vec3 {
        x: 0.238856,
        y: -0.864188,
        z: -0.442863,
    },
    quake_contracts::math::Vec3 {
        x: 0.5,
        y: -0.809017,
        z: -0.309017,
    },
    quake_contracts::math::Vec3 {
        x: 0.425325,
        y: -0.688191,
        z: -0.587785,
    },
    quake_contracts::math::Vec3 {
        x: 0.716567,
        y: -0.681718,
        z: -0.147621,
    },
    quake_contracts::math::Vec3 {
        x: 0.688191,
        y: -0.587785,
        z: -0.425325,
    },
    quake_contracts::math::Vec3 {
        x: 0.587785,
        y: -0.425325,
        z: -0.688191,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -0.955423,
        z: -0.295242,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: 0.262866,
        y: -0.951056,
        z: -0.16246,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -0.850651,
        z: 0.525731,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -0.955423,
        z: 0.295242,
    },
    quake_contracts::math::Vec3 {
        x: 0.238856,
        y: -0.864188,
        z: 0.442863,
    },
    quake_contracts::math::Vec3 {
        x: 0.262866,
        y: -0.951056,
        z: 0.16246,
    },
    quake_contracts::math::Vec3 {
        x: 0.5,
        y: -0.809017,
        z: 0.309017,
    },
    quake_contracts::math::Vec3 {
        x: 0.716567,
        y: -0.681718,
        z: 0.147621,
    },
    quake_contracts::math::Vec3 {
        x: 0.525731,
        y: -0.850651,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.238856,
        y: -0.864188,
        z: -0.442863,
    },
    quake_contracts::math::Vec3 {
        x: -0.5,
        y: -0.809017,
        z: -0.309017,
    },
    quake_contracts::math::Vec3 {
        x: -0.262866,
        y: -0.951056,
        z: -0.16246,
    },
    quake_contracts::math::Vec3 {
        x: -0.850651,
        y: -0.525731,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.716567,
        y: -0.681718,
        z: -0.147621,
    },
    quake_contracts::math::Vec3 {
        x: -0.716567,
        y: -0.681718,
        z: 0.147621,
    },
    quake_contracts::math::Vec3 {
        x: -0.525731,
        y: -0.850651,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.5,
        y: -0.809017,
        z: 0.309017,
    },
    quake_contracts::math::Vec3 {
        x: -0.238856,
        y: -0.864188,
        z: 0.442863,
    },
    quake_contracts::math::Vec3 {
        x: -0.262866,
        y: -0.951056,
        z: 0.16246,
    },
    quake_contracts::math::Vec3 {
        x: -0.864188,
        y: -0.442863,
        z: 0.238856,
    },
    quake_contracts::math::Vec3 {
        x: -0.809017,
        y: -0.309017,
        z: 0.5,
    },
    quake_contracts::math::Vec3 {
        x: -0.688191,
        y: -0.587785,
        z: 0.425325,
    },
    quake_contracts::math::Vec3 {
        x: -0.681718,
        y: -0.147621,
        z: 0.716567,
    },
    quake_contracts::math::Vec3 {
        x: -0.442863,
        y: -0.238856,
        z: 0.864188,
    },
    quake_contracts::math::Vec3 {
        x: -0.587785,
        y: -0.425325,
        z: 0.688191,
    },
    quake_contracts::math::Vec3 {
        x: -0.309017,
        y: -0.5,
        z: 0.809017,
    },
    quake_contracts::math::Vec3 {
        x: -0.147621,
        y: -0.716567,
        z: 0.681718,
    },
    quake_contracts::math::Vec3 {
        x: -0.425325,
        y: -0.688191,
        z: 0.587785,
    },
    quake_contracts::math::Vec3 {
        x: -0.16246,
        y: -0.262866,
        z: 0.951056,
    },
    quake_contracts::math::Vec3 {
        x: 0.442863,
        y: -0.238856,
        z: 0.864188,
    },
    quake_contracts::math::Vec3 {
        x: 0.16246,
        y: -0.262866,
        z: 0.951056,
    },
    quake_contracts::math::Vec3 {
        x: 0.309017,
        y: -0.5,
        z: 0.809017,
    },
    quake_contracts::math::Vec3 {
        x: 0.147621,
        y: -0.716567,
        z: 0.681718,
    },
    quake_contracts::math::Vec3 {
        x: 0.0,
        y: -0.525731,
        z: 0.850651,
    },
    quake_contracts::math::Vec3 {
        x: 0.425325,
        y: -0.688191,
        z: 0.587785,
    },
    quake_contracts::math::Vec3 {
        x: 0.587785,
        y: -0.425325,
        z: 0.688191,
    },
    quake_contracts::math::Vec3 {
        x: 0.688191,
        y: -0.587785,
        z: 0.425325,
    },
    quake_contracts::math::Vec3 {
        x: -0.955423,
        y: 0.295242,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.951056,
        y: 0.16246,
        z: 0.262866,
    },
    quake_contracts::math::Vec3 {
        x: -1.0,
        y: 0.0,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.850651,
        y: 0.0,
        z: 0.525731,
    },
    quake_contracts::math::Vec3 {
        x: -0.955423,
        y: -0.295242,
        z: 0.0,
    },
    quake_contracts::math::Vec3 {
        x: -0.951056,
        y: -0.16246,
        z: 0.262866,
    },
    quake_contracts::math::Vec3 {
        x: -0.864188,
        y: 0.442863,
        z: -0.238856,
    },
    quake_contracts::math::Vec3 {
        x: -0.951056,
        y: 0.16246,
        z: -0.262866,
    },
    quake_contracts::math::Vec3 {
        x: -0.809017,
        y: 0.309017,
        z: -0.5,
    },
    quake_contracts::math::Vec3 {
        x: -0.864188,
        y: -0.442863,
        z: -0.238856,
    },
    quake_contracts::math::Vec3 {
        x: -0.951056,
        y: -0.16246,
        z: -0.262866,
    },
    quake_contracts::math::Vec3 {
        x: -0.809017,
        y: -0.309017,
        z: -0.5,
    },
    quake_contracts::math::Vec3 {
        x: -0.681718,
        y: 0.147621,
        z: -0.716567,
    },
    quake_contracts::math::Vec3 {
        x: -0.681718,
        y: -0.147621,
        z: -0.716567,
    },
    quake_contracts::math::Vec3 {
        x: -0.850651,
        y: 0.0,
        z: -0.525731,
    },
    quake_contracts::math::Vec3 {
        x: -0.688191,
        y: 0.587785,
        z: -0.425325,
    },
    quake_contracts::math::Vec3 {
        x: -0.587785,
        y: 0.425325,
        z: -0.688191,
    },
    quake_contracts::math::Vec3 {
        x: -0.425325,
        y: 0.688191,
        z: -0.587785,
    },
    quake_contracts::math::Vec3 {
        x: -0.425325,
        y: -0.688191,
        z: -0.587785,
    },
    quake_contracts::math::Vec3 {
        x: -0.587785,
        y: -0.425325,
        z: -0.688191,
    },
    quake_contracts::math::Vec3 {
        x: -0.688191,
        y: -0.587785,
        z: -0.425325,
    },
];

/// `directionToByte` (q_math.c `DirToByte`).
pub fn direction_to_byte(value: Option<quake_contracts::math::Vec3>) -> i32 {
    let Some(value) = value else {
        return 0;
    };
    let mut best_dot = 0.0f64;
    let mut best = 0usize;
    for (index, candidate) in BYTE_DIRECTIONS.iter().enumerate() {
        let dot = quake_core::math::dot3(value, *candidate) as f64;
        if dot > best_dot {
            best_dot = dot;
            best = index;
        }
    }
    best as i32
}

/// `byteToDirection`.
pub fn byte_to_direction(byte: i32) -> quake_contracts::math::Vec3 {
    if byte < 0 || byte as usize >= NUM_VERTEX_NORMALS {
        return quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
    }
    BYTE_DIRECTIONS[byte as usize]
}

#[cfg(test)]
mod tests_direction {
    use super::*;

    #[test]
    fn roundtrip() {
        assert_eq!(byte_to_direction(0).x, -0.525731);
        assert_eq!(
            byte_to_direction(999),
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        );
        assert_eq!(direction_to_byte(None), 0);
        let up = quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        };
        assert_eq!(direction_to_byte(Some(up)), 5);
    }
}
pub mod weapon_binding_items;
pub mod weapon_paths;
pub mod archive_order;
pub mod mount_gate;
pub mod q1_monster_sources;
pub mod mg3_resources;
pub mod q1_expansion_monsters;
pub mod q2_monster_sources;
pub mod q2_rerelease_flashes;
pub mod equipment_select;
pub mod supply_profiles;
pub mod q1_missionpack_runtime;
pub mod q1_monster_runtime;
pub mod q1_registration;
pub mod q1_runtime;
pub mod q1_source_runtime;
pub mod q2_missionpack_runtime;
pub mod q2_product_runtime;
pub mod q2_rerelease_module;
pub mod q2_runtime;
pub mod q3_presentation_runtime;
pub mod q1_addon_boss_runtime;
pub mod q1_addon_context;
pub mod q1_addon_ctf_runtime;
pub mod q1_addon_frames;
pub mod q1_addon_horde_runtime;
pub mod q1_addon_ctf_live;
pub mod q1_addon_equipment_live;
pub mod q1_hipnotic_live;
pub mod q1_missionpack_live;
pub mod q1_missionpack_species_live;
pub mod q1_rogue_live;
pub mod q2_ballistics;
pub mod q2_ctf_runtime;
pub mod q2_monsters_provider;
pub mod q3_game_runtime;
pub mod q3_item_runtime;
pub mod q3_mover_runtime;
pub mod q3_spawn_handlers;
pub mod q2_overlay_moves;
pub mod q2_species_live;
pub mod q1_missionpack_species_factories;
pub mod expansion_arsenals;
pub mod mods_catalog;
pub mod q1_addon_item_commands;
pub mod q1_boss_effects;
pub mod q1_missionpack_world_live;
pub mod q1_q3_pickups;
pub mod q1_quakec_id1;
pub mod q1_quakec_stages;
pub mod q2_base_entity_hooks;
pub mod q2_base_frames;
pub mod q2_grapple_hooks;
pub mod q2_missionpack_state;
pub mod q3_combat_bridge;
pub mod q3_weapon_profile;
pub mod q1_addon_registers;
pub mod q1_base_live;
pub mod q1_live;
pub mod q3_arena_client;
pub mod q1_boss_live;
pub mod q1_mg3_live;
pub mod q1_missionpack_registers;
pub mod q2_ctf_checkpoint;
pub mod q2_missionpack_ai;
pub mod q2_targets_live;
pub mod q3_mission_hud;
pub mod q1_campaign_live;
pub mod q2_live_callbacks;
pub mod q2_missionpack_live_ai;
pub mod q2_rerelease_live_ai;
pub mod q3_presentation_live;
pub mod q3_records;
pub mod q2_monster_director;
pub mod mod_selection_set;
pub mod q1_addon_ctf_travel;
pub mod q2_base_movers;
pub mod q1_audit_port;
pub mod q2_alternate_fly_live;
pub mod q2_base_entities_live;
pub mod q2_base_monster_defs;
pub mod composition_q1_mutations;
pub mod composition_q2_save;
pub mod q1_live_classes;
pub mod q3_guest_items;
pub mod supply_q2q3_pickup;
pub mod q2_base_monster_live;
pub mod q2_followers;
pub mod q2_rerelease_q64;
pub mod q2_missionpack_entities_live;
pub mod q2_rerelease_variant_defs;
pub mod q2_missionpack_hover;
pub mod q2_port_absences;
pub mod q1_frame_tables_extra;
pub mod q1_combat;
pub mod q3_radius_damage;
