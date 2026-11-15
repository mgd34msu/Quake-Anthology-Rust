// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod native-items declaration validation.
//! Pure core of `validateNativeModItems` from
//! `src/compat/q2/native-mod-items.ts`: item storage binding,
//! overflow/overlap checks, packed-inventory bit allocation, and
//! weapon-stage admission rules. Local declaration shapes mirror
//! the `NativeModItems` contract subset the validator consumes.

use std::collections::{HashMap, HashSet};

/// Scalar encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Int64,
    Uint64,
    Float32,
    Float64,
}

fn storage_bytes(encoding: Scalar) -> i64 {
    match encoding {
        Scalar::Int8 | Scalar::Uint8 => 1,
        Scalar::Int16 | Scalar::Uint16 => 2,
        Scalar::Int32 | Scalar::Uint32 | Scalar::Float32 => 4,
        Scalar::Int64 | Scalar::Uint64 | Scalar::Float64 => 8,
    }
}

fn is_narrow(encoding: Scalar) -> bool {
    matches!(encoding, Scalar::Int8 | Scalar::Uint8 | Scalar::Int16 | Scalar::Uint16 | Scalar::Int32 | Scalar::Uint32)
}

/// Typed field inside a source record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemField {
    pub record: String,
    pub offset: i64,
    pub encoding: Scalar,
}

/// Capacity of a counter storage.
#[derive(Clone, Debug, PartialEq)]
pub enum Capacity {
    Constant { value: f64 },
    Field { field: ItemField },
    Source,
}

/// Item storage declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Storage {
    Counter { field: ItemField, item: String, capacity: Capacity },
    Bits { field: ItemField, private_mask: u32, items: Vec<(String, i64)> },
}

/// Item definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDefinition {
    pub item: String,
    pub is_weapon: bool,
    pub ammo: Option<String>,
}

/// Actor record field projection (for overlap checks).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordField {
    pub offset: i64,
    pub size: i64,
    pub is_private: bool,
    pub is_constant: bool,
}

/// Actor record.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorRecord {
    pub id: String,
    pub stride: i64,
    pub fields: Vec<RecordField>,
}

/// Native item test (weapon stage).
#[derive(Clone, Debug, PartialEq)]
pub enum ItemTest {
    Scalar { field: ItemField },
    Pointer { field: (String, i64) },
}

/// Weapon stage declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponStage {
    pub dispatcher_record: String,
    pub argument: i64,
    pub arguments: i64,
    pub decisions: Vec<(i64, i64, Vec<(ItemField, i64)>)>,
    pub committed_input: Option<Vec<Vec<ItemTest>>>,
    pub continuations: Vec<Vec<ItemTest>>,
    pub settled: Vec<Vec<ItemTest>>,
    pub selection_active: (String, i64),
    pub selection_pending: Option<(String, i64)>,
    pub selection_values: Vec<String>,
}

/// Items declaration subset the validator consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Items {
    pub definitions: Vec<ItemDefinition>,
    pub storage: Vec<Storage>,
    pub weapons: Option<WeaponStage>,
}

/// Declaration context.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub items: Option<Items>,
    pub has_clients: bool,
    pub client_records: Vec<String>,
    pub actor_records: Vec<ActorRecord>,
}

fn scalar_bytes(field: &ItemField) -> i64 {
    storage_bytes(field.encoding)
}

