// SPDX-License-Identifier: GPL-2.0-or-later
//! Native protocol codecs and mixed-game transport.
//! Port of `src/network/` (common + unified packet subset).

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

pub mod chat;
pub mod chat_socket;
pub mod checksum;
pub mod common_kernels;
pub mod coord;
pub mod delta;
pub mod delta_full;
pub mod endpoint;
pub mod entity_codec;
pub mod handshake;
pub mod history;
pub mod kex_usercmd;
pub mod move_cmd;
pub mod mvd;
pub mod mvd_emission;
pub mod opcodes;
pub mod packet;
pub mod packet_queue;
pub mod peer_table;
pub mod q2_channel;
pub mod q2_demo;
pub mod q2_q3;
pub mod q2_server_data;
pub mod q2_temp_entities;
pub mod q2_vanilla;
pub mod q2pro_entity;
pub mod q2pro_scalars;
pub mod ranking_view;
pub use q2_vanilla::PmTypeT;
pub mod gtv;
pub mod kex_discovery;
pub mod kex_messages;
pub mod kex_server_data;
pub mod nq_channel;
pub mod nq_recording;
pub mod prfl;
pub mod q1_clientdata_reader;
pub mod q1_codec_meta;
pub mod q1_constants;
pub mod q1_decoder;
pub mod q1_demo;
pub mod q1_discovery;
pub mod q1_entity_reader;
pub mod q1_fx;
pub mod q1_message;
pub mod q1_move;
pub mod q1_nq15;
pub mod q1_nq15_writers;
pub mod q1_private;
pub mod q1_scalar_reader;
pub mod q1_scalars;
pub mod q1_server_info;
pub mod q1_signon;
pub mod q1_sound_decode;
pub mod q1_temp_entities;
pub mod q1_version_decode;
pub mod q1_wide_entity;
pub mod q1_wide_static;
pub mod q1_wire;
pub mod q2_adapters;
pub mod q2_client_control;
pub mod q2_connect;
pub mod q2_connectionless;
pub mod q2_message;
pub mod q2_rate_window;
pub mod q2_server_demo;
pub mod q2_wire;
pub mod q3_adapters;
pub mod q3_admission;
pub mod q3_client_message;
pub mod q3_configstrings;
pub mod q3_connectionless;
pub mod q3_discovery;
pub mod q3_equipment;
pub mod quakeworld_text;
pub mod qw_commands;
pub mod qw_constants;
pub mod qw_delta_window;
pub mod qw_entities_reader;
pub mod qw_entities_writer;
pub mod qw_indexes;
pub mod qw_nails;
pub mod qw_player;
pub mod qw_precache;
pub mod qw_recording;
pub mod qw_replay;
pub mod qw_rest;
pub mod qw_scalar_reader;
pub mod qw_scalars;
pub mod qw_server_data;
pub mod qw_server_info;
pub mod qw_signon_server;
pub mod qw_static_sound;
pub mod qw_writer;
pub use kex_messages::{KexLocprintT, KexPoiT, KexSoundT, COORD_SHORT_SCALE};
pub mod batch_move;
pub mod kex_frame;
pub mod kex_playerstate;
pub mod kex_playerstate_write;
pub mod kex_userinfo;
pub mod kex_wire;
pub mod q1_wide_clientdata;
pub mod q2_anorms;
pub mod q2_checksum;
pub mod q2_constants;
pub mod q2_discovery;
pub mod q2_temp_types;
pub mod q3_demo;
pub mod q3_huffman;
pub mod q3_message;
pub mod q3_netchan;
pub mod q3_pak_references;
pub mod q3_parse_entities;
pub mod q3_pure;
pub mod q3_recording;
pub mod q3_reliable;
pub mod q3_server_message;
pub mod q3_snapshot;
pub mod q3_snapshot_history;
pub mod q3_state;
pub mod q3_state_delta;
pub mod q3_tokenize;
pub mod q3_visibility;
pub mod qw_delta;
pub mod rank_codec;
pub mod rcon;
pub mod rcon_guard;
pub mod reliability;
pub mod scheduling;
pub mod session;
pub mod snapshot;
pub mod snapshot_delta;
pub mod socks;
pub mod solid;
pub mod transport;
pub mod unified_packet;
pub mod unified_resource;
pub mod zpacket;

