// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 reliable command rings.
//! Port of `src/network/q3/reliable.ts` (id Software's
//! CL_AddReliableCommand, SV_AddServerCommand and ack handling).

pub const MAX_RELIABLE_COMMANDS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReliableCommand {
    pub sequence: i32,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct ReliableOverflowError {
    pub sequence: i32,
    pub acknowledge: i32,
}

impl std::fmt::Display for ReliableOverflowError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Client command overflow")
    }
}

impl std::error::Error for ReliableOverflowError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReliableAcknowledgement {
    Acknowledged { sequence: i32 },
    Clamped { sequence: i32 },
    RejectedStale { sequence: i32 },
}

#[derive(Clone, Debug)]
pub enum ServerCommandAppend {
    Queued { command: ReliableCommand },
    Overflow { sequence: i32, acknowledge: i32 },
}

/// Client `add` error: distinct overflow marker (`ReliableOverflowError`)
/// from sequence validation failures (RangeError).
#[derive(Clone, Debug)]
pub enum ClientAddError {
    Overflow(ReliableOverflowError),
    Sequence(String),
}

impl std::fmt::Display for ClientAddError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientAddError::Overflow(error) => error.fmt(formatter),
            ClientAddError::Sequence(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for ClientAddError {}

impl From<ReliableOverflowError> for ClientAddError {
    fn from(error: ReliableOverflowError) -> Self {
        ClientAddError::Overflow(error)
    }
}

const SEQ_MAX: i32 = 0x7fff_ffff;

fn check_sequence(value: i32) -> std::result::Result<(), String> {
    if !(0..=SEQ_MAX).contains(&value) {
        return Err("Reliable sequence must be a nonnegative int32".to_string());
    }
    Ok(())
}

fn check_signed_sequence(value: i32) -> std::result::Result<(), String> {
    if !(i32::MIN..=SEQ_MAX).contains(&value) {
        return Err("Raw reliable sequence must be a signed int32".to_string());
    }
    Ok(())
}

fn stored_text(text: &str) -> String {
    let nul = text.find('\0');
    let body = match nul {
        Some(index) => &text[..index],
        None => text,
    };
    body.chars().take(1023).collect()
}

fn config_string_number(text: &str) -> std::result::Result<i32, String> {
    let rest = text.strip_prefix("cs").ok_or_else(|| {
        "SV_ReplacePendingServerCommands: indeterminate sscanf configstring index".to_string()
    })?;
    let rest = rest.trim_start_matches([' ', '\t', '\n', '\u{b}', '\u{c}', '\r']);
    let (sign, rest) = match rest.strip_prefix('-') {
        Some(stripped) => (true, stripped),
        None => (false, rest.strip_prefix('+').unwrap_or(rest)),
    };
    let (radix, digits) =
        if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
            (16, hex)
        } else if rest.starts_with('0') {
            (8, rest)
        } else {
            (10, rest)
        };
    let valid: Vec<char> = digits.chars().take_while(|c| c.is_digit(radix)).collect();
    if valid.is_empty() {
        return Err(
            "SV_ReplacePendingServerCommands: indeterminate sscanf configstring index".to_string(),
        );
    }
    let magnitude = valid.iter().fold(0i64, |acc, digit| {
        acc * radix as i64 + digit.to_digit(radix).unwrap() as i64
    });
    let value = if sign { -magnitude } else { magnitude };
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&value) {
        return Err(
            "SV_ReplacePendingServerCommands: sscanf index exceeds signed int32".to_string(),
        );
    }
    Ok(value as i32)
}

struct ReliableRing {
    current_sequence: i32,
    acknowledged_sequence: i32,
    slots: Vec<String>,
}

impl ReliableRing {
    fn new() -> Self {
        ReliableRing {
            current_sequence: 0,
            acknowledged_sequence: 0,
            slots: vec![String::new(); MAX_RELIABLE_COMMANDS],
        }
    }

    fn sequence(&self) -> i32 {
        self.current_sequence
    }

    fn acknowledge(&self) -> i32 {
        self.acknowledged_sequence
    }

    fn outstanding(&self) -> i32 {
        self.current_sequence - self.acknowledged_sequence
    }

    fn lookup(&self, sequence: i32) -> std::result::Result<String, String> {
        check_sequence(sequence)?;
        if sequence > self.current_sequence {
            return Err("Reliable lookup is ahead of generated commands".to_string());
        }
        Ok(self.lookup_masked(sequence))
    }

    fn lookup_masked(&self, sequence: i32) -> String {
        // Indexing masks with &63 (two's complement), matching the
        // source ring for every signed wire value.
        self.slots[(sequence as usize) & (MAX_RELIABLE_COMMANDS - 1)].clone()
    }

