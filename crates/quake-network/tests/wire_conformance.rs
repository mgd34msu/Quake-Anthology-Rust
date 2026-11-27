// SPDX-License-Identifier: GPL-2.0-or-later
//! Wire-capture conformance tests against original id Software / community C
//! reference implementations in `qsrc` (`WinQuake`, `quakespasm`, `QW`, `R1Q2`,
//! `KEX 2023`, `quake-iii-arena`, and DOSBox IPX).

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use quake_network::coord::{MessageReader, SizeBuf};
use quake_network::endpoint::{ip_address, ipx_address, NetworkAddress};
use quake_network::handshake::{decode_control, encode_control, NetQuakeControl};
use quake_network::ipx_host::{
    encode_ipx_packet, DosBoxIpxNetwork, IpDatagramTransport, IpxPacket,
};
use quake_network::kex_channel::KexChannel;
use quake_network::kex_wire::{read_kex_packet, write_kex_packet, KexPacket};
use quake_network::nq_channel::{
    ChannelDeliveryKind, ChannelSide, NetQuakeChannel, QuakeWorldChannel, NETFLAG_ACK,
    NETFLAG_DATA, NETFLAG_EOM,
};
use quake_network::packet_queue::ReceiveEvent;
use quake_network::q1_constants::{
    B_SCALE, ENTSCALE_DEFAULT, PRFL_FLOATCOORD, PRFL_INT32COORD, PRFL_SHORTANGLE, PROTOCOL_RMQ,
    SND_LARGEENTITY, SND_LARGESOUND, U_EXTEND1, U_MOREBITS, U_SCALE, U_SIGNAL,
};
use quake_network::q1_decoder::{NetQuakeDecoder, NetQuakeMessage, RereleaseMessages};
use quake_network::q1_discovery::Q1Protocol;
use quake_network::q1_message::write_net_quake_message;
use quake_network::q1_server_info::{
    read_net_quake_server_info, write_net_quake_server_info, NetQuakeServerInfo,
};
use quake_network::q1_temp_entities::TemporaryEntity;
use quake_network::q1_wide_clientdata::{read_sound_header, write_wide_sound};
use quake_network::q1_wire::WireVector;
use quake_network::q2_constants::PROTOCOL_VERSION_R1Q2_LONG_SOLID;
use quake_network::q2_r1_codec::{
    read_r1q2_delta_entity, read_r1q2_entity_bits, write_r1q2_delta_entity,
};
use quake_network::q2_vanilla::Q2EntityState;
use quake_network::q3_message::{
    MessageReader as Q3MessageReader, MessageWriter as Q3MessageWriter,
};
use quake_network::q3_netchan::{
    peek_q3_client_qport, read_server_reliable_acknowledge, xor_client_message, xor_server_message,
    xor_server_message_for_client, ChannelResult, ChannelRole, Netchannel, QportPeerRouter,
    FRAGMENT_SIZE,
};
use quake_network::qw_delta::{read_qw_baseline, write_qw_baseline, QwEntityState};
use quake_network::qw_player::{read_quake_world_player, write_quake_world_player, QwPlayerState};
use quake_network::qw_server_data::read_quake_world_server_data;
use quake_network::qw_signon_server::{
    QwSignonServer, SignonHost, SignonOutcome, QW_DEFAULT_MOVEVARS,
};

// ---------------------------------------------------------------------------
// 1. NetQuake (15 / 666 FitzQuake / 999 RMQ)
// ---------------------------------------------------------------------------

#[test]
fn nq_be_ccreq_connect_and_ccrep_accept_exact_qsrc_bytes() {
    // WinQuake/net_dgrm.c: BigLong(NETFLAG_CTL | 12), CCREQ_CONNECT(1), "QUAKE\0", NET_PROTOCOL_VERSION(3)
    let expected_connect: &[u8] = &[
        0x80, 0x00, 0x00, 0x0C, // BigLong(NETFLAG_CTL | 12)
        0x01, // CCREQ_CONNECT
        b'Q', b'U', b'A', b'K', b'E', 0x00, // "QUAKE\0"
        0x03, // NET_PROTOCOL_VERSION
    ];
    let encoded = encode_control(&NetQuakeControl::ConnectRequest {
        game: "QUAKE".to_string(),
        version: 3,
    });
    assert_eq!(encoded.as_slice(), expected_connect);
    assert_eq!(
        decode_control(expected_connect).unwrap(),
        NetQuakeControl::ConnectRequest {
            game: "QUAKE".to_string(),
            version: 3,
        }
    );

    // WinQuake/net_dgrm.c:1079-1084: BE framing header + CCREP_ACCEPT(0x81) + LE MSG_WriteLong(port)
    let expected_accept: &[u8] = &[
        0x80, 0x00, 0x00, 0x09, // BigLong(NETFLAG_CTL | 9)
        0x81, // CCREP_ACCEPT
        0x91, 0x65, 0x00, 0x00, // LittleLong(26001)
    ];
    let encoded_accept = encode_control(&NetQuakeControl::Accept { port: 26001 });
    assert_eq!(encoded_accept.as_slice(), expected_accept);
    assert_eq!(
        decode_control(expected_accept).unwrap(),
        NetQuakeControl::Accept { port: 26001 }
    );
}

