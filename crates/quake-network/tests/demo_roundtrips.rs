// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration roundtrip tests for native demo codecs across all Quake eras:
//! NQ `.dem`, QW `.qwd`, MVD `.mvd`, Q2 `.dm2`, and Q3 `.dm_68`.

use quake_network::coord::{MessageReader, SizeBuf};
use quake_network::mvd::{
    mvd_magic, mvd_profile, read_delta_mvd_playerstate_rerelease, read_delta_mvd_playerstate_t,
    read_mvd_cmd_t, read_mvd_header, write_delta_mvd_playerstate,
    write_delta_mvd_playerstate_rerelease, write_mvd_cmd, write_mvd_cmd_t, write_mvd_players_end,
    MvdCmd, MvdRecording, PlayerState, CLIENTNUM_NONE, MVD_FRAME, MVD_SERVERDATA, MVF_EXTLIMITS,
    MVF_EXTLIMITS_2, PROTOCOL_MVD, PROTOCOL_MVD_CURRENT,
};
use quake_network::nq_recording::{NetQuakeRecordingState, SeedMessage as NqSeedMessage};
use quake_network::q1_constants::{ENTALPHA_DEFAULT, ENTSCALE_DEFAULT};
use quake_network::q1_decoder::{NetQuakeDecoder, NetQuakeMessage, RereleaseMessages};
use quake_network::q1_demo::{
    write_net_quake_demo_header, write_net_quake_demo_record, write_quake_world_demo_record,
    NetQuakeDemoReader, NetQuakeDemoRecord, QuakeWorldDemoPlayback, QuakeWorldDemoReader,
    QuakeWorldDemoRecord, QwDemoCommand,
};
use quake_network::q1_discovery::{Q1Protocol, QwProtocol};
use quake_network::q1_nq15_writers::{write_nq15_baseline, write_nq15_entity_update};
use quake_network::q1_wire::{EntityState as Q1EntityState, WireVector};
use quake_network::q2_demo::{
    finish_q2_demo, read_q2_demo, recorded_protocol, write_q2_demo_record, Q2DemoRecord,
};
use quake_network::q2_mvd::MvdMessageFramer;
use quake_network::q2_server_demo::{encode_q2_server_demo_frame, encode_q2_server_demo_signon};
use quake_network::q2_vanilla::{
    read_delta_entity, read_entity_bits, Q2EntityState, Q2_SVC_PACKETENTITIES,
};
use quake_network::q3_demo::{
    encode_demo, encode_demo_message, finish_demo, DemoEndKind, DemoMessage, DemoReader, DemoStep,
};
use quake_network::q3_recording::{encode_q3_demo_frame, q3_demo_gamestate};
use quake_network::q3_server_message::{
    decode_server_message, Gamestate, GamestateEntry, ServerMessageContext, ServerOperation,
};
use quake_network::q3_state::{EntityState as Q3EntityState, Product};
use quake_network::qw_recording::{QuakeWorldRecordingState, SeedMessage as QwSeedMessage};
use quake_network::qw_replay::{
    split_quake_world_command, CommandReplay, MoveBundle, QwUserCommand,
};
use quake_network::qw_server_data::{
    read_quake_world_server_data, write_quake_world_server_data, QwServerData,
};

// ===========================================================================
// 1. NetQuake `.dem` (q1_demo + nq_recording)
// ===========================================================================

