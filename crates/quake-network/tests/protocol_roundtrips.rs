// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration roundtrip tests for Q3 Huffman & netchan XOR, NQ15 & QW28
//! framing/codecs, and Q2 multi-protocol codec dispatch (34/35/36/1038/2023).

use quake_network::coord::{MessageReader, SizeBuf};
use quake_network::kex_server_data::{read_kex_server_data, write_kex_server_data, KexServerData};
use quake_network::nq_channel::{
    ChannelDeliveryKind, ChannelSide, NetQuakeChannel, QuakeWorldChannel, NETFLAG_ACK, NETFLAG_CTL,
    NETFLAG_DATA, NETFLAG_EOM, NETFLAG_UNRELIABLE,
};
use quake_network::q1_constants::{ENTALPHA_DEFAULT, ENTSCALE_DEFAULT};
use quake_network::q1_decoder::{NetQuakeDecoder, NetQuakeMessage, RereleaseMessages};
use quake_network::q1_discovery::{Q1Protocol, QwProtocol};
use quake_network::q1_nq15::{
    read_baseline_nq15, read_clientdata_bits_nq15, read_clientdata_tail_nq15,
    read_entity_bits_nq15, read_entity_update_tail_nq15, read_sound_header_nq15,
    read_static_sound_index_nq15, write_clientdata_nq15,
};
use quake_network::q1_nq15_writers::{
    write_nq15_baseline, write_nq15_entity_update, write_nq15_sound, write_nq15_static,
    write_nq15_static_sound,
};
use quake_network::q1_wide_clientdata::WideClientdata;
use quake_network::q1_wire::{EntityState as Q1EntityState, WireVector};
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_codec_dispatch::{
    codec_name, decode_with_q2_dispatch, from_q2pro_read, from_r1_read, from_rerelease_read,
    from_vanilla_read, to_q2pro_server_params, to_r1_server_params, to_rerelease_server_params,
    to_vanilla_server_params, Q2CodecDispatch, ServerDataParams,
};
use quake_network::q2_constants::{
    PROTOCOL_VERSION, PROTOCOL_VERSION_Q2PRO, PROTOCOL_VERSION_R1Q2, PROTOCOL_VERSION_RERELEASE,
    PROTOCOL_VERSION_RERELEASE_CLASSIC, SVC_SERVERDATA,
};
use quake_network::q2_message::{create_message, msg_read_byte, msg_read_long};
use quake_network::q2_pro_codec::Q2ProCodec;
use quake_network::q2_r1_codec::{read_r1q2_server_data, write_r1q2_server_data};
use quake_network::q2_rerelease_codec::{
    read_server_data as read_rerelease_server_data,
    write_server_data as write_rerelease_server_data,
    write_server_data_classic as write_rerelease_server_data_classic,
};
use quake_network::q2_vanilla::{
    read_server_data as read_vanilla_server_data, write_server_data as write_vanilla_server_data,
};
use quake_network::q2_wire::{q2_codec_support, Q2CodecSupport, Q2PRO_NATIVE_REVISION};
use quake_network::q3_huffman::{
    compress_adaptive, create_message_huffman, decompress_adaptive, decompress_adaptive_with_limit,
};
use quake_network::q3_message::{
    MessageReader as Q3MessageReader, MessageWriter as Q3MessageWriter,
};
use quake_network::q3_netchan::{
    read_server_reliable_acknowledge, xor_client_message, xor_server_message,
    xor_server_message_for_client, ChannelResult, ChannelRole, Netchannel,
};
use quake_network::qw_delta::{read_qw_baseline, write_qw_baseline, QwEntityState};
use quake_network::qw_server_data::{
    read_quake_world_server_data, write_quake_world_server_data, QwServerData,
};

// ===========================================================================
// 1. Q3 Huffman (adaptive + message Huffman) & Q3 netchan XOR
// ===========================================================================

