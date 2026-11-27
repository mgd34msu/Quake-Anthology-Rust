// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake packet decoder.
//! Port of `NetQuakeDecoder` from `src/network/q1/netquake.ts`.
//! Individual readers live in their own modules; this is the decode
//! loop (opcodes, baselines, private ops) over them.

use std::collections::HashMap;

use crate::coord::MessageReader;
use crate::prfl::{read_angle_flags, read_coord_flags};
use crate::q1_clientdata_reader::ClientData;
use crate::q1_discovery::{net_quake_profile, net_quake_protocol_flags, Q1Protocol};
use crate::q1_nq15::{read_baseline_nq15, read_sound_header_nq15};
use crate::q1_temp_entities::{read_temporary_entity_flags, TemporaryEntity};
use crate::q1_wide_clientdata::{
    read_baseline, read_clientdata_bits, read_clientdata_tail, read_entity_update_tail,
    read_sound_header,
};
use crate::q1_wire::{entity_state, EntityState, Q1ExtendedEntityState, WireVector};

/// Rerelease private-message handling (`RereleaseMessages`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RereleaseMessages {
    KnownRetail,
    Q1RereleasePrivate,
}

/// Server info.
#[derive(Clone, Debug, PartialEq)]
pub struct NetQuakeServerInfo {
    pub protocol: Q1Protocol,
    pub max_clients: i32,
    pub game_type: i32,
    pub level: String,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

/// Private (re-release) packet kinds.
#[derive(Clone, Debug, PartialEq)]
pub enum NetQuakePrivateMessage {
    BotChat { text: String },
    SpawnedMonster { value: i32 },
    SetViews { value: i32 },
    Sequence { value: i32 },
    PromptBegin { text: String, choices: i32 },
    PromptChoice { text: String, impulse: i32 },
    PromptClear,
}

/// NetQuake message.
#[derive(Clone, Debug, PartialEq)]
pub enum NetQuakeMessage {
    Nop,
    Disconnect,
    KilledMonster,
    FoundSecret,
    Intermission,
    SellScreen,
    BonusFlash,
    LevelCompleted,
    BackToLobby,
    Print {
        text: String,
    },
    CenterPrint {
        text: String,
    },
    StuffText {
        text: String,
    },
    Finale {
        text: String,
    },
    Cutscene {
        text: String,
    },
    Skybox {
        text: String,
    },
    Achievement {
        text: String,
    },
    BotChat {
        text: String,
    },
    RawPrint {
        text: String,
    },
    Chat {
        text: String,
    },
    ServerVars {
        text: String,
    },
    Time {
        seconds: f64,
    },
    Version {
        version: i64,
    },
    Stat {
        index: i64,
        value: i64,
    },
    SetView {
        entity: i64,
    },
    SetAngle {
        angles: WireVector,
    },
    ServerInfo {
        info: NetQuakeServerInfo,
    },
    LightStyle {
        index: i64,
        value: String,
    },
    Name {
        slot: i64,
        value: String,
    },
    Frag {
        slot: i64,
        value: i64,
    },
    UpdateColors {
        slot: i64,
        value: i64,
    },
    ClientData {
        data: ClientData,
        weapon_alpha: i32,
    },
    Entity {
        state: Q1ExtendedEntityState,
    },
    Baseline {
        state: Q1ExtendedEntityState,
    },
    Static {
        state: Q1ExtendedEntityState,
    },
    Sound {
        entity: i64,
        channel: i64,
        index: i64,
        volume: i64,
        attenuation: f64,
        origin: WireVector,
    },
    StaticSound {
        entity: i64,
        channel: i64,
        index: i64,
        volume: i64,
        attenuation: f64,
        origin: WireVector,
    },
    StopSound {
        entity: i64,
        channel: i64,
    },
    LocalSound {
        index: i64,
    },
    Damage {
        armor: i64,
        blood: i64,
        source: WireVector,
    },
    Particle {
        origin: WireVector,
        direction: WireVector,
        count: i64,
        color: i64,
    },
    TemporaryEntity {
        effect: TemporaryEntity,
    },
    Pause {
        paused: bool,
    },
    Signon {
        stage: i64,
    },
    CdTrack {
        track: i64,
        loop_track: i64,
    },
    Fog {
        density: f64,
        color: WireVector,
        transition_seconds: f64,
    },
    SpawnedMonster {
        value: i64,
    },
    SetViews {
        value: i32,
    },
    Ping {
        slot: i64,
        value: i64,
    },
    Social {
        slot: i64,
        value: String,
    },
    PlayerInfo {
        slot: i64,
        value: String,
    },
    Sequence {
        value: i32,
    },
    PromptBegin {
        text: String,
        choices: i64,
    },
    PromptChoice {
        text: String,
        impulse: i64,
    },
    PromptClear,
}

/// NetQuake packet decoder (`NetQuakeDecoder`).
pub struct NetQuakeDecoder {
    pub protocol: Q1Protocol,
    flags: i32,
    rerelease_messages: RereleaseMessages,
    standard_quake: bool,
    pub time_seconds: f64,
    baselines: HashMap<i32, EntityState>,
}

impl NetQuakeDecoder {
    pub fn new(
        protocol: Q1Protocol,
        rerelease_messages: RereleaseMessages,
        standard_quake: bool,
    ) -> Self {
        let flags = net_quake_protocol_flags(protocol);
        Self {
            protocol,
            flags,
            rerelease_messages,
            standard_quake,
            time_seconds: 0.0,
            baselines: HashMap::new(),
        }
    }

