// SPDX-License-Identifier: GPL-2.0-or-later
//! Verification tests for Quake I `.sav` (v5/v6), Quake II classic
//! `.ssv`/`.sav`/`.sv2` hub unit archives, Quake II rerelease (KEX) JSON &
//! `.pak.gz` saves, and unified world snapshot persistence.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use quake_contracts::scene::{DecodedModel, SceneSnapshotWorld};
use quake_persistence::armor::{
    ArmorState, InventoryCountPolicy, InventoryEntry, PoweredProtection, RegularArmor,
};
use quake_persistence::container;
use quake_persistence::execution::ModuleIdentity;
use quake_persistence::kex_q2_save::{
    decode_kex_q2_server_save, pack_kex_q2_save_archive, parse_kex_q2_save_archive,
};
use quake_persistence::q1_save::{
    decode_q1_save, decode_saved_game, encode_q1_save, Q1SaveData, Q1SaveFormat, QcTextPair,
    SavedGame,
};
use quake_persistence::q2_classic::{
    decode_q2_classic_game, decode_q2_classic_level, encode_q2_classic_game,
    encode_q2_classic_level, restore_q2_classic_record, Q2ClassicGameSave, Q2ClassicLevelSave,
    Q2ClassicRecord, Q2ClassicRecordLayout, Q2ClassicReference, Q2ClassicSaveField,
    Q2ClassicSaveLayout, Q2ClassicString,
};
use quake_persistence::q2_classic_guest::{
    decode_q2_classic_original_save, encode_q2_classic_original_save, Q2ClassicOriginalIdentity,
    Q2ClassicOriginalSave, Q2ClassicOriginalServerState,
    Q2ClassicVisitedLevel as GuestVisitedLevel,
};
use quake_persistence::q2_containers::{
    classic_portal_bytes, classic_portals_from, decode_q2_classic_level_metadata,
    decode_q2_classic_server, decode_q2_rerelease_level_metadata, decode_q2_rerelease_server,
    encode_q2_classic_level_metadata, encode_q2_classic_server, encode_q2_rerelease_level_metadata,
    encode_q2_rerelease_server, pack_configstrings, rerelease_portal_bytes, rerelease_portals_from,
    unpack_configstrings, Q2ClassicServerSave, Q2LevelMetadata, Q2RereleaseServerSave, SavedCvar,
    Q2_CLASSIC_AREA_PORTALS, Q2_CLASSIC_CONFIGSTRINGS, Q2_CLASSIC_CONFIGSTRING_WIDTH,
};
use quake_persistence::q2_rerelease::{
    decode_q2_rerelease_game, decode_q2_rerelease_level, encode_q2_rerelease_game,
    encode_q2_rerelease_level, read_q2_ammo_capacity, read_q2_brush_animation, read_q2_fog,
    read_q2_height_fog, read_q2_poi, write_q2_ammo_capacity, write_q2_brush_animation,
    write_q2_fog, write_q2_height_fog, write_q2_poi, Q2BrushAnimationSave, Q2FogSave,
    Q2HeightFogSave, Q2PoiSave,
};
use quake_persistence::q2_rerelease_native_save::{
    decode_q2_rerelease_native_save, encode_q2_rerelease_native_save, rerelease_autosave_name,
    rerelease_slot_name, Q2RereleaseLevelState, Q2RereleaseNativeIdentity, Q2RereleaseNativeSave,
    Q2RereleaseVisitedLevel, RereleaseSourceSave,
};
use quake_persistence::q2_save_folder::{
    fits_classic_cvar, q2_classic_folder, q2_classic_folder_header, q2_files_digest,
    q2_latched_cvars_classic, read_q2_classic_folder, Q2ClassicFolderClock, Q2ClassicFolderContext,
    CS_NAME,
};
use quake_persistence::q2_save_store::{
    copied_subset, is_copied_save_file, is_wiped_save_file, wiped_subset, Q2SaveFiles, Q2SaveStore,
    Q2_CURRENT_SAVE,
};
use quake_persistence::q2_slot_name::{
    parse_q2_map_command, q2_level_name, q2_map_command, q2_save_comment, q2_save_slot_name,
};
use quake_persistence::recipe::ResolvedResourceReference;
use quake_persistence::save_envelope;
use quake_persistence::save_image::{
    decode_save_image, encode_save_image, parse_save_image, read_save_header, ActorLifetime,
    BodyCheckpoint, CombatCheckpoint, InventoryCheckpoint, ProviderCheckpoint, SaveHeader,
    SaveImage, SavedActorId, SavedBodyAttachment, SavedBodyFollow, SavedBodyState, ThinkCheckpoint,
    SCHEMA_VERSION,
};
use quake_persistence::save_sidecar::{decode_save_sidecar, encode_save_sidecar};
use quake_persistence::save_value::{encode_checkpoint_value, SaveFormatError};
use quake_persistence::source_json::{parse_source_json, write_source_json, SourceValue};
use quake_persistence::suite;
use quake_persistence::unified_frame::{
    decode_unified_frame, encode_unified_frame, read_unified_frame, UnifiedFrameDecoder,
    UnifiedResourceKey, UNIFIED_FRAME_SCHEMA, UNIFIED_FRAME_VERSION,
};
use quake_persistence::world_state::{
    full_body_value, full_combat_value, full_inventory_value, full_world_state_from_raw,
    FullBodyCheckpoint, FullCombatCheckpoint, FullInventoryCheckpoint, FullWorldState,
    LinkedBodySaved, SavedCombatState,
};
use quake_persistence::write::write_save_image;
use serde_json::json;