#[test]
fn q3_huffman_adaptive_known_answer_vectors_and_roundtrips() {
    // Hand-computed against qsrc/quake-iii-arena/code/qcommon/huffman.c (Huff_Compress):
    // Input "AA" = [0x41, 0x41]:
    // - Length header (big-endian u16): [0x00, 0x02], bit position = 16.
    // - Symbol 0 (0x41 = 0b0100_0001): NYT is root (0 bits), then 8 MSB-first bits
    //   0,1,0,0,0,0,0,1 packed LSB-first into byte 2 -> 0b1000_0010 = 0x82.
    // - addRef(0x41): root=INTERNAL, left=NYT (bit 0), right=leaf(0x41) (bit 1).
    // - Symbol 1 (0x41): in tree at root.right -> 1 bit (1) at bit 24 -> byte 3 = 0x01.
    // - Total bytes = (25 >> 3) + 1 = 4.
    let aa_compressed = compress_adaptive(b"AA").expect("compress AA");
    assert_eq!(aa_compressed, vec![0x00, 0x02, 0x82, 0x01]);
    assert_eq!(
        decompress_adaptive(&aa_compressed).expect("decompress AA"),
        b"AA"
    );

    // Input "AAB" = [0x41, 0x41, 0x42]:
    // - Header: [0x00, 0x03]; byte 2 = 0x82; bit 24 = 1 (second 'A').
    // - 'B' (0x42 = 0b0100_0010): NYT bit 0 at pos 25, then MSB-first 0,1,0,0,0,0,1,0
    //   at pos 26..33:
    //   byte 3 bits 0..7 = [1, 0, 0, 1, 0, 0, 0, 0] -> 0b0000_1001 = 0x09
    //   byte 4 bits 0..1 = [1, 0]                   -> 0b0000_0001 = 0x01
    // - Total bytes = (34 >> 3) + 1 = 5.
    let aab_compressed = compress_adaptive(b"AAB").expect("compress AAB");
    assert_eq!(aab_compressed, vec![0x00, 0x03, 0x82, 0x09, 0x01]);
    assert_eq!(
        decompress_adaptive(&aab_compressed).expect("decompress AAB"),
        b"AAB"
    );

    // Empty payload roundtrip.
    assert!(compress_adaptive(&[]).expect("compress empty").is_empty());
    assert!(decompress_adaptive(&[])
        .expect("decompress empty")
        .is_empty());

    // All 256 byte values + repetitive text payload roundtrip.
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    let compressed_all = compress_adaptive(&all_bytes).expect("compress 0..=255");
    assert_eq!(
        decompress_adaptive(&compressed_all).expect("decompress 0..=255"),
        all_bytes
    );

    let repeated: Vec<u8> = b"quake3-arena-huffman-adaptive-test "
        .iter()
        .copied()
        .cycle()
        .take(2048)
        .collect();
    let compressed_rep = compress_adaptive(&repeated).expect("compress repeated");
    assert!(
        compressed_rep.len() < repeated.len(),
        "repetitive input should compress"
    );
    assert_eq!(
        decompress_adaptive(&compressed_rep).expect("decompress repeated"),
        repeated
    );

    // Limit cap & truncated input error checks.
    let limited = decompress_adaptive_with_limit(&compressed_rep, 64).expect("decompress limited");
    assert_eq!(limited, &repeated[..64]);
    assert!(decompress_adaptive(&[0x00]).is_err());
    assert!(decompress_adaptive(&[0x00, 0x10, 0x82]).is_err());
}

#[test]
fn q3_message_huffman_and_bitstream_roundtrip() {
    let codec = create_message_huffman();

    // Every single byte 0..=255 roundtrips through the static Q3 message Huffman table.
    let mut bits: Vec<u8> = Vec::new();
    for sym in 0u8..=255u8 {
        codec.encode_symbol(sym, &mut |bit| bits.push(bit));
    }
    let mut cursor = 0usize;
    for expected in 0u8..=255u8 {
        let decoded = codec
            .decode_symbol(&mut || {
                let b = bits[cursor];
                cursor += 1;
                b
            })
            .expect("decode message huffman symbol");
        assert_eq!(decoded, expected);
    }
    assert_eq!(cursor, bits.len());

    // Full Q3 MessageWriter / MessageReader bitstream roundtrip (uses MessageHuffman).
    let mut writer = Q3MessageWriter::new(1024);
    writer.write_long(0x1357_2468).expect("write_long");
    writer.write_short(-12345).expect("write_short");
    writer.write_byte(0xfe).expect("write_byte");
    writer.write_bits(0b1_0110, 5).expect("write_bits +5");
    writer.write_bits(-7, -5).expect("write_bits -5");
    writer.write_bits(-19, -8).expect("write_bits -8");
    writer.write_bits(-321, -10).expect("write_bits -10");
    writer.write_float(3.5).expect("write_float");
    writer
        .write_string(Some("q3dm17 longest yard"))
        .expect("write_string");
    let wire = writer.to_bytes();

    let mut reader = Q3MessageReader::new(&wire);
    assert_eq!(reader.read_long().expect("read_long") as i32, 0x1357_2468);
    assert_eq!(reader.read_short().expect("read_short"), -12345);
    assert_eq!(reader.read_byte().expect("read_byte"), 0xfe);
    assert_eq!(reader.read_bits(5).expect("read_bits +5"), 0b1_0110);
    assert_eq!(reader.read_bits(-5).expect("read_bits -5"), -7);
    assert_eq!(reader.read_bits(-8).expect("read_bits -8"), -19);
    assert_eq!(reader.read_bits(-10).expect("read_bits -10"), -321);
    assert_eq!(
        reader.read_float().expect("read_float").to_bits(),
        3.5f32.to_bits()
    );
    assert_eq!(
        reader.read_string().expect("read_string"),
        "q3dm17 longest yard"
    );
}