#[test]
fn nq_multifragment_stop_and_wait_be_framing_exact_ack_and_1000ms_timer() {
    let mut sender = NetQuakeChannel::new(4096, 8);
    let mut receiver = NetQuakeChannel::new(4096, 8);

    let payload: Vec<u8> = (0u8..20).collect(); // 3 fragments: 8 + 8 + 4
    sender.queue_reliable(&payload);
    assert!(!sender.can_send_reliable());

    // Fragment 0 at t=0: BE header (NETFLAG_DATA | 16), BE sequence 0
    let frag0 = sender.next(0).unwrap().expect("frag 0");
    assert_eq!(&frag0[0..4], &(NETFLAG_DATA | 16).to_be_bytes());
    assert_eq!(&frag0[4..8], &0u32.to_be_bytes());
    assert_eq!(&frag0[8..], &payload[0..8]);

    // 1000ms retransmit timer (WinQuake/net_dgrm.c:325): no retransmit before 1000ms
    assert_eq!(sender.next(500).unwrap(), None);
    assert_eq!(sender.next(999).unwrap(), None);
    let retransmit0 = sender.next(1000).unwrap().expect("retransmit at 1000ms");
    assert_eq!(retransmit0, frag0);

    // Receiver gets frag 0 -> exact NETFLAG_ACK for sequence 0 (NEVER 1!)
    let rx0 = receiver.receive(&frag0, 1010, 1000).unwrap();
    assert_eq!(rx0.delivery, None);
    assert_eq!(rx0.replies.len(), 1);
    let ack0 = &rx0.replies[0];
    assert_eq!(&ack0[0..4], &(NETFLAG_ACK | 8).to_be_bytes());
    assert_eq!(&ack0[4..8], &0u32.to_be_bytes());

    // Duplicate frag 0 at receiver must NOT corrupt reassembly buffer, still ACKs seq 0
    let dup0 = receiver.receive(&frag0, 1020, 1000).unwrap();
    assert_eq!(dup0.delivery, None);
    assert_eq!(dup0.replies, vec![ack0.clone()]);

    // Sender receives ACK 0 -> immediately emits fragment 1 with sequence 1
    let tx1 = sender.receive(ack0, 1050, 1000).unwrap();
    assert_eq!(tx1.replies.len(), 1);
    let frag1 = &tx1.replies[0];
    assert_eq!(&frag1[0..4], &(NETFLAG_DATA | 16).to_be_bytes());
    assert_eq!(&frag1[4..8], &1u32.to_be_bytes());
    assert_eq!(&frag1[8..], &payload[8..16]);

    // Stale duplicate ACK 0 at sender is ignored
    let stale_ack = sender.receive(ack0, 1060, 1000).unwrap();
    assert!(stale_ack.replies.is_empty());

    // Receiver gets frag 1 -> exact NETFLAG_ACK for sequence 1
    let rx1 = receiver.receive(frag1, 1070, 1000).unwrap();
    assert_eq!(rx1.delivery, None);
    let ack1 = &rx1.replies[0];
    assert_eq!(&ack1[0..4], &(NETFLAG_ACK | 8).to_be_bytes());
    assert_eq!(&ack1[4..8], &1u32.to_be_bytes());

    // Sender receives ACK 1 -> immediately emits final fragment 2 with NETFLAG_EOM & sequence 2
    let tx2 = sender.receive(ack1, 1080, 1000).unwrap();
    assert_eq!(tx2.replies.len(), 1);
    let frag2 = &tx2.replies[0];
    assert_eq!(
        &frag2[0..4],
        &(NETFLAG_DATA | NETFLAG_EOM | 12).to_be_bytes()
    );
    assert_eq!(&frag2[4..8], &2u32.to_be_bytes());
    assert_eq!(&frag2[8..], &payload[16..20]);

    // Receiver gets frag 2 -> delivers exact 20-byte message & ACKs exact sequence 2 (NEVER 3!)
    let rx2 = receiver.receive(frag2, 1090, 1000).unwrap();
    assert_eq!(
        rx2.delivery,
        Some((ChannelDeliveryKind::Reliable, payload.clone(), 2, 0))
    );
    let ack2 = &rx2.replies[0];
    assert_eq!(&ack2[0..4], &(NETFLAG_ACK | 8).to_be_bytes());
    assert_eq!(&ack2[4..8], &2u32.to_be_bytes());

    // Sender receives ACK 2 -> idle, next reliable message begins at sequence 3
    let tx3 = sender.receive(ack2, 1100, 1000).unwrap();
    assert!(tx3.replies.is_empty());
    assert!(sender.can_send_reliable());

    sender.queue_reliable(&[0xAA, 0xBB]);
    let next_msg = sender.next(1110).unwrap().expect("second message");
    assert_eq!(&next_msg[4..8], &3u32.to_be_bytes());
}