/// `validateNativeModItems`.
pub fn validate_native_mod_items(declaration: &Declaration, pointer_bytes: i64) -> Result<(), String> {
    let Some(items) = &declaration.items else {
        return Ok(());
    };
    if !declaration.has_clients || items.definitions.is_empty() {
        return Err("Native items require original client admission".to_string());
    }
    let definitions: HashSet<&str> = items.definitions.iter().map(|item| item.item.as_str()).collect();
    if definitions.len() != items.definitions.len() {
        return Err("Duplicate native source item".to_string());
    }
    // occupied bytes per record id, with the sharing capacity tag (None = exclusive)
    let mut occupied: HashMap<String, HashMap<i64, Option<String>>> = HashMap::new();

    let check_field = |declaration: &Declaration,
                       occupied: &mut HashMap<String, HashMap<i64, Option<String>>>,
                       record_id: &str,
                       offset: i64,
                       length: i64,
                       exclusive: bool,
                       shared_capacity: Option<&str>|
     -> Result<(), String> {
        let record = declaration
            .actor_records
            .iter()
            .find(|record| record.id == record_id);
        let Some(record) = record else {
            return Err("Native source item exceeds its client record".to_string());
        };
        if !declaration.client_records.iter().any(|id| id == record_id) || offset < 0 || offset + length > record.stride {
            return Err("Native source item exceeds its client record".to_string());
        }
        if exclusive {
            let bytes = occupied.entry(record_id.to_string()).or_default();
            for index in offset..offset + length {
                if let Some(previous) = bytes.get(&index) {
                    if shared_capacity.is_none() || previous.as_deref() != shared_capacity {
                        return Err("Overlapping native source item storage".to_string());
                    }
                }
                bytes.insert(index, shared_capacity.map(|tag| tag.to_string()));
            }
            for projection in &record.fields {
                if !projection.is_private
                    && !projection.is_constant
                    && projection.offset < offset + length
                    && offset < projection.offset + projection.size
                {
                    return Err("Native source item overlaps another canonical projection".to_string());
                }
            }
        }
        Ok(())
    };

    let mut bound: HashSet<&str> = HashSet::new();
    fn bind<'a>(bound: &mut HashSet<&'a str>, definitions: &HashSet<&'a str>, item: &'a str) -> Result<(), String> {
        if !definitions.contains(item) || !bound.insert(item) {
            return Err("Native source item lacks distinct storage".to_string());
        }
        Ok(())
    }

    for storage in &items.storage {
        match storage {
            Storage::Counter { field, item, capacity } => {
                check_field(declaration, &mut occupied, &field.record, field.offset, scalar_bytes(field), true, None)?;
                if let Capacity::Field { field: capacity } = capacity {
                    let tag = format!("{}:{:?}", capacity.offset, capacity.encoding);
                    check_field(declaration, &mut occupied, &capacity.record, capacity.offset, scalar_bytes(capacity), true, Some(&tag))?;
                }
                bind(&mut bound, &definitions, item)?;
                if let Capacity::Constant { value } = capacity {
                    if !value.is_finite() || *value < 0.0 {
                        return Err("Invalid native source capacity".to_string());
                    }
                }
            }
            Storage::Bits { field, private_mask, items: bits } => {
                if !is_narrow(field.encoding)
                    || bits.is_empty()
                    || private_mask != private_mask
                {
                    return Err("Invalid native packed inventory".to_string());
                }
                check_field(declaration, &mut occupied, &field.record, field.offset, scalar_bytes(field), true, None)?;
                let mut mask = *private_mask;
                for (item, value) in bits {
                    bind(&mut bound, &definitions, item)?;
                    if !value.is_power_of_two_within(0x8000_0000) || (mask as i64 & *value) != 0 {
                        return Err("Overlapping native item bits".to_string());
                    }
                    mask |= *value as u32;
                }
                if scalar_bytes(field) < 4 && (mask as u64) >= (1u64 << (scalar_bytes(field) * 8)) {
                    return Err("Native packed item exceeds storage width".to_string());
                }
            }
        }
    }
    if bound.len() != definitions.len() {
        return Err("Native item definition lacks source storage".to_string());
    }
    let weapons: Vec<&ItemDefinition> = items.definitions.iter().filter(|item| item.is_weapon).collect();
    match (weapons.is_empty(), items.weapons.is_some()) {
        (true, true) | (false, false) => return Err("Native weapon items require an original dispatcher".to_string()),
        _ => {}
    }
    let Some(stage) = &items.weapons else {
        return Ok(());
    };
    if !declaration.actor_records.iter().any(|record| record.id == stage.dispatcher_record)
        || stage.arguments < 1
        || stage.arguments > 16
        || stage.argument < 0
        || stage.argument >= stage.arguments
        || stage.decisions.is_empty()
        || stage.settled.is_empty()
        || stage.settled.iter().any(Vec::is_empty)
        || stage.continuations.is_empty()
        || stage.continuations.iter().any(Vec::is_empty)
        || stage.committed_input.as_ref().is_some_and(|groups| groups.iter().any(Vec::is_empty))
    {
        return Err("Native weapon stage lacks original decisions or actor ABI".to_string());
    }
    let mut regions: HashSet<i64> = HashSet::new();
    for (entry, join, fields) in &stage.decisions {
        if *entry < 0 || *join <= *entry || regions.contains(entry) || fields.is_empty() {
            return Err("Invalid native weapon input-read region".to_string());
        }
        regions.insert(*entry);
        for (field, clear_mask) in fields {
            check_field(declaration, &mut occupied, &field.record, field.offset, scalar_bytes(field), false, None)?;
            if !is_narrow(field.encoding)
                || *clear_mask < 1
                || *clear_mask > 0x7fff_ffff
            {
                return Err("Invalid native weapon input projection".to_string());
            }
        }
    }
    check_field(declaration, &mut occupied, &stage.selection_active.0, stage.selection_active.1, pointer_bytes, false, None)?;
    if let Some((record, offset)) = &stage.selection_pending {
        check_field(declaration, &mut occupied, record, *offset, pointer_bytes, false, None)?;
    }
    for group in stage.settled.iter().chain(&stage.continuations).chain(stage.committed_input.iter().flat_map(|groups| groups.iter())) {
        for test in group {
            match test {
                ItemTest::Scalar { field } => {
                    check_field(declaration, &mut occupied, &field.record, field.offset, scalar_bytes(field), false, None)?
                }
                ItemTest::Pointer { field: (record, offset) } => {
                    check_field(declaration, &mut occupied, record, *offset, pointer_bytes, false, None)?
                }
            }
        }
    }
    if stage.selection_values.len() != weapons.len()
        || stage.selection_values.iter().collect::<HashSet<_>>().len() != weapons.len()
        || stage.selection_values.iter().any(|value| !weapons.iter().any(|weapon| &weapon.item == value))
    {
        return Err("Native weapon pointers differ from admitted source definitions".to_string());
    }
    for weapon in &weapons {
        if let Some(ammo) = &weapon.ammo {
            if !definitions.contains(ammo.as_str()) {
                return Err("Native weapon ammo lacks original storage".to_string());
            }
        }
    }
    Ok(())
}

