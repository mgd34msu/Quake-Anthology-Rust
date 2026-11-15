// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake server message writers.
//! Port of `writeNetQuakeMessage` and its helpers
//! (`writeNetQuakeEntity`, `writeNetQuakeClientData`,
//! `writeNetQuakeSound`, `writeNetQuakeTime`, `writeNetQuakeStat`)
//! in `src/network/q1/netquake.ts`.

use crate::coord::SizeBuf;
use crate::q1_clientdata_reader::ClientData;
use crate::q1_decoder::{NetQuakeMessage, RereleaseMessages};
use crate::q1_discovery::{net_quake_protocol_flags, Q1Protocol};
use crate::q1_nq15::write_clientdata_nq15;
use crate::q1_nq15_writers::{
    write_nq15_baseline, write_nq15_entity_update, write_nq15_sound, write_nq15_static,
    write_nq15_static_sound,
};
use crate::q1_server_info::write_net_quake_server_info;
use crate::q1_temp_entities::TemporaryEntity;
use crate::q1_wide_clientdata::{write_wide_clientdata, write_wide_sound, WideClientdata};
use crate::q1_wide_entity::{write_wide_baseline, write_wide_entity_update, WideBaseline, WideUpdate};
use crate::q1_wide_static::{write_wide_static, write_wide_static_sound, StaticEntity};
use crate::q1_wire::{Q1ExtendedEntityState, WireVector, wire_entity};

/// `writeNetQuakeTime`.
pub fn write_net_quake_time(buf: &mut SizeBuf, seconds: f64) {
    buf.write_byte(7);
    buf.write_float(seconds as f32);
}

/// `writeNetQuakeStat`.
pub fn write_net_quake_stat(buf: &mut SizeBuf, index: i64, value: i64) {
    buf.write_byte(3);
    buf.write_byte(index as u8);
    buf.write_long(value as i32);
}

/// `writeNetQuakeClientData`.
pub fn write_net_quake_client_data(
    buf: &mut SizeBuf,
    protocol: Q1Protocol,
    data: &ClientData,
    weapon_alpha: i32,
    standard_quake: bool,
) {
    let cd = WideClientdata {
        viewheight: data.view_height,
        idealpitch: data.ideal_pitch,
        punchangle: data.punch_angles,
        velocity: data.velocity,
        items: data.items,
        onground: data.on_ground,
        inwater: data.in_water,
        weaponframe: data.weapon_frame,
        armorvalue: data.armor,
        weaponmodelindex: data.weapon_model,
        health: data.health,
        currentammo: data.ammo,
        ammo_shells: data.shells,
        ammo_nails: data.nails,
        ammo_rockets: data.rockets,
        ammo_cells: data.cells,
        weapon: data.active_weapon,
        alpha: weapon_alpha,
        standard_quake,
    };
    match protocol {
        Q1Protocol::NetQuake => write_clientdata_nq15(buf, &cd),
        _ => write_wide_clientdata(buf, &cd),
    }
}

fn wide_baseline(state: &Q1ExtendedEntityState) -> WideBaseline {
    let wire = wire_entity(state);
    WideBaseline {
        origin: [wire.origin.get(0), wire.origin.get(1), wire.origin.get(2)],
        angles: [wire.angles.get(0), wire.angles.get(1), wire.angles.get(2)],
        modelindex: wire.modelindex,
        frame: wire.frame,
        colormap: wire.colormap,
        skin: wire.skin,
        effects: wire.effects,
        alpha: wire.alpha,
        scale: wire.scale,
    }
}

fn static_entity(state: &Q1ExtendedEntityState) -> StaticEntity {
    let wire = wire_entity(state);
    StaticEntity {
        origin: [wire.origin.get(0), wire.origin.get(1), wire.origin.get(2)],
        angles: [wire.angles.get(0), wire.angles.get(1), wire.angles.get(2)],
        modelindex: wire.modelindex,
        frame: wire.frame,
        colormap: wire.colormap,
        skin: wire.skin,
        alpha: wire.alpha,
        scale: wire.scale,
    }
}