    pub fn is_wide(&self) -> bool {
        !matches!(self.protocol, Q1Protocol::NetQuake)
    }

    fn coord(&self, reader: &mut MessageReader<'_>) -> f64 {
        if self.is_wide() {
            read_coord_flags(reader, self.flags)
        } else {
            reader.coord() as f64
        }
    }

    fn angle(&self, reader: &mut MessageReader<'_>) -> f64 {
        if self.is_wide() {
            read_angle_flags(reader, self.flags)
        } else {
            reader.angle() as f64
        }
    }

    fn vec(&self, reader: &mut MessageReader<'_>) -> WireVector {
        WireVector([
            self.coord(reader) as f32,
            self.coord(reader) as f32,
            self.coord(reader) as f32,
        ])
    }

    fn vec_angle(&self, reader: &mut MessageReader<'_>) -> WireVector {
        WireVector([
            self.angle(reader) as f32,
            self.angle(reader) as f32,
            self.angle(reader) as f32,
        ])
    }

    fn read_list(&self, reader: &mut MessageReader<'_>) -> Result<Vec<String>, String> {
        let max = if self.is_wide() { 65536 } else { 256 };
        let mut entries = Vec::new();
        loop {
            let text = reader.string(4096);
            reader.finish()?;
            if text.is_empty() {
                return Ok(entries);
            }
            if entries.len() >= max - 1 {
                return Err("Precache overflow".to_string());
            }
            entries.push(text);
        }
    }

    fn read_private(
        &self,
        reader: &mut MessageReader<'_>,
        op: i64,
    ) -> Result<NetQuakeMessage, String> {
        if self.rerelease_messages != RereleaseMessages::Q1RereleasePrivate {
            return Err(format!("Unknown or unverified retail service {op}"));
        }
        Ok(match op {
            38 => NetQuakeMessage::BotChat {
                text: reader.string(4096),
            },
            39 => NetQuakeMessage::SpawnedMonster {
                value: reader.byte() as i64,
            },
            45 => NetQuakeMessage::SetViews {
                value: reader.byte() as i32,
            },
            46 => NetQuakeMessage::Ping {
                slot: reader.byte() as i64,
                value: reader.short() as i64,
            },
            47 => NetQuakeMessage::Social {
                slot: reader.byte() as i64,
                value: reader.string(4096),
            },
            48 => NetQuakeMessage::PlayerInfo {
                slot: reader.byte() as i64,
                value: reader.string(4096),
            },
            49 => NetQuakeMessage::RawPrint {
                text: reader.string(4096),
            },
            50 => NetQuakeMessage::ServerVars {
                text: reader.string(4096),
            },
            51 => NetQuakeMessage::Sequence {
                value: reader.long(),
            },
            53 => NetQuakeMessage::Chat {
                text: reader.string(4096),
            },
            54 => NetQuakeMessage::LevelCompleted,
            55 => NetQuakeMessage::BackToLobby,
            57 => {
                let sub = reader.byte();
                match sub {
                    0 => NetQuakeMessage::PromptBegin {
                        text: reader.string(4096),
                        choices: reader.byte() as i64,
                    },
                    1 => NetQuakeMessage::PromptChoice {
                        text: reader.string(4096),
                        impulse: reader.byte() as i64,
                    },
                    2 => NetQuakeMessage::PromptClear,
                    _ => return Err(format!("Unknown private prompt {sub}")),
                }
            }
            _ => return Err(format!("Unknown or unverified retail service {op}")),
        })
    }

