// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client state: syscall model plus the retained engine state.
//! Ports the model in `src/compat/qvm/client-state-syscalls.ts`
//! (`qvmClientStateSyscall`): cgame/UI state traps and the UI
//! configstring index bound, and the `Q3ClientState` interface in
//! `src/compat/qvm/client-state.ts` with its `LocalQ3ClientState`
//! owner (`src/app/bootstrap/q3-client/client-state.ts`) plus the
//! `ClientGameStateStorage` (`src/network/q3/game-state.ts`),
//! `Q3CommandHistory` (`src/network/q3/client.ts`) and
//! `Q3ServerCommandExecutor`
//! (`src/network/q3/client-server-command.ts`) kernels. Retained
//! state is independent of delivery: sequences, configstrings,
//! the command ring, reliable-command delivery and snapshot pings
//! survive regardless of how the wire fed them.

/// `CG_GETGAMESTATE` trap number.
pub const CG_GETGAMESTATE: i32 = 50;

/// `CG_GETCURRENTSNAPSHOTNUMBER` trap number.
pub const CG_GETCURRENTSNAPSHOTNUMBER: i32 = 51;

/// `CG_GETSNAPSHOT` trap number.
pub const CG_GETSNAPSHOT: i32 = 52;

/// `CG_GETSERVERCOMMAND` trap number.
pub const CG_GETSERVERCOMMAND: i32 = 53;

/// `CG_GETCURRENTCMDNUMBER` trap number.
pub const CG_GETCURRENTCMDNUMBER: i32 = 54;

/// `CG_GETUSERCMD` trap number.
pub const CG_GETUSERCMD: i32 = 55;

/// `CG_SETUSERCMDVALUE` trap number.
pub const CG_SETUSERCMDVALUE: i32 = 56;

/// `UI_GETCONFIGSTRING` trap number.
pub const UI_GETCONFIGSTRING: i32 = 45;

/// Configstring count.
pub const CONFIGSTRING_COUNT: i32 = 1024;

/// `MAX_CONFIGSTRINGS` / `ClientGameStateStorage` offsets length.
pub const MAX_CONFIGSTRINGS: usize = 1024;

/// `MAX_GAMESTATE_CHARS` from `ClientGameStateStorage`.
pub const MAX_GAMESTATE_CHARS: usize = 16000;

/// `Q3CommandHistory` ring size.
pub const COMMAND_RING_SIZE: usize = 64;

/// Reliable-command retention window.
pub const SERVER_COMMAND_RING: usize = 64;

/// Reliable-command text truncation (`text.slice(0, 1023)`).
pub const SERVER_COMMAND_TEXT_MAX: usize = 1023;

/// `SNAPSHOT_BACKUP`: ping retention window.
pub const SNAPSHOT_BACKUP: i32 = 32;

/// `BIG_INFO_STRING` accumulation limit from the executor.
pub const BIG_INFO_STRING_LIMIT: usize = 8192;

/// `UI_GETCONFIGSTRING` index check (returns whether the read happens).
pub fn configstring_reads(index: i32) -> bool {
    (0..CONFIGSTRING_COUNT).contains(&index)
}

/// Client state trap kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientStateTrap {
    GameState,
    CurrentSnapshotNumber,
    Snapshot,
    ServerCommand,
    CurrentCommandNumber,
    UserCommand,
    SetUserCommandValue,
}