#[test]
fn q3_netchan_xor_known_answer_vectors_and_roundtrips() {
    // Hand-computed vector for xor_server_message per qsrc/quake-iii-arena/code/
    // server/sv_net_chan.c (SV_Netchan_Encode) & client/cl_net_chan.c (CL_Netchan_Decode):
    //   challenge = 0x1234_5678, sequence = 0x0000_0005
    //   command = "A%z\u{00e9}" -> UTF-8 bytes [0x41, 0x25, 0x7a, 0xc3, 0xa9]
    //   initial key = (0x78 ^ 0x05) = 0x7d
    //   bytes 0..4 are NOT XORed (SV_ENCODE_START = 4):
    //   i=4 (i&1=0), c=0x41 ('A')       -> key = 0x7d ^ 0x41 = 0x3c
    //   i=5 (i&1=1), c=0x25 ('%'->'.')  -> key = 0x3c ^ (0x2e << 1) = 0x3c ^ 0x5c = 0x60
    //   i=6 (i&1=0), c=0x7a ('z')       -> key = 0x60 ^ 0x7a = 0x1a
    //   i=7 (i&1=1), c=0xc3 (>127->'.') -> key = 0x1a ^ 0x5c = 0x46
    //   i=8 (i&1=0), c=0xa9 (>127->'.') -> key = 0x46 ^ 0x2e = 0x68
    //   i=9 (i&1=1), wrap c=0x41 ('A')  -> key = 0x68 ^ ((0x41 << 1) & 0xff) = 0x68 ^ 0x82 = 0xea
    let challenge: u32 = 0x1234_5678;
    let sequence: u32 = 5;
    let command = "A%z\u{00e9}";

    let mut plain_server = vec![0xaa, 0xbb, 0xcc, 0xdd, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55];
    let encoded_server = xor_server_message(&plain_server, challenge, sequence, command);
    let expected_server = vec![
        0xaa,
        0xbb,
        0xcc,
        0xdd,
        0x3c, // 0x00 ^ 0x3c
        0x11 ^ 0x60,
        0x22 ^ 0x1a,
        0x33 ^ 0x46,
        0x44 ^ 0x68,
        0x55 ^ 0xea,
    ];
    assert_eq!(encoded_server, expected_server);
    let decoded_server = xor_server_message(&encoded_server, challenge, sequence, command);
    assert_eq!(decoded_server, plain_server);

    // Server -> Client helper reading Huffman-encoded reliableAcknowledge from payload[0..4].
    let mut sv_writer = Q3MessageWriter::new(128);
    sv_writer.write_long(7).expect("write reliableAck");
    sv_writer
        .write_string(Some("server snapshot payload"))
        .expect("write payload");
    plain_server = sv_writer.to_bytes();
    assert_eq!(
        read_server_reliable_acknowledge(&plain_server).expect("read reliableAck"),
        7
    );
    let sv_wire = xor_server_message(&plain_server, challenge, 42, "say glhf");
    let sv_restored = xor_server_message_for_client(&sv_wire, challenge, 42, &|ack| {
        assert_eq!(ack, 7);
        "say glhf".to_string()
    })
    .expect("xor_server_message_for_client");
    assert_eq!(sv_restored, plain_server);

    // Hand-computed vector for xor_client_message per cl_net_chan.c (CL_Netchan_Encode)
    // and sv_net_chan.c (SV_Netchan_Decode):
    // First 3 Huffman-encoded longs (serverId, messageAcknowledge, reliableAcknowledge),
    // XOR starts at CL_ENCODE_START = 12 with key = challenge ^ serverId ^ messageAcknowledge.
    let server_id: i32 = 0x1020_3040;
    let msg_ack: i32 = 0x0000_0009;
    let rel_ack: i32 = 3;
    let mut cl_writer = Q3MessageWriter::new(128);
    cl_writer.write_long(server_id).expect("write serverId");
    cl_writer.write_long(msg_ack).expect("write msgAck");
    cl_writer.write_long(rel_ack).expect("write relAck");
    let mut cl_plain = cl_writer.to_bytes();
    while cl_plain.len() < 12 {
        cl_plain.push(0);
    }
    let start_len = cl_plain.len();
    cl_plain.extend_from_slice(&[0x10, 0x20, 0x30, 0x40]);

    // Command = "ok" -> [0x6f, 0x6b].
    // Initial key = (0x78 ^ 0x40 ^ 0x09) = 0x31.
    // Verify the exact C loop over indices 12..cl_plain.len().
    let cl_cmd = "ok";
    let cl_encoded = xor_client_message(&cl_plain, challenge, &|ack| {
        assert_eq!(ack, rel_ack);
        cl_cmd.to_string()
    });
    assert_eq!(&cl_encoded[..12], &cl_plain[..12]);

    let mut expected_cl = cl_plain.clone();
    let mut key: u8 = ((challenge ^ (server_id as u32) ^ (msg_ack as u32)) & 0xff) as u8;
    let cmd_bytes = cl_cmd.as_bytes();
    let mut idx = 0usize;
    for (i, slot) in expected_cl.iter_mut().enumerate().skip(12) {
        if idx >= cmd_bytes.len() {
            idx = 0;
        }
        key ^= cmd_bytes[idx].wrapping_shl((i & 1) as u32);
        idx += 1;
        *slot ^= key;
    }
    assert_eq!(cl_encoded, expected_cl);
    assert_ne!(&cl_encoded[start_len..], &cl_plain[start_len..]);

    // Decoding applies the exact same involution.
    let cl_decoded = xor_client_message(&cl_encoded, challenge, &|_| cl_cmd.to_string());
    assert_eq!(cl_decoded, cl_plain);

    // End-to-end Q3 Netchannel transmit + receive with XOR-protected payload.
    let mut client_chan = Netchannel::new(ChannelRole::Client, 27961).expect("client chan");
    let mut server_chan = Netchannel::new(ChannelRole::Server, 27961).expect("server chan");
    let wire_packets = client_chan
        .transmit(&cl_encoded)
        .expect("transmit q3 packet");
    assert_eq!(wire_packets.len(), 1);
    match server_chan.receive(&wire_packets[0], None) {
        ChannelResult::Accepted { payload, qport, .. } => {
            assert_eq!(qport, Some(27961));
            let restored = xor_client_message(&payload, challenge, &|_| cl_cmd.to_string());
            assert_eq!(restored, cl_plain);
        }
        other => panic!("expected Accepted, got {other:?}"),
    }
}

