// SPDX-License-Identifier: GPL-2.0-or-later
//! Wave 2 I/O, Networking, Demo, Persistence, Weapon Tool & Concurrent Multi-Mod
//! Parity Test Suite (`neon-cli-io-mods`).
//!
//! Proves:
//! (a) ZERO `QTUC` bytes on native NQ15/QW28/Q2(34/35/36/1038/2023)/Q3(68) wire
//!     packets and ZERO `QAKF` bytes in `.dem`/`.qwd`/`.mvd`/`.dm2`/`.dm_68` demos;
//! (b) 1:1 roundtrip of `.dem`, `.qwd`, `.mvd`, `.dm2`, `.dm_68`, and `.quni` via
//!     `DemoSessionController` (`record`/`stop`/`playdemo`/`timedemo`);
//! (c) Q1 v5/v6 `.sav`, Q2 multi-map hub `map$spawnpoint` + `*newunit` + `& 0xff`
//!     `crosslevel_flags` + `SV_CopySaveGame` `Q2SaveStore`, KEX Q2 `.pak.gz`/JSON,
//!     and unified `QTSAVE5` world save roundtrips;
//! (d) `weapon_tool` reading/inspecting directly from temp `.pak` and `.pk3` archives;
//! (e) `LiveModSupervisorBridge` running a real QuakeC `.dat` + Q2 C-ABI guest +
//!     Q3 `.qvm` concurrently in one tick (`Observe -> Transform -> Replace`) with
//!     `guest_owned_entity_ids` deduplication and `--weapon-behavior` slot overrides.

#[path = "../src/mod_supervisor_bridge.rs"]
pub mod mod_supervisor_bridge;
#[path = "../src/network_host.rs"]
pub mod network_host;
#[path = "../src/weapon_tool.rs"]
pub mod weapon_tool;

use std::ffi::c_int;
use std::fs;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mod_supervisor_bridge::{
    BridgeUserCmd, HostEntitySnapshot, LiveModSupervisorBridge, ModBridgeConfig, QvmEntityRegion,
};
use network_host::demo_persistence::{
    decode_unified_world_bytes, parse_legacy_q1_sav, read_kex_q2_save_archive,
    save_unified_world_image, write_kex_q2_save_archive, write_legacy_q1_sav, DemoCommandOutput,
    DemoFormat, DemoKeyframe, DemoPlayer, DemoRecorder, DemoSessionController, KexQ2SaveBundle,
    LegacyQ1Save, Q1WorldSnapshot, Q2HubLevelState, Q2HubSaveManager,
};
use network_host::{LiveUdpHost, NetworkEvent, ProtocolFamily};
use quake_guest::concurrent_supervisor::{
    FloorPlaneTraceHost, GuestLanguage, ModCompositionMode, OpenSpaceTraceHost, Q2SharedEdictC,
    Q2SharedHostImportC, Q3_SHARED_ENTITY_STRIDE,
};
use quake_guest::qc_builtins::QcHostKind;
use quake_guest::qvm_image::{QvmOpcode, QVM_MAGIC};