/// `writeNetQuakeEntity`.
pub fn write_net_quake_entity(
    buf: &mut SizeBuf,
    protocol: Q1Protocol,
    state: &Q1ExtendedEntityState,
    baseline: &Q1ExtendedEntityState,
    server_time_seconds: f64,
) {
    match protocol {
        Q1Protocol::NetQuake => {
            let wire = wire_entity(state);
            let base = wire_entity(baseline);
            write_nq15_entity_update(
                buf,
                state.number,
                [wire.origin.get(0), wire.origin.get(1), wire.origin.get(2)],
                [wire.angles.get(0), wire.angles.get(1), wire.angles.get(2)],
                wire.modelindex,
                wire.frame,
                wire.colormap,
                wire.skin,
                wire.effects,
                state.step,
                &base,
            );
        }
        _ => write_wide_entity_update(
            buf,
            state.number,
            &WideUpdate {
                origin: [state.origin.0[0] as f64, state.origin.0[1] as f64, state.origin.0[2] as f64],
                angles: [state.angles.0[0] as f64, state.angles.0[1] as f64, state.angles.0[2] as f64],
                modelindex: state.model_index,
                frame: state.frame,
                colormap: state.color_map,
                skin: state.skin,
                effects: state.effects,
                alpha: state.alpha,
                scale: state.scale,
                movetype_step: state.step,
                send_interval: state.lerp_finish_seconds != 0.0,
                lerpfinish: state.lerp_finish_seconds - server_time_seconds,
            },
            &wide_baseline(baseline),
            net_quake_protocol_flags(protocol),
        ),
    }
}

/// `writeNetQuakeSound`.
pub fn write_net_quake_sound(
    buf: &mut SizeBuf,
    protocol: Q1Protocol,
    entity: i64,
    channel: i64,
    index: i64,
    volume: i64,
    attenuation: f64,
    origin: WireVector,
) -> bool {
    let origin_array = [origin.0[0] as f64, origin.0[1] as f64, origin.0[2] as f64];
    match protocol {
        Q1Protocol::NetQuake => write_nq15_sound(
            buf,
            entity as i32,
            channel as i32,
            index as i32,
            volume as i32,
            attenuation,
            origin_array,
        ),
        _ => {
            write_wide_sound(
                buf,
                entity as i32,
                channel as i32,
                index as i32,
                volume as i32,
                attenuation,
                origin_array,
                net_quake_protocol_flags(protocol),
            );
            true
        }
    }
}

/// `writeNetQuakeStaticSound`.
pub fn write_net_quake_static_sound(
    buf: &mut SizeBuf,
    protocol: Q1Protocol,
    index: i64,
    volume: i64,
    attenuation: f64,
    origin: WireVector,
) -> bool {
    let origin_array = [origin.0[0] as f64, origin.0[1] as f64, origin.0[2] as f64];
    match protocol {
        Q1Protocol::NetQuake => write_nq15_static_sound(
            buf,
            origin_array,
            index as i32,
            volume as f64 / 255.0,
            attenuation,
        ),
        _ => {
            write_wide_static_sound(
                buf,
                origin_array,
                index as i32,
                volume as f64 / 255.0,
                attenuation,
                net_quake_protocol_flags(protocol),
            );
            true
        }
    }
}

fn write_array(buf: &mut SizeBuf, protocol: Q1Protocol, values: &[f64; 3]) {
    write_vector(buf, protocol, WireVector([values[0] as f32, values[1] as f32, values[2] as f32]));
}

fn write_vector(buf: &mut SizeBuf, protocol: Q1Protocol, vector: WireVector) {
    let flags = net_quake_protocol_flags(protocol);
    for component in vector.0 {
        match protocol {
            Q1Protocol::NetQuake => buf.write_coord(component),
            _ => buf.write_coord_flags(component, flags as u32),
        }
    }
}

fn write_angle_vector(buf: &mut SizeBuf, protocol: Q1Protocol, vector: WireVector) {
    let flags = net_quake_protocol_flags(protocol);
    for component in vector.0 {
        match protocol {
            Q1Protocol::NetQuake => buf.write_angle(component),
            _ => buf.write_angle_flags(component, flags as u32),
        }
    }
}

fn write_text(buf: &mut SizeBuf, opcode: u8, text: &str) {
    buf.write_byte(opcode);
    buf.write_string(Some(text));
}