#[test]
fn nq_svc_spawnstaticsound_updatecolors_scale_largeentity_and_rmq999_conformance() {
    // 1) Classic NQ15 svc_spawnstaticsound (op 29): [29][coord3][byte sound][byte vol][byte atten]
    let mut buf = SizeBuf::new(256);
    buf.write_byte(29);
    buf.write_coord(128.0);
    buf.write_coord(-64.0);
    buf.write_coord(32.0);
    buf.write_byte(17); // sound_num (NO 2-byte channel!)
    buf.write_byte(200); // volume
    buf.write_byte(128); // attenuation * 64 = 2.0
                         // 2) svc_updatecolors (op 17): [17][byte slot][byte colors]
    buf.write_byte(17);
    buf.write_byte(3);
    buf.write_byte(0x4B);

    let mut nq15 = NetQuakeDecoder::new(Q1Protocol::NetQuake, RereleaseMessages::KnownRetail, true);
    let msgs = nq15.decode(&buf.data[..buf.offset]).unwrap();
    assert_eq!(
        msgs,
        vec![
            NetQuakeMessage::StaticSound {
                entity: 0,
                channel: 0,
                index: 17,
                volume: 200,
                attenuation: 2.0,
                origin: WireVector([128.0, -64.0, 32.0]),
            },
            NetQuakeMessage::UpdateColors {
                slot: 3,
                value: 0x4B,
            },
        ]
    );

    // Re-encode UpdateColors and confirm exact opcode 17 wire bytes
    let mut reenc = SizeBuf::new(16);
    write_net_quake_message(
        &mut reenc,
        Q1Protocol::NetQuake,
        &NetQuakeMessage::UpdateColors {
            slot: 3,
            value: 0x4B,
        },
        RereleaseMessages::KnownRetail,
        true,
    )
    .unwrap();
    assert_eq!(&reenc.data[..reenc.offset], &[17, 3, 0x4B]);

    // 3) FitzQuake/RMQ svc_spawnstaticsound2 (op 44) + RMQ 999 mandatory protocolflags
    let rmq_flags = PRFL_INT32COORD | PRFL_SHORTANGLE;
    let info = NetQuakeServerInfo {
        version: PROTOCOL_RMQ,
        protocol_flags: rmq_flags,
        max_clients: 16,
        game_type: 1,
        level: "dm4".to_string(),
        models: vec!["maps/dm4.bsp".to_string()],
        sounds: vec!["ambience/hum1.wav".to_string()],
    };
    let mut rmq_buf = SizeBuf::new(512);
    write_net_quake_server_info(&mut rmq_buf, &info);
    // Exact prefix: op 11 + LE 999 + LE protocolflags
    assert_eq!(rmq_buf.data[0], 11);
    assert_eq!(&rmq_buf.data[1..5], &999i32.to_le_bytes());
    assert_eq!(&rmq_buf.data[5..9], &rmq_flags.to_le_bytes());

    let mut r = MessageReader::new(&rmq_buf.data[1..rmq_buf.offset]);
    let decoded_info = read_net_quake_server_info(&mut r, 65536).unwrap();
    assert_eq!(decoded_info, info);

    // Append op 44 (svc_spawnstaticsound2), RMQ PRFL_INT32COORD temp entity, and B_SCALE / U_SCALE
    rmq_buf.write_byte(44);
    rmq_buf.write_coord_flags(5000.0, rmq_flags as u32); // > 4096 requires INT32COORD
    rmq_buf.write_coord_flags(-5000.0, rmq_flags as u32);
    rmq_buf.write_coord_flags(128.5, rmq_flags as u32);
    rmq_buf.write_short(300); // 2-byte sound_num > 255
    rmq_buf.write_byte(255);
    rmq_buf.write_byte(64);

    // svc_temp_entity (op 23) TE_EXPLOSION(3) with INT32COORD > 4096
    rmq_buf.write_byte(23);
    rmq_buf.write_byte(3);
    rmq_buf.write_coord_flags(6000.0, rmq_flags as u32);
    rmq_buf.write_coord_flags(-7000.0, rmq_flags as u32);
    rmq_buf.write_coord_flags(256.0, rmq_flags as u32);

    // svc_spawnbaseline2 (op 42) with B_SCALE = 32 (2.0x)
    rmq_buf.write_byte(42);
    rmq_buf.write_short(1);
    rmq_buf.write_byte(B_SCALE as u8);
    rmq_buf.write_byte(1); // model
    rmq_buf.write_byte(0); // frame
    rmq_buf.write_byte(0); // colormap
    rmq_buf.write_byte(0); // skin
    for _ in 0..3 {
        rmq_buf.write_coord_flags(0.0, rmq_flags as u32);
        rmq_buf.write_angle_flags(0.0, rmq_flags as u32);
    }
    rmq_buf.write_byte(32); // 32 / 16.0 == 2.0

    // Entity update with U_SCALE = 8 (0.5x)
    let ent_bits = U_SIGNAL | U_MOREBITS | U_EXTEND1 | U_SCALE;
    rmq_buf.write_byte((ent_bits & 0xff) as u8);
    rmq_buf.write_byte(((ent_bits >> 8) & 0xff) as u8);
    rmq_buf.write_byte(((ent_bits >> 16) & 0xff) as u8);
    rmq_buf.write_byte(1); // entity 1
    rmq_buf.write_byte(8); // 8 / 16.0 == 0.5

    let mut rmq_dec = NetQuakeDecoder::new(
        Q1Protocol::NetQuake, // switches to RMQ 999 upon decoding svc_serverinfo!
        RereleaseMessages::KnownRetail,
        true,
    );
    let rmq_msgs = rmq_dec.decode(&rmq_buf.data[..rmq_buf.offset]).unwrap();
    assert_eq!(rmq_msgs.len(), 5);
    assert!(matches!(
        rmq_msgs[1],
        NetQuakeMessage::StaticSound { index: 300, .. }
    ));
    assert_eq!(
        rmq_msgs[2],
        NetQuakeMessage::TemporaryEntity {
            effect: TemporaryEntity::Point {
                kind: 3,
                count: 1,
                origin: [6000.0, -7000.0, 256.0],
            },
        }
    );
    if let NetQuakeMessage::Baseline { state } = &rmq_msgs[3] {
        assert!((state.scale - (32.0 / ENTSCALE_DEFAULT)).abs() < 1e-6);
    } else {
        panic!("expected Baseline");
    }
    if let NetQuakeMessage::Entity { state } = &rmq_msgs[4] {
        assert!((state.scale - (8.0 / ENTSCALE_DEFAULT)).abs() < 1e-6);
    } else {
        panic!("expected Entity");
    }

    // 4) RMQ PRFL_FLOATCOORD temp entity
    let mut flt_buf = SizeBuf::new(64);
    flt_buf.write_byte(23);
    flt_buf.write_byte(3);
    flt_buf.write_coord_flags(1234.75, PRFL_FLOATCOORD as u32);
    flt_buf.write_coord_flags(-9876.25, PRFL_FLOATCOORD as u32);
    flt_buf.write_coord_flags(42.5, PRFL_FLOATCOORD as u32);
    let mut flt_dec = NetQuakeDecoder::new(
        Q1Protocol::Rmq {
            flags: PRFL_FLOATCOORD,
        },
        RereleaseMessages::KnownRetail,
        true,
    );
    let flt_msgs = flt_dec.decode(&flt_buf.data[..flt_buf.offset]).unwrap();
    assert_eq!(
        flt_msgs,
        vec![NetQuakeMessage::TemporaryEntity {
            effect: TemporaryEntity::Point {
                kind: 3,
                count: 1,
                origin: [1234.75, -9876.25, 42.5],
            },
        }]
    );

    // 5) write_wide_sound: channel >= 8 must set SND_LARGEENTITY (NOT SND_LARGESOUND)
    let mut snd_buf = SizeBuf::new(64);
    write_wide_sound(&mut snd_buf, 5, 9, 12, 255, 1.0, [0.0, 0.0, 0.0], 0);
    assert_eq!(snd_buf.data[0], 6); // svc_sound
    let mask = snd_buf.data[1] as i32;
    assert_ne!(mask & SND_LARGEENTITY, 0);
    assert_eq!(mask & SND_LARGESOUND, 0);
    let mut snd_reader = MessageReader::new(&snd_buf.data[2..snd_buf.offset]);
    let hdr = read_sound_header(&mut snd_reader, mask);
    assert_eq!(hdr.ent, 5);
    assert_eq!(hdr.channel, 9);
    assert_eq!(hdr.sound_num, 12);
}

