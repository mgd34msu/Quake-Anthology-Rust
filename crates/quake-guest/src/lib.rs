// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest gameplay CPUs: QuakeC logic, QVM programs, Q2 DLL hosts.
//! Port of `src/guest/` + `src/compat/` (memory + VM surface subset).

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

pub mod abi_adapter;
pub mod abi_plan;
pub mod abi_snapshot;
pub mod abi_values;
pub mod classic_combat_profile;
pub mod classic_layout;
pub mod classic_strings;
pub mod concurrent_supervisor;
pub mod cpuid;
pub mod dll;
pub mod elf;
pub mod elf_unwind;
pub mod exports;
pub mod fast_arithmetic;
pub mod fast_vm;
pub mod floating;
pub mod format_arguments;
pub mod format_parse;
pub mod format_scan;
pub mod guest_console;
pub mod guest_regs;
pub mod guest_strings;
pub mod imports;
pub mod legacy_bot_flags;
pub mod legacy_client_abi;
pub mod legacy_presentation;
pub mod load_config;
pub mod map;
pub mod memory;
pub mod native_combat_call;
pub mod native_input;
pub mod native_mod_client_stages;
pub mod native_mod_items;
pub mod native_mod_pickups;
pub mod native_mod_provider;
pub mod native_mod_region;
pub mod native_primary;
pub mod native_primary_player;
pub mod native_primary_player_profile;
pub mod native_primary_profiles;
pub mod native_primary_reader;
pub mod native_primary_weapon_profile;
pub mod native_q3_syscall;
pub mod native_so;
pub mod natives;
pub mod opcode;
pub mod pe;
pub mod printf;
pub mod projection_slots;
pub mod q2_native_world;
pub mod q2_rerelease_api;
pub mod q2_rerelease_client_profile;
pub mod q2_rerelease_layout;
pub mod q2_rerelease_player_state;
pub mod q2_rerelease_semantics;
pub mod q2_rerelease_spatial;
pub mod q2_rerelease_text;
pub mod q3_input_profile;
pub mod q3_native_profile;
pub mod qc_body_binding;
pub mod qc_borrowed_actors;
pub mod qc_builtins;
pub mod qc_damage_call;
pub mod qc_entities;
pub mod qc_entity_host;
pub mod qc_machine;
pub mod qc_message_effects;
pub mod qc_message_routing;
pub mod qc_mod_commands;
pub mod qc_mod_input;
pub mod qc_mod_items;
pub mod qc_mod_objectives;
pub mod qc_movement_host;
pub mod qc_presentation_host;
pub mod qc_profile;
pub mod qc_program;
pub mod qc_pusher_host;
pub mod qc_pusher_projection;
pub mod qc_q1_source_save;
pub mod qc_save;
pub mod qc_source_call;
pub mod qc_spatial_host;
pub mod qc_weapon_behavior_profile;
pub mod qc_world_host;
pub mod quakec;
pub mod qvm_allocation;
pub mod qvm_artifacts;
pub mod qvm_body_scope;
pub mod qvm_bot_records;
pub mod qvm_bot_records_ref;
pub mod qvm_browser;
pub mod qvm_cgame_body;
pub mod qvm_cinematic;
pub mod qvm_client_audio;
pub mod qvm_client_collision;
pub mod qvm_client_game;
pub mod qvm_client_scripts;
pub mod qvm_client_state;
pub mod qvm_combat_words;
pub mod qvm_common;
pub mod qvm_compatibility;
pub mod qvm_cvar_syscalls;
pub mod qvm_entity_record;
pub mod qvm_entity_tokens;
pub mod qvm_exec;
pub mod qvm_float_format;
pub mod qvm_game_data;
pub mod qvm_game_state;
pub mod qvm_grapple_profile;
pub mod qvm_guest_memory;
pub mod qvm_image;
pub mod qvm_image_header;
pub mod qvm_import;
pub mod qvm_interpreter;
pub mod qvm_item_catalog;
pub mod qvm_item_storage;
pub mod qvm_limits;
pub mod qvm_mark_spans;
pub mod qvm_math_syscalls;
pub mod qvm_memory;
pub mod qvm_memory_host;
pub mod qvm_memory_syscalls;
pub mod qvm_mod_actor_frame_check;
pub mod qvm_mod_actors;
pub mod qvm_mod_actors_check;
pub mod qvm_mod_checkpoint;
pub mod qvm_mod_fields;
pub mod qvm_mod_items;
pub mod qvm_mod_items_check;
pub mod qvm_mod_provider;
pub mod qvm_mod_validation;
pub mod qvm_objective_address;
pub mod qvm_objectives;
pub mod qvm_operations;
pub mod qvm_player_events;
pub mod qvm_player_record;
pub mod qvm_presentation_checkpoint;
pub mod qvm_primary_inventory;
pub mod qvm_primary_pickup;
pub mod qvm_primary_player;
pub mod qvm_primary_presentation;
pub mod qvm_primary_profile;
pub mod qvm_projection_slots;
pub mod qvm_protection_check;
pub mod qvm_regions;
pub mod qvm_registry;
pub mod qvm_render_record;
pub mod qvm_render_traps;
pub mod qvm_scan;
pub mod qvm_script_record;
pub mod qvm_server_game;
pub mod qvm_server_info_syscalls;
pub mod qvm_shared_entity;
pub mod qvm_snap_vector;
pub mod qvm_symbols;
pub mod qvm_trace_record;
pub mod qvm_ui;
pub mod qvm_ui_key;
pub mod qvm_user_command;
pub mod qvm_vector_syscalls;
pub mod qvm_weapon_profile;
pub mod qvm_weapon_stage;
pub mod qvm_weapon_stage_check;
pub mod raw_sse;
pub mod relocate;
pub mod sse;
pub mod tls;
pub mod trigonometric;
pub mod vm;
pub mod windows_contracts;
pub mod windows_crt;
pub mod windows_files;
pub mod windows_kernel;
pub mod windows_runtime;
pub mod x64_cache;
pub mod x64_cpu;
pub mod x64_decode;
pub mod x64_integer_kernel;
pub mod x64_integer_plan;
pub mod x64_operands;
pub mod x64_plan;
pub mod x86;
pub mod x86_alu;
pub mod x86_arithmetic;
pub mod x86_cpu;
pub mod x86_decode;
pub mod x86_fast;
pub mod x87;
pub mod x87_dispatch;
pub mod x87_extended;
pub mod x87_returns;

