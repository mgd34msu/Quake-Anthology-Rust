// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared save persistence.
//! Port of `src/persistence/` (container + value envelope + SaveImage subset).

#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant,
    clippy::result_large_err,
    clippy::should_implement_trait,
    clippy::new_without_default,
    clippy::len_without_is_empty,
    clippy::wrong_self_convention,
    clippy::doc_lazy_continuation
)]

pub mod armor;
pub mod bots_checkpoint;
pub mod codec;
pub mod component_clients;
pub mod container;
pub mod equipment_checkpoint;
pub mod execution;
pub mod grapple_checkpoint;
pub mod held_weapon_decl;
pub mod item_icon;
pub mod kex_q2_save;
pub mod kex_spellings;
pub mod mod_aux;
pub mod mod_callbacks;
pub mod mod_match;
pub mod mod_pickups;
pub mod mod_source;
pub mod mods;
pub mod monster_checkpoint;
pub mod native_callbacks;
pub mod native_combat_call;
pub mod native_config_layout;
pub mod native_primary_builtin;
pub mod native_primary_builtin2;
pub mod native_primary_glue;
pub mod native_primary_profiles;
pub mod native_primary_reader;
pub mod native_primary_selection;
pub mod native_primary_validation;
pub mod native_primary_world;
pub mod native_user_command;
pub mod native_weapon;
pub mod native_weapon_declaration;
pub mod nq_decoder_checkpoint;
pub mod player_checkpoint;
pub mod policy;
pub mod presentation_game_state;
pub mod presentation_snapshot;
pub mod primary_protection;
pub mod q1_foundation;
pub mod q1_save;
pub mod q1_wire_checkpoint;
pub mod q2_base_entities;
pub mod q2_classic;
pub mod q2_classic_guest;
pub mod q2_containers;
pub mod q2_ctf_checkpoint;
pub mod q2_foundation;
pub mod q2_hand_grenades;
pub mod q2_items;
pub mod q2_missionpacks;
pub mod q2_monsters;
pub mod q2_movers;
pub mod q2_players;
pub mod q2_rerelease;
pub mod q2_rerelease_native_save;
pub mod q2_rerelease_state;
pub mod q2_rogue_hints;
pub mod q2_save_folder;
pub mod q2_save_store;
pub mod q2_slot_name;
pub mod q2_typescript;
pub mod q2_weapons;
pub mod q3_arsenal_checkpoint;
pub mod q3_guest_runtime;
pub mod q3_module_cvar;
pub mod q3_save_values;
pub mod qc_compatibility;
pub mod qc_pickup_callers;
pub mod quakec_weapon_behavior_checkpoint;
pub mod qvm_behavior_document;
pub mod qvm_callbacks;
pub mod qvm_grapple;
pub mod qvm_items;
pub mod qvm_presentation;
pub mod qvm_weapon_behavior_checkpoint;
pub mod qw_decoder_checkpoint;
pub mod recipe;
pub mod rerelease_layout;
pub mod rerelease_world;
pub mod save_envelope;
pub mod save_image;
pub mod save_policy;
pub mod save_profiles;
pub mod save_select;
pub mod save_sidecar;
pub mod save_value;
pub mod server_profile;
pub mod session;
pub mod simulation_reader;
pub mod simulation_save;
pub mod source_actors;
pub mod source_bytes;
pub mod source_items;
pub mod source_json;
pub mod suite;
pub mod team_arena_overrides;
pub mod unified_components;
pub mod unified_control;
pub mod unified_frame;
pub mod unified_frame_values;
pub mod weapon_behavior_definition;
pub mod weapon_behavior_documents;
pub mod weapon_slot_checkpoints;
pub mod weapon_stage;
pub mod write;

pub use container::{decode, encode, SaveContainer, SaveHeader, HEADER_LIMIT, MAGIC};
pub use save_image::{
    parse_save_image, save_allowed, save_image_to_json, ActorLifetime, ActorSlotCheckpoint,
    ProviderCheckpoint, SaveImage, SavePolicyInput, SavedActorId, SCHEMA_VERSION,
};
pub use save_value::{
    decode_bytes_value, decode_checkpoint_value, encode_checkpoint_value, SaveFormatError,
};

pub use codec::{
    decode_body, decode_combat, decode_inventory, encode_body, encode_combat, encode_inventory,
};

pub use policy::{decode_count_policy, encode_count_policy, CountPolicy};

pub use session::{
    encode_consumption, encode_guest, parse_consumption, parse_guest, ConsumptionRecord,
    GuestRecord,
};

pub use mods::{validate_mods, ModEntry};

pub use weapon_stage::{
    read_weapon_stage_declaration, Repeat, RepeatResult, RepeatStatement, WeaponStageDeclaration,
};
pub use write::write_save_image;

pub use suite::{
    round_trip_actors_thinks, round_trip_body, round_trip_combat, round_trip_container,
    round_trip_image, round_trip_inventory, round_trip_providers,
};
pub mod mod_selection;
pub mod q3_save_reader;
pub mod qc_keys;
pub mod save_image_schema;
pub mod world_state;