// ===========================================================================
// 2. NQ15 (protocol 15) & QW28 framing and codec roundtrips
// ===========================================================================

#[test]
fn nq15_netchan_framing_reliable_unreliable_and_ctl_roundtrip() {
    let mut server = NetQuakeChannel::new(8192, 16);
    let mut client = NetQuakeChannel::new(8192, 16);

    // Reliable multi-fragment delivery (40 bytes split into 16 + 16 + 8).
    let reliable_msg: Vec<u8> = (0u8..40u8).collect();
    assert!(server.can_send_reliable());
    server.queue_reliable(&reliable_msg);
    assert!(!server.can_send_reliable());

    let mut next_pkt = server.next(100).expect("first frag").expect("some frag");
    let mut delivered: Option<Vec<u8>> = None;
    let mut fragments_seen = 0usize;

    loop {
        // Verify big-endian WinQuake net_dgrm.c header: flags | total_len, big-endian sequence.
        let word = u32::from_be_bytes([next_pkt[0], next_pkt[1], next_pkt[2], next_pkt[3]]);
        let seq = u32::from_be_bytes([next_pkt[4], next_pkt[5], next_pkt[6], next_pkt[7]]);
        assert_eq!((word & 0xffff) as usize, next_pkt.len());
        assert_ne!(word & NETFLAG_DATA, 0);
        assert_eq!(seq, fragments_seen as u32);
        fragments_seen += 1;

        let recv = client.receive(&next_pkt, 100, 1000).expect("client recv");
        assert_eq!(recv.replies.len(), 1);
        let ack = &recv.replies[0];
        let ack_word = u32::from_be_bytes([ack[0], ack[1], ack[2], ack[3]]);
        assert_eq!(ack_word, NETFLAG_ACK | 8);
        assert_eq!(u32::from_be_bytes([ack[4], ack[5], ack[6], ack[7]]), seq);

        if let Some((kind, payload, _, dropped)) = recv.delivery {
            assert_eq!(kind, ChannelDeliveryKind::Reliable);
            assert_eq!(dropped, 0);
            assert_ne!(word & NETFLAG_EOM, 0);
            delivered = Some(payload);
        }

        let srv_recv = server.receive(ack, 110, 1000).expect("server ack");
        if let Some(reply) = srv_recv.replies.into_iter().next() {
            next_pkt = reply;
        } else {
            break;
        }
    }

    assert_eq!(fragments_seen, 3);
    assert_eq!(delivered.as_deref(), Some(reliable_msg.as_slice()));
    assert!(server.can_send_reliable());

    // Unreliable packet framing + sequence/drop accounting.
    let u0 = server.unreliable(b"frame0").expect("unreliable 0");
    let u1 = server.unreliable(b"frame1").expect("unreliable 1");
    let u2 = server.unreliable(b"frame2").expect("unreliable 2");
    assert_eq!(
        u32::from_be_bytes([u0[0], u0[1], u0[2], u0[3]]),
        NETFLAG_UNRELIABLE | (8 + 6)
    );
    // Receive u0, drop u1, receive u2 (dropped == 1).
    let r0 = client.receive(&u0, 200, 1000).expect("recv u0");
    assert_eq!(
        r0.delivery,
        Some((ChannelDeliveryKind::Unreliable, b"frame0".to_vec(), 0, 0))
    );
    let r2 = client.receive(&u2, 210, 1000).expect("recv u2");
    assert_eq!(
        r2.delivery,
        Some((ChannelDeliveryKind::Unreliable, b"frame2".to_vec(), 2, 1))
    );
    // Late u1 must be ignored.
    let r1 = client.receive(&u1, 220, 1000).expect("recv stale u1");
    assert!(r1.delivery.is_none());

    // Control packet (NETFLAG_CTL) passes cleanly with no delivery.
    let mut ctl = Vec::new();
    ctl.extend_from_slice(&(NETFLAG_CTL | 10).to_be_bytes());
    ctl.extend_from_slice(&0u32.to_be_bytes());
    ctl.extend_from_slice(&[0x01, 0x0f]);
    let r_ctl = client.receive(&ctl, 230, 1000).expect("recv ctl");
    assert!(r_ctl.delivery.is_none());
    assert!(r_ctl.replies.is_empty());
}