const OP_DONE: u16 = 0;
use quake_persistence::q2_containers::SavedCvar;
use quake_persistence::save_image::{SaveImage, SCHEMA_VERSION};
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "quake_anthology_iomod_{tag}_{}_{}",
        std::process::id(),
        nanos
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Build a valid QuakeC v6 `progs.dat` binary with `StartFrame` executing a real
/// entity-mutation instruction (`ent1.health = 77.0`) followed by `OP_DONE`.
fn build_synthetic_quakec_dat() -> Vec<u8> {
    // String table: "\0StartFrame\0health\0origin\0velocity\0angles\0time\0frametime\0self\0"
    let mut strings = Vec::new();
    let mut push_str = |s: &str| -> u32 {
        let ofs = strings.len() as u32;
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
        ofs
    };
    let _empty = push_str("");
    let s_start_frame = push_str("StartFrame");
    let s_file = push_str("mod.qc");
    let s_health = push_str("health");
    let s_origin = push_str("origin");
    let s_velocity = push_str("velocity");
    let s_angles = push_str("angles");
    let s_time = push_str("time");
    let s_frametime = push_str("frametime");
    let s_self = push_str("self");

    // Global layout (words):
    // 0..28: reserved OFS_NULL/RETURN/PARMS
    // 28: self (entity ref = 0; world=0, ent1 = stride = 12*4 = 48)
    // 29: time
    // 30: frametime
    // 31: const_ent1_ref (slot 1 * classic NetQuake edict stride = 96 + 12*4 = 144)
    // 32: const_field_health (int 0 -> field word 0)
    // 33: const_new_health (float 77.0)
    // 34: tmp_ptr (pointer to ent1.health)
    let mut globals = vec![0u32; 40];
    globals[31] = 96 + 12 * 4; // slot 1 * classic NetQuake edict stride (144 bytes)
    globals[32] = 0; // health field offset = 0
    globals[33] = 77.0f32.to_bits();

    // Entity fields (12 words):
    // 0: health (float), 1..4: origin (vector), 4..7: velocity (vector), 7..10: angles (vector)
    // 10..12: padding
    let field_defs: [(u16, u16, u32); 4] = [
        (2, 0, s_health),   // ev_float
        (3, 1, s_origin),   // ev_vector
        (3, 4, s_velocity), // ev_vector
        (3, 7, s_angles),   // ev_vector
    ];
    let global_defs: [(u16, u16, u32); 3] = [
        (4, 28, s_self),      // ev_entity
        (2, 29, s_time),      // ev_float
        (2, 30, s_frametime), // ev_float
    ];

    // Statements:
    // 0: OP_DONE (0)
    // 1: OP_ADDRESS (30): a=31 (ent1 ref), b=32 (health field), c=34 (tmp_ptr)
    // 2: OP_STOREP_F (37): a=33 (77.0), b=34 (tmp_ptr), c=0
    // 3: OP_DONE (0)
    let statements: [(u16, i16, i16, i16); 4] = [
        (OP_DONE, 0, 0, 0),
        (30, 31, 32, 34), // OP_ADDRESS
        (37, 33, 34, 0),  // OP_STOREP_F
        (OP_DONE, 0, 0, 0),
    ];

    // Functions: 0 = null, 1 = StartFrame (first_statement = 1)
    let mut funcs_bytes = Vec::new();
    // Function 0 (36 bytes)
    funcs_bytes.extend_from_slice(&[0u8; 36]);
    // Function 1: StartFrame
    let mut f1 = Vec::new();
    f1.extend_from_slice(&1i32.to_le_bytes()); // first_statement
    f1.extend_from_slice(&35i32.to_le_bytes()); // parm_start
    f1.extend_from_slice(&0i32.to_le_bytes()); // locals
    f1.extend_from_slice(&0i32.to_le_bytes()); // profile
    f1.extend_from_slice(&s_start_frame.to_le_bytes()); // s_name
    f1.extend_from_slice(&s_file.to_le_bytes()); // s_file
    f1.extend_from_slice(&0i32.to_le_bytes()); // numparms
    f1.extend_from_slice(&[0u8; 8]); // parm_size[8]
    assert_eq!(f1.len(), 36);
    funcs_bytes.extend_from_slice(&f1);

    let mut stmt_bytes = Vec::new();
    for (op, a, b, c) in statements {
        stmt_bytes.extend_from_slice(&op.to_le_bytes());
        stmt_bytes.extend_from_slice(&a.to_le_bytes());
        stmt_bytes.extend_from_slice(&b.to_le_bytes());
        stmt_bytes.extend_from_slice(&c.to_le_bytes());
    }
    let mut gdef_bytes = Vec::new();
    for (ty, ofs, name) in global_defs {
        gdef_bytes.extend_from_slice(&ty.to_le_bytes());
        gdef_bytes.extend_from_slice(&ofs.to_le_bytes());
        gdef_bytes.extend_from_slice(&name.to_le_bytes());
    }
    let mut fdef_bytes = Vec::new();
    for (ty, ofs, name) in field_defs {
        fdef_bytes.extend_from_slice(&ty.to_le_bytes());
        fdef_bytes.extend_from_slice(&ofs.to_le_bytes());
        fdef_bytes.extend_from_slice(&name.to_le_bytes());
    }
    let mut glob_bytes = Vec::new();
    for w in &globals {
        glob_bytes.extend_from_slice(&w.to_le_bytes());
    }

    let header_len = 60u32;
    let ofs_statements = header_len;
    let ofs_globaldefs = ofs_statements + stmt_bytes.len() as u32;
    let ofs_fielddefs = ofs_globaldefs + gdef_bytes.len() as u32;
    let ofs_functions = ofs_fielddefs + fdef_bytes.len() as u32;
    let ofs_strings = ofs_functions + funcs_bytes.len() as u32;
    let ofs_globals = ofs_strings + strings.len() as u32;

    let mut out = Vec::new();
    out.extend_from_slice(&6i32.to_le_bytes()); // version 6
    out.extend_from_slice(&5927i32.to_le_bytes()); // crc
    out.extend_from_slice(&ofs_statements.to_le_bytes());
    out.extend_from_slice(&(statements.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_globaldefs.to_le_bytes());
    out.extend_from_slice(&(global_defs.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_fielddefs.to_le_bytes());
    out.extend_from_slice(&(field_defs.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_functions.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes()); // numfunctions
    out.extend_from_slice(&ofs_strings.to_le_bytes());
    out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    out.extend_from_slice(&ofs_globals.to_le_bytes());
    out.extend_from_slice(&(globals.len() as u32).to_le_bytes());
    out.extend_from_slice(&12u32.to_le_bytes()); // entityfields (12 words = 48 bytes)
    assert_eq!(out.len(), header_len as usize);

    out.extend_from_slice(&stmt_bytes);
    out.extend_from_slice(&gdef_bytes);
    out.extend_from_slice(&fdef_bytes);
    out.extend_from_slice(&funcs_bytes);
    out.extend_from_slice(&strings);
    out.extend_from_slice(&glob_bytes);
    out
}

/// Build a valid Q3 `.qvm` image whose `vmMain` writes `armor = 42` into
/// shared entity slot 2 at `entity_base + 2 * 64 + 48`.
fn build_synthetic_q3_qvm(entity_base: i32) -> Vec<u8> {
    let mut code = Vec::new();
    let push_op = |buf: &mut Vec<u8>, op: QvmOpcode, imm: Option<i32>| {
        buf.push(op as u8);
        if let Some(v) = imm {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    };
    let target_addr = entity_base + 2 * (Q3_SHARED_ENTITY_STRIDE as i32) + 48; // slot 2 armor
                                                                               // ENTER 16
    push_op(&mut code, QvmOpcode::Enter, Some(16));
    // *(int32*)target_addr = 42
    push_op(&mut code, QvmOpcode::Const, Some(target_addr));
    push_op(&mut code, QvmOpcode::Const, Some(42));
    push_op(&mut code, QvmOpcode::Store4, None);
    // return 0
    push_op(&mut code, QvmOpcode::Const, Some(0));
    push_op(&mut code, QvmOpcode::Leave, Some(16));

    let instruction_count = 6u32;
    let code_offset = 32u32;
    let code_length = code.len() as u32;
    let data_offset = code_offset + code_length;
    let data_length = 256u32;
    let lit_length = 0u32;
    let bss_length = 4096u32;

    let mut out = Vec::new();
    out.extend_from_slice(&QVM_MAGIC.to_le_bytes());
    out.extend_from_slice(&instruction_count.to_le_bytes());
    out.extend_from_slice(&code_offset.to_le_bytes());
    out.extend_from_slice(&code_length.to_le_bytes());
    out.extend_from_slice(&data_offset.to_le_bytes());
    out.extend_from_slice(&data_length.to_le_bytes());
    out.extend_from_slice(&lit_length.to_le_bytes());
    out.extend_from_slice(&bss_length.to_le_bytes());
    assert_eq!(out.len(), 32);
    out.extend_from_slice(&code);
    out.extend(std::iter::repeat_n(0u8, data_length as usize));
    out
}

/// Build a minimal valid `.pak` archive containing `(name, bytes)` entries.
fn build_pak_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut data_block = Vec::new();
    let mut dir_entries = Vec::new();
    let mut offset = 12u32;
    for &(name, payload) in entries {
        let mut entry = [0u8; 64];
        let nb = name.as_bytes();
        let copy_len = nb.len().min(55);
        entry[..copy_len].copy_from_slice(&nb[..copy_len]);
        entry[56..60].copy_from_slice(&offset.to_le_bytes());
        entry[60..64].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        dir_entries.extend_from_slice(&entry);
        data_block.extend_from_slice(payload);
        offset += payload.len() as u32;
    }
    let dir_offset = 12u32 + data_block.len() as u32;
    let dir_len = dir_entries.len() as u32;
    let mut pak = Vec::new();
    pak.extend_from_slice(b"PACK");
    pak.extend_from_slice(&dir_offset.to_le_bytes());
    pak.extend_from_slice(&dir_len.to_le_bytes());
    pak.extend_from_slice(&data_block);
    pak.extend_from_slice(&dir_entries);
    pak
}

/// Build a minimal valid uncompressed (stored) `.pk3` ZIP archive.
fn build_stored_pk3_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    fn crc32_ieee(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, payload) in entries {
        let local_offset = out.len() as u32;
        let crc = crc32_ieee(payload);
        let len = payload.len() as u32;
        let nb = name.as_bytes();
        // Local file header (30 bytes)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored (method 0)
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(nb);
        out.extend_from_slice(payload);

        // Central directory header (46 bytes)
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(nb);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    // EOCD (22 bytes)
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// (a) Prove ZERO `QTUC` bytes ever appear on native NQ15, QW28, Q2 (34/35/36/1038/2023),
/// and Q3 (68) wire packets (even during state sync, chat, and game events!), AND ZERO
/// `QAKF` bytes ever appear in `.dem`/`.qwd`/`.mvd`/`.dm2`/`.dm_68` demos.
#[test]
fn native_wire_packets_have_zero_qtuc_and_native_demos_have_zero_qakf() {
    // Wire sniffer proxy helper: intercepts every raw UDP packet forwarded between client & server.
    fn capture_native_exchange(server_kind: &str, client_kind: &str, proto: u32) -> Vec<Vec<u8>> {
        let mut server =
            LiveUdpHost::bind_server(server_kind, "127.0.0.1", 0).expect("bind server");
        server.configure_protocol(proto, false);
        let server_addr = server.local_addr;

        // Sniffer socket acts as client's remote endpoint and forwards all bytes to server.
        let proxy = UdpSocket::bind("127.0.0.1:0").expect("bind proxy");
        proxy.set_nonblocking(true).expect("nonblocking");
        let proxy_addr = proxy.local_addr().unwrap();

        let mut client =
            LiveUdpHost::open_client(client_kind, &proxy_addr.to_string()).expect("open client");
        client.configure_protocol(proto, false);
        let client_addr = SocketAddr::new(server_addr.ip(), client.local_addr.port());

        let mut captured = Vec::new();
        let mut buf = [0u8; 4096];

        let mut forward = |captured: &mut Vec<Vec<u8>>| {
            while let Ok((len, from)) = proxy.recv_from(&mut buf) {
                let pkt = buf[..len].to_vec();
                captured.push(pkt.clone());
                let dst: SocketAddr = if from.port() == client_addr.port() {
                    server_addr
                } else {
                    client_addr
                };
                let _ = proxy.send_to(&pkt, dst);
            }
        };

        for _ in 0..40 {
            forward(&mut captured);
            let _ = server.pump("NativeServer", "e1m1", 1);
            forward(&mut captured);
            let _ = client.pump("NativeClient", "e1m1", 1);
            if client.connected && !server.active_peers().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(
            client.connected,
            "native {client_kind} proto {proto} should connect through proxy"
        );

        // Exercise live state sync, chat, and event broadcast on BOTH client & server!
        client.send_player_state_now([120.0, -40.0, 24.0], 90.0, -5.0, 3);
        client.send_chat("Ranger", "hello native wire");
        client.broadcast_event("FRAG", "Ranger>Grunt");
        server.send_player_state_now([120.0, -40.0, 24.0], 90.0, -5.0, 3);
        server.send_chat("Server", "welcome native");
        server.broadcast_event("ROUND", "start");

        for _ in 0..25 {
            forward(&mut captured);
            let _ = server.pump("NativeServer", "e1m1", 1);
            forward(&mut captured);
            let _ = client.pump("NativeClient", "e1m1", 1);
            std::thread::sleep(Duration::from_millis(3));
        }
        captured
    }

    let native_matrix = [
        ("native-server", "q1-client", 15u32),
        ("qw-server", "qw-client", 28),
        ("q2-server", "q2-client", 34),
        ("q2-server", "q2-client", 35),
        ("q2-server", "q2-client", 36),
        ("q2-server", "q2-client", 1038),
        ("q2-server", "q2-client", 2023),
        ("q3-server", "q3-client", 68),
    ];

    for (srv, cli, proto) in native_matrix {
        let packets = capture_native_exchange(srv, cli, proto);
        assert!(
            packets.len() >= 4,
            "expected live datagrams for {cli} proto {proto}"
        );
        for pkt in &packets {
            assert!(
                !pkt.windows(4).any(|w| w == b"QTUC"),
                "native {cli} proto {proto} emitted forbidden QTUC bytes!"
            );
            assert!(
                !pkt.windows(4).any(|w| w == b"QUNI"),
                "native {cli} proto {proto} must not emit unified QUNI frames!"
            );
        }
    }

    // Also verify ZERO QAKF bytes in all native demo recordings!
    for fmt in [
        DemoFormat::Q1Dem,
        DemoFormat::QwQwd,
        DemoFormat::Q2Mvd,
        DemoFormat::Q2Dm2,
        DemoFormat::Q3Dm68,
    ] {
        let mut rec = DemoRecorder::new(fmt, 0);
        rec.record_keyframe(&DemoKeyframe {
            time_secs: 0.05,
            origin: [64.0, 128.0, 32.0],
            angles: [5.0, 90.0, 0.0],
            weapon_slot: 3,
            health: 100,
            armor: 50,
            map_name: "e1m1".to_string(),
        });
        let bytes = rec.finish_bytes().expect("finish demo");
        assert!(
            !bytes.windows(4).any(|w| w == b"QAKF"),
            "native demo {fmt:?} must never contain fake QAKF header!"
        );
    }

    // Verify Unified session uses explicit QUNI framing (and never QTUC).
    let mut u_srv = LiveUdpHost::bind_server("unified-server", "127.0.0.1", 0).unwrap();
    let mut u_cli =
        LiveUdpHost::open_client("unified-client", &u_srv.local_addr.to_string()).unwrap();
    for _ in 0..25 {
        let _ = u_srv.pump("Unified", "mix", 1);
        let _ = u_cli.pump("Client", "mix", 1);
        if u_cli.connected && !u_srv.active_peers().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(u_cli.connected);
    u_cli.send_player_state_now([10.0, 20.0, 30.0], 45.0, 0.0, 4);
    u_cli.send_chat("Ranger", "mixed-era");
    for _ in 0..20 {
        let _ = u_srv.pump("Unified", "mix", 1);
        if !u_srv.active_peers().is_empty() && u_srv.active_peers()[0].weapon_slot == 4 {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert_eq!(u_srv.active_peers()[0].weapon_slot, 4);
    assert!(u_srv.drain_events().iter().any(|ev| matches!(
        ev,
        NetworkEvent::Chat { sender, text, .. } if sender == "Ranger" && text == "mixed-era"
    )));
    assert_eq!(u_srv.protocol_family(), ProtocolFamily::Unified);
}

/// (b) Prove 1:1 roundtrip of `.dem`, `.qwd`, `.mvd`, `.dm2`, `.dm_68`, and `.quni`
/// via `DemoSessionController` (`record`, `stop`, `playdemo`, `timedemo`).
#[test]
fn demo_session_controller_record_stop_playdemo_timedemo_all_formats() {
    let dir = temp_dir("demos");
    let mut ctrl = DemoSessionController::new();

    for (name, fmt) in [
        ("q1_run", DemoFormat::Q1Dem),
        ("qw_run", DemoFormat::QwQwd),
        ("mvd_run", DemoFormat::Q2Mvd),
        ("q2_run", DemoFormat::Q2Dm2),
        ("q3_run", DemoFormat::Q3Dm68),
        ("uni_run", DemoFormat::UnifiedQuni),
    ] {
        let started = ctrl
            .execute_command(&format!("record {name}"), &dir, fmt)
            .expect("record start");
        assert!(matches!(
            started,
            DemoCommandOutput::RecordingStarted { format, .. } if format == fmt
        ));
        assert!(ctrl.is_recording());

        for i in 0..5usize {
            ctrl.record_frame(&DemoKeyframe {
                time_secs: i as f32 * 0.1,
                origin: [16.0 + i as f32 * 8.0, -32.0, 24.0],
                angles: [0.0, (i as f32) * 30.0, 0.0],
                weapon_slot: 2 + (i as u8 % 3),
                health: 100 - (i as i16 * 5),
                armor: 50,
                map_name: "e1m1".to_string(),
            });
        }

        let stopped = ctrl.execute_command("stop", &dir, fmt).expect("stop");
        let saved_path = match stopped {
            DemoCommandOutput::RecordingStopped { path, frames } => {
                assert_eq!(frames, 5);
                path
            }
            other => panic!("unexpected stop output: {other:?}"),
        };
        let raw_bytes = fs::read(&saved_path).expect("read saved demo");
        assert!(
            !raw_bytes.windows(4).any(|w| w == b"QAKF"),
            "{name} must not contain QAKF"
        );

        let played = ctrl
            .execute_command(&format!("playdemo {name}"), &dir, fmt)
            .expect("playdemo");
        assert!(matches!(
            played,
            DemoCommandOutput::PlaybackStarted { format, frames: 5, .. } if format == fmt
        ));
        let cam = ctrl.tick_playdemo(0.0).expect("sample playdemo frame 0");
        assert!(
            (cam.origin[0] - 16.0).abs() < 1.0,
            "format={fmt:?} expected origin[0]~=16.0 got cam={cam:?}"
        );
        assert_eq!(cam.health, 100);
        let _ = ctrl
            .execute_command("stop", &dir, fmt)
            .expect("stop playdemo");

        let timed = ctrl
            .execute_command(&format!("timedemo {name}"), &dir, fmt)
            .expect("timedemo");
        match timed {
            DemoCommandOutput::TimedemoComplete(summary) => {
                assert_eq!(summary.format, fmt);
                assert_eq!(summary.frames, 5);
                assert!(summary.elapsed_secs > 0.0);
                assert!(summary.fps.is_finite() && summary.fps > 0.0);
                let line = summary.format_console_line();
                assert!(line.contains("5 frames") && line.contains("fps"));
            }
            other => panic!("unexpected timedemo output: {other:?}"),
        }

        // Verify direct DemoPlayer::load parity as well.
        let reloaded = DemoPlayer::load(&saved_path).expect("DemoPlayer::load");
        assert_eq!(reloaded.frames().len(), 5);
    }

    let _ = fs::remove_dir_all(&dir);
}

/// (c) Prove full persistence container roundtrips:
/// Q1 v5/v6 `.sav`, Q2 multi-map hub `map$spawnpoint` + `*newunit` + `& 0xff`
/// `crosslevel_flags` + `SV_CopySaveGame` `Q2SaveStore`, KEX Q2 JSON/`.pak.gz`,
/// and unified `QTSAVE5` world save.
#[test]
fn persistence_q1_sav_q2_hub_store_kex_and_unified_world_roundtrips() {
    let dir = temp_dir("saves");

    // 1. Classic Quake 1 v5 `.sav` (39-char `_`-escaped comment, 16 parms, 64 lightstyles, edicts)
    let mut q1 = LegacyQ1Save::from_world_edicts(
        "e1m1",
        "Slipgate Complex Very Long Comment That Must Truncate Cleanly",
        2,
        88.25,
        Q1WorldSnapshot {
            spawn_parms: [
                100.0, 50.0, 25.0, 0.0, 0.0, 0.0, 0.0, 15.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ],
            lightstyles: vec!["m".to_string(); 64],
            globals: vec![
                ("time".into(), "88.25".into()),
                ("skill".into(), "2".into()),
            ],
            edicts: vec![
                vec![("classname".into(), "worldspawn".into())],
                vec![
                    ("classname".into(), "player".into()),
                    ("origin".into(), "256 128 32".into()),
                    ("health".into(), "100".into()),
                ],
                vec![
                    ("classname".into(), "monster_army".into()),
                    ("origin".into(), "512 128 32".into()),
                    ("health".into(), "30".into()),
                ],
            ],
        },
    );
    let q1_text = write_legacy_q1_sav(&q1);
    let q1_parsed = parse_legacy_q1_sav(&q1_text).expect("parse Q1 v5 sav");
    assert_eq!(q1_parsed.version, 5);
    assert!(q1_parsed.comment.len() <= 39);
    assert!(!q1_parsed.comment.contains(' '));
    assert_eq!(q1_parsed.edicts.len(), 3);
    assert_eq!(q1_parsed.lightstyles.len(), 64);

    // KEX Q1 v6 roundtrip
    q1.version = 6;
    let q1_v6_text = write_legacy_q1_sav(&q1);
    let q1_v6_parsed = parse_legacy_q1_sav(&q1_v6_text).expect("parse Q1 v6 sav");
    assert_eq!(q1_v6_parsed.version, 6);

    // 2. Quake II multi-map hub unit save (`Q2SaveStore` + `map$spawnpoint` + `*newunit` + `& 0xff`)
    let q2_save_root = dir.join("baseq2_save");
    let mut hub = Q2HubSaveManager::new(&q2_save_root);
    hub.write_current_level(&Q2HubLevelState {
        map_name: "base1",
        comment: "Outer Base",
        level_sav_bytes: b"Q2_LEVEL_ENTITIES_BASE1",
        configstrings: &[(0, "Outer Base".to_string()), (30, "1".to_string())],
        open_portals: &[(3, true), (7, true)],
        game_ssv_bytes: b"Q2_GAME_STATE_V1",
        cvars: vec![SavedCvar {
            name: "skill".to_string(),
            value: "2".to_string(),
        }],
    })
    .expect("write base1");

    // Hub transition `base2$base1` carries `crosslevel_flags & 0xff` and keeps `base1.sav`!
    let t1 = hub
        .transition_level("base2$base1", 0x1_00A5)
        .expect("hub transition base2$base1");
    assert!(!t1.new_unit);
    assert_eq!(t1.map_name, "base2");
    assert_eq!(t1.spawnpoint.as_deref(), Some("base1"));
    assert_eq!(
        hub.crosslevel_flags(),
        0xA5,
        "crosslevel_flags must be masked & 0xff"
    );

    hub.write_current_level(&Q2HubLevelState {
        map_name: "base2",
        comment: "Installation",
        level_sav_bytes: b"Q2_LEVEL_ENTITIES_BASE2",
        configstrings: &[(0, "Installation".to_string())],
        open_portals: &[(1, true)],
        game_ssv_bytes: b"Q2_GAME_STATE_V2",
        cvars: vec![],
    })
    .expect("write base2");

    // Copy current -> slot `save0` (`SV_CopySaveGame`) and reload into a fresh manager.
    hub.save_slot("save0").expect("SV_CopySaveGame save0");
    let mut hub_reloaded = Q2HubSaveManager::new(&q2_save_root);
    let loaded = hub_reloaded.load_slot("save0").expect("load save0");
    assert_eq!(loaded.target.map_name, "base2");
    assert_eq!(loaded.target.spawnpoint.as_deref(), Some("base1"));
    assert_eq!(loaded.crosslevel_flags, 0xA5);
    assert_eq!(
        loaded.level_sav_files.get("base1").map(|v| v.as_slice()),
        Some(&b"Q2_LEVEL_ENTITIES_BASE1"[..])
    );
    assert_eq!(
        loaded.level_sav_files.get("base2").map(|v| v.as_slice()),
        Some(&b"Q2_LEVEL_ENTITIES_BASE2"[..])
    );
    assert!(loaded.level_metadata.contains_key("base1"));
    assert!(loaded.level_metadata.contains_key("base2"));

    // New unit `*bunk1` wipes `save/current/`!
    let t2 = hub_reloaded
        .transition_level("*bunk1", 0xff)
        .expect("new unit transition");
    assert!(t2.new_unit);
    assert_eq!(t2.map_name, "bunk1");
    assert_eq!(hub_reloaded.crosslevel_flags(), 0);
    let after_wipe = hub_reloaded.store().read("current").expect("read current");
    assert!(
        after_wipe.is_empty(),
        "*newunit transition must wipe save/current/"
    );

    // 3. KEX Quake II Rerelease JSON + `.pak.gz` save archive
    let kex_path = dir.join("save0.pak.gz");
    let game_json = json!({
        "maxclients": 1,
        "cross_level_flags": 12,
        "clients": [{"health": 100, "armor": 50}]
    });
    write_kex_q2_save_archive(
        &kex_path,
        &KexQ2SaveBundle {
            comment: "KEX Outer Base",
            map_command: "base2$base1",
            timestamp: 1_700_000_000,
            kind: 0,
            cvars: vec![SavedCvar {
                name: "gamename".to_string(),
                value: "baseq2".to_string(),
            }],
            game_json: &game_json,
            map_stem: "base2",
            configstrings: &[(0, "Installation".to_string())],
            portal_count: 16,
            open_portals: &[(2, true), (9, true)],
        },
    )
    .expect("write kex save archive");
    let (kex_arch, kex_info, kex_levels) =
        read_kex_q2_save_archive(&kex_path).expect("read kex save archive");
    assert_eq!(kex_info.comment, "KEX Outer Base");
    assert_eq!(kex_info.map_command, "base2$base1");
    assert_eq!(kex_info.game_directory.as_deref(), Some("baseq2"));
    assert_eq!(kex_arch.game.as_ref(), Some(&game_json));
    assert!(kex_levels.contains_key("base2"));

    // 4. Unified superset world-state save (`QTSAVE5\n`)
    let unified_path = dir.join("mixed_world.qtsave");
    let raw_image = json!({
        "schemaVersion": SCHEMA_VERSION,
        "legacyArmorLayout": false,
        "nextEventSequence": 42,
        "recipe": {
            "map": {
                "geometry": { "requestedPath": "maps/e1m1.bsp" },
                "entities": { "content": "q1:classic:id1:base" }
            }
        },
        "actors": [],
        "providers": [],
        "bodies": [],
        "combat": [],
        "inventories": [],
        "thinks": []
    });
    let save_img = SaveImage {
        schema_version: SCHEMA_VERSION,
        legacy_armor_layout: false,
        next_event_sequence: 42,
        actors: Vec::new(),
        providers: Vec::new(),
        bodies: Vec::new(),
        combat: Vec::new(),
        inventories: Vec::new(),
        thinks: Vec::new(),
        raw: raw_image,
    };
    let encoded_uni =
        save_unified_world_image(&save_img, &unified_path).expect("save unified world image");
    let (hdr, decoded_uni) =
        decode_unified_world_bytes(&encoded_uni).expect("decode unified world bytes");
    let hdr = hdr.expect("expected QTSAVE5 header");
    assert_eq!(hdr.map, "maps/e1m1.bsp");
    assert_eq!(hdr.content, "q1:classic:id1:base");
    assert_eq!(decoded_uni.schema_version, SCHEMA_VERSION);
    assert_eq!(decoded_uni.next_event_sequence, 42);

    let _ = fs::remove_dir_all(&dir);
}

/// (d) Prove `weapon_tool` reads and inspects artifacts directly from `.pak` and `.pk3` archives.
#[test]
fn weapon_tool_inspects_artifacts_inside_pak_and_pk3_archives() {
    let dir = temp_dir("weapon_tool");

    // 1. Q1 `progs.dat` packed inside `<root>/id1/pak0.pak` (NO loose progs.dat!)
    let id1_dir = dir.join("id1");
    fs::create_dir_all(&id1_dir).expect("mkdir id1");
    let dat_bytes = build_synthetic_quakec_dat();
    let pak_bytes = build_pak_bytes(&[("progs.dat", &dat_bytes)]);
    fs::write(id1_dir.join("pak0.pak"), &pak_bytes).expect("write pak0.pak");

    let q1_cmd = weapon_tool::parse_weapon_behavior_tool(&[
        "inspect".to_string(),
        "q1-classic-id1".to_string(),
        "--content".to_string(),
        dir.to_string_lossy().into_owned(),
    ])
    .expect("parse q1 inspect");
    let q1_output = std::cell::RefCell::new(String::new());
    weapon_tool::run_weapon_behavior_tool(q1_cmd, |text| q1_output.borrow_mut().push_str(text))
        .expect("inspect progs.dat from pak0.pak");
    let q1_report: serde_json::Value =
        serde_json::from_str(&q1_output.into_inner()).expect("valid JSON report from pak0.pak");
    assert_eq!(q1_report["artifact"], "progs.dat");
    assert!(q1_report["callbacks"]
        .as_array()
        .expect("callbacks array")
        .iter()
        .any(|cb| cb["name"] == "StartFrame"));

    // 2. Q3 `vm/qagame.qvm` packed inside `<root>/baseq3/pak0.pk3` (NO loose .qvm!)
    let q3_dir = dir.join("baseq3");
    fs::create_dir_all(&q3_dir).expect("mkdir baseq3");
    let qvm_bytes = build_synthetic_q3_qvm(256);
    let pk3_bytes = build_stored_pk3_bytes(&[("vm/qagame.qvm", &qvm_bytes)]);
    fs::write(q3_dir.join("pak0.pk3"), &pk3_bytes).expect("write pak0.pk3");

    let q3_cmd = weapon_tool::parse_weapon_behavior_tool(&[
        "inspect".to_string(),
        "q3-baseq3".to_string(),
        "--content".to_string(),
        dir.to_string_lossy().into_owned(),
    ])
    .expect("parse q3 inspect");
    let q3_output = std::cell::RefCell::new(String::new());
    weapon_tool::run_weapon_behavior_tool(q3_cmd, |text| q3_output.borrow_mut().push_str(text))
        .expect("inspect vm/qagame.qvm from pak0.pk3");
    let q3_report: serde_json::Value =
        serde_json::from_str(&q3_output.into_inner()).expect("valid JSON report from pak0.pk3");
    assert_eq!(q3_report["artifact"], "vm/qagame.qvm");
    assert_eq!(q3_report["instructionCount"], 6);

    let _ = fs::remove_dir_all(&dir);
}

unsafe extern "C" fn q2_c_abi_test_mod(
    imports: *const Q2SharedHostImportC,
    edicts: *mut Q2SharedEdictC,
    num_edicts: c_int,
    _dt_secs: f32,
) {
    if num_edicts > 1 {
        // Read slot 1 health written by QuakeC in Transform phase and move slot 1 origin +10x!
        let e1 = &mut *edicts.add(1);
        e1.origin[0] += 10.0;
        let msg = b"q2_c_abi_tick\0";
        ((*imports).dprintf)((*imports).context, msg.as_ptr() as *const std::ffi::c_char);
    }
}

/// (e) Prove `LiveModSupervisorBridge` runs QuakeC `.dat` + Q2 C-ABI guest + Q3 `.qvm`
/// concurrently in one tick in `Observe -> Transform -> Replace` order with
/// `guest_owned_entity_ids` deduplication, strict Classic `QcHostKind::NetQuake` default,
/// and `--weapon-behavior` per-slot overrides!
#[test]
fn live_mod_supervisor_bridge_concurrent_qc_q2_q3_and_dedup() {
    let dir = temp_dir("mod_bridge");
    let dat_bytes = build_synthetic_quakec_dat();
    let qvm_bytes = build_synthetic_q3_qvm(256);

    // Verify strict Classic Q1 QcHostKind default (NetQuake #1..=#78) vs Rerelease (#1..=#92).
    let classic_cfg = ModBridgeConfig::default();
    assert_eq!(classic_cfg.resolved_qc_host_kind(), QcHostKind::NetQuake);
    let rr_cfg = ModBridgeConfig {
        allow_rerelease_qc: true,
        ..ModBridgeConfig::default()
    };
    assert_eq!(rr_cfg.resolved_qc_host_kind(), QcHostKind::Rerelease);

    // Mount all three languages into one bridge:
    // - QuakeC `.dat` (Transform: sets entity 1 health = 77)
    // - Q2 C-ABI guest (Transform: advances entity 1 origin.x += 10 & prints)
    // - Q3 `.qvm` (Replace: sets entity 2 armor = 42 in shared entity memory)
    let mut bridge = LiveModSupervisorBridge::new(
        Box::new(FloorPlaneTraceHost {
            floor_z: 0.0,
            contents: 1,
        }),
        2,
        QcHostKind::NetQuake,
    );
    bridge
        .mount_quakec_bytes(
            "qc-mod",
            &dat_bytes,
            "progs.dat",
            Some("StartFrame"),
            ModCompositionMode::Transform,
            None,
        )
        .expect("mount QuakeC .dat");
    bridge
        .mount_q2_c_abi(
            "q2-cabi-mod",
            "game.so",
            ModCompositionMode::Transform,
            q2_c_abi_test_mod,
        )
        .expect("mount Q2 C-ABI");
    bridge
        .mount_q3_qvm_bytes_with_region(
            "q3-qvm-mod",
            &qvm_bytes,
            "vm/qagame.qvm",
            ModCompositionMode::Replace,
            QvmEntityRegion {
                base: 256,
                count: 8,
                stride: Q3_SHARED_ENTITY_STRIDE,
            },
        )
        .expect("mount Q3 .qvm");

    // Apply `--weapon-behavior` JSON override per weapon slot.
    let applied = bridge
        .apply_weapon_behavior_spec(
            r#"{"slot": 7, "id": "custom:fast_rocket", "role": "rocket", "damageScale": 1.25, "projectileSpeed": 1400.0}"#,
        )
        .expect("apply weapon-behavior JSON");
    assert_eq!(applied, 1);
    let rocket_override = bridge.weapon_override_for_slot(7).expect("slot 7 override");
    assert_eq!(rocket_override.id, "custom:fast_rocket");
    assert_eq!(rocket_override.projectile_speed, Some(1400.0));

    // Seed 3 entities (1 = player, 2 = monster, 3 = base-owned decoration).
    let mut e1 = HostEntitySnapshot::new(1, "player");
    e1.origin = [100.0, 0.0, 24.0];
    e1.health = 100.0;
    let mut e2 = HostEntitySnapshot::new(2, "monster_grunt");
    e2.armor = 0.0;
    let e3 = HostEntitySnapshot::new(3, "func_wall");
    bridge.sync_entities_in(&[e1, e2, e3]);

    let report = bridge
        .step_tick_with_usercmds(
            0.05,
            &[BridgeUserCmd {
                entity_id: 1,
                msec: 50,
                angles: [0.0, 90.0, 0.0],
                forward_move: 200.0,
                ..BridgeUserCmd::default()
            }],
        )
        .expect("concurrent tick");

    assert!(report.replaced_base_simulation);
    assert_eq!(report.executed_mods.len(), 3);
    assert_eq!(report.executed_mods[0].language, GuestLanguage::QuakeC);
    assert_eq!(report.executed_mods[1].language, GuestLanguage::Q2NativeSo);
    assert_eq!(report.executed_mods[2].language, GuestLanguage::Q3Qvm);

    let out = bridge.sync_entities_out();
    let ent1 = out.entities.iter().find(|e| e.id == 1).expect("ent 1");
    let ent2 = out.entities.iter().find(|e| e.id == 2).expect("ent 2");
    assert!(
        (ent1.health - 77.0).abs() < 0.01,
        "QuakeC must update ent 1 health"
    );
    assert!(
        (ent1.origin[0] - 110.0).abs() < 0.01,
        "Q2 C-ABI must advance ent 1 origin.x"
    );
    assert!(
        (ent2.armor - 42.0).abs() < 0.01,
        "Q3 QVM must update ent 2 armor"
    );

    // Authoritative `guest_owned_entity_ids` deduplication set:
    // Entities 1 and 2 are guest-owned; entity 3 was untouched and stays base-owned!
    assert!(out.guest_owned_entity_ids.contains(&1));
    assert!(out.guest_owned_entity_ids.contains(&2));
    assert!(!out.guest_owned_entity_ids.contains(&3));
    assert!(bridge.is_guest_owned(1));
    assert!(bridge.is_guest_owned(2));
    assert!(!bridge.is_guest_owned(3));

    let events = bridge.drain_host_events();
    assert!(!events.is_empty());

    // Also verify auto-discovery from a directory containing BOTH a `.pak` (progs.dat) and `.pk3` (vm/qagame.qvm)!
    let mod_dir = dir.join("combo_mod");
    fs::create_dir_all(&mod_dir).expect("mkdir combo_mod");
    fs::write(
        mod_dir.join("pak0.pak"),
        build_pak_bytes(&[("progs.dat", &dat_bytes)]),
    )
    .expect("write combo pak0.pak");
    fs::write(
        mod_dir.join("pak1.pk3"),
        build_stored_pk3_bytes(&[("vm/qagame.qvm", &qvm_bytes)]),
    )
    .expect("write combo pak1.pk3");
    let auto_cfg = ModBridgeConfig {
        mod_paths: vec![mod_dir.to_string_lossy().into_owned()],
        vm_game: Some(1), // interpreted QVM
        ..ModBridgeConfig::default()
    };
    let auto_bridge = LiveModSupervisorBridge::from_config(&auto_cfg, Box::new(OpenSpaceTraceHost))
        .expect("auto-discover mixed pak+pk3 mod dir");
    assert_eq!(auto_bridge.mounted_mods().len(), 2);
    assert!(auto_bridge
        .mounted_mods()
        .iter()
        .any(|m| m.language == GuestLanguage::QuakeC));
    assert!(auto_bridge
        .mounted_mods()
        .iter()
        .any(|m| m.language == GuestLanguage::Q3Qvm));

    let _ = fs::remove_dir_all(&dir);
}

/// Verify `quake_app::app_options` parses repeatable & comma-separated `--mod` stacks
/// and mixed-language guest flags without rejecting cross-language combinations!
#[test]
fn app_options_parses_multi_mod_stacks_and_mixed_language_flags() {
    let args: Vec<String> = [
        "--game",
        "q2-classic-baseq2",
        "--mod",
        "q1-classic-id1/custom:hud,./mods/extra.pak,./mods/arena.pk3",
        "--mod",
        "q3-baseq3/ta:weapons",
        "--progs",
        "progs.dat",
        "--q2-game",
        "gamex86.dll",
        "--qvm",
        "vm/qagame.qvm",
        "--vm-game",
        "2",
        "--weapon-behavior",
        "q1-classic-id1/custom:rocket",
        "--model",
        "sarge",
        "--bot-skill",
        "4",
        "--seed",
        "4242",
        "--seats",
        "4",
        "--playdemo",
        "demo1.dem",
        "--timedemo",
        "bench.dm_68",
        "--record",
        "rec01.dm2",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    let cmd = quake_app::app_options::parse_application_command(&args)
        .expect("mixed-language multi-mod options must parse cleanly");
    let opts = cmd.options().expect("Run options");
    assert_eq!(opts.mods.len(), 2);
    assert_eq!(opts.mod_paths, vec!["./mods/extra.pak", "./mods/arena.pk3"]);
    assert_eq!(opts.quake_c_program.as_deref(), Some("progs.dat"));
    assert_eq!(opts.q2_game_library.as_deref(), Some("gamex86.dll"));
    assert_eq!(opts.extra_qvm_programs, vec!["vm/qagame.qvm"]);
    assert_eq!(opts.vm_game, Some(2));
    assert_eq!(opts.character_model, "sarge");
    assert_eq!(opts.bot_skill, Some(4));
    assert_eq!(opts.seed, 4242);
    assert_eq!(opts.seats, 4);
    assert_eq!(opts.playdemo.as_deref(), Some("demo1.dem"));
    assert_eq!(opts.timedemo.as_deref(), Some("bench.dm_68"));
    assert_eq!(opts.record_demo.as_deref(), Some("rec01.dm2"));
}

/// Regression test for Q2 `SVC_FRAME` multi-frame delta compression (`sv_ents.c` / `cl_ents.c`):
/// Frame 1 sends nodelta (`lastframe: -1`) establishing `origin = [128.0, -64.0, 32.0]`;
/// Frame 2 sends a delta against frame 1 where `origin` is unchanged and only `yaw` + `weapon_slot`
/// change — proving the client decodes against its stored `last_player_state` and preserves
/// the unchanged `origin` instead of resetting it to `[0, 0, 0]`.
#[test]
fn q2_svc_frame_two_frame_delta_preserves_unchanged_origin() {
    let mut server = LiveUdpHost::bind_server("q2-server", "127.0.0.1", 0).expect("bind q2 server");
    server.configure_protocol(34, false);
    let mut client =
        LiveUdpHost::open_client("q2-client", &server.local_addr.to_string()).expect("q2 client");
    client.configure_protocol(34, false);

    for _ in 0..40 {
        let _ = server.pump("Q2Server", "base1", 1);
        let _ = client.pump("Q2Client", "base1", 1);
        if client.connected && !server.active_peers().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(client.connected, "Q2 client must connect");

    // Frame 1: establish full origin + initial angles/weapon.
    server.send_player_state_now([128.0, -64.0, 32.0], 45.0, -10.0, 3);
    for _ in 0..20 {
        let _ = client.pump("Q2Client", "base1", 1);
        if !client.active_peers().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    let after_f1 = client
        .active_peers()
        .into_iter()
        .next()
        .expect("client must decode Q2 frame 1");
    assert!((after_f1.origin[0] - 128.0).abs() < 0.5);
    assert!((after_f1.origin[1] - (-64.0)).abs() < 0.5);
    assert!((after_f1.origin[2] - 32.0).abs() < 0.5);
    assert_eq!(after_f1.weapon_slot, 3);

    // Frame 2: origin UNCHANGED, only yaw + weapon_slot change (delta-omits PS_M_ORIGIN!).
    server.send_player_state_now([128.0, -64.0, 32.0], 135.0, -10.0, 7);
    for _ in 0..25 {
        let _ = client.pump("Q2Client", "base1", 1);
        if client
            .active_peers()
            .first()
            .is_some_and(|p| p.weapon_slot == 7)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    let after_f2 = client
        .active_peers()
        .into_iter()
        .next()
        .expect("client must decode Q2 frame 2");
    assert_eq!(after_f2.weapon_slot, 7, "frame 2 weapon_slot must update");
    assert!(
        (after_f2.yaw - 135.0).abs() < 1.0,
        "frame 2 yaw must update, got {}",
        after_f2.yaw
    );
    assert!(
        (after_f2.origin[0] - 128.0).abs() < 0.5
            && (after_f2.origin[1] - (-64.0)).abs() < 0.5
            && (after_f2.origin[2] - 32.0).abs() < 0.5,
        "Q2 frame 2 delta must preserve unchanged origin [128, -64, 32], got {:?}",
        after_f2.origin
    );
}

/// Verify standalone `--progs` and `--qvm` paths construct `LiveModSupervisorBridge` cleanly
/// without requiring `--mod`, and step across multiple ticks.
#[test]
fn standalone_progs_and_qvm_config_builds_live_mod_supervisor_bridge() {
    let dir = temp_dir("standalone_progs_qvm");
    let progs_path = dir.join("progs.dat");
    let qvm_path = dir.join("qagame.qvm");
    fs::write(&progs_path, build_synthetic_quakec_dat()).expect("write progs.dat");
    fs::write(&qvm_path, build_synthetic_q3_qvm(256)).expect("write qagame.qvm");

    let cfg = ModBridgeConfig {
        progs_paths: vec![progs_path.to_string_lossy().into_owned()],
        qvm_paths: vec![qvm_path.to_string_lossy().into_owned()],
        vm_game: Some(2),
        ..ModBridgeConfig::default()
    };
    let mut bridge = LiveModSupervisorBridge::from_config(&cfg, Box::new(OpenSpaceTraceHost))
        .expect("standalone --progs + --qvm must construct LiveModSupervisorBridge");
    assert_eq!(bridge.mounted_mods().len(), 2);

    let mut ent1 = HostEntitySnapshot::new(1, "player");
    ent1.health = 100.0;
    bridge.sync_entities_in(&[ent1]);
    for _ in 0..3 {
        let rep = bridge
            .step_tick_with_usercmds(
                1.0 / 60.0,
                &[BridgeUserCmd {
                    entity_id: 1,
                    msec: 16,
                    ..BridgeUserCmd::default()
                }],
            )
            .expect("tick standalone bridge");
        assert_eq!(rep.executed_mods.len(), 2);
    }
    let out = bridge.sync_entities_out();
    let p = out.entities.iter().find(|e| e.id == 1).expect("ent 1");
    assert!((p.health - 77.0).abs() < 0.01);

    let _ = fs::remove_dir_all(&dir);
}