    /// Decode a packet buffer into messages.
    pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<NetQuakeMessage>, String> {
        let mut reader = MessageReader::new(bytes);
        let mut messages = Vec::new();
        loop {
            let op = reader.byte() as i64;
            if op <= 0 || reader.badread {
                break;
            }
            let message = if op & 128 != 0 {
                NetQuakeMessage::Entity {
                    state: self.read_entity(&mut reader, op & 127)?,
                }
            } else {
                match op {
                    1 => NetQuakeMessage::Nop,
                    2 => NetQuakeMessage::Disconnect,
                    3 => {
                        let index = reader.byte() as i64;
                        let value = reader.long() as i64;
                        NetQuakeMessage::Stat { index, value }
                    }
                    4 => {
                        let version = reader.long() as i64;
                        self.protocol = net_quake_profile(version as i32, self.flags)?;
                        NetQuakeMessage::Version { version }
                    }
                    5 => NetQuakeMessage::SetView {
                        entity: reader.short() as u32 as i64 & 65535,
                    },
                    6 => {
                        let mask = reader.byte() as i32;
                        let volume = if mask & crate::q1_constants::SND_VOLUME != 0 {
                            reader.byte() as i64
                        } else {
                            255
                        };
                        let attenuation = if mask & crate::q1_constants::SND_ATTENUATION != 0 {
                            reader.byte() as f64 / 64.0
                        } else {
                            1.0
                        };
                        let (entity, channel, index) = if self.is_wide() {
                            let header = read_sound_header(&mut reader, mask);
                            (
                                header.ent as i64,
                                header.channel as i64,
                                header.sound_num as i64,
                            )
                        } else {
                            let header = read_sound_header_nq15(&mut reader);
                            (header.0 as i64, header.1 as i64, header.2 as i64)
                        };
                        let origin = self.vec(&mut reader);
                        NetQuakeMessage::Sound {
                            entity,
                            channel,
                            index,
                            volume,
                            attenuation,
                            origin,
                        }
                    }
                    7 => {
                        self.time_seconds = reader.float() as f64;
                        NetQuakeMessage::Time {
                            seconds: self.time_seconds,
                        }
                    }
                    8 => NetQuakeMessage::Print {
                        text: reader.string(4096),
                    },
                    9 => NetQuakeMessage::StuffText {
                        text: reader.string(4096),
                    },
                    10 => NetQuakeMessage::SetAngle {
                        angles: self.vec_angle(&mut reader),
                    },
                    11 => {
                        let version = reader.long() as i64;
                        let protocol = net_quake_profile(
                            version as i32,
                            if version == 999 { reader.long() } else { 0 },
                        )?;
                        self.protocol = protocol;
                        self.flags = net_quake_protocol_flags(protocol);
                        self.baselines.clear();
                        let max_clients = reader.byte() as i32;
                        let game_type = reader.byte() as i32;
                        let level = reader.string(4096);
                        let models = self.read_list(&mut reader)?;
                        let sounds = self.read_list(&mut reader)?;
                        NetQuakeMessage::ServerInfo {
                            info: NetQuakeServerInfo {
                                protocol,
                                max_clients,
                                game_type,
                                level,
                                models,
                                sounds,
                            },
                        }
                    }
                    12 => NetQuakeMessage::LightStyle {
                        index: reader.byte() as i64,
                        value: reader.string(4096),
                    },
                    13 => NetQuakeMessage::Name {
                        slot: reader.byte() as i64,
                        value: reader.string(4096),
                    },
                    14 => NetQuakeMessage::Frag {
                        slot: reader.byte() as i64,
                        value: reader.short() as i64,
                    },
                    15 => self.read_client_data(&mut reader)?,
                    16 => {
                        let channel = reader.short() as u32 as i64 & 65535;
                        NetQuakeMessage::StopSound {
                            entity: channel >> 3,
                            channel: channel & 7,
                        }
                    }
                    17 => {
                        let slot = reader.byte() as i64;
                        let value = reader.byte() as i64;
                        NetQuakeMessage::UpdateColors { slot, value }
                    }
                    18 => {
                        let origin = self.vec(&mut reader);
                        let direction = WireVector([
                            (reader.char() as f64 / 16.0) as f32,
                            (reader.char() as f64 / 16.0) as f32,
                            (reader.char() as f64 / 16.0) as f32,
                        ]);
                        let count = reader.byte() as i64;
                        let color = reader.byte() as i64;
                        NetQuakeMessage::Particle {
                            origin,
                            direction,
                            count,
                            color,
                        }
                    }
                    19 => {
                        let armor = reader.byte() as i64;
                        let blood = reader.byte() as i64;
                        let source = self.vec(&mut reader);
                        NetQuakeMessage::Damage {
                            armor,
                            blood,
                            source,
                        }
                    }
                    20 | 22 | 42 | 43 => {
                        let baseline = op == 22 || op == 42;
                        let number = if baseline {
                            reader.short() as u32 as i64 & 65535
                        } else {
                            0
                        };
                        let state = self.read_baseline(&mut reader, if op >= 42 { 2 } else { 1 });
                        if baseline {
                            self.baselines.insert(number as i32, state.clone());
                        }
                        let extended = entity_state(number as i32, &state);
                        if baseline {
                            NetQuakeMessage::Baseline { state: extended }
                        } else {
                            NetQuakeMessage::Static { state: extended }
                        }
                    }
                    23 => NetQuakeMessage::TemporaryEntity {
                        effect: read_temporary_entity_flags(&mut reader, false, self.flags)?,
                    },
                    24 => NetQuakeMessage::Pause {
                        paused: reader.byte() != 0,
                    },
                    25 => NetQuakeMessage::Signon {
                        stage: reader.byte() as i64,
                    },
                    26 => NetQuakeMessage::CenterPrint {
                        text: reader.string(4096),
                    },
                    27 => NetQuakeMessage::KilledMonster,
                    28 => NetQuakeMessage::FoundSecret,
                    29 | 44 => {
                        let origin = self.vec(&mut reader);
                        let index = if op == 44 {
                            (reader.short() as u16) as i64
                        } else {
                            reader.byte() as i64
                        };
                        let volume = reader.byte() as i64;
                        let attenuation = reader.byte() as f64 / 64.0;
                        NetQuakeMessage::StaticSound {
                            entity: 0,
                            channel: 0,
                            index,
                            volume,
                            attenuation,
                            origin,
                        }
                    }
                    30 => NetQuakeMessage::Intermission,
                    31 => NetQuakeMessage::Finale {
                        text: reader.string(4096),
                    },
                    32 => {
                        let track = reader.byte() as i64;
                        let loop_track = reader.byte() as i64;
                        NetQuakeMessage::CdTrack { track, loop_track }
                    }
                    33 => NetQuakeMessage::SellScreen,
                    34 => NetQuakeMessage::Cutscene {
                        text: reader.string(4096),
                    },
                    37 => NetQuakeMessage::Skybox {
                        text: reader.string(4096),
                    },
                    40 => NetQuakeMessage::BonusFlash,
                    41 => {
                        let density = reader.byte() as f64 / 255.0;
                        let color = WireVector([
                            (reader.byte() as f64 / 255.0) as f32,
                            (reader.byte() as f64 / 255.0) as f32,
                            (reader.byte() as f64 / 255.0) as f32,
                        ]);
                        let transition_seconds = reader.short() as f64 / 100.0;
                        NetQuakeMessage::Fog {
                            density,
                            color,
                            transition_seconds,
                        }
                    }
                    52 => NetQuakeMessage::Achievement {
                        text: reader.string(4096),
                    },
                    56 => {
                        let mask = reader.byte() as i32;
                        let index = if mask & crate::q1_constants::SND_LARGESOUND != 0 {
                            reader.short() as u32 as i64 & 65535
                        } else {
                            reader.byte() as i64
                        };
                        NetQuakeMessage::LocalSound { index }
                    }
                    _ => self.read_private(&mut reader, op)?,
                }
            };
            reader.finish()?;
            messages.push(message);
        }
        Ok(messages)
    }