// ---------------------------------------------------------------------------
// 2. QuakeWorld (protocol 28)
// ---------------------------------------------------------------------------

#[test]
fn qw28_full_svc_serverdata_spawn_validation_rate_and_strict_baselines() {
    let host = SignonHost {
        server_count: 42,
        version: 28,
        gamedir: "qw".to_string(),
        player_slot: 3,
        spectator: true,
        level_name: "The Bad Place".to_string(),
        move_variables: QW_DEFAULT_MOVEVARS,
        ..Default::default()
    };
    let mut server = QwSignonServer::new();
    let (outcome, packets) = server.command("new", &host);
    assert_eq!(outcome, SignonOutcome::Handled);
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0][0], 11); // svc_serverdata

    // Parse full QW28 svc_serverdata via reader matching QW/client/cl_parse.c
    let mut reader = MessageReader::new(&packets[0][1..]);
    let parsed = read_quake_world_server_data(&mut reader).unwrap();
    assert_eq!(parsed.server_count, 42);
    assert_eq!(parsed.game_directory, "qw");
    assert_eq!(parsed.player_slot, 3);
    assert!(parsed.spectator);
    assert_eq!(parsed.level, "The Bad Place");
    for (got, expected) in parsed.move_variables.iter().zip(QW_DEFAULT_MOVEVARS.iter()) {
        assert!((*got - *expected as f64).abs() < 1e-4);
    }

    // spawn <server_count> <start_slot> validation (SV_Spawn_f)
    let (_, bad_count) = server.command("spawn 99 0", &host);
    assert_eq!(bad_count[0][0], 11); // resets with fresh svc_serverdata
    let (_, bad_slot) = server.command("spawn 42 33", &host);
    assert_eq!(bad_slot[0][0], 11);
    let (_, good_spawn) = server.command("spawn 42 0", &host);
    assert_eq!(good_spawn[0][0], 9); // svc_stufftext "skins\n"
    assert_eq!(&good_spawn[0][1..], b"skins\n\0");

    // QuakeWorldChannel honors caller bytes_per_second (NOT hardcoded 2500.0)
    let mut fast = QuakeWorldChannel::new(ChannelSide::Client, 1234, 1450, 25000).unwrap();
    let pkt = fast.transmit(&[0u8; 90], 100.0, false, 25000, 1400);
    assert_eq!(pkt.len(), 100); // 10-byte client header + 90 payload
                                // At 25000 B/s, 100 bytes clears in 4.0ms (at t=104ms), whereas 2500 B/s would block until t=140ms
    assert!(!fast.can_packet(103.0));
    assert!(fast.can_packet(105.0));

    // Strict classic QW28 baseline (flags == 0): 4 bytes + 3*(2B coord + 1B angle) = 13 bytes
    let baseline = QwEntityState {
        modelindex: 7,
        frame: 2,
        colormap: 1,
        skinnum: 3,
        origin: [64.0, -128.0, 16.0],
        angles: [0.0, 90.0, 0.0],
        ..Default::default()
    };
    let mut bbuf = SizeBuf::new(64);
    write_qw_baseline(&mut bbuf, &baseline, 0);
    assert_eq!(bbuf.offset, 13);
    assert_eq!(&bbuf.data[0..4], &[7, 2, 1, 3]);
    let mut breader = MessageReader::new(&bbuf.data[..bbuf.offset]);
    let decoded_base = read_qw_baseline(&mut breader, 0);
    assert_eq!(decoded_base.modelindex, 7);
    assert_eq!(decoded_base.frame, 2);
    assert_eq!(decoded_base.colormap, 1);
    assert_eq!(decoded_base.skinnum, 3);
    assert_eq!(decoded_base.origin, [64.0, -128.0, 16.0]);

    // Strict classic QW28 playerinfo (flags == 0) roundtrip
    let player = QwPlayerState {
        number: 1,
        flags: quake_network::qw_constants::PF_MODEL,
        origin: [32.0, 64.0, 128.0],
        velocity: [0.0; 3],
        model_index: 5,
        frame: 12,
        skin: 0,
        effects: 0,
        weapon_frame: 0,
        milliseconds: 0,
        command: Default::default(),
    };
    let mut pbuf = SizeBuf::new(64);
    write_quake_world_player(&mut pbuf, &player, 0);
    assert_eq!(pbuf.data[0], 42);
    let mut preader = MessageReader::new(&pbuf.data[1..pbuf.offset]);
    let decoded_player = read_quake_world_player(&mut preader, 0).unwrap();
    assert_eq!(decoded_player, player);
}

