// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game-data memory views.
//! Port of `src/compat/qvm/game-data.ts` (`QvmGameData`): borrows the
//! module allocation, interpreted or native, and exposes entity /
//! client / public-player views plus player-state copies. Relocation
//! changes table descriptors, not existing pointers.

use crate::qvm_game_memory::GameMemory;
use crate::qvm_player_record::{
    qvm_player_state_bytes, read_qvm_player_state, write_qvm_player_state, QvmPlayerState,
};
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;

/// `QvmGameDataState` in `game-data.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QvmGameDataState {
    pub entities_word: i32,
    pub num_entities: i32,
    pub entity_stride: i32,
    pub clients_word: i32,
    pub client_stride: i32,
}

fn int32(value: i64) -> Result<(), String> {
    if value < -0x8000_0000 || value > 0x7fff_ffff {
        return Err("Game-data indexes and strides require signed 32-bit words".to_string());
    }
    Ok(())
}

/// Memory-backed game-data table.
pub struct GameDataView {
    memory: GameMemory,
    pub abi_profile: QvmAbiProfile,
    entities: Option<usize>,
    entity_stride: usize,
    count: usize,
    clients: Option<usize>,
    client_stride: usize,
    client_count: usize,
}

impl GameDataView {
    pub fn new(memory: GameMemory, abi_profile: QvmAbiProfile) -> Self {
        Self {
            memory,
            abi_profile,
            entities: None,
            entity_stride: 0,
            count: 0,
            clients: None,
            client_stride: 0,
            client_count: 64,
        }
    }