impl ClientStateTrap {
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            CG_GETGAMESTATE => Some(ClientStateTrap::GameState),
            CG_GETCURRENTSNAPSHOTNUMBER => Some(ClientStateTrap::CurrentSnapshotNumber),
            CG_GETSNAPSHOT => Some(ClientStateTrap::Snapshot),
            CG_GETSERVERCOMMAND => Some(ClientStateTrap::ServerCommand),
            CG_GETCURRENTCMDNUMBER => Some(ClientStateTrap::CurrentCommandNumber),
            CG_GETUSERCMD => Some(ClientStateTrap::UserCommand),
            CG_SETUSERCMDVALUE => Some(ClientStateTrap::SetUserCommandValue),
            _ => None,
        }
    }

    pub fn code(self) -> i32 {
        match self {
            ClientStateTrap::GameState => CG_GETGAMESTATE,
            ClientStateTrap::CurrentSnapshotNumber => CG_GETCURRENTSNAPSHOTNUMBER,
            ClientStateTrap::Snapshot => CG_GETSNAPSHOT,
            ClientStateTrap::ServerCommand => CG_GETSERVERCOMMAND,
            ClientStateTrap::CurrentCommandNumber => CG_GETCURRENTCMDNUMBER,
            ClientStateTrap::UserCommand => CG_GETUSERCMD,
            ClientStateTrap::SetUserCommandValue => CG_SETUSERCMDVALUE,
        }
    }
}

/// The session's sole configstring owner
/// (`ClientGameStateStorage`). Offsets are into the 16 000-byte
/// string pool; byte 0 stays unused so offset 0 means "empty".
#[derive(Clone, Debug)]
pub struct ClientGameStateStorage {
    offsets: [i32; MAX_CONFIGSTRINGS],
    data: Vec<u8>,
    count: i32,
}

impl ClientGameStateStorage {
    pub fn new() -> Self {
        Self {
            offsets: [0i32; MAX_CONFIGSTRINGS],
            data: vec![0u8; MAX_GAMESTATE_CHARS],
            count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.offsets.fill(0);
        self.data.fill(0);
        self.count = 0;
    }

    /// `beginEntries`: the allocation cursor restarts at 1.
    pub fn begin_entries(&mut self) {
        self.count = 1;
    }

    /// `copySourceRecord`.
    pub fn copy_source_record(&self) -> crate::qvm_game_state::QvmGameState {
        crate::qvm_game_state::QvmGameState {
            string_offsets: self.offsets,
            string_data: self.data.clone(),
            data_count: self.count,
        }
    }

    /// `copyStrings`: one string per index, empty where unset.
    pub fn copy_strings(&self) -> Vec<String> {
        (0..MAX_CONFIGSTRINGS)
            .map(|index| {
                self.get(index)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            })
            .collect()
    }

    /// `get`: the string at `index`, or `None` when unset.
    pub fn get(&self, index: usize) -> Result<Option<String>, String> {
        if index >= MAX_CONFIGSTRINGS {
            return Err(format!("Invalid configstring index {index}"));
        }
        let offset = self.offsets[index];
        if offset == 0 {
            return Ok(None);
        }
        if offset < 0 || offset as usize >= self.data.len() {
            return Err("Unterminated owned configstring".to_string());
        }
        let mut value = String::new();
        for cursor in offset as usize..self.data.len() {
            let byte = self.data[cursor];
            if byte == 0 {
                return Ok(Some(value));
            }
            value.push(byte as char);
        }
        Err("Unterminated owned configstring".to_string())
    }

    /// `append`: initial entries append even when their index or
    /// value already occurred.
    pub fn append(&mut self, index: usize, value: &str) -> Result<(), String> {
        self.validate(index, value)?;
        self.append_bytes(index, value)?;
        Ok(())
    }

    /// `modify`: rebuild publishes each nonempty entry before
    /// advancing to the next index. Returns whether anything
    /// changed.
    pub fn modify(&mut self, index: usize, value: &str) -> Result<bool, String> {
        self.validate(index, value)?;
        if self.get(index)?.unwrap_or_default() == value {
            return Ok(false);
        }
        let previous = self.copy_strings();
        self.clear();
        self.begin_entries();
        for (slot, old) in previous.iter().enumerate() {
            let text = if slot == index { value } else { old.as_str() };
            if !text.is_empty() {
                self.append_bytes(slot, text)?;
            }
        }
        Ok(true)
    }

    fn validate(&self, index: usize, value: &str) -> Result<(), String> {
        if index >= MAX_CONFIGSTRINGS {
            return Err("configstring > MAX_CONFIGSTRINGS".to_string());
        }
        for ch in value.chars() {
            let code = ch as u32;
            if code == 0 || code > 255 {
                return Err(
                    "Configstrings require non-NUL byte characters".to_string(),
                );
            }
        }
        Ok(())
    }

    fn append_bytes(&mut self, index: usize, value: &str) -> Result<(), String> {
        let len = value.chars().count();
        if len + 1 + self.count as usize > self.data.len() {
            return Err("MAX_GAMESTATE_CHARS exceeded".to_string());
        }
        self.offsets[index] = self.count;
        for (i, ch) in value.chars().enumerate() {
            self.data[self.count as usize + i] = ch as u8;
        }
        self.data[self.count as usize + len] = 0;
        self.count += len as i32 + 1;
        Ok(())
    }
}

impl Default for ClientGameStateStorage {
    fn default() -> Self {
        Self::new()
    }
}

fn zero_command() -> crate::qvm_user_command::QvmUserCommand {
    crate::qvm_user_command::QvmUserCommand {
        server_time: 0,
        angles: [0, 0, 0],
        buttons: 0,
        weapon: 0,
        forwardmove: 0,
        rightmove: 0,
        upmove: 0,
    }
}

/// `Q3CommandHistory`: the wire command ring also feeds the
/// selected movement predictor. Numbers wrap at 64 slots; reads
/// older than the window return `None`.
#[derive(Clone, Debug)]
pub struct Q3CommandHistory {
    commands: [crate::qvm_user_command::QvmUserCommand; COMMAND_RING_SIZE],
    number: i32,
}

impl Q3CommandHistory {
    pub fn new() -> Self {
        Self {
            commands: [zero_command(); COMMAND_RING_SIZE],
            number: 0,
        }
    }