    fn pending(&self) -> Vec<ReliableCommand> {
        let mut commands = Vec::new();
        let mut sequence = self.acknowledged_sequence + 1;
        while sequence <= self.current_sequence {
            commands.push(ReliableCommand {
                sequence,
                text: self.lookup_masked(sequence),
            });
            sequence += 1;
        }
        commands
    }

    fn next_sequence(&mut self) -> std::result::Result<(), String> {
        if self.current_sequence == SEQ_MAX {
            return Err("Reliable sequence exhausted; reconnect required".to_string());
        }
        self.current_sequence += 1;
        Ok(())
    }

    fn store(&mut self, text: &str) -> ReliableCommand {
        let command = ReliableCommand {
            sequence: self.current_sequence,
            text: stored_text(text),
        };
        self.slots[(self.current_sequence as usize) & (MAX_RELIABLE_COMMANDS - 1)] =
            command.text.clone();
        command
    }

    fn replace(&mut self, sequence: i32, text: &str) {
        self.slots[(sequence as usize) & (MAX_RELIABLE_COMMANDS - 1)] = stored_text(text);
    }

    fn validate_acknowledge(&self, sequence: i32) -> std::result::Result<(), String> {
        check_sequence(sequence)?;
        if sequence > self.current_sequence {
            return Err("Reliable acknowledgement is ahead of generated commands".to_string());
        }
        Ok(())
    }
}

/// Client reliable commands (`ClientReliableCommands`).
pub struct ClientReliableCommands {
    ring: ReliableRing,
}

impl ClientReliableCommands {
    pub fn new() -> Self {
        ClientReliableCommands {
            ring: ReliableRing::new(),
        }
    }

    pub fn sequence(&self) -> i32 {
        self.ring.sequence()
    }

    pub fn acknowledge(&self) -> i32 {
        self.ring.acknowledge()
    }

    pub fn outstanding(&self) -> i32 {
        self.ring.outstanding()
    }

    pub fn lookup(&self, sequence: i32) -> std::result::Result<String, String> {
        self.ring.lookup(sequence)
    }

    pub fn pending(&self) -> Vec<ReliableCommand> {
        self.ring.pending()
    }

    /// CL_ChangeReliableCommand appends a newline in the current slot.
    pub fn change_latest(&mut self) {
        let latest = self.ring.lookup_masked(self.ring.sequence());
        let truncated: String = latest.chars().take(1022).collect();
        self.ring
            .replace(self.ring.sequence(), &format!("{truncated}\n"));
    }

    pub fn add(&mut self, text: &str) -> std::result::Result<ReliableCommand, ClientAddError> {
        if self.ring.outstanding() > MAX_RELIABLE_COMMANDS as i32 {
            return Err(ClientAddError::Overflow(ReliableOverflowError {
                sequence: self.ring.sequence(),
                acknowledge: self.ring.acknowledge(),
            }));
        }
        self.ring
            .next_sequence()
            .map_err(ClientAddError::Sequence)?;
        Ok(self.ring.store(text))
    }

    pub fn acknowledge_through(
        &mut self,
        sequence: i32,
    ) -> std::result::Result<ReliableAcknowledgement, String> {
        self.ring.validate_acknowledge(sequence)?;
        if sequence < self.ring.sequence() - MAX_RELIABLE_COMMANDS as i32 {
            self.ring.acknowledged_sequence = self.ring.sequence();
            return Ok(ReliableAcknowledgement::Clamped {
                sequence: self.ring.sequence(),
            });
        }
        self.ring.acknowledged_sequence = sequence;
        Ok(ReliableAcknowledgement::Acknowledged { sequence })
    }
}

/// Server reliable commands (`ServerReliableCommands`).
pub struct ServerReliableCommands {
    ring: ReliableRing,
}

impl ServerReliableCommands {
    pub fn new() -> Self {
        ServerReliableCommands {
            ring: ReliableRing::new(),
        }
    }

    pub fn sequence(&self) -> i32 {
        self.ring.sequence()
    }

    pub fn acknowledge(&self) -> i32 {
        self.ring.acknowledge()
    }

    pub fn outstanding(&self) -> i32 {
        self.ring.outstanding()
    }

    pub fn pending(&self) -> Vec<ReliableCommand> {
        self.ring.pending()
    }

    /// SV_ReplacePendingServerCommands helper.
    pub fn replace_pending(&mut self, sent: i32, text: &str) -> std::result::Result<bool, String> {
        check_signed_sequence(sent)?;
        let command = match text.find('\0') {
            Some(index) => &text[..index],
            None => text,
        };
        let mut sequence = sent + 1;
        while sequence <= self.ring.sequence() {
            let pending = self.ring.lookup_masked(sequence);
            if command.get(..2) == pending.get(..2)
                && config_string_number(command)? == config_string_number(&pending)?
            {
                self.ring.replace(sequence, command);
                return Ok(true);
            }
            sequence += 1;
        }
        Ok(false)
    }

