// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod item table catalog.
//! Port of `src/compat/qvm/item-catalog.ts` (`parseQvmItemLayout`,
//! `readQvmItemRecords`, `readQvmItemCatalog`): the mod-private item table
//! layout declared in config, and the record reader over module data.
//! The live `QvmMemory`-backed catalog class stays host-bound.

use serde_json::Value;

/// `QvmItemLayout`: offsets describe the mod's private item table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmItemLayout {
    pub address: QvmTablePointer,
    pub count: QvmTableCount,
    pub live_source: bool,
    pub stride: usize,
    pub fields: ItemFields,
    pub weapon_type: i32,
    pub ammo_type: i32,
}

/// Table pointer: immediate or read through a global word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmTablePointer {
    Immediate(i32),
    Global(i32),
}

/// Table count: immediate or read through a global word with a maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmTableCount {
    Immediate(i32),
    Global { global: i32, maximum: i32 },
}

/// Record field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemFields {
    pub class_name: usize,
    pub pickup_name: usize,
    pub type_offset: usize,
    pub tag: usize,
}

/// `QvmCatalogItem`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCatalogItem {
    pub class_name: String,
    pub pickup_name: String,
    pub type_id: i32,
    pub tag: i32,
}

/// `QvmCatalogRecord`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCatalogRecord {
    pub item: QvmCatalogItem,
    pub index: i32,
    pub address: usize,
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("missing field {name}"))
}

fn integer(value: &Value, minimum: i64) -> Result<i64, String> {
    match value {
        Value::Number(number) => {
            let n = number.as_i64().ok_or_else(|| "expected integer".to_string())?;
            if n < minimum {
                return Err(format!("integer {n} below minimum {minimum}"));
            }
            Ok(n)
        }
        _ => Err("expected integer".to_string()),
    }
}

/// `parseQvmItemLayout`: config-declared item table layout.
pub fn parse_qvm_item_layout(config: &Value) -> Result<QvmItemLayout, String> {
    let fields = field(config, "fields")?;
    let stride = integer(field(config, "stride")?, 4)?;
    let offset = |name: &str| -> Result<usize, String> {
        let value = integer(field(fields, name)?, 0)? as usize;
        if value % 4 != 0 || value + 4 > stride as usize {
            return Err("item field exceeds its record or is unaligned".to_string());
        }
        Ok(value)
    };
    let address_value = field(config, "address")?;
    let address = match address_value {
        Value::Number(_) => QvmTablePointer::Immediate(integer(address_value, 4)? as i32),
        Value::Object(_) => QvmTablePointer::Global(integer(field(address_value, "global")?, 0)? as i32),
        _ => return Err("invalid item table layout".to_string()),
    };
    let count_value = field(config, "count")?;
    let count = match count_value {
        Value::Number(_) => QvmTableCount::Immediate(integer(count_value, 1)? as i32),
        Value::Object(_) => QvmTableCount::Global {
            global: integer(field(count_value, "global")?, 0)? as i32,
            maximum: integer(field(count_value, "maximum")?, 1)? as i32,
        },
        _ => return Err("invalid item table layout".to_string()),
    };
    let live_source = match field(config, "source") {
        Ok(Value::String(text)) if text == "live" => true,
        Ok(_) => return Err("invalid item table layout".to_string()),
        Err(_) => false,
    };
    let layout = QvmItemLayout {
        address,
        count,
        live_source,
        stride: stride as usize,
        fields: ItemFields {
            class_name: offset("className")?,
            pickup_name: offset("pickupName")?,
            type_offset: offset("type")?,
            tag: offset("tag")?,
        },
        weapon_type: integer(field(config, "weaponType")?, 0)? as i32,
        ammo_type: integer(field(config, "ammoType")?, 0)? as i32,
    };
    let address_ok = match layout.address {
        QvmTablePointer::Immediate(value) => value % 4 == 0,
        QvmTablePointer::Global(_) => true,
    };
    let count_ok = match layout.count {
        QvmTableCount::Immediate(_) => true,
        QvmTableCount::Global { global, .. } => global % 4 == 0,
    };
    if !address_ok || !count_ok || layout.stride % 4 != 0 || layout.weapon_type == layout.ammo_type {
        return Err("invalid item table layout".to_string());
    }
    if !layout.live_source
        && (!matches!(layout.address, QvmTablePointer::Immediate(_))
            || !matches!(layout.count, QvmTableCount::Immediate(_)))
    {
        return Err("runtime item table locations require live source storage".to_string());
    }
    Ok(layout)
}

