// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld signon server.
//! Pure core of the command dispatch in
//! `QuakeWorldSignonServer.command` in
//! `src/network/q1/session.ts`: new/soundlist/modellist/
//! prespawn/spawn/begin progression with host callbacks.
//! Downloads and the host lifecycle stay host-side.

use crate::coord::SizeBuf;

/// Signon phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignonPhase {
    Connected,
    Spawned,
}

/// Command outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum SignonOutcome {
    Handled,
    GameCommand(String),
}

/// Default QuakeWorld movevars (gravity, stopspeed, maxspeed, spectatormaxspeed,
/// accelerate, airaccelerate, wateraccelerate, friction, waterfriction, entgravity).
pub const QW_DEFAULT_MOVEVARS: [f32; 10] =
    [800.0, 100.0, 320.0, 500.0, 10.0, 0.7, 10.0, 4.0, 4.0, 1.0];

/// Host callbacks.
pub struct SignonHost {
    pub server_count: i32,
    pub version: i32,
    pub protocol_flags: i32,
    pub donor_wide: bool,
    pub gamedir: String,
    pub player_slot: i32,
    pub spectator: bool,
    pub level_name: String,
    pub move_variables: [f32; 10],
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub signon_buffers: Vec<Vec<u8>>,
    pub accepts_checksum: bool,
}

impl Default for SignonHost {
    fn default() -> Self {
        Self {
            server_count: 1,
            version: 28,
            protocol_flags: 0,
            donor_wide: false,
            gamedir: "qw".to_string(),
            player_slot: 0,
            spectator: false,
            level_name: String::new(),
            move_variables: QW_DEFAULT_MOVEVARS,
            models: Vec::new(),
            sounds: Vec::new(),
            signon_buffers: Vec::new(),
            accepts_checksum: true,
        }
    }
}

/// `QuakeWorldSignonServer` dispatch (command outputs).
#[derive(Clone, Debug)]
pub struct QwSignonServer {
    phase: SignonPhase,
}

impl Default for QwSignonServer {
    fn default() -> Self {
        Self::new()
    }
}

impl QwSignonServer {
    pub fn new() -> Self {
        Self {
            phase: SignonPhase::Connected,
        }
    }

    pub fn phase(&self) -> SignonPhase {
        self.phase
    }

    /// `command`: returns (outcome, messages).
    pub fn command(&mut self, text: &str, host: &SignonHost) -> (SignonOutcome, Vec<Vec<u8>>) {
        let args: Vec<&str> = text.split_whitespace().collect();
        let op = args.first().copied().unwrap_or("");
        match op {
            "new" => {
                if self.phase == SignonPhase::Spawned {
                    (SignonOutcome::Handled, Vec::new())
                } else {
                    (SignonOutcome::Handled, vec![self.fresh(host)])
                }
            }
            "soundlist" | "modellist" => {
                if parse_int(args.get(1).copied()) != Some(host.server_count)
                    || self.phase == SignonPhase::Spawned
                {
                    return if self.phase == SignonPhase::Spawned {
                        (SignonOutcome::Handled, Vec::new())
                    } else {
                        (SignonOutcome::Handled, vec![self.fresh(host)])
                    };
                }
                (
                    SignonOutcome::Handled,
                    self.precache(host, op == "soundlist", args.get(2).copied()),
                )
            }
            "prespawn" => {
                let start = parse_int(args.get(1).copied());
                if start != Some(host.server_count) {
                    return (SignonOutcome::Handled, vec![self.fresh(host)]);
                }
                let index = parse_int(args.get(2).copied())
                    .filter(|i| *i >= 0 && (*i as usize) < host.signon_buffers.len());
                let index = index.unwrap_or(0);
                let mut buf = SizeBuf::new(1450);
                if index == 0 && !host.accepts_checksum {
                    return (SignonOutcome::Handled, Vec::new());
                }
                if let Some(buffer) = host.signon_buffers.get(index as usize) {
                    for byte in buffer {
                        buf.write_byte(*byte);
                    }
                }
                buf.write_byte(9);
                buf.write_string(Some(
                    &(if (index + 1) as usize >= host.signon_buffers.len() {
                        format!("cmd spawn {} 0\n", host.server_count)
                    } else {
                        format!("cmd prespawn {} {}\n", host.server_count, index + 1)
                    })
                    .to_string(),
                ));
                (
                    SignonOutcome::Handled,
                    vec![buf.data[..buf.offset].to_vec()],
                )
            }
            "spawn" => {
                if self.phase == SignonPhase::Spawned {
                    return (SignonOutcome::Handled, Vec::new());
                }
                let server_count = parse_int(args.get(1).copied());
                let start_slot = parse_int(args.get(2).copied());
                if server_count != Some(host.server_count)
                    || !start_slot.is_some_and(|slot| (0..=32).contains(&slot))
                {
                    return (SignonOutcome::Handled, vec![self.fresh(host)]);
                }
                let mut buf = SizeBuf::new(64);
                buf.write_byte(9);
                buf.write_string(Some("skins\n"));
                (
                    SignonOutcome::Handled,
                    vec![buf.data[..buf.offset].to_vec()],
                )
            }
            "begin" => {
                self.phase = SignonPhase::Spawned;
                (SignonOutcome::Handled, Vec::new())
            }
            _ => (SignonOutcome::GameCommand(text.to_string()), Vec::new()),
        }
    }

