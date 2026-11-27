// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 signon and precache progression.
//! Pure core of `NetQuakeSignon` and `QuakeWorldPrecacheClient`
//! in `src/network/q1/session.ts`.

use crate::coord::SizeBuf;

/// Seat identity.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatIdentity {
    pub name: String,
    pub color: i32,
    pub spawn_parameters: String,
    pub extension_flags: Option<i32>,
}

/// `writeClientStringCommand` (CLC_STRINGCMD = 4).
pub fn write_client_string_command(buf: &mut SizeBuf, text: &str) {
    buf.write_byte(4);
    buf.write_string(Some(text));
}

/// `NetQuakeSignon`: client signon stage progression.
#[derive(Clone, Debug)]
pub struct NetQuakeSignon {
    seat: SeatIdentity,
    stage: i32,
}

impl NetQuakeSignon {
    pub fn new(seat: SeatIdentity) -> Self {
        Self { seat, stage: 0 }
    }

    pub fn stage(&self) -> i32 {
        self.stage
    }

    pub fn receive(&mut self, stage: i32) -> Result<Vec<u8>, String> {
        if stage <= self.stage || stage > 4 {
            return Err(format!("Invalid signon stage {stage} after {}", self.stage));
        }
        self.stage = stage;
        let mut buf = SizeBuf::new(8000);
        match stage {
            1 => write_client_string_command(&mut buf, "prespawn"),
            2 => {
                write_client_string_command(&mut buf, &format!("name \"{}\"\n", self.seat.name));
                write_client_string_command(
                    &mut buf,
                    &format!("color {} {}\n", self.seat.color >> 4, self.seat.color & 15),
                );
                if let Some(flags) = self.seat.extension_flags {
                    write_client_string_command(&mut buf, &format!("ex_flags {flags}\n"));
                }
                write_client_string_command(
                    &mut buf,
                    &format!("spawn {}", self.seat.spawn_parameters),
                );
            }
            3 => write_client_string_command(&mut buf, "begin"),
            _ => {}
        }
        Ok(buf.data[..buf.offset].to_vec())
    }

    pub fn first_entity(&mut self) {
        if self.stage == 3 {
            self.stage = 4;
        }
    }

    pub fn active(&self) -> bool {
        self.stage == 4
    }
}

/// Precache client requests.
#[derive(Clone, Debug, Default)]
pub struct QuakeWorldPrecacheClient {
    pub server_count: i32,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

impl QuakeWorldPrecacheClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// `receive` (server-data arm): resets both lists.
    pub fn receive_server_data(&mut self, server_count: i32) -> Vec<String> {
        self.server_count = server_count;
        self.models.clear();
        self.sounds.clear();
        vec![format!("soundlist {server_count} 0")]
    }

    /// `receive` (list arm): splices names at `first`.
    pub fn receive_list(
        &mut self,
        is_sound: bool,
        first: usize,
        names: &[String],
        next: usize,
    ) -> Result<Vec<String>, String> {
        let target = if is_sound {
            &mut self.sounds
        } else {
            &mut self.models
        };
        if first > target.len() {
            return Err("Precache list skipped entries".to_string());
        }
        target.splice(first.., names.iter().cloned());
        if next != 0 {
            let kind = if is_sound { "soundlist" } else { "modellist" };
            Ok(vec![format!("{kind} {} {next}", self.server_count)])
        } else {
            Ok(Vec::new())
        }
    }

    pub fn sounds_ready(&self) -> String {
        format!("modellist {} 0", self.server_count)
    }

    pub fn models_ready(&self, checksum: u32) -> String {
        format!("prespawn {} 0 {checksum}", self.server_count)
    }

    pub fn skins_ready(&self) -> String {
        format!("begin {}", self.server_count)
    }
}

/// `chooseQuakeWorldProtocol`.
pub fn choose_quake_world_protocol(mode: &str, needs_wide: bool) -> (i32, i32) {
    if mode == "29" || (mode == "auto" && needs_wide) {
        (29, 130)
    } else {
        (28, 0)
    }
}