    /// `currentNumber`.
    pub fn current_number(&self) -> i32 {
        self.number
    }

    /// `append`: store a copy and return the new number.
    pub fn append(&mut self, command: crate::qvm_user_command::QvmUserCommand) -> i32 {
        self.number = self.number.wrapping_add(1);
        self.commands[(self.number & 63) as usize] = command;
        self.number
    }

    /// `read`: future commands fault; cycled-out commands read
    /// as `None`.
    pub fn read(&self, number: i32) -> Result<Option<crate::qvm_user_command::QvmUserCommand>, String> {
        if number > self.number {
            return Err("CL_GetUserCmd: requested future command".to_string());
        }
        if number <= self.number.wrapping_sub(COMMAND_RING_SIZE as i32) {
            return Ok(None);
        }
        Ok(Some(self.commands[(number & 63) as usize]))
    }

    /// `restart`: zero every slot, keep the number.
    pub fn restart(&mut self) {
        self.commands = [zero_command(); COMMAND_RING_SIZE];
    }

    /// `clear`: zero every slot and reset the number.
    pub fn clear(&mut self) {
        self.restart();
        self.number = 0;
    }
}

impl Default for Q3CommandHistory {
    fn default() -> Self {
        Self::new()
    }
}

/// Side effects of one reliable-command execution, for the
/// delivery owner to perform. `argv` is the `CL_GetServerCommand`
/// result the cgame copies into guest memory; `None` means no
/// lines (big-config accumulation or a gated level shot).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerCommandOutcome {
    pub argv: Option<Vec<String>>,
    pub map_restart: bool,
    pub level_shot: bool,
    pub system_info: bool,
}

/// `Q3ServerCommandExecutor`: `CL_GetServerCommand` execution
/// shared by network and local delivery owners. `disconnect`
/// faults; `bcs0`/`bcs1`/`bcs2` accumulate `BIG_INFO_STRING`;
/// `cs` rewrites the configstring store; `map_restart` and
/// `clientLevelShot` surface as effects for the owner.
/// `systemInfo` effects are async in TS and are returned here as
/// flags the owner performs.
#[derive(Clone, Debug, Default)]
pub struct Q3ServerCommandExecutor {
    big_config_string: String,
}