fn global_word(data: &[u8], address: i32) -> Result<i32, String> {
    let address = address as usize;
    if (address % 4) != 0 || address + 4 > data.len() {
        return Err("QVM item table locator exceeds module data".to_string());
    }
    Ok(i32::from_le_bytes(data[address..address + 4].try_into().unwrap()))
}

fn table_pointers(data: &[u8], layout: &QvmItemLayout) -> Result<(usize, usize), String> {
    let table = match layout.address {
        QvmTablePointer::Immediate(value) => value,
        QvmTablePointer::Global(global) => global_word(data, global)?,
    } as usize;
    let count = match layout.count {
        QvmTableCount::Immediate(value) => value,
        QvmTableCount::Global { global, maximum } => {
            let count = global_word(data, global)?;
            if count > maximum {
                return Err("QVM item table exceeds initialized or live module data".to_string());
            }
            count
        }
    };
    if table % 4 != 0 || (count > 0 && table == 0) {
        return Err("QVM item table exceeds initialized or live module data".to_string());
    }
    let end = table
        .checked_add((count as usize) * layout.stride)
        .ok_or("QVM item table exceeds initialized or live module data")?;
    if end > data.len() {
        return Err("QVM item table exceeds initialized or live module data".to_string());
    }
    Ok((table, count as usize))
}

fn read_cstring(data: &[u8], pointer: i32) -> Result<String, String> {
    if pointer <= 0 || (pointer as usize) >= data.len() {
        return Err("QVM item string is outside initialized module data".to_string());
    }
    let start = pointer as usize;
    let end = data[start..]
        .iter()
        .position(|&byte| byte == 0)
        .map(|offset| start + offset)
        .ok_or("QVM item string is unterminated")?;
    Ok(String::from_utf8_lossy(&data[start..end]).into_owned())
}

/// `readQvmItemRecords`: read the item table from module data.
/// When `types` is given, only records of those types are returned
/// (records with a null class name are always skipped).
pub fn read_qvm_item_records(
    data: &[u8],
    layout: &QvmItemLayout,
    types: Option<&std::collections::HashSet<i32>>,
) -> Result<Vec<QvmCatalogRecord>, String> {
    let (table, count) = table_pointers(data, layout)?;
    let word = |address: usize| -> i32 { i32::from_le_bytes(data[address..address + 4].try_into().unwrap()) };
    let mut records = Vec::new();
    for index in 0..count {
        let address = table + index * layout.stride;
        if word(address + layout.fields.class_name) == 0 {
            continue;
        }
        let type_id = word(address + layout.fields.type_offset);
        if let Some(filter) = types {
            if !filter.contains(&type_id) {
                continue;
            }
        }
        let class_name = read_cstring(data, word(address + layout.fields.class_name))?;
        let pickup_name = read_cstring(data, word(address + layout.fields.pickup_name))?;
        if class_name.is_empty() || pickup_name.is_empty() {
            return Err("QVM item has no source name".to_string());
        }
        records.push(QvmCatalogRecord {
            item: QvmCatalogItem {
                class_name,
                pickup_name,
                type_id,
                tag: word(address + layout.fields.tag),
            },
            index: index as i32,
            address,
        });
    }
    Ok(records)
}

/// `readQvmItemCatalog`: weapon/ammo view of the table.
pub fn read_qvm_item_catalog(
    data: &[u8],
    layout: &QvmItemLayout,
    private_inventory: bool,
) -> Result<Vec<QvmCatalogItem>, String> {
    let mut filter = std::collections::HashSet::new();
    filter.insert(layout.weapon_type);
    filter.insert(layout.ammo_type);
    let records = read_qvm_item_records(data, layout, Some(&filter))?;
    let mut items = Vec::with_capacity(records.len());
    for record in records {
        let item = record.item;
        if item.tag < 1 || (!private_inventory && item.tag > 15) {
            return Err("QVM item cannot be represented by its public weapon/ammo state".to_string());
        }
        items.push(item);
    }
    Ok(items)
}


// -----------------------------------------------------------------
// LIVE LAYER: QvmSourceItemCatalog (compat/qvm/item-catalog.ts live
// wrapper). Host seam is QvmMemory (genuinely host-shaped guest memory).
// Reset/records/close are live: read-through cache, write observation
// invalidation, closed guard, lazy live-source selection.
// -----------------------------------------------------------------