    fn read_baseline(&self, reader: &mut MessageReader<'_>, version: i32) -> EntityState {
        if self.is_wide() {
            let read = read_baseline(reader, version, self.flags);
            EntityState {
                modelindex: read.modelindex,
                frame: read.frame,
                colormap: read.colormap,
                skin: read.skin,
                alpha: read.alpha,
                scale: read.scale as f64 / crate::q1_constants::ENTSCALE_DEFAULT,
                origin: WireVector([
                    read.origin[0] as f32,
                    read.origin[1] as f32,
                    read.origin[2] as f32,
                ]),
                angles: WireVector([
                    read.angles[0] as f32,
                    read.angles[1] as f32,
                    read.angles[2] as f32,
                ]),
                ..Default::default()
            }
        } else {
            read_baseline_nq15(reader)
        }
    }

    fn read_entity(
        &self,
        reader: &mut MessageReader<'_>,
        initial: i64,
    ) -> Result<Q1ExtendedEntityState, String> {
        let mut bits = initial;
        if bits & crate::q1_constants::U_MOREBITS as i64 != 0 {
            bits |= (reader.byte() as i64) << 8;
        }
        if self.is_wide() {
            if bits & crate::q1_constants::U_EXTEND1 as i64 != 0 {
                bits |= (reader.byte() as i64) << 16;
            }
            if bits & crate::q1_constants::U_EXTEND2 as i64 != 0 {
                bits |= (reader.byte() as i64) << 24;
            }
        }
        let number = if bits & crate::q1_constants::U_LONGENTITY as i64 != 0 {
            reader.short() as u32 as i32 & 65535
        } else {
            reader.byte() as i32
        };
        let mut state = self.baselines.get(&number).cloned().unwrap_or_default();
        if bits & crate::q1_constants::U_MODEL as i64 != 0 {
            state.modelindex = reader.byte() as i32;
        }
        if bits & crate::q1_constants::U_FRAME as i64 != 0 {
            state.frame = reader.byte() as i32;
        }
        if bits & crate::q1_constants::U_COLORMAP as i64 != 0 {
            state.colormap = reader.byte() as i32;
        }
        if bits & crate::q1_constants::U_SKIN as i64 != 0 {
            state.skin = reader.byte() as i32;
        }
        if bits & crate::q1_constants::U_EFFECTS as i64 != 0 {
            state.effects = reader.byte() as i32;
        }
        let angle_bits = [
            crate::q1_constants::U_ANGLE1 as i64,
            crate::q1_constants::U_ANGLE2 as i64,
            crate::q1_constants::U_ANGLE3 as i64,
        ];
        for (axis, &angle_bit) in angle_bits.iter().enumerate() {
            if bits & (crate::q1_constants::U_ORIGIN1 as i64) << axis != 0 {
                let value = self.coord(reader);
                state.origin.0[axis] = value as f32;
            }
            if bits & angle_bit != 0 {
                let value = self.angle(reader);
                state.angles.0[axis] = value as f32;
            }
        }
        let tail = read_entity_update_tail(reader, bits);
        if tail.has_alpha {
            state.alpha = tail.alpha;
        }
        if tail.has_scale {
            state.scale = tail.scale as f64 / crate::q1_constants::ENTSCALE_DEFAULT;
        }
        if tail.has_frame2 {
            state.frame |= tail.frame_high << 8;
        }
        if tail.has_model2 {
            state.modelindex |= tail.model_high << 8;
        }
        let mut extended = entity_state(number, &state);
        extended.step = bits & crate::q1_constants::U_STEP as i64 != 0;
        extended.lerp_finish_seconds = if tail.has_lerpfinish {
            self.time_seconds + tail.lerpfinish
        } else {
            0.0
        };
        Ok(extended)
    }