impl Q3ServerCommandExecutor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.big_config_string.clear();
    }

    pub fn execute(
        &mut self,
        command: &str,
        game_state: &mut ClientGameStateStorage,
        local_server_running: bool,
    ) -> Result<ServerCommandOutcome, String> {
        let tokens = quake_core::command_text::tokenize_command(
            command,
            quake_contracts::common::CommandDialect::Q3,
            quake_core::command_text::CommandTextMode::Source,
        );
        let mut text = command.to_string();
        let mut argv = tokens.argv;
        let mut name = argv.first().cloned().unwrap_or_default();
        if name == "disconnect" {
            if argv.len() >= 2 {
                return Err(format!(
                    "Server Disconnected - {}",
                    argv.get(1).cloned().unwrap_or_default()
                ));
            }
            return Err("Server disconnected\n".to_string());
        }
        if name == "bcs0" {
            let assembled = format!(
                "cs {} \"{}\"",
                argv.get(1).cloned().unwrap_or_default(),
                argv.get(2).cloned().unwrap_or_default()
            );
            self.big_config_string = assembled.chars().take(8191).collect();
            return Ok(ServerCommandOutcome {
                argv: None,
                ..Default::default()
            });
        }
        if name == "bcs1" || name == "bcs2" {
            let suffix = argv.get(2).cloned().unwrap_or_default();
            let last = name == "bcs2";
            if self.big_config_string.len() + suffix.len() + usize::from(last)
                >= BIG_INFO_STRING_LIMIT
            {
                return Err("bcs exceeded BIG_INFO_STRING".to_string());
            }
            self.big_config_string.push_str(&suffix);
            if !last {
                return Ok(ServerCommandOutcome {
                    argv: None,
                    ..Default::default()
                });
            }
            self.big_config_string.push('"');
            text = self.big_config_string.clone();
            let tokens = quake_core::command_text::tokenize_command(
                &text,
                quake_contracts::common::CommandDialect::Q3,
                quake_core::command_text::CommandTextMode::Source,
            );
            argv = tokens.argv;
            name = argv.first().cloned().unwrap_or_default();
        }
        let mut outcome = ServerCommandOutcome {
            argv: None,
            ..Default::default()
        };
        if name == "cs" {
            let index = quake_core::numeric::native_atoi(argv.get(1).map(String::as_str).unwrap_or(""));
            let value = argv.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
            if index < 0 {
                return Err("configstring > MAX_CONFIGSTRINGS".to_string());
            }
            let changed = game_state.modify(index as usize, &value)?;
            if changed && index == 1 {
                outcome.system_info = true;
            }
            let tokens = quake_core::command_text::tokenize_command(
                &text,
                quake_contracts::common::CommandDialect::Q3,
                quake_core::command_text::CommandTextMode::Source,
            );
            argv = tokens.argv;
        } else if name == "map_restart" {
            outcome.map_restart = true;
        } else if name == "clientLevelShot" {
            if !local_server_running {
                return Ok(outcome);
            }
            outcome.level_shot = true;
        }
        outcome.argv = Some(argv);
        Ok(outcome)
    }
}

/// Effects a reliable-command execution requests from its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientStateEffect {
    SystemInfo,
    MapRestart,
    LevelShot,
}

/// `Q3ClientState`: retained engine state, independently of its
/// delivery. Mirrors the interface picked from
/// `Q3ClientConnection` plus the `LocalQ3ClientState` owner:
/// generation and message sequences, client number, snapshot
/// pings, `getServerCommand`, the configstring store and the
/// command history. The snapshot-history kernel
/// (`SnapshotHistory`) stays separate; `snapshot_ping` here
/// returns the recorded ping for a number the owner has already
/// published.
#[derive(Clone, Debug)]
pub struct Q3ClientState {
    generation: i64,
    server_message_sequence: i32,
    server_command_sequence: i32,
    last_executed_server_command: i32,
    client_number: i32,
    game_state: ClientGameStateStorage,
    commands: Q3CommandHistory,
    server_commands: std::collections::HashMap<i32, String>,
    pings: std::collections::HashMap<i32, i32>,
    executor: Q3ServerCommandExecutor,
    retired: bool,
}