pub use memory::{GuestMemory, GuestRead, GuestWrite, VMMAIN, VMMEM_BASE};
pub use opcode::{QvmOpcode, QvmProgramHeader, QVM_HEADER_BYTES};
pub use vm::{QvmVm, VmError, MAX_STACK_DEPTH, MAX_STEPS};

pub use dll::{DllHost, DllImport, DllTask, GAME_ACQUIRE, GAME_UNLOAD};
pub use pe::{
    parse_pe, parse_pe_full, parse_unwind, unwind_directory, PeDirectory, PeFile, PeHeaders,
    PeSection, UnwindRecord, DIRECTORY_EXCEPTION, DIRECTORY_LOAD_CONFIG,
};

pub use map::{map_pe_image, map_pe_into_sparse_memory, MappedImage, PeError};

pub use relocate::{apply_relocations, IMAGE_REL_BASED_DIR64, IMAGE_REL_BASED_HIGHLOW};

pub use exports::{
    resolve_pe_export, ExportSymbol, ExportTarget, PeExport, PeImageExports, ResolvedExport,
};
pub use imports::{read_imports, GuestImport};

pub use qc_builtins::{qc_host_kind, qc_host_requirements, QcBuiltinRequirement, QcHostKind};
pub use qc_machine::{QcFault, QcFunction, QcMachine, QcOpcode, QcStatement, QcStrings};
pub use quakec::{QuakeC, QuakeCField, QuakeCStatement, QuakeCType};
pub use x86::{X86Cpu, X86Error};
pub use x86_decode::{ModRM, Prefixes, Segment, X86DecodeError, X86Decoder, X86OperandKind};

pub use load_config::{parse_load_config, LoadConfig};
pub use tls::{parse_tls, parse_tls_full, rva_to_offset, TlsInfo, TlsTemplate};