// ---------------------------------------------------------------------------
// 3. Quake II (R1Q2 solid32 + KEX 2023 RFC 1950 zlib & u16 ACK wraparound)
// ---------------------------------------------------------------------------

#[test]
fn q2_kex_rfc1950_zlib_kind127_roundtrip_and_u16_ack_wraparound() {
    let mut wire = Vec::<Vec<u8>>::new();
    let mut sender = KexChannel::new(|pkt: &[u8]| {
        wire.push(pkt.to_vec());
        true
    });
    let mut receiver = KexChannel::new(|_: &[u8]| true);

    // Highly compressible >= 128 byte game payload triggers kind == 127 compression
    let game_payload = vec![0x5Au8; 300];
    assert!(sender.send(7, &game_payload, 3, 1000).unwrap());
    assert_eq!(wire.len(), 1);

    // Inspect raw KEX packet: must be kind 127 with valid RFC 1950 zlib header + Adler-32 stream
    let raw = read_kex_packet(&wire[0]).unwrap();
    assert_eq!(raw.kind, Some(127));
    assert_eq!(raw.payload[0], 7); // original game kind
    let zlib_bytes = &raw.payload[1..];
    assert!(zlib_bytes.len() >= 6);
    let cmf = zlib_bytes[0];
    let flg = zlib_bytes[1];
    assert_eq!(cmf & 0x0f, 8, "RFC 1950 deflate compression method");
    assert_eq!(
        ((cmf as u16) * 256 + (flg as u16)) % 31,
        0,
        "RFC 1950 FCHECK"
    );
    let mut zdec = flate2::read::ZlibDecoder::new(zlib_bytes);
    let mut inflated = Vec::new();
    zdec.read_to_end(&mut inflated).unwrap();
    assert_eq!(inflated, game_payload);

    // Receiver KexChannel roundtrip
    let delivered = receiver.receive(&wire[0], 1010).unwrap().unwrap();
    assert_eq!(delivered.kind, 7);
    assert_eq!(delivered.payload, game_payload);

    // Verify u16 reliable ACK wraparound (0xFFFE -> 0xFFFF -> 0x0000 -> 0x0001)
    let make_ack = |ack: u16| {
        let mut p = vec![0u8; 3];
        p[1..3].copy_from_slice(&ack.to_be_bytes());
        write_kex_packet(&KexPacket {
            flags: 0,
            sequence: 0,
            reliable: 0,
            kind: Some(130),
            payload: p,
        })
        .unwrap()
    };
    let retransmitted = std::rc::Rc::new(std::cell::RefCell::new(Vec::<Vec<u8>>::new()));
    let retransmitted_sink = retransmitted.clone();
    let mut wrap_sender = KexChannel::new(move |pkt: &[u8]| {
        retransmitted_sink.borrow_mut().push(pkt.to_vec());
        true
    });
    for seq in 1u16..=0xFFFE {
        wrap_sender.send(5, &[1], 3, 0).unwrap();
        if seq % 1024 == 0 || seq == 0xFFFE {
            wrap_sender.receive(&make_ack(seq), 0).unwrap();
        }
    }
    retransmitted.borrow_mut().clear();
    wrap_sender.send(5, &[0x11], 3, 1000).unwrap(); // 0xFFFF
    wrap_sender.send(5, &[0x22], 3, 1000).unwrap(); // 0x0000
    wrap_sender.send(5, &[0x33], 3, 1000).unwrap(); // 0x0001
    wrap_sender.receive(&make_ack(0x0000), 1010).unwrap(); // retires 0xFFFF and 0x0000
    wrap_sender.receive(&make_ack(0xFFFF), 1020).unwrap(); // stale pre-wrap ACK: ignored!
    retransmitted.borrow_mut().clear();
    wrap_sender.tick(1600).unwrap(); // 500ms past 1010 -> retransmits 0x0001
    {
        let out = retransmitted.borrow();
        assert_eq!(out.len(), 1);
        assert_eq!(read_kex_packet(&out[0]).unwrap().reliable, 1);
    }
    wrap_sender.receive(&make_ack(0x0001), 1610).unwrap();
    retransmitted.borrow_mut().clear();
    wrap_sender.tick(2200).unwrap(); // queue empty -> no retransmit
    assert!(retransmitted.borrow().is_empty());
}

