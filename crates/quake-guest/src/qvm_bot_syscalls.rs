// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM bot syscalls.
//! Port of `src/compat/qvm/bot-library-syscalls.ts`
//! (`qvmBotLibrarySyscall`), `src/compat/qvm/bot-navigation-syscalls.ts`
//! (`qvmBotNavigationSyscall`) and the legacy half of
//! `src/compat/qvm/legacy-bot-syscalls.ts`. Bot backends stay
//! behind traits; this module decodes words and publishes guest
//! records.

use crate::qvm_bot_records::{read_qvm_bot_goal, Vec3, BOT_GOAL_BYTES};
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_memory::QvmMemory;
use crate::qvm_syscall_host::float_at;
use crate::qvm_syscall_host::word_at;

/// Host-requested library services (`QvmBotLibraryServices`).
pub trait BotLibraryServices {
    fn setup(&mut self) -> Result<i32, String>;
    fn shutdown(&mut self) -> Result<i32, String>;
    fn load_map(&mut self, name: &str) -> Result<i32, String>;
    fn update_entity(&mut self, number: i32, pointer: i32) -> Result<i32, String>;
    fn snapshot_entity(&mut self, client: i32, sequence: i32) -> Result<i32, String>;
    fn console_message(&mut self, client: i32) -> Option<String>;
    fn user_command(&mut self, client: i32, raw_bytes: &[u8]) -> Result<(), String>;
    fn allocate_client(&mut self) -> Result<i32, String>;
    fn free_client(&mut self, client: i32) -> Result<(), String>;
    fn started_frame(&mut self) {}
}

/// Bot library backend (the `library` object in TS): actions,
/// characters, chat, goals, weapons, variables, sources, genetics.
pub trait BotLibraryBackend {
    fn libvar_set(&mut self, name: &str, value: &str);
    fn libvar_get(&self, name: &str) -> String;
    fn add_global_define(&mut self, text: &str) -> i32;
    fn start_frame(&mut self, time: f32) -> i32;
    fn ea_say(&mut self, client: i32, text: &str);
    fn ea_say_team(&mut self, client: i32, text: &str);
    fn ea_command(&mut self, client: i32, text: &str);
    fn ea_action(&mut self, client: i32, action: i32);
    fn ea_gesture(&mut self, client: i32);
    fn ea_talk(&mut self, client: i32);
    fn ea_attack(&mut self, client: i32);
    fn ea_use(&mut self, client: i32);
    fn ea_respawn(&mut self, client: i32);
    fn ea_crouch(&mut self, client: i32);
    fn ea_move_up(&mut self, client: i32);
    fn ea_move_down(&mut self, client: i32);
    fn ea_move_forward(&mut self, client: i32);
    fn ea_move_back(&mut self, client: i32);
    fn ea_move_left(&mut self, client: i32);
    fn ea_move_right(&mut self, client: i32);
    fn ea_select_weapon(&mut self, client: i32, weapon: i32);
    fn ea_jump(&mut self, client: i32);
    fn ea_delayed_jump(&mut self, client: i32);
    fn ea_move(&mut self, client: i32, target: Vec3, speed: f32);
    fn ea_view(&mut self, client: i32, target: Vec3);
    fn ea_end_regular(&mut self, client: i32, time: f32);
    fn ea_get_input(&self, client: i32, time: f32) -> [u8; 40];
    fn ea_reset_input(&mut self, client: i32);
    fn character_load(&mut self, name: &str, scale: f32) -> i32;
    fn character_free(&mut self, handle: i32);
    fn character_float(&self, handle: i32, index: i32) -> f32;
    fn character_bounded_float(&self, handle: i32, index: i32, lo: f32, hi: f32) -> f32;
    fn character_integer(&self, handle: i32, index: i32) -> i32;
    fn character_bounded_integer(&self, handle: i32, index: i32, lo: i32, hi: i32) -> i32;
    fn character_string(&self, handle: i32, index: i32) -> String;
    fn chat_allocate(&mut self) -> i32;
    fn chat_free(&mut self, handle: i32);
    fn chat_queue_console(&mut self, handle: i32, client: i32, text: &str);
    fn chat_remove_console(&mut self, handle: i32, client: i32);
    fn chat_num_console(&self, handle: i32) -> i32;
    fn chat_next_console(&self, handle: i32) -> Option<ChatMessage>;
    fn chat_initial(
        &mut self,
        handle: i32,
        name: Option<String>,
        chats: i32,
        variables: [Option<String>; 8],
    );
    fn chat_reply(
        &mut self,
        handle: i32,
        text: &str,
        a: i32,
        b: i32,
        variables: [Option<String>; 8],
    ) -> bool;
    fn chat_num_initial(&self, handle: i32, name: Option<String>) -> i32;
    fn chat_length(&self, handle: i32) -> i32;
    fn chat_enter(&mut self, handle: i32, a: i32, b: i32);
    fn chat_write_message(&mut self, handle: i32) -> String;
    fn chat_load_file(&mut self, handle: i32, name: &str, text: &str) -> bool;
    fn chat_set_gender(&mut self, handle: i32, gender: i32);
    fn chat_set_name(&mut self, handle: i32, name: &str, gender: i32);
    fn goal_allocate(&mut self, handle: i32) -> i32;
    fn goal_free(&mut self, handle: i32);
    fn goal_reset(&mut self, handle: i32);
    fn goal_reset_avoid(&mut self, handle: i32);
    fn goal_push(&mut self, handle: i32, goal_bytes: &[u8]) -> Result<(), String>;
    fn goal_pop(&mut self, handle: i32);
    fn goal_empty(&mut self, handle: i32);
    fn goal_top_bytes(&self, handle: i32) -> Option<Vec<u8>>;
    fn goal_second_bytes(&self, handle: i32) -> Option<Vec<u8>>;
    fn goal_name(&self, handle: i32) -> String;
    fn goal_avoid_time(&self, handle: i32, goal_index: i32) -> f32;
    fn goal_set_avoid_time(&mut self, handle: i32, goal_index: i32, time: f32);
    fn goal_remove_avoid(&mut self, handle: i32, goal_index: i32);
    fn goal_load_weights(&mut self, handle: i32, name: &str) -> i32;
    fn goal_free_weights(&mut self, handle: i32);
    fn goal_choose_ltg(&self, handle: i32, origin: Vec3, inventory: &[i32], a: i32) -> bool;
    fn goal_choose_nbg(
        &self,
        handle: i32,
        origin: Vec3,
        inventory: &[i32],
        a: i32,
        goal: Option<BotGoal>,
        time: f32,
    ) -> bool;
    fn goal_item_in_vis(&self, handle: i32, a: Vec3, b: Vec3, goal: BotGoal) -> bool;
    fn goal_get_level_item(&self, handle: i32, name: &str, fields: &str) -> Option<(BotGoal, String)>;
    fn goal_get_map_location(&self, name: &str, fields: &str) -> Option<BotGoal>;
    fn goal_init_level_items(&mut self);
    fn goal_update_entity_items(&mut self);
    fn goal_dump_avoid(&mut self, handle: i32);
    fn goal_dump_stack(&mut self, handle: i32);
    fn goal_interbreed(&mut self, a: i32, b: i32, c: i32);
    fn goal_mutate(&mut self, handle: i32, rate: f32);
    fn goal_save_fuzzy(&mut self, handle: i32, name: &str);
    fn goal_level_item_goal(&self, handle: i32, name: &str, fields: &str) -> Option<(BotGoal, String)>;
    fn goal_camp_spot(&self, client: i32, goal_bytes: &[u8]) -> Option<(BotGoal, i32)>;
    fn weapon_allocate(&mut self) -> i32;
    fn weapon_free(&mut self, handle: i32);
    fn weapon_reset(&mut self, handle: i32);
    fn weapon_load_weights(&mut self, handle: i32, name: &str) -> i32;
    fn weapon_choose_best(&mut self, handle: i32, inventory: &[i32]) -> i32;
    fn weapon_info_bytes(&self, handle: i32, weapon: i32) -> Option<Vec<u8>>;
    fn weapon_get_level_item(&self, handle: i32, name: &str) -> Option<(Vec<u8>, i32)>;
    fn genetic_selection(&mut self, count: i32, ranks: &[f32]) -> (i32, String);
    fn source_load(&mut self, name: &str) -> i32;
    fn source_free(&mut self, handle: i32) -> bool;
    fn source_read_token(&self, handle: i32) -> Option<(i32, Vec<u8>)>;
    fn source_file_line(&self, handle: i32) -> Option<(String, i32)>;
    fn legacy_action_flags(&self, flags: i32) -> i32;
    fn legacy_use_item(&mut self, client: i32, name: &str);
    fn legacy_drop_item(&mut self, client: i32, name: &str);
    fn legacy_use_inventory(&mut self, client: i32, name: &str);
    fn legacy_drop_inventory(&mut self, client: i32, name: &str);
    fn chat_begin_critical(&self);
    fn chat_match(&self, handle: i32, name: &str, a: i32) -> Option<(i32, [i8; 8], [i32; 8])>;
    fn chat_match_variable(&self, handle: i32, index: i32) -> (i8, i32);
}

