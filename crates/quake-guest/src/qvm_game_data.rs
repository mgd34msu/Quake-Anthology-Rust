// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game-data table bookkeeping.
//! Port of the address/stride/count logic in
//! `src/compat/qvm/game-data.ts` (`QvmGameData`); the memory-views
//! stay host-bound on `Q3GameMemory`.

use crate::qvm_player_record::qvm_player_state_bytes;
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;

/// `QvmGameDataState` in `src/compat/qvm/game-data.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QvmGameDataState {
    pub entities_word: u32,
    pub num_entities: i32,
    pub entity_stride: i32,
    pub clients_word: u32,
    pub client_stride: i32,
}

/// `QvmGameData` table descriptor.
#[derive(Clone, Debug)]
pub struct QvmGameData {
    pub entities: Option<u64>,
    pub entity_stride: usize,
    pub count: usize,
    pub clients: Option<u64>,
    pub client_stride: usize,
    pub client_count: usize,
}

fn int32(value: i64) -> Result<(), String> {
    if value < -0x8000_0000 || value > 0x7fff_ffff {
        return Err("Game-data indexes and strides require signed 32-bit words".to_string());
    }
    Ok(())
}

impl Default for QvmGameData {
    fn default() -> Self {
        Self::new()
    }
}

impl QvmGameData {
    pub fn new() -> Self {
        Self {
            entities: None,
            entity_stride: 0,
            count: 0,
            clients: None,
            client_stride: 0,
            client_count: 64,
        }
    }

    /// `setClientCount`: native Q3 reserves at most MAX_CLIENTS
    /// player slots; the server may narrow it.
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

    /// `checkpoint`.
    pub fn checkpoint(&self, pointer_word: &impl Fn(Option<u64>) -> u32) -> QvmGameDataState {
        QvmGameDataState {
            entities_word: pointer_word(self.entities),
            num_entities: self.count as i32,
            entity_stride: self.entity_stride as i32,
            clients_word: pointer_word(self.clients),
            client_stride: self.client_stride as i32,
        }
    }

    /// `restore`.
    pub fn restore(
        &mut self,
        state: &QvmGameDataState,
        abi_profile: QvmAbiProfile,
    ) -> Result<(), String> {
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
            state.entities_word as u64,
            state.num_entities as i64,
            state.entity_stride as i64,
            state.clients_word as u64,
            state.client_stride as i64,
            abi_profile,
        )
    }

    /// `locate`.
    pub fn locate(
        &mut self,
        entities_word: u64,
        num_entities: i64,
        entity_stride: i64,
        clients_word: u64,
        client_stride: i64,
        abi_profile: QvmAbiProfile,
    ) -> Result<(), String> {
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
        stride_check(entity_stride, qvm_shared_entity_bytes(abi_profile))?;
        stride_check(client_stride, qvm_player_state_bytes(abi_profile))?;
        if entities_word == 0
            || clients_word == 0
            || entities_word % 4 != 0
            || clients_word % 4 != 0
        {
            return Err("Game-data tables require aligned nonnull pointers".to_string());
        }
        self.entities = Some(entities_word);
        self.entity_stride = entity_stride as usize;
        self.count = num_entities as usize;
        self.clients = Some(clients_word);
        self.client_stride = client_stride as usize;
        Ok(())
    }

    pub fn clear(&mut self) {
        self.entities = None;
        self.clients = None;
        self.entity_stride = 0;
        self.client_stride = 0;
        self.count = 0;
    }

    /// `entityOffset`.
    pub fn entity_offset(&self, number: i64) -> Result<u64, String> {
        if number < 0 || (number as usize) >= self.count {
            return Err("Entity slot is outside located game data".to_string());
        }
        self.indexed(self.entities, self.entity_stride, number)
    }

    /// `clientOffset`.
    pub fn client_offset(&self, number: i64) -> Result<u64, String> {
        if number < 0 || (number as usize) >= self.client_count {
            return Err("Client slot is outside configured game data".to_string());
        }
        self.indexed(self.clients, self.client_stride, number)
    }

    /// `indexed`.
    fn indexed(&self, base: Option<u64>, stride: usize, number: i64) -> Result<u64, String> {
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
        Ok(offset as u64)
    }

    /// `numberFromPointer`.
    pub fn number_from_pointer(&self, offset: u64) -> Result<i64, String> {
        let base = self.entities.ok_or_else(|| {
            "Entity numbering requires nonnull source pointers".to_string()
        })?;
        if self.entity_stride == 0 {
            return Err("Entity numbering requires a nonzero source stride".to_string());
        }
        if offset < base {
            return Err("Entity slot is outside located game data".to_string());
        }
        let number = (offset - base) / self.entity_stride as u64;
        let number = number as i64;
        self.entity_offset(number)?;
        Ok(number)
    }

    /// Ping field offset within a client record
    /// (`playerPing`/`setPlayerPing`).
    pub fn ping_offset(abi_profile: QvmAbiProfile) -> usize {
        match abi_profile {
            QvmAbiProfile::Modern => 452,
            QvmAbiProfile::LegacyBase => 440,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_bookkeeping() {
        let mut data = QvmGameData::new();
        assert_eq!(data.num_clients(), 64);
        assert!(data.set_client_count(65).is_err());
        data.set_client_count(32).unwrap();
        assert_eq!(data.num_clients(), 32);
        data.locate(1024, 100, 516, 90000, 468, QvmAbiProfile::Modern)
            .unwrap();
        assert_eq!(data.num_entities(), 100);
        assert_eq!(data.entity_offset(5).unwrap(), 1024 + 5 * 516);
        assert!(data.entity_offset(100).is_err());
        assert_eq!(data.number_from_pointer(1024 + 4 * 516).unwrap(), 4);
        assert!(data.locate(1023, 100, 516, 90000, 468, QvmAbiProfile::Modern).is_err());
        assert!(data.locate(1024, 1025, 516, 90000, 468, QvmAbiProfile::Modern).is_err());
        assert_eq!(QvmGameData::ping_offset(QvmAbiProfile::Modern), 452);
        assert_eq!(QvmGameData::ping_offset(QvmAbiProfile::LegacyBase), 440);
        data.clear();
        assert_eq!(data.num_entities(), 0);
    }
}