fn temp_dir(label: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "quake-persistence-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

// ===========================================================================
// 1. Quake I `.sav` v5 & v6 (`qsrc/quake/WinQuake/host_cmd.c`, `pr_edict.c`)
// ===========================================================================

fn golden_q1_v5_text() -> String {
    // Matches Host_Savegame_f / Host_Loadgame_f in quake/WinQuake/host_cmd.c:
    // SAVEGAME_VERSION = 5, 39-char comment with '_' for spaces,
    // 16 spawn_parms floats, skill (1.06 float format supported by (int)(tfloat + 0.1)),
    // mapname, time, 64 lightstyles ("m" for empty), globals {}, edict 0..N {}.
    let mut lines: Vec<String> = vec![
        "5".to_string(),
        "the_Slipgate_Complex__kills:__3/_32____".to_string(),
    ];
    for i in 0..16 {
        lines.push(format!("{:.6}", (i as f64) * 12.5));
    }
    // Quake 1.06 float skill (host_cmd.c:611 `current_skill = (int)(tfloat + 0.1);`)
    lines.push("1.000000".to_string());
    lines.push("e1m1".to_string());
    lines.push("42.750000".to_string());
    for i in 0..64 {
        let style = match i {
            0 => "m",
            1 => "mmnmmommommnonmmonqnmmo",
            2 => "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
            _ => "m",
        };
        lines.push(style.to_string());
    }
    // ED_WriteGlobals
    lines.push("{".to_string());
    lines.push("\"self\" \"0\"".to_string());
    lines.push("\"time\" \"42.75\"".to_string());
    lines.push("\"mapname\" \"e1m1\"".to_string());
    lines.push("\"total_monsters\" \"32\"".to_string());
    lines.push("\"killed_monsters\" \"3\"".to_string());
    lines.push("}".to_string());
    // Edict 0: worldspawn
    lines.push("{".to_string());
    lines.push("\"classname\" \"worldspawn\"".to_string());
    lines.push("\"message\" \"the Slipgate Complex\"".to_string());
    lines.push("\"model\" \"maps/e1m1.bsp\"".to_string());
    lines.push("}".to_string());
    // Edict 1: player
    lines.push("{".to_string());
    lines.push("\"classname\" \"player\"".to_string());
    lines.push("\"origin\" \"480 -352 88\"".to_string());
    lines.push("\"health\" \"100\"".to_string());
    lines.push("\"weapon\" \"1\"".to_string());
    lines.push("}".to_string());
    // Edict 2: free slot (`ED_Write` emits empty `{}` for `ed->free`)
    lines.push("{".to_string());
    lines.push("}".to_string());
    // Edict 3: monster_army
    lines.push("{".to_string());
    lines.push("\"classname\" \"monster_army\"".to_string());
    lines.push("\"origin\" \"640 -200 24\"".to_string());
    lines.push("\"health\" \"30\"".to_string());
    lines.push("}".to_string());
    lines.join("\n") + "\n"
}

#[test]
fn q1_v5_golden_text_save_parse_and_dispatch() {
    let text = golden_q1_v5_text();
    let decoded = decode_q1_save(text.as_bytes()).expect("parse golden Q1 v5 save");
    assert_eq!(decoded.format, Q1SaveFormat::V5);
    assert_eq!(decoded.comment, "the_Slipgate_Complex__kills:__3/_32____");
    assert_eq!(decoded.comment.len(), 39); // SAVEGAME_COMMENT_LENGTH
    assert_eq!(decoded.spawn_parameters.len(), 16);
    assert_eq!(decoded.spawn_parameters[0], 0.0);
    assert_eq!(decoded.spawn_parameters[4], 50.0);
    assert_eq!(decoded.spawn_parameters[15], 187.5);
    assert_eq!(decoded.skill, 1);
    assert_eq!(decoded.map, "e1m1");
    assert!((decoded.time - 42.75).abs() < 1e-6);
    assert_eq!(decoded.light_styles.len(), 64);
    assert_eq!(decoded.light_styles[0], "m");
    assert_eq!(decoded.light_styles[1], "mmnmmommommnonmmonqnmmo");
    assert_eq!(decoded.light_styles[63], "m");
    assert_eq!(decoded.globals.len(), 5);
    assert_eq!(decoded.globals[2].key, "mapname");
    assert_eq!(decoded.globals[2].value, "e1m1");
    assert_eq!(decoded.entities.len(), 4);
    assert_eq!(decoded.entities[0][0].value, "worldspawn");
    assert_eq!(decoded.entities[1][1].value, "480 -352 88");
    assert!(decoded.entities[2].is_empty(), "free edict slot is empty");
    assert_eq!(decoded.entities[3][0].value, "monster_army");
    assert!(decoded.extension_text.is_empty());

    // Signature dispatch must classify non-QT save as Q1Source.
    let dispatched = decode_saved_game(text.as_bytes()).expect("dispatch Q1 save");
    assert_eq!(dispatched, SavedGame::Q1Source { data: decoded });
}

#[test]
fn q1_v5_write_read_roundtrip_and_validation() {
    let mut light_styles = vec![String::new(); 64];
    light_styles[0] = "m".to_string();
    light_styles[1] = "mmnmmommommnonmmonqnmmo".to_string();
    // Empty entries must serialize as "m" per Host_Savegame_f (host_cmd.c:541).
    let save = Q1SaveData {
        format: Q1SaveFormat::V5,
        comment: "Castle_of_the_Damned__kills:_12/_45____".to_string(),
        spawn_parameters: (0..16).map(|i| i as f64 * 1.25).collect(),
        skill: 2,
        map: "e1m2".to_string(),
        time: 128.5,
        light_styles,
        globals: vec![
            QcTextPair {
                key: "time".to_string(),
                value: "128.5".to_string(),
            },
            QcTextPair {
                key: "serverflags".to_string(),
                value: "1".to_string(),
            },
        ],
        entities: vec![
            vec![QcTextPair {
                key: "classname".to_string(),
                value: "worldspawn".to_string(),
            }],
            vec![
                QcTextPair {
                    key: "classname".to_string(),
                    value: "player".to_string(),
                },
                QcTextPair {
                    key: "health".to_string(),
                    value: "85".to_string(),
                },
            ],
            vec![],
        ],
        extension_text: "// trailing extension\nextra 1\n".to_string(),
    };

    let encoded = encode_q1_save(&save).expect("encode Q1 v5");
    let decoded = decode_q1_save(&encoded).expect("decode Q1 v5");

    let mut expected = save.clone();
    for style in &mut expected.light_styles {
        if style.is_empty() {
            *style = "m".to_string();
        }
    }
    assert_eq!(decoded, expected);

    // Reject spaces in comment (Q1 uses '_' for spaces per Host_SavegameComment).
    let mut bad_comment = save.clone();
    bad_comment.comment = "has spaces".to_string();
    assert!(encode_q1_save(&bad_comment).is_err());

    // Reject wrong spawn_parameters or light_styles lengths.
    let mut bad_parms = save.clone();
    bad_parms.spawn_parameters.pop();
    assert!(encode_q1_save(&bad_parms).is_err());

    let mut bad_styles = save.clone();
    bad_styles.light_styles.pop();
    assert!(encode_q1_save(&bad_styles).is_err());

    // Reject unsupported save version.
    assert!(decode_q1_save(b"4\ncomment\n").is_err());
    assert!(decode_q1_save(b"7\ncomment\n").is_err());

    // Reject out-of-range skill in decode_saved_game.
    let mut bad_skill = save;
    bad_skill.skill = 5;
    let bytes = encode_q1_save(&bad_skill).expect("encode bad skill");
    assert!(decode_saved_game(&bytes).is_err());
}

#[test]
fn q1_v6_kex_header_roundtrip() {
    let save = Q1SaveData {
        format: Q1SaveFormat::V6 {
            game_directories: "id1;hipnotic".to_string(),
        },
        comment: "Command_HQ____________kills:__0/_40____".to_string(),
        spawn_parameters: vec![100.0; 16],
        skill: 3,
        map: "hip1m1".to_string(),
        time: 5.0,
        light_styles: vec!["m".to_string(); 64],
        globals: vec![QcTextPair {
            key: "mapname".to_string(),
            value: "hip1m1".to_string(),
        }],
        entities: vec![
            vec![QcTextPair {
                key: "classname".to_string(),
                value: "worldspawn".to_string(),
            }],
            vec![QcTextPair {
                key: "classname".to_string(),
                value: "player".to_string(),
            }],
        ],
        extension_text: String::new(),
    };
    let encoded = encode_q1_save(&save).expect("encode Q1 v6");
    let text = std::str::from_utf8(&encoded).expect("ascii v6 save");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("6"));
    assert_eq!(lines.next(), Some("id1;hipnotic"));
    assert_eq!(
        lines.next(),
        Some("Command_HQ____________kills:__0/_40____")
    );

    let decoded = decode_q1_save(&encoded).expect("decode Q1 v6");
    assert_eq!(decoded, save);
    assert_eq!(
        decode_saved_game(&encoded).expect("dispatch v6"),
        SavedGame::Q1Source { data: save }
    );
}

// ===========================================================================
// 2. Quake II `.ssv`/`.sav`/`.sv2` hub archives (`g_save.c`, `sv_ccmds.c`)
// ===========================================================================

fn sample_q2_layout(pointer_bytes: i64) -> Q2ClassicSaveLayout {
    Q2ClassicSaveLayout {
        module_id: "q2:baseq2".to_string(),
        pointer_bytes,
        game_bytes: 32,
        client_count_offset: 8,
        client: Q2ClassicRecordLayout {
            byte_length: 24,
            fields: vec![
                Q2ClassicSaveField {
                    name: "pers.weapon".to_string(),
                    offset: 0,
                    kind: "item".to_string(),
                },
                Q2ClassicSaveField {
                    name: "pers.lastweapon".to_string(),
                    offset: 8,
                    kind: "item".to_string(),
                },
            ],
        },
        level: Q2ClassicRecordLayout {
            byte_length: 32,
            fields: vec![
                Q2ClassicSaveField {
                    name: "sight_client".to_string(),
                    offset: 0,
                    kind: "edict".to_string(),
                },
                Q2ClassicSaveField {
                    name: "current_entity".to_string(),
                    offset: 8,
                    kind: "edict".to_string(),
                },
            ],
        },
        entity: Q2ClassicRecordLayout {
            byte_length: 40,
            fields: vec![
                Q2ClassicSaveField {
                    name: "classname".to_string(),
                    offset: 0,
                    kind: "string".to_string(),
                },
                Q2ClassicSaveField {
                    name: "targetname".to_string(),
                    offset: 8,
                    kind: "string".to_string(),
                },
                Q2ClassicSaveField {
                    name: "enemy".to_string(),
                    offset: 16,
                    kind: "edict".to_string(),
                },
                Q2ClassicSaveField {
                    name: "think".to_string(),
                    offset: 24,
                    kind: "function".to_string(),
                },
            ],
        },
    }
}

