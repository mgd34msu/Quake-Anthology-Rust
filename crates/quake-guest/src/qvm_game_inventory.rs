// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game inventory binding.
//! Port of `src/compat/qvm/game-inventory.ts` (`qvmInventoryBinding`,
//! `qvmInventoryProjection`): canonical inventory borrows original
//! public-player words; the guest remains their sole storage owner.
//! The public profile resolves weapons through a bitfield at
//! `weapons_offset` and ammo counters at `ammo_offset + weapon * 4`;
//! the private profile routes through the declared item-storage
//! fields with a memory-backed access adapter.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_image::QvmImage;
use crate::qvm_item_storage::{
    read_qvm_item_storage, write_qvm_item_storage, InventoryEntry, ItemStorageAccess, QvmItemField,
    QvmItemStorage,
};

/// One public weapon definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicWeapon {
    pub weapon: i32,
    pub item: String,
    pub ammo: Option<String>,
}

/// Public inventory profile: field offsets into `playerState_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicInventoryProfile {
    pub weapons_offset: usize,
    pub ammo_offset: usize,
}

/// Read/write result for one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryViewEntry {
    pub item: String,
    pub count: i32,
    pub capacity: i32,
}

/// One projected word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryWord {
    pub address: usize,
    pub value: i32,
}

fn int32(value: i64) -> Result<i32, String> {
    if value < i32::MIN as i64 || value > i32::MAX as i64 {
        return Err("QVM inventory projection requires an int32 counter".to_string());
    }
    Ok(value as i32)
}

/// Public inventory binding over a located public player record.
pub struct PublicInventory<'a> {
    profile: PublicInventoryProfile,
    weapons: Vec<PublicWeapon>,
    client: i64,
    capacity: &'a dyn Fn(i32) -> i32,
}

impl<'a> PublicInventory<'a> {
    pub fn new(
        profile: PublicInventoryProfile,
        weapons: Vec<PublicWeapon>,
        client: i64,
        capacity: &'a dyn Fn(i32) -> i32,
    ) -> Result<Self, String> {
        for offset in [profile.weapons_offset, profile.ammo_offset] {
            if offset % 4 != 0 {
                return Err("QVM inventory fields require aligned source offsets".to_string());
            }
        }
        if profile.weapons_offset >= profile.ammo_offset
            && profile.weapons_offset < profile.ammo_offset + 64
        {
            return Err("QVM inventory weapon bits overlap ammo counters".to_string());
        }
        let mut slots: Vec<i32> = Vec::new();
        for definition in &weapons {
            if definition.weapon < 1 || definition.weapon >= 16 || slots.contains(&definition.weapon) {
                return Err("QVM inventory requires distinct public weapon slots".to_string());
            }
            slots.push(definition.weapon);
        }
        Ok(Self { profile, weapons, client, capacity })
    }

    fn view(&self, data: &GameDataView) -> Result<usize, String> {
        let base = data.public_player_bytes(self.client)?;
        let length = crate::qvm_player_record::qvm_player_state_bytes(data.abi_profile);
        if self.profile.weapons_offset + 4 > length || self.profile.ammo_offset + 64 > length {
            return Err("QVM inventory fields exceed the public player record".to_string());
        }
        Ok(base)
    }

    /// `read`: one entry per declared weapon/ammo item.
    pub fn read(&self, data: &GameDataView) -> Result<Vec<InventoryViewEntry>, String> {
        let base = self.view(data)?;
        let memory = data.memory();
        let weapons = memory.read_i32(base + self.profile.weapons_offset)?;
        let mut out = Vec::new();
        for definition in &self.weapons {
            out.push(InventoryViewEntry {
                item: definition.item.clone(),
                count: if (weapons & (1 << definition.weapon)) == 0 { 0 } else { 1 },
                capacity: 1,
            });
            if let Some(ammo) = &definition.ammo {
                out.push(InventoryViewEntry {
                    item: ammo.clone(),
                    count: memory.read_i32(base + self.profile.ammo_offset + (definition.weapon as usize) * 4)?,
                    capacity: (self.capacity)(definition.weapon),
                });
            }
        }
        Ok(out)
    }