#[test]
fn q2_r1q2_solid32_no_i16_truncation() {
    let from = Q2EntityState {
        number: 5,
        ..Default::default()
    };
    // R1Q2 solid32 value > u16::MAX (would be truncated by i16)
    let solid32: u32 = 0x0082_1010;
    let to = Q2EntityState {
        number: 5,
        solid: solid32,
        ..Default::default()
    };
    let mut buf = SizeBuf::new(128);
    assert!(write_r1q2_delta_entity(
        &mut buf,
        &from,
        &to,
        false,
        false,
        PROTOCOL_VERSION_R1Q2_LONG_SOLID,
    )
    .unwrap());

    let mut reader = MessageReader::new(&buf.data[..buf.offset]);
    let (num, bits) = read_r1q2_entity_bits(&mut reader);
    assert_eq!(num, 5);
    let mut decoded = Q2EntityState::default();
    read_r1q2_delta_entity(
        &mut reader,
        &from,
        &mut decoded,
        num,
        bits,
        PROTOCOL_VERSION_R1Q2_LONG_SOLID,
    );
    assert_eq!(decoded.solid, solid32);
    // Trailing 4 bytes on the wire must be exact LE solid32
    assert_eq!(
        &buf.data[buf.offset - 4..buf.offset],
        &solid32.to_le_bytes()
    );
}

// ---------------------------------------------------------------------------
// 4. Quake III Arena (protocol 68)
// ---------------------------------------------------------------------------