#[test]
fn nq_dem_write_read_roundtrip_and_recording_state() {
    let baseline = Q1EntityState {
        origin: WireVector([64.0, -32.0, 16.0]),
        angles: WireVector([0.0, 90.0, 0.0]),
        modelindex: 4,
        frame: 1,
        colormap: 0,
        skin: 2,
        alpha: ENTALPHA_DEFAULT,
        scale: ENTSCALE_DEFAULT,
        effects: 0,
    };

    let mut rec1_buf = SizeBuf::new(256);
    write_nq15_baseline(&mut rec1_buf, 7, &baseline);
    let mut rec2_buf = SizeBuf::new(256);
    write_nq15_entity_update(
        &mut rec2_buf,
        7,
        [128.0, -32.0, 24.0],
        [0.0, 180.0, 0.0],
        4,
        5,
        0,
        2,
        1,
        false,
        &baseline,
    );

    let records = vec![
        NetQuakeDemoRecord {
            view_angles: [10.5, 90.25, 0.0],
            message: rec1_buf.bytes().to_vec(),
        },
        NetQuakeDemoRecord {
            view_angles: [-5.0, 180.0, 1.5],
            message: rec2_buf.bytes().to_vec(),
        },
    ];

    for track in [-1i64, 3] {
        let mut bytes = write_net_quake_demo_header(track);
        for rec in &records {
            bytes.extend_from_slice(&write_net_quake_demo_record(rec));
        }

        let mut reader = NetQuakeDemoReader::new(&bytes, 8192).expect("open NQ demo");
        assert_eq!(reader.forced_track, track);

        let mut decoded = Vec::new();
        while let Some(rec) = reader.next().expect("read NQ record") {
            decoded.push(rec);
        }
        assert_eq!(decoded, records);

        // Verify the inner NQ15 messages also decode identically.
        let mut decoder =
            NetQuakeDecoder::new(Q1Protocol::NetQuake, RereleaseMessages::KnownRetail, true);
        let m0 = decoder.decode(&decoded[0].message).expect("decode rec 0");
        let m1 = decoder.decode(&decoded[1].message).expect("decode rec 1");
        assert!(matches!(
            &m0[..],
            [NetQuakeMessage::Baseline { state }] if state.number == 7 && state.model_index == 4
        ));
        assert!(matches!(
            &m1[..],
            [NetQuakeMessage::Entity { state }]
                if state.number == 7 && state.frame == 5 && state.origin.0 == [128.0, -32.0, 24.0]
        ));
    }

    // Exercise NetQuakeRecordingState seed ordering & validation.
    let mut state = NetQuakeRecordingState::new();
    assert!(!state.has_info());
    assert!(state.check_seedable().is_err());
    state.observe("server-info").expect("observe server-info");
    assert!(state.has_info());
    assert!(state.check_seedable().is_ok());
    state.observe("static").expect("observe static");
    state.observe_field(
        "light-0".to_string(),
        NqSeedMessage {
            kind: "light-style",
            key: "0".to_string(),
        },
    );
    assert_eq!(state.seed_count(), 6);
    assert_eq!(
        state.seed_kinds(),
        vec![
            "server-info",
            "signon",
            "static",
            "light-style",
            "signon",
            "signon"
        ]
    );

    // Invalid track headers rejected.
    assert!(NetQuakeDemoReader::new(b"no-newline", 8192).is_err());
    assert!(NetQuakeDemoReader::new(b"abc\n", 8192).is_err());
}

// ===========================================================================
// 2. QuakeWorld `.qwd` (q1_demo + qw_recording + qw_replay)
// ===========================================================================

