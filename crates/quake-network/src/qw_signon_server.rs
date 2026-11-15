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

/// Host callbacks.
pub struct SignonHost {
    pub server_count: i32,
    pub version: i32,
    pub donor_wide: bool,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub signon_buffers: Vec<Vec<u8>>,
    pub accepts_checksum: bool,
}

/// `QuakeWorldSignonServer` dispatch (command outputs).
#[derive(Clone, Debug)]
pub struct QwSignonServer {
    phase: SignonPhase,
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
    pub fn command(
        &mut self,
        text: &str,
        host: &SignonHost,
    ) -> (SignonOutcome, Vec<Vec<u8>>) {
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
                if parse_int(args.get(1).copied()) != Some(host.server_count) || self.phase == SignonPhase::Spawned {
                    return if self.phase == SignonPhase::Spawned {
                        (SignonOutcome::Handled, Vec::new())
                    } else {
                        (SignonOutcome::Handled, vec![self.fresh(host)])
                    };
                }
                (SignonOutcome::Handled, self.precache(host, op == "soundlist", args.get(2).copied()))
            }
            "prespawn" => {
                let start = parse_int(args.get(1).copied());
                if start != Some(host.server_count) {
                    return (SignonOutcome::Handled, vec![self.fresh(host)]);
                }
                let index = parse_int(args.get(2).copied()).filter(|i| *i >= 0 && (*i as usize) < host.signon_buffers.len());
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
                buf.write_string(Some(&format!(
                    "{}",
                    if (index + 1) as usize >= host.signon_buffers.len() {
                        format!("cmd spawn {} 0\n", host.server_count)
                    } else {
                        format!("cmd prespawn {} {}\n", host.server_count, index + 1)
                    }
                )));
                (SignonOutcome::Handled, vec![buf.data[..buf.offset].to_vec()])
            }
            "spawn" => {
                let start = parse_int(args.get(1).copied()).unwrap_or(-1);
                if self.phase == SignonPhase::Spawned || start < 0 || start > 32 {
                    return if self.phase == SignonPhase::Spawned {
                        (SignonOutcome::Handled, Vec::new())
                    } else {
                        (SignonOutcome::Handled, vec![self.fresh(host)])
                    };
                }
                let mut buf = SizeBuf::new(64);
                buf.write_byte(9);
                buf.write_string(Some("skins\n"));
                (SignonOutcome::Handled, vec![buf.data[..buf.offset].to_vec()])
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
        buf.write_byte(11);
        buf.write_long(28);
        buf.write_long(host.server_count);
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

#[cfg(test)]
mod qw_signon_server_tests {
    use super::*;

    fn host() -> SignonHost {
        SignonHost {
            server_count: 100,
            version: 28,
            donor_wide: false,
            models: vec!["quake.mdl".to_string(), "player.mdl".to_string()],
            sounds: vec!["a.wav".to_string()],
            signon_buffers: vec![b"map".to_vec()],
            accepts_checksum: true,
        }
    }

    #[test]
    fn progression() {
        let mut server = QwSignonServer::new();
        let host = host();
        let (outcome, messages) = server.command("new", &host);
        assert_eq!(outcome, SignonOutcome::Handled);
        assert_eq!(messages[0][0], 11);
        let (outcome, messages) = server.command("soundlist 100 0", &host);
        assert_eq!(outcome, SignonOutcome::Handled);
        assert_eq!(messages[0][0], 46);
        let (_, messages) = server.command("soundlist 99 0", &host);
        assert_eq!(messages[0][0], 11);
        let (outcome, _) = server.command("jump 0 0", &host);
        assert_eq!(outcome, SignonOutcome::GameCommand("jump 0 0".to_string()));
        let (_, messages) = server.command("prespawn 100 0 0", &host);
        assert_eq!(messages.len(), 1);
        let (_, messages) = server.command("spawn 100 0", &host);
        assert_eq!(messages.len(), 1);
        let (_, messages) = server.command("begin 100", &host);
        assert!(messages.is_empty());
        assert_eq!(server.phase(), SignonPhase::Spawned);
    }

    #[test]
    fn wide_precache() {
        let mut server = QwSignonServer::new();
        let mut host = host();
        host.version = 29;
        host.donor_wide = true;
        let (_, messages) = server.command("modellist 100 0", &host);
        assert_eq!(messages[0][0], 45);
        assert_eq!(&messages[0][1..3], &[0, 0]);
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

#[cfg(test)]
mod choose_tests {
    use super::choose_quakeworld_protocol;

    #[test]
    fn choose() {
        assert_eq!(choose_quakeworld_protocol("auto", true), (true, 29));
        assert_eq!(choose_quakeworld_protocol("auto", false), (false, 28));
        assert_eq!(choose_quakeworld_protocol("29", false), (true, 29));
        assert_eq!(choose_quakeworld_protocol("28", true), (false, 28));
    }
}