fn qsrc_xor_reference(bytes: &[u8], start: usize, initial_key: u32, cmd: &str) -> Vec<u8> {
    // Direct transcription of cl_net_chan.c / sv_net_chan.c XOR loop
    let mut out = bytes.to_vec();
    let s = cmd.as_bytes();
    let mut key = (initial_key & 0xff) as u8;
    let mut index = 0usize;
    for (i, byte) in out.iter_mut().enumerate().skip(start) {
        if index >= s.len() {
            index = 0;
        }
        let ch = if s.is_empty() { 0 } else { s[index] };
        let masked = if ch > 127 || ch == b'%' { b'.' } else { ch };
        key ^= masked.wrapping_shl((i & 1) as u32);
        index += 1;
        *byte ^= key;
    }
    out
}

#[test]
fn q3_huffman_decoded_xor_obfuscation_both_directions() {
    let challenge: u32 = 0x1A2B_3C4D;

    // --- Client -> Server (CL_Netchan_Encode / SV_Netchan_Decode) ---
    let server_id: i32 = 42;
    let message_ack: i32 = 17;
    let reliable_ack: i32 = 3;
    let server_cmd = "cs 0 \"\\sv_hostname\\q3test\"";

    let mut cw = Q3MessageWriter::new(256);
    cw.write_long(server_id).unwrap();
    cw.write_long(message_ack).unwrap();
    cw.write_long(reliable_ack).unwrap();
    cw.write_byte(4).unwrap(); // clc_clientCommand
    cw.write_long(1).unwrap();
    cw.write_string(Some("say hello world from quake3 client"))
        .unwrap();
    cw.write_byte(5).unwrap(); // clc_EOF
    let client_plaintext = cw.to_bytes();
    assert!(client_plaintext.len() > 12);

    // Sanity-check: raw LE bytes[0..4] != server_id because message is Huffman-coded!
    let raw_le_first = i32::from_le_bytes(client_plaintext[0..4].try_into().unwrap());
    assert_ne!(raw_le_first, server_id);

    let expected_c2s = qsrc_xor_reference(
        &client_plaintext,
        12,
        challenge ^ (server_id as u32) ^ (message_ack as u32),
        server_cmd,
    );
    let encoded_c2s = xor_client_message(&client_plaintext, challenge, &|ack| {
        assert_eq!(ack, reliable_ack);
        server_cmd.to_string()
    });
    assert_eq!(encoded_c2s, expected_c2s);

    // Server-side decode reads Huffman header before XORing and recovers exact plaintext
    let decoded_c2s = xor_client_message(&encoded_c2s, challenge, &|ack| {
        assert_eq!(ack, reliable_ack);
        server_cmd.to_string()
    });
    assert_eq!(decoded_c2s, client_plaintext);

    // --- Server -> Client (SV_Netchan_Encode / CL_Netchan_Decode) ---
    let server_seq: u32 = 9;
    let client_reliable_ack: i32 = 5;
    let client_cmd = "userinfo \"\\name\\Ranger\"";

    let mut sw = Q3MessageWriter::new(256);
    sw.write_long(client_reliable_ack).unwrap();
    sw.write_byte(5).unwrap(); // svc_serverCommand
    sw.write_long(1).unwrap();
    sw.write_string(Some("print \"welcome to q3dm17\n\""))
        .unwrap();
    sw.write_byte(8).unwrap(); // svc_EOF
    let server_plaintext = sw.to_bytes();
    assert!(server_plaintext.len() > 4);

    // Sanity-check: raw LE bytes[0..4] != client_reliable_ack (Huffman encoded)
    assert_ne!(
        i32::from_le_bytes(server_plaintext[0..4].try_into().unwrap()),
        client_reliable_ack
    );

    let expected_s2c = qsrc_xor_reference(&server_plaintext, 4, challenge ^ server_seq, client_cmd);
    let encoded_s2c = xor_server_message(&server_plaintext, challenge, server_seq, client_cmd);
    assert_eq!(encoded_s2c, expected_s2c);

    // Client-side decode reads Huffman-encoded reliableAcknowledge BEFORE XORing
    assert_eq!(
        read_server_reliable_acknowledge(&encoded_s2c).unwrap(),
        client_reliable_ack
    );
    let decoded_s2c = xor_server_message_for_client(&encoded_s2c, challenge, server_seq, &|ack| {
        assert_eq!(ack, client_reliable_ack);
        client_cmd.to_string()
    })
    .unwrap();
    assert_eq!(decoded_s2c, server_plaintext);

    let mut sr = Q3MessageReader::new(&decoded_s2c);
    assert_eq!(sr.read_long().unwrap(), client_reliable_ack as i64);
    assert_eq!(sr.read_byte().unwrap(), 5);
}

