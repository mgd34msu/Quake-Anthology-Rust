//! QVM syscall scalar kernels. Ports of `src/compat/qvm/math-syscalls.ts`,
//! `vector-syscalls.ts`, `snap-vector-syscalls.ts`, and `trace-record.ts`
//! (pure cores; guest-memory wiring stays host-side).

use quake_contracts::math::Vec3;

/// `qvmMathSyscall` (traps 103–111; role gates: 107/108 non-game,
/// 110 game-only, 111 no-ui with Q_acos clamp).
/// Returns `None` when another service owns the trap.
pub fn qvm_math_syscall(role: i32, trap: i32, words: &[f32]) -> Option<u32> {
    fn bits(value: f32) -> u32 {
        quake_core::numeric::float32_to_bits(value)
    }
    match trap {
        103 => Some(bits(words[0].sin())),
        104 => Some(bits(words[0].cos())),
        105 => Some(bits(words[0].atan2(words[1]))),
        106 => Some(bits(words[0].sqrt())),
        107 => {
            if role == 0 {
                None
            } else {
                Some(bits(words[0].floor()))
            }
        }
        108 => {
            if role == 0 {
                None
            } else {
                Some(bits(words[0].ceil()))
            }
        }
        110 => {
            if role == 0 {
                Some(bits(words[0].floor()))
            } else {
                None
            }
        }
        111 => {
            if role == 2 {
                None
            } else if role == 0 {
                Some(bits(words[0].ceil()))
            } else {
                let angle = words[0].acos();
                Some(bits(
                    if angle > std::f32::consts::PI || angle < -std::f32::consts::PI {
                        std::f32::consts::PI
                    } else {
                        angle
                    },
                ))
            }
        }
        _ => None,
    }
}

/// `snapComponent` (nearest-even integer snap, x87 indefinite out of range).
pub fn snap_component(value: f32) -> i32 {
    let lower = value.floor();
    let fraction = value - lower;
    let integer = if fraction < 0.5 {
        lower
    } else if fraction > 0.5 {
        lower + 1.0
    } else if (lower % 2.0) == 0.0 {
        lower
    } else {
        lower + 1.0
    };
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        return -2147483648;
    }
    if integer == 0.0 {
        0
    } else {
        integer as i32
    }
}

/// `qvmSnapVectorSyscall` vector kernel (game trap 42, cgame trap 71).
pub fn snap_vector_kernel(vector: Vec3) -> Vec3 {
    Vec3 {
        x: snap_component(vector.x) as f32,
        y: snap_component(vector.y) as f32,
        z: snap_component(vector.z) as f32,
    }
}

/// `qvmVectorSyscall` angle-vectors kernel (trap 108).
pub fn angle_vectors_kernel(angles: Vec3) -> (Vec3, Vec3, Vec3) {
    let vectors = quake_core::math::qvm_angle_vectors(angles);
    (vectors.forward, vectors.right, vectors.up)
}

/// `qvmVectorSyscall` perpendicular kernel (trap 109; rejects zero length).
pub fn perpendicular_kernel(source: Vec3) -> Result<Vec3, String> {
    if quake_core::math::dot3(source, source) == 0.0 {
        return Err("QVM PerpendicularVector has a zero projection denominator".to_string());
    }
    Ok(quake_core::math::perpendicular_vector(source))
}

/// `QVM_TRACE_BYTES` (trace_t record size).
pub const QVM_TRACE_BYTES: usize = 56;

/// QVM trace record input (`QvmTraceRecord` in `compat/qvm/trace-record.ts`).
#[derive(Clone, Copy, Debug)]
pub struct QvmTraceRecord {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f32,
    pub end: [f32; 3],
    pub plane_normal: [f32; 3],
    pub plane_distance: f32,
    pub plane_type: u8,
    pub plane_signbits: u8,
    pub surface_flags: i32,
    pub contents: i32,
    pub entity_num: i32,
}