#[test]
fn nq15_wire_primitives_and_decoder_roundtrip() {
    // Verify NQ15 tail primitives directly.
    assert_eq!(read_entity_bits_nq15(0x1234), 0x1234);
    assert_eq!(read_entity_update_tail_nq15().alpha, 0);
    assert_eq!(read_clientdata_tail_nq15().weaponalpha, 0);

    // Baseline roundtrip via write_nq15_baseline -> read_baseline_nq15 & NetQuakeDecoder.
    let baseline = Q1EntityState {
        origin: WireVector([128.0, -64.0, 32.0]),
        angles: WireVector([45.0, 90.0, 0.0]),
        modelindex: 7,
        frame: 3,
        colormap: 2,
        skin: 1,
        alpha: ENTALPHA_DEFAULT,
        scale: ENTSCALE_DEFAULT,
        effects: 0,
    };

    let mut base_buf = SizeBuf::new(256);
    write_nq15_baseline(&mut base_buf, 12, &baseline);
    let mut base_reader = MessageReader::new(base_buf.bytes());
    assert_eq!(base_reader.byte(), 22); // svc_spawnbaseline
    assert_eq!(base_reader.short(), 12);
    let decoded_base = read_baseline_nq15(&mut base_reader);
    assert_eq!(decoded_base.modelindex, 7);
    assert_eq!(decoded_base.frame, 3);
    assert_eq!(decoded_base.colormap, 2);
    assert_eq!(decoded_base.skin, 1);
    assert_eq!(decoded_base.origin.0, [128.0, -64.0, 32.0]);

    // Sound header & static sound index direct roundtrips.
    let mut snd_buf = SizeBuf::new(64);
    assert!(write_nq15_sound(
        &mut snd_buf,
        42,
        3,
        19,
        200,
        1.5,
        [16.0, -32.0, 64.0]
    ));
    let mut snd_reader = MessageReader::new(snd_buf.bytes());
    assert_eq!(snd_reader.byte(), 6); // svc_sound
    let mask = snd_reader.byte();
    assert_eq!(mask, 3); // SND_VOLUME | SND_ATTENUATION
    assert_eq!(snd_reader.byte(), 200);
    assert_eq!(snd_reader.byte(), 96); // 1.5 * 64
    let (ent, ch, sound_num) = read_sound_header_nq15(&mut snd_reader);
    assert_eq!((ent, ch, sound_num), (42, 3, 19));

    let mut static_snd_buf = SizeBuf::new(64);
    assert!(write_nq15_static_sound(
        &mut static_snd_buf,
        [8.0, 16.0, 24.0],
        55,
        0.5,
        1.0
    ));
    let mut ss_reader = MessageReader::new(static_snd_buf.bytes());
    assert_eq!(ss_reader.byte(), 29); // svc_spawnstaticsound
    let _ = (ss_reader.coord(), ss_reader.coord(), ss_reader.coord());
    assert_eq!(read_static_sound_index_nq15(&mut ss_reader), 55);

    // Clientdata bits direct check.
    let cd = WideClientdata {
        viewheight: 24,
        idealpitch: 0,
        punchangle: [2, -1, 0],
        velocity: [32, -64, 16],
        items: 0x0000_1001,
        onground: true,
        inwater: false,
        weaponframe: 4,
        armorvalue: 75,
        weaponmodelindex: 5,
        health: 92,
        currentammo: 18,
        ammo_shells: 18,
        ammo_nails: 40,
        ammo_rockets: 6,
        ammo_cells: 12,
        weapon: 2,
        alpha: 0,
        standard_quake: true,
    };
    let mut cd_buf = SizeBuf::new(128);
    write_clientdata_nq15(&mut cd_buf, &cd);
    let mut cd_reader = MessageReader::new(cd_buf.bytes());
    assert_eq!(cd_reader.byte(), 15); // svc_clientdata
    let cd_bits = read_clientdata_bits_nq15(&mut cd_reader);
    assert_ne!(cd_bits & 0x200, 0); // SU_ITEMS

    // Full NQ15 packet through NetQuakeDecoder (baseline + entity update + clientdata + static + sound).
    let mut pkt = SizeBuf::new(512);
    write_nq15_baseline(&mut pkt, 12, &baseline);
    write_nq15_entity_update(
        &mut pkt,
        12,
        [200.0, -64.0, 48.0],
        [45.0, 180.0, 0.0],
        7,
        9,
        2,
        1,
        4,
        true,
        &baseline,
    );
    write_clientdata_nq15(&mut pkt, &cd);
    assert!(write_nq15_static(&mut pkt, &baseline));
    assert!(write_nq15_sound(
        &mut pkt,
        12,
        2,
        31,
        255,
        1.0,
        [200.0, -64.0, 48.0]
    ));
    assert!(write_nq15_static_sound(
        &mut pkt,
        [10.0, 20.0, 30.0],
        44,
        1.0,
        2.0
    ));

    let mut decoder =
        NetQuakeDecoder::new(Q1Protocol::NetQuake, RereleaseMessages::KnownRetail, true);
    let messages = decoder.decode(pkt.bytes()).expect("decode NQ15 packet");
    assert_eq!(messages.len(), 6);

    assert!(matches!(
        &messages[0],
        NetQuakeMessage::Baseline { state } if state.number == 12 && state.model_index == 7
    ));
    assert!(matches!(
        &messages[1],
        NetQuakeMessage::Entity { state }
            if state.number == 12
                && state.frame == 9
                && state.effects == 4
                && state.step
                && state.origin.0 == [200.0, -64.0, 48.0]
    ));
    assert!(matches!(
        &messages[2],
        NetQuakeMessage::ClientData { data, .. }
            if data.health == 92
                && data.armor == 75
                && data.ammo == 18
                && data.weapon_model == 5
                && data.on_ground
    ));
    assert!(matches!(
        &messages[3],
        NetQuakeMessage::Static { state } if state.model_index == 7 && state.skin == 1
    ));
    assert!(matches!(
        &messages[4],
        NetQuakeMessage::Sound {
            entity: 12,
            channel: 2,
            index: 31,
            ..
        }
    ));
    assert!(matches!(
        &messages[5],
        NetQuakeMessage::StaticSound { index: 44, .. }
    ));
}