#[test]
fn q2_classic_server_ssv_roundtrip_comment_and_latched_cvars() {
    // Comment format per SV_WriteServerFile (quake-2/server/sv_ccmds.c):
    assert_eq!(
        q2_save_comment("Outer Base", false, 9, 5, 4, 7),
        " 9:05  4/ 7  Outer Base"
    );
    assert_eq!(
        q2_save_comment("Outer Base", true, 9, 5, 4, 7),
        "ENTERING Outer Base"
    );
    assert_eq!(
        q2_save_comment(
            "An Extremely Long Level Title Exceeding Buffer",
            false,
            23,
            59,
            12,
            31
        )
        .len(),
        31
    );

    // Latched cvar filtering (`CVAR_LATCH = 16`, newest registration first).
    let cvar_checkpoint = encode_checkpoint_value(&json!({
        "dialect": "q2-classic",
        "variables": [
            {"name": "skill", "value": "2", "flags": 16},
            {"name": "hostname", "value": "local", "flags": 4},
            {"name": "coop", "value": "0", "flags": 16},
            {"name": "deathmatch", "value": "0", "flags": 16}
        ],
        "order": ["skill", "hostname", "coop", "deathmatch"]
    }))
    .expect("encode cvar checkpoint");
    let latched = q2_latched_cvars_classic(&cvar_checkpoint).expect("extract latched cvars");
    assert_eq!(
        latched,
        vec![
            SavedCvar {
                name: "deathmatch".to_string(),
                value: "0".to_string(),
            },
            SavedCvar {
                name: "coop".to_string(),
                value: "0".to_string(),
            },
            SavedCvar {
                name: "skill".to_string(),
                value: "2".to_string(),
            },
        ]
    );
    assert!(fits_classic_cvar(&SavedCvar {
        name: "a".repeat(126),
        value: "b".repeat(126),
    }));
    assert!(!fits_classic_cvar(&SavedCvar {
        name: "a".repeat(127),
        value: "1".to_string(),
    }));

    // Binary server.ssv layout: 32 comment + 128 mapcmd + N * (128 name + 128 value).
    let server = Q2ClassicServerSave {
        comment: "14:05  7/ 4  Outer Base".to_string(),
        map_command: "base2$from_base1".to_string(),
        cvars: latched,
    };
    let encoded = encode_q2_classic_server(&server).expect("encode server.ssv");
    assert_eq!(encoded.len(), 32 + 128 + 3 * 256);
    assert_eq!(&encoded[..23], b"14:05  7/ 4  Outer Base");
    assert_eq!(encoded[23], 0);
    assert_eq!(&encoded[32..48], b"base2$from_base1");
    assert_eq!(encoded[48], 0);

    let decoded = decode_q2_classic_server(&encoded).expect("decode server.ssv");
    assert_eq!(decoded, server);

    // Truncated server.ssv must fail (`SV_ReadServerFile` uses `FS_Read`).
    assert!(decode_q2_classic_server(&encoded[..100]).is_err());
    assert!(decode_q2_classic_server(&encoded[..32 + 128 + 128]).is_err());
}

#[test]
fn q2_classic_sv2_metadata_configstrings_and_portals_roundtrip() {
    // Long configstring overflowing past a single 64-byte slot into the next slot.
    let long_status = "x".repeat(90);
    let configstrings = vec![
        (CS_NAME, "Outer Base".to_string()),
        (32, "models/weapons/v_blast/tris.md2".to_string()),
        (100, long_status.clone()),
        (2079, "tail".to_string()),
    ];
    let packed_cs = pack_configstrings(
        &configstrings,
        Q2_CLASSIC_CONFIGSTRINGS,
        Q2_CLASSIC_CONFIGSTRING_WIDTH,
    )
    .expect("pack configstrings");
    assert_eq!(
        packed_cs.len(),
        Q2_CLASSIC_CONFIGSTRINGS * Q2_CLASSIC_CONFIGSTRING_WIDTH
    );
    assert_eq!(
        unpack_configstrings(
            &packed_cs,
            Q2_CLASSIC_CONFIGSTRINGS,
            Q2_CLASSIC_CONFIGSTRING_WIDTH
        ),
        configstrings
    );

    let portals = vec![(1, true), (7, true), (512, true), (1023, true)];
    let portal_bytes = classic_portal_bytes(&portals).expect("encode classic portals");
    assert_eq!(portal_bytes.len(), Q2_CLASSIC_AREA_PORTALS * 4);
    assert_eq!(
        classic_portals_from(&portal_bytes).expect("decode portals"),
        portals
    );

    let metadata = Q2LevelMetadata {
        configstrings: configstrings.clone(),
        portal_bytes,
    };
    let sv2 = encode_q2_classic_level_metadata(&metadata).expect("encode .sv2");
    assert_eq!(
        sv2.len(),
        Q2_CLASSIC_CONFIGSTRINGS * Q2_CLASSIC_CONFIGSTRING_WIDTH + Q2_CLASSIC_AREA_PORTALS * 4
    );
    let decoded = decode_q2_classic_level_metadata(&sv2).expect("decode .sv2");
    assert_eq!(decoded.configstrings, configstrings);
    assert_eq!(
        classic_portals_from(&decoded.portal_bytes).expect("decoded portals"),
        portals
    );
}

#[test]
fn q2_classic_game_ssv_and_level_sav_roundtrip_and_relocation() {
    for pointer_bytes in [4i64, 8i64] {
        let layout = sample_q2_layout(pointer_bytes);

        let mut game_bytes = vec![0u8; layout.game_bytes];
        game_bytes[0..4].copy_from_slice(&1234i32.to_le_bytes()); // helpchanged/etc
        let client_record = Q2ClassicRecord {
            bytes: vec![0u8; layout.client.byte_length],
            strings: vec![],
            references: vec![
                Q2ClassicReference {
                    field: "pers.weapon".to_string(),
                    index: 7,
                },
                Q2ClassicReference {
                    field: "pers.lastweapon".to_string(),
                    index: -1,
                },
            ],
        };
        let mut build_date = vec![0u8; 16];
        build_date[..11].copy_from_slice(b"Nov 30 1997");
        let game_save = Q2ClassicGameSave {
            build_date,
            game: game_bytes,
            clients: vec![client_record],
        };
        let encoded_game = encode_q2_classic_game(&game_save, &layout).expect("encode game.ssv");
        let decoded_game = decode_q2_classic_game(&encoded_game, &layout).expect("decode game.ssv");
        assert_eq!(decoded_game.build_date, game_save.build_date);
        assert_eq!(decoded_game.clients.len(), 1);
        assert_eq!(decoded_game.clients[0].references[0].index, 7);
        assert_eq!(decoded_game.clients[0].references[1].index, -1);

        let level_record = Q2ClassicRecord {
            bytes: vec![0u8; layout.level.byte_length],
            strings: vec![],
            references: vec![
                Q2ClassicReference {
                    field: "sight_client".to_string(),
                    index: 1,
                },
                Q2ClassicReference {
                    field: "current_entity".to_string(),
                    index: -1,
                },
            ],
        };
        let world_ent = Q2ClassicRecord {
            bytes: vec![0u8; layout.entity.byte_length],
            strings: vec![
                Q2ClassicString {
                    field: "classname".to_string(),
                    bytes: Some(b"worldspawn\0".to_vec()),
                },
                Q2ClassicString {
                    field: "targetname".to_string(),
                    bytes: None,
                },
            ],
            references: vec![
                Q2ClassicReference {
                    field: "enemy".to_string(),
                    index: -1,
                },
                Q2ClassicReference {
                    field: "think".to_string(),
                    index: 0,
                },
            ],
        };
        let monster_ent = Q2ClassicRecord {
            bytes: vec![0u8; layout.entity.byte_length],
            strings: vec![
                Q2ClassicString {
                    field: "classname".to_string(),
                    bytes: Some(b"monster_soldier\0".to_vec()),
                },
                Q2ClassicString {
                    field: "targetname".to_string(),
                    bytes: Some(b"guard_01\0".to_vec()),
                },
            ],
            references: vec![
                Q2ClassicReference {
                    field: "enemy".to_string(),
                    index: 1,
                },
                Q2ClassicReference {
                    field: "think".to_string(),
                    index: 0x1040,
                },
            ],
        };

        let function_base = if pointer_bytes == 8 {
            0x0000_7ff6_1000_2000u64
        } else {
            0x1000_2000u64
        };
        let level_save = Q2ClassicLevelSave {
            function_base,
            level: level_record,
            entities: vec![(0, world_ent), (12, monster_ent)],
        };
        let encoded_level =
            encode_q2_classic_level(&level_save, &layout).expect("encode level.sav");
        let decoded_level =
            decode_q2_classic_level(&encoded_level, &layout).expect("decode level.sav");
        assert_eq!(decoded_level.function_base, function_base);
        assert_eq!(decoded_level.level.references[0].index, 1);
        assert_eq!(decoded_level.entities.len(), 2);
        assert_eq!(decoded_level.entities[0].0, 0);
        assert_eq!(
            decoded_level.entities[0].1.strings[0].bytes.as_deref(),
            Some(b"worldspawn\0".as_slice())
        );
        assert_eq!(decoded_level.entities[1].0, 12);
        assert_eq!(
            decoded_level.entities[1].1.strings[1].bytes.as_deref(),
            Some(b"guard_01\0".as_slice())
        );
        assert_eq!(decoded_level.entities[1].1.references[1].index, 0x1040);

        // Relocate pointers back into guest address space.
        let relocated = restore_q2_classic_record(
            &decoded_level.entities[1].1,
            &layout.entity,
            pointer_bytes,
            &[
                ("classname".to_string(), 0x2000_0100),
                ("targetname".to_string(), 0x2000_0200),
            ],
            &[
                ("enemy".to_string(), 0x3000_0400),
                ("think".to_string(), function_base + 0x1040),
            ],
        )
        .expect("restore classic pointers");
        if pointer_bytes == 4 {
            assert_eq!(
                u32::from_le_bytes(relocated[0..4].try_into().unwrap()),
                0x2000_0100
            );
            assert_eq!(
                u32::from_le_bytes(relocated[24..28].try_into().unwrap()),
                (function_base + 0x1040) as u32
            );
        } else {
            assert_eq!(
                u64::from_le_bytes(relocated[0..8].try_into().unwrap()),
                0x2000_0100
            );
            assert_eq!(
                u64::from_le_bytes(relocated[24..32].try_into().unwrap()),
                function_base + 0x1040
            );
        }
    }

    // 64-bit pointer field at offset `len - 4` must return Err instead of panicking.
    let bad_64_layout = Q2ClassicRecordLayout {
        byte_length: 8,
        fields: vec![Q2ClassicSaveField {
            name: "tail_ptr".to_string(),
            offset: 4,
            kind: "edict".to_string(),
        }],
    };
    let rec = Q2ClassicRecord {
        bytes: vec![0u8; 8],
        strings: vec![],
        references: vec![Q2ClassicReference {
            field: "tail_ptr".to_string(),
            index: 1,
        }],
    };
    assert!(restore_q2_classic_record(
        &rec,
        &bad_64_layout,
        8,
        &[],
        &[("tail_ptr".to_string(), 0x1000)]
    )
    .is_err());

    // Zero-size client layout with count > 0 must error cleanly instead of div-by-zero.
    let mut zero_client_layout = sample_q2_layout(4);
    zero_client_layout.client.byte_length = 0;
    let mut raw_game = vec![0u8; 16 + zero_client_layout.game_bytes];
    raw_game[16 + zero_client_layout.client_count_offset
        ..16 + zero_client_layout.client_count_offset + 4]
        .copy_from_slice(&1i32.to_le_bytes());
    assert!(decode_q2_classic_game(&raw_game, &zero_client_layout).is_err());
}