    /// At command65 the sequence advances but the slot is untouched;
    /// further appends stay permitted (drop/disconnect broadcasts
    /// must not recurse).
    pub fn add(&mut self, text: &str) -> std::result::Result<ServerCommandAppend, String> {
        self.ring.next_sequence()?;
        if self.ring.outstanding() == MAX_RELIABLE_COMMANDS as i32 + 1 {
            return Ok(ServerCommandAppend::Overflow {
                sequence: self.ring.sequence(),
                acknowledge: self.ring.acknowledge(),
            });
        }
        Ok(ServerCommandAppend::Queued {
            command: self.ring.store(text),
        })
    }

    pub fn acknowledge_through(
        &mut self,
        sequence: i32,
    ) -> std::result::Result<ReliableAcknowledgement, String> {
        self.ring.validate_acknowledge(sequence)?;
        if sequence < self.ring.sequence() - MAX_RELIABLE_COMMANDS as i32 {
            self.ring.acknowledged_sequence = self.ring.sequence();
            return Ok(ReliableAcknowledgement::RejectedStale {
                sequence: self.ring.sequence(),
            });
        }
        self.ring.acknowledged_sequence = sequence;
        Ok(ReliableAcknowledgement::Acknowledged { sequence })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_add_and_ack() {
        let mut client = ClientReliableCommands::new();
        assert_eq!(
            client.add("GETINFO").unwrap(),
            ReliableCommand {
                sequence: 1,
                text: "GETINFO".to_string()
            }
        );
        assert_eq!(client.add("echo hello").unwrap().sequence, 2);
        assert_eq!(client.outstanding(), 2);
        assert_eq!(client.lookup(1).unwrap(), "GETINFO");
        assert_eq!(
            client.pending(),
            vec![
                ReliableCommand {
                    sequence: 1,
                    text: "GETINFO".to_string()
                },
                ReliableCommand {
                    sequence: 2,
                    text: "echo hello".to_string()
                },
            ]
        );
        assert_eq!(
            client.acknowledge_through(1).unwrap(),
            ReliableAcknowledgement::Acknowledged { sequence: 1 }
        );
        assert_eq!(client.outstanding(), 1);
    }

    #[test]
    fn client_overflow_and_clamp() {
        let mut overflow = ClientReliableCommands::new();
        for i in 0..65 {
            overflow.add(&format!("cmd{i}")).unwrap();
        }
        let error = overflow.add("one too many").unwrap_err();
        let ClientAddError::Overflow(error) = error else {
            panic!("expected overflow error");
        };
        assert_eq!(error.sequence, 65);
        assert_eq!(error.acknowledge, 0);

        let mut clamped = ClientReliableCommands::new();
        for i in 0..65 {
            clamped.add(&format!("c{i}")).unwrap();
        }
        assert_eq!(
            clamped.acknowledge_through(0).unwrap(),
            ReliableAcknowledgement::Clamped { sequence: 65 }
        );
        assert_eq!(clamped.acknowledge(), 65);
    }

    #[test]
    fn change_latest_appends_newline() {
        let mut client = ClientReliableCommands::new();
        client.add("echo hi").unwrap();
        client.change_latest();
        assert_eq!(client.lookup(1).unwrap(), "echo hi\n");
    }

    #[test]
    fn server_overflow_kind() {
        let mut server = ServerReliableCommands::new();
        for i in 0..64 {
            server.add(&format!("s{i}")).unwrap();
        }
        match server.add("s64").unwrap() {
            ServerCommandAppend::Overflow { sequence, .. } => assert_eq!(sequence, 65),
            other => panic!("expected overflow, got {other:?}"),
        }
        match server.add("s65").unwrap() {
            ServerCommandAppend::Queued { command } => assert_eq!(command.sequence, 66),
            other => panic!("expected queued, got {other:?}"),
        }
        assert_eq!(server.sequence(), 66);
        assert_eq!(
            server.acknowledge_through(1).unwrap(),
            ReliableAcknowledgement::RejectedStale { sequence: 66 }
        );
    }

    #[test]
    fn replace_pending_matches_cs() {
        let mut server = ServerReliableCommands::new();
        server.add("cs 123 hello").unwrap();
        server.add("cs124 world").unwrap();
        assert!(server.replace_pending(0, "cs 123 goodbye").unwrap());
        let pending = server.pending();
        assert_eq!(pending[0].text, "cs 123 goodbye");
        assert_eq!(pending[1].text, "cs124 world");
        assert!(!server.replace_pending(0, "cs 999 nope").unwrap());
    }
}