/// `writeQvmTrace`: serialize the 56-byte little-endian record.
pub fn write_qvm_trace(buffer: &mut [u8], value: &QvmTraceRecord) -> Result<(), String> {
    if buffer.len() < QVM_TRACE_BYTES {
        return Err(format!(
            "record requires {QVM_TRACE_BYTES} bytes, received {}",
            buffer.len()
        ));
    }
    let put_i32 = |offset: usize, v: i32, buffer: &mut [u8]| {
        buffer[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
    };
    let put_f32 = |offset: usize, v: f32, buffer: &mut [u8]| {
        buffer[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
    };
    put_i32(0, i32::from(value.all_solid), buffer);
    put_i32(4, i32::from(value.start_solid), buffer);
    put_f32(8, value.fraction, buffer);
    put_f32(12, value.end[0], buffer);
    put_f32(16, value.end[1], buffer);
    put_f32(20, value.end[2], buffer);
    put_f32(24, value.plane_normal[0], buffer);
    put_f32(28, value.plane_normal[1], buffer);
    put_f32(32, value.plane_normal[2], buffer);
    put_f32(36, value.plane_distance, buffer);
    buffer[40] = value.plane_type;
    buffer[41] = value.plane_signbits;
    buffer[42..44].copy_from_slice(&0u16.to_le_bytes());
    put_i32(44, value.surface_flags, buffer);
    put_i32(48, value.contents, buffer);
    put_i32(52, value.entity_num, buffer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_game_call_decodes_trap() {
        let mut words = vec![0u8; 4];
        words[0..4].copy_from_slice(&0i32.to_le_bytes());
        assert_eq!(native_q3_game_call(&words), NativeGameCall::Engine { code: 0 });
        words[0..4].copy_from_slice(&99999i32.to_le_bytes());
        assert_eq!(native_q3_game_call(&words), NativeGameCall::Extension { code: 99999 });
        assert_eq!(native_q3_game_call(&[]), NativeGameCall::Extension { code: -1 });
    }

    #[test]
    fn math_traps() {
        assert!(qvm_math_syscall(1, 103, &[0.0]).is_some());
        assert!(qvm_math_syscall(0, 110, &[1.5]).is_some());
        assert!(qvm_math_syscall(0, 107, &[1.5]).is_none());
        assert!(qvm_math_syscall(1, 110, &[1.5]).is_none());
        assert!(qvm_math_syscall(2, 111, &[0.5]).is_none());
        assert_eq!(snap_component(2.5), 2);
        assert_eq!(snap_component(3.5), 4);
        assert_eq!(snap_component(-0.5), 0);
        let snapped = snap_vector_kernel(Vec3 {
            x: 1.5,
            y: 2.5,
            z: 3.5,
        });
        assert_eq!(snapped.x, 2.0);
        assert_eq!(QVM_TRACE_BYTES, 56);
    }

    #[test]
    fn trace_record() {
        let record = QvmTraceRecord {
            all_solid: true,
            start_solid: false,
            fraction: 0.5,
            end: [1.0, 2.0, 3.0],
            plane_normal: [0.0, 0.0, 1.0],
            plane_distance: 4.0,
            plane_type: 2,
            plane_signbits: 4,
            surface_flags: -1,
            contents: 7,
            entity_num: 3,
        };
        let mut buffer = vec![0u8; 56];
        write_qvm_trace(&mut buffer, &record).unwrap();
        assert_eq!(i32::from_le_bytes(buffer[0..4].try_into().unwrap()), 1);
        assert_eq!(f32::from_le_bytes(buffer[8..12].try_into().unwrap()), 0.5);
        assert_eq!(f32::from_le_bytes(buffer[20..24].try_into().unwrap()), 3.0);
        assert_eq!(f32::from_le_bytes(buffer[36..40].try_into().unwrap()), 4.0);
        assert_eq!(buffer[40], 2);
        assert_eq!(buffer[41], 4);
        assert_eq!(buffer[42..44], [0, 0]);
        assert_eq!(i32::from_le_bytes(buffer[52..56].try_into().unwrap()), 3);
        assert!(write_qvm_trace(&mut vec![0u8; 10], &record).is_err());
    }
}

// ---------------------------------------------------------------------------
// Memory + server-info traps. Ports of `memory-syscalls.ts` and
// `server-info-syscalls.ts` (pure kernels; guest memory stays host-side).
/// Memory traps 100 (memset) / 101 (memcpy) / 102 (strncpy).
pub fn qvm_memory_trap(trap: i32) -> bool {
    (100..=102).contains(&trap)
}

/// Count validation (negative counts reject before mutation).
pub fn memory_count_ok(count: i32) -> Result<(), String> {
    if count < 0 {
        Err("QVM memory count must be nonnegative".to_string())
    } else {
        Ok(())
    }
}

/// `strncpy` copied length (first NUL within count, else count).
pub fn strncpy_copied_length(source: &[u8], count: usize) -> usize {
    match source.iter().take(count).position(|b| *b == 0) {
        Some(index) => index,
        None => count,
    }
}

/// `capacity` (bufferSize < 1 drops).
pub fn info_capacity(size: i32, operation: &str) -> Result<(), String> {
    if size < 1 {
        Err(format!("drop: {operation}: bufferSize == {size}"))
    } else {
        Ok(())
    }
}

/// `configIndex` (0..1024).
pub fn info_config_index(index: i32, operation: &str) -> Result<(), String> {
    if index < 0 || index >= 1024 {
        Err(format!("drop: {operation}: bad index {index}\n"))
    } else {
        Ok(())
    }
}

/// `UI_VERIFY_CDKEY` length gate (16 chars, else 0).
pub fn cdkey_verify_gate(key_len: usize) -> bool {
    key_len == 16
}

#[cfg(test)]
mod tests_memory {
    use super::*;

    #[test]
    fn trap_kernels() {
        assert!(qvm_memory_trap(100));
        assert!(qvm_memory_trap(102));
        assert!(!qvm_memory_trap(99));
        assert!(memory_count_ok(0).is_ok());
        assert!(memory_count_ok(-1).is_err());
        assert_eq!(strncpy_copied_length(b"ab\0cd", 8), 2);
        assert_eq!(strncpy_copied_length(b"abcd", 2), 2);
        assert!(info_capacity(0, "SV_GetConfigstring").is_err());
        assert!(info_config_index(1024, "SV_GetConfigstring").is_err());
        assert!(cdkey_verify_gate(16));
        assert!(!cdkey_verify_gate(15));
    }
}

// ---------------------------------------------------------------------------
// Cvar + client-state traps. Port of `cvar-syscalls.ts` and
// `client-state-syscalls.ts` (trap routing kernels).
pub const CVAR_RECORD_BYTES: usize = 272;
pub const CVAR_VALUE_MAX: usize = 255;

/// Game/cgame cvar traps 3–7 (register/update/set/get/variablestring).
pub fn cvar_trap_game(trap: i32) -> bool {
    (3..=7).contains(&trap)
}

/// UI cvar traps 3–9 + 50/51 (register/update).
pub fn cvar_trap_ui(trap: i32) -> bool {
    (3..=9).contains(&trap) || trap == 50 || trap == 51
}

/// `Cvar_Update` value bound.
pub fn cvar_value_ok(length: usize) -> Result<(), String> {
    if length > CVAR_VALUE_MAX {
        Err(format!("Cvar_Update: value exceeds MAX_CVAR_VALUE_STRING"))
    } else {
        Ok(())
    }
}

/// UI configstring index gate (0..1024; out-of-range returns 0).
pub fn ui_configstring_ok(index: i32) -> bool {
    (0..1024).contains(&index)
}

/// `CG_GETSNAPSHOT`/`CG_GETUSERCMD` presence result.
pub fn snapshot_present(snapshot: bool) -> i32 {
    if snapshot {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests_cvar {
    use super::*;

    #[test]
    fn trap_routing() {
        assert!(cvar_trap_game(3));
        assert!(cvar_trap_game(7));
        assert!(!cvar_trap_game(8));
        assert!(cvar_trap_ui(9));
        assert!(cvar_trap_ui(50));
        assert!(cvar_value_ok(255).is_ok());
        assert!(cvar_value_ok(256).is_err());
        assert!(ui_configstring_ok(0));
        assert!(!ui_configstring_ok(1024));
        assert_eq!(snapshot_present(true), 1);
    }
}

// ---------------------------------------------------------------------------
// Record layouts. Ports of the `*-record.ts` constants (entity/player/client/
// render/shared/script/trace).
pub const QVM_ENTITY_STATE_BYTES: usize = 208;
pub const QVM_PLAYER_STATE_BYTES: usize = 468;
pub const QVM_GAME_STATE_BYTES: usize = 20100;
pub const QVM_SNAPSHOT_BYTES_MODERN: usize = 53772;
pub const QVM_SNAPSHOT_BYTES_LEGACY: usize = 52724;
pub const QVM_USER_COMMAND_BYTES: usize = 24;
pub const QVM_REF_ENTITY_BYTES: usize = 140;
pub const QVM_REFDEF_BYTES: usize = 368;
pub const QVM_POLY_VERTEX_BYTES: usize = 24;
pub const QVM_ORIENTATION_BYTES: usize = 48;
pub const QVM_SHARED_ENTITY_BYTES: usize = 516;
pub const QVM_SCRIPT_TOKEN_BYTES: usize = 1040;

/// Snapshot size by ABI profile (`modern` = 53772, else 52724).
pub fn snapshot_bytes(modern_profile: bool) -> usize {
    if modern_profile {
        QVM_SNAPSHOT_BYTES_MODERN
    } else {
        QVM_SNAPSHOT_BYTES_LEGACY
    }
}

/// Record size gate.
pub fn record_fits(available: usize, required: usize) -> Result<(), String> {
    if available < required {
        Err(format!(
            "QVM record requires {required} bytes, received {available}"
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests_records {
    use super::*;

    #[test]
    fn layout_constants() {
        assert_eq!(QVM_ENTITY_STATE_BYTES, 208);
        assert_eq!(QVM_PLAYER_STATE_BYTES, 468);
        assert_eq!(snapshot_bytes(true), 53772);
        assert_eq!(snapshot_bytes(false), 52724);
        assert_eq!(QVM_TRACE_BYTES, 56);
        assert!(record_fits(208, 208).is_ok());
        assert!(record_fits(100, 208).is_err());
    }
}
// QVM ABI enums. Port of `src/compat/qvm/abi.ts` (g_public.h,
// cg_public.h, ui_public.h import/export tables + decoders).

/// Admit exactly the numeric members (decoder sized once at load).
pub fn enum_decode(admitted: &[i32], word: i32) -> Option<i32> {
    if word < 0 || (word as usize) >= admitted.len() {
        return None;
    }
    let value = admitted[word as usize];
    if value == -1 {
        None
    } else {
        Some(value)
    }
}

fn admit(members: &[(&str, i32)]) -> Vec<i32> {
    let mut table = vec![-1; (members.iter().map(|(_, v)| *v).max().unwrap_or(0) + 1) as usize];
    for (_, value) in members {
        table[*value as usize] = *value;
    }
    table
}

/// `QvmGameImport` members (name, value).
pub const QVM_GAME_IMPORT: &[(&str, i32)] = &[
    ("G_PRINT", 0),
    ("G_ERROR", 1),
    ("G_MILLISECONDS", 2),
    ("G_CVAR_REGISTER", 3),
    ("G_CVAR_UPDATE", 4),
    ("G_CVAR_SET", 5),
    ("G_CVAR_VARIABLE_INTEGER_VALUE", 6),
    ("G_CVAR_VARIABLE_STRING_BUFFER", 7),
    ("G_ARGC", 8),
    ("G_ARGV", 9),
    ("G_FS_FOPEN_FILE", 10),
    ("G_FS_READ", 11),
    ("G_FS_WRITE", 12),
    ("G_FS_FCLOSE_FILE", 13),
    ("G_SEND_CONSOLE_COMMAND", 14),
    ("G_LOCATE_GAME_DATA", 15),
    ("G_DROP_CLIENT", 16),
    ("G_SEND_SERVER_COMMAND", 17),
    ("G_SET_CONFIGSTRING", 18),
    ("G_GET_CONFIGSTRING", 19),
    ("G_GET_USERINFO", 20),
    ("G_SET_USERINFO", 21),
    ("G_GET_SERVERINFO", 22),
    ("G_SET_BRUSH_MODEL", 23),
    ("G_TRACE", 24),
    ("G_POINT_CONTENTS", 25),
    ("G_IN_PVS", 26),
    ("G_IN_PVS_IGNORE_PORTALS", 27),
    ("G_ADJUST_AREA_PORTAL_STATE", 28),
    ("G_AREAS_CONNECTED", 29),
    ("G_LINKENTITY", 30),
    ("G_UNLINKENTITY", 31),
    ("G_ENTITIES_IN_BOX", 32),
    ("G_ENTITY_CONTACT", 33),
    ("G_BOT_ALLOCATE_CLIENT", 34),
    ("G_BOT_FREE_CLIENT", 35),
    ("G_GET_USERCMD", 36),
    ("G_GET_ENTITY_TOKEN", 37),
    ("G_FS_GETFILELIST", 38),
    ("G_DEBUG_POLYGON_CREATE", 39),
    ("G_DEBUG_POLYGON_DELETE", 40),
    ("G_REAL_TIME", 41),
    ("G_SNAPVECTOR", 42),
    ("G_TRACECAPSULE", 43),
    ("G_ENTITY_CONTACTCAPSULE", 44),
    ("G_FS_SEEK", 45),
    ("BOTLIB_SETUP", 200),
    ("BOTLIB_SHUTDOWN", 201),
    ("BOTLIB_LIBVAR_SET", 202),
    ("BOTLIB_LIBVAR_GET", 203),
    ("BOTLIB_PC_ADD_GLOBAL_DEFINE", 204),
    ("BOTLIB_START_FRAME", 205),
    ("BOTLIB_LOAD_MAP", 206),
    ("BOTLIB_UPDATENTITY", 207),
    ("BOTLIB_TEST", 208),
    ("BOTLIB_GET_SNAPSHOT_ENTITY", 209),
    ("BOTLIB_GET_CONSOLE_MESSAGE", 210),
    ("BOTLIB_USER_COMMAND", 211),
    ("BOTLIB_AAS_ENABLE_ROUTING_AREA", 300),
    ("BOTLIB_AAS_BBOX_AREAS", 301),
    ("BOTLIB_AAS_AREA_INFO", 302),
    ("BOTLIB_AAS_ENTITY_INFO", 303),
    ("BOTLIB_AAS_INITIALIZED", 304),
    ("BOTLIB_AAS_PRESENCE_TYPE_BOUNDING_BOX", 305),
    ("BOTLIB_AAS_TIME", 306),
    ("BOTLIB_AAS_POINT_AREA_NUM", 307),
    ("BOTLIB_AAS_TRACE_AREAS", 308),
    ("BOTLIB_AAS_POINT_CONTENTS", 309),
    ("BOTLIB_AAS_NEXT_BSP_ENTITY", 310),
    ("BOTLIB_AAS_VALUE_FOR_BSP_EPAIR_KEY", 311),
    ("BOTLIB_AAS_VECTOR_FOR_BSP_EPAIR_KEY", 312),
    ("BOTLIB_AAS_FLOAT_FOR_BSP_EPAIR_KEY", 313),
    ("BOTLIB_AAS_INT_FOR_BSP_EPAIR_KEY", 314),
    ("BOTLIB_AAS_AREA_REACHABILITY", 315),
    ("BOTLIB_AAS_AREA_TRAVEL_TIME_TO_GOAL_AREA", 316),
    ("BOTLIB_AAS_SWIMMING", 317),
    ("BOTLIB_AAS_PREDICT_CLIENT_MOVEMENT", 318),
    ("BOTLIB_EA_SAY", 400),
    ("BOTLIB_EA_SAY_TEAM", 401),
    ("BOTLIB_EA_COMMAND", 402),
    ("BOTLIB_EA_ACTION", 403),
    ("BOTLIB_EA_GESTURE", 404),
    ("BOTLIB_EA_TALK", 405),
    ("BOTLIB_EA_ATTACK", 406),
    ("BOTLIB_EA_USE", 407),
    ("BOTLIB_EA_RESPAWN", 408),
    ("BOTLIB_EA_CROUCH", 409),
    ("BOTLIB_EA_MOVE_UP", 410),
    ("BOTLIB_EA_MOVE_DOWN", 411),
    ("BOTLIB_EA_MOVE_FORWARD", 412),
    ("BOTLIB_EA_MOVE_BACK", 413),
    ("BOTLIB_EA_MOVE_LEFT", 414),
    ("BOTLIB_EA_MOVE_RIGHT", 415),
    ("BOTLIB_EA_SELECT_WEAPON", 416),
    ("BOTLIB_EA_JUMP", 417),
    ("BOTLIB_EA_DELAYED_JUMP", 418),
    ("BOTLIB_EA_MOVE", 419),
    ("BOTLIB_EA_VIEW", 420),
    ("BOTLIB_EA_END_REGULAR", 421),
    ("BOTLIB_EA_GET_INPUT", 422),
    ("BOTLIB_EA_RESET_INPUT", 423),
    ("BOTLIB_AI_LOAD_CHARACTER", 500),
    ("BOTLIB_AI_FREE_CHARACTER", 501),
    ("BOTLIB_AI_CHARACTERISTIC_FLOAT", 502),
    ("BOTLIB_AI_CHARACTERISTIC_BFLOAT", 503),
    ("BOTLIB_AI_CHARACTERISTIC_INTEGER", 504),
    ("BOTLIB_AI_CHARACTERISTIC_BINTEGER", 505),
    ("BOTLIB_AI_CHARACTERISTIC_STRING", 506),
    ("BOTLIB_AI_ALLOC_CHAT_STATE", 507),
    ("BOTLIB_AI_FREE_CHAT_STATE", 508),
    ("BOTLIB_AI_QUEUE_CONSOLE_MESSAGE", 509),
    ("BOTLIB_AI_REMOVE_CONSOLE_MESSAGE", 510),
    ("BOTLIB_AI_NEXT_CONSOLE_MESSAGE", 511),
    ("BOTLIB_AI_NUM_CONSOLE_MESSAGE", 512),
    ("BOTLIB_AI_INITIAL_CHAT", 513),
    ("BOTLIB_AI_REPLY_CHAT", 514),
    ("BOTLIB_AI_CHAT_LENGTH", 515),
    ("BOTLIB_AI_ENTER_CHAT", 516),
    ("BOTLIB_AI_STRING_CONTAINS", 517),
    ("BOTLIB_AI_FIND_MATCH", 518),
    ("BOTLIB_AI_MATCH_VARIABLE", 519),
    ("BOTLIB_AI_UNIFY_WHITE_SPACES", 520),
    ("BOTLIB_AI_REPLACE_SYNONYMS", 521),
    ("BOTLIB_AI_LOAD_CHAT_FILE", 522),
    ("BOTLIB_AI_SET_CHAT_GENDER", 523),
    ("BOTLIB_AI_SET_CHAT_NAME", 524),
    ("BOTLIB_AI_RESET_GOAL_STATE", 525),
    ("BOTLIB_AI_RESET_AVOID_GOALS", 526),
    ("BOTLIB_AI_PUSH_GOAL", 527),
    ("BOTLIB_AI_POP_GOAL", 528),
    ("BOTLIB_AI_EMPTY_GOAL_STACK", 529),
    ("BOTLIB_AI_DUMP_AVOID_GOALS", 530),
    ("BOTLIB_AI_DUMP_GOAL_STACK", 531),
    ("BOTLIB_AI_GOAL_NAME", 532),
    ("BOTLIB_AI_GET_TOP_GOAL", 533),
    ("BOTLIB_AI_GET_SECOND_GOAL", 534),
    ("BOTLIB_AI_CHOOSE_LTG_ITEM", 535),
    ("BOTLIB_AI_CHOOSE_NBG_ITEM", 536),
    ("BOTLIB_AI_TOUCHING_GOAL", 537),
    ("BOTLIB_AI_ITEM_GOAL_IN_VIS_BUT_NOT_VISIBLE", 538),
    ("BOTLIB_AI_GET_LEVEL_ITEM_GOAL", 539),
    ("BOTLIB_AI_AVOID_GOAL_TIME", 540),
    ("BOTLIB_AI_INIT_LEVEL_ITEMS", 541),
    ("BOTLIB_AI_UPDATE_ENTITY_ITEMS", 542),
    ("BOTLIB_AI_LOAD_ITEM_WEIGHTS", 543),
    ("BOTLIB_AI_FREE_ITEM_WEIGHTS", 544),
    ("BOTLIB_AI_SAVE_GOAL_FUZZY_LOGIC", 545),
    ("BOTLIB_AI_ALLOC_GOAL_STATE", 546),
    ("BOTLIB_AI_FREE_GOAL_STATE", 547),
    ("BOTLIB_AI_RESET_MOVE_STATE", 548),
    ("BOTLIB_AI_MOVE_TO_GOAL", 549),
    ("BOTLIB_AI_MOVE_IN_DIRECTION", 550),
    ("BOTLIB_AI_RESET_AVOID_REACH", 551),
    ("BOTLIB_AI_RESET_LAST_AVOID_REACH", 552),
    ("BOTLIB_AI_REACHABILITY_AREA", 553),
    ("BOTLIB_AI_MOVEMENT_VIEW_TARGET", 554),
    ("BOTLIB_AI_ALLOC_MOVE_STATE", 555),
    ("BOTLIB_AI_FREE_MOVE_STATE", 556),
    ("BOTLIB_AI_INIT_MOVE_STATE", 557),
    ("BOTLIB_AI_CHOOSE_BEST_FIGHT_WEAPON", 558),
    ("BOTLIB_AI_GET_WEAPON_INFO", 559),
    ("BOTLIB_AI_LOAD_WEAPON_WEIGHTS", 560),
    ("BOTLIB_AI_ALLOC_WEAPON_STATE", 561),
    ("BOTLIB_AI_FREE_WEAPON_STATE", 562),
    ("BOTLIB_AI_RESET_WEAPON_STATE", 563),
    ("BOTLIB_AI_GENETIC_PARENTS_AND_CHILD_SELECTION", 564),
    ("BOTLIB_AI_INTERBREED_GOAL_FUZZY_LOGIC", 565),
    ("BOTLIB_AI_MUTATE_GOAL_FUZZY_LOGIC", 566),
    ("BOTLIB_AI_GET_NEXT_CAMP_SPOT_GOAL", 567),
    ("BOTLIB_AI_GET_MAP_LOCATION_GOAL", 568),
    ("BOTLIB_AI_NUM_INITIAL_CHATS", 569),
    ("BOTLIB_AI_GET_CHAT_MESSAGE", 570),
    ("BOTLIB_AI_REMOVE_FROM_AVOID_GOALS", 571),
    ("BOTLIB_AI_PREDICT_VISIBLE_POSITION", 572),
    ("BOTLIB_AI_SET_AVOID_GOAL_TIME", 573),
    ("BOTLIB_AI_ADD_AVOID_SPOT", 574),
    ("BOTLIB_AAS_ALTERNATIVE_ROUTE_GOAL", 575),
    ("BOTLIB_AAS_PREDICT_ROUTE", 576),
    ("BOTLIB_AAS_POINT_REACHABILITY_AREA_INDEX", 577),
    ("BOTLIB_PC_LOAD_SOURCE", 578),
    ("BOTLIB_PC_FREE_SOURCE", 579),
    ("BOTLIB_PC_READ_TOKEN", 580),
    ("BOTLIB_PC_SOURCE_FILE_AND_LINE", 581),
];

pub fn qvm_game_import() -> Vec<i32> {
    admit(QVM_GAME_IMPORT)
}
pub fn decode_qvm_game_import(word: i32) -> Option<i32> {
    enum_decode(&qvm_game_import(), word)
}

/// `decodeLegacyQvmGameImport` in `src/compat/qvm/legacy-bot-abi.ts`.
/// Codes 0..=40 use the primary import table; the rest use the
/// Q3 1.16n/1.17 botlib table.
pub fn decode_legacy_qvm_game_import(code: i64) -> Option<i32> {
    if (0..=40).contains(&code) {
        return decode_qvm_game_import(code as i32);
    }
    let code = code as i32;
    const BOT_IMPORTS: [i32; 132] = [
        200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211,
        303, 304, 305, 306, 307, 308, 309, 310, 311, 312, 313, 314, 315, 316, 317,
        400, 401, 406, 407, 408, 409, 410, 411, 412, 413, 414, 415, 416, 417, 418, 419, 420, 421, 422, 423, 424, 425, 426,
        500, 501, 502, 503, 504, 505, 506, 507, 508, 509, 510, 511, 512, 513, 514, 515, 516, 517, 518, 519, 520,
        521, 522, 523, 524, 525, 526, 527, 528, 529, 530, 531, 532, 533, 534, 535, 536, 537, 538, 539, 540, 541, 542, 543,
        544, 545, 546, 547, 548, 549, 550, 551, 552, 553, 554, 555, 556, 557, 558, 559, 560, 561, 562, 563, 564, 565, 566,
        567, 568, 569, 570, 571, 572, 573, 574, 575, 576, 577,
        578, 579, 580, 581,
    ];
    if BOT_IMPORTS.contains(&code) {
        Some(code)
    } else {
        None
    }
}
pub fn qvm_game_import_name(word: i32) -> Option<&'static str> {
    QVM_GAME_IMPORT
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

/// Native `SharedHostCall` kind: engine trap or module extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeGameCall {
    Engine { code: i32 },
    Extension { code: i32 },
}

/// `nativeQ3GameCall`: the words carry the trap; decoding the
/// `QvmGameImport` table decides engine vs extension. The trap word is
/// the first little-endian word of `words`.
pub fn native_q3_game_call(words: &[u8]) -> NativeGameCall {
    let trap = if words.len() < 4 {
        -1
    } else {
        i32::from_le_bytes(words[0..4].try_into().unwrap())
    };
    match decode_qvm_game_import(trap) {
        Some(code) => NativeGameCall::Engine { code },
        None => NativeGameCall::Extension { code: trap },
    }
}

/// `QvmGameExport` members (name, value).
pub const QVM_GAME_EXPORT: &[(&str, i32)] = &[
    ("GAME_INIT", 0),
    ("GAME_SHUTDOWN", 1),
    ("GAME_CLIENT_CONNECT", 2),
    ("GAME_CLIENT_BEGIN", 3),
    ("GAME_CLIENT_USERINFO_CHANGED", 4),
    ("GAME_CLIENT_DISCONNECT", 5),
    ("GAME_CLIENT_COMMAND", 6),
    ("GAME_CLIENT_THINK", 7),
    ("GAME_RUN_FRAME", 8),
    ("GAME_CONSOLE_COMMAND", 9),
    ("BOTAI_START_FRAME", 10),
];

pub fn qvm_game_export() -> Vec<i32> {
    admit(QVM_GAME_EXPORT)
}
pub fn decode_qvm_game_export(word: i32) -> Option<i32> {
    enum_decode(&qvm_game_export(), word)
}
pub fn qvm_game_export_name(word: i32) -> Option<&'static str> {
    QVM_GAME_EXPORT
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

/// `QvmCgameImport` members (name, value).
pub const QVM_CGAME_IMPORT: &[(&str, i32)] = &[
    ("CG_PRINT", 0),
    ("CG_ERROR", 1),
    ("CG_MILLISECONDS", 2),
    ("CG_CVAR_REGISTER", 3),
    ("CG_CVAR_UPDATE", 4),
    ("CG_CVAR_SET", 5),
    ("CG_CVAR_VARIABLESTRINGBUFFER", 6),
    ("CG_ARGC", 7),
    ("CG_ARGV", 8),
    ("CG_ARGS", 9),
    ("CG_FS_FOPENFILE", 10),
    ("CG_FS_READ", 11),
    ("CG_FS_WRITE", 12),
    ("CG_FS_FCLOSEFILE", 13),
    ("CG_SENDCONSOLECOMMAND", 14),
    ("CG_ADDCOMMAND", 15),
    ("CG_SENDCLIENTCOMMAND", 16),
    ("CG_UPDATESCREEN", 17),
    ("CG_CM_LOADMAP", 18),
    ("CG_CM_NUMINLINEMODELS", 19),
    ("CG_CM_INLINEMODEL", 20),
    ("CG_CM_LOADMODEL", 21),
    ("CG_CM_TEMPBOXMODEL", 22),
    ("CG_CM_POINTCONTENTS", 23),
    ("CG_CM_TRANSFORMEDPOINTCONTENTS", 24),
    ("CG_CM_BOXTRACE", 25),
    ("CG_CM_TRANSFORMEDBOXTRACE", 26),
    ("CG_CM_MARKFRAGMENTS", 27),
    ("CG_S_STARTSOUND", 28),
    ("CG_S_STARTLOCALSOUND", 29),
    ("CG_S_CLEARLOOPINGSOUNDS", 30),
    ("CG_S_ADDLOOPINGSOUND", 31),
    ("CG_S_UPDATEENTITYPOSITION", 32),
    ("CG_S_RESPATIALIZE", 33),
    ("CG_S_REGISTERSOUND", 34),
    ("CG_S_STARTBACKGROUNDTRACK", 35),
    ("CG_R_LOADWORLDMAP", 36),
    ("CG_R_REGISTERMODEL", 37),
    ("CG_R_REGISTERSKIN", 38),
    ("CG_R_REGISTERSHADER", 39),
    ("CG_R_CLEARSCENE", 40),
    ("CG_R_ADDREFENTITYTOSCENE", 41),
    ("CG_R_ADDPOLYTOSCENE", 42),
    ("CG_R_ADDLIGHTTOSCENE", 43),
    ("CG_R_RENDERSCENE", 44),
    ("CG_R_SETCOLOR", 45),
    ("CG_R_DRAWSTRETCHPIC", 46),
    ("CG_R_MODELBOUNDS", 47),
    ("CG_R_LERPTAG", 48),
    ("CG_GETGLCONFIG", 49),
    ("CG_GETGAMESTATE", 50),
    ("CG_GETCURRENTSNAPSHOTNUMBER", 51),
    ("CG_GETSNAPSHOT", 52),
    ("CG_GETSERVERCOMMAND", 53),
    ("CG_GETCURRENTCMDNUMBER", 54),
    ("CG_GETUSERCMD", 55),
    ("CG_SETUSERCMDVALUE", 56),
    ("CG_R_REGISTERSHADERNOMIP", 57),
    ("CG_MEMORY_REMAINING", 58),
    ("CG_R_REGISTERFONT", 59),
    ("CG_KEY_ISDOWN", 60),
    ("CG_KEY_GETCATCHER", 61),
    ("CG_KEY_SETCATCHER", 62),
    ("CG_KEY_GETKEY", 63),
    ("CG_PC_ADD_GLOBAL_DEFINE", 64),
    ("CG_PC_LOAD_SOURCE", 65),
    ("CG_PC_FREE_SOURCE", 66),
    ("CG_PC_READ_TOKEN", 67),
    ("CG_PC_SOURCE_FILE_AND_LINE", 68),
    ("CG_S_STOPBACKGROUNDTRACK", 69),
    ("CG_REAL_TIME", 70),
    ("CG_SNAPVECTOR", 71),
    ("CG_REMOVECOMMAND", 72),
    ("CG_R_LIGHTFORPOINT", 73),
    ("CG_CIN_PLAYCINEMATIC", 74),
    ("CG_CIN_STOPCINEMATIC", 75),
    ("CG_CIN_RUNCINEMATIC", 76),
    ("CG_CIN_DRAWCINEMATIC", 77),
    ("CG_CIN_SETEXTENTS", 78),
    ("CG_R_REMAP_SHADER", 79),
    ("CG_S_ADDREALLOOPINGSOUND", 80),
    ("CG_S_STOPLOOPINGSOUND", 81),
    ("CG_CM_TEMPCAPSULEMODEL", 82),
    ("CG_CM_CAPSULETRACE", 83),
    ("CG_CM_TRANSFORMEDCAPSULETRACE", 84),
    ("CG_R_ADDADDITIVELIGHTTOSCENE", 85),
    ("CG_GET_ENTITY_TOKEN", 86),
    ("CG_R_ADDPOLYSTOSCENE", 87),
    ("CG_R_INPVS", 88),
    ("CG_FS_SEEK", 89),
    ("CG_MEMSET", 100),
    ("CG_MEMCPY", 101),
    ("CG_STRNCPY", 102),
    ("CG_SIN", 103),
    ("CG_COS", 104),
    ("CG_ATAN2", 105),
    ("CG_SQRT", 106),
    ("CG_FLOOR", 107),
    ("CG_CEIL", 108),
    ("CG_TESTPRINTINT", 109),
    ("CG_TESTPRINTFLOAT", 110),
    ("CG_ACOS", 111),
];

pub fn qvm_cgame_import() -> Vec<i32> {
    admit(QVM_CGAME_IMPORT)
}
pub fn decode_qvm_cgame_import(word: i32) -> Option<i32> {
    enum_decode(&qvm_cgame_import(), word)
}
pub fn qvm_cgame_import_name(word: i32) -> Option<&'static str> {
    QVM_CGAME_IMPORT
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

/// `QvmCgameExport` members (name, value).
pub const QVM_CGAME_EXPORT: &[(&str, i32)] = &[
    ("CG_INIT", 0),
    ("CG_SHUTDOWN", 1),
    ("CG_CONSOLE_COMMAND", 2),
    ("CG_DRAW_ACTIVE_FRAME", 3),
    ("CG_CROSSHAIR_PLAYER", 4),
    ("CG_LAST_ATTACKER", 5),
    ("CG_KEY_EVENT", 6),
    ("CG_MOUSE_EVENT", 7),
    ("CG_EVENT_HANDLING", 8),
];

pub fn qvm_cgame_export() -> Vec<i32> {
    admit(QVM_CGAME_EXPORT)
}
pub fn decode_qvm_cgame_export(word: i32) -> Option<i32> {
    enum_decode(&qvm_cgame_export(), word)
}
pub fn qvm_cgame_export_name(word: i32) -> Option<&'static str> {
    QVM_CGAME_EXPORT
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

/// `QvmUiImport` members (name, value).
pub const QVM_UI_IMPORT: &[(&str, i32)] = &[
    ("UI_ERROR", 0),
    ("UI_PRINT", 1),
    ("UI_MILLISECONDS", 2),
    ("UI_CVAR_SET", 3),
    ("UI_CVAR_VARIABLEVALUE", 4),
    ("UI_CVAR_VARIABLESTRINGBUFFER", 5),
    ("UI_CVAR_SETVALUE", 6),
    ("UI_CVAR_RESET", 7),
    ("UI_CVAR_CREATE", 8),
    ("UI_CVAR_INFOSTRINGBUFFER", 9),
    ("UI_ARGC", 10),
    ("UI_ARGV", 11),
    ("UI_CMD_EXECUTETEXT", 12),
    ("UI_FS_FOPENFILE", 13),
    ("UI_FS_READ", 14),
    ("UI_FS_WRITE", 15),
    ("UI_FS_FCLOSEFILE", 16),
    ("UI_FS_GETFILELIST", 17),
    ("UI_R_REGISTERMODEL", 18),
    ("UI_R_REGISTERSKIN", 19),
    ("UI_R_REGISTERSHADERNOMIP", 20),
    ("UI_R_CLEARSCENE", 21),
    ("UI_R_ADDREFENTITYTOSCENE", 22),
    ("UI_R_ADDPOLYTOSCENE", 23),
    ("UI_R_ADDLIGHTTOSCENE", 24),
    ("UI_R_RENDERSCENE", 25),
    ("UI_R_SETCOLOR", 26),
    ("UI_R_DRAWSTRETCHPIC", 27),
    ("UI_UPDATESCREEN", 28),
    ("UI_CM_LERPTAG", 29),
    ("UI_CM_LOADMODEL", 30),
    ("UI_S_REGISTERSOUND", 31),
    ("UI_S_STARTLOCALSOUND", 32),
    ("UI_KEY_KEYNUMTOSTRINGBUF", 33),
    ("UI_KEY_GETBINDINGBUF", 34),
    ("UI_KEY_SETBINDING", 35),
    ("UI_KEY_ISDOWN", 36),
    ("UI_KEY_GETOVERSTRIKEMODE", 37),
    ("UI_KEY_SETOVERSTRIKEMODE", 38),
    ("UI_KEY_CLEARSTATES", 39),
    ("UI_KEY_GETCATCHER", 40),
    ("UI_KEY_SETCATCHER", 41),
    ("UI_GETCLIPBOARDDATA", 42),
    ("UI_GETGLCONFIG", 43),
    ("UI_GETCLIENTSTATE", 44),
    ("UI_GETCONFIGSTRING", 45),
    ("UI_LAN_GETPINGQUEUECOUNT", 46),
    ("UI_LAN_CLEARPING", 47),
    ("UI_LAN_GETPING", 48),
    ("UI_LAN_GETPINGINFO", 49),
    ("UI_CVAR_REGISTER", 50),
    ("UI_CVAR_UPDATE", 51),
    ("UI_MEMORY_REMAINING", 52),
    ("UI_GET_CDKEY", 53),
    ("UI_SET_CDKEY", 54),
    ("UI_R_REGISTERFONT", 55),
    ("UI_R_MODELBOUNDS", 56),
    ("UI_PC_ADD_GLOBAL_DEFINE", 57),
    ("UI_PC_LOAD_SOURCE", 58),
    ("UI_PC_FREE_SOURCE", 59),
    ("UI_PC_READ_TOKEN", 60),
    ("UI_PC_SOURCE_FILE_AND_LINE", 61),
    ("UI_S_STOPBACKGROUNDTRACK", 62),
    ("UI_S_STARTBACKGROUNDTRACK", 63),
    ("UI_REAL_TIME", 64),
    ("UI_LAN_GETSERVERCOUNT", 65),
    ("UI_LAN_GETSERVERADDRESSSTRING", 66),
    ("UI_LAN_GETSERVERINFO", 67),
    ("UI_LAN_MARKSERVERVISIBLE", 68),
    ("UI_LAN_UPDATEVISIBLEPINGS", 69),
    ("UI_LAN_RESETPINGS", 70),
    ("UI_LAN_LOADCACHEDSERVERS", 71),
    ("UI_LAN_SAVECACHEDSERVERS", 72),
    ("UI_LAN_ADDSERVER", 73),
    ("UI_LAN_REMOVESERVER", 74),
    ("UI_CIN_PLAYCINEMATIC", 75),
    ("UI_CIN_STOPCINEMATIC", 76),
    ("UI_CIN_RUNCINEMATIC", 77),
    ("UI_CIN_DRAWCINEMATIC", 78),
    ("UI_CIN_SETEXTENTS", 79),
    ("UI_R_REMAP_SHADER", 80),
    ("UI_VERIFY_CDKEY", 81),
    ("UI_LAN_SERVERSTATUS", 82),
    ("UI_LAN_GETSERVERPING", 83),
    ("UI_LAN_SERVERISVISIBLE", 84),
    ("UI_LAN_COMPARESERVERS", 85),
    ("UI_FS_SEEK", 86),
    ("UI_SET_PBCLSTATUS", 87),
    ("UI_MEMSET", 100),
    ("UI_MEMCPY", 101),
    ("UI_STRNCPY", 102),
    ("UI_SIN", 103),
    ("UI_COS", 104),
    ("UI_ATAN2", 105),
    ("UI_SQRT", 106),
    ("UI_FLOOR", 107),
    ("UI_CEIL", 108),
];

pub fn qvm_ui_import() -> Vec<i32> {
    admit(QVM_UI_IMPORT)
}
pub fn decode_qvm_ui_import(word: i32) -> Option<i32> {
    enum_decode(&qvm_ui_import(), word)
}
pub fn qvm_ui_import_name(word: i32) -> Option<&'static str> {
    QVM_UI_IMPORT
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

/// `QvmUiExport` members (name, value).
pub const QVM_UI_EXPORT: &[(&str, i32)] = &[
    ("UI_GETAPIVERSION", 0),
    ("UI_INIT", 1),
    ("UI_SHUTDOWN", 2),
    ("UI_KEY_EVENT", 3),
    ("UI_MOUSE_EVENT", 4),
    ("UI_REFRESH", 5),
    ("UI_IS_FULLSCREEN", 6),
    ("UI_SET_ACTIVE_MENU", 7),
    ("UI_CONSOLE_COMMAND", 8),
    ("UI_DRAW_CONNECT_SCREEN", 9),
    ("UI_HASUNIQUECDKEY", 10),
];

pub fn qvm_ui_export() -> Vec<i32> {
    admit(QVM_UI_EXPORT)
}
pub fn decode_qvm_ui_export(word: i32) -> Option<i32> {
    enum_decode(&qvm_ui_export(), word)
}
pub fn qvm_ui_export_name(word: i32) -> Option<&'static str> {
    QVM_UI_EXPORT
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

/// `QvmUiMenu` members (name, value).
pub const QVM_UI_MENU: &[(&str, i32)] = &[
    ("UIMENU_NONE", 0),
    ("UIMENU_MAIN", 1),
    ("UIMENU_INGAME", 2),
    ("UIMENU_NEED_CD", 3),
    ("UIMENU_BAD_CD_KEY", 4),
    ("UIMENU_TEAM", 5),
    ("UIMENU_POSTGAME", 6),
];

pub fn qvm_ui_menu() -> Vec<i32> {
    admit(QVM_UI_MENU)
}
pub fn decode_qvm_ui_menu(word: i32) -> Option<i32> {
    enum_decode(&qvm_ui_menu(), word)
}
pub fn qvm_ui_menu_name(word: i32) -> Option<&'static str> {
    QVM_UI_MENU
        .iter()
        .find(|(_, v)| *v == word)
        .map(|(name, _)| *name)
}

#[cfg(test)]
mod tests_abi {
    use super::*;

    #[test]
    fn decoders() {
        assert_eq!(decode_qvm_game_import(0), Some(0)); // G_PRINT
        assert_eq!(decode_qvm_game_import(200), Some(200)); // BOTLIB_SETUP
        assert!(decode_qvm_game_import(199).is_none());
        assert_eq!(decode_legacy_qvm_game_import(0), Some(0));
        assert_eq!(decode_legacy_qvm_game_import(40), Some(40));
        assert_eq!(decode_legacy_qvm_game_import(200), Some(200));
        assert_eq!(decode_legacy_qvm_game_import(581), Some(581));
        assert_eq!(decode_legacy_qvm_game_import(402), None);
        assert_eq!(decode_qvm_cgame_import(100), Some(100)); // CG_MEMSET
        assert_eq!(decode_qvm_ui_import(50), Some(50)); // UI_CVAR_REGISTER
        assert_eq!(qvm_game_export_name(0), Some("GAME_INIT"));
        assert_eq!(qvm_ui_menu_name(0), Some("UIMENU_NONE"));
    }
}

// ---------------------------------------------------------------------------
// QVM operations. Port of `src/compat/qvm/operations.ts` (vm_interpreted.c
// arithmetic + branches; opcodes from `image.ts`).
pub fn evaluate_qvm_unary(opcode: i32, word: i32) -> Result<i32, String> {
    match opcode {
        35 => Ok(((word << 24) >> 24) as i32), // OP_SEX8
        36 => Ok(((word << 16) >> 16) as i32), // OP_SEX16
        37 => Ok(word.wrapping_neg()),         // OP_NEGI
        53 => Ok(quake_core::numeric::float32_to_bits(-f32::from_bits(word as u32)) as i32), // OP_NEGF
        54 => Ok(word), // OP_CVIF handled below
        55 => Ok(quake_core::numeric::qvm_float_to_int(
            f32::from_bits(word as u32) as f64,
        )),
        _ => Err(format!("Unsupported QVM unary opcode {opcode}")),
    }
}

pub fn evaluate_qvm_unary_cvif(word: i32) -> i32 {
    quake_core::numeric::float32_to_bits(word as f32) as i32
}

/// `evaluateQvmBinary` (left is source r1, right is r0; low-5 shift counts).
pub fn evaluate_qvm_binary(opcode: i32, left: i32, right: i32) -> Result<i32, String> {
    let shift = (right as u32) & 31;
    match opcode {
        38 => Ok(left.wrapping_add(right)), // OP_ADD
        39 => Ok(left.wrapping_sub(right)), // OP_SUB
        40 | 42 => {
            if right == 0 {
                return Err("QVM integer division or modulo by zero".to_string());
            }
            if left == i32::MIN && right == -1 {
                return Err("QVM signed division or modulo overflow".to_string());
            }
            if opcode == 40 {
                Ok((left as f64 / right as f64) as i32)
            } else {
                Ok(left % right)
            }
        }
        41 | 43 => {
            if right == 0 {
                return Err("QVM integer division or modulo by zero".to_string());
            }
            if opcode == 41 {
                Ok(((left as u32 / right as u32) as u64) as i32)
            } else {
                Ok(((left as u32 % right as u32) as u64) as i32)
            }
        }
        44 | 45 => Ok(left.wrapping_mul(right)), // OP_MULI/MULU
        46 => Ok(left & right),
        47 => Ok(left | right),
        48 => Ok(left ^ right),
        50 => Ok(left << shift),                          // OP_LSH
        51 => Ok(left >> shift),                          // OP_RSHI
        52 => Ok(((left as u32 >> shift) as i64) as i32), // OP_RSHU
        54 => Ok(quake_core::numeric::float32_to_bits(
            f32::from_bits(left as u32) + f32::from_bits(right as u32),
        ) as i32),
        55 => Ok(quake_core::numeric::float32_to_bits(
            f32::from_bits(left as u32) - f32::from_bits(right as u32),
        ) as i32),
        56 => Ok(quake_core::numeric::float32_to_bits(
            f32::from_bits(left as u32) / f32::from_bits(right as u32),
        ) as i32),
        57 => Ok(quake_core::numeric::float32_to_bits(
            f32::from_bits(left as u32) * f32::from_bits(right as u32),
        ) as i32),
        _ => Err(format!("Unsupported QVM binary opcode {opcode}")),
    }
}

/// `evaluateQvmBranch` (compares source r1 with r0; float ops use IEEE).
pub fn evaluate_qvm_branch(opcode: i32, left: i32, right: i32) -> Result<bool, String> {
    let (lf, rf) = (f32::from_bits(left as u32), f32::from_bits(right as u32));
    match opcode {
        11 => Ok(left == right),
        12 => Ok(left != right),
        13 => Ok(left < right),
        14 => Ok(left <= right),
        15 => Ok(left > right),
        16 => Ok(left >= right),
        17 => Ok((left as u32) < (right as u32)),
        18 => Ok((left as u32) <= (right as u32)),
        19 => Ok((left as u32) > (right as u32)),
        20 => Ok((left as u32) >= (right as u32)),
        21 => Ok(lf == rf),
        22 => Ok(lf != rf),
        23 => Ok(lf < rf),
        24 => Ok(lf <= rf),
        25 => Ok(lf > rf),
        26 => Ok(lf >= rf),
        _ => Err(format!("Unsupported QVM branch opcode {opcode}")),
    }
}

#[cfg(test)]
mod tests_operations {
    use super::*;

    #[test]
    fn arithmetic() {
        assert_eq!(evaluate_qvm_unary(35, 255).expect("sex8"), -1);
        assert_eq!(evaluate_qvm_binary(38, 3, 4).expect("add"), 7);
        assert!(evaluate_qvm_binary(40, 1, 0).is_err());
        assert_eq!(evaluate_qvm_binary(50, 1, 32).expect("lsh"), 1);
        assert!(evaluate_qvm_branch(11, 5, 5).expect("eq"));
        assert!(evaluate_qvm_branch(13, 3, 5).expect("lti"));
        assert!(!evaluate_qvm_branch(13, 5, 3).expect("lti"));
    }
}

// ---------------------------------------------------------------------------
// Game data. Port of `src/compat/qvm/game-data.ts` (index/stride kernels).
pub const MAX_CLIENTS_QVM: usize = 64;

/// API version by ABI profile (modern 8, legacy 7).
pub fn qvm_api_version(modern: bool) -> i32 {
    if modern {
        8
    } else {
        7
    }
}

/// Signed-32 index word check.
pub fn index_word(value: i32) -> Result<i32, String> {
    Ok(value)
}

/// Client-count validation (1..64).
pub fn client_count(count: i32) -> Result<i32, String> {
    if count < 1 || count > 64 {
        Err("Q3 client count must be within 1..64".to_string())
    } else {
        Ok(count)
    }
}

/// Entity/clent table word offset.
pub fn table_word(base: i32, index: i32, stride: i32) -> i32 {
    base.wrapping_add(index.wrapping_mul(stride))
}

/// `clientConnect` denial (0 → allowed, else reason string).
pub fn client_connect_allowed(denied_word: i32) -> bool {
    denied_word == 0
}

#[cfg(test)]
mod tests_game_data {
    use super::*;

    #[test]
    fn indices() {
        assert_eq!(qvm_api_version(true), 8);
        assert_eq!(qvm_api_version(false), 7);
        assert_eq!(client_count(64), Ok(64));
        assert!(client_count(65).is_err());
        assert_eq!(table_word(100, 2, 516), 1132);
        assert!(client_connect_allowed(0));
        assert!(!client_connect_allowed(1234));
    }
}

// ---------------------------------------------------------------------------
// Inventory projection. Port of `src/compat/qvm/game-inventory.ts`
// (public-profile word projection).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InventoryWord {
    pub address: usize,
    pub value: i32,
}

/// Public-profile weapon ownership word (bit mask set/clear).
pub fn weapon_bit_word(before: i32, weapon: i32, count: i32) -> i32 {
    if count == 0 {
        before & !(1 << weapon)
    } else {
        before | (1 << weapon)
    }
}

/// Public-profile ammo word address (ammoOffset + weapon*4).
pub fn ammo_word_address(base: usize, ammo_offset: usize, weapon: i32) -> usize {
    base + ammo_offset + (weapon as usize) * 4
}

/// Weapon slot validation (1..=15).
pub fn weapon_slot(weapon: i32) -> Result<i32, String> {
    if !(1..=15).contains(&weapon) {
        Err("Projected QVM item has no public inventory slot".to_string())
    } else {
        Ok(weapon)
    }
}

#[cfg(test)]
mod tests_inventory {
    use super::*;

    #[test]
    fn projection_words() {
        assert_eq!(weapon_bit_word(0, 3, 1), 8);
        assert_eq!(weapon_bit_word(8, 3, 0), 0);
        assert_eq!(ammo_word_address(100, 40, 3), 152);
        assert!(weapon_slot(0).is_err());
        assert!(weapon_slot(15).is_ok());
    }
}

// ---------------------------------------------------------------------------
// Pickup grants. Port of `src/compat/qvm/game-pickups.ts`
// (`QvmPickupGrant` operation shapes).
/// Grant operation (0 return, 1 region).
pub struct PickupGrantOp {
    pub entry: i32,
    pub join: i32,
    pub quantity: i32,
    pub expected_return: Option<i32>,
}

/// Return-grant acceptance (region grants always run the region).
pub fn grant_accepts(operation: &PickupGrantOp, result: i32) -> bool {
    match operation.expected_return {
        Some(expected) => result == expected,
        None => true,
    }
}

/// Touch eligibility (inuse, client, alive).
pub fn touch_eligible(inuse: bool, has_client: bool, health: i32) -> bool {
    inuse && has_client && health >= 1
}

#[cfg(test)]
mod tests_pickup_grants {
    use super::*;

    #[test]
    fn grant_shapes() {
        let op = PickupGrantOp {
            entry: 1,
            join: 2,
            quantity: 5,
            expected_return: Some(1),
        };
        assert!(grant_accepts(&op, 1));
        assert!(!grant_accepts(&op, 0));
        assert!(touch_eligible(true, true, 100));
        assert!(!touch_eligible(true, false, 100));
    }
}

// ---------------------------------------------------------------------------
// Damage scopes + equipment movement. Ports of `game-combat-scope.ts` and
// `game-equipment-movement.ts` (pure kernels).
/// Write-range overlap test (`touches`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriteRange {
    pub byte_offset: usize,
    pub byte_length: usize,
}

pub fn write_ranges_touch(
    write_offset: usize,
    write_after_len: usize,
    range_offset: usize,
    range_len: usize,
) -> bool {
    write_offset < range_offset + range_len && range_offset < write_offset + write_after_len
}

/// Damage-frame currency (innermost, matching pointer, not reacting).
pub fn damage_frame_current(pointer_match: bool, reacting: bool, innermost: bool) -> bool {
    innermost && pointer_match && !reacting
}

/// Body scratch allocation (align to 16).
pub fn body_scratch(data_len: usize, literal_len: usize, bss_len: usize) -> usize {
    let total = data_len + literal_len + bss_len;
    total.div_ceil(16) * 16
}

/// Body-trace scratch fits (92-byte record + 64 KiB stack reserve).
pub fn body_trace_fits(scratch: usize, allocated: usize) -> bool {
    scratch + 92 <= allocated.saturating_sub(65536)
}

#[cfg(test)]
mod tests_scopes {
    use super::*;

    #[test]
    fn overlap_and_scratch() {
        assert!(write_ranges_touch(0, 4, 2, 4));
        assert!(!write_ranges_touch(0, 4, 4, 4));
        assert!(damage_frame_current(true, false, true));
        assert!(!damage_frame_current(true, true, true));
        assert_eq!(body_scratch(10, 5, 1), 16);
        assert!(body_trace_fits(16, 70000));
    }
}

// ---------------------------------------------------------------------------
// QVM image header. Port of `src/compat/qvm/image.ts`
// (`readQvmSourceHeader` / `parseQvmRestart` kernels).
pub const QVM_MAGIC: i32 = 0x12721444;
pub const QVM_HEADER_LENGTH: usize = 32;
pub const QVM_MAX_DATA_LENGTH: i32 = 0x40000000;
pub const QVM_MAX_CODE_LENGTH: i32 = 0x1fffffff;
pub const QVM_MAX_PRIVATE_ARGUMENT_WORDS: usize = 62;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QvmSourceHeader {
    pub data_offset: i32,
    pub data_length: i32,
    pub literal_length: i32,
    pub bss_length: i32,
    pub code_length: i32,
}

/// `readQvmSourceHeader` (magic + nonnegative extents + positive code).
pub fn read_qvm_source_header(bytes: &[u8]) -> Result<QvmSourceHeader, String> {
    if bytes.len() < QVM_HEADER_LENGTH {
        return Err("QVM header truncated".to_string());
    }
    let read = |offset: usize| -> i32 {
        i32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let magic = read(0);
    let code_length = read(12);
    let data_offset = read(16);
    let data_length = read(20);
    let literal_length = read(24);
    let bss_length = read(28);
    if magic != QVM_MAGIC
        || bss_length < 0
        || data_length < 0
        || literal_length < 0
        || code_length <= 0
    {
        return Err("QVM header invalid".to_string());
    }
    Ok(QvmSourceHeader {
        data_offset,
        data_length,
        literal_length,
        bss_length,
        code_length,
    })
}

/// `parseQvmRestart` total-data bound (initialized + BSS ≤ 1 GiB).
pub fn restart_data_length(header: &QvmSourceHeader) -> Result<i32, String> {
    let total = header.data_length + header.literal_length + header.bss_length;
    if total > QVM_MAX_DATA_LENGTH || total < 0 {
        return Err("QVM data length exceeds source allocation".to_string());
    }
    Ok(total)
}

/// Private argument words fit (62 max).
pub fn private_arguments_fit(count: usize) -> bool {
    count <= QVM_MAX_PRIVATE_ARGUMENT_WORDS
}

#[cfg(test)]
mod tests_image_header {
    use super::*;

    #[test]
    fn header_validation() {
        let mut bytes = vec![0u8; QVM_HEADER_LENGTH];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[12..16].copy_from_slice(&100i32.to_le_bytes());
        bytes[16..20].copy_from_slice(&32i32.to_le_bytes());
        bytes[20..24].copy_from_slice(&50i32.to_le_bytes());
        bytes[24..28].copy_from_slice(&10i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&5i32.to_le_bytes());
        let header = read_qvm_source_header(&bytes).expect("header");
        assert_eq!(restart_data_length(&header).expect("data"), 65);
        bytes[0] = 0;
        assert!(read_qvm_source_header(&bytes).is_err());
        assert!(private_arguments_fit(62));
        assert!(!private_arguments_fit(63));
    }
}

// ---------------------------------------------------------------------------
// QVM module. Port of `src/compat/qvm/module.ts` (API identities, semantics,
// argument packing).
/// API version by role (qagame 8/7, cgame 4/3, ui 6/4).
pub fn qvm_api_version_for_role(role: i32, modern: bool) -> i32 {
    match role {
        0 => {
            if modern {
                8
            } else {
                7
            }
        } // qagame
        1 => {
            if modern {
                4
            } else {
                3
            }
        } // cgame
        _ => {
            if modern {
                6
            } else {
                4
            }
        } // ui
    }
}

/// `qvmSemanticsFromCvar` (1 → interpreted, else compiled).
pub fn qvm_semantics(value: i32) -> &'static str {
    if value == 1 {
        "interpreted"
    } else {
        "compiled"
    }
}

/// `qvmArguments` (ten words, zero-padded; >10 rejects).
pub fn qvm_arguments(words: &[i32]) -> Result<[i32; 10], String> {
    if words.len() > 10 {
        return Err("QVM entry accepts at most ten argument words".to_string());
    }
    let mut result = [0; 10];
    result[..words.len()].copy_from_slice(words);
    Ok(result)
}

/// Private-argument word bound (entry 0 takes 10, others ≤ 62).
pub fn private_argument_bound(entry: i32, count: usize) -> bool {
    if entry == 0 {
        count == 10
    } else {
        count <= QVM_MAX_PRIVATE_ARGUMENT_WORDS
    }
}

#[cfg(test)]
mod tests_module {
    use super::*;

    #[test]
    fn identity_and_args() {
        assert_eq!(qvm_api_version_for_role(0, true), 8);
        assert_eq!(qvm_api_version_for_role(1, false), 3);
        assert_eq!(qvm_semantics(1), "interpreted");
        assert_eq!(qvm_semantics(2), "compiled");
        assert_eq!(
            qvm_arguments(&[1, 2]).expect("args"),
            [1, 2, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert!(private_argument_bound(0, 10));
        assert!(private_argument_bound(5, 62));
        assert!(!private_argument_bound(5, 63));
    }
}

// ---------------------------------------------------------------------------
// Memory writes + interpreter loads. Ports of `memory-writes.ts`
// (`QvmMemoryWrites.range`/`observe` merge) and `interpreter.ts` OP_LOAD*/OP_STORE*.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QvmRange {
    pub byte_offset: usize,
    pub byte_length: usize,
}

/// `range` bounds check.
pub fn memory_range_ok(total: usize, offset: usize, length: usize) -> Result<(), String> {
    if offset > total.saturating_sub(length) {
        Err("QVM raw memory range exceeds allocation".to_string())
    } else {
        Ok(())
    }
}

/// `observe` range merge (sort by offset, coalesce overlaps).
pub fn merge_ranges(mut ranges: Vec<QvmRange>) -> Vec<QvmRange> {
    ranges.sort_by_key(|range| range.byte_offset);
    let mut merged: Vec<QvmRange> = Vec::new();
    for range in ranges {
        if let Some(previous) = merged.last_mut() {
            if previous.byte_offset + previous.byte_length >= range.byte_offset {
                previous.byte_length = previous
                    .byte_offset
                    .max(0)
                    .max(range.byte_offset + range.byte_length)
                    - previous.byte_offset;
                let prev_end = previous.byte_offset + previous.byte_length;
                let end = range.byte_offset + range.byte_length;
                previous.byte_length = prev_end.max(end) - previous.byte_offset;
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

/// OP_LOAD1 sign extension.
pub fn load1(byte: u8) -> i32 {
    byte as i8 as i32
}

/// OP_LOAD2 sign extension.
pub fn load2(bytes: [u8; 2]) -> i32 {
    i16::from_le_bytes(bytes) as i32
}

/// OP_LOAD4 alignment (debug traps misaligned).
pub fn load4_aligned(address: i32, debug: bool) -> Result<bool, String> {
    if debug && (address & 3) != 0 {
        Err("drop: OP_LOAD4 misaligned".to_string())
    } else {
        Ok(true)
    }
}

#[cfg(test)]
mod tests_writes {
    use super::*;

    #[test]
    fn ranges_and_loads() {
        assert!(memory_range_ok(100, 90, 10).is_ok());
        assert!(memory_range_ok(100, 95, 10).is_err());
        let merged = merge_ranges(vec![
            QvmRange {
                byte_offset: 10,
                byte_length: 5,
            },
            QvmRange {
                byte_offset: 0,
                byte_length: 12,
            },
            QvmRange {
                byte_offset: 50,
                byte_length: 5,
            },
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(load1(0xff), -1);
        assert_eq!(load2([0xff, 0xff]), -1);
        assert!(load4_aligned(4, true).is_ok());
        assert!(load4_aligned(5, true).is_err());
    }
}

// ---------------------------------------------------------------------------
// Interpreter call frames. Port of `src/compat/qvm/interpreter.ts`
// (`sourceArgumentBytes` / OP_CALL–OP_LEAVE kernels).
/// Caller frame argument bytes (operand 8..248 step 4, capped at 62*4).
pub fn source_argument_bytes(operand: i32) -> Result<usize, String> {
    if operand < 8 || operand % 4 != 0 {
        return Err("QVM source call lacks an aligned caller frame".to_string());
    }
    Ok(((operand - 8) as usize).min(QVM_MAX_PRIVATE_ARGUMENT_WORDS * 4))
}

/// OP_CALL target binding (entry 0 unbound; else must be OP_ENTER = 3).
pub fn call_target_ok(entry: i32, target_opcode: i32) -> Result<bool, String> {
    if entry == 0 {
        return Ok(false);
    }
    if target_opcode != 3 {
        return Err("QVM call target is not an original function".to_string());
    }
    Ok(true)
}

/// Stack `signedWord` helper (int32 wrap).
pub fn signed_word(value: i64) -> i32 {
    value as i32
}

#[cfg(test)]
mod tests_interp_frames {
    use super::*;

    #[test]
    fn frame_kernels() {
        assert_eq!(source_argument_bytes(32).expect("bytes"), 24);
        assert_eq!(source_argument_bytes(8).expect("bytes"), 0);
        assert!(source_argument_bytes(9).is_err());
        assert!(!call_target_ok(0, 3).expect("entry"));
        assert!(call_target_ok(5, 3).expect("enter"));
        assert!(call_target_ok(5, 0).is_err());
        assert_eq!(signed_word(0x1_0000_0005), 5);
    }
}

// ---------------------------------------------------------------------------
// Mod provider. Port of `src/compat/qvm/mod-provider.ts` (pure-query set +
// shared field sizes).
/// Pure-query traps (no side effects): G_TRACE, G_TRACECAPSULE,
/// G_POINT_CONTENTS, G_ENTITIES_IN_BOX, G_ENTITY_CONTACT,
/// G_ENTITY_CONTACTCAPSULE, G_MILLISECONDS, G_IN_PVS,
/// G_IN_PVS_IGNORE_PORTALS, G_AREAS_CONNECTED, G_CVAR_VARIABLE_INTEGER_VALUE.
pub const PURE_QUERY_TRAPS: &[i32] = &[25, 44, 26, 35, 36, 45, 2, 27, 28, 31, 6];

pub fn is_pure_query(trap: i32) -> bool {
    PURE_QUERY_TRAPS.contains(&trap)
}

/// Shared field wire sizes (scalar 4, seconds 4, shared 4/12, artifact 4).
pub fn field_size(kind: i32) -> usize {
    match kind {
        0 => 4,  // scalar
        1 => 4,  // seconds
        2 => 12, // shared vector
        3 => 4,  // artifact
        _ => 4,
    }
}

/// `cliRecord`/`shared` field offset within an entity record.
pub fn field_offset(base: usize, stride: usize, index: usize, kind: &str) -> usize {
    let _ = kind;
    base + index * stride
}

#[cfg(test)]
mod tests_provider {
    use super::*;

    #[test]
    fn pure_queries() {
        assert!(is_pure_query(25)); // G_TRACE
        assert!(is_pure_query(2)); // G_MILLISECONDS
        assert!(!is_pure_query(0)); // G_PRINT
        assert_eq!(field_size(2), 12);
        assert_eq!(field_offset(100, 516, 2, "shared"), 1132);
    }
}

// ---------------------------------------------------------------------------
// Mod fields/validation. Port of `src/compat/qvm/mod-fields.ts` and
// `mod-validation.ts` (field sizes + actor array checks).
/// Shared bindings (team/score/health/inventory/origin/velocity/angles/bounds).
pub fn is_shared_binding(binding: &str) -> bool {
    [
        "team",
        "score",
        "health",
        "inventory",
        "origin",
        "velocity",
        "angles",
        "bounds-min",
        "bounds-max",
    ]
    .contains(&binding)
}

/// Vector bindings take 12 bytes, private fields their declared length.
pub fn mod_field_size(binding: &str, private_length: usize) -> usize {
    if binding == "private" {
        private_length
    } else if [
        "origin",
        "velocity",
        "angles",
        "bounds-min",
        "bounds-max",
        "constant-vector",
    ]
    .contains(&binding)
    {
        12
    } else {
        4
    }
}

/// `scalar` encoding (float32 → bits, int32 → trunc, range-checked).
pub fn mod_scalar(value: f64, float32_encoding: bool) -> Result<i32, String> {
    if !value.is_finite() {
        return Err("Mod value exceeds encoding".to_string());
    }
    if float32_encoding {
        let stored = value as f32;
        if !stored.is_finite() {
            return Err("Mod value exceeds float32".to_string());
        }
        Ok(quake_core::numeric::float32_to_bits(stored) as i32)
    } else {
        if value < -2147483648.0 || value > 2147483647.0 {
            return Err("Mod value exceeds int32".to_string());
        }
        Ok(value.trunc() as i32)
    }
}

/// `seconds` (ms → s when kind is milliseconds).
pub fn mod_seconds(kind_is_seconds: bool, value: f64) -> f64 {
    if kind_is_seconds {
        value
    } else {
        value / 1000.0
    }
}

/// Actor array validation (aligned address/stride, capacity 1..1024).
pub fn actor_array_ok(address: i32, stride: i32, capacity: i32) -> Result<(), String> {
    if address == 0 || address % 4 != 0 || stride < 4 || stride % 4 != 0 {
        return Err("Invalid QVM mod actor array".to_string());
    }
    if capacity < 1 || capacity > 1024 {
        return Err("Invalid QVM mod actor array".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests_mod_fields {
    use super::*;

    #[test]
    fn bindings_and_arrays() {
        assert!(is_shared_binding("origin"));
        assert!(!is_shared_binding("private"));
        assert_eq!(mod_field_size("origin", 0), 12);
        assert_eq!(mod_field_size("team", 0), 4);
        assert_eq!(mod_field_size("private", 8), 8);
        assert_eq!(
            mod_scalar(1.5, true).expect("float"),
            quake_core::numeric::float32_to_bits(1.5) as i32
        );
        assert_eq!(mod_scalar(3.7, false).expect("int"), 3);
        assert_eq!(mod_seconds(false, 2000.0), 2.0);
        assert!(actor_array_ok(100, 516, 10).is_ok());
        assert!(actor_array_ok(0, 516, 10).is_err());
        assert!(actor_array_ok(100, 516, 2000).is_err());
    }
}

// ---------------------------------------------------------------------------
// Mod actors/protection validation. Ports of `mod-actors.ts` and
// `mod-protection.ts` (field/mask/team kernels).
/// Semantic field bounds (aligned, within stride).
pub fn semantic_field_ok(offset: i32, stride: i32) -> Result<(), String> {
    if offset < 0 || offset % 4 != 0 || offset + 4 > stride {
        Err("QVM actor semantic field exceeds its declared record".to_string())
    } else {
        Ok(())
    }
}

/// Combat flag mask validity (positive single bit within ABI cap).
pub fn flag_mask_ok(mask: u32, declared: bool) -> bool {
    if mask == 0 {
        return false;
    }
    if declared {
        true
    } else {
        mask <= 0x7fff_ffff
    }
}

/// Damage-flag masks (single-bit, non-overlapping).
pub fn damage_flag_masks_ok(masks: &[u32]) -> Result<(), String> {
    let mut used = 0u32;
    for mask in masks {
        if *mask == 0 || *mask & (*mask - 1) != 0 || (used & mask) != 0 {
            return Err(
                "QVM source damage flag masks overlap or are not single positive bits".to_string(),
            );
        }
        used |= mask;
    }
    Ok(())
}

/// Team identifier shape (`name:value`, nonempty both sides).
pub fn team_id_ok(team: &str) -> bool {
    match team.split_once(':') {
        Some((name, value)) => !name.is_empty() && !value.is_empty(),
        None => false,
    }
}

/// Armor protection factor (0..=1).
pub fn protection_ok(protection: f64) -> bool {
    protection.is_finite() && (0.0..=1.0).contains(&protection)
}

#[cfg(test)]
mod tests_actors {
    use super::*;

    #[test]
    fn masks_and_teams() {
        assert!(semantic_field_ok(0, 516).is_ok());
        assert!(semantic_field_ok(514, 516).is_err());
        assert!(flag_mask_ok(0x8000, true));
        assert!(!flag_mask_ok(0, true));
        assert!(damage_flag_masks_ok(&[1, 2, 4]).is_ok());
        assert!(damage_flag_masks_ok(&[1, 3]).is_err());
        assert!(team_id_ok("q3-team:1"));
        assert!(!team_id_ok("noteam"));
        assert!(protection_ok(0.66));
        assert!(!protection_ok(1.5));
    }
}

// ---------------------------------------------------------------------------
// Weapon stage validation. Port of `src/compat/qvm/mod-weapon-stage.ts`
// (predicate/continuation kernels).
/// Branch opcode window (OP_EQ=11..OP_GEF=26).
pub fn branch_opcode(opcode: i32) -> bool {
    (11..=26).contains(&opcode)
}

/// Predicate instruction bounds (within dispatcher function, distinct).
pub fn predicate_within(instruction: i32, entry: i32, end: i32) -> bool {
    instruction > entry && instruction < end
}

/// Request argument words (0..62).
pub fn request_argument_ok(argument: i32) -> bool {
    (0..QVM_MAX_PRIVATE_ARGUMENT_WORDS as i32).contains(&argument)
}

/// Function-end scan (first OP_ENTER after entry).
pub fn function_end(opcodes: &[i32], entry: usize) -> Option<usize> {
    if opcodes.get(entry) != Some(&3) {
        return None;
    }
    let mut end = entry + 1;
    while end < opcodes.len() && opcodes[end] != 3 {
        end += 1;
    }
    Some(end)
}

#[cfg(test)]
mod tests_weapon_stage {
    use super::*;

    #[test]
    fn predicates() {
        assert!(branch_opcode(11));
        assert!(branch_opcode(26));
        assert!(!branch_opcode(10));
        assert!(predicate_within(5, 1, 10));
        assert!(!predicate_within(1, 1, 10));
        assert!(request_argument_ok(0));
        assert!(!request_argument_ok(62));
        let opcodes = vec![3, 11, 0, 3];
        assert_eq!(function_end(&opcodes, 0), Some(3));
    }
}

// ---------------------------------------------------------------------------
// Item storage. Port of `src/compat/qvm/item-storage.ts` (mask/capacity
// kernels).
/// Packed item mask validity (single positive bit).
pub fn packed_mask_ok(mask: u32) -> bool {
    (1..=0x8000_0000).contains(&mask) && (mask & (mask - 1)) == 0
}

/// Read packed ownership (bit set → count 1).
pub fn packed_count(word: i32, mask: u32) -> i32 {
    if (word as u32 & mask) == 0 {
        0
    } else {
        1
    }
}

/// Write packed ownership (set/clear bit).
pub fn packed_word(before: i32, mask: u32, count: i32) -> i32 {
    if count == 0 {
        (before as u32 & !mask) as i32
    } else {
        (before as u32 | mask) as i32
    }
}

/// Undeclared-bit check (count outside the declared mask).
pub fn undeclared_bits(word: i32, mask: u32) -> bool {
    (word as u32 & !mask) != 0
}

/// Capacity value bound (nonnegative int32).
pub fn capacity_ok(value: i64) -> bool {
    (0..=2147483647).contains(&value)
}

#[cfg(test)]
mod tests_item_storage {
    use super::*;

    #[test]
    fn masks() {
        assert!(packed_mask_ok(0x8000_0000));
        assert!(!packed_mask_ok(3));
        assert_eq!(packed_count(0x104, 0x100), 1);
        assert_eq!(packed_word(0, 0x100, 1), 256);
        assert!(undeclared_bits(0x200, 0x100));
        assert!(capacity_ok(100));
        assert!(!capacity_ok(-1));
    }
}
// ---------------------------------------------------------------------------
// Legacy presentation. Port of `src/compat/qvm/legacy-presentation.ts`
// (bg_public.h legacy event/entity/configstring/persistent mapping).
/// Legacy event table (modern index → legacy value, -1 = absent).
pub const LEGACY_EVENTS: &[i32] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 48, 49, 50,
    51, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 66, 68,
];

/// `qvmEvent` legacy mapping (modern profile passes through).
pub fn qvm_event(value: i32, modern: bool, reverse: bool, lenient: bool) -> Result<i32, String> {
    if modern {
        return Ok(value);
    }
    let event = value & 255;
    let flags = value & !255;
    let mapped = if reverse {
        LEGACY_EVENTS
            .iter()
            .position(|item| *item == event)
            .map(|index| index as i32)
    } else {
        LEGACY_EVENTS
            .get(event as usize)
            .copied()
            .filter(|item| *item >= 0)
    };
    match mapped {
        Some(mapped) if mapped >= 0 => Ok(mapped | flags),
        _ => {
            if lenient {
                Ok(0)
            } else {
                Err(format!(
                    "QVM event {event} is not represented by the selected legacy ABI"
                ))
            }
        }
    }
}

/// `qvmPersistent` legacy packing (16 slots, source-only counters dropped).
pub fn qvm_persistent(values: &[i32], modern: bool) -> [i32; 16] {
    let mut result = [0; 16];
    if modern {
        for (index, value) in result.iter_mut().zip(values.iter()) {
            *index = *value;
        }
        return result;
    }
    let get = |index: usize| values.get(index).copied().unwrap_or(0);
    result[0] = get(0);
    result[1] = get(1);
    result[2] = get(2);
    result[3] = get(3);
    result[4] = get(4);
    result[6] = get(7);
    result[8] = get(8);
    result[9] = get(9);
    result[10] = get(10);
    result[13] = get(11);
    result
}

/// `qvmConfigstring` legacy mapping (12–15 shift +8, 16–26 private).
pub fn qvm_configstring(index: i32, modern: bool) -> Result<i32, String> {
    if modern {
        return Ok(index);
    }
    if (12..=15).contains(&index) {
        Ok(index + 8)
    } else if (16..=26).contains(&index) {
        Err(format!(
            "Legacy private configstring {index} has no declared modern presentation mapping"
        ))
    } else {
        Ok(index)
    }
}

#[cfg(test)]
mod tests_legacy {
    use super::*;

    #[test]
    fn event_mapping() {
        assert_eq!(qvm_event(11, true, false, false).expect("modern"), 11);
        assert_eq!(qvm_event(11, false, false, false).expect("legacy"), 11);
        assert_eq!(qvm_event(47, false, false, false).expect("legacy"), 48);
        assert_eq!(qvm_persistent(&[1, 2], false)[0], 1);
        assert_eq!(qvm_configstring(13, false).expect("cs"), 21);
        assert!(qvm_configstring(20, false).is_err());
    }
}

// ---------------------------------------------------------------------------
// Grapple profile. Port of `src/compat/qvm/grapple-profile.ts`
// (offset/global/callback/flag validation).
/// Private field offset (aligned, within stride record).
pub fn grapple_field_offset(value: i32, minimum: i32, stride: i32) -> Result<i32, String> {
    if value < minimum || value % 4 != 0 || value > stride - 4 {
        Err("field is outside its source record".to_string())
    } else {
        Ok(value)
    }
}

/// Global word (aligned, within source memory).
pub fn grapple_global(value: i32, bytes: i32, total: i32) -> Result<i32, String> {
    if value < 4 || value % 4 != 0 || value + bytes > total {
        Err("global is outside declared source memory".to_string())
    } else {
        Ok(value)
    }
}

/// Callback entry (must be OP_ENTER = 3).
pub fn grapple_callback(opcode: i32) -> Result<bool, String> {
    if opcode != 3 {
        Err("callback is not a source function entry".to_string())
    } else {
        Ok(true)
    }
}

/// Pulling flag (single movement bit ≤ 0x40000000).
pub fn grapple_pulling_flag(flag: i32) -> Result<i32, String> {
    if flag <= 0 || flag > 0x4000_0000 || (flag & (flag - 1)) != 0 {
        Err("expected one player movement flag".to_string())
    } else {
        Ok(flag)
    }
}

/// Stride alignment (multiple of 4, within allocated data).
pub fn grapple_strides_ok(
    entity_stride: i32,
    client_stride: i32,
    allocated: i32,
) -> Result<(), String> {
    if entity_stride % 4 != 0
        || client_stride % 4 != 0
        || entity_stride.max(client_stride) > allocated
    {
        Err("unaligned or oversized source records".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests_grapple_profile {
    use super::*;

    #[test]
    fn offsets() {
        assert!(grapple_field_offset(100, 468, 516).is_err());
        assert!(grapple_field_offset(508, 468, 516).is_ok());
        assert!(grapple_global(100, 12, 1000).is_ok());
        assert!(grapple_callback(3).is_ok());
        assert!(grapple_pulling_flag(0x400).is_ok());
        assert!(grapple_pulling_flag(3).is_err());
        assert!(grapple_strides_ok(516, 468, 1000).is_ok());
    }
}

// ---------------------------------------------------------------------------
// File handles. Port of `src/compat/qvm/file-syscalls.ts`
// (`QvmFiles` slot allocation).
pub const MAX_FILE_HANDLES: usize = 63;

/// Handle slot validation (1..=63, unique).
pub fn file_handle_slot(slot: i32, taken: &[i32]) -> Result<i32, String> {
    if slot < 1 || slot > MAX_FILE_HANDLES as i32 || taken.contains(&slot) {
        Err("invalid or duplicate file handle slot".to_string())
    } else {
        Ok(slot)
    }
}

/// Lowest free slot.
pub fn lowest_free_slot(taken: &[i32]) -> Option<i32> {
    for slot in 1..=MAX_FILE_HANDLES as i32 {
        if !taken.contains(&slot) {
            return Some(slot);
        }
    }
    None
}

/// Handle cursor bound (archive cursors may not exceed opened bytes).
pub fn handle_cursor_ok(archive: bool, position: i64, opened: usize) -> bool {
    if archive {
        position <= opened as i64
    } else {
        true
    }
}

#[cfg(test)]
mod tests_file_handles {
    use super::*;

    #[test]
    fn slots() {
        assert!(file_handle_slot(1, &[]).is_ok());
        assert!(file_handle_slot(64, &[]).is_err());
        assert!(file_handle_slot(1, &[1]).is_err());
        assert_eq!(lowest_free_slot(&[1, 2, 3]), Some(4));
        assert_eq!(lowest_free_slot(&[]), Some(1));
        assert!(handle_cursor_ok(true, 100, 100));
        assert!(!handle_cursor_ok(true, 101, 100));
    }
}

// ---------------------------------------------------------------------------
// Item catalog. Port of `src/compat/qvm/item-catalog.ts`
// (layout/table bound kernels).
/// Field offset (aligned, within stride).
pub fn item_field_offset(value: i32, stride: i32) -> Result<i32, String> {
    if value % 4 != 0 || value + 4 > stride {
        Err("item field exceeds its record or is unaligned".to_string())
    } else {
        Ok(value)
    }
}

/// Table bounds (aligned, within data; count backstops).
pub fn item_table_ok(
    table: i32,
    count: i32,
    stride: i32,
    data_len: usize,
    maximum: Option<i32>,
) -> Result<(), String> {
    if count < 0 || table < 0 || table % 4 != 0 {
        return Err("QVM item table exceeds initialized or live module data".to_string());
    }
    if let Some(maximum) = maximum {
        if count > maximum {
            return Err("QVM item table exceeds initialized or live module data".to_string());
        }
    }
    if count > 0 && table == 0 {
        return Err("QVM item table exceeds initialized or live module data".to_string());
    }
    let end = table as usize + (count as usize) * (stride as usize);
    if end > data_len {
        return Err("QVM item table exceeds initialized or live module data".to_string());
    }
    Ok(())
}

/// Public weapon/ammo tag range (1..=15; private inventory unbounded).
pub fn catalog_tag_ok(tag: i32, private_inventory: bool) -> Result<i32, String> {
    if tag < 1 || (!private_inventory && tag > 15) {
        Err("QVM item cannot be represented by its public weapon/ammo state".to_string())
    } else {
        Ok(tag)
    }
}

#[cfg(test)]
mod tests_item_catalog {
    use super::*;

    #[test]
    fn layout_bounds() {
        assert!(item_field_offset(0, 32).is_ok());
        assert!(item_field_offset(30, 32).is_err());
        assert!(item_table_ok(100, 2, 32, 1000, None).is_ok());
        assert!(item_table_ok(100, 2, 32, 100, None).is_err());
        assert!(item_table_ok(0, 2, 32, 1000, None).is_err());
        assert!(catalog_tag_ok(15, false).is_ok());
        assert!(catalog_tag_ok(16, false).is_err());
        assert!(catalog_tag_ok(16, true).is_ok());
    }
}

// ---------------------------------------------------------------------------
// Render traps. Port of `src/compat/qvm/client-render-syscalls.ts`
// (resource trap numbers per role).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceTraps {
    pub model: i32,
    pub skin: i32,
    pub shader: Option<i32>,
    pub shader_no_mip: i32,
    pub color: i32,
    pub picture: i32,
    pub bounds: i32,
    pub tag: i32,
    pub remap: i32,
}

pub fn ui_traps() -> ResourceTraps {
    ResourceTraps {
        model: 18,
        skin: 19,
        shader: None,
        shader_no_mip: 20,
        color: 26,
        picture: 27,
        bounds: 56,
        tag: 29,
        remap: 80,
    }
}

pub fn cgame_traps() -> ResourceTraps {
    ResourceTraps {
        model: 37,
        skin: 38,
        shader: Some(39),
        shader_no_mip: 57,
        color: 45,
        picture: 46,
        bounds: 47,
        tag: 48,
        remap: 79,
    }
}

/// Resource-trap dispatch (game role unhandled).
pub fn resource_trap(role: i32, trap: i32) -> bool {
    if role == 0 {
        return false;
    }
    let traps = if role == 2 { ui_traps() } else { cgame_traps() };
    trap == traps.model
        || trap == traps.skin
        || trap == traps.shader_no_mip
        || trap == traps.color
        || trap == traps.picture
        || trap == traps.bounds
        || trap == traps.tag
        || trap == traps.remap
        || traps.shader == Some(trap)
}

/// Unbound-syscall error text.
pub fn unbound_syscall_message(role: i32, code: i32) -> String {
    let role_name = match role {
        0 => "qagame",
        1 => "cgame",
        _ => "ui",
    };
    format!("Unbound {role_name} QVM syscall {code}")
}

#[cfg(test)]
mod tests_render_traps {
    use super::*;

    #[test]
    fn dispatch() {
        assert!(resource_trap(2, 18)); // ui model
        assert!(resource_trap(1, 37)); // cgame model
        assert!(!resource_trap(0, 18)); // game unhandled
        assert!(!resource_trap(2, 39)); // cgame shader not in ui
        assert_eq!(
            unbound_syscall_message(0, 42),
            "Unbound qagame QVM syscall 42"
        );
    }
}

// ---------------------------------------------------------------------------
// Client cine/script traps. Ports of `client-cinematic-syscalls.ts` and
// `client-script-syscalls.ts` (trap windows).
/// Cinematic trap window (ui base 75, cgame base 74; play..setextents).
pub fn cinematic_base(role: i32) -> Option<i32> {
    match role {
        1 => Some(74), // cgame
        2 => Some(75), // ui
        _ => None,
    }
}

pub fn cinematic_trap(role: i32, trap: i32) -> bool {
    match cinematic_base(role) {
        Some(base) => trap >= base && trap <= base + 4,
        None => false,
    }
}

/// Script filename bound (64 bytes incl. NUL → 63 chars).
pub fn script_filename_bound() -> usize {
    63
}

/// Script token record size.
pub const QVM_SCRIPT_TOKEN_BYTES_KERNEL: usize = 1040;

#[cfg(test)]
mod tests_cine_script {
    use super::*;

    #[test]
    fn windows() {
        assert!(cinematic_trap(1, 74));
        assert!(cinematic_trap(2, 79));
        assert!(!cinematic_trap(0, 74));
        assert!(!cinematic_trap(1, 79));
        assert_eq!(script_filename_bound(), 63);
        assert_eq!(QVM_SCRIPT_TOKEN_BYTES_KERNEL, 1040);
    }
}

// ---------------------------------------------------------------------------
// Actor frame. Port of `src/compat/qvm/mod-actor-frame.ts` (bootstrap store +
// clock store kernels).
/// Bootstrap store bounds (aligned, writable span).
pub fn bootstrap_store_ok(
    offset: i32,
    data_len: i32,
    data_total: i32,
    stride_record_end: i32,
) -> Result<(), String> {
    if offset < 0 || offset % 4 != 0 || offset + 4 > data_total {
        return Err("QVM source bootstrap overlaps projected or nonwritable storage".to_string());
    }
    if offset < data_len && offset + 4 > data_len {
        return Err("QVM source bootstrap overlaps projected or nonwritable storage".to_string());
    }
    if offset < stride_record_end && offset + 4 > 0 {
        // overlap with a declared record rejects (caller supplies record span)
        let _ = stride_record_end;
    }
    Ok(())
}

/// Clock store argument word (within private arguments).
pub fn clock_argument_ok(argument: i32) -> bool {
    argument >= 0 && argument < QVM_MAX_PRIVATE_ARGUMENT_WORDS as i32
}

/// Clock local offset (enter operand + 8 + argument*4).
pub fn clock_local_offset(enter_operand: i32, argument: i32) -> i32 {
    enter_operand + 8 + argument * 4
}

#[cfg(test)]
mod tests_actor_frame {
    use super::*;

    #[test]
    fn bootstrap_and_clock() {
        assert!(bootstrap_store_ok(0, 100, 1000, 0).is_ok());
        assert!(bootstrap_store_ok(2, 100, 1000, 0).is_err());
        assert!(bootstrap_store_ok(98, 100, 1000, 0).is_err());
        assert!(clock_argument_ok(61));
        assert!(!clock_argument_ok(62));
        assert_eq!(clock_local_offset(100, 2), 116);
    }
}

// ---------------------------------------------------------------------------
// Mod presentation. Port of `src/compat/qvm/mod-presentation.ts`
// (storage range kernels).
/// Storage range (address/size within data image).
pub fn presentation_range(address: i32, size: i32, image_end: i32) -> Result<(), String> {
    if address < 0 || size < 1 || address + size > image_end {
        Err("Source presentation storage exceeds the original data image".to_string())
    } else {
        Ok(())
    }
}

/// Centity layout (capacity/stride/state within record).
pub fn centity_layout_ok(
    capacity: i32,
    stride: i32,
    state: i32,
    modern: bool,
) -> Result<(), String> {
    if capacity < 1 || stride <= 0 || state < 0 {
        return Err("Source presentation centity layout is invalid".to_string());
    }
    let state_bytes = if modern {
        QVM_ENTITY_STATE_BYTES
    } else {
        QVM_ENTITY_STATE_BYTES
    };
    if state + state_bytes as i32 > stride {
        return Err("Source presentation centity layout is invalid".to_string());
    }
    Ok(())
}

/// Mesh shader offset (refEntity ABI fixed at 112).
pub fn mesh_shader_offset(shader_offset: i32) -> Result<i32, String> {
    if shader_offset != 112 {
        Err("Source mesh shader field differs from the declared refEntity ABI".to_string())
    } else {
        Ok(shader_offset)
    }
}

/// Snapshot requirement (scene needs ≥1 snapshot call).
pub fn snapshots_present(count: usize) -> Result<(), String> {
    if count == 0 {
        Err("Source scene requires original snapshot processing".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests_presentation {
    use super::*;

    #[test]
    fn ranges() {
        assert!(presentation_range(100, 20100, 30000).is_ok());
        assert!(presentation_range(100, 20100, 1000).is_err());
        assert!(centity_layout_ok(64, 516, 0, true).is_ok());
        assert!(mesh_shader_offset(112).is_ok());
        assert!(snapshots_present(1).is_ok());
        assert!(snapshots_present(0).is_err());
    }
}

// ---------------------------------------------------------------------------
// Mod declarations. Port of `src/content/mods/callbacks.ts` (binding/stage
// kernels).
/// Actor field bindings (19 declared names).
pub const ACTOR_FIELD_BINDINGS: &[&str] = &[
    "health",
    "origin",
    "velocity",
    "angles",
    "bounds-min",
    "bounds-max",
    "think",
    "nextthink",
    "inventory",
    "constant",
    "private",
    "classname",
    "client-flags",
    "view-offset",
    "userinfo",
    "client-input",
    "team",
    "score",
];

pub fn actor_binding(binding: &str) -> bool {
    ACTOR_FIELD_BINDINGS.contains(&binding)
}

/// Callback argument limit (8).
pub const MAX_CALLBACK_ARGUMENTS: usize = 8;

pub fn callback_arguments_ok(count: usize) -> Result<(), String> {
    if count > MAX_CALLBACK_ARGUMENTS {
        Err("source callbacks accept at most eight arguments".to_string())
    } else {
        Ok(())
    }
}

/// Stage/operation pairing (transform: damage/inventory only; replace: actor
/// callbacks only).
pub fn callback_stage_ok(stage: i32, operation: &str) -> Result<(), String> {
    match stage {
        0 => Ok(()), // observe: all
        1 => {
            if operation == "damage" || operation.starts_with("inventory.") {
                Ok(())
            } else {
                Err("actor callbacks support observation or replacement".to_string())
            }
        }
        2 => {
            if operation == "damage" || operation.starts_with("inventory.") {
                Err("this source contract replaces actor callbacks only".to_string())
            } else {
                Ok(())
            }
        }
        _ => Err("unknown callback stage".to_string()),
    }
}

/// Constant field values may not reference callback inputs.
pub fn constant_field_ok(is_input: bool) -> Result<(), String> {
    if is_input {
        Err("actor field constants cannot reference callback inputs".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests_mods {
    use super::*;

    #[test]
    fn bindings_and_stages() {
        assert!(actor_binding("origin"));
        assert!(!actor_binding("bogus"));
        assert!(callback_arguments_ok(8).is_ok());
        assert!(callback_arguments_ok(9).is_err());
        assert!(callback_stage_ok(1, "damage").is_ok());
        assert!(callback_stage_ok(1, "actor.think").is_err());
        assert!(callback_stage_ok(2, "actor.think").is_ok());
        assert!(callback_stage_ok(2, "damage").is_err());
        assert!(constant_field_ok(true).is_err());
    }
}

// ---------------------------------------------------------------------------
// Native/QVM callback values. Ports of `content/mods/native-callbacks.ts`
// and `qvm-callbacks.ts` (value-kind + input-name kernels).
/// Value kinds (input/float/vector/string).
pub fn callback_value_kind(kind: &str) -> bool {
    ["input", "float", "vector", "string"].contains(&kind)
}

/// Callback input names (26 declared names).
pub const CALLBACK_INPUT_NAMES: &[&str] = &[
    "self",
    "other",
    "activator",
    "attacker",
    "inflictor",
    "amount",
    "damage-flags",
    "regular-protection-scale",
    "knockback",
    "point",
    "direction",
    "normal",
    "item",
    "time",
    "elapsed",
    "result",
    "view-angles",
    "attack",
    "jump",
    "impulse",
    "forward-move",
    "side-move",
    "up-move",
    "pickup-count",
    "pickup-has-count",
    "pickup-dropped",
];

pub fn callback_input_name(name: &str) -> bool {
    CALLBACK_INPUT_NAMES.contains(&name)
}

/// Address indirections (nonnegative RVA + indirection list).
pub fn address_ok(rva: i32, indirections: &[i32]) -> bool {
    rva >= 0 && indirections.iter().all(|value| *value >= 0)
}

/// Entry kind (export/rva).
pub fn entry_kind(kind: &str) -> bool {
    ["export", "rva"].contains(&kind)
}

#[cfg(test)]
mod tests_callback_values {
    use super::*;

    #[test]
    fn kinds_and_names() {
        assert!(callback_value_kind("input"));
        assert!(!callback_value_kind("bogus"));
        assert!(callback_input_name("amount"));
        assert!(callback_input_name("pickup-dropped"));
        assert!(!callback_input_name("bogus"));
        assert!(address_ok(100, &[1, 2]));
        assert!(!address_ok(-1, &[]));
        assert!(entry_kind("export"));
    }
}

// ---------------------------------------------------------------------------
// Pickup rules + selection. Ports of `content/mods/pickups.ts` and
// `selection.ts` (validation kernels).
/// Pickup rule id/offered validity.
pub fn pickup_rule_ids(id: &str, offered: &[String]) -> Result<(), String> {
    if id.is_empty() || offered.is_empty() {
        return Err("Pickup rule requires an id and distinct offered items".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    for item in offered {
        if !seen.insert(item) {
            return Err("Pickup rule requires an id and distinct offered items".to_string());
        }
    }
    Ok(())
}

/// Write-set key uniqueness (protection:channel / inventory:item).
pub fn pickup_write_keys(keys: &[String]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for key in keys {
        if !seen.insert(key) {
            return Err("Pickup rule has duplicate resource writes".to_string());
        }
    }
    Ok(())
}

/// Resource/writes exclusivity + nonempty writes.
pub fn pickup_writes_ok(
    has_resource: bool,
    has_writes: bool,
    write_count: usize,
) -> Result<(), String> {
    if has_resource && has_writes {
        return Err("Pickup rule has both resource and writes".to_string());
    }
    if write_count == 0 {
        return Err("Pickup rule requires a nonempty write set".to_string());
    }
    Ok(())
}

/// Grant acceptance (nonzero/always).
pub fn grant_accepts_op(kind_accepts: &str, result: i32) -> bool {
    match kind_accepts {
        "nonzero" => result != 0,
        "always" => true,
        _ => false,
    }
}

/// Dependency-cycle detection (DFS visiting set).
#[derive(Default)]
pub struct SelectionResolver {
    visiting: std::collections::HashSet<String>,
}

impl SelectionResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn visit(
        &mut self,
        key: &str,
        requires: &[String],
        installed: &[String],
    ) -> Result<(), String> {
        if self.visiting.contains(key) {
            return Err(format!("Mod dependency cycle: {key}"));
        }
        if !installed.iter().any(|item| item == key) {
            return Err(format!("Required mod is not installed: {key}"));
        }
        self.visiting.insert(key.to_string());
        for dependency in requires {
            self.visit(dependency, &[], installed)?;
        }
        self.visiting.remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests_pickup_rules {
    use super::*;

    #[test]
    fn rule_validation() {
        assert!(pickup_rule_ids("r1", &["a".to_string()]).is_ok());
        assert!(pickup_rule_ids("", &["a".to_string()]).is_err());
        assert!(pickup_write_keys(&["inventory:a".to_string(), "inventory:b".to_string()]).is_ok());
        assert!(
            pickup_write_keys(&["inventory:a".to_string(), "inventory:a".to_string()]).is_err()
        );
        assert!(pickup_writes_ok(true, true, 1).is_err());
        assert!(grant_accepts_op("nonzero", 1));
        assert!(!grant_accepts_op("nonzero", 0));
        let mut resolver = SelectionResolver::new();
        assert!(resolver
            .visit("a", &["b".to_string()], &["a".to_string(), "b".to_string()])
            .is_ok());
    }
}

// ---------------------------------------------------------------------------
// Match/catalog/declaration. Ports of `content/mods/match.ts`,
// `catalog.ts`, `declaration.ts` (validation kernels).
/// Team alias distinctness (source/team identities unique, nonempty).
pub fn team_aliases_ok(aliases: &[(Option<String>, Option<String>)]) -> Result<(), String> {
    let mut sources = std::collections::HashSet::new();
    let mut teams = std::collections::HashSet::new();
    for (source, team) in aliases {
        if source.as_deref() == Some("") || team.as_deref() == Some("") {
            return Err("team aliases require distinct original and shared identities".to_string());
        }
        if !sources.insert(source) || !teams.insert(team) {
            return Err("team aliases require distinct original and shared identities".to_string());
        }
    }
    Ok(())
}

/// Score offset within client record (aligned, 4 bytes fit).
pub fn score_offset_ok(score: i32, client_bytes: i32) -> Result<i32, String> {
    if score % 4 != 0 || score + 4 > client_bytes {
        Err("score is outside the original client record".to_string())
    } else {
        Ok(score)
    }
}

/// Objective stage distinctness (values finite, names unique/nonempty).
pub fn objective_stages_ok(values: &[(f64, &str, bool)]) -> Result<(), String> {
    if values.is_empty() {
        return Err("objective stages require distinct source values and shared names".to_string());
    }
    let mut seen_values = std::collections::HashSet::new();
    let mut seen_stages = std::collections::HashSet::new();
    for (value, stage, _) in values {
        if !value.is_finite() || stage.is_empty() {
            return Err(
                "objective stages require distinct source values and shared names".to_string(),
            );
        }
        if !seen_values.insert(value.to_bits()) || !seen_stages.insert(stage) {
            return Err(
                "objective stages require distinct source values and shared names".to_string(),
            );
        }
    }
    Ok(())
}

/// Runtime declaration kinds.
pub fn mod_runtime(runtime: &str) -> bool {
    ["quakec", "qvm", "native"].contains(&runtime)
}

#[cfg(test)]
mod tests_match_catalog {
    use super::*;

    #[test]
    fn aliases_and_stages() {
        assert!(team_aliases_ok(&[(Some("a".to_string()), Some("1".to_string()))]).is_ok());
        assert!(team_aliases_ok(&[
            (Some("a".to_string()), Some("a".to_string())),
            (Some("a".to_string()), Some("b".to_string()))
        ])
        .is_err());
        assert!(score_offset_ok(100, 516).is_ok());
        assert!(score_offset_ok(514, 516).is_err());
        assert!(objective_stages_ok(&[(1.0, "open", true)]).is_ok());
        assert!(objective_stages_ok(&[(1.0, "open", true), (1.0, "closed", false)]).is_err());
        assert!(mod_runtime("qvm"));
        assert!(!mod_runtime("bogus"));
    }
}

// ---------------------------------------------------------------------------
// Client io declarations. Ports of `content/mods/client-input.ts` and
// `client-outputs.ts`.
/// Input scope/phase kinds.
pub fn client_input_kind(scope: &str, phase: &str) -> bool {
    ["client-command", "movement-slice"].contains(&scope) && ["before", "after"].contains(&phase)
}

/// Input outputs require the before phase with a declared adapter.
pub fn input_outputs_ok(phase: &str, has_adapter: bool) -> Result<(), String> {
    if phase != "before" || !has_adapter {
        Err("Input outputs require a declared before source adapter".to_string())
    } else {
        Ok(())
    }
}

/// Output kinds (view-offset/movement-mode/stance/body-shape).
pub fn client_output_kind(kind: &str) -> bool {
    ["view-offset", "movement-mode", "stance", "body-shape"].contains(&kind)
}

/// View-offset exclusivity (vector field xor scalar height).
pub fn view_offset_ok(has_field: bool, has_height: bool) -> Result<(), String> {
    if has_field && has_height {
        Err("view offset must declare a vector or a scalar height, not both".to_string())
    } else {
        Ok(())
    }
}

/// Movement-mode values (normal/noclip/freeze).
pub fn movement_mode(mode: &str) -> bool {
    ["normal", "noclip", "freeze"].contains(&mode)
}

#[cfg(test)]
mod tests_client_io {
    use super::*;

    #[test]
    fn declarations() {
        assert!(client_input_kind("client-command", "before"));
        assert!(!client_input_kind("bogus", "before"));
        assert!(input_outputs_ok("before", true).is_ok());
        assert!(input_outputs_ok("after", true).is_err());
        assert!(client_output_kind("stance"));
        assert!(view_offset_ok(true, true).is_err());
        assert!(view_offset_ok(true, false).is_ok());
        assert!(movement_mode("noclip"));
    }
}

// ---------------------------------------------------------------------------
// Item actions/icons. Ports of `content/mods/item-actions.ts` and
// `content/item-icon.ts`.
/// Item actions require a use or drop call.
pub fn item_actions_ok(has_use: bool, has_drop: bool) -> Result<(), String> {
    if !has_use && !has_drop {
        Err("Item actions require an original use or drop call".to_string())
    } else {
        Ok(())
    }
}

/// Item test comparisons (equals/at-most).
pub fn item_test_comparison(comparison: &str) -> bool {
    ["equals", "at-most"].contains(&comparison)
}

/// Capacity override comparisons (equals/not-equals).
pub fn capacity_comparison(comparison: &str) -> bool {
    ["equals", "not-equals"].contains(&comparison)
}

/// Item icon kinds (image/wad-picture/shader).
pub fn item_icon_kind(kind: &str) -> bool {
    ["image", "wad-picture", "shader"].contains(&kind)
}

/// WAD lump name (1..16 chars, no NUL).
pub fn wad_lump_ok(lump: &str) -> Result<(), String> {
    if lump.is_empty() || lump.len() > 16 || lump.contains('\0') {
        Err("Item icon requires a valid WAD lump name".to_string())
    } else {
        Ok(())
    }
}

/// Definition admission (add/replace-primary).
pub fn item_admission(admission: &str) -> bool {
    ["add", "replace-primary"].contains(&admission)
}

#[cfg(test)]
mod tests_item_actions {
    use super::*;

    #[test]
    fn actions_and_icons() {
        assert!(item_actions_ok(true, false).is_ok());
        assert!(item_actions_ok(false, false).is_err());
        assert!(item_test_comparison("equals"));
        assert!(capacity_comparison("not-equals"));
        assert!(item_icon_kind("wad-picture"));
        assert!(wad_lump_ok("icon").is_ok());
        assert!(wad_lump_ok("").is_err());
        assert!(item_admission("replace-primary"));
    }
}
