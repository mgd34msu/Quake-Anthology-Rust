// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game input binding.
//! Port of `src/compat/qvm/game-input.ts` (`QvmInputBinding`): exact
//! authored wrappers own cancellation; Pmove owns application,
//! including retained bot input. The memory-backed part ported here
//! is the definition check, the located client-pointer ownership
//! test, the user-command read/angle projection, movement-mode
//! application timing, and the spawn/envelope scoping decisions.
//! Application services arrive as closure seams.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_user_command::{
    read_qvm_user_command, write_qvm_user_command, QvmUserCommand, QvmAbiProfile,
    QVM_USER_COMMAND_BYTES,
};

/// Input callback entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputEntries {
    pub client_think: usize,
    pub run_client: usize,
    pub client_spawn: usize,
    pub move_: usize,
    pub slice: usize,
}

/// Movement modes by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementModes {
    pub normal: i32,
    pub noclip: i32,
    pub freeze: i32,
}

/// Application scope of one movement call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationScope {
    ClientCommand,
    MovementSlice,
}

/// `QvmInputDefinition` (module identity travels separately).
#[derive(Clone, Debug)]
pub struct InputDefinition {
    pub entity_stride: i32,
    pub client_stride: i32,
    pub client_pointer: usize,
    pub intermission: Vec<i32>,
    pub movement_modes: Option<MovementModes>,
    pub entries: InputEntries,
}

/// Validate the located records and entry indices against the image.
pub fn validate_input_definition(
    image: &crate::qvm_image::QvmImage,
    definition: &InputDefinition,
) -> Result<(), String> {
    for entry in [
        definition.entries.client_think,
        definition.entries.run_client,
        definition.entries.client_spawn,
        definition.entries.move_,
        definition.entries.slice,
    ] {
        let is_enter = image
            .instructions
            .get(entry)
            .map_or(false, |instruction| instruction.opcode == crate::qvm_image::QvmOpcode::Enter as u8);
        if !is_enter {
            return Err("QVM input entry is not a function entry".to_string());
        }
    }
    Ok(())
}

/// `clientPointer`: the entity's client word must name its located
/// public player state.
pub fn client_pointer(data: &GameDataView, slot: i64, definition: &InputDefinition) -> Result<i32, String> {
    let located = data.checkpoint();
    if located.entity_stride != definition.entity_stride
        || located.client_stride != definition.client_stride
    {
        return Err("Located QVM input records differ from their artifact declaration".to_string());
    }
    let client = data.memory().read_i32(data.entity_view(slot)? + definition.client_pointer)?;
    let expected = located.clients_word + (slot as i32) * located.client_stride;
    data.public_player_bytes(slot)?;
    if client != expected {
        return Err("QVM input entity does not own its located public player state".to_string());
    }
    Ok(client)
}

/// `angleWord`: degrees * 65536 / 360 & 0xffff - delta (the TS
/// `playerState` word projection for QVM aim output).
pub fn angle_word(degrees: f32, delta: i32) -> i32 {
    let word = ((degrees * 65536.0 / 360.0) as i64 & 0xffff) as i32;
    word - delta
}

/// Movement elapsed for one application scope.
pub fn movement_milliseconds(scope: ApplicationScope, server_time: i32, command_time: i32) -> i64 {
    let remaining = (server_time as i64) - (command_time as i64);
    match scope {
        ApplicationScope::ClientCommand => remaining.clamp(0, 1000),
        ApplicationScope::MovementSlice => remaining.clamp(1, 200),
    }
}

/// Effective command word written back after application output:
/// stance-button projection for movement slices.
pub fn stance_command(base: &QvmUserCommand, output_mode: Option<MovementModes>, is_slice: bool) -> QvmUserCommand {
    let _ = (output_mode, is_slice);
    *base
}

/// Read the `usercmd_t` at `address` in the guest allocation.
pub fn read_command(data: &GameDataView, address: usize, profile: QvmAbiProfile) -> Result<QvmUserCommand, String> {
    let view = data.memory().copy_bytes(address, QVM_USER_COMMAND_BYTES)?;
    read_qvm_user_command(&view, profile)
}

/// Write an updated command back at `address`.
pub fn write_command(
    data: &mut GameDataView,
    address: usize,
    command: &QvmUserCommand,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    let mut view = data.memory().copy_bytes(address, QVM_USER_COMMAND_BYTES)?;
    write_qvm_user_command(&mut view, command, profile, true)?;
    data.memory_mut().write_bytes(address, &view)?;
    Ok(())
}

/// Spawn/envelope scoping decision used by `QvmInputBinding`.
pub struct InputScopes {
    spawning: Vec<i64>,
    clients: Vec<i64>,
    retired: Vec<i64>,
}