    /// `write`: capacity must match; weapons toggled by bit,
    /// ammo written as signed counters.
    pub fn write(&mut self, data: &mut GameDataView, entry: &InventoryEntry) -> Result<(), String> {
        let base = self.view(data)?;
        let mut field: Option<(bool, i32)> = None;
        for definition in self.weapons.clone() {
            if definition.item == entry.item {
                field = Some((true, definition.weapon));
            }
            if definition.ammo.as_deref() == Some(entry.item.as_str()) {
                field = Some((false, definition.weapon));
            }
        }
        let (is_weapon, weapon) = field.ok_or_else(|| format!("QVM inventory did not admit {}", entry.item))?;
        if is_weapon {
            if (entry.count != 0 && entry.count != 1) || entry.capacity != 1 {
                return Err("QVM weapon ownership requires a zero or one stack".to_string());
            }
            let before = data.memory().read_i32(base + self.profile.weapons_offset)?;
            let bit = 1 << weapon;
            let value = if entry.count == 0 { before & !bit } else { before | bit };
            data
                .memory_mut()
                .write_i32(base + self.profile.weapons_offset, value)?;
        } else {
            let capacity = (self.capacity)(weapon);
            if entry.capacity != capacity {
                return Err("QVM inventory cannot change source capacity".to_string());
            }
            data
                .memory_mut()
                .write_i32(base + self.profile.ammo_offset + (weapon as usize) * 4, entry.count)?;
        }
        Ok(())
    }

    /// `qvmInventoryProjection`: borrowed source words without
    /// publishing temporary inventory as a committed grant.
    pub fn projection(&self, data: &GameDataView, item: &str, count: i32) -> Result<Vec<InventoryWord>, String> {
        let count = int32(count as i64)?;
        let base = self.view(data)?;
        let definition = self
            .weapons
            .iter()
            .find(|definition| definition.item == item || definition.ammo.as_deref() == Some(item))
            .ok_or_else(|| "Projected QVM item has no public inventory slot".to_string())?;
        if definition.item == item {
            if count != 0 && count != 1 {
                return Err("Projected QVM ownership requires zero or one".to_string());
            }
            let before = data.memory().read_i32(base + self.profile.weapons_offset)?;
            let mask = 1 << definition.weapon;
            let value = if count == 0 { before & !mask } else { before | mask };
            Ok(vec![InventoryWord { address: base + self.profile.weapons_offset, value }])
        } else {
            Ok(vec![InventoryWord {
                address: base + self.profile.ammo_offset + (definition.weapon as usize) * 4,
                value: count,
            }])
        }
    }
}

fn resolve_item_address(
    data: &GameDataView,
    entity_stride: usize,
    client_stride: usize,
    client: i64,
    field: &QvmItemField,
) -> Result<usize, String> {
    let base = match field.record.as_str() {
        "client" => data.client_view(client)?,
        "entity" => data.entity_view(client)?,
        _ => return Err("Private QVM inventory field exceeds its source record".to_string()),
    };
    let length = if field.record == "client" { client_stride } else { entity_stride };
    if field.offset < 0 || field.offset % 4 != 0 || (field.offset as usize) + 4 > length {
        return Err("Private QVM inventory field exceeds its source record".to_string());
    }
    Ok(base + field.offset as usize)
}

/// Memory-backed item-storage access for private profiles.
struct MemoryAccess<'a> {
    data: &'a GameDataView,
    entity_stride: usize,
    client_stride: usize,
    client: i64,
}

impl<'a> MemoryAccess<'a> {
    fn address(&self, field: &QvmItemField) -> Result<usize, String> {
        resolve_item_address(self.data, self.entity_stride, self.client_stride, self.client, field)
    }
}