#[test]
fn q3_out_of_order_fragment_reassembly_and_nat_qport_remapping() {
    let mut client = Netchannel::new(ChannelRole::Client, 4321).unwrap();
    let mut server = Netchannel::new(ChannelRole::Server, 4321).unwrap();

    // 3-fragment payload (1300 + 1300 + 400 = 3000 bytes) delivered out of order [2, 0, 1]
    let payload: Vec<u8> = (0..3000).map(|i| (i % 251) as u8).collect();
    let packets = client.transmit(&payload).unwrap();
    assert_eq!(packets.len(), 3);
    assert_eq!(peek_q3_client_qport(&packets[0]), Some(4321));
    assert_eq!(peek_q3_client_qport(&[0xff, 0xff, 0xff, 0xff, 1, 2]), None);

    assert!(matches!(
        server.receive(&packets[2], None),
        ChannelResult::Fragment { .. }
    ));
    assert!(matches!(
        server.receive(&packets[0], None),
        ChannelResult::Fragment { .. }
    ));
    match server.receive(&packets[1], None) {
        ChannelResult::Accepted {
            payload: assembled, ..
        } => assert_eq!(assembled, payload),
        other => panic!("expected Accepted, got {other:?}"),
    }

    // Exact multiple of FRAGMENT_SIZE (2600 bytes -> 2 full + 1 trailing empty fragment), order [2, 1, 0]
    let exact: Vec<u8> = (0..(FRAGMENT_SIZE * 2)).map(|i| (i % 199) as u8).collect();
    let exact_pkts = client.transmit(&exact).unwrap();
    assert_eq!(exact_pkts.len(), 3);
    assert!(matches!(
        server.receive(&exact_pkts[2], None),
        ChannelResult::Fragment { .. }
    ));
    assert!(matches!(
        server.receive(&exact_pkts[1], None),
        ChannelResult::Fragment { .. }
    ));
    match server.receive(&exact_pkts[0], None) {
        ChannelResult::Accepted {
            payload: assembled, ..
        } => assert_eq!(assembled, exact),
        other => panic!("expected Accepted, got {other:?}"),
    }

    // NAT (IP, qport) port-remapping recovery
    let ip = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    let initial_addr = SocketAddr::new(ip, 40000);
    let remapped_addr = SocketAddr::new(ip, 51234);
    let mut router = QportPeerRouter::new();
    router.insert(initial_addr, 4321, "client-slot-0");

    let (peer, remapped) = router.route_and_remap(initial_addr, 4321).unwrap();
    assert_eq!(*peer, "client-slot-0");
    assert!(!remapped);

    let (peer, remapped) = router.route_and_remap(remapped_addr, 4321).unwrap();
    assert_eq!(*peer, "client-slot-0");
    assert!(remapped);
    assert_eq!(router.peer_addr(ip, 4321), Some(remapped_addr));
}

// ---------------------------------------------------------------------------
// 5. DOSBox IPX delayed registration reply (WouldBlock retry)
// ---------------------------------------------------------------------------

struct DelayedIpxUdp {
    local: NetworkAddress,
    server: NetworkAddress,
    polls_until_reply: usize,
    reply: Vec<u8>,
    closed: bool,
}

impl IpDatagramTransport for DelayedIpxUdp {
    fn address(&self) -> NetworkAddress {
        self.local.clone()
    }
    fn max_datagram_bytes(&self) -> Option<usize> {
        Some(1472)
    }
    fn is_closed(&self) -> bool {
        self.closed
    }
    fn send_datagram(&mut self, _to: &NetworkAddress, _payload: &[u8]) -> bool {
        true
    }
    fn poll_event(&mut self) -> Option<ReceiveEvent> {
        if self.polls_until_reply > 0 {
            self.polls_until_reply -= 1;
            return None; // Simulate WouldBlock!
        }
        if self.reply.is_empty() {
            return None;
        }
        let payload = std::mem::take(&mut self.reply);
        Some(ReceiveEvent::Packet {
            from: self.server.clone(),
            payload,
            received_at: 10,
        })
    }
    fn subscribe_readable(&mut self, _listener: Box<dyn FnMut()>) -> Result<usize, String> {
        Ok(0)
    }
    fn unsubscribe_readable(&mut self, _id: usize) {}
    fn close_transport(&mut self) {
        self.closed = true;
    }
}

#[test]
fn dosbox_ipx_waits_past_initial_would_block_for_registration_reply() {
    let local = ip_address("127.0.0.1", 40000, false).unwrap();
    let server = ip_address("127.0.0.1", 213, false).unwrap();
    let assigned_node = ipx_address(1, [0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC], 2).unwrap();
    let reply = encode_ipx_packet(&IpxPacket {
        from: ipx_address(1, [0, 0, 0, 0, 0, 1], 2).unwrap(),
        to: assigned_node.clone(),
        hops: 0,
        packet_type: 0,
        payload: Vec::new(),
    })
    .unwrap();
    let udp = Box::new(DelayedIpxUdp {
        local,
        server: server.clone(),
        polls_until_reply: 3,
        reply,
        closed: false,
    });
    let net = DosBoxIpxNetwork::connect_with_timeout(udp, server, 0, Duration::from_millis(200))
        .expect("DOSBox IPX registration should wait past initial WouldBlock");
    assert_eq!(net.address(), assigned_node);
}