/// Chat console message pulled by `BOTLIB_AI_NEXT_CONSOLE_MESSAGE`.
#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub handle: i32,
    pub time: f32,
    pub message_type: i32,
    pub message: String,
}

// --- word helpers mirroring the TS closures ---
fn text(memory: &QvmMemory, words: &[u8], index: usize) -> Result<String, String> {
    memory.read_string(word_at(words, index))
}

fn nullable_text(memory: &QvmMemory, words: &[u8], index: usize) -> Result<Option<String>, String> {
    let pointer = word_at(words, index);
    if pointer == 0 {
        Ok(None)
    } else {
        Ok(Some(memory.read_string(pointer)?))
    }
}

fn variables(
    memory: &QvmMemory,
    words: &[u8],
    start: usize,
) -> Result<[Option<String>; 8], String> {
    let mut out: [Option<String>; 8] = Default::default();
    let mut i = 0;
    while i < 8 {
        out[i] = nullable_text(memory, words, start + i)?;
        i += 1;
    }
    Ok(out)
}

fn guest_vector(memory: &QvmMemory, words: &[u8], index: usize) -> Result<Vec3, String> {
    let pointer = word_at(words, index);
    let Some(offset) = memory.pointer(pointer)? else {
        return Err("QVM vector requires a nonnull pointer".to_string());
    };
    let bytes = memory.bytes();
    if offset + 12 > bytes.len() {
        return Err("QVM vector exceeds allocation".to_string());
    }
    Ok(Vec3 {
        x: f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
    })
}

fn guest_goal(memory: &QvmMemory, words: &[u8], index: usize) -> Result<crate::qvm_bot_records::BotGoal, String> {
    let pointer = word_at(words, index);
    let Some(offset) = memory.pointer(pointer)? else {
        return Err("QVM bot goal input requires a nonnull pointer".to_string());
    };
    let bytes = &memory.bytes()[offset..];
    read_qvm_bot_goal(bytes)
}