use crate::qvm_memory::{QvmCommittedWrite, QvmMemory, QvmWriteRange};
use std::collections::HashSet as _HashSetCat;

/// Live item catalog over guest memory.
pub struct QvmSourceItemCatalogLive {
    pub layout: QvmItemLayout,
    pub memory: QvmMemory,
    pub initialized: Vec<u8>,
    cached: Option<Vec<QvmCatalogRecord>>,
    watched: Vec<QvmWriteRange>,
    closed: bool,
}

impl QvmSourceItemCatalogLive {
    pub fn new(layout: QvmItemLayout, memory: QvmMemory, initialized: Vec<u8>) -> Self {
        Self { layout, memory, initialized, cached: None, watched: Vec::new(), closed: false }
    }
    /// `reset`: drop observation, clear cache (mirrors TS exactly).
    pub fn reset(&mut self) {
        self.watched.clear();
        self.cached = None;
    }
    /// `records`: cached read; installs write observation for live source.
    pub fn records(&mut self) -> Result<&[QvmCatalogRecord], String> {
        if self.closed { return Err("QVM item catalog owner is retired".to_string()); }
        if self.cached.is_some() {
            return Ok(self.cached.as_ref().unwrap());
        }
        let is_live = self.layout.live_source;
        let layout = self.layout.clone();
        let records = if is_live {
            let data = self.memory.bytes().to_vec();
            read_qvm_item_records(&data, &layout, None)?
        } else {
            let data = self.initialized.clone();
            read_qvm_item_records(&data, &layout, None)?
        };
        self.cached = Some(records);
        if self.layout.live_source && !self.watched.is_empty() {
            let watched = self.watched.clone();
            let _ = self.memory.observe(&watched);
        }
        Ok(self.cached.as_ref().unwrap())
    }
    /// Observe a committed write: clears cache if it intersects watched ranges.
    pub fn on_committed_write(&mut self, write: &QvmCommittedWrite) {
        for range in &write.ranges {
            for watched in &self.watched {
                if range.byte_offset < watched.byte_offset + watched.byte_length && watched.byte_offset < range.byte_offset + range.before.len() {
                    self.cached = None;
                    return;
                }
            }
        }
    }
    pub fn install_watch(&mut self, ranges: Vec<QvmWriteRange>) {
        self.watched = ranges;
        let _ = self.memory.observe(&self.watched);
    }
    pub fn close(&mut self) { self.reset(); self.closed = true; }
    pub fn is_closed(&self)->bool{self.closed}
    pub fn cached_len(&self)->Option<usize>{self.cached.as_ref().map(|v| v.len())}
}