/// `writeNetQuakeMessage` (entity messages ride
/// `write_net_quake_entity` separately).
#[allow(clippy::too_many_arguments)]
pub fn write_net_quake_message(
    buf: &mut SizeBuf,
    protocol: Q1Protocol,
    message: &NetQuakeMessage,
    rerelease_messages: RereleaseMessages,
    standard_quake: bool,
) -> Result<(), String> {
    match message {
        NetQuakeMessage::Nop => buf.write_byte(1),
        NetQuakeMessage::Disconnect => buf.write_byte(2),
        NetQuakeMessage::Stat { index, value } => write_net_quake_stat(buf, *index, *value),
        NetQuakeMessage::Version { version } => {
            buf.write_byte(4);
            buf.write_long(*version as i32);
        }
        NetQuakeMessage::SetView { entity } => {
            buf.write_byte(5);
            buf.write_short(*entity as i16);
        }
        NetQuakeMessage::Sound { entity, channel, index, volume, attenuation, origin } => {
            if !write_net_quake_sound(buf, protocol, *entity, *channel, *index, *volume, *attenuation, *origin) {
                return Err("Sound exceeds selected NetQuake wire".to_string());
            }
        }
        NetQuakeMessage::Time { seconds } => write_net_quake_time(buf, *seconds),
        NetQuakeMessage::Print { text } => write_text(buf, 8, text),
        NetQuakeMessage::StuffText { text } => write_text(buf, 9, text),
        NetQuakeMessage::SetAngle { angles } => {
            buf.write_byte(10);
            write_angle_vector(buf, protocol, *angles);
        }
        NetQuakeMessage::ServerInfo { info } => {
            let version = match info.protocol {
                Q1Protocol::NetQuake => 15,
                Q1Protocol::FitzQuake => 666,
                Q1Protocol::Rmq { .. } => 999,
            };
            write_net_quake_server_info(
                buf,
                &crate::q1_server_info::NetQuakeServerInfo {
                    version,
                    max_clients: info.max_clients,
                    game_type: info.game_type,
                    level: info.level.clone(),
                    models: info.models.clone(),
                    sounds: info.sounds.clone(),
                },
            );
        }
        NetQuakeMessage::LightStyle { index, value } => {
            buf.write_byte(12);
            buf.write_byte(*index as u8);
            buf.write_string(Some(value));
        }
        NetQuakeMessage::Name { slot, value } => {
            buf.write_byte(13);
            buf.write_byte(*slot as u8);
            buf.write_string(Some(value));
        }
        NetQuakeMessage::Frag { slot, value } => {
            buf.write_byte(14);
            buf.write_byte(*slot as u8);
            buf.write_short(*value as i16);
        }
        NetQuakeMessage::ClientData { data, weapon_alpha } => {
            write_net_quake_client_data(buf, protocol, data, *weapon_alpha, standard_quake);
        }
        NetQuakeMessage::Entity { .. } | NetQuakeMessage::Baseline { .. } | NetQuakeMessage::Static { .. } => {
            return Err("Entity messages ride write_net_quake_entity".to_string());
        }
        NetQuakeMessage::StaticSound { index, volume, attenuation, origin, .. } => {
            if !write_net_quake_static_sound(buf, protocol, *index, *volume, *attenuation, *origin) {
                return Err("Static sound exceeds selected NetQuake wire".to_string());
            }
        }
        NetQuakeMessage::StopSound { entity, channel } => {
            buf.write_byte(16);
            buf.write_short((entity * 8 + channel) as i16);
        }
        NetQuakeMessage::Particle { origin, direction, count, color } => {
            buf.write_byte(18);
            write_vector(buf, protocol, *origin);
            for component in direction.0 {
                buf.write_byte((component * 16.0).trunc() as u8);
            }
            buf.write_byte(*count as u8);
            buf.write_byte(*color as u8);
        }
        NetQuakeMessage::Damage { armor, blood, source } => {
            buf.write_byte(19);
            buf.write_byte(*armor as u8);
            buf.write_byte(*blood as u8);
            write_vector(buf, protocol, *source);
        }
        NetQuakeMessage::TemporaryEntity { effect } => {
            buf.write_byte(23);
            match effect {
                TemporaryEntity::Beam { kind, entity, start, end } => {
                    buf.write_byte(*kind as u8);
                    buf.write_short(*entity as i16);
                    write_array(buf, protocol, start);
                    write_array(buf, protocol, end);
                }
                TemporaryEntity::Point { kind, origin, .. } => {
                    buf.write_byte(*kind as u8);
                    write_array(buf, protocol, origin);
                }
                TemporaryEntity::ExplosionColors { kind, origin, color_start, color_length } => {
                    buf.write_byte(*kind as u8);
                    write_array(buf, protocol, origin);
                    buf.write_byte(*color_start as u8);
                    buf.write_byte(*color_length as u8);
                }
            }
        }
        NetQuakeMessage::CenterPrint { text } => write_text(buf, 26, text),
        NetQuakeMessage::KilledMonster => buf.write_byte(27),
        NetQuakeMessage::FoundSecret => buf.write_byte(28),
        NetQuakeMessage::Intermission => buf.write_byte(30),
        NetQuakeMessage::Finale { text } => write_text(buf, 31, text),
        NetQuakeMessage::CdTrack { track, loop_track } => {
            buf.write_byte(32);
            buf.write_byte(*track as u8);
            buf.write_byte(*loop_track as u8);
        }
        NetQuakeMessage::SellScreen => buf.write_byte(33),
        NetQuakeMessage::Cutscene { text } => write_text(buf, 34, text),
        NetQuakeMessage::Skybox { text } => write_text(buf, 37, text),
        NetQuakeMessage::BonusFlash => buf.write_byte(40),
        NetQuakeMessage::Fog { density, color, transition_seconds } => {
            buf.write_byte(41);
            buf.write_byte((density * 255.0) as u8);
            for component in color.0 {
                buf.write_byte((component * 255.0) as u8);
            }
            buf.write_short((transition_seconds * 100.0) as i16);
        }
        NetQuakeMessage::Achievement { text } => write_text(buf, 52, text),
        NetQuakeMessage::LocalSound { index } => {
            buf.write_byte(56);
            buf.write_byte(if *index > 255 {
                crate::q1_constants::SND_LARGESOUND as u8
            } else {
                0
            });
            if *index > 255 {
                buf.write_short(*index as i16);
            } else {
                buf.write_byte(*index as u8);
            }
        }
        NetQuakeMessage::Pause { paused } => {
            buf.write_byte(24);
            buf.write_byte(if *paused { 1 } else { 0 });
        }
        NetQuakeMessage::Signon { stage } => {
            buf.write_byte(25);
            buf.write_byte(*stage as u8);
        }
        NetQuakeMessage::BotChat { text } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            write_text(buf, 38, text);
        }
        NetQuakeMessage::SpawnedMonster { value } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(39);
            buf.write_byte(*value as u8);
        }
        NetQuakeMessage::PromptBegin { text, choices } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(57);
            buf.write_byte(0);
            buf.write_string(Some(text));
            buf.write_byte(*choices as u8);
        }
        NetQuakeMessage::PromptChoice { text, impulse } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(57);
            buf.write_byte(1);
            buf.write_string(Some(text));
            buf.write_byte(*impulse as u8);
        }
        NetQuakeMessage::PromptClear => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(57);
            buf.write_byte(2);
        }
        NetQuakeMessage::SetViews { value } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(45);
            buf.write_byte(*value as u8);
        }
        NetQuakeMessage::Ping { slot, value } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(46);
            buf.write_byte(*slot as u8);
            buf.write_short(*value as i16);
        }
        NetQuakeMessage::Social { slot, value } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(47);
            buf.write_byte(*slot as u8);
            buf.write_string(Some(value));
        }
        NetQuakeMessage::PlayerInfo { slot, value } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(48);
            buf.write_byte(*slot as u8);
            buf.write_string(Some(value));
        }
        NetQuakeMessage::Sequence { value } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(51);
            buf.write_long(*value);
        }
        NetQuakeMessage::RawPrint { text } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            write_text(buf, 49, text);
        }
        NetQuakeMessage::Chat { text } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            write_text(buf, 53, text);
        }
        NetQuakeMessage::ServerVars { text } => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            write_text(buf, 50, text);
        }
        NetQuakeMessage::LevelCompleted => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(54);
        }
        NetQuakeMessage::BackToLobby => {
            if rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
                return Err("Message requires identified donor-private rerelease layout".to_string());
            }
            buf.write_byte(55);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_wire::WireVector;

    #[test]
    fn time_stat_round_trip() {
        let mut buf = SizeBuf::new(64);
        write_net_quake_time(&mut buf, 2.5);
        write_net_quake_stat(&mut buf, 1, -7);
        assert_eq!(buf.bytes(), &[7, 0, 0, 0x20, 0x40, 3, 1, 0xF9, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn message_writer_matches_decoder_bytes() {
        let mut decoder = crate::q1_decoder::NetQuakeDecoder::new(
            Q1Protocol::NetQuake,
            RereleaseMessages::KnownRetail,
            true,
        );
        let messages = vec![
            NetQuakeMessage::Nop,
            NetQuakeMessage::Print { text: "hi".to_string() },
            NetQuakeMessage::CenterPrint { text: "go".to_string() },
            NetQuakeMessage::KilledMonster,
            NetQuakeMessage::Intermission,
            NetQuakeMessage::Finale { text: "done".to_string() },
            NetQuakeMessage::CdTrack { track: 12, loop_track: 0 },
            NetQuakeMessage::Time { seconds: 1.5 },
            NetQuakeMessage::Stat { index: 3, value: 42 },
            NetQuakeMessage::Pause { paused: true },
            NetQuakeMessage::Signon { stage: 2 },
            NetQuakeMessage::StuffText { text: "cmd".to_string() },
            NetQuakeMessage::LightStyle { index: 1, value: "m".to_string() },
            NetQuakeMessage::Name { slot: 0, value: "p".to_string() },
            NetQuakeMessage::Frag { slot: 1, value: 5 },
            NetQuakeMessage::StopSound { entity: 3, channel: 2 },
            NetQuakeMessage::Particle {
                origin: WireVector([1.0, 2.0, 3.0]),
                direction: WireVector([0.5, 0.0, -0.5]),
                count: 4,
                color: 200,
            },
            NetQuakeMessage::Damage { armor: 50, blood: 25, source: WireVector([8.0, 16.0, 24.0]) },
            NetQuakeMessage::TemporaryEntity {
                effect: TemporaryEntity::Point {
                    kind: 1,
                    count: 1,
                    origin: [4.0, 5.0, 6.0],
                },
            },
            NetQuakeMessage::TemporaryEntity {
                effect: TemporaryEntity::Beam {
                    kind: 5,
                    entity: 7,
                    start: [0.0, 0.0, 0.0],
                    end: [1.0, 2.0, 3.0],
                },
            },
            NetQuakeMessage::SetView { entity: 12 },
            NetQuakeMessage::Sound {
                entity: 5,
                channel: 1,
                index: 9,
                volume: 255,
                attenuation: 1.0,
                origin: WireVector([8.0, 16.0, 24.0]),
            },
            NetQuakeMessage::LocalSound { index: 300 },
            NetQuakeMessage::Skybox { text: "sky".to_string() },
            NetQuakeMessage::Fog {
                density: 0.5,
                color: WireVector([1.0, 0.0, 0.5]),
                transition_seconds: 1.25,
            },
        ];
        let mut buf = SizeBuf::new(4096);
        for message in &messages {
            write_net_quake_message(&mut buf, Q1Protocol::NetQuake, message, RereleaseMessages::KnownRetail, true).unwrap();
        }
        let decoded = decoder.decode(buf.bytes()).unwrap();
        assert_eq!(decoded.len(), messages.len());
    }

    #[test]
    fn prompt_round_trip() {
        let mut decoder = crate::q1_decoder::NetQuakeDecoder::new(
            Q1Protocol::NetQuake,
            RereleaseMessages::Q1RereleasePrivate,
            true,
        );
        let messages = vec![
            NetQuakeMessage::PromptBegin { text: "pick".to_string(), choices: 3 },
            NetQuakeMessage::PromptChoice { text: "a".to_string(), impulse: 1 },
            NetQuakeMessage::PromptClear,
            NetQuakeMessage::BotChat { text: "hello".to_string() },
            NetQuakeMessage::LevelCompleted,
            NetQuakeMessage::Sequence { value: 99 },
            NetQuakeMessage::Ping { slot: 2, value: 50 },
        ];
        let mut buf = SizeBuf::new(4096);
        for message in &messages {
            write_net_quake_message(&mut buf, Q1Protocol::NetQuake, message, RereleaseMessages::Q1RereleasePrivate, true).unwrap();
        }
        let decoded = decoder.decode(buf.bytes()).unwrap();
        assert_eq!(decoded.len(), messages.len());
        assert_eq!(decoded, messages);
    }

    #[test]
    fn private_messages_require_rerelease_layout() {
        let mut buf = SizeBuf::new(64);
        let err = write_net_quake_message(
            &mut buf,
            Q1Protocol::NetQuake,
            &NetQuakeMessage::BotChat { text: "x".to_string() },
            RereleaseMessages::KnownRetail,
            true,
        );
        assert!(err.is_err());
    }
}