    pub fn memory(&self) -> &GameMemory {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut GameMemory {
        &mut self.memory
    }

    /// Native Q3 reserves at most MAX_CLIENTS player slots; the
    /// server may narrow it.
    pub fn set_client_count(&mut self, count: i64) -> Result<(), String> {
        if count < 1 || count > 64 {
            return Err("Q3 client count must be within 1..64".to_string());
        }
        self.client_count = count as usize;
        Ok(())
    }

    pub fn num_clients(&self) -> usize {
        self.client_count
    }

    pub fn num_entities(&self) -> usize {
        self.count
    }

    pub fn entity_stride_bytes(&self) -> usize {
        self.entity_stride
    }

    pub fn client_stride_bytes(&self) -> usize {
        self.client_stride
    }

    pub fn checkpoint(&self) -> QvmGameDataState {
        QvmGameDataState {
            entities_word: self.memory.pointer_word(self.entities),
            num_entities: self.count as i32,
            entity_stride: self.entity_stride as i32,
            clients_word: self.memory.pointer_word(self.clients),
            client_stride: self.client_stride as i32,
        }
    }

    pub fn restore(&mut self, state: QvmGameDataState) -> Result<(), String> {
        if state.entities_word == 0
            && state.clients_word == 0
            && state.num_entities == 0
            && state.entity_stride == 0
            && state.client_stride == 0
        {
            self.clear();
            return Ok(());
        }
        self.locate(
            state.entities_word,
            state.num_entities as i64,
            state.entity_stride as i64,
            state.clients_word,
            state.client_stride as i64,
        )
    }

    /// `SV_LocateGameData` (guest `sv_game.c`).
    pub fn locate(
        &mut self,
        entities_word: i32,
        num_entities: i64,
        entity_stride: i64,
        clients_word: i32,
        client_stride: i64,
    ) -> Result<(), String> {
        let entities = self.memory.address(entities_word)?;
        let clients = self.memory.address(clients_word)?;
        int32(num_entities)?;
        int32(entity_stride)?;
        int32(client_stride)?;
        if num_entities < 0 || num_entities > 1024 {
            return Err("Q3 wire entity capacity is 1024 slots".to_string());
        }
        let stride_check = |value: i64, minimum: usize| -> Result<(), String> {
            if (value as usize) < minimum || value % 4 != 0 {
                return Err("Game-data stride is undersized or unaligned".to_string());
            }
            Ok(())
        };
        stride_check(entity_stride, qvm_shared_entity_bytes(self.abi_profile))?;
        stride_check(client_stride, qvm_player_state_bytes(self.abi_profile))?;
        match (entities, clients) {
            (Some(entities), Some(clients))
                if entities % 4 == 0 && clients % 4 == 0 =>
            {
                self.memory.view_at(entities, (num_entities * entity_stride) as usize)?;
                self.memory.view_at(clients, client_stride as usize)?;
                self.entities = Some(entities);
                self.entity_stride = entity_stride as usize;
                self.count = num_entities as usize;
                self.clients = Some(clients);
                self.client_stride = client_stride as usize;
                Ok(())
            }
            _ => Err("Game-data tables require aligned nonnull pointers".to_string()),
        }
    }

    pub fn clear(&mut self) {
        self.entities = None;
        self.clients = None;
        self.entity_stride = 0;
        self.client_stride = 0;
        self.count = 0;
    }

    fn indexed(&self, base: Option<usize>, stride: usize, number: i64) -> Result<usize, String> {
        let base = base.ok_or_else(|| "Game-data table has a null source pointer".to_string())?;
        int32(number)?;
        let displacement = stride as i64 * number;
        int32(displacement)?;
        let offset = base as i64 + displacement;
        if offset < 0 || offset > 0xffff_ffff {
            return Err(
                "Game-data pointer arithmetic leaves the guest allocation".to_string(),
            );
        }
        Ok(offset as usize)
    }

    pub fn entity_offset(&self, number: i64) -> Result<usize, String> {
        if number < 0 || (number as usize) >= self.count {
            return Err("Entity slot is outside located game data".to_string());
        }
        self.indexed(self.entities, self.entity_stride, number)
    }

    pub fn client_offset(&self, number: i64) -> Result<usize, String> {
        if number < 0 || (number as usize) >= self.client_count {
            return Err("Client slot is outside configured game data".to_string());
        }
        let offset = self.indexed(self.clients, self.client_stride, number)?;
        self.memory.view_at(offset, self.client_stride)?;
        Ok(offset)
    }

    /// `SV_GentityNum`.
    pub fn number_from_pointer(&self, word: i32) -> Result<i64, String> {
        let offset = self.memory.address(word)?;
        let base = self.entities.ok_or_else(|| {
            "Entity numbering requires nonnull source pointers".to_string()
        })?;
        let Some(offset) = offset else {
            return Err("Entity numbering requires nonnull source pointers".to_string());
        };
        if self.entity_stride == 0 {
            return Err("Entity numbering requires a nonzero source stride".to_string());
        }
        if offset < base {
            return Err("Entity slot is outside located game data".to_string());
        }
        let number = ((offset - base) / self.entity_stride) as i64;
        self.entity_offset(number)?;
        Ok(number)
    }

    pub fn entity_view(&self, number: i64) -> Result<usize, String> {
        let offset = self.entity_offset(number)?;
        self.memory.view_at(offset, self.entity_stride)?;
        Ok(offset)
    }

    pub fn client_view(&self, number: i64) -> Result<usize, String> {
        self.client_offset(number)
    }

    pub fn public_entity_bytes(&self, number: i64) -> Result<usize, String> {
        let offset = self.entity_offset(number)?;
        self.memory.view_at(offset, qvm_shared_entity_bytes(self.abi_profile))?;
        Ok(offset)
    }

    pub fn public_player_bytes(&self, number: i64) -> Result<usize, String> {
        let offset = self.client_offset(number)?;
        self.memory
            .view_at(offset, qvm_player_state_bytes(self.abi_profile))?;
        Ok(offset)
    }

    pub fn copy_player_state(&self, number: i64) -> Result<QvmPlayerState, String> {
        let offset = self.client_offset(number)?;
        let bytes = qvm_player_state_bytes(self.abi_profile);
        let view = self.memory.copy_bytes(offset, bytes)?;
        read_qvm_player_state(&view, self.abi_profile)
    }

    pub fn write_player_state(&mut self, number: i64, state: &QvmPlayerState) -> Result<(), String> {
        let offset = self.client_offset(number)?;
        let bytes = qvm_player_state_bytes(self.abi_profile);
        let mut view = self.memory.copy_bytes(offset, bytes)?;
        write_qvm_player_state(&mut view, state, self.abi_profile, true, false)?;
        self.memory.write_bytes(offset, &view)?;
        Ok(())
    }

    fn ping_offset(&self) -> usize {
        match self.abi_profile {
            QvmAbiProfile::Modern => 452,
            QvmAbiProfile::LegacyBase => 440,
        }
    }

    pub fn player_ping(&self, number: i64) -> Result<i32, String> {
        self.memory.read_i32(self.client_offset(number)? + self.ping_offset())
    }

    pub fn set_player_ping(&mut self, number: i64, ping: i32) -> Result<(), String> {
        let offset = self.client_offset(number)?;
        self.memory.write_i32(offset + self.ping_offset(), ping)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_memory::QvmMemory;

    fn view() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    #[test]
    fn locate_checkpoint_and_views() {
        let mut data = view();
        assert_eq!(data.num_entities(), 100);
        assert_eq!(data.entity_offset(5).unwrap(), 1024 + 5 * 516);
        assert_eq!(data.number_from_pointer((1024 + 4 * 516) as i32).unwrap(), 4);
        assert!(data.entity_offset(100).is_err());
        assert!(data.client_offset(64).is_err());
        assert!(data.locate(1023, 100, 516, 60000, 468).is_err());
        let state = data.checkpoint();
        assert_eq!(state.entities_word, 1024);
        assert_eq!(state.clients_word, 60000);
        data.clear();
        assert_eq!(data.num_entities(), 0);
        data.restore(state).unwrap();
        assert_eq!(data.num_entities(), 100);
        assert!(data.set_client_count(65).is_err());
        data.set_client_count(32).unwrap();
        assert!(data.client_offset(32).is_err());
    }

    #[test]
    fn player_state_and_ping_round_trip() {
        let mut data = view();
        data.set_player_ping(3, 42).unwrap();
        assert_eq!(data.player_ping(3).unwrap(), 42);
        let mut state = data.copy_player_state(3).unwrap();
        state.ping_milliseconds = 77;
        state.stats[2] = 99;
        data.write_player_state(3, &state).unwrap();
        let again = data.copy_player_state(3).unwrap();
        assert_eq!(again.stats[2], 99);
        assert_eq!(again.ping_milliseconds, 77);
    }
}