#[test]
fn qw_qwd_write_read_playback_recording_and_replay_roundtrip() {
    let server_data = QwServerData {
        protocol: QwProtocol::Classic,
        server_count: 14,
        game_directory: "qw".to_string(),
        player_slot: 1,
        spectator: false,
        level: "dm4".to_string(),
        move_variables: [800.0, 1.0, 320.0, 10.0, 4.0, 100.0, 1.0, 1.0, 10.0, 0.0],
    };
    let mut sd_buf = SizeBuf::new(256);
    write_quake_world_server_data(&mut sd_buf, &server_data, false);

    let records = vec![
        QuakeWorldDemoRecord::Packet {
            seconds: 0.5,
            message: sd_buf.bytes().to_vec(),
        },
        QuakeWorldDemoRecord::Command {
            seconds: 1.0,
            command: QwDemoCommand {
                milliseconds: 16,
                angles: [12.5, -45.0, 0.0],
                forward_move: 400,
                side_move: -200,
                up_move: 0,
                buttons: 1,
                impulse: 7,
            },
            view_angles: [12.5, -45.0, 0.0],
        },
        QuakeWorldDemoRecord::Sequences {
            seconds: 1.25,
            outgoing: 101,
            incoming: 99,
        },
    ];

    let mut wire = Vec::new();
    for rec in &records {
        wire.extend_from_slice(&write_quake_world_demo_record(rec));
    }

    // Raw reader roundtrip.
    let mut reader = QuakeWorldDemoReader::new(&wire, 8192);
    let mut decoded = Vec::new();
    while let Some(rec) = reader.next().expect("read QWD record") {
        decoded.push(rec);
    }
    assert_eq!(decoded, records);

    // Verify embedded QW serverdata packet decodes back identically.
    if let QuakeWorldDemoRecord::Packet { message, .. } = &decoded[0] {
        let mut msg_reader = MessageReader::new(message);
        assert_eq!(msg_reader.byte(), 11); // svc_serverdata
        assert_eq!(
            read_quake_world_server_data(&mut msg_reader).expect("decode QW serverdata"),
            server_data
        );
    } else {
        panic!("expected Packet as first QWD record");
    }

    // Timed playback drain roundtrip.
    let mut playback =
        QuakeWorldDemoPlayback::new(QuakeWorldDemoReader::new(&wire, 8192)).expect("open playback");
    assert!(!playback.ended());
    let batch1 = playback.drain(0.75, false).expect("drain <= 0.75s");
    assert_eq!(batch1, vec![records[0].clone()]);
    assert!(!playback.ended());
    let batch2 = playback.drain(0.0, true).expect("force drain remaining");
    assert_eq!(batch2, vec![records[1].clone(), records[2].clone()]);
    assert!(playback.ended());

    // Exercise QuakeWorldRecordingState (first-admission order + set-info eviction on userinfo).
    let mut rec_state = QuakeWorldRecordingState::new();
    rec_state
        .observe(
            "baseline",
            3,
            QwSeedMessage {
                kind: "baseline",
                payload: vec![1, 2, 3],
            },
        )
        .expect("observe baseline");
    rec_state
        .observe_set_info(
            0,
            "team",
            3,
            QwSeedMessage {
                kind: "set-info",
                payload: b"red".to_vec(),
            },
        )
        .expect("observe set-info");
    rec_state.observe_userinfo(
        0,
        QwSeedMessage {
            kind: "userinfo",
            payload: b"\\name\\ranger".to_vec(),
        },
    );
    rec_state
        .push_static(QwSeedMessage {
            kind: "static",
            payload: vec![9],
        })
        .expect("push static");
    let rows = rec_state.rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind, "baseline");
    assert_eq!(rows[1].kind, "userinfo");
    assert_eq!(rec_state.statics().len(), 1);

    // Exercise qw_replay command splitting & dropped-command replay.
    let long_cmd = QwUserCommand {
        milliseconds: 120,
        angles: (0.0, 90.0, 0.0),
        buttons: 1,
        forward_move: 320.0,
        side_move: 0.0,
        up_move: 0.0,
        impulse: 0,
        weapon: 3,
    };
    let mut split_ms = Vec::new();
    split_quake_world_command(&long_cmd, &mut |part| split_ms.push(part.milliseconds));
    assert_eq!(split_ms, vec![30, 30, 30, 30]);

    let mut replay = CommandReplay::new();
    let bundle = MoveBundle {
        oldest: QwUserCommand {
            milliseconds: 15,
            ..long_cmd.clone()
        },
        previous: QwUserCommand {
            milliseconds: 16,
            ..long_cmd.clone()
        },
        current: QwUserCommand {
            milliseconds: 17,
            buttons: 3,
            ..long_cmd
        },
    };
    let mut replayed_ms = Vec::new();
    replay.run(&bundle, 2, false, &mut |cmd| {
        replayed_ms.push(cmd.milliseconds)
    });
    assert_eq!(replayed_ms, vec![15, 16, 17]);
    assert_eq!(replay.last().buttons, 0);
}

// ===========================================================================
// 3. MVD `.mvd` (mvd + q2_mvd)
// ===========================================================================