    fn read_client_data(&self, reader: &mut MessageReader<'_>) -> Result<NetQuakeMessage, String> {
        let bits = if self.is_wide() {
            read_clientdata_bits(reader)
        } else {
            reader.short() as u32 as i64 & 0xffff
        };
        let view_height = if bits & crate::q1_constants::SU_VIEWHEIGHT as i64 != 0 {
            reader.char() as i64
        } else {
            22
        };
        let ideal_pitch = if bits & crate::q1_constants::SU_IDEALPITCH as i64 != 0 {
            reader.char() as i64
        } else {
            0
        };
        let mut punch = [0i64; 3];
        let mut velocity = [0i64; 3];
        for axis in 0..3 {
            punch[axis] = if bits & (crate::q1_constants::SU_PUNCH1 as i64) << axis != 0 {
                reader.char() as i64
            } else {
                0
            };
            velocity[axis] = if bits & (crate::q1_constants::SU_VELOCITY1 as i64) << axis != 0 {
                reader.char() as i64 * 16
            } else {
                0
            };
        }
        let items = reader.long() as i64;
        let weapon_frame = if bits & crate::q1_constants::SU_WEAPONFRAME as i64 != 0 {
            reader.byte() as i64
        } else {
            0
        };
        let armor = if bits & crate::q1_constants::SU_ARMOR as i64 != 0 {
            reader.byte() as i64
        } else {
            0
        };
        let weapon_model = if bits & crate::q1_constants::SU_WEAPON as i64 != 0 {
            reader.byte() as i64
        } else {
            0
        };
        let health = reader.short() as i64;
        let ammo = reader.byte() as i64;
        let shells = reader.byte() as i64;
        let nails = reader.byte() as i64;
        let rockets = reader.byte() as i64;
        let cells = reader.byte() as i64;
        let weapon = reader.byte() as i64;
        let tail = if self.is_wide() {
            read_clientdata_tail(reader, bits)
        } else {
            Default::default()
        };
        Ok(NetQuakeMessage::ClientData {
            data: ClientData {
                view_height: view_height as i32,
                ideal_pitch: ideal_pitch as i32,
                punch_angles: [punch[0] as i32, punch[1] as i32, punch[2] as i32],
                velocity: [velocity[0] as i32, velocity[1] as i32, velocity[2] as i32],
                items: items as i32,
                on_ground: bits & crate::q1_constants::SU_ONGROUND as i64 != 0,
                in_water: bits & crate::q1_constants::SU_INWATER as i64 != 0,
                weapon_frame: (weapon_frame | (tail.weaponframe_high as i64) << 8) as i32,
                armor: (armor | (tail.armor_high as i64) << 8) as i32,
                weapon_model: (weapon_model | (tail.weapon_high as i64) << 8) as i32,
                health: health as i32,
                ammo: (ammo | (tail.ammo_high as i64) << 8) as i32,
                shells: (shells | (tail.shells_high as i64) << 8) as i32,
                nails: (nails | (tail.nails_high as i64) << 8) as i32,
                rockets: (rockets | (tail.rockets_high as i64) << 8) as i32,
                cells: (cells | (tail.cells_high as i64) << 8) as i32,
                active_weapon: (if self.standard_quake {
                    weapon
                } else {
                    1 << weapon
                }) as i32,
                weapon_alpha: tail.weaponalpha,
            },
            weapon_alpha: tail.weaponalpha,
        })
    }
}