impl Q3ClientState {
    /// Fresh state at the given client number and command
    /// sequence. The caller appends the initial configstrings
    /// through `begin_entries`/`append_configstring`, matching
    /// the `LocalQ3ClientState` constructor.
    pub fn new(client_number: i32, command_sequence: i32) -> Self {
        Self {
            generation: 1,
            server_message_sequence: 0,
            server_command_sequence: command_sequence,
            last_executed_server_command: command_sequence,
            client_number,
            game_state: ClientGameStateStorage::new(),
            commands: Q3CommandHistory::new(),
            server_commands: std::collections::HashMap::new(),
            pings: std::collections::HashMap::new(),
            executor: Q3ServerCommandExecutor::new(),
            retired: false,
        }
    }

    /// `new` plus initial configstring entries.
    pub fn with_initial_entries(
        client_number: i32,
        command_sequence: i32,
        entries: &[(usize, String)],
    ) -> Result<Self, String> {
        let mut state = Self::new(client_number, command_sequence);
        state.game_state.begin_entries();
        for (index, value) in entries {
            state.game_state.append(*index, value)?;
        }
        Ok(state)
    }

    pub fn generation(&self) -> i64 {
        self.generation
    }

    pub fn server_message_sequence(&self) -> i32 {
        self.server_message_sequence
    }

    pub fn server_command_sequence(&self) -> i32 {
        self.server_command_sequence
    }

    pub fn last_executed_server_command(&self) -> i32 {
        self.last_executed_server_command
    }

    pub fn client_number(&self) -> i32 {
        self.client_number
    }

    pub fn set_client_number(&mut self, client_number: i32) {
        self.client_number = client_number;
    }

    /// The `receiveMessage` ledger write: the newest datagram
    /// sequence. Transport-level advance checks stay with the
    /// channel owner.
    pub fn set_server_message_sequence(&mut self, sequence: i32) {
        self.server_message_sequence = sequence;
    }

    pub fn is_retired(&self) -> bool {
        self.retired
    }

    /// `retire`: generation advances and every retained history
    /// is dropped.
    pub fn retire(&mut self) {
        if self.retired {
            return;
        }
        self.retired = true;
        self.generation += 1;
        self.game_state.clear();
        self.commands.clear();
        self.server_commands.clear();
        self.pings.clear();
        self.executor.clear();
    }

    pub fn assert_current(&self) -> Result<(), String> {
        if self.retired {
            return Err(
                "Local Q3 client belongs to a retired gamestate".to_string(),
            );
        }
        Ok(())
    }

    pub fn game_state(&self) -> &ClientGameStateStorage {
        &self.game_state
    }

    pub fn game_state_mut(&mut self) -> &mut ClientGameStateStorage {
        &mut self.game_state
    }

    pub fn commands(&self) -> &Q3CommandHistory {
        &self.commands
    }

    pub fn commands_mut(&mut self) -> &mut Q3CommandHistory {
        &mut self.commands
    }

    /// `commands.currentNumber`.
    pub fn current_command_number(&self) -> i32 {
        self.commands.current_number()
    }

    /// `commands.read`.
    pub fn read_command(
        &self,
        number: i32,
    ) -> Result<Option<crate::qvm_user_command::QvmUserCommand>, String> {
        self.commands.read(number)
    }

    /// `receiveServerCommand` (`LocalQ3ClientState`): reliable
    /// commands arrive without gaps and keep one window of
    /// history.
    pub fn receive_server_command(&mut self, sequence: i32, text: String) -> Result<(), String> {
        self.assert_current()?;
        if sequence != self.server_command_sequence + 1 {
            return Err(
                "Local Q3 reliable command sequence must advance without gaps"
                    .to_string(),
            );
        }
        self.server_command_sequence = sequence;
        let truncated: String = text
            .chars()
            .take(SERVER_COMMAND_TEXT_MAX)
            .collect();
        self.server_commands.insert(sequence, truncated);
        self.server_commands.remove(&(sequence - SERVER_COMMAND_RING as i32));
        Ok(())
    }