pub use handshake::{decode_control, encode_control, NetQuakeControl, NETFLAG_CTL};
pub use packet::{decode, encode, UnifiedPacket, HEADER_BYTES, MAX_DATAGRAM};
pub use peer_table::{
    PeerTable, CHALLENGE_EXPIRY_SECS, INCOMPLETE_ASSEMBLY_EXPIRY_SECS, MAX_PEERS_PER_IP,
    SIGNON_DEADLINE_SECS,
};
pub use rcon::{password_matches, RconGuard};
pub use reliability::{StopAndWaitChannel, TogglePacket, ToggleReceive, ToggleReliableChannel};

pub use q2_q3::{
    q2_out_of_band, q2_protocol, q3_decode_text, q3_encode_text, Q2Protocol,
    Q2_MAX_STREAM_DOWNLOAD_BYTES, Q3_MAX_DOWNLOAD_BLOCK,
};

pub use move_cmd::{decode_q2_move, encode_q1_move, encode_q2_move, MoveCommand};
pub use snapshot::{
    decode_snapshot_entities, encode_snapshot_entities, validate_snapshot_entities, SnapshotEntity,
};

pub use delta::{
    decode_q1_entity, decode_q2_frame, encode_q1_entity, encode_q2_frame, Q1EntityDelta,
};

pub use snapshot_delta::{decode_delta, encode_chat, encode_delta, DeltaFields};

pub use history::{HistorySnapshot, HistoryStatus, SnapshotHistory, SNAPSHOT_BACKUP};

pub use q3_huffman::{
    compress_adaptive, create_message_huffman, decompress_adaptive, HuffmanTree, MessageHuffman,
};

pub use delta_full::{decode_delta_entity, encode_delta_entity, DeltaHit};

pub use chat_socket::ChatSocket;
pub use checksum::{quake_world_checksum, quake_world_map_checksum2};
pub use coord::{
    MessageReader, SizeBuf, PRFL_24BITCOORD, PRFL_FLOATANGLE, PRFL_FLOATCOORD, PRFL_INT32COORD,
    PRFL_SHORTANGLE,
};
pub use entity_codec::{
    read_baseline, read_sound_header, write_baseline, write_sound, write_static,
    write_static_sound, SND_ATTENUATION, SND_VOLUME, SVC_SOUND, SVC_SPAWNBASELINE, SVC_SPAWNSTATIC,
    SVC_SPAWNSTATICSOUND,
};
pub use entity_codec::{
    read_entity_bits, update_bits, write_entity_update, Baseline, EntityUpdate, U_ANGLE1, U_ANGLE2,
    U_ANGLE3, U_COLORMAP, U_EFFECTS, U_FRAME, U_LONGENTITY, U_MODEL, U_MOREBITS, U_NOLERP,
    U_ORIGIN1, U_ORIGIN2, U_ORIGIN3, U_SIGNAL, U_SKIN,
};
pub use entity_codec::{
    write_clientdata, Clientdata, SU_ARMOR, SU_IDEALPITCH, SU_INWATER, SU_ITEMS, SU_ONGROUND,
    SU_PUNCH1, SU_VELOCITY1, SU_VIEWHEIGHT, SU_WEAPON, SU_WEAPONFRAME, SVC_CLIENTDATA,
};
pub use q2_channel::{
    ChannelKind, ChannelRejection, ChannelSide, Q2Channel, Q2ChannelOptions, Q2ChannelProtocol,
    Q2ChannelProtocolKind, Q2ChannelReceive, SequenceRecording,
};
pub use q3_netchan::{
    peek_q3_client_qport, read_server_reliable_acknowledge, xor_client_message, xor_server_message,
    xor_server_message_for_client, ChannelDelivery, ChannelResult, ChannelRole, CollectDelivery,
    Diagnostics, Netchannel, QportPeerRouter, Rejection, FRAGMENT_SIZE, MAX_MESSAGE_LENGTH,
};
pub use q3_reliable::{
    ClientAddError, ClientReliableCommands, ReliableAcknowledgement, ReliableCommand,
    ReliableOverflowError, ServerCommandAppend, ServerReliableCommands, MAX_RELIABLE_COMMANDS,
};
pub use qw_delta::{
    read_angle16, read_delta_usercmd, write_angle16, write_delta_usercmd, QwUsercmd,
};
pub use qw_delta::{read_delta_entity, read_qw_baseline, write_qw_baseline};
pub use qw_delta::{
    read_delta_entity_header, write_delta_entity, write_packet_entities_end, write_remove_entity,
    QwEntityState, QwEntityWord, QW29_MAX_ENTITY_NUMBER,
};