#[test]
fn q2_save_store_wipe_copy_and_hub_multi_map_carryover() {
    // Slot name & map command rules per SV_Savegame_f / SV_GameMap_f.
    assert_eq!(q2_save_slot_name("save1.sav").unwrap(), "save1");
    assert!(q2_save_slot_name("current").is_err());
    assert!(q2_save_slot_name("../escape").is_err());
    assert!(q2_save_slot_name("a/b").is_err());
    assert_eq!(q2_level_name("maps/base2.bsp").unwrap(), "base2");
    assert_eq!(
        q2_map_command("maps/base2.bsp", "from_base1").unwrap(),
        "base2$from_base1"
    );
    let parsed_cmd = parse_q2_map_command("*base1$start").unwrap();
    assert_eq!(parsed_cmd.map, "maps/base1.bsp");
    assert_eq!(parsed_cmd.spawn_point, "start");

    // Wiped & copied filename classes (`SV_WipeSavegame` / `SV_CopySaveGame`).
    let names: Vec<String> = [
        "server.ssv",
        "game.ssv",
        "base1.sav",
        "base1.sv2",
        "BASE2.SAV",
        "readme.txt",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert!(is_wiped_save_file("server.ssv"));
    assert!(!is_wiped_save_file("readme.txt"));
    assert!(is_copied_save_file("base1.sav"));
    assert!(!is_copied_save_file(".sav"));
    assert_eq!(wiped_subset(&names).len(), 5);
    assert_eq!(copied_subset(&names).len(), 5);

    // Build a multi-map hub unit save (player visited base1 & base3, now in base2).
    let layout = sample_q2_layout(4);
    let game_bytes = encode_q2_classic_game(
        &Q2ClassicGameSave {
            build_date: {
                let mut d = vec![0u8; 16];
                d[..11].copy_from_slice(b"Nov 30 1997");
                d
            },
            game: vec![0u8; layout.game_bytes],
            clients: vec![Q2ClassicRecord {
                bytes: vec![0u8; layout.client.byte_length],
                strings: vec![],
                references: vec![
                    Q2ClassicReference {
                        field: "pers.weapon".to_string(),
                        index: 4,
                    },
                    Q2ClassicReference {
                        field: "pers.lastweapon".to_string(),
                        index: 1,
                    },
                ],
            }],
        },
        &layout,
    )
    .expect("encode hub game.ssv");

    let make_level = |classname: &[u8]| {
        encode_q2_classic_level(
            &Q2ClassicLevelSave {
                function_base: 0x1000_0000,
                level: Q2ClassicRecord {
                    bytes: vec![0u8; layout.level.byte_length],
                    strings: vec![],
                    references: vec![
                        Q2ClassicReference {
                            field: "sight_client".to_string(),
                            index: -1,
                        },
                        Q2ClassicReference {
                            field: "current_entity".to_string(),
                            index: -1,
                        },
                    ],
                },
                entities: vec![(
                    0,
                    Q2ClassicRecord {
                        bytes: vec![0u8; layout.entity.byte_length],
                        strings: vec![
                            Q2ClassicString {
                                field: "classname".to_string(),
                                bytes: Some(classname.to_vec()),
                            },
                            Q2ClassicString {
                                field: "targetname".to_string(),
                                bytes: None,
                            },
                        ],
                        references: vec![
                            Q2ClassicReference {
                                field: "enemy".to_string(),
                                index: -1,
                            },
                            Q2ClassicReference {
                                field: "think".to_string(),
                                index: 0,
                            },
                        ],
                    },
                )],
            },
            &layout,
        )
        .expect("encode hub level.sav")
    };

    let base1_sav = make_level(b"worldspawn_base1\0");
    let base2_sav = make_level(b"worldspawn_base2\0");
    let base3_sav = make_level(b"worldspawn_base3\0");

    let cvars = encode_checkpoint_value(&json!({
        "dialect": "q2-classic",
        "variables": [
            {"name": "skill", "value": "2", "flags": 16},
            {"name": "coop", "value": "0", "flags": 16}
        ],
        "order": ["skill", "coop"]
    }))
    .expect("encode cvars");

    let module = ModuleIdentity {
        id: "q2:baseq2".to_string(),
        artifact_path: "baseq2/gamex86.dll".to_string(),
        digest: format!("sha256:{}", "a".repeat(64)),
        revision: "3.20".to_string(),
    };
    let original = Q2ClassicOriginalSave {
        module: module.clone(),
        map: "maps/base2.bsp".to_string(),
        autosave: false,
        server: Q2ClassicOriginalServerState {
            configstrings: vec![(CS_NAME as i64, "Installation".to_string())],
            portals: vec![(2, true), (9, true)],
            cvars,
        },
        game: game_bytes.clone(),
        level: Some(base2_sav.clone()),
        visited_levels: vec![
            GuestVisitedLevel {
                configstrings: vec![(CS_NAME as i64, "Outer Base".to_string())],
                portals: vec![(1, true)],
                map: "maps/base1.bsp".to_string(),
                level: base1_sav.clone(),
            },
            GuestVisitedLevel {
                configstrings: vec![(CS_NAME as i64, "Comm Center".to_string())],
                portals: vec![(4, true), (5, true)],
                map: "maps/base3.bsp".to_string(),
                level: base3_sav.clone(),
            },
        ],
    };

    // Checkpoint roundtrip for Q2ClassicOriginalSave.
    let checkpoint = encode_q2_classic_original_save(&original).expect("encode classic checkpoint");
    let decoded_ckpt = decode_q2_classic_original_save(
        &checkpoint,
        &Q2ClassicOriginalIdentity {
            module,
            map: "maps/base2.bsp".to_string(),
        },
    )
    .expect("decode classic checkpoint");
    assert_eq!(decoded_ckpt, original);

    // Export full hub folder, persist through Q2SaveStore (save -> copy -> load).
    let folder_files = q2_classic_folder(
        &original,
        &Q2ClassicFolderContext {
            map_command: "base2$from_base1".to_string(),
            clock: Q2ClassicFolderClock {
                hour: 18,
                minute: 30,
                month: 11,
                day: 27,
            },
        },
    )
    .expect("build classic save folder");
    assert_eq!(folder_files.len(), 8); // server.ssv, game.ssv, 3 * (.sav + .sv2)
    let digest = q2_files_digest(&folder_files);

    let root = temp_dir("q2-hub");
    let store = Q2SaveStore::new(root.to_string_lossy().into_owned());
    let file_map: Q2SaveFiles = folder_files.iter().cloned().collect();

    // Put a non-save sentinel in save2 to verify wipe/copy preserves non-save files
    // while replacing stale .sav/.sv2 files.
    let save2_dir = root.join("save2");
    std::fs::create_dir_all(&save2_dir).expect("create save2 dir");
    std::fs::write(save2_dir.join("stale.sav"), b"old").expect("write stale.sav");
    std::fs::write(save2_dir.join("notes.txt"), b"keep").expect("write notes.txt");

    store.save("save1", &file_map).expect("save to save1");
    assert_eq!(
        store.read(Q2_CURRENT_SAVE).expect("read current").len(),
        8,
        "save writes through save/current"
    );

    store.copy("save1", "save2").expect("copy save1 -> save2");
    assert!(!save2_dir.join("stale.sav").exists(), "stale .sav wiped");
    assert!(save2_dir.join("notes.txt").exists(), "non-save preserved");

    // Load save2 back through save/current and re-import the full hub unit.
    let loaded_map = store.load("save2").expect("load save2 via current");
    let loaded_vec: Vec<(String, Vec<u8>)> = loaded_map.into_iter().collect();
    assert_eq!(q2_files_digest(&loaded_vec), digest);

    let server_bytes = &loaded_vec
        .iter()
        .find(|(k, _)| k == "server.ssv")
        .unwrap()
        .1;
    let header = q2_classic_folder_header(server_bytes).expect("read header");
    assert_eq!(header.comment, "18:30 11/27  Installation");
    assert_eq!(header.map, "maps/base2.bsp");
    assert_eq!(header.spawn_point, "from_base1");
    assert!(!header.autosave);

    let imported = read_q2_classic_folder(&loaded_vec).expect("import hub folder");
    assert_eq!(imported.map, "maps/base2.bsp");
    assert_eq!(imported.spawn_point, "from_base1");
    assert!(!imported.autosave);
    assert_eq!(imported.game, game_bytes);
    assert_eq!(imported.level.as_deref(), Some(base2_sav.as_slice()));
    assert_eq!(imported.server_portals, vec![(2, true), (9, true)]);
    assert_eq!(imported.visited_levels.len(), 2);
    assert_eq!(imported.visited_levels[0].map, "maps/base1.bsp");
    assert_eq!(imported.visited_levels[0].level, base1_sav);
    assert_eq!(imported.visited_levels[0].portals, vec![(1, true)]);
    assert_eq!(imported.visited_levels[1].map, "maps/base3.bsp");
    assert_eq!(imported.visited_levels[1].level, base3_sav);
    assert_eq!(
        imported.visited_levels[1].portals,
        vec![(4, true), (5, true)]
    );

    // Autosave on entering a new map: current map has no .sav yet, visited hub levels carry over.
    let mut entering = original;
    entering.autosave = true;
    entering.level = None;
    let entering_files = q2_classic_folder(
        &entering,
        &Q2ClassicFolderContext {
            map_command: "base2$from_base1".to_string(),
            clock: Q2ClassicFolderClock {
                hour: 18,
                minute: 31,
                month: 11,
                day: 27,
            },
        },
    )
    .expect("build autosave folder");
    assert_eq!(entering_files.len(), 6); // no base2.sav / base2.sv2
    let entering_import = read_q2_classic_folder(&entering_files).expect("import autosave folder");
    assert!(entering_import.autosave);
    assert!(entering_import.level.is_none());
    assert_eq!(entering_import.visited_levels.len(), 2);

    let _ = std::fs::remove_dir_all(&root);
}

// ===========================================================================
// 3. KEX Quake II Rerelease JSON & `.pak.gz` (`g_save.cpp`)
// ===========================================================================

#[test]
fn kex_rerelease_golden_json_parse_utf8_and_special_floats() {
    // Golden game.ssv matching WriteGameJson in quake2-rerelease-dll/rerelease/g_save.cpp.
    // Includes leading UTF-8 BOM and non-ASCII UTF-8 string (exercises source_json UTF-8 fix).
    let golden_game = "\u{feff}{\n\
        \t\"save_version\": 1,\n\
        \t\"game\": {\n\
        \t\t\"helpmessage1\": \"Destroy security grid — Sector α\",\n\
        \t\t\"maxclients\": 1,\n\
        \t\t\"maxentities\": 2048,\n\
        \t\t\"autosaved\": false\n\
        \t},\n\
        \t\"clients\": [\n\
        \t\t{\n\
        \t\t\t\"pers\": {\n\
        \t\t\t\t\"health\": 100,\n\
        \t\t\t\t\"max_ammo\": [200, 100, 50, 200, 50, 50]\n\
        \t\t\t}\n\
        \t\t}\n\
        \t]\n\
    }";

    let decoded_game = decode_q2_rerelease_game(golden_game).expect("parse golden KEX game.ssv");
    assert_eq!(decoded_game.clients.len(), 1);
    let reencoded_game = encode_q2_rerelease_game(&decoded_game);
    let reparsed_game = decode_q2_rerelease_game(&reencoded_game).expect("reparse KEX game.ssv");
    assert_eq!(reparsed_game.game, decoded_game.game);
    assert_eq!(reparsed_game.clients, decoded_game.clients);

    // Golden level JSON matching WriteLevelJson in g_save.cpp:
    // Dotted FIELD_AUTO names, special floats (NaN, Infinity, -Infinity, -0.0),
    // string-keyed edict slots, and UTF-8 text.
    let golden_level = r#"{
        "save_version": 1,
        "level": {
            "time": 12500,
            "level_name": "Outer Base — Übung",
            "mapname": "base1",
            "valid_poi": true,
            "current_poi": [128.5, -64.0, 32.25],
            "current_poi_stage": 2,
            "current_poi_image": 5,
            "current_dynamic_poi": 17
        },
        "entities": {
            "0": {
                "classname": "worldspawn",
                "fog.color": [0.1, 0.2, 0.3],
                "fog.density": 0.0025,
                "fog.color_off": [0.0, 0.0, 0.0],
                "fog.density_off": -0.0,
                "fog.sky_factor": 0.5,
                "fog.sky_factor_off": 0.0
            },
            "1": {
                "classname": "player",
                "s.origin": [10.0, 20.0, 30.0],
                "special_nan": NaN,
                "special_inf": Infinity,
                "special_ninf": -Infinity
            },
            "42": {
                "classname": "func_wall",
                "bmodel_anim.start": 0,
                "bmodel_anim.end": 3,
                "bmodel_anim.style": 1,
                "bmodel_anim.speed": 100,
                "bmodel_anim.nowrap": true,
                "bmodel_anim.enabled": true
            }
        }
    }"#;

    let decoded_level =
        decode_q2_rerelease_level(golden_level).expect("parse golden KEX level JSON");
    assert_eq!(decoded_level.entities.len(), 3);
    assert_eq!(decoded_level.entities[0].0, 0);
    assert_eq!(decoded_level.entities[1].0, 1);
    assert_eq!(decoded_level.entities[2].0, 42);

    // Check POI & fog & brush animation helpers against golden parsed records.
    let SourceValue::Object(ref level_fields) = decoded_level.level else {
        panic!("level is object");
    };
    let poi = read_q2_poi(level_fields).expect("read POI");
    assert_eq!(
        poi,
        Q2PoiSave {
            valid: true,
            point: (128.5, -64.0, 32.25),
            stage: 2.0,
            image: 5.0,
            dynamic_entity: Some(17.0),
        }
    );

    let SourceValue::Object(ref world_fields) = decoded_level.entities[0].1 else {
        panic!("world is object");
    };
    let fog = read_q2_fog(world_fields).expect("read fog");
    assert_eq!(fog.color, (0.1, 0.2, 0.3));
    assert_eq!(fog.density, 0.0025);
    assert_eq!(fog.sky_factor, 0.5);

    let SourceValue::Object(ref brush_fields) = decoded_level.entities[2].1 else {
        panic!("brush is object");
    };
    let anim = read_q2_brush_animation(brush_fields).expect("read brush anim");
    assert_eq!(anim.end, 3.0);
    assert!(anim.no_wrap);
    assert!(anim.enabled);

    // Lossless special-float preservation across encode -> decode.
    let reencoded_level = encode_q2_rerelease_level(&decoded_level);
    assert!(reencoded_level.contains("NaN"));
    assert!(reencoded_level.contains("-Infinity"));
    assert!(reencoded_level.contains("-0.0"));
    let reparsed_level =
        decode_q2_rerelease_level(&reencoded_level).expect("reparse KEX level JSON");
    assert_eq!(reparsed_level.level, decoded_level.level);
    assert_eq!(reparsed_level.entities, decoded_level.entities);

    // Reject unsupported save_version and non-canonical entity indices.
    assert!(decode_q2_rerelease_game(r#"{"save_version":2,"game":{},"clients":[]}"#).is_err());
    assert!(
        decode_q2_rerelease_level(r#"{"save_version":1,"level":{},"entities":{"-1":{}}}"#).is_err()
    );
    assert!(
        decode_q2_rerelease_level(r#"{"save_version":1,"level":{},"entities":{"01":{}}}"#).is_err()
    );

    // Direct source_json roundtrip with special floats & UTF-8 escapes.
    let val = parse_source_json(r#"{"msg":"café \"ok\"","v":[NaN,Infinity,-Infinity,-0.0]}"#)
        .expect("parse source json");
    let written = write_source_json(&val);
    assert_eq!(parse_source_json(&written).expect("reparse"), val);
}

#[test]
fn kex_rerelease_field_writers_and_pak_gz_archive_roundtrip() {
    // Field helper write -> read roundtrips.
    let mut record = Vec::new();
    let fog = Q2FogSave {
        color: (0.2, 0.4, 0.6),
        density: 0.01,
        color_off: (0.05, 0.05, 0.05),
        density_off: 0.001,
        sky_factor: 0.75,
        sky_factor_off: 0.25,
    };
    write_q2_fog(&mut record, &fog);
    assert_eq!(read_q2_fog(&record).expect("read fog"), fog);

    let hfog = Q2HeightFogSave {
        falloff: 0.5,
        density: 0.2,
        start_color: (0.1, 0.2, 0.3),
        start_distance: 100.0,
        end_color: (0.4, 0.5, 0.6),
        end_distance: 800.0,
        falloff_off: 0.1,
        density_off: 0.05,
        start_color_off: (0.0, 0.0, 0.0),
        start_distance_off: 10.0,
        end_color_off: (0.0, 0.0, 0.0),
        end_distance_off: 20.0,
    };
    write_q2_height_fog(&mut record, &hfog);
    assert_eq!(read_q2_height_fog(&record).expect("read heightfog"), hfog);

    let anim = Q2BrushAnimationSave {
        start: 0.0,
        end: 4.0,
        style: 2.0,
        speed: 50.0,
        no_wrap: false,
        alternate_start: 5.0,
        alternate_end: 8.0,
        alternate_style: 1.0,
        alternate_speed: 25.0,
        alternate_no_wrap: true,
        enabled: true,
        alternate: true,
        currently_alternate: false,
        next_tick: 1000.0,
    };
    write_q2_brush_animation(&mut record, &anim);
    assert_eq!(
        read_q2_brush_animation(&record).expect("read brush anim"),
        anim
    );

    let poi = Q2PoiSave {
        valid: true,
        point: (1.0, 2.0, 3.0),
        stage: 1.0,
        image: 4.0,
        dynamic_entity: None,
    };
    write_q2_poi(&mut record, &poi);
    assert_eq!(read_q2_poi(&record).expect("read poi"), poi);

    let caps = vec![200.0, 100.0, 50.0, 300.0];
    write_q2_ammo_capacity(&mut record, &caps);
    assert_eq!(
        read_q2_ammo_capacity(&record).expect("read ammo caps"),
        caps
    );

    // KEX EVAS server.ssv + sparse .sv2 + gzipped PACK archive roundtrip.
    let server = Q2RereleaseServerSave {
        comment: "Outer Base".to_string(),
        map_command: "base1".to_string(),
        cvars: vec![
            SavedCvar {
                name: "gamename".to_string(),
                value: "baseq2".to_string(),
            },
            SavedCvar {
                name: "skill".to_string(),
                value: "1".to_string(),
            },
        ],
        timestamp: 1_700_000_123,
        kind: 0,
    };
    let server_bytes = encode_q2_rerelease_server(&server).expect("encode EVAS server.ssv");
    assert_eq!(&server_bytes[..4], b"EVAS");
    assert_eq!(
        decode_q2_rerelease_server(&server_bytes).expect("decode EVAS"),
        server
    );
    let info = decode_kex_q2_server_save(&server_bytes).expect("decode KEX server info");
    assert_eq!(info.game_directory.as_deref(), Some("baseq2"));
    assert_eq!(info.timestamp, 1_700_000_123);

    // Invalid kind (> 2) must fail on encode as well as decode.
    let mut bad_server = server.clone();
    bad_server.kind = 9;
    assert!(encode_q2_rerelease_server(&bad_server).is_err());

    let rr_portals = vec![(0, true), (3, true), (15, true)];
    let rr_portal_bytes = rerelease_portal_bytes(&rr_portals, 32).expect("encode rr portals");
    assert_eq!(rerelease_portals_from(&rr_portal_bytes), rr_portals);
    let rr_meta = Q2LevelMetadata {
        configstrings: vec![
            (0, "Outer Base".to_string()),
            (5000, "models/monsters/soldier/tris.md2".to_string()),
        ],
        portal_bytes: rr_portal_bytes,
    };
    let sv2_bytes = encode_q2_rerelease_level_metadata(&rr_meta).expect("encode rr .sv2");
    assert_eq!(
        decode_q2_rerelease_level_metadata(&sv2_bytes).expect("decode rr .sv2"),
        rr_meta
    );

    let game_json = br#"{"save_version":1,"game":{"maxclients":1},"clients":[{}]}"#.to_vec();
    let level_json = br#"{"save_version":1,"level":{"mapname":"base1"},"entities":{"0":{"classname":"worldspawn"}}}"#.to_vec();
    let packed = pack_kex_q2_save_archive(&[
        ("server.ssv".to_string(), server_bytes),
        ("game.ssv".to_string(), game_json.clone()),
        ("base1.sav".to_string(), level_json.clone()),
        ("base1.sv2".to_string(), sv2_bytes),
    ])
    .expect("pack .pak.gz");
    let archive = parse_kex_q2_save_archive(&packed).expect("parse .pak.gz");
    assert_eq!(archive.server, server);
    assert_eq!(
        archive.files,
        vec!["server.ssv", "game.ssv", "base1.sav", "base1.sv2"]
    );
    assert_eq!(archive.game.as_ref().unwrap()["save_version"], 1);

    // Rerelease slot naming and native checkpoint roundtrip.
    assert_eq!(rerelease_autosave_name(false), "save0");
    assert_eq!(rerelease_autosave_name(true), "coop_save0");
    assert_eq!(rerelease_slot_name("save3.pak.gz").unwrap(), "save3");

    let cvars_ckpt = encode_checkpoint_value(&json!({
        "dialect": "q2-rerelease",
        "variables": [{"name": "skill", "value": "1", "flags": 16}],
        "order": ["skill"]
    }))
    .expect("encode rr cvars");
    let module = ModuleIdentity {
        id: "q2:rerelease".to_string(),
        artifact_path: "rerelease/game_x64.dll".to_string(),
        digest: format!("sha256:{}", "b".repeat(64)),
        revision: "2023".to_string(),
    };
    let native_save = Q2RereleaseNativeSave {
        module: module.clone(),
        map: "maps/base2.bsp".to_string(),
        autosave: false,
        server_cvars: cvars_ckpt,
        server: Q2RereleaseLevelState {
            configstrings: vec![(0, "Installation".to_string())],
            portals: vec![(1, true)],
        },
        game: RereleaseSourceSave {
            native: game_json,
            deferred_damage: vec![],
            projections: vec![],
        },
        level: Some(RereleaseSourceSave {
            native: level_json.clone(),
            deferred_damage: vec![],
            projections: vec![(
                1,
                SavedActorId {
                    slot: 1,
                    generation: 1,
                },
            )],
        }),
        visited_levels: vec![Q2RereleaseVisitedLevel {
            version: 1,
            state: Q2RereleaseLevelState {
                configstrings: vec![(0, "Outer Base".to_string())],
                portals: vec![(0, true)],
            },
            map: "maps/base1.bsp".to_string(),
            level: RereleaseSourceSave {
                native: level_json,
                deferred_damage: vec![],
                projections: vec![],
            },
        }],
    };
    let record = encode_q2_rerelease_native_save(&native_save).expect("encode rr native ckpt");
    let decoded_native = decode_q2_rerelease_native_save(
        &record,
        &Q2RereleaseNativeIdentity {
            module,
            map: "maps/base2.bsp".to_string(),
        },
    )
    .expect("decode rr native ckpt");
    assert_eq!(decoded_native, native_save);
}

// ===========================================================================
// 4. Unified world snapshot & frame persistence roundtrip
// ===========================================================================

fn build_rich_save_image() -> (SaveImage, FullWorldState) {
    let world_state = FullWorldState {
        bodies: vec![FullBodyCheckpoint {
            actor: SavedActorId {
                slot: 1,
                generation: 2,
            },
            body: SavedBodyState {
                origin: (128.0, -64.5, 24.0),
                angles: (0.0, 90.0, 0.0),
                velocity: (12.5, 0.0, -4.0),
                bounds: [(-16.0, -16.0, -24.0), (16.0, 16.0, 32.0)],
                ground: Some(SavedActorId {
                    slot: 0,
                    generation: 1,
                }),
            },
            attachment: Some(SavedBodyAttachment {
                anchor: SavedActorId {
                    slot: 0,
                    generation: 1,
                },
                follow: SavedBodyFollow::Translation((0.0, 0.0, 4.0)),
            }),
            link_count: 3,
            linked: Some(LinkedBodySaved {
                state: SavedBodyState {
                    origin: (128.0, -64.5, 24.0),
                    angles: (0.0, 90.0, 0.0),
                    velocity: (12.5, 0.0, -4.0),
                    bounds: [(-16.0, -16.0, -24.0), (16.0, 16.0, 32.0)],
                    ground: None,
                },
                absolute_bounds: [(111.0, -81.5, -1.0), (145.0, -47.5, 57.0)],
            }),
        }],
        combat: vec![FullCombatCheckpoint {
            actor: SavedActorId {
                slot: 1,
                generation: 2,
            },
            state: SavedCombatState {
                health: 88.0,
                armor: ArmorState {
                    regular: RegularArmor::Q2 {
                        points: 100.0,
                        normal_protection: 0.8,
                        energy_protection: 0.6,
                        item: "q2:item_armor_body".to_string(),
                    },
                    powered: PoweredProtection::Shield { cells: 45.0 },
                },
                mass: 200.0,
                can_take_damage: true,
                invulnerable: false,
                team: Some("marine".to_string()),
                no_knockback: Some(false),
            },
        }],
        inventories: vec![FullInventoryCheckpoint {
            actor: SavedActorId {
                slot: 1,
                generation: 2,
            },
            entries: vec![
                InventoryEntry {
                    item: "q2:ammo_shells".to_string(),
                    count: 24.0,
                    capacity: 100.0,
                    count_policy: Some(InventoryCountPolicy::Stack),
                },
                InventoryEntry {
                    item: "q2:weapon_shotgun".to_string(),
                    count: 1.0,
                    capacity: 1.0,
                    count_policy: Some(InventoryCountPolicy::SourceCounter {
                        arithmetic: "int32".to_string(),
                    }),
                },
            ],
        }],
    };

    let raw = json!({
        "schemaVersion": SCHEMA_VERSION,
        "recipe": {
            "content": "q2:original:baseq2:3.20",
            "recipe": "q2-base",
            "map": {
                "geometry": { "requestedPath": "maps/base1.bsp" },
                "entities": { "content": "q2:original:baseq2:3.20" }
            },
            "mods": []
        },
        "frame": { "index": 420 },
        "nextEventSequence": 99,
        "actors": [
            {
                "slot": 0,
                "generation": 1,
                "lifetime": {
                    "kind": "active",
                    "owner": "world:simulation",
                    "definition": "q2:worldspawn"
                }
            },
            {
                "slot": 1,
                "generation": 2,
                "lifetime": {
                    "kind": "active",
                    "owner": "world:simulation",
                    "definition": "q2:player"
                }
            },
            {
                "slot": 2,
                "generation": 3,
                "lifetime": {
                    "kind": "free",
                    "freedAt": "410"
                }
            }
        ],
        "providers": [
            {
                "provider": "world:actors",
                "schema": "world:source-slots",
                "version": 1,
                "bytes": quake_persistence::save_value::bytes_json(&[0xde, 0xad, 0xbe, 0xef])
            }
        ],
        "bodies": world_state.bodies.iter().map(full_body_value).collect::<Vec<_>>(),
        "combat": world_state.combat.iter().map(full_combat_value).collect::<Vec<_>>(),
        "inventories": world_state.inventories.iter().map(full_inventory_value).collect::<Vec<_>>(),
        "thinks": [
            {
                "actor": { "slot": 1, "generation": 2 },
                "callback": "q2:player_think",
                "boundary": "after-physics",
                "sequence": 12
            }
        ],
        "consumption": []
    });

    let image = parse_save_image(&raw).expect("parse rich SaveImage");
    (image, world_state)
}

#[test]
fn unified_world_snapshot_save_load_roundtrip_all_codecs() {
    let (image, expected_world) = build_rich_save_image();
    assert_eq!(image.actors.len(), 3);
    assert_eq!(
        image.actors[2].lifetime,
        ActorLifetime::Free {
            freed_at: Some("410".to_string())
        }
    );
    assert_eq!(full_world_state_from_raw(&image), expected_world);

    // 1) save_image::encode_save_image -> read_save_header -> decode_save_image
    let encoded_img = encode_save_image(&image).expect("encode_save_image");
    let header = read_save_header(&encoded_img)
        .expect("read header")
        .expect("header present");
    assert_eq!(
        header,
        SaveHeader {
            map: "maps/base1.bsp".to_string(),
            content: "q2:original:baseq2:3.20".to_string(),
        }
    );
    let decoded_img = decode_save_image(&encoded_img).expect("decode_save_image");
    assert_eq!(decoded_img, image);
    assert_eq!(full_world_state_from_raw(&decoded_img), expected_world);

    // 2) save_envelope::encode_save_image -> decode_save_image -> re-encode (lossless!)
    let env_bytes = save_envelope::encode_save_image(&image).expect("save_envelope::encode");
    let env_header = save_envelope::read_save_header(&env_bytes).expect("envelope header");
    assert_eq!(env_header.map, "maps/base1.bsp");
    assert_eq!(env_header.content, "q2:original:baseq2:3.20");
    let env_decoded = save_envelope::decode_save_image(&env_bytes).expect("save_envelope::decode");
    assert_eq!(env_decoded, image);
    assert_eq!(full_world_state_from_raw(&env_decoded), expected_world);
    let env_reencoded = save_envelope::encode_save_image(&env_decoded).expect("re-encode envelope");
    assert_eq!(
        save_envelope::decode_save_image(&env_reencoded).expect("re-decode envelope"),
        image
    );

    // 3) Disk file roundtrip via save_envelope::{write,read}_save_image_file
    let dir = temp_dir("unified-envelope");
    let save_path = dir.join("slot1.qtsave");
    save_envelope::write_save_image_file(&image, &save_path).expect("write save file");
    let disk_header = save_envelope::read_save_header_file(&save_path)
        .expect("read header file")
        .expect("header on disk");
    assert_eq!(disk_header, env_header);
    let disk_image = save_envelope::read_save_image_file(&save_path).expect("read save file");
    assert_eq!(disk_image, image);
    assert_eq!(full_world_state_from_raw(&disk_image), expected_world);
    let _ = std::fs::remove_dir_all(&dir);

    // 4) write::write_save_image -> decode_saved_game & save_image::decode_save_image
    let written = write_save_image(&image);
    let SavedGame::Shared {
        image: from_dispatch,
    } = decode_saved_game(&written).expect("dispatch shared save")
    else {
        panic!("expected SavedGame::Shared");
    };
    assert_eq!(from_dispatch.actors, image.actors);
    assert_eq!(from_dispatch.providers, image.providers);
    assert_eq!(from_dispatch.thinks, image.thinks);
    assert_eq!(from_dispatch.inventories, image.inventories);
    assert_eq!(full_world_state_from_raw(&from_dispatch), expected_world);
    let from_img_decode = decode_save_image(&written).expect("decode write_save_image bytes");
    assert_eq!(from_img_decode.actors, image.actors);
    assert_eq!(full_world_state_from_raw(&from_img_decode), expected_world);

    // 5) Sidecar roundtrip & digest verification.
    let digest = quake_foundation::sha256(b"original-save-payload");
    let sidecar_bytes = encode_save_sidecar(&digest, &image);
    let sidecar_decoded = decode_save_sidecar(&sidecar_bytes, &digest).expect("decode sidecar");
    assert_eq!(sidecar_decoded.actors, image.actors);
    assert_eq!(sidecar_decoded.providers, image.providers);
    assert_eq!(full_world_state_from_raw(&sidecar_decoded), expected_world);
    let wrong_digest = quake_foundation::sha256(b"different-payload");
    assert!(decode_save_sidecar(&sidecar_bytes, &wrong_digest).is_none());

    // 6) Container & suite checkpoint helpers roundtrip.
    let body_ckpt = BodyCheckpoint {
        actor: SavedActorId {
            slot: 1,
            generation: 2,
        },
        link_count: 3,
    };
    assert_eq!(suite::round_trip_body(&body_ckpt).unwrap(), body_ckpt);
    let combat_ckpt = CombatCheckpoint {
        actor: SavedActorId {
            slot: 1,
            generation: 2,
        },
    };
    assert_eq!(
        suite::round_trip_combat(&combat_ckpt, 88.0, 200.0).unwrap(),
        combat_ckpt
    );
    let inv_ckpt = InventoryCheckpoint {
        actor: SavedActorId {
            slot: 1,
            generation: 2,
        },
        entry_count: 2,
    };
    let inv_entries = vec![
        ("q2:ammo_shells".to_string(), 24.0, 100.0),
        ("q2:weapon_shotgun".to_string(), 1.0, 1.0),
    ];
    assert_eq!(
        suite::round_trip_inventory(&inv_ckpt, &inv_entries).unwrap(),
        (inv_ckpt, inv_entries)
    );
    let payload = suite::round_trip_container(
        &container::SaveHeader {
            map: "maps/base1.bsp".to_string(),
            content: "content:q2-base".to_string(),
        },
        b"checkpoint-body",
    )
    .expect("round_trip_container");
    assert_eq!(payload, b"checkpoint-body");

    let subset_rt = suite::round_trip_image(&image).expect("suite::round_trip_image");
    assert_eq!(subset_rt.actors, image.actors);
    assert_eq!(subset_rt.providers, image.providers);
    assert_eq!(subset_rt.thinks, image.thinks);
    assert_eq!(subset_rt.bodies, image.bodies);
    assert_eq!(subset_rt.combat, image.combat);
    assert_eq!(
        image.providers,
        vec![ProviderCheckpoint {
            provider: "world:actors".to_string(),
            schema: "world:source-slots".to_string(),
            version: 1,
            bytes: vec![0xde, 0xad, 0xbe, 0xef],
        }]
    );
    assert_eq!(
        image.thinks,
        vec![ThinkCheckpoint {
            actor: SavedActorId {
                slot: 1,
                generation: 2,
            },
            callback: "q2:player_think".to_string(),
            boundary: "after-physics".to_string(),
            sequence: 12,
        }]
    );
}

struct TestFrameDecoder;

impl UnifiedFrameDecoder for TestFrameDecoder {
    fn world(&self) -> Option<&SceneSnapshotWorld> {
        None
    }

    fn resource(
        &self,
        _key: &UnifiedResourceKey,
    ) -> Result<ResolvedResourceReference, SaveFormatError> {
        Err(SaveFormatError {
            path: "resource".to_string(),
            message: "unused in pure decode".to_string(),
        })
    }

    fn model(
        &self,
        _key: &UnifiedResourceKey,
        _brush_model: Option<i64>,
    ) -> Result<DecodedModel, SaveFormatError> {
        Err(SaveFormatError {
            path: "model".to_string(),
            message: "unused in pure decode".to_string(),
        })
    }
}

#[test]
fn unified_frame_deflate_encode_decode_roundtrip() {
    let model_digest = format!("sha256:{}", "b".repeat(64));
    let world_digest = format!("sha256:{}", "a".repeat(64));
    let content_id = "q1:original:id1:1.06";
    let decoder = TestFrameDecoder;

    let frame_value = json!({
        "schema": UNIFIED_FRAME_SCHEMA,
        "version": UNIFIED_FRAME_VERSION,
        "epoch": 7,
        "output": {
            "snapshot": {
                "frame": {
                    "frame": 120,
                    "time": { "kind": "seconds", "value": 12.5 },
                    "elapsed": { "kind": "seconds", "value": 0.016 },
                    "phase": "frame-exit"
                },
                "actors": [
                    {
                        "id": { "slot": 1, "generation": 1 },
                        "owner": "world:simulation",
                        "definition": "q1:player"
                    }
                ],
                "bodies": [
                    {
                        "actor": { "slot": 1, "generation": 1 },
                        "body": {
                            "origin": { "x": 10.0, "y": 20.0, "z": 30.0 },
                            "angles": { "x": 0.0, "y": 90.0, "z": 0.0 },
                            "velocity": { "x": 0.0, "y": 0.0, "z": 0.0 },
                            "bounds": {
                                "min": { "x": -16.0, "y": -16.0, "z": -24.0 },
                                "max": { "x": 16.0, "y": 16.0, "z": 32.0 }
                            },
                            "ground": null
                        }
                    }
                ],
                "inventories": [
                    {
                        "actor": { "slot": 1, "generation": 1 },
                        "entries": [
                            {
                                "item": "q1:ammo_shells",
                                "count": 25,
                                "capacity": 100
                            }
                        ]
                    }
                ],
                "configurations": [
                    {
                        "actor": { "slot": 1, "generation": 1 },
                        "movement": { "provider": "q1:movement", "content": content_id },
                        "character": {
                            "definition": { "provider": "q1:character", "content": content_id },
                            "appearance": { "provider": "q1:player_model", "content": content_id }
                        },
                        "weapons": [{ "provider": "q1:shotgun", "content": content_id }],
                        "inventory": { "provider": "q1:inventory", "content": content_id }
                    }
                ],
                "scene": {
                    "world": null,
                    "time": { "kind": "seconds", "value": 12.5 },
                    "areaBits": null,
                    "entities": [
                        {
                            "resource": {
                                "content": content_id,
                                "path": "progs/player.mdl",
                                "digest": model_digest,
                                "byteLength": 4096
                            },
                            "brushModel": null,
                            "actor": { "slot": 1, "generation": 1 },
                            "transform": {
                                "origin": { "x": 10.0, "y": 20.0, "z": 30.0 },
                                "axis": [
                                    { "x": 1.0, "y": 0.0, "z": 0.0 },
                                    { "x": 0.0, "y": 1.0, "z": 0.0 },
                                    { "x": 0.0, "y": 0.0, "z": 1.0 }
                                ],
                                "scale": { "x": 1.0, "y": 1.0, "z": 1.0 }
                            },
                            "previousOrigin": { "x": 9.0, "y": 20.0, "z": 30.0 },
                            "pose": {
                                "kind": "frame",
                                "frame": 5,
                                "previousFrame": 4,
                                "backLerp": 0.25
                            },
                            "skin": 0,
                            "color": { "x": 1.0, "y": 1.0, "z": 1.0, "w": 1.0 },
                            "shaderTime": { "kind": "seconds", "value": 12.5 },
                            "flags": { "kind": "q1", "bits": 0 },
                            "lightingOrigin": { "x": 10.0, "y": 20.0, "z": 30.0 },
                            "shadowPlane": 0.0,
                            "attachments": []
                        }
                    ],
                    "lights": [
                        {
                            "origin": { "x": 0.0, "y": 0.0, "z": 64.0 },
                            "color": { "x": 1.0, "y": 0.9, "z": 0.7 },
                            "radius": 200.0,
                            "additive": false,
                            "profile": { "kind": "q1" }
                        },
                        {
                            "origin": { "x": 32.0, "y": 0.0, "z": 64.0 },
                            "color": { "x": 0.5, "y": 0.7, "z": 1.0 },
                            "radius": 150.0,
                            "additive": true,
                            "profile": {
                                "kind": "q2",
                                "scale": 1.0,
                                "cone": null,
                                "shadow": { "kind": "none" }
                            }
                        }
                    ],
                    "particles": [
                        {
                            "kind": "indexed",
                            "origin": { "x": 1.0, "y": 2.0, "z": 3.0 },
                            "size": 2.0,
                            "paletteIndex": 15,
                            "alpha": 1.0
                        }
                    ],
                    "lightStyles": [
                        { "kind": "q1", "style": 0, "value": 1.0 }
                    ]
                }
            }
        },
        "models": [],
        "characters": [],
        "worldText": [],
        "player": {
            "actor": { "slot": 1, "generation": 1 },
            "view": {
                "origin": { "x": 10.0, "y": 20.0, "z": 52.0 },
                "angles": { "x": 0.0, "y": 90.0, "z": 0.0 },
                "viewHeight": 22.0,
                "fieldOfView": 90.0,
                "kickAngles": { "x": 0.0, "y": 0.0, "z": 0.0 },
                "blend": { "x": 0.0, "y": 0.0, "z": 0.0, "w": 0.0 }
            },
            "ui": {
                "health": 100.0,
                "armor": {
                    "regular": { "kind": "none" },
                    "powered": { "kind": "none" }
                },
                "activeWeapon": "q1:shotgun",
                "ammo": { "item": "q1:ammo_shells", "count": 25.0 },
                "inventory": [],
                "arsenalWarning": "none",
                "powerups": [],
                "items": [],
                "weaponStatus": null
            }
        },
        "acknowledgedInput": 42,
        "prediction": quake_persistence::save_value::bytes_json(&[1, 2, 3, 4])
    });

    let encoded = encode_unified_frame(&frame_value).expect("encode unified frame");
    let prepared = read_unified_frame(&encoded).expect("read unified frame");
    assert_eq!(prepared.epoch, 7);
    assert_eq!(prepared.value, frame_value);

    let decoded = decode_unified_frame(&encoded, &decoder).expect("decode unified frame");
    assert_eq!(decoded.epoch, 7);
    assert_eq!(decoded.value, frame_value);

    // Non-null wire world with no local world must be rejected by the world gate.
    let mut mismatched = frame_value;
    mismatched["output"]["snapshot"]["scene"]["world"] = json!({
        "content": content_id,
        "path": "maps/e1m1.bsp",
        "digest": world_digest,
        "byteLength": 1024
    });
    let mismatched_bytes = encode_unified_frame(&mismatched).expect("encode mismatched");
    assert!(decode_unified_frame(&mismatched_bytes, &decoder).is_err());
}