/// `validateCounter` in `native-mod-items.ts`: float stores admit
/// any finite count; integer stores bound by their width.
pub fn validate_counter(value: f64, encoding: Scalar) -> Result<(), String> {
    if !value.is_finite() {
        return Err("Native inventory requires a finite source count".to_string());
    }
    if matches!(encoding, Scalar::Float32 | Scalar::Float64) {
        return Ok(());
    }
    let bits = storage_bytes(encoding) * 8;
    let signed = matches!(encoding, Scalar::Int8 | Scalar::Int16 | Scalar::Int32 | Scalar::Int64);
    let bound = 2f64.powi((bits - if signed { 1 } else { 0 }) as i32);
    if value != value.trunc() {
        return Err("Native inventory count exceeds its original integer storage".to_string());
    }
    let low = if signed { -bound } else { 0.0 };
    if value < low || value >= bound {
        return Err("Native inventory count exceeds its original integer storage".to_string());
    }
    Ok(())
}

/// Counter read policy name (`NativeModItems::read`).
pub fn counter_arithmetic(encoding: Scalar) -> &'static str {
    match encoding {
        Scalar::Float32 => "binary32",
        Scalar::Int32 => "int32",
        _ => "binary64",
    }
}

/// Packed write bit toggle (`NativeModItems::write`, bits leg):
/// nil clears the bit, non-zero sets it, truncated to store width.
pub fn packed_write(previous: i64, mask: i64, count: i64, encoding: Scalar) -> i64 {
    let next = if count == 0 { previous & !mask } else { previous | mask };
    let bits = storage_bytes(encoding) * 8;
    if bits >= 64 {
        return next;
    }
    if matches!(encoding, Scalar::Int8 | Scalar::Int16 | Scalar::Int32 | Scalar::Int64) {
        let shift = 64 - bits as u32;
        (next << shift) >> shift
    } else {
        next & ((1i64 << bits) - 1)
    }
}

