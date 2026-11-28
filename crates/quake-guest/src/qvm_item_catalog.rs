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
            let n = number
                .as_i64()
                .ok_or_else(|| "expected integer".to_string())?;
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
        if !value.is_multiple_of(4) || value + 4 > stride as usize {
            return Err("item field exceeds its record or is unaligned".to_string());
        }
        Ok(value)
    };
    let address_value = field(config, "address")?;
    let address = match address_value {
        Value::Number(_) => QvmTablePointer::Immediate(integer(address_value, 4)? as i32),
        Value::Object(_) => {
            QvmTablePointer::Global(integer(field(address_value, "global")?, 0)? as i32)
        }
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
    if !address_ok
        || !count_ok
        || !layout.stride.is_multiple_of(4)
        || layout.weapon_type == layout.ammo_type
    {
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
    if !address.is_multiple_of(4) || address + 4 > data.len() {
        return Err("QVM item table locator exceeds module data".to_string());
    }
    Ok(i32::from_le_bytes(
        data[address..address + 4].try_into().unwrap(),
    ))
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
    if !table.is_multiple_of(4) || (count > 0 && table == 0) {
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
    let word = |address: usize| -> i32 {
        i32::from_le_bytes(data[address..address + 4].try_into().unwrap())
    };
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
            return Err(
                "QVM item cannot be represented by its public weapon/ammo state".to_string(),
            );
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
        Self {
            layout,
            memory,
            initialized,
            cached: None,
            watched: Vec::new(),
            closed: false,
        }
    }
    /// `reset`: drop observation, clear cache (mirrors TS exactly).
    pub fn reset(&mut self) {
        self.watched.clear();
        self.cached = None;
    }
    /// `records`: cached read; installs write observation for live source.
    pub fn records(&mut self) -> Result<&[QvmCatalogRecord], String> {
        if self.closed {
            return Err("QVM item catalog owner is retired".to_string());
        }
        if self.cached.is_none() {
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
        }
        Ok(self.cached.as_deref().unwrap_or(&[]))
    }
    /// Observe a committed write: clears cache if it intersects watched ranges.
    pub fn on_committed_write(&mut self, write: &QvmCommittedWrite) {
        for range in &write.ranges {
            for watched in &self.watched {
                if range.byte_offset < watched.byte_offset + watched.byte_length
                    && watched.byte_offset < range.byte_offset + range.before.len()
                {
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
    pub fn close(&mut self) {
        self.reset();
        self.closed = true;
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }
    pub fn cached_len(&self) -> Option<usize> {
        self.cached.as_ref().map(|v| v.len())
    }
}

// LIVE LAYER TESTS