    fn fresh(&mut self, host: &SignonHost) -> Vec<u8> {
        if host.version == 29 && !host.donor_wide {
            return Vec::new();
        }
        self.phase = SignonPhase::Connected;
        let mut buf = SizeBuf::new(1450);
        let version = if host.version == 29 && host.donor_wide {
            29
        } else {
            28
        };
        buf.write_byte(11);
        buf.write_long(version);
        if version == 29 {
            buf.write_long(host.protocol_flags);
        }
        buf.write_long(host.server_count);
        let gamedir = if host.gamedir.is_empty() {
            "qw"
        } else {
            &host.gamedir
        };
        buf.write_string(Some(gamedir));
        let playernum = ((host.player_slot & 127) as u8) | if host.spectator { 128 } else { 0 };
        buf.write_byte(playernum);
        buf.write_string(Some(&host.level_name));
        for value in host.move_variables {
            buf.write_float(value);
        }
        buf.data[..buf.offset].to_vec()
    }

    fn precache(
        &mut self,
        host: &SignonHost,
        is_sound: bool,
        start_text: Option<&str>,
    ) -> Vec<Vec<u8>> {
        // `args[1]` is the server count; the start index is `args[2]`.
        let start = parse_int(start_text).unwrap_or(0);
        let names = if is_sound { &host.sounds } else { &host.models };
        if start < 0 || (start as usize) > names.len() {
            return vec![self.fresh(host)];
        }
        let mut buf = SizeBuf::new(1450);
        buf.write_byte(if is_sound { 46 } else { 45 });
        write_precache_count(&mut buf, start, host.version);
        let mut next = start as usize;
        while next < names.len() && buf.offset < 725 {
            buf.write_string(Some(&names[next]));
            next += 1;
        }
        buf.write_byte(0);
        write_precache_count(
            &mut buf,
            if next < names.len() { next as i32 } else { 0 },
            host.version,
        );
        vec![buf.data[..buf.offset].to_vec()]
    }
}

fn parse_int(text: Option<&str>) -> Option<i32> {
    text?.trim().parse::<i32>().ok()
}

fn write_precache_count(buf: &mut SizeBuf, count: i32, version: i32) {
    if version == 29 {
        buf.write_short(count as i16);
    } else {
        buf.write_byte(count as u8);
    }
}

/// `chooseQuakeWorldProtocol` in `src/network/q1/session.ts`.
pub fn choose_quakeworld_protocol(mode: &str, needs_wide: bool) -> (bool, i32) {
    if mode == "29" || (mode == "auto" && needs_wide) {
        (true, 29)
    } else {
        (false, 28)
    }
}