/// Saved weapon request row (`NativeItemCheckpoint`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRequest {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub id: usize,
    pub item: Option<String>,
    pub status: String,
}

/// `readNativeItemCheckpoint` validation leg: version literal 1,
/// monotonically unique ids and actors, selection membership.
pub fn validate_item_checkpoint(next_request: usize, requests: &[SavedRequest], selection_items: &[String]) -> Result<(), String> {
    let mut ids: HashSet<usize> = HashSet::new();
    let mut actors: HashSet<(u32, u32)> = HashSet::new();
    for request in requests {
        let key = (request.actor_slot, request.actor_generation);
        if request.id < 1
            || request.id > next_request
            || !ids.insert(request.id)
            || !actors.insert(key)
            || !matches!(request.status.as_str(), "pending" | "accepted" | "refused")
        {
            return Err("Saved native request differs from its source declaration".to_string());
        }
        if let Some(item) = &request.item {
            if !selection_items.iter().any(|value| value == item) {
                return Err("Saved native request differs from its source declaration".to_string());
            }
        }
    }
    Ok(())
}

trait PowerOfTwo {
    fn is_power_of_two_within(self, limit: i64) -> bool;
}

impl PowerOfTwo for i64 {
    fn is_power_of_two_within(self, limit: i64) -> bool {
        self >= 1 && self <= limit && (self & (self - 1)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(record: &str, offset: i64, encoding: Scalar) -> ItemField {
        ItemField { record: record.to_string(), offset, encoding }
    }

    fn make_declaration() -> Declaration {
        Declaration {
            items: Some(Items {
                definitions: vec![
                    ItemDefinition { item: "w:blaster".to_string(), is_weapon: true, ammo: Some("a:cells".to_string()) },
                    ItemDefinition { item: "a:cells".to_string(), is_weapon: false, ammo: None },
                ],
                storage: vec![
                    Storage::Counter { field: field("client", 0, Scalar::Int32), item: "a:cells".to_string(), capacity: Capacity::Constant { value: 100.0 } },
                    Storage::Counter { field: field("client", 4, Scalar::Int32), item: "w:blaster".to_string(), capacity: Capacity::Constant { value: 1.0 } },
                ],
                weapons: Some(WeaponStage {
                    dispatcher_record: "client".to_string(),
                    argument: 0,
                    arguments: 3,
                    decisions: vec![(100, 120, vec![(field("client", 8, Scalar::Int32), 1)])],
                    committed_input: None,
                    continuations: vec![vec![ItemTest::Scalar { field: field("client", 12, Scalar::Int32) }]],
                    settled: vec![vec![ItemTest::Scalar { field: field("client", 12, Scalar::Int32) }]],
                    selection_active: ("client".to_string(), 16),
                    selection_pending: None,
                    selection_values: vec!["w:blaster".to_string()],
                }),
            }),
            has_clients: true,
            client_records: vec!["client".to_string()],
            actor_records: vec![ActorRecord { id: "client".to_string(), stride: 64, fields: vec![] }],
        }
    }

    #[test]
    fn valid_declaration_passes() {
        assert!(validate_native_mod_items(&make_declaration(), 8).is_ok());
    }

    #[test]
    fn admission_and_duplicate_guards() {
        let mut declaration = make_declaration();
        declaration.has_clients = false;
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Native items require original client admission");
        let mut declaration = make_declaration();
        declaration.items.as_mut().unwrap().definitions.push(ItemDefinition { item: "a:cells".to_string(), is_weapon: false, ammo: None });
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Duplicate native source item");
        let declaration = Declaration { items: None, has_clients: false, client_records: vec![], actor_records: vec![] };
        assert!(validate_native_mod_items(&declaration, 8).is_ok());
    }

    #[test]
    fn storage_overlap_and_capacity() {
        let mut declaration = make_declaration();
        if let Some(Storage::Counter { field, .. }) = declaration.items.as_mut().unwrap().storage.get_mut(1) {
            field.offset = 0; // overlaps the cells counter at [0, 4)
        }
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Overlapping native source item storage");
        let mut declaration = make_declaration();
        if let Some(Storage::Counter { capacity, .. }) = declaration.items.as_mut().unwrap().storage.get_mut(0) {
            capacity.clone_from(&Capacity::Constant { value: -1.0 });
        }
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Invalid native source capacity");
        // unbound definition
        let mut declaration = make_declaration();
        declaration.items.as_mut().unwrap().definitions.push(ItemDefinition { item: "a:rockets".to_string(), is_weapon: false, ammo: None });
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Native item definition lacks source storage");
    }

    #[test]
    fn counter_and_checkpoint_kernels() {
        assert!(validate_counter(10.0, Scalar::Int32).is_ok());
        assert!(validate_counter(-1.0, Scalar::Uint8).is_err());
        assert!(validate_counter(3.5, Scalar::Int32).is_err());
        assert!(validate_counter(1e9, Scalar::Float32).is_ok());
        assert_eq!(counter_arithmetic(Scalar::Float32), "binary32");
        assert_eq!(counter_arithmetic(Scalar::Int32), "int32");
        assert_eq!(packed_write(0, 2, 1, Scalar::Int32), 2);
        assert_eq!(packed_write(3, 2, 0, Scalar::Int32), 1);
        assert!(validate_item_checkpoint(2, &[SavedRequest { actor_slot: 1, actor_generation: 0, id: 1, item: Some("w:blaster".to_string()), status: "pending".to_string() }], &["w:blaster".to_string()]).is_ok());
        assert!(validate_item_checkpoint(1, &[SavedRequest { actor_slot: 1, actor_generation: 0, id: 2, item: None, status: "pending".to_string() }], &[]).is_err());
    }

    #[test]
    fn weapon_stage_rules() {
        let mut declaration = make_declaration();
        declaration.items.as_mut().unwrap().weapons.as_mut().unwrap().selection_values.clear();
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Native weapon pointers differ from admitted source definitions");
        let mut declaration = make_declaration();
        declaration.items.as_mut().unwrap().weapons.as_mut().unwrap().arguments = 0;
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Native weapon stage lacks original decisions or actor ABI");
        // packed bits storage
        let mut declaration = make_declaration();
        declaration.items.as_mut().unwrap().storage = vec![
            Storage::Bits { field: field("client", 0, Scalar::Int32), private_mask: 0, items: vec![("a:cells".to_string(), 1), ("w:blaster".to_string(), 2)] },
        ];
        assert!(validate_native_mod_items(&declaration, 8).is_ok());
        // overlapping bits
        declaration.items.as_mut().unwrap().storage = vec![
            Storage::Bits { field: field("client", 0, Scalar::Int32), private_mask: 0, items: vec![("a:cells".to_string(), 1), ("w:blaster".to_string(), 1)] },
        ];
        assert_eq!(validate_native_mod_items(&declaration, 8).unwrap_err(), "Overlapping native item bits");
    }
}