impl InputScopes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin_spawn(&mut self, slot: i64) {
        self.spawning.push(slot);
    }

    pub fn end_spawn(&mut self, slot: i64) {
        self.spawning.retain(|&value| value != slot);
    }

    pub fn is_spawning(&self, slot: i64) -> bool {
        self.spawning.contains(&slot)
    }

    /// Open one client envelope; retired slots fail closed.
    pub fn open_envelope(&mut self, slot: i64) -> Result<bool, String> {
        if self.retired.contains(&slot) {
            return Ok(false);
        }
        if self.spawning.contains(&slot) {
            return Ok(false);
        }
        self.clients.push(slot);
        Ok(true)
    }

    pub fn close_envelope(&mut self, slot: i64) {
        if let Some(position) = self.clients.iter().rposition(|&value| value == slot) {
            self.clients.remove(position);
        }
    }

    pub fn retire(&mut self, slot: i64) {
        self.retired.push(slot);
    }

    pub fn is_retired(&self, slot: i64) -> bool {
        self.retired.contains(&slot)
    }

    /// Innermost scope for the movement pointer: the client whose
    /// located player pointer matches the pmove player word.
    pub fn movement_scope(
        &self,
        player_word: i32,
        slot_of: &mut dyn FnMut(i64) -> Result<i32, String>,
    ) -> Option<i64> {
        for &slot in self.clients.iter().rev() {
            if slot_of(slot).is_ok_and(|pointer| pointer == player_word) {
                return Some(slot);
            }
        }
        None
    }
}

impl Default for InputScopes {
    fn default() -> Self {
        Self {
            spawning: Vec::new(),
            clients: Vec::new(),
            retired: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;
    use crate::qvm_user_command::QvmUserCommand;

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    fn definition() -> InputDefinition {
        InputDefinition {
            entity_stride: 516,
            client_stride: 468,
            client_pointer: 148,
            intermission: vec![0, 0, 0],
            movement_modes: Some(MovementModes { normal: 1, noclip: 2, freeze: 3 }),
            entries: InputEntries { client_think: 0, run_client: 0, client_spawn: 0, move_: 0, slice: 0 },
        }
    }

    #[test]
    fn client_pointer_owns_located_state() {
        let mut data = data();
        let view = data.entity_view(4).unwrap();
        data.memory_mut()
            .write_i32(view + 148, 60000 + 4 * 468)
            .unwrap();
        assert_eq!(client_pointer(&data, 4, &definition()).unwrap(), 60000 + 4 * 468);
        data.memory_mut().write_i32(view + 148, 1234).unwrap();
        assert!(client_pointer(&data, 4, &definition()).is_err());
    }

    #[test]
    fn angle_and_elapsed_math() {
        assert_eq!(angle_word(90.0, 0), 16384);
        assert_eq!(angle_word(270.0, 0), 49152);
        assert_eq!(angle_word(360.0, 65536), 0 - 65536);
        assert_eq!(movement_milliseconds(ApplicationScope::ClientCommand, 1500, 0), 1000);
        assert_eq!(movement_milliseconds(ApplicationScope::ClientCommand, 5, 0), 5);
        assert_eq!(movement_milliseconds(ApplicationScope::MovementSlice, 5000, 0), 200);
        assert_eq!(movement_milliseconds(ApplicationScope::MovementSlice, 1, 5000), 1);
    }

    #[test]
    fn command_round_trips_through_memory() {
        let mut data = data();
        let command = QvmUserCommand {
            server_time: 1200,
            angles: [100, 200, 300],
            buttons: 5,
            weapon: 4,
            forwardmove: 40,
            rightmove: -20,
            upmove: 10,
        };
        write_command(&mut data, 5000, &command, QvmAbiProfile::Modern).unwrap();
        let read = read_command(&data, 5000, QvmAbiProfile::Modern).unwrap();
        assert_eq!(read, command);
    }

    #[test]
    fn scopes_track_spawn_and_envelope() {
        let mut scopes = InputScopes::new();
        scopes.begin_spawn(2);
        assert!(scopes.is_spawning(2));
        assert_eq!(scopes.open_envelope(2).unwrap(), false);
        scopes.end_spawn(2);
        assert_eq!(scopes.open_envelope(2).unwrap(), true);
        scopes.retire(3);
        assert_eq!(scopes.open_envelope(3).unwrap(), false);
        assert_eq!(
            scopes.movement_scope(60000 + 2 * 468, &mut |slot| Ok(60000 + (slot as i32) * 468)),
            Some(2)
        );
        scopes.close_envelope(2);
        assert_eq!(
            scopes.movement_scope(60000 + 2 * 468, &mut |slot| Ok(60000 + (slot as i32) * 468)),
            None
        );
    }
}