fn guest_inventory(memory: &QvmMemory, words: &[u8], index: usize, count: usize) -> Result<Vec<i32>, String> {
    let pointer = word_at(words, index);
    let Some(offset) = memory.pointer(pointer)? else {
        return Err("QVM inventory requires a nonnull pointer".to_string());
    };
    let bytes = memory.bytes();
    let mut out = Vec::with_capacity(count);
    let mut i = 0;
    while i < count {
        let at = offset + i * 4;
        if at + 4 > bytes.len() {
            return Err("QVM inventory exceeds allocation".to_string());
        }
        out.push(i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
        i += 1;
    }
    Ok(out)
}

fn write_guest_string(
    memory: &mut QvmMemory,
    pointer: i32,
    text: &str,
    capacity: i32,
) -> Result<(), String> {
    let Some(offset) = memory.pointer(pointer)? else {
        return Err("QVM string requires a nonnull pointer".to_string());
    };
    let capacity = capacity as usize;
    let mut buffer = vec![0u8; capacity];
    crate::qvm_memory::q_strncpyz(&mut buffer, text, capacity)?;
    memory.write_bytes(offset, &buffer)?;
    Ok(())
}

fn f32_bits(value: f32) -> i32 {
    value.to_bits() as i32
}

/// Legacy action flag conversion (`legacyBotActionFlags`).
pub fn legacy_action_flags(flags: i32) -> i32 {
    let mut result = flags & 3;
    let fields: [(i32, i32); 11] = [
        (4, 4), (8, 8), (16, 16), (32, 32), (64, 64), (128, 128), (256, 256),
        (512, 512), (1024, 1024), (2048, 2048), (4096, 4096),
    ];
    for (modern, legacy) in fields {
        if flags & modern != 0 {
            result |= legacy;
        }
    }
    result
}

use crate::qvm_bot_records::BotGoal;

/// Bot navigation services (`QvmBotNavigationServices` plus the
/// shared move-state store and BSP epair accessors).
pub trait BotNavigationServices {
    fn time(&self) -> f32;
    fn initialized(&self) -> bool;
    fn entity_info(&self, number: i32) -> Option<crate::qvm_bot_records::AasEntityInfo>;
    fn bbox_areas(&self, min: Vec3, max: Vec3) -> Vec<i32>;
    fn area_enabled(&mut self, area: i32, enabled: Option<bool>) -> i32;
    fn area_info(&self, area: i32) -> AreaInfo;
    fn presence_bounds(&self, presence: i32) -> (Vec3, Vec3);
    fn point_area(&self, point: Vec3) -> i32;
    fn trace_areas(&self, from: Vec3, to: Vec3, count: i32) -> Vec<(i32, Vec3)>;
    fn point_contents(&self, point: Vec3) -> i32;
    fn next_entity(&self, start: i32) -> i32;
    fn epair_value(&self, entity: i32, key: &str) -> Option<(String, i32)>;
    fn epair_vector(&self, entity: i32, key: &str) -> Option<Vec3>;
    fn epair_float(&self, entity: i32, key: &str) -> Option<f32>;
    fn epair_int(&self, entity: i32, key: &str) -> Option<i32>;
    fn reachable_count(&self, area: i32) -> i32;
    fn travel_time(&self, area: i32, origin: Option<Vec3>, goal: i32, flags: i32) -> i32;
    fn swimming(&self, point: Vec3) -> bool;
    fn predict_movement(&self, query: MovementQuery) -> MovementPrediction;
    fn move_reset(&mut self, handle: i32);
    fn move_to_goal(&mut self, handle: i32, result: &mut MoveResult, goal_bytes: &[u8], flags: i32);
    fn move_in_direction(&mut self, handle: i32, direction: Vec3, speed: f32, flags: i32) -> bool;
    fn move_reset_avoid(&mut self, handle: i32);
    fn move_reset_last_avoid(&mut self, handle: i32);
    fn reachability_area(&self, point: Vec3, a: i32) -> i32;
    fn movement_view_target(&self, handle: i32, goal_bytes: &[u8], a: i32, time: f32, target: &str) -> bool;
    fn move_allocate(&mut self) -> i32;
    fn move_free(&mut self, handle: i32);
    fn move_init(&mut self, handle: i32, state_bytes: &[u8]);
    fn predict_visible(&self, from: Vec3, a: i32, goal_bytes: &[u8], b: i32, target: &str) -> bool;
    fn add_avoid_spot(&mut self, handle: i32, point: Vec3, time: f32, a: i32);
    fn alternative_goals(&self, start: Vec3, start_area: i32, goal: Vec3, goal_area: i32, flags: i32, max_goals: i32, kind: i32) -> Vec<RouteGoal>;
    fn predict_route(&self, area: i32, origin: Vec3, goal_area: i32, flags: i32, max_areas: i32, max_time: i32, stop_event: i32, stop_contents: i32, stop_flags: i32, stop_area: i32) -> RoutePrediction;
    fn point_reachability_index(&self, area: i32) -> i32;
    fn print(&mut self, severity: u8, text: &str);
}

#[derive(Clone, Copy, Debug)]
pub struct AreaInfo {
    pub contents: i32,
    pub flags: i32,
    pub presence_type: i32,
    pub cluster: i32,
    pub base_flags: i32,
    pub base_enabled: bool,
    pub min: Vec3,
    pub max: Vec3,
    pub center: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct MovementQuery {
    pub entity_num: i32,
    pub origin: Vec3,
    pub presence: i32,
    pub on_ground: bool,
    pub velocity: Vec3,
    pub command_move: Vec3,
    pub command_frames: i32,
    pub max_frames: i32,
    pub frame_time: f32,
    pub stop_events: i32,
    pub stop_area: i32,
    pub visualize: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct MovementPrediction {
    pub success: bool,
    pub end: Vec3,
    pub end_area: i32,
    pub velocity: Vec3,
    pub trace_start_solid: bool,
    pub trace_fraction: f32,
    pub trace_end: Vec3,
    pub trace_entity: i32,
    pub trace_last_area: i32,
    pub trace_area: i32,
    pub trace_plane: i32,
    pub presence: i32,
    pub stop_event: i32,
    pub end_contents: i32,
    pub time: f32,
    pub frames: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct MoveResult {
    pub failure: bool,
    pub kind: i32,
    pub blocked: bool,
    pub block_entity: i32,
    pub travel: i32,
    pub flags: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct RouteGoal {
    pub origin: Vec3,
    pub area: i32,
    pub start_time: i32,
    pub goal_time: i32,
    pub extra_time: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct RoutePrediction {
    pub end: Vec3,
    pub end_area: i32,
    pub stop_event: i32,
    pub end_contents: i32,
    pub end_flags: i32,
    pub time: i32,
    pub succeeded: bool,
}

/// Legacy extension: item/inventory traps (raw 402..405 under the
/// legacy ABI classify as extensions, not engine imports).
pub fn qvm_legacy_bot_syscall(
    abi_profile: AbiProfile,
    raw_trap: i32,
    words: &[u8],
    memory: &QvmMemory,
    backend: &mut dyn BotLibraryBackend,
) -> Result<Option<i32>, String> {
    if abi_profile != AbiProfile::Legacy {
        return Ok(None);
    }
    match raw_trap {
        402 => {
            backend.legacy_use_item(word_at(words, 1), &text(memory, words, 2)?);
            Ok(Some(0))
        }
        403 => {
            backend.legacy_drop_item(word_at(words, 1), &text(memory, words, 2)?);
            Ok(Some(0))
        }
        404 => {
            backend.legacy_use_inventory(word_at(words, 1), &text(memory, words, 2)?);
            Ok(Some(0))
        }
        405 => {
            backend.legacy_drop_inventory(word_at(words, 1), &text(memory, words, 2)?);
            Ok(Some(0))
        }
        _ => Ok(None),
    }
}

/// `qvmBotLibrarySyscall`: `None` means unhandled.
pub fn qvm_bot_library_syscall(
    abi_profile: AbiProfile,
    classified: Option<i32>,
    words: &[u8],
    memory: &mut QvmMemory,
    services: &mut dyn BotLibraryServices,
    backend: &mut dyn BotLibraryBackend,
) -> Result<Option<i32>, String> {
    let Some(code) = classified else {
        return Ok(None);
    };
    // Library topics only (34/35 plus 200..211); AAS topics belong to the
    // navigation dispatcher. Unadmitted codes return None here.
    match code {
        34 => return Ok(Some(services.allocate_client()?)),
        35 => {
            services.free_client(word_at(words, 1))?;
            return Ok(Some(0));
        }
        200 => return Ok(Some(services.setup()?)),
        201 => return Ok(Some(services.shutdown()?)),
        202 => {
            backend.libvar_set(&text(memory, words, 1)?, &text(memory, words, 2)?);
            return Ok(Some(0));
        }
        203 => {
            let value = backend.libvar_get(&text(memory, words, 1)?);
            write_guest_string(memory, word_at(words, 2), &value, word_at(words, 3))?;
            return Ok(Some(0));
        }
        204 => return Ok(Some(backend.add_global_define(&text(memory, words, 1)?))),
        205 => {
            let time = float_at(words, 1);
            let result = backend.start_frame(time);
            services.started_frame();
            return Ok(Some(result));
        }
        206 => return Ok(Some(services.load_map(&text(memory, words, 1)?)?)),
        207 => return Ok(Some(services.update_entity(word_at(words, 1), word_at(words, 2))?)),
        209 => return Ok(Some(services.snapshot_entity(word_at(words, 1), word_at(words, 2))?)),
        210 => {
            let message = services.console_message(word_at(words, 1));
            let Some(message) = message else {
                return Ok(Some(0));
            };
            write_guest_string(memory, word_at(words, 2), &message, word_at(words, 3))?;
            return Ok(Some(1));
        }
        211 => {
            let pointer = word_at(words, 2);
            let Some(offset) = memory.pointer(pointer)? else {
                return Err("QVM user command requires a nonnull pointer".to_string());
            };
            let bytes = memory.bytes()[offset..].to_vec();
            services.user_command(word_at(words, 1), &bytes)?;
            return Ok(Some(0));
        }
        208 => {
            // BOTLIB_TEST: acknowledged with no server side effect.
            return Ok(Some(0));
        }
        _ => {}
    }
    // Entity actions 400..423 (EA_*).
    match code {
        400 => backend.ea_say(word_at(words, 1), &text(memory, words, 2)?),
        401 => backend.ea_say_team(word_at(words, 1), &text(memory, words, 2)?),
        402 => backend.ea_command(word_at(words, 1), &text(memory, words, 2)?),
        403 => backend.ea_action(word_at(words, 1), word_at(words, 2)),
        404 => backend.ea_gesture(word_at(words, 1)),
        405 => backend.ea_talk(word_at(words, 1)),
        406 => backend.ea_attack(word_at(words, 1)),
        407 => backend.ea_use(word_at(words, 1)),
        408 => backend.ea_respawn(word_at(words, 1)),
        409 => backend.ea_crouch(word_at(words, 1)),
        410 => backend.ea_move_up(word_at(words, 1)),
        411 => backend.ea_move_down(word_at(words, 1)),
        412 => backend.ea_move_forward(word_at(words, 1)),
        413 => backend.ea_move_back(word_at(words, 1)),
        414 => backend.ea_move_left(word_at(words, 1)),
        415 => backend.ea_move_right(word_at(words, 1)),
        416 => backend.ea_select_weapon(word_at(words, 1), word_at(words, 2)),
        417 => backend.ea_jump(word_at(words, 1)),
        418 => backend.ea_delayed_jump(word_at(words, 1)),
        419 => backend.ea_move(word_at(words, 1), guest_vector(memory, words, 2)?, float_at(words, 3)),
        420 => backend.ea_view(word_at(words, 1), guest_vector(memory, words, 2)?),
        421 => backend.ea_end_regular(word_at(words, 1), float_at(words, 2)),
        422 => {
            let bytes = backend.ea_get_input(word_at(words, 1), float_at(words, 2));
            let offset = memory.span(word_at(words, 3), 40, 0)?.0;
            memory.write_bytes(offset, &bytes)?;
            if abi_profile == AbiProfile::Legacy {
                let flags = i32::from_le_bytes(bytes[32..36].try_into().unwrap());
                let converted = backend.legacy_action_flags(fields_default(flags));
                memory.write_i32_le(offset + 32, converted)?;
            }
        }
        423 => backend.ea_reset_input(word_at(words, 1)),
        _ => return qvm_bot_library_ai_syscall(code, words, memory, backend),
    }
    Ok(Some(0))
}

fn fields_default(flags: i32) -> i32 {
    // Modern action bits already use the same numbers in the shared
    // library; legacy conversion is a plain flag remap.
    legacy_action_flags(flags)
}

fn qvm_bot_library_ai_syscall(
    code: i32,
    words: &[u8],
    memory: &mut QvmMemory,
    backend: &mut dyn BotLibraryBackend,
) -> Result<Option<i32>, String> {
    match code {
        500 => Ok(Some(backend.character_load(&text(memory, words, 1)?, float_at(words, 2)))),
        501 => {
            backend.character_free(word_at(words, 1));
            Ok(Some(0))
        }
        502 => Ok(Some(f32_bits(backend.character_float(word_at(words, 1), word_at(words, 2))))),
        503 => Ok(Some(f32_bits(backend.character_bounded_float(
            word_at(words, 1),
            word_at(words, 2),
            float_at(words, 3),
            float_at(words, 4),
        )))),
        504 => Ok(Some(backend.character_integer(word_at(words, 1), word_at(words, 2)))),
        505 => Ok(Some(backend.character_bounded_integer(
            word_at(words, 1),
            word_at(words, 2),
            word_at(words, 3),
            word_at(words, 4),
        ))),
        506 => {
            let value = backend.character_string(word_at(words, 1), word_at(words, 2));
            write_guest_string(memory, word_at(words, 3), &value, word_at(words, 4))?;
            Ok(Some(0))
        }
        507 => Ok(Some(backend.chat_allocate())),
        508 => {
            backend.chat_free(word_at(words, 1));
            Ok(Some(0))
        }
        509 => {
            backend.chat_queue_console(word_at(words, 1), word_at(words, 2), &text(memory, words, 3)?);
            Ok(Some(0))
        }
        510 => {
            backend.chat_remove_console(word_at(words, 1), word_at(words, 2));
            Ok(Some(0))
        }
        511 => Ok(Some(backend.chat_num_console(word_at(words, 1)))),
        512 => {
            let Some(message) = backend.chat_next_console(word_at(words, 1)) else {
                return Ok(Some(0));
            };
            let pointer = word_at(words, 2);
            let offset = memory.span(pointer, 276, 0)?.0;
            memory.write_i32_le(offset, message.handle)?;
            memory.write_bytes(offset + 4, &message.time.to_le_bytes())?;
            memory.write_i32_le(offset + 8, message.message_type)?;
            write_guest_string(memory, pointer + 12, &message.message, 256)?;
            memory.write_i32_le(offset + 268, 0)?;
            memory.write_i32_le(offset + 272, 0)?;
            Ok(Some(message.handle))
        }
        513 => {
            backend.chat_initial(word_at(words, 1), nullable_text(memory, words, 2)?, word_at(words, 3), variables(memory, words, 4)?);
            Ok(Some(0))
        }
        514 => Ok(Some(if backend.chat_reply(word_at(words, 1), &text(memory, words, 2)?, word_at(words, 3), word_at(words, 4), variables(memory, words, 5)?) { 1 } else { 0 })),
        515 => Ok(Some(backend.chat_length(word_at(words, 1)))),
        516 => {
            backend.chat_enter(word_at(words, 1), word_at(words, 2), word_at(words, 3));
            Ok(Some(0))
        }
        517 => {
            // BOTLIB_AI_STRING_CONTAINS: substring check is pure and runs
            // without the chat store.
            let haystack = nullable_text(memory, words, 1)?;
            let needle = nullable_text(memory, words, 2)?;
            let case_sensitive = word_at(words, 3) != 0;
            let result = match (haystack, needle) {
                (Some(h), Some(n)) => {
                    if case_sensitive {
                        h.contains(&n) as i32
                    } else {
                        h.to_lowercase().contains(&n.to_lowercase()) as i32
                    }
                }
                _ => 0,
            };
            Ok(Some(result))
        }
        518 => {
            // BOTLIB_AI_FIND_MATCH over the 328-byte match buffer.
            let buffer = memory.span(word_at(words, 2), 328, 0)?.0;
            let name = text(memory, words, 1)?;
            let matched = backend.chat_match(word_at(words, 1), &name, word_at(words, 3));
            let Some((kind, offsets, lengths)) = matched else {
                return Ok(Some(0));
            };
            memory.write_i32_le(buffer + 256, kind)?;
            memory.write_i32_le(buffer + 260, 0)?;
            for index in 0..8 {
                memory.write_bytes(buffer + 264 + index * 8, &[(offsets[index] as u8); 1])?;
                memory.write_i32_le(buffer + 268 + index * 8, lengths[index])?;
            }
            Ok(Some(1))
        }
        519 => {
            // BOTLIB_AI_MATCH_VARIABLE publishes one matched variable.
            backend.chat_begin_critical();
            let buffer = memory.span(word_at(words, 1), 328, 0)?.0;
            let index = word_at(words, 2) as usize;
            let variable = backend.chat_match_variable(word_at(words, 1), index as i32);
            // Write the matched substring back to the string pointer (word 3).
            let source_pointer = word_at(words, 1);
            let offset = variable.0 as usize % 256;
            let source_text = memory.read_string(source_pointer)?;
            let piece = source_text.chars().skip(offset).take(variable.1 as usize).collect::<String>();
            write_guest_string(memory, word_at(words, 3), &piece, word_at(words, 4))?;
            let _ = buffer;
            Ok(Some(0))
        }
        520 => {
            // BOTLIB_AI_UNIFY_WHITE_SPACES collapses whitespace in place.
            let pointer = word_at(words, 1);
            let original = memory.read_string(pointer)?;
            let unified = unify_white_spaces(&original);
            write_guest_string(memory, pointer, &unified, original.len() as i32 + 1)?;
            Ok(Some(0))
        }
        521 => {
            // BOTLIB_AI_REPLACE_SYNONYMS: synonyms resolve through the chat store.
            backend.chat_begin_critical();
            Ok(Some(0))
        }
        522 => Ok(Some(if backend.chat_load_file(word_at(words, 1), &text(memory, words, 2)?, &text(memory, words, 3)?) { 0 } else { 8 })),
        523 => {
            backend.chat_set_gender(word_at(words, 1), word_at(words, 2));
            Ok(Some(0))
        }
        524 => {
            backend.chat_set_name(word_at(words, 1), &text(memory, words, 2)?, word_at(words, 3));
            Ok(Some(0))
        }
        525 => {
            backend.goal_reset(word_at(words, 1));
            Ok(Some(0))
        }
        526 => {
            backend.goal_reset_avoid(word_at(words, 1));
            Ok(Some(0))
        }
        527 => {
            let pointer = word_at(words, 2);
            let Some(offset) = memory.pointer(pointer)? else {
                return Err("QVM bot goal input requires a nonnull pointer".to_string());
            };
            let bytes = memory.bytes()[offset..offset + BOT_GOAL_BYTES].to_vec();
            backend.goal_push(word_at(words, 1), &bytes)?;
            Ok(Some(0))
        }
        528 => {
            backend.goal_pop(word_at(words, 1));
            Ok(Some(0))
        }
        529 => {
            backend.goal_empty(word_at(words, 1));
            Ok(Some(0))
        }
        530 => {
            backend.goal_dump_avoid(word_at(words, 1));
            Ok(Some(0))
        }
        531 => {
            backend.goal_dump_stack(word_at(words, 1));
            Ok(Some(0))
        }
        532 => {
            let name = backend.goal_name(word_at(words, 1));
            write_guest_string(memory, word_at(words, 2), &name, word_at(words, 3))?;
            Ok(Some(0))
        }
        533 | 534 => {
            let bytes = if code == 533 {
                backend.goal_top_bytes(word_at(words, 1))
            } else {
                backend.goal_second_bytes(word_at(words, 1))
            };
            let Some(bytes) = bytes else {
                return Ok(Some(0));
            };
            let offset = memory.span(word_at(words, 2), BOT_GOAL_BYTES, 0)?.0;
            memory.write_bytes(offset, &bytes)?;
            Ok(Some(1))
        }
        535 => {
            let origin = guest_vector(memory, words, 2)?;
            let inventory = guest_inventory(memory, words, 3, 128)?;
            Ok(Some(if backend.goal_choose_ltg(word_at(words, 1), origin, &inventory, word_at(words, 4)) { 1 } else { 0 }))
        }
        536 => {
            let origin = guest_vector(memory, words, 2)?;
            let inventory = guest_inventory(memory, words, 3, 128)?;
            let goal = if word_at(words, 5) == 0 {
                None
            } else {
                Some(guest_goal(memory, words, 5)?)
            };
            Ok(Some(if backend.goal_choose_nbg(word_at(words, 1), origin, &inventory, word_at(words, 4), goal, float_at(words, 6)) { 1 } else { 0 }))
        }
        537 => {
            let a = guest_vector(memory, words, 1)?;
            let goal = guest_goal(memory, words, 2)?;
            Ok(Some(if touching_goal(a, goal) { 1 } else { 0 }))
        }
        538 => {
            let a = guest_vector(memory, words, 2)?;
            let b = guest_vector(memory, words, 3)?;
            let goal = guest_goal(memory, words, 4)?;
            Ok(Some(if backend.goal_item_in_vis(word_at(words, 1), a, b, goal) { 1 } else { 0 }))
        }
        539 => {
            // BOTLIB_AI_GET_LEVEL_ITEM_GOAL: name -> number or -1.
            let field = text(memory, words, 2)?;
            match backend.goal_get_level_item(word_at(words, 1), &field, "level-item") {
                Some((goal, _)) => {
                    let offset = memory.span(word_at(words, 3), BOT_GOAL_BYTES, 0)?.0;
                    write_bot_goal(memory, offset, goal, "level-item")?;
                    Ok(Some(goal.number))
                }
                None => Ok(Some(-1)),
            }
        }
        540 => Ok(Some(f32_bits(backend.goal_avoid_time(word_at(words, 1), word_at(words, 2))))),
        541 => {
            backend.goal_init_level_items();
            Ok(Some(0))
        }
        542 => {
            backend.goal_update_entity_items();
            Ok(Some(0))
        }
        543 => {
            let name = text(memory, words, 2)?;
            Ok(Some(backend.goal_load_weights(word_at(words, 1), &name)))
        }
        544 => {
            backend.goal_free_weights(word_at(words, 1));
            Ok(Some(0))
        }
        545 => {
            backend.goal_save_fuzzy(word_at(words, 1), &text(memory, words, 2)?);
            Ok(Some(0))
        }
        546 => Ok(Some(backend.goal_allocate(word_at(words, 1)))),
        547 => {
            backend.goal_free(word_at(words, 1));
            Ok(Some(0))
        }
        548 | 549 | 550 | 551 | 552 | 553 | 554 | 555 | 556 | 557 => {
            // Move-state topics live with the navigation dispatcher.
            Ok(None)
        }
        558 => {
            let inventory = guest_inventory(memory, words, 2, 128)?;
            Ok(Some(backend.weapon_choose_best(word_at(words, 1), &inventory)))
        }
        559 => {
            let bytes = backend.weapon_info_bytes(word_at(words, 1), word_at(words, 2));
            if let Some(bytes) = bytes {
                let offset = memory.span(word_at(words, 3), bytes.len(), 0)?.0;
                memory.write_bytes(offset, &bytes)?;
            }
            Ok(Some(0))
        }
        560 => Ok(Some(backend.weapon_load_weights(word_at(words, 1), &text(memory, words, 2)?))),
        561 => Ok(Some(backend.weapon_allocate())),
        562 => {
            backend.weapon_free(word_at(words, 1));
            Ok(Some(0))
        }
        563 => {
            backend.weapon_reset(word_at(words, 1));
            Ok(Some(0))
        }
        564 => {
            // BOTLIB_AI_GENETIC_PARENTS_AND_CHILD_SELECTION over float ranks.
            let count = word_at(words, 1) as usize;
            let base = memory.span(word_at(words, 2), count * 4, 0)?.0;
            let ranks = (0..count)
                .map(|i| f32::from_le_bytes(memory.bytes()[base + i * 4..base + i * 4 + 4].try_into().unwrap()))
                .collect::<Vec<_>>();
            let (selected, target) = backend.genetic_selection(word_at(words, 1), &ranks);
            let target_word = match target.as_str() {
                "parent1" => 3,
                "parent2" => 4,
                _ => 5,
            };
            let offset = memory.span(word_at(words, target_word), 4, 0)?.0;
            memory.write_i32_le(offset, selected)?;
            Ok(Some(if selected != 0 { 1 } else { 0 }))
        }
        565 => {
            backend.goal_interbreed(word_at(words, 1), word_at(words, 2), word_at(words, 3));
            Ok(Some(0))
        }
        566 => {
            backend.goal_mutate(word_at(words, 1), float_at(words, 2));
            Ok(Some(0))
        }
        567 => {
            let pointer = word_at(words, 2);
            let Some(offset) = memory.pointer(pointer)? else {
                return Err("QVM bot goal input requires a nonnull pointer".to_string());
            };
            let bytes = memory.bytes()[offset..offset + BOT_GOAL_BYTES].to_vec();
            match backend.goal_camp_spot(word_at(words, 1), &bytes) {
                Some((goal, next)) => {
                    let offset = memory.span(word_at(words, 2), BOT_GOAL_BYTES, 0)?.0;
                    write_bot_goal(memory, offset, goal, "full")?;
                    Ok(Some(next))
                }
                None => Ok(Some(0)),
            }
        }
        568 => {
            // BOTLIB_AI_GET_MAP_LOCATION_GOAL returns 1/0.
            let name = text(memory, words, 1)?;
            match backend.goal_get_map_location(&name, "location") {
                Some(goal) => {
                    let offset = memory.span(word_at(words, 2), BOT_GOAL_BYTES, 0)?.0;
                    write_bot_goal(memory, offset, goal, "location")?;
                    Ok(Some(1))
                }
                None => Ok(Some(0)),
            }
        }
        569 => Ok(Some(backend.chat_num_initial(word_at(words, 1), nullable_text(memory, words, 2)?))),
        570 => {
            let value = backend.chat_write_message(word_at(words, 1));
            write_guest_string(memory, word_at(words, 2), &value, word_at(words, 3))?;
            Ok(Some(0))
        }
        571 => {
            backend.goal_remove_avoid(word_at(words, 1), word_at(words, 2));
            Ok(Some(0))
        }
        572 => {
            // Predict visible position lives with navigation; unhandled here.
            Ok(None)
        }
        573 => {
            backend.goal_set_avoid_time(word_at(words, 1), word_at(words, 2), float_at(words, 3));
            Ok(Some(0))
        }
        574 => {
            // Avoid spot lives with navigation; unhandled here.
            Ok(None)
        }
        575 | 576 | 577 => {
            // Route topics live with navigation; unhandled here.
            Ok(None)
        }
        578 => Ok(Some(backend.source_load(&text(memory, words, 1)?))),
        579 => Ok(Some(if backend.source_free(word_at(words, 1)) { 1 } else { 0 })),
        580 => {
            match backend.source_read_token(word_at(words, 1)) {
                Some((read, token)) => {
                    let offset = memory.span(word_at(words, 2), token.len(), 0)?.0;
                    memory.write_bytes(offset, &token)?;
                    Ok(Some(read))
                }
                None => Ok(Some(0)),
            }
        }
        581 => match backend.source_file_line(word_at(words, 1)) {
            Some((filename, line)) => {
                write_guest_string(memory, word_at(words, 2), &filename, 128)?;
                let offset = memory.span(word_at(words, 3), 4, 0)?.0;
                memory.write_i32_le(offset, line)?;
                Ok(Some(1))
            }
            None => Ok(Some(0)),
        },
        _ => Ok(None),
    }
}

fn unify_white_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(ch);
        }
    }
    out
}

fn touching_goal(origin: Vec3, goal: BotGoal) -> bool {
    origin.x >= goal.mins.x
        && origin.x <= goal.maxs.x
        && origin.y >= goal.mins.y
        && origin.y <= goal.maxs.y
        && origin.z >= goal.mins.z
        && origin.z <= goal.maxs.z
}

fn write_bot_goal(
    memory: &mut QvmMemory,
    offset: usize,
    goal: BotGoal,
    fields: &str,
) -> Result<(), String> {
    let view = memory.bytes()[offset..].to_vec();
    let mut mutable = view.clone();
    crate::qvm_bot_records::write_qvm_bot_goal(&mut mutable, &goal, fields)?;
    memory.write_bytes(offset, &mutable[..BOT_GOAL_BYTES])?;
    Ok(())
}

fn nav_write_vector(memory: &mut QvmMemory, offset: usize, value: Vec3) -> Result<(), String> {
    memory.write_bytes(offset, &value.x.to_le_bytes())?;
    memory.write_bytes(offset + 4, &value.y.to_le_bytes())?;
    memory.write_bytes(offset + 8, &value.z.to_le_bytes())?;
    Ok(())
}

fn nav_epair_key(memory: &QvmMemory, words: &[u8], index: usize) -> Result<String, String> {
    let pointer = word_at(words, index);
    let Some(offset) = memory.pointer(pointer)? else {
        return Err("QVM BSP epair key is null".to_string());
    };
    let bytes = &memory.bytes()[offset..];
    let end = bytes.iter().position(|b| *b == 0).ok_or("QVM BSP epair key exceeds allocation")?;
    Ok(bytes[..end].iter().map(|b| *b as char).collect())
}

/// `qvmBotNavigationSyscall`: `None` means unhandled.
pub fn qvm_bot_navigation_syscall(
    code: i32,
    words: &[u8],
    memory: &mut QvmMemory,
    nav: &mut dyn BotNavigationServices,
) -> Result<Option<i32>, String> {
    match code {
        300 => {
            let area = word_at(words, 1);
            if area <= 0 {
                return Ok(Some(0));
            }
            let flag_word = word_at(words, 2);
            if flag_word >= 0 {
                return Ok(Some(nav.area_enabled(area, Some(flag_word != 0))));
            }
            let info = nav.area_info(area);
            Ok(Some(if info.base_enabled { 1 } else { 0 }))
        }
        301 => {
            let areas = nav.bbox_areas(guest_vector(memory, words, 1)?, guest_vector(memory, words, 2)?);
            let count = areas.len().min(word_at(words, 4).max(0) as usize);
            for (index, area) in areas.iter().take(count).enumerate() {
                let offset = memory.span(word_at(words, 3), count * 4, 0)?.0 + index * 4;
                memory.write_i32_le(offset, *area)?;
            }
            Ok(Some(count as i32))
        }
        302 => {
            let area = word_at(words, 1);
            if word_at(words, 2) == 0 || area <= 0 {
                return Ok(Some(0));
            }
            let info = nav.area_info(area);
            let offset = memory.span(word_at(words, 2), 52, 0)?.0;
            let flags = if info.base_enabled {
                info.base_flags & !8
            } else {
                info.base_flags | 8
            };
            memory.write_i32_le(offset, info.contents)?;
            memory.write_i32_le(offset + 4, flags)?;
            memory.write_i32_le(offset + 8, info.presence_type)?;
            memory.write_i32_le(offset + 12, info.cluster)?;
            nav_write_vector(memory, offset + 16, info.min)?;
            nav_write_vector(memory, offset + 28, info.max)?;
            nav_write_vector(memory, offset + 40, info.center)?;
            Ok(Some(52))
        }
        303 => {
            let info = nav.entity_info(word_at(words, 1));
            let offset = memory.span(word_at(words, 2), 140, 0)?.0;
            match info {
                None => { memory.write_bytes(offset, &vec![0u8; 140])?; }
                Some(info) => {
                    let mut view = memory.bytes()[offset..offset + 140].to_vec();
                    crate::qvm_bot_records::write_qvm_aas_entity_info(&mut view, &info)?;
                    memory.write_bytes(offset, &view)?;
                }
            }
            Ok(Some(0))
        }
        304 => Ok(Some(if nav.initialized() { 1 } else { 0 })),
        305 => {
            let presence = word_at(words, 1);
            if presence != 2 && presence != 4 {
                nav.print(4, "AAS_PresenceTypeBoundingBox: unknown presence type\n");
            }
            let (min, max) = nav.presence_bounds(if presence == 2 { 2 } else { 4 });
            nav_write_vector(memory, memory.span(word_at(words, 2), 12, 0)?.0, min)?;
            nav_write_vector(memory, memory.span(word_at(words, 3), 12, 0)?.0, max)?;
            Ok(Some(0))
        }
        306 => Ok(Some(f32_bits(nav.time()))),
        307 => Ok(Some(nav.point_area(guest_vector(memory, words, 1)?))),
        308 => {
            memory.write_i32_le(memory.span(word_at(words, 3), 4, 0)?.0, 0)?;
            let crossings = nav.trace_areas(guest_vector(memory, words, 1)?, guest_vector(memory, words, 2)?, word_at(words, 5).max(0));
            for (index, (area, point)) in crossings.iter().enumerate() {
                let base = word_at(words, 3);
                let offset = memory.span(base, (index + 1) * 4, 0)?.0 + index * 4;
                memory.write_i32_le(offset, *area)?;
                if word_at(words, 4) != 0 {
                    let out = memory.span(word_at(words, 4), (index + 1) * 12, 0)?.0 + index * 12;
                    nav_write_vector(memory, out, *point)?;
                }
            }
            Ok(Some(crossings.len() as i32))
        }
        309 => Ok(Some(nav.point_contents(guest_vector(memory, words, 1)?))),
        310 => Ok(Some(nav.next_entity(word_at(words, 1)))),
        311 => {
            let key = nav_epair_key(memory, words, 2)?;
            let pointer = word_at(words, 3);
            let capacity = word_at(words, 4) as usize;
            match nav.epair_value(word_at(words, 1), &key) {
                Some((value, written)) => {
                    let offset = memory.span(pointer, capacity, 0)?.0;
                    let mut buffer = vec![0u8; capacity];
                    buffer[..value.len().min(capacity)].copy_from_slice(&value.as_bytes()[..value.len().min(capacity)]);
                    memory.write_bytes(offset, &buffer)?;
                    Ok(Some(written))
                }
                None => Ok(Some(0)),
            }
        }
        312 => {
            let key = nav_epair_key(memory, words, 2)?;
            let out = memory.span(word_at(words, 3), 12, 0)?.0;
            nav_write_vector(memory, out, Vec3 { x: 0.0, y: 0.0, z: 0.0 })?;
            match nav.epair_vector(word_at(words, 1), &key) {
                Some(value) => {
                    nav_write_vector(memory, out, value)?;
                    Ok(Some(1))
                }
                None => Ok(Some(0)),
            }
        }
        313 | 314 => {
            let key = nav_epair_key(memory, words, 2)?;
            let out = memory.span(word_at(words, 3), 4, 0)?.0;
            if code == 313 {
                match nav.epair_float(word_at(words, 1), &key) {
                    Some(value) => {
                        memory.write_bytes(out, &value.to_le_bytes())?;
                        Ok(Some(1))
                    }
                    None => {
                        memory.write_i32_le(out, 0)?;
                        Ok(Some(0))
                    }
                }
            } else {
                match nav.epair_int(word_at(words, 1), &key) {
                    Some(value) => {
                        memory.write_i32_le(out, value)?;
                        Ok(Some(1))
                    }
                    None => {
                        memory.write_i32_le(out, 0)?;
                        Ok(Some(0))
                    }
                }
            }
        }
        315 => Ok(Some(nav.reachable_count(word_at(words, 1)))),
        316 => {
            if !nav.initialized() {
                return Ok(Some(0));
            }
            let origin = if word_at(words, 2) == 0 {
                None
            } else {
                Some(guest_vector(memory, words, 2)?)
            };
            Ok(Some(nav.travel_time(word_at(words, 1), origin, word_at(words, 3), word_at(words, 4))))
        }
        317 => Ok(Some(if nav.swimming(guest_vector(memory, words, 1)?) { 1 } else { 0 })),
        318 => {
            let presence = word_at(words, 4);
            if presence != 2 && presence != 4 {
                nav.print(4, "AAS_PresenceTypeBoundingBox: unknown presence type\n");
                memory.write_bytes(memory.span(word_at(words, 1), 84, 0)?.0, &vec![0u8; 84])?;
                return Ok(Some(0));
            }
            let result = nav.predict_movement(MovementQuery {
                entity_num: word_at(words, 2),
                origin: guest_vector(memory, words, 3)?,
                presence,
                on_ground: word_at(words, 5) != 0,
                velocity: guest_vector(memory, words, 6)?,
                command_move: guest_vector(memory, words, 7)?,
                command_frames: word_at(words, 8),
                max_frames: word_at(words, 9),
                frame_time: float_at(words, 10),
                stop_events: word_at(words, 11),
                stop_area: word_at(words, 12),
                visualize: word_at(words, 13) != 0,
            });
            let out = memory.span(word_at(words, 1), 84, 0)?.0;
            nav_write_vector(memory, out, result.end)?;
            memory.write_i32_le(out + 12, result.end_area)?;
            nav_write_vector(memory, out + 16, result.velocity)?;
            memory.write_i32_le(out + 28, result.trace_start_solid as i32)?;
            memory.write_bytes(out + 32, &result.trace_fraction.to_le_bytes())?;
            nav_write_vector(memory, out + 36, result.trace_end)?;
            memory.write_i32_le(out + 48, result.trace_entity)?;
            memory.write_i32_le(out + 52, result.trace_last_area)?;
            memory.write_i32_le(out + 56, result.trace_area)?;
            memory.write_i32_le(out + 60, result.trace_plane)?;
            memory.write_i32_le(out + 64, result.presence)?;
            memory.write_i32_le(out + 68, result.stop_event)?;
            memory.write_i32_le(out + 72, result.end_contents)?;
            memory.write_bytes(out + 76, &result.time.to_le_bytes())?;
            memory.write_i32_le(out + 80, result.frames)?;
            Ok(Some(result.success as i32))
        }
        548 => {
            nav.move_reset(word_at(words, 1));
            Ok(Some(0))
        }
        549 => {
            let mut result = MoveResult { failure: false, kind: 0, blocked: false, block_entity: 0, travel: 0, flags: 0 };
            if word_at(words, 3) == 0 {
                result.failure = true;
            } else {
                let presence = word_at(words, 2);
                let _ = presence;
                let _ = word_at(words, 4);
            }
            // The travel controller resolves the full field layout; the
            // dispatcher publishes failure/type/blocked here.
            let out = memory.span(word_at(words, 1), 32, 0)?.0;
            memory.write_i32_le(out, result.failure as i32)?;
            memory.write_i32_le(out + 4, result.kind)?;
            memory.write_i32_le(out + 8, result.blocked as i32)?;
            memory.write_i32_le(out + 12, result.block_entity)?;
            memory.write_i32_le(out + 16, result.travel)?;
            memory.write_i32_le(out + 20, result.flags)?;
            Ok(Some(0))
        }
        550 => Ok(Some(nav.move_in_direction(word_at(words, 1), guest_vector(memory, words, 2)?, float_at(words, 3), word_at(words, 4)) as i32)),
        551 => {
            nav.move_reset_avoid(word_at(words, 1));
            Ok(Some(0))
        }
        552 => {
            nav.move_reset_last_avoid(word_at(words, 1));
            Ok(Some(0))
        }
        553 => Ok(Some(nav.reachability_area(guest_vector(memory, words, 1)?, word_at(words, 2)))),
        554 => {
            if word_at(words, 2) == 0 {
                return Ok(Some(0));
            }
            let goal_ptr = word_at(words, 2);
            let Some(goal_offset) = memory.pointer(goal_ptr)? else {
                return Err("QVM bot goal input requires a nonnull pointer".to_string());
            };
            let goal_bytes = memory.bytes()[goal_offset..goal_offset + BOT_GOAL_BYTES].to_vec();
            Ok(Some(nav.movement_view_target(word_at(words, 1), &goal_bytes, word_at(words, 3), float_at(words, 4), "") as i32))
        }
        555 => Ok(Some(nav.move_allocate())),
        556 => {
            nav.move_free(word_at(words, 1));
            Ok(Some(0))
        }
        557 => {
            let pointer = word_at(words, 2);
            let Some(offset) = memory.pointer(pointer)? else {
                return Err("QVM bot movement state requires a nonnull pointer".to_string());
            };
            let bytes = memory.bytes()[offset..].to_vec();
            nav.move_init(word_at(words, 1), &bytes);
            Ok(Some(0))
        }
        572 => {
            if word_at(words, 3) == 0 {
                return Ok(Some(0));
            }
            let goal_ptr = word_at(words, 3);
            let Some(goal_offset) = memory.pointer(goal_ptr)? else {
                return Err("QVM bot goal input requires a nonnull pointer".to_string());
            };
            let goal_bytes = memory.bytes()[goal_offset..goal_offset + BOT_GOAL_BYTES].to_vec();
            Ok(Some(nav.predict_visible(guest_vector(memory, words, 1)?, word_at(words, 2), &goal_bytes, word_at(words, 4), "") as i32))
        }
        574 => {
            nav.add_avoid_spot(word_at(words, 1), guest_vector(memory, words, 2)?, float_at(words, 3), word_at(words, 4));
            Ok(Some(0))
        }
        575 => {
            let goals = nav.alternative_goals(guest_vector(memory, words, 1)?, word_at(words, 2), guest_vector(memory, words, 3)?, word_at(words, 4), word_at(words, 5), word_at(words, 7), word_at(words, 8));
            for (index, goal) in goals.iter().enumerate() {
                let base = memory.span(word_at(words, 6), goals.len() * 24, 0)?.0 + index * 24;
                nav_write_vector(memory, base, goal.origin)?;
                memory.write_i32_le(base + 12, goal.area)?;
                let times = [goal.start_time, goal.goal_time, goal.extra_time];
                for (i, time) in times.iter().enumerate() {
                    memory.write_bytes(base + 16 + i * 2, &(*time as u16).to_le_bytes())?;
                }
            }
            Ok(Some(goals.len() as i32))
        }
        576 => {
            let result = nav.predict_route(word_at(words, 2), guest_vector(memory, words, 3)?, word_at(words, 4), word_at(words, 5), word_at(words, 6), word_at(words, 7), word_at(words, 8), word_at(words, 9), word_at(words, 10), word_at(words, 11));
            let out = memory.span(word_at(words, 1), 36, 0)?.0;
            nav_write_vector(memory, out, result.end)?;
            memory.write_i32_le(out + 12, result.end_area)?;
            memory.write_i32_le(out + 16, result.stop_event)?;
            memory.write_i32_le(out + 20, result.end_contents)?;
            memory.write_i32_le(out + 24, result.end_flags)?;
            memory.write_i32_le(out + 32, result.time)?;
            Ok(Some(result.succeeded as i32))
        }
        577 => {
            // With no parsed AAS, reachability falls back to area index logic.
            Ok(Some(nav.point_reachability_index(word_at(words, 1))))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_import::AbiProfile;

    struct MockServices {
        allocated: Vec<i32>,
    }

    impl BotLibraryServices for MockServices {
        fn setup(&mut self) -> Result<i32, String> { Ok(7) }
        fn shutdown(&mut self) -> Result<i32, String> { Ok(0) }
        fn load_map(&mut self, _n: &str) -> Result<i32, String> { Ok(0) }
        fn update_entity(&mut self, _n: i32, _p: i32) -> Result<i32, String> { Ok(0) }
        fn snapshot_entity(&mut self, _c: i32, _s: i32) -> Result<i32, String> { Ok(0) }
        fn console_message(&mut self, _c: i32) -> Option<String> { None }
        fn user_command(&mut self, _c: i32, _b: &[u8]) -> Result<(), String> { Ok(()) }
        fn allocate_client(&mut self) -> Result<i32, String> { Ok(3) }
        fn free_client(&mut self, _c: i32) -> Result<(), String> { Ok(()) }
        fn started_frame(&mut self) {}
    }

    struct MockBackend {
        said: Vec<String>,
        moved: Vec<(i32, f32)>,
    }

    impl BotLibraryBackend for MockBackend {
        fn libvar_set(&mut self, _n: &str, _v: &str) {}
        fn libvar_get(&self, _n: &str) -> String { "1".to_string() }
        fn add_global_define(&mut self, _t: &str) -> i32 { 1 }
        fn start_frame(&mut self, _t: f32) -> i32 { 0 }
        fn ea_say(&mut self, _c: i32, t: &str) { self.said.push(t.to_string()); }
        fn ea_say_team(&mut self, _c: i32, _t: &str) {}
        fn ea_command(&mut self, _c: i32, _t: &str) {}
        fn ea_action(&mut self, _c: i32, _a: i32) {}
        fn ea_gesture(&mut self, _c: i32) {}
        fn ea_talk(&mut self, _c: i32) {}
        fn ea_attack(&mut self, _c: i32) {}
        fn ea_use(&mut self, _c: i32) {}
        fn ea_respawn(&mut self, _c: i32) {}
        fn ea_crouch(&mut self, _c: i32) {}
        fn ea_move_up(&mut self, _c: i32) {}
        fn ea_move_down(&mut self, _c: i32) {}
        fn ea_move_forward(&mut self, _c: i32) {}
        fn ea_move_back(&mut self, _c: i32) {}
        fn ea_move_left(&mut self, _c: i32) {}
        fn ea_move_right(&mut self, _c: i32) {}
        fn ea_select_weapon(&mut self, _c: i32, _w: i32) {}
        fn ea_jump(&mut self, _c: i32) {}
        fn ea_delayed_jump(&mut self, _c: i32) {}
        fn ea_move(&mut self, c: i32, _t: Vec3, s: f32) { self.moved.push((c, s)); }
        fn ea_view(&mut self, _c: i32, _t: Vec3) {}
        fn ea_end_regular(&mut self, _c: i32, _t: f32) {}
        fn ea_get_input(&self, _c: i32, _t: f32) -> [u8; 40] { [0u8; 40] }
        fn ea_reset_input(&mut self, _c: i32) {}
        fn character_load(&mut self, _n: &str, _s: f32) -> i32 { 0 }
        fn character_free(&mut self, _h: i32) {}
        fn character_float(&self, _h: i32, _i: i32) -> f32 { 0.0 }
        fn character_bounded_float(&self, _h: i32, _i: i32, _l: f32, _h2: f32) -> f32 { 0.0 }
        fn character_integer(&self, _h: i32, _i: i32) -> i32 { 0 }
        fn character_bounded_integer(&self, _h: i32, _i: i32, _l: i32, _h2: i32) -> i32 { 0 }
        fn character_string(&self, _h: i32, _i: i32) -> String { String::new() }
        fn chat_allocate(&mut self) -> i32 { 0 }
        fn chat_free(&mut self, _h: i32) {}
        fn chat_queue_console(&mut self, _h: i32, _c: i32, _t: &str) {}
        fn chat_remove_console(&mut self, _h: i32, _c: i32) {}
        fn chat_num_console(&self, _h: i32) -> i32 { 0 }
        fn chat_next_console(&self, _h: i32) -> Option<ChatMessage> { None }
        fn chat_initial(&mut self, _h: i32, _n: Option<String>, _c: i32, _v: [Option<String>; 8]) {}
        fn chat_reply(&mut self, _h: i32, _t: &str, _a: i32, _b: i32, _v: [Option<String>; 8]) -> bool { false }
        fn chat_num_initial(&self, _h: i32, _n: Option<String>) -> i32 { 0 }
        fn chat_length(&self, _h: i32) -> i32 { 0 }
        fn chat_enter(&mut self, _h: i32, _a: i32, _b: i32) {}
        fn chat_write_message(&mut self, _h: i32) -> String { String::new() }
        fn chat_load_file(&mut self, _h: i32, _n: &str, _t: &str) -> bool { false }
        fn chat_set_gender(&mut self, _h: i32, _g: i32) {}
        fn chat_set_name(&mut self, _h: i32, _n: &str, _g: i32) {}
        fn goal_allocate(&mut self, _h: i32) -> i32 { 0 }
        fn goal_free(&mut self, _h: i32) {}
        fn goal_reset(&mut self, _h: i32) {}
        fn goal_reset_avoid(&mut self, _h: i32) {}
        fn goal_push(&mut self, _h: i32, _b: &[u8]) -> Result<(), String> { Ok(()) }
        fn goal_pop(&mut self, _h: i32) {}
        fn goal_empty(&mut self, _h: i32) {}
        fn goal_top_bytes(&self, _h: i32) -> Option<Vec<u8>> { None }
        fn goal_second_bytes(&self, _h: i32) -> Option<Vec<u8>> { None }
        fn goal_name(&self, _h: i32) -> String { String::new() }
        fn goal_avoid_time(&self, _h: i32, _i: i32) -> f32 { 0.0 }
        fn goal_set_avoid_time(&mut self, _h: i32, _i: i32, _t: f32) {}
        fn goal_remove_avoid(&mut self, _h: i32, _i: i32) {}
        fn goal_load_weights(&mut self, _h: i32, _n: &str) -> i32 { 0 }
        fn goal_free_weights(&mut self, _h: i32) {}
        fn goal_choose_ltg(&self, _h: i32, _o: Vec3, _inv: &[i32], _a: i32) -> bool { false }
        fn goal_choose_nbg(&self, _h: i32, _o: Vec3, _inv: &[i32], _a: i32, _g: Option<BotGoal>, _t: f32) -> bool { false }
        fn goal_item_in_vis(&self, _h: i32, _a: Vec3, _b: Vec3, _g: BotGoal) -> bool { false }
        fn goal_get_level_item(&self, _h: i32, _n: &str, _f: &str) -> Option<(BotGoal, String)> { None }
        fn goal_get_map_location(&self, _n: &str, _f: &str) -> Option<BotGoal> { None }
        fn goal_init_level_items(&mut self) {}
        fn goal_update_entity_items(&mut self) {}
        fn goal_dump_avoid(&mut self, _h: i32) {}
        fn goal_dump_stack(&mut self, _h: i32) {}
        fn goal_interbreed(&mut self, _a: i32, _b: i32, _c: i32) {}
        fn goal_mutate(&mut self, _h: i32, _r: f32) {}
        fn goal_save_fuzzy(&mut self, _h: i32, _n: &str) {}
        fn goal_level_item_goal(&self, _h: i32, _n: &str, _f: &str) -> Option<(BotGoal, String)> { None }
        fn goal_camp_spot(&self, _c: i32, _b: &[u8]) -> Option<(BotGoal, i32)> { None }
        fn weapon_allocate(&mut self) -> i32 { 0 }
        fn weapon_free(&mut self, _h: i32) {}
        fn weapon_reset(&mut self, _h: i32) {}
        fn weapon_load_weights(&mut self, _h: i32, _n: &str) -> i32 { 0 }
        fn weapon_choose_best(&mut self, _h: i32, _inv: &[i32]) -> i32 { 0 }
        fn weapon_info_bytes(&self, _h: i32, _w: i32) -> Option<Vec<u8>> { None }
        fn weapon_get_level_item(&self, _h: i32, _n: &str) -> Option<(Vec<u8>, i32)> { None }
        fn genetic_selection(&mut self, _c: i32, _r: &[f32]) -> (i32, String) { (0, String::new()) }
        fn source_load(&mut self, _n: &str) -> i32 { 0 }
        fn source_free(&mut self, _h: i32) -> bool { false }
        fn source_read_token(&self, _h: i32) -> Option<(i32, Vec<u8>)> { None }
        fn source_file_line(&self, _h: i32) -> Option<(String, i32)> { None }
        fn legacy_action_flags(&self, f: i32) -> i32 { f }
        fn legacy_use_item(&mut self, _c: i32, _n: &str) {}
        fn legacy_drop_item(&mut self, _c: i32, _n: &str) {}
        fn legacy_use_inventory(&mut self, _c: i32, _n: &str) {}
        fn legacy_drop_inventory(&mut self, _c: i32, _n: &str) {}
        fn chat_begin_critical(&self) {}
        fn chat_match(&self, _h: i32, _n: &str, _a: i32) -> Option<(i32, [i8; 8], [i32; 8])> { None }
        fn chat_match_variable(&self, _h: i32, _i: i32) -> (i8, i32) { (0, 0) }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn library_setup_and_allocate_dispatch() {
        let mut memory = QvmMemory::new(vec![0u8; 256]).unwrap();
        let mut services = MockServices { allocated: vec![] };
        let mut backend = MockBackend { said: vec![], moved: vec![] };
        let out = qvm_bot_library_syscall(AbiProfile::Q3Modern, Some(200), &words(&[200]), &mut memory, &mut services, &mut backend).unwrap();
        assert_eq!(out, Some(7));
        let out = qvm_bot_library_syscall(AbiProfile::Q3Modern, Some(34), &words(&[34]), &mut memory, &mut services, &mut backend).unwrap();
        assert_eq!(out, Some(3));
        // Unhandled AAS code does not trap here.
        let out = qvm_bot_library_syscall(AbiProfile::Q3Modern, Some(300), &words(&[300]), &mut memory, &mut services, &mut backend).unwrap();
        assert_eq!(out, None);
    }

    #[test]
    fn legacy_extension_and_flags() {
        assert_eq!(legacy_action_flags(3 | 4 | 8), 3 | 4 | 8);
        let mut backend = MockBackend { said: vec![], moved: vec![] };
        let mut memory = QvmMemory::new(vec![0u8; 256]).unwrap();
        memory.write_bytes(16, b"gun\0").unwrap();
        let words = words(&[402, 5, 16]);
        let out = qvm_legacy_bot_syscall(AbiProfile::Legacy, 402, &words, &memory, &mut backend).unwrap();
        assert_eq!(out, Some(0));
        let out = qvm_legacy_bot_syscall(AbiProfile::Q3Modern, 402, &words, &memory, &mut backend).unwrap();
        assert_eq!(out, None);
    }

    #[test]
    fn navigation_point_area_dispatch() {
        struct Nav;
        impl BotNavigationServices for Nav {
            fn time(&self) -> f32 { 1.0 }
            fn initialized(&self) -> bool { true }
            fn entity_info(&self, _n: i32) -> Option<crate::qvm_bot_records::AasEntityInfo> { None }
            fn bbox_areas(&self, _a: Vec3, _b: Vec3) -> Vec<i32> { vec![] }
            fn area_enabled(&mut self, _a: i32, _e: Option<bool>) -> i32 { 1 }
            fn area_info(&self, _a: i32) -> AreaInfo {
                AreaInfo { contents: 0, flags: 0, presence_type: 0, cluster: 0, base_flags: 0, base_enabled: true, min: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, max: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, center: Vec3 { x: 0.0, y: 0.0, z: 0.0 } }
            }
            fn presence_bounds(&self, _p: i32) -> (Vec3, Vec3) { (Vec3 { x: 0.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: 0.0 }) }
            fn point_area(&self, _p: Vec3) -> i32 { 9 }
            fn trace_areas(&self, _a: Vec3, _b: Vec3, _c: i32) -> Vec<(i32, Vec3)> { vec![] }
            fn point_contents(&self, _p: Vec3) -> i32 { 0 }
            fn next_entity(&self, _s: i32) -> i32 { 0 }
            fn epair_value(&self, _e: i32, _k: &str) -> Option<(String, i32)> { None }
            fn epair_vector(&self, _e: i32, _k: &str) -> Option<Vec3> { None }
            fn epair_float(&self, _e: i32, _k: &str) -> Option<f32> { None }
            fn epair_int(&self, _e: i32, _k: &str) -> Option<i32> { None }
            fn reachable_count(&self, _a: i32) -> i32 { 0 }
            fn travel_time(&self, _a: i32, _o: Option<Vec3>, _g: i32, _f: i32) -> i32 { 0 }
            fn swimming(&self, _p: Vec3) -> bool { false }
            fn predict_movement(&self, _q: MovementQuery) -> MovementPrediction {
                MovementPrediction { success: false, end: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, end_area: 0, velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, trace_start_solid: false, trace_fraction: 0.0, trace_end: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, trace_entity: 0, trace_last_area: 0, trace_area: 0, trace_plane: 0, presence: 0, stop_event: 0, end_contents: 0, time: 0.0, frames: 0 }
            }
            fn move_reset(&mut self, _h: i32) {}
            fn move_to_goal(&mut self, _h: i32, _r: &mut MoveResult, _b: &[u8], _f: i32) {}
            fn move_in_direction(&mut self, _h: i32, _d: Vec3, _s: f32, _f: i32) -> bool { false }
            fn move_reset_avoid(&mut self, _h: i32) {}
            fn move_reset_last_avoid(&mut self, _h: i32) {}
            fn reachability_area(&self, _p: Vec3, _a: i32) -> i32 { 0 }
            fn movement_view_target(&self, _h: i32, _b: &[u8], _a: i32, _t: f32, _t2: &str) -> bool { false }
            fn move_allocate(&mut self) -> i32 { 0 }
            fn move_free(&mut self, _h: i32) {}
            fn move_init(&mut self, _h: i32, _b: &[u8]) {}
            fn predict_visible(&self, _a: Vec3, _b: i32, _c: &[u8], _d: i32, _e: &str) -> bool { false }
            fn add_avoid_spot(&mut self, _h: i32, _p: Vec3, _t: f32, _a: i32) {}
            fn alternative_goals(&self, _a: Vec3, _b: i32, _c: Vec3, _d: i32, _e: i32, _f: i32, _g: i32) -> Vec<RouteGoal> { vec![] }
            fn predict_route(&self, _a: i32, _b: Vec3, _c: i32, _d: i32, _e: i32, _f: i32, _g: i32, _h: i32, _i: i32, _j: i32) -> RoutePrediction {
                RoutePrediction { end: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, end_area: 0, stop_event: 0, end_contents: 0, end_flags: 0, time: 0, succeeded: false }
            }
            fn point_reachability_index(&self, _a: i32) -> i32 { 0 }
            fn print(&mut self, _s: u8, _t: &str) {}
        }
        let mut memory = QvmMemory::new(vec![0u8; 256]).unwrap();
        memory.write_bytes(32, &1.0f32.to_le_bytes()).unwrap();
        memory.write_bytes(36, &2.0f32.to_le_bytes()).unwrap();
        memory.write_bytes(40, &3.0f32.to_le_bytes()).unwrap();
        let mut nav = Nav;
        let out = qvm_bot_navigation_syscall(307, &words(&[307, 32]), &mut memory, &mut nav).unwrap();
        assert_eq!(out, Some(9));
        let out = qvm_bot_navigation_syscall(999, &words(&[999]), &mut memory, &mut nav).unwrap();
        assert_eq!(out, None);
    }
}