#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layout() -> QvmItemLayout {
        QvmItemLayout {
            address: QvmTablePointer::Immediate(8),
            count: QvmTableCount::Immediate(2),
            live_source: false,
            stride: 32,
            fields: ItemFields { class_name: 0, pickup_name: 4, type_offset: 8, tag: 12 },
            weapon_type: 1,
            ammo_type: 2,
        }
    }

    fn table_image() -> Vec<u8> {
        // table at 8: two 32-byte records; strings after at 72.
        let mut data = vec![0u8; 96];
        data[72..78].copy_from_slice(b"w_key\0");
        data[78..85].copy_from_slice(b"shells\0");
        // record 0: class "w_key", pickup "w_key", type 1 (weapon), tag 3
        data[8..12].copy_from_slice(&72i32.to_le_bytes());
        data[12..16].copy_from_slice(&72i32.to_le_bytes());
        data[16..20].copy_from_slice(&1i32.to_le_bytes());
        data[20..24].copy_from_slice(&3i32.to_le_bytes());
        // record 1: name "shells", type 2 (ammo), tag 5
        data[40..44].copy_from_slice(&78i32.to_le_bytes());
        data[44..48].copy_from_slice(&78i32.to_le_bytes());
        data[48..52].copy_from_slice(&2i32.to_le_bytes());
        data[52..56].copy_from_slice(&5i32.to_le_bytes());
        data
    }

    #[test]
    fn parses_declared_layout() {
        let config = json!({
            "address": 8, "count": 2, "stride": 32,
            "fields": {"className": 0, "pickupName": 4, "type": 8, "tag": 12},
            "weaponType": 1, "ammoType": 2,
        });
        assert_eq!(parse_qvm_item_layout(&config).unwrap(), layout());
        // Degenerate declarations fail.
        let bad = json!({
            "address": 10, "count": 2, "stride": 32,
            "fields": {"className": 0, "pickupName": 4, "type": 8, "tag": 12},
            "weaponType": 1, "ammoType": 2,
        });
        assert!(parse_qvm_item_layout(&bad).is_err());
        let dup = json!({
            "address": 8, "count": 2, "stride": 32,
            "fields": {"className": 0, "pickupName": 4, "type": 8, "tag": 12},
            "weaponType": 2, "ammoType": 2,
        });
        assert!(parse_qvm_item_layout(&dup).is_err());
        let global = json!({
            "address": {"global": 4}, "count": {"global": 0, "maximum": 4}, "source": "live", "stride": 32,
            "fields": {"className": 0, "pickupName": 4, "type": 8, "tag": 12},
            "weaponType": 1, "ammoType": 2,
        });
        let parsed = parse_qvm_item_layout(&global).unwrap();
        assert!(parsed.live_source);
    }

    #[test]
    fn reads_records_and_catalog() {
        let data = table_image();
        let records = read_qvm_item_records(&data, &layout(), None).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].item.class_name, "w_key");
        assert_eq!(records[1].item.pickup_name, "shells");
        assert_eq!(records[1].index, 1);
        let catalog = read_qvm_item_catalog(&data, &layout(), false).unwrap();
        assert_eq!(catalog.len(), 2);
        // Out-of-range table.
        let mut short = layout();
        short.stride = 512;
        assert!(read_qvm_item_records(&data, &short, None).is_err());
    }

    #[test]
    fn global_locator_reads_through_word() {
        let mut data = table_image();
        // Global words: table pointer at 4 (=8), count at 88 (=2).
        data[4..8].copy_from_slice(&8i32.to_le_bytes());
        data[88..92].copy_from_slice(&2i32.to_le_bytes());
        let locator = QvmItemLayout {
            address: QvmTablePointer::Global(4),
            count: QvmTableCount::Global { global: 88, maximum: 4 },
            live_source: true,
            ..layout()
        };
        let records = read_qvm_item_records(&data, &locator, None).unwrap();
        assert_eq!(records.len(), 2);
        let mut too_big = locator.clone();
        too_big.count = QvmTableCount::Global { global: 88, maximum: 1 };
        assert!(read_qvm_item_records(&data, &too_big, None).is_err());
    }
}

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_catalog {
    use super::*;
    use crate::qvm_memory::QvmMemory;
    fn test_layout() -> QvmItemLayout {
        QvmItemLayout{ address: QvmTablePointer::Immediate(8), count: QvmTableCount::Immediate(1), live_source: true, stride: 32, fields: ItemFields{ class_name:0, pickup_name:4, type_offset:8, tag:12 }, weapon_type:1, ammo_type:2 }
    }
    fn memory_with_table() -> QvmMemory {
        let mut data = vec![0u8;256];
        // strings at 72
        data[72..75].copy_from_slice(b"w\0\0");
        data[75..78].copy_from_slice(b"p\0\0");
        data[8..12].copy_from_slice(&72i32.to_le_bytes());
        data[12..16].copy_from_slice(&75i32.to_le_bytes());
        data[16..20].copy_from_slice(&1i32.to_le_bytes());
        data[20..24].copy_from_slice(&3i32.to_le_bytes());
        QvmMemory::new(data).unwrap()
    }
    #[test]
    fn records_cache_and_reset() {
        let layout = test_layout();
        let memory = memory_with_table();
        let mut cat = QvmSourceItemCatalogLive::new(layout, memory, vec![]);
        let first = cat.records().unwrap().len();
        assert_eq!(first, 1);
        assert_eq!(cat.cached_len(), Some(1));
        cat.reset();
        assert_eq!(cat.cached_len(), None);
        let again = cat.records().unwrap().len();
        assert_eq!(again,1);
        cat.close();
        assert!(cat.records().is_err());
    }
    #[test]
    fn on_write_invalidates() {
        let layout = test_layout();
        let memory = memory_with_table();
        let mut cat = QvmSourceItemCatalogLive::new(layout, memory, vec![]);
        cat.install_watch(vec![crate::qvm_memory::QvmWriteRange{ byte_offset:0, byte_length:32 }]);
        cat.records().unwrap();
        let write = crate::qvm_memory::QvmCommittedWrite{ sequence:1, ranges: vec![crate::qvm_memory::QvmCommittedBytes{ byte_offset:5, before: vec![0], after: vec![1] }] };
        cat.on_committed_write(&write);
        assert_eq!(cat.cached_len(), None);
    }
}

