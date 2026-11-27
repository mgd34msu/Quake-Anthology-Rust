// SPDX-License-Identifier: GPL-2.0-or-later
//! Core engine primitives: math, numerics, cvars, command parsing.
//! Port of `src/core/` (parsable subset; renderer/platform glue lives
//! in upper crates). Lowest layers after contracts/foundation.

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

pub mod binding_store;
pub mod bindings;
pub mod canonical_supply;
pub mod caption_timeline;
pub mod command_buffer;
pub mod command_text;
pub mod common_compress;
pub mod common_entities;
pub mod common_parse;
pub mod common_tokenizer;
pub mod console_buffer;
pub mod console_field;
pub mod console_kernels;
pub mod console_source_field;
pub mod cvar_info;
pub mod cvar_mirror;
pub mod cvars;
pub mod dedicated_console;
pub mod device_settings;
pub mod draw_2d;
pub mod game_format;
pub mod game_numeric;
pub mod gamepad;
pub mod guest_console;
pub mod haptics;
pub mod image_settings;
pub mod impulse;
pub mod info_string;
pub mod input_buttons;
pub mod input_keys;
pub mod kex_keys;
pub mod key_codes;
pub mod llm_batch;
pub mod localization_args;
pub mod localization_helpers;
pub mod localization_key;
pub mod localization_resources;
pub mod localization_table;
pub mod localize;
pub mod math;
pub mod md4;
pub mod media_captions;
pub mod midi;
pub mod mouse;
pub mod mouse_buttons;
pub mod mouse_settings;
pub mod native_config_lines;
pub mod native_saves;
pub mod numeric;
pub mod omnitimer;
pub mod pitch_drift;
pub mod q1_wheel;
pub mod q2_owner;
pub mod q2_random;
pub mod q2_settings;
pub mod q3_cd_key;
pub mod q3_game_cvars;
pub mod q3_product_policy;
pub mod random;
pub mod renderer_math;
pub mod resource_name_index;
pub mod router;
pub mod sdl_keys;
pub mod seat;
pub mod seat_settings;
pub mod seats_fx_hud;
pub mod server_lmctf;
pub mod server_match;
pub mod server_profile;
pub mod server_q2;
pub mod server_q2_flags;
pub mod server_q2_owner;
pub mod server_rotation;
pub mod server_setting;
pub mod setting_declarations;
pub mod setting_layers;
pub mod setting_spellings;
pub mod source_joystick;
pub mod source_midi;
pub mod source_random;
pub mod subtitle;
pub mod text_layout;
pub mod user_command;
pub mod weapon_bindings;
pub mod word_wrap;

pub use command_text::{
    ascii_fold, command_separator_offset, expand_command_macros, is_q1, is_q2, tokenize_command,
    CommandTextMode, CommandTokens,
};
pub use cvars::{CvarFlag, CvarRead, CvarRegistry, Q2CvarFlag};
pub use info_string::{info_value_for_key, print_info};
pub use math::{
    add3, add3_double, add3_into, angle_mod, angle_normalize_180, angle_normalize_360,
    angle_vectors, angle_vectors_rule, angle_vectors_rule_into, angles_to_axis, clamp_short,
    cross3, cross3_double, cross3_into, cross3_stored, distance3_double, dot3, dot3_double, hypot3,
    identity_mat4, length3, length3_double, lerp3, lerp3_double, lerp3_into, normalize3,
    normalize3_double_hypot, normalize3_double_or_zero, normalize3_into, normalize3_or_zero,
    normalize3_or_zero_into, q_log2, qvm_angle_mod, qvm_angle_vectors, scale3, scale3_double,
    scale3_into, sub3, sub3_double, sub3_into, vec2, vec3, vec4, vector_to_angles,
    vector_to_angles_rule, AngleMathRule, VectorToAnglesRule,
};
pub use numeric::{
    checked_float_to_int, float32, int32, native_atof, native_atoi, q_crandom, q_rand, q_random,
    qvm_float_to_int, uint32, NumericOperations, Q3Random,
};
pub use quake_contracts::math::ZERO_VEC3;
pub use random::RandomStep;
pub mod console_discovery;

pub mod console_draw;
pub mod console_session;
pub mod cvar_numbers;
pub mod gl_programs_table;
pub mod kfont;
pub mod llm_client;
pub mod llm_session;
pub mod material_cinematic;
pub mod q3_font_draw;
pub mod settings_store;
pub mod source_input;
pub mod text_atlas;
pub mod text_registry;
pub mod user_file_store;