    /// `receiveSnapshot` (`LocalQ3ClientState`): snapshot numbers
    /// advance past the message sequence and follow the
    /// reliable-command ledger.
    pub fn receive_snapshot(
        &mut self,
        message_number: i32,
        server_command_number: i32,
        ping: i32,
    ) -> Result<(), String> {
        self.assert_current()?;
        if message_number <= self.server_message_sequence {
            return Err(
                "Local Q3 snapshot sequence must advance".to_string(),
            );
        }
        if server_command_number != self.server_command_sequence {
            return Err(
                "Local Q3 snapshot must follow its reliable commands"
                    .to_string(),
            );
        }
        self.server_message_sequence = message_number;
        self.pings
            .retain(|number, _| message_number.wrapping_sub(*number) < SNAPSHOT_BACKUP);
        self.pings.insert(message_number, ping);
        Ok(())
    }

    /// `snapshotPing`: the recorded ping for an already
    /// published snapshot number.
    pub fn snapshot_ping(&self, number: i32) -> Result<Option<i32>, String> {
        self.assert_current()?;
        Ok(self.pings.get(&number).copied())
    }

    /// `getServerCommand`: the cgame trap face. Cycled-out and
    /// unreceived sequences fault; execution rewrites the
    /// configstring store for `cs` and surfaces the remaining
    /// effects for the owner.
    pub fn get_server_command(
        &mut self,
        sequence: i32,
        local_server_running: bool,
    ) -> Result<(Option<Vec<String>>, Vec<ClientStateEffect>), String> {
        self.assert_current()?;
        if sequence <= self.server_command_sequence - SERVER_COMMAND_RING as i32 {
            return Err(
                "CL_GetServerCommand: a reliable command was cycled out"
                    .to_string(),
            );
        }
        if sequence > self.server_command_sequence {
            return Err(
                "CL_GetServerCommand: requested a command not received"
                    .to_string(),
            );
        }
        let Some(command) = self.server_commands.get(&sequence).cloned() else {
            return Err(
                "CL_GetServerCommand: command predates local gamestate"
                    .to_string(),
            );
        };
        self.last_executed_server_command = sequence;
        let outcome = self
            .executor
            .execute(&command, &mut self.game_state, local_server_running)?;
        let mut effects = Vec::new();
        if outcome.system_info {
            effects.push(ClientStateEffect::SystemInfo);
        }
        if outcome.map_restart {
            effects.push(ClientStateEffect::MapRestart);
        }
        if outcome.level_shot {
            effects.push(ClientStateEffect::LevelShot);
        }
        Ok((outcome.argv, effects))
    }

    /// `copyStrings` via `gameState`.
    pub fn copy_strings(&self) -> Vec<String> {
        self.game_state.copy_strings()
    }