impl<'a> ItemStorageAccess for MemoryAccess<'a> {
    fn read(&self, field: &QvmItemField) -> i32 {
        self.address(field)
            .and_then(|address| self.data.memory().read_i32(address))
            .unwrap_or(0)
    }

    fn global(&self, address: i32) -> i32 {
        self.data.memory().read_i32(address as usize).unwrap_or(0)
    }

    fn write(&mut self, _field: &QvmItemField, _value: i32) {
        unreachable!("Private QVM inventory read access is read-only")
    }
}

/// Mutable memory-backed access for private inventory writes.
struct MemoryAccessMut<'a> {
    data: &'a mut GameDataView,
    entity_stride: usize,
    client_stride: usize,
    client: i64,
}

impl<'a> ItemStorageAccess for MemoryAccessMut<'a> {
    fn read(&self, field: &QvmItemField) -> i32 {
        resolve_item_address(self.data, self.entity_stride, self.client_stride, self.client, field)
            .and_then(|address| self.data.memory().read_i32(address))
            .unwrap_or(0)
    }

    fn global(&self, address: i32) -> i32 {
        self.data.memory().read_i32(address as usize).unwrap_or(0)
    }

    fn write(&mut self, field: &QvmItemField, value: i32) {
        let address = resolve_item_address(self.data, self.entity_stride, self.client_stride, self.client, field).unwrap();
        self.data.memory_mut().write_i32(address, value).unwrap();
    }
}

/// Private inventory binding over declared item storage.
pub struct PrivateInventory {
    image: QvmImage,
    storage: Vec<QvmItemStorage>,
    entity_stride: usize,
    client_stride: usize,
}

impl PrivateInventory {
    pub fn new(
        image: QvmImage,
        storage: Vec<QvmItemStorage>,
        entity_stride: usize,
        client_stride: usize,
    ) -> Self {
        Self { image, storage, entity_stride, client_stride }
    }

    pub fn read(&self, data: &GameDataView, client: i64) -> Result<Vec<InventoryEntry>, String> {
        if data.entity_stride_bytes() != self.entity_stride
            || data.client_stride_bytes() != self.client_stride
        {
            return Err("Private QVM inventory source records changed".to_string());
        }
        let access = MemoryAccess {
            data,
            entity_stride: self.entity_stride,
            client_stride: self.client_stride,
            client,
        };
        let mut out: Vec<InventoryEntry> = Vec::new();
        for storage in &self.storage {
            out.extend(read_qvm_item_storage(&self.image, storage, &access)?);
        }
        Ok(out)
    }

    pub fn entry(
        &self,
        data: &GameDataView,
        client: i64,
        item: &str,
    ) -> Result<Option<InventoryEntry>, String> {
        Ok(self
            .read(data, client)?
            .into_iter()
            .find(|entry| entry.item == item))
    }