pub use concurrent_supervisor::{
    ConcurrentGuestRuntime, ConcurrentGuestSupervisor, FloorPlaneTraceHost, GuestHostEvent,
    GuestLanguage, ModCompositionMode, OpenSpaceTraceHost, Q2CAbiGuestRuntime, Q2CAbiTickFn,
    Q2GuestBackend, Q2SharedEdictC, Q2SharedHostImportC, Q3NativeGuestRuntime, Q3QvmGuestRuntime,
    Q3SupervisorSyscallHost, QuakeCGuestRuntime, SharedEntity, SharedEntityTable, SharedTraceHost,
    SharedTraceRequest, SharedTraceResult, SupervisorTickContext, SupervisorTickReport,
    Q3_GAME_RUN_FRAME, Q3_SHARED_ENTITY_STRIDE,
};
pub use fast_vm::{
    execute_fast_qc, execute_fast_qvm, CompiledQcFunction, CompiledQcProgram, CompiledQvmProgram,
    FastQcOp, FastQcState, FastQvmOp, FastQvmState,
};
pub use native_so::{
    classic_game_import_table, detect_guest_module_format, host_elf_abi,
    rerelease_game_import_table, validate_native_elf_bytes, validate_native_elf_file,
    ClassicGameExportC, ClassicGameImportC, ElfNativeAbiInfo, GuestModuleFormat, NativeQ2Library,
    NativeQ3Library, RereleaseCsurfaceC, RereleaseCvarC, RereleaseGameExportC,
    RereleaseGameImportC, RereleaseTraceC, RereleaseUsercmdC, Q2_CLASSIC_API_VERSION,
    Q2_RERELEASE_API_VERSION,
};
pub use natives::{dispatch_trap, native_name, trap_arity, QvmNative, TrapCall};
pub use q2_emulated_dll::{EmulatedQ2DllHost, EmulatedQ2Edition};
pub use x64_plan::X86NumericTransport;

pub mod system_v_coverage;

pub mod qc_spatial_bounds;

pub mod elf_load;
pub mod format_services;
pub mod guest_runner;
pub mod native_damage;
pub mod native_mod_actors;
pub mod native_mod_armor;
pub mod native_mod_armor_live;
pub mod native_mod_clients;
pub mod native_mod_combat;
pub mod native_mod_deferred;
pub mod native_mod_entries;
pub mod native_mod_invocations;
pub mod native_mod_protection;
pub mod native_pickups;
pub mod native_primary_bindings;
pub mod native_weapon;
pub mod native_weapon_stage;
pub mod q2_classic_hosts;
pub mod q2_classic_mod_live;
pub mod q2_emulated_dll;
pub mod q2_rerelease_bindings;
pub mod q2_rerelease_combat_binding;
pub mod q2_rerelease_deferred_live;
pub mod q2_rerelease_host;
pub mod q2_rerelease_imports;
pub mod q2_rerelease_module_full;
pub mod q2_rerelease_public_state;
pub mod q3_native_imports;
pub mod q3_native_memory;
pub mod q3_native_module;
pub mod qc_actor_collision;
pub mod qc_client_host;
pub mod qc_derivation;
pub mod qc_executor;
pub mod qc_mod_actors;
pub mod qc_mod_clients;
pub mod qc_mod_combat;
pub mod qc_mod_environment;
pub mod qc_mod_live_items;
pub mod qc_mod_messages;
pub mod qc_mod_pickups;
pub mod qc_mod_protection;
pub mod qc_mod_provider;
pub mod qc_mod_validation;
pub mod qc_profile_live;
pub mod qc_quakeworld_presentation;
pub mod qc_save_capture;
pub mod qvm_bot_syscalls;
pub mod qvm_client_traps;
pub mod qvm_combat_binding;
pub mod qvm_combat_scope;
pub mod qvm_file_syscalls;
pub mod qvm_game_combat;
pub mod qvm_game_data_view;
pub mod qvm_game_equipment;
pub mod qvm_game_input;
pub mod qvm_game_inventory;
pub mod qvm_game_memory;
pub mod qvm_game_pickups;
pub mod qvm_game_weapons;
pub mod qvm_mod_clients;
pub mod qvm_mod_grapple;
pub mod qvm_mod_input;
pub mod qvm_mod_legacy_bot;
pub mod qvm_mod_presentation;
pub mod qvm_mod_spatial;
pub mod qvm_module;
pub mod qvm_snapshot_record;
pub mod qvm_syscall_host;
pub mod sparse_memory;
pub mod system_v_cxx;
pub mod system_v_iostream;
pub mod system_v_libc;
pub mod system_v_runtime;
pub mod windows_msvc_locale;
pub mod windows_msvc_streams;
pub mod windows_services;