    /// `systemInfo`: configstring 1.
    pub fn system_info(&self) -> String {
        self.game_state
            .get(1)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// `copySourceRecord` via `gameState`.
    pub fn copy_source_record(&self) -> crate::qvm_game_state::QvmGameState {
        self.game_state.copy_source_record()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_state_traps() {
        assert_eq!(ClientStateTrap::from_code(50), Some(ClientStateTrap::GameState));
        assert_eq!(
            ClientStateTrap::from_code(56),
            Some(ClientStateTrap::SetUserCommandValue)
        );
        assert_eq!(ClientStateTrap::from_code(49), None);
        assert_eq!(
            ClientStateTrap::UserCommand.code(),
            CG_GETUSERCMD
        );
        assert!(configstring_reads(0));
        assert!(configstring_reads(1023));
        assert!(!configstring_reads(1024));
        assert!(!configstring_reads(-1));
    }

    #[test]
    fn configstring_store_round_trips() {
        let mut store = ClientGameStateStorage::new();
        store.begin_entries();
        store.append(0, "hello").unwrap();
        store.append(1, "world").unwrap();
        assert_eq!(store.get(0).unwrap().as_deref(), Some("hello"));
        assert_eq!(store.get(1).unwrap().as_deref(), Some("world"));
        assert_eq!(store.get(2).unwrap(), None);
        assert!(store.modify(0, "hello").unwrap() == false);
        assert!(store.modify(0, "hi").unwrap());
        assert_eq!(store.get(0).unwrap().as_deref(), Some("hi"));
        assert_eq!(store.get(1).unwrap().as_deref(), Some("world"));
        assert!(store.append(1024, "x").is_err());
        let record = store.copy_source_record();
        assert_eq!(record.string_data.len(), MAX_GAMESTATE_CHARS);
        assert_eq!(record.data_count, store.copy_source_record().data_count);
        store.clear();
        assert_eq!(store.get(0).unwrap(), None);
    }

    #[test]
    fn command_history_window() {
        let mut history = Q3CommandHistory::new();
        assert_eq!(history.current_number(), 0);
        let mut command = zero_command();
        command.server_time = 42;
        assert_eq!(history.append(command), 1);
        assert_eq!(history.read(1).unwrap().unwrap().server_time, 42);
        assert!(history.read(2).is_err());
        for _ in 0..70 {
            history.append(command);
        }
        assert_eq!(history.current_number(), 71);
        assert_eq!(history.read(1).unwrap(), None);
        assert!(history.read(71).unwrap().is_some());
        history.restart();
        assert_eq!(history.current_number(), 71);
        history.clear();
        assert_eq!(history.current_number(), 0);
    }

    #[test]
    fn executor_handles_reliable_commands() {
        let mut store = ClientGameStateStorage::new();
        store.begin_entries();
        let mut executor = Q3ServerCommandExecutor::new();
        let outcome = executor.execute("cs 1 hello", &mut store, true).unwrap();
        assert_eq!(outcome.argv, Some(vec!["cs".to_string(), "1".to_string(), "hello".to_string()]));
        assert!(outcome.system_info);
        assert_eq!(store.get(1).unwrap().as_deref(), Some("hello"));
        let outcome = executor.execute("map_restart", &mut store, true).unwrap();
        assert!(outcome.map_restart);
        let outcome = executor.execute("clientLevelShot", &mut store, false).unwrap();
        assert_eq!(outcome.argv, None);
        assert!(!outcome.level_shot);
        let outcome = executor.execute("clientLevelShot", &mut store, true).unwrap();
        assert!(outcome.level_shot);
        assert!(executor.execute("disconnect bye", &mut store, true).is_err());
        let _ = executor.execute("bcs0 1 first", &mut store, true).unwrap();
        let outcome = executor.execute("bcs2 9 second", &mut store, true).unwrap();
        assert!(outcome.argv.is_some());
    }

    #[test]
    fn client_state_delivery_ledger() {
        let mut state = Q3ClientState::with_initial_entries(0, 10, &[(1, "info".to_string())]).unwrap();
        assert_eq!(state.generation(), 1);
        assert_eq!(state.client_number(), 0);
        assert!(state.receive_server_command(12, "cs 0 x".to_string()).is_err());
        state.receive_server_command(11, "cs 0 hello".to_string()).unwrap();
        assert_eq!(state.server_command_sequence(), 11);
        state
            .receive_snapshot(1, 11, 55)
            .unwrap();
        assert_eq!(state.snapshot_ping(1).unwrap(), Some(55));
        let (argv, effects) = state.get_server_command(11, true).unwrap();
        assert_eq!(argv, Some(vec!["cs".to_string(), "0".to_string(), "hello".to_string()]));
        assert!(effects.is_empty());
        assert_eq!(state.last_executed_server_command(), 11);
        assert!(state.get_server_command(12, true).is_err());
        state.retire();
        assert!(state.is_retired());
        assert!(state.get_server_command(11, true).is_err());
    }
}