#[test]
fn qw28_netchan_framing_and_payload_roundtrip() {
    let qport: u16 = 0x4321;
    let mut client =
        QuakeWorldChannel::new(ChannelSide::Client, qport, 1450, 25000).expect("qw client");
    let mut server =
        QuakeWorldChannel::new(ChannelSide::Server, qport, 1450, 25000).expect("qw server");

    let mut srv_last = 0.0;
    let mut srv_lat = 0.0;
    let mut srv_rate = 0.0;
    let mut cl_last = 0.0;
    let mut cl_lat = 0.0;
    let mut cl_rate = 0.0;

    // 1) Client -> Server packet with reliable payload (10-byte header with qport).
    client.queue_reliable(b"cmd new", 1450);
    assert!(client.has_reliable());
    let c2s_1 = client.transmit(b"move1", 100.0, false, 25000, 1450);
    // Verify little-endian QW net_chan.c header: w1 = seq | (reliable<<31), w2 = ack | (rel_ack<<31), qport.
    let w1 = u32::from_le_bytes([c2s_1[0], c2s_1[1], c2s_1[2], c2s_1[3]]);
    let w2 = u32::from_le_bytes([c2s_1[4], c2s_1[5], c2s_1[6], c2s_1[7]]);
    let wire_qport = u16::from_le_bytes([c2s_1[8], c2s_1[9]]);
    assert_eq!(w1 & 0x8000_0000, 0x8000_0000, "reliable bit must be set");
    assert_eq!(w1 & 0x7fff_ffff, 1);
    assert_eq!(w2, 0);
    assert_eq!(wire_qport, qport);
    assert_eq!(&c2s_1[10..], b"cmd newmove1");

    // Wrong qport packet must be rejected by server.
    let mut bad_qport = c2s_1.clone();
    bad_qport[8] ^= 0xff;
    assert!(server
        .receive(
            &bad_qport,
            100.0,
            &mut srv_last,
            &mut srv_lat,
            &mut srv_rate
        )
        .is_none());

    let deliv_srv = server
        .receive(&c2s_1, 105.0, &mut srv_last, &mut srv_lat, &mut srv_rate)
        .expect("server accepts c2s_1");
    assert_eq!(deliv_srv.sequence, 1);
    assert_eq!(deliv_srv.dropped, 0);
    assert_eq!(deliv_srv.payload, b"cmd newmove1");

    // 2) Server -> Client packet with real QW28 svc_serverdata + baseline (8-byte header, no qport).
    let server_data = QwServerData {
        protocol: QwProtocol::Classic,
        server_count: 77,
        game_directory: "qw".to_string(),
        player_slot: 3,
        spectator: false,
        level: "dm6".to_string(),
        move_variables: [800.0, 1.0, 320.0, 10.0, 4.0, 100.0, 1.0, 1.0, 10.0, 0.0],
    };
    let qw_ent = QwEntityState {
        origin: [64.0, -128.0, 16.0],
        angles: [0.0, 90.0, 0.0],
        modelindex: 4,
        frame: 2,
        colormap: 1,
        skinnum: 0,
        ..QwEntityState::default()
    };
    let mut sv_payload = SizeBuf::new(512);
    write_quake_world_server_data(&mut sv_payload, &server_data, false);
    write_qw_baseline(&mut sv_payload, &qw_ent, 0);

    server.queue_reliable(sv_payload.bytes(), 1450);
    let s2c_1 = server.transmit(&[], 110.0, false, 25000, 1450);
    let sw1 = u32::from_le_bytes([s2c_1[0], s2c_1[1], s2c_1[2], s2c_1[3]]);
    let sw2 = u32::from_le_bytes([s2c_1[4], s2c_1[5], s2c_1[6], s2c_1[7]]);
    assert_ne!(sw1 & 0x8000_0000, 0, "server reliable bit set");
    assert_eq!(sw2 & 0x7fff_ffff, 1, "server acks client seq 1");
    assert_ne!(sw2 & 0x8000_0000, 0, "server toggled incoming reliable ack");
    assert_eq!(&s2c_1[8..], sv_payload.bytes());

    let deliv_cl = client
        .receive(&s2c_1, 120.0, &mut cl_last, &mut cl_lat, &mut cl_rate)
        .expect("client accepts s2c_1");
    assert_eq!(deliv_cl.acknowledged, 1);

    let mut reader = MessageReader::new(&deliv_cl.payload);
    assert_eq!(reader.byte(), 11); // svc_serverdata
    let decoded_sd = read_quake_world_server_data(&mut reader).expect("read qw serverdata");
    assert_eq!(decoded_sd, server_data);
    let decoded_ent = read_qw_baseline(&mut reader, 0);
    assert_eq!(decoded_ent, qw_ent);
}

// ===========================================================================
// 3. Q2 codec dispatch (34 vanilla, 35 R1Q2, 36 Q2PRO, 1038 Q2rePRO, 2023 KEX)
// ===========================================================================

fn base_server_data_params() -> ServerDataParams {
    ServerDataParams {
        server_fps: Some(40),
        wire_flags: Some(0x0018),
        protocol_revision: Some(1038),
        servercount: 9001,
        attractloop: false,
        gamedir: "baseq2".to_string(),
        clientnum: 3,
        clientnums: None,
        levelname: "q2dm1".to_string(),
        server_state: 2,
        r1q2_version: Some(1905),
        r1q2_strafejump_hack: Some(true),
        q2pro_version: Some(1026),
        q2pro_strafejump_hack: Some(true),
        q2pro_qw_mode: Some(false),
        q2pro_waterjump_hack: Some(true),
    }
}