#[test]
fn mvd_framing_header_and_playerstate_delta_roundtrip() {
    // 1) Build an MVD gamestate header packet and verify read_mvd_header.
    let flags = (MVF_EXTLIMITS | MVF_EXTLIMITS_2) as i64;
    let profile = mvd_profile(PROTOCOL_MVD_CURRENT, flags).expect("mvd profile");

    let mut header_buf = SizeBuf::new(1024);
    write_mvd_cmd(&mut header_buf, MVD_SERVERDATA, 0);
    header_buf.write_long(PROTOCOL_MVD as i32);
    header_buf.write_short(PROTOCOL_MVD_CURRENT as i16);
    header_buf.write_short(flags as i16);
    header_buf.write_long(42); // server_count
    header_buf.write_string(Some("baseq2"));
    header_buf.write_short(0); // dummy client
                               // Configstring 0: level name; max_clients_index: maxclients
    header_buf.write_short(0);
    header_buf.write_string(Some("The Edge"));
    header_buf.write_short(profile.max_clients_index as i16);
    header_buf.write_string(Some("16"));
    // Sentinel ends configstrings.
    header_buf.write_short(profile.max_config_strings as i16);
    let header_msg = header_buf.bytes().to_vec();

    // 2) Build an MVD frame with classic & rerelease playerstate deltas.
    let mut ps_target = PlayerState {
        pm_type: 1,
        origin: [1024, -512, 256],
        viewoffset: [0.0, 0.0, 22.0],
        viewangles: [15.0, 90.0, 0.0],
        fov: 90,
        rdflags: 2,
        ..PlayerState::default()
    };
    ps_target.stats[0] = 100;
    ps_target.stats[1] = 50;

    let mut frame_buf = SizeBuf::new(512);
    write_mvd_cmd_t(
        &mut frame_buf,
        MvdCmd {
            op: MVD_FRAME,
            extrabits: 3,
        },
    );
    assert!(
        write_delta_mvd_playerstate(&mut frame_buf, None, Some(&ps_target), 2, true)
            .expect("write mvd ps")
    );
    assert!(
        write_delta_mvd_playerstate(&mut frame_buf, Some(&ps_target), None, 4, false)
            .expect("write mvd ps removal")
    );
    write_mvd_players_end(&mut frame_buf);
    let frame_msg = frame_buf.bytes().to_vec();

    // 3) Record both messages through MvdRecording and stream back chunk-by-chunk via MvdMessageFramer.
    let mut recording = MvdRecording::new();
    let mut stream = Vec::new();
    recording
        .append(&header_msg, &mut |chunk| stream.extend_from_slice(chunk))
        .expect("append mvd header");
    recording
        .append(&frame_msg, &mut |chunk| stream.extend_from_slice(chunk))
        .expect("append mvd frame");
    recording.close(&mut |chunk| stream.extend_from_slice(chunk));
    assert_eq!(&stream[..4], &mvd_magic());

    let mut framer = MvdMessageFramer::new();
    let mut recovered = Vec::new();
    for chunk in stream.chunks(7) {
        recovered.extend(framer.push(chunk).expect("push mvd chunk"));
    }
    assert!(framer.identified());
    assert!(framer.finished());
    assert_eq!(recovered.len(), 2);
    assert_eq!(recovered[0].payload, header_msg);
    assert_eq!(recovered[1].payload, frame_msg);

    // 4) Decode MVD header and frame payloads and check equality.
    let parsed_header = read_mvd_header(&recovered[0].payload).expect("read mvd header");
    assert_eq!(parsed_header.server_count, 42);
    assert_eq!(parsed_header.game_dir, "baseq2");
    assert_eq!(parsed_header.level_name, "The Edge");
    assert_eq!(parsed_header.dummy, 0);
    assert_eq!(parsed_header.max_clients, 16);
    assert_eq!(parsed_header.profile, profile);

    let mut frame_reader = MessageReader::new(&recovered[1].payload);
    let cmd = read_mvd_cmd_t(&mut frame_reader);
    assert_eq!(
        cmd,
        MvdCmd {
            op: MVD_FRAME,
            extrabits: 3
        }
    );
    let decoded_ps = read_delta_mvd_playerstate_t(&mut frame_reader, None);
    assert_eq!(decoded_ps.number, 2);
    assert!(!decoded_ps.removed);
    assert_eq!(decoded_ps.ps.pm_type, 1);
    assert_eq!(decoded_ps.ps.origin, [1024, -512, 256]);
    assert_eq!(decoded_ps.ps.fov, 90);
    assert_eq!(decoded_ps.ps.rdflags, 2);
    assert_eq!(decoded_ps.ps.stats[0], 100);
    assert_eq!(decoded_ps.ps.stats[1], 50);

    let removed_ps = read_delta_mvd_playerstate_t(&mut frame_reader, Some(&ps_target));
    assert_eq!(removed_ps.number, 4);
    assert!(removed_ps.removed);
    assert_eq!(frame_reader.byte() as i64, CLIENTNUM_NONE);

    // 5) Rerelease MVD playerstate delta roundtrip.
    let mut rr_ps = PlayerState {
        pm_type: 2,
        origin: [100, -200, 48],
        viewoffset: [0.0, 0.0, 22.5],
        fov: 105,
        ..PlayerState::default()
    };
    rr_ps.stats[40] = 777;
    let mut rr_buf = SizeBuf::new(256);
    assert!(
        write_delta_mvd_playerstate_rerelease(&mut rr_buf, None, Some(&rr_ps), 5, true)
            .expect("write rr mvd ps")
    );
    let mut rr_reader = MessageReader::new(rr_buf.bytes());
    let (rr_num, rr_removed, rr_decoded) =
        read_delta_mvd_playerstate_rerelease(&mut rr_reader, None);
    assert_eq!(rr_num, 5);
    assert!(!rr_removed);
    assert_eq!(rr_decoded.pm_type, 2);
    assert_eq!(rr_decoded.origin, [100, -200, 48]);
    assert_eq!(rr_decoded.viewoffset, [0.0, 0.0, 22.5]);
    assert_eq!(rr_decoded.fov, 105);
    assert_eq!(rr_decoded.stats[40], 777);
}