    pub fn write(
        &self,
        data: &mut GameDataView,
        client: i64,
        entry: &InventoryEntry,
    ) -> Result<(), String> {
        if data.entity_stride_bytes() != self.entity_stride
            || data.client_stride_bytes() != self.client_stride
        {
            return Err("Private QVM inventory source records changed".to_string());
        }
        let storage = self
            .storage
            .iter()
            .find(|storage| match storage {
                QvmItemStorage::Counter { item, .. } => item == &entry.item,
                QvmItemStorage::Bits { items, .. } => {
                    items.iter().any(|(name, _)| name == &entry.item)
                }
            })
            .ok_or_else(|| format!("QVM inventory did not admit {}", entry.item))?;
        let mut access = MemoryAccessMut {
            data,
            entity_stride: self.entity_stride,
            client_stride: self.client_stride,
            client,
        };
        write_qvm_item_storage(&self.image, storage, entry, &mut access)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;
    use crate::qvm_user_command::QvmAbiProfile;

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    #[test]
    fn public_inventory_bits_and_counters() {
        let mut data = data();
        let capacity = |_: i32| 100;
        let profile = PublicInventoryProfile { weapons_offset: 184, ammo_offset: 248 };
        let weapons = vec![
            PublicWeapon { weapon: 3, item: "rocket".to_string(), ammo: Some("rockets".to_string()) },
            PublicWeapon { weapon: 5, item: "rail".to_string(), ammo: None },
        ];
        let mut binding = PublicInventory::new(profile, weapons, 2, &capacity).unwrap();
        let base = data.public_player_bytes(2).unwrap();
        data.memory_mut().write_i32(base + 184, (1 << 3) | (1 << 5)).unwrap();
        data.memory_mut().write_i32(base + 248 + 3 * 4, 7).unwrap();
        let entries = binding.read(&data).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].count, 1);
        assert_eq!(entries[1].count, 7);
        assert_eq!(entries[1].capacity, 100);
        binding
            .write(&mut data, &InventoryEntry { item: "rocket".to_string(), count: 0, capacity: 1 })
            .unwrap();
        assert_eq!(data.memory().read_i32(base + 184).unwrap(), 1 << 5);
        binding
            .write(&mut data, &InventoryEntry { item: "rockets".to_string(), count: 12, capacity: 100 })
            .unwrap();
        assert_eq!(data.memory().read_i32(base + 248 + 12).unwrap(), 12);
        assert!(binding
            .write(&mut data, &InventoryEntry { item: "rail".to_string(), count: 2, capacity: 1 })
            .is_err());
        let words = binding.projection(&data, "rockets", 20).unwrap();
        assert_eq!(words, vec![InventoryWord { address: base + 248 + 12, value: 20 }]);
        let words = binding.projection(&data, "rocket", 1).unwrap();
        assert_eq!(words[0].value, (1 << 5) | (1 << 3));
        assert!(binding.projection(&data, "ghost", 1).is_err());
    }

    #[test]
    fn private_inventory_routes_storage_fields() {
        use crate::qvm_image::{QvmImage, QvmInstruction, QvmOpcode};
        use crate::qvm_item_storage::{QvmItemCapacity, QvmItemField, QvmItemStorage};
        let mut data = data();
        let image = QvmImage {
            instructions: vec![QvmInstruction { byte_offset: 0, opcode: QvmOpcode::Enter as u8, operand_width: 0, operand: 0 }],
            code_offset: 0,
            code_length: 10,
            initialized_data: vec![0u8; 4096],
            data_length: 4000,
            literal_length: 96,
            bss_length: 0,
            allocated_data_length: 1 << 20,
            data_mask: 0,
        };
        let binding = PrivateInventory::new(
            image,
            vec![
                QvmItemStorage::Counter {
                    field: QvmItemField { record: "client".to_string(), offset: 300 },
                    item: "rockets".to_string(),
                    capacity: QvmItemCapacity::Constant { value: 100 },
                },
                QvmItemStorage::Bits {
                    field: QvmItemField { record: "client".to_string(), offset: 304 },
                    private_mask: 0,
                    items: vec![("rocket".to_string(), 8)],
                },
            ],
            516,
            468,
        );
        let base = data.client_view(1).unwrap();
        data.memory_mut().write_i32(base + 300, 7).unwrap();
        data.memory_mut().write_i32(base + 304, 8).unwrap();
        let entries = binding.read(&data, 1).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], InventoryEntry { item: "rockets".to_string(), count: 7, capacity: 100 });
        assert_eq!(binding.entry(&data, 1, "rocket").unwrap().unwrap().count, 1);
        binding
            .write(&mut data, 1, &InventoryEntry { item: "rockets".to_string(), count: 9, capacity: 100 })
            .unwrap();
        assert_eq!(data.memory().read_i32(base + 300).unwrap(), 9);
        assert!(binding
            .write(&mut data, 1, &InventoryEntry { item: "rocket".to_string(), count: 2, capacity: 1 })
            .is_err());
    }
}