#[test]
fn q2_dispatch_selection_names_and_negotiation() {
    // 34 (vanilla)
    let vanilla = Q2CodecDispatch::new(Q2ChannelProtocol::classic()).expect("vanilla dispatch");
    assert_eq!(vanilla.codec_kind(), "vanilla");
    assert_eq!(codec_name(Q2ChannelProtocolKind::Classic), "vanilla");
    assert!(vanilla.clc_move_has_checksum());
    assert!(!vanilla.floating_coordinates());
    assert!(!vanilla.wide_indexes());
    assert_eq!(vanilla.opcode(0xe5), (0xe5, 0));

    // 35 (R1Q2)
    let mut r1 = Q2CodecDispatch::new(Q2ChannelProtocol {
        kind: Q2ChannelProtocolKind::R1q2,
        version: 1905,
    })
    .expect("r1q2 dispatch");
    assert_eq!(r1.codec_kind(), "r1q2");
    assert!(!r1.clc_move_has_checksum());
    assert_eq!(r1.opcode(0b101_01100), (0b01100, 0b101_00000));
    r1.accept_server_revision(Some(1904))
        .expect("negotiate down to 1904");
    assert_eq!(r1.protocol().version, 1904);
    assert_eq!(r1.offered_protocol().version, 1905);
    assert!(r1.accept_server_revision(Some(1999)).is_err());

    // 36 (Q2PRO) + reserved 1016 rejection per q2proto_internal_protocol.h
    assert!(matches!(
        q2_codec_support(Q2ChannelProtocolKind::Q2pro, Q2PRO_NATIVE_REVISION),
        Q2CodecSupport::Unbound { .. }
    ));
    assert!(Q2CodecDispatch::new(Q2ChannelProtocol {
        kind: Q2ChannelProtocolKind::Q2pro,
        version: Q2PRO_NATIVE_REVISION,
    })
    .is_err());

    let mut q2pro = Q2CodecDispatch::new(Q2ChannelProtocol::q2pro()).expect("q2pro dispatch");
    assert_eq!(q2pro.codec_kind(), "q2pro");
    assert!(!q2pro.clc_move_has_checksum());
    assert_eq!(q2pro.opcode(0b110_01100), (0b01100, 0b110_00000));
    q2pro
        .accept_q2_pro_features(1026, 0x0018)
        .expect("accept q2pro features");
    assert_eq!(q2pro.q2pro_revision(), 1026);
    assert_eq!(q2pro.q2pro_flags(), 0x0018);

    // 1038 (Q2rePRO / Rerelease)
    let rerelease = Q2CodecDispatch::new(Q2ChannelProtocol {
        kind: Q2ChannelProtocolKind::Rerelease,
        version: 1038,
    })
    .expect("rerelease dispatch");
    assert_eq!(rerelease.codec_kind(), "rerelease");
    assert!(!rerelease.clc_move_has_checksum());
    assert!(rerelease.floating_coordinates());
    assert!(rerelease.wide_indexes());

    // 4038 (PrivateClassic / Rerelease classic-fields carrier)
    let private_classic = Q2CodecDispatch::new(Q2ChannelProtocol {
        kind: Q2ChannelProtocolKind::PrivateClassic,
        version: 4038,
    })
    .expect("private-classic dispatch");
    assert_eq!(private_classic.codec_kind(), "private-classic");
    assert!(!private_classic.clc_move_has_checksum());
    assert!(private_classic.floating_coordinates());
    assert!(private_classic.wide_indexes());

    // 2023 (KEX)
    let kex = Q2CodecDispatch::new(Q2ChannelProtocol::kex()).expect("kex dispatch");
    assert_eq!(kex.codec_kind(), "kex");
    assert!(!kex.clc_move_has_checksum());
    assert!(kex.floating_coordinates());
    assert!(kex.wide_indexes());
}