// ===========================================================================
// 4. Quake II `.dm2` (q2_demo + q2_server_demo)
// ===========================================================================

#[test]
fn q2_dm2_and_server_demo_roundtrip() {
    let config_strings = vec![
        (32i64, "models/weapons/v_rail/tris.md2".to_string()),
        (0i64, "The Edge".to_string()),
        (30i64, "16".to_string()),
    ];
    let signon = encode_q2_server_demo_signon(55, "baseq2", &config_strings);

    let entity_a = Q2EntityState {
        number: 1,
        origin: [128.0, -64.0, 32.0],
        angles: [0.0, 90.0, 0.0],
        modelindex: 3,
        frame: 7,
        effects: 16,
        renderfx: 4,
        solid: 0x0822,
        sound: 5,
        event: 2,
        ..Q2EntityState::default()
    };
    let entity_b = Q2EntityState {
        number: 14,
        origin: [-256.0, 512.0, 0.0],
        modelindex: 9,
        ..Q2EntityState::default()
    };
    let multicast = vec![11u8, b'p', b'r', b'i', b'n', b't', 0];
    let frame = encode_q2_server_demo_frame(
        100,
        &[entity_a.clone(), entity_b.clone()],
        std::slice::from_ref(&multicast),
    )
    .expect("encode q2 server demo frame");

    // Wrap signon + frame into a `.dm2` file and read back.
    let mut dm2 = Vec::new();
    dm2.extend_from_slice(&write_q2_demo_record(&signon));
    dm2.extend_from_slice(&write_q2_demo_record(&frame));
    dm2.extend_from_slice(&finish_q2_demo());

    let records = read_q2_demo(&dm2).expect("read dm2");
    assert_eq!(
        records,
        vec![
            Q2DemoRecord {
                offset: 0,
                bytes: signon.clone(),
            },
            Q2DemoRecord {
                offset: 4 + signon.len(),
                bytes: frame.clone(),
            },
        ]
    );

    // Parse signon record back.
    let mut sr = MessageReader::new(&records[0].bytes);
    assert_eq!(sr.byte(), 12); // svc_serverdata
    assert_eq!(sr.long(), 34);
    assert_eq!(sr.long(), 55);
    assert_eq!(sr.byte(), 2); // attractloop = 2 (server demo)
    assert_eq!(sr.string(256), "baseq2");
    assert_eq!(sr.short(), -1);
    assert_eq!(sr.string(256), "The Edge");
    let mut parsed_cs = Vec::new();
    while sr.remaining() > 0 {
        assert_eq!(sr.byte(), 13); // svc_configstring
        let idx = sr.short() as i64;
        let val = sr.string(256);
        parsed_cs.push((idx, val));
    }
    assert_eq!(
        parsed_cs,
        vec![
            (0, "The Edge".to_string()),
            (30, "16".to_string()),
            (32, "models/weapons/v_rail/tris.md2".to_string()),
        ]
    );

    // Parse frame record back (entities + trailing multicast).
    let mut fr = MessageReader::new(&records[1].bytes);
    assert_eq!(fr.byte(), 20); // svc_frame
    assert_eq!(fr.long(), 100);
    assert_eq!(fr.byte(), Q2_SVC_PACKETENTITIES);
    let zero = Q2EntityState::default();
    let mut bitcounts = [0i32; 32];
    let mut decoded_entities = Vec::new();
    loop {
        let (num, bits) = read_entity_bits(&mut fr, &mut bitcounts);
        if num == 0 {
            break;
        }
        let mut ent = Q2EntityState::default();
        read_delta_entity(&zero, &mut ent, num, bits, &mut fr);
        decoded_entities.push(ent);
    }
    assert_eq!(decoded_entities.len(), 2);
    assert_eq!(decoded_entities[0].number, 1);
    assert_eq!(decoded_entities[0].origin, entity_a.origin);
    assert_eq!(decoded_entities[0].modelindex, entity_a.modelindex);
    assert_eq!(decoded_entities[0].frame, entity_a.frame);
    assert_eq!(decoded_entities[0].effects, entity_a.effects);
    assert_eq!(decoded_entities[0].sound, entity_a.sound);
    assert_eq!(decoded_entities[0].event, entity_a.event);
    assert_eq!(decoded_entities[1].number, 14);
    assert_eq!(decoded_entities[1].origin, entity_b.origin);
    assert_eq!(decoded_entities[1].modelindex, entity_b.modelindex);
    assert_eq!(fr.read_data(multicast.len()), multicast);
    assert_eq!(fr.remaining(), 0);

    // Recorded protocol classification & truncation errors.
    assert_eq!(
        recorded_protocol(34, None).expect("p34"),
        ("q2-classic".to_string(), 34, 0)
    );
    assert_eq!(
        recorded_protocol(35, Some(1905)).expect("p35"),
        ("q2-r1q2".to_string(), 35, 1905)
    );
    assert_eq!(
        recorded_protocol(36, Some(1026)).expect("p36"),
        ("q2-q2pro".to_string(), 36, 1026)
    );
    assert_eq!(
        recorded_protocol(1038, None).expect("p1038"),
        ("q2-rerelease".to_string(), 1038, 0)
    );
    assert_eq!(
        recorded_protocol(2023, None).expect("p2023"),
        ("q2-kex".to_string(), 2023, 0)
    );
    assert!(recorded_protocol(36, Some(1016)).is_err());
    assert!(read_q2_demo(&[0x01, 0x00]).is_err());
    assert!(read_q2_demo(&[0x10, 0x00, 0x00, 0x00, 0xaa]).is_err());
}