pub use q2_temp_entities::{
    read_game_position, read_q2pro_int23, read_temp_entity, IntFieldName, Q2TempEntity,
    Q2TempField, VecFieldName, NUM_VERTEX_NORMALS,
};

pub use q3_message::{MessageReader as Q3MessageReader, MessageWriter as Q3MessageWriter};
pub use q3_state::{
    EntityState, PlayerSlots, PlayerSmallSlots, PlayerState, Product, Trajectory, ENTITYNUM_NONE,
};
pub use q3_state_delta::{
    read_delta_entity as q3_read_delta_entity, read_delta_player_state, state_delta_fields,
    write_delta_entity as q3_write_delta_entity, write_delta_player_state, DeltaDiagnostics,
    ENTITY_NUMBER_BITS, MAX_ENTITIES,
};

pub use q3_snapshot::{
    Q3ServerFrame, Q3ServerSnapshotHistory, Q3SnapshotEntities, Snapshot, SERVER_OPCODE_SNAPSHOT,
};

pub use q3_server_message::{
    decode_server_message, encode_server_message, write_server_message, Download, Gamestate,
    GamestateEntry, ServerMessage, ServerMessageContext, ServerMessageCursor, ServerMessageStep,
    ServerOperation, SnapshotHistoryEntry, SnapshotValidity, Terminal,
};

pub use q3_client_message::{
    begin_client_message, ClientHeader, ClientMessagePart, ClientMessageReader, ClientMovement,
    DecodedClientMessage, DecodedClientMovement, MovementKind, UnfilteredClientMovement,
};

pub use q3_snapshot_history::{
    EntryStatus, HistorySlot, RetainedEntry, SnapshotHistory as Q3SnapshotHistory,
    SNAPSHOT_BACKUP as Q3_SNAPSHOT_BACKUP,
};

pub use q3_visibility::{
    select_q3_snapshot_entities, Q3VisibilityWorld, VisibilityBindings, VisibilityEntity,
    VisibilityLink, VisibleEntities, FLAG_BROADCAST, FLAG_CLIENT_MASK, FLAG_NOT_SINGLE_CLIENT,
    FLAG_NO_CLIENT, FLAG_PORTAL, FLAG_SINGLE_CLIENT,
};

pub use q2_wire::{
    negotiated_r1q2_revision, q2_codec_support, q2_opcode, Q2CodecSupport, Q2PRO_NATIVE_REVISION,
};
pub use q3_connectionless::{
    decode_connectionless, encode_connect, encode_connectionless_text, ConnectionlessPacket,
    LineEnding, Receiver,
};
pub use q3_tokenize::{tokenize_command, CommandTokens};

pub mod q3_authorization_packet;

pub mod q3_client_clock;

pub mod q3_server_command;

pub mod q2repro_scalars;

pub mod q2_batch_move;

pub mod q3_server_authorization;

pub mod diagnostics;
pub mod q1_decoder_checkpoint;
pub mod q2_mvd;
pub mod q2_server_messages;
pub mod q3_client;
pub mod q3_server;
pub mod services_downloads;
pub mod services_online;
pub mod value_guards;
pub use ipx_host::{IpxPayloadProfile, IpxUdpTransport};
pub use q1_discovery::{create_net_quake_codec, create_quake_world_codec};
pub use q2_connectionless::{q2_discovery_wire, Q2DiscoveryWire, Q2RconHost};
pub use q2_message::PacketError;
pub use q2_mvd::KexLanOptions;
pub use q2_rerelease_codec::ClcBatchMoveError;
pub use q2_server_messages::{encode_q2_server_write_event, Q2ServerWriteEvent};
pub use qw_server_info::qw_wire_command;
pub use services_online::{AddonCatalogEntry, AddonCatalogProvider, ExternalServiceState};
pub mod demo_playback;
pub mod ipx_host;
pub mod kex_channel;
pub mod q1_host;
pub mod q2_client_messages;
pub mod q2_codec_dispatch;
pub mod q2_frame_codec;
pub mod q2_frames;
pub mod q2_host;
pub mod q2_prediction;
pub mod q2_pro_codec;
pub mod q2_r1_codec;
pub mod q2_rerelease_codec;
pub mod q3_browser_view;
pub mod q3_host;
pub mod recorded_source;
pub mod services_admin;
pub mod unified_snapshot_codec;