#[test]
fn q2_serverdata_roundtrip_all_five_protocols() {
    let params = base_server_data_params();

    // 1) Protocol 34 (vanilla)
    {
        let mut buf = SizeBuf::new(256);
        let p = to_vanilla_server_params(&params);
        write_vanilla_server_data(&p, &mut buf);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), SVC_SERVERDATA as u8);
        assert_eq!(reader.long(), PROTOCOL_VERSION);
        let read = from_vanilla_read(&read_vanilla_server_data(&mut reader));
        assert_eq!(read.servercount, params.servercount);
        assert_eq!(read.attractloop, params.attractloop);
        assert_eq!(read.gamedir, params.gamedir);
        assert_eq!(read.clientnum, params.clientnum);
        assert_eq!(read.levelname, params.levelname);
        assert_eq!(reader.remaining(), 0);
    }

    // 2) Protocol 35 (R1Q2)
    {
        let mut buf = SizeBuf::new(256);
        let p = to_r1_server_params(&params);
        write_r1q2_server_data(&mut buf, &p);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), SVC_SERVERDATA as u8);
        assert_eq!(reader.long(), PROTOCOL_VERSION_R1Q2);
        let read = from_r1_read(&read_r1q2_server_data(&mut reader));
        assert_eq!(read.servercount, params.servercount);
        assert_eq!(read.gamedir, params.gamedir);
        assert_eq!(read.clientnum, params.clientnum);
        assert_eq!(read.levelname, params.levelname);
        assert_eq!(read.r1q2_version, Some(1905));
        assert_eq!(read.r1q2_strafejump_hack, Some(true));
        assert_eq!(reader.remaining(), 0);
    }

    // 3) Protocol 36 (Q2PRO): test both revision >= 1024 (word flags) and < 1024 (3 hack bytes).
    for (rev, flags) in [(1026i64, Some(0x0015i32)), (1022i64, None)] {
        let mut p_unified = params.clone();
        p_unified.q2pro_version = Some(rev);
        p_unified.wire_flags = flags;
        let p = to_q2pro_server_params(&p_unified, rev);

        let mut writer_codec = Q2ProCodec::new();
        let mut buf = SizeBuf::new(256);
        writer_codec.write_server_data(&mut buf, &p);

        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), SVC_SERVERDATA as u8);
        assert_eq!(reader.long(), PROTOCOL_VERSION_Q2PRO);

        let mut reader_codec = Q2ProCodec::new();
        let raw = reader_codec.read_server_data(&mut reader, rev);
        let read = from_q2pro_read(&raw);
        assert_eq!(read.servercount, params.servercount);
        assert_eq!(read.gamedir, params.gamedir);
        assert_eq!(read.clientnum, params.clientnum);
        assert_eq!(read.levelname, params.levelname);
        assert_eq!(read.q2pro_version, Some(rev));
        assert_eq!(read.q2pro_strafejump_hack, Some(true));
        assert_eq!(read.q2pro_qw_mode, Some(false));
        assert_eq!(read.q2pro_waterjump_hack, Some(true));
        assert_eq!(reader.remaining(), 0);
    }

    // 4) Protocol 1038 (Q2rePRO / Rerelease) driven through Q2CodecDispatch + Q2SzBuf.
    {
        let mut dispatch = Q2CodecDispatch::new(Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::Rerelease,
            version: 1038,
        })
        .expect("rerelease dispatch");
        let p = to_rerelease_server_params(&params);
        let mut buf = create_message(256);
        write_rerelease_server_data(&mut buf, &p).expect("write rerelease serverdata");
        let wire = buf.data[..buf.cursize].to_vec();

        let read = decode_with_q2_dispatch(&mut dispatch, &wire, |d| {
            let msg = &mut d.inner_mut().message;
            assert_eq!(msg_read_byte(msg), SVC_SERVERDATA);
            assert_eq!(msg_read_long(msg), PROTOCOL_VERSION_RERELEASE);
            Ok(from_rerelease_read(&read_rerelease_server_data(msg)))
        })
        .expect("decode rerelease serverdata");

        assert_eq!(read.servercount, params.servercount);
        assert_eq!(read.attractloop, params.attractloop);
        assert_eq!(read.gamedir, params.gamedir);
        assert_eq!(read.clientnum, params.clientnum);
        assert_eq!(read.levelname, params.levelname);
        assert_eq!(read.protocol_revision, Some(1038));
        assert_eq!(read.server_state, params.server_state);
        assert_eq!(read.wire_flags, params.wire_flags);
        assert_eq!(read.server_fps, params.server_fps);
    }

    // 4b) Protocol 4038 (PrivateClassic / Rerelease classic) driven through Q2CodecDispatch.
    {
        let mut dispatch = Q2CodecDispatch::new(Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::PrivateClassic,
            version: 4038,
        })
        .expect("private-classic dispatch");
        let p = to_rerelease_server_params(&params);
        let mut buf = create_message(256);
        write_rerelease_server_data_classic(&mut buf, &p)
            .expect("write private-classic serverdata");
        let wire = buf.data[..buf.cursize].to_vec();

        let read = decode_with_q2_dispatch(&mut dispatch, &wire, |d| {
            let msg = &mut d.inner_mut().message;
            assert_eq!(msg_read_byte(msg), SVC_SERVERDATA);
            assert_eq!(msg_read_long(msg), PROTOCOL_VERSION_RERELEASE_CLASSIC);
            Ok(from_rerelease_read(&read_rerelease_server_data(msg)))
        })
        .expect("decode private-classic serverdata");

        assert_eq!(read.servercount, params.servercount);
        assert_eq!(read.gamedir, params.gamedir);
        assert_eq!(read.clientnum, params.clientnum);
        assert_eq!(read.levelname, params.levelname);
        assert_eq!(read.protocol_revision, Some(1038));
        assert_eq!(read.server_fps, params.server_fps);
    }

    // 5) Protocol 2023 (KEX): both single-client and split-screen serverdata.
    for client_numbers in [vec![4i64], vec![1i64, 2, 5]] {
        let kex_sd = KexServerData {
            server_count: 12345,
            attract_loop: false,
            server_fps: 40,
            game_directory: "baseq2".to_string(),
            client_number: client_numbers[0],
            client_numbers: client_numbers.clone(),
            level_name: "base1".to_string(),
        };
        let mut buf = SizeBuf::new(256);
        buf.write_byte(SVC_SERVERDATA as u8);
        buf.write_long(2023);
        write_kex_server_data(&mut buf, &kex_sd).expect("write kex serverdata");

        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), SVC_SERVERDATA as u8);
        assert_eq!(reader.long(), 2023);
        let decoded = read_kex_server_data(&mut reader).expect("read kex serverdata");
        assert_eq!(decoded, kex_sd);
        assert_eq!(reader.remaining(), 0);
    }
}