// ===========================================================================
// 5. Quake III Arena `.dm_68` (q3_demo + q3_recording)
// ===========================================================================

#[test]
fn q3_dm68_gamestate_and_demo_stream_roundtrip() {
    let mut base_ent = Q3EntityState::zero(0);
    base_ent.number = 5;
    base_ent.e_type = 2;
    base_ent.modelindex = 11;
    base_ent.origin.x = 64.0;
    base_ent.origin.y = -128.0;
    base_ent.origin.z = 32.0;

    let gamestate = Gamestate {
        command_sequence: 12,
        entries: vec![
            GamestateEntry::Configstring {
                index: 0,
                value: "\\mapname\\q3dm17\\sv_maxclients\\16".to_string(),
            },
            GamestateEntry::Configstring {
                index: 32,
                value: "models/players/sarge".to_string(),
            },
            GamestateEntry::Baseline {
                number: 5,
                entity: base_ent.clone(),
            },
        ],
        client_number: 2,
        checksum_feed: 0x0bad_c0de,
    };

    let seed = q3_demo_gamestate(&gamestate, Product::Baseq3, 9, 12, 100, &|_| None)
        .expect("build q3 demo gamestate seed");
    assert_eq!(seed.sequence, 99);

    let messages = vec![
        DemoMessage {
            sequence: seed.sequence,
            payload: seed.message.clone(),
        },
        DemoMessage {
            sequence: 100,
            payload: vec![0xde, 0xad, 0xbe, 0xef, 0x42],
        },
    ];

    // Verify encode_demo matches incremental encode_q3_demo_frame + finish_demo.
    let batch_bytes = encode_demo(&messages).expect("encode_demo");
    let mut incremental_bytes = Vec::new();
    incremental_bytes.extend_from_slice(&encode_q3_demo_frame(
        messages[0].sequence,
        &messages[0].payload,
    ));
    incremental_bytes
        .extend_from_slice(&encode_demo_message(&messages[1]).expect("encode_demo_message"));
    incremental_bytes.extend_from_slice(&finish_demo());
    assert_eq!(batch_bytes, incremental_bytes);

    // Stream back via DemoReader and verify sequence callbacks, payloads, and Terminator.
    let mut reader = DemoReader::new(&batch_bytes);
    let mut seen_sequences = Vec::new();
    let mut read_messages = Vec::new();
    loop {
        match reader
            .next(&mut |seq| seen_sequences.push(seq))
            .expect("read demo step")
        {
            DemoStep::Message(msg) => read_messages.push(msg),
            DemoStep::End(kind, offset) => {
                assert_eq!(kind, DemoEndKind::Terminator);
                assert_eq!(offset, batch_bytes.len() - 8);
                break;
            }
        }
    }
    assert_eq!(read_messages, messages);
    assert_eq!(seen_sequences, vec![99, 100, -1]);

    // Decode the gamestate message payload back via q3_server_message::decode_server_message.
    let no_base = |_: i32| None;
    let no_hist = |_: i32| None;
    let ctx = ServerMessageContext {
        product: Product::Baseq3,
        message_number: read_messages[0].sequence,
        reliable_sequence: 9,
        server_command_sequence: 12,
        parse_entities_number: 0,
        baseline: &no_base,
        history: &no_hist,
    };
    let decoded_sv =
        decode_server_message(&read_messages[0].payload, &ctx).expect("decode q3 gamestate");
    assert_eq!(decoded_sv.reliable_acknowledge, 9);
    assert_eq!(decoded_sv.operations.len(), 1);
    match &decoded_sv.operations[0] {
        ServerOperation::Gamestate(gs) => {
            assert_eq!(gs.command_sequence, 12);
            assert_eq!(gs.client_number, 2);
            assert_eq!(gs.checksum_feed, 0x0bad_c0de);
            assert_eq!(gs.entries.len(), 3);
            assert!(matches!(
                &gs.entries[0],
                GamestateEntry::Configstring { index: 0, value }
                    if value == "\\mapname\\q3dm17\\sv_maxclients\\16"
            ));
            assert!(matches!(
                &gs.entries[1],
                GamestateEntry::Configstring { index: 32, value }
                    if value == "models/players/sarge"
            ));
            match &gs.entries[2] {
                GamestateEntry::Baseline { number, entity } => {
                    assert_eq!(*number, 5);
                    assert_eq!(entity.number, 5);
                    assert_eq!(entity.e_type, base_ent.e_type);
                    assert_eq!(entity.modelindex, base_ent.modelindex);
                    assert_eq!(entity.origin.x, base_ent.origin.x);
                    assert_eq!(entity.origin.y, base_ent.origin.y);
                    assert_eq!(entity.origin.z, base_ent.origin.z);
                }
                other => panic!("expected Baseline entry, got {other:?}"),
            }
        }
        other => panic!("expected Gamestate operation, got {other:?}"),
    }

    // Truncation / EOF end kinds.
    let mut eof_reader = DemoReader::new(&[]);
    assert_eq!(
        eof_reader.next(&mut |_| {}).expect("eof"),
        DemoStep::End(DemoEndKind::Eof, 0)
    );
    let mut trunc_hdr = DemoReader::new(&[1, 2, 3]);
    assert_eq!(
        trunc_hdr.next(&mut |_| {}).expect("trunc hdr"),
        DemoStep::End(DemoEndKind::TruncatedHeader, 0)
    );
    let mut trunc_pay = DemoReader::new(&batch_bytes[..12]);
    assert_eq!(
        trunc_pay.next(&mut |_| {}).expect("trunc payload"),
        DemoStep::End(DemoEndKind::TruncatedPayload, 0)
    );
}
