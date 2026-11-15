// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod armor state.
//! Port of `src/compat/q2/native-mod-armor.ts`
//! (`NativeModArmorState`): this decodes source storage; the
//! original damage body owns absorption and cell costs. Live over
//! the `native_mod_provider` scalar dispatch (`scalar` /
//! `storage_bytes`) plus the injected `scalar` / `observeWrites`
//! seams and the `GuestCallbackTable` memory check seam.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_armor;` to `lib.rs`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::gameplay::{ArmorState, PoweredProtectionState, RegularArmorState};

use crate::native_mod_provider::{storage_bytes, NativeScalar};

pub type ScalarField = (i64, NativeScalar);

fn field_bytes(encoding: NativeScalar) -> i64 {
    storage_bytes(encoding) as i64
}

fn fround(value: f64) -> f64 {
    (value as f32) as f64
}

/// `bytes` in `native-mod-armor.ts` (suffix rule, mirrored by
/// `storage_bytes`).
pub fn scalar_bytes(encoding: NativeScalar) -> i64 {
    field_bytes(encoding)
}

/// `validateValue` in `native-mod-armor.ts`.
pub fn validate_value(encoding: NativeScalar, value: f64) -> Result<(), String> {
    let bits = field_bytes(encoding) * 8;
    let unsigned = matches!(encoding, NativeScalar::Uint8 | NativeScalar::Uint16 | NativeScalar::Uint32 | NativeScalar::Uint64);
    let is_float = matches!(encoding, NativeScalar::Float32 | NativeScalar::Float64);
    if !value.is_finite() {
        return Err("Native armor value exceeds its declared storage".to_string());
    }
    if encoding == NativeScalar::Float32 && !fround(value).is_finite() {
        return Err("Native armor value exceeds its declared storage".to_string());
    }
    if !is_float {
        if !value.fract().is_finite() || value != value.trunc() || !(value.abs() < 9_007_199_254_740_992.0) {
            return Err("Native armor value exceeds its declared storage".to_string());
        }
        let low = if unsigned { 0.0 } else { -(2f64.powi((bits - 1) as i32)) };
        let high = 2f64.powi(if unsigned { bits as i32 } else { (bits - 1) as i32 });
        if value < low || value >= high {
            return Err("Native armor value exceeds its declared storage".to_string());
        }
    }
    Ok(())
}

/// `selected` in `native-mod-armor.ts`.
pub fn is_selected(selection: &Selection, value: Option<f64>) -> bool {
    match value {
        None => false,
        Some(v) => match selection {
            Selection::Positive { .. } => v > 0.0,
            Selection::Enum { value: expected, .. } => v == *expected,
        },
    }
}

/// One armor field: declared record + offset + encoding.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorField {
    pub record: String,
    pub offset: i64,
    pub encoding: NativeScalar,
}

/// `NativeModArmorSelection`.
#[derive(Clone, Debug, PartialEq)]
pub enum Selection {
    Positive { field: ArmorField },
    Enum { field: ArmorField, value: f64, none: f64 },
}

impl Selection {
    pub fn field(&self) -> &ArmorField {
        match self {
            Selection::Positive { field } => field,
            Selection::Enum { field, .. } => field,
        }
    }
}

/// Regular item shared by q2/source (protections only for q2).
#[derive(Clone, Debug, PartialEq)]
pub struct RegularItem {
    pub item: String,
    pub selection: Selection,
    pub points: ArmorField,
    pub normal_protection: Option<f64>,
    pub energy_protection: Option<f64>,
}

/// Power item (`NativeModPowerArmorItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct PowerItem {
    pub item: String,
    pub kind: String,
    pub selection: Selection,
    pub cells: ArmorField,
    pub enabled: Option<(ArmorField, i64)>,
}

/// `NativeModArmor` subset.
#[derive(Clone, Debug, PartialEq)]
pub enum ArmorDefinition {
    None,
    Q2 { regular: Vec<RegularItem>, power: Vec<PowerItem> },
    Source { regular: Vec<RegularItem>, power: Vec<PowerItem> },
}

impl ArmorDefinition {
    pub fn kind(&self) -> &'static str {
        match self {
            ArmorDefinition::None => "none",
            ArmorDefinition::Q2 { .. } => "q2",
            ArmorDefinition::Source { .. } => "source",
        }
    }
    fn regular(&self) -> &[RegularItem] {
        match self {
            ArmorDefinition::None => &[],
            ArmorDefinition::Q2 { regular, .. } | ArmorDefinition::Source { regular, .. } => regular,
        }
    }
    fn power(&self) -> &[PowerItem] {
        match self {
            ArmorDefinition::None => &[],
            ArmorDefinition::Q2 { power, .. } | ArmorDefinition::Source { power, .. } => power,
        }
    }
}

/// Declared record header (validation subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorRecord {
    pub id: String,
    pub stride: i64,
    pub base_kind: String,
}

/// Declaration subset.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorDeclaration {
    pub entity_record: Option<String>,
    pub actor_records: Vec<ActorRecord>,
}

/// Host seams (`NativeModHost` + `scalar` closure).
pub struct ArmorHost {
    /// `entityAddress(slot)` / `clientAddress(slot)` by record.
    pub base: Box<dyn Fn(&str, usize) -> Option<i64>>,
    /// `host.memory.check(offset, bytes, mode)`.
    pub check: Box<dyn Fn(i64, i64, &str) -> Result<(), String>>,
    /// `scalar(base, field, value?) -> number`.
    pub scalar: Box<dyn Fn(i64, i64, NativeScalar, Option<f64>) -> Result<f64, String>>,
    /// `host.memory.observeWrites(offset, len, callback) -> remove`.
    pub observe_writes: Box<dyn Fn(i64, i64, i64, &dyn Fn()) -> Box<dyn FnOnce()>>,
}

struct Location {
    base: i64,
    field: ArmorField,
}

struct Store {
    base: i64,
    field: ArmorField,
    value: f64,
}

/// `NativeModArmorState` in `native-mod-armor.ts`.
pub struct NativeModArmorState {
    definition: ArmorDefinition,
    declaration: ArmorDeclaration,
    host: ArmorHost,
    fields: Vec<ArmorField>,
}

impl NativeModArmorState {
    pub fn new(definition: ArmorDefinition, declaration: ArmorDeclaration, host: ArmorHost) -> Result<Self, String> {
        let fields: Vec<ArmorField> = match &definition {
            ArmorDefinition::None => Vec::new(),
            ArmorDefinition::Q2 { regular, power } | ArmorDefinition::Source { regular, power } => {
                let mut fields = Vec::new();
                for item in regular {
                    fields.push(item.selection.field().clone());
                    fields.push(item.points.clone());
                }
                for item in power {
                    fields.push(item.selection.field().clone());
                    fields.push(item.cells.clone());
                    if let Some((field, _)) = &item.enabled {
                        fields.push(field.clone());
                    }
                }
                fields
            }
        };
        for field in &fields {
            let Some(record) = declaration.actor_records.iter().find(|record| record.id == field.record) else {
                return Err("Native armor field requires a declared entity or public client record".to_string());
            };
            let is_entity = declaration.entity_record.as_deref() == Some(record.id.as_str());
            if !is_entity && record.base_kind != "clients" {
                return Err("Native armor field requires a declared entity or public client record".to_string());
            }
            if field.offset < 0 || field.offset + field_bytes(field.encoding) > record.stride {
                return Err("Native armor field requires a declared entity or public client record".to_string());
            }
        }
        for (index, field) in fields.iter().enumerate() {
            for previous in &fields[..index] {
                if field.record == previous.record
                    && field.offset < previous.offset + field_bytes(previous.encoding)
                    && previous.offset < field.offset + field_bytes(field.encoding)
                    && (field.offset != previous.offset || field.encoding != previous.encoding)
                {
                    return Err("Overlapping native armor fields have incompatible storage".to_string());
                }
            }
        }
        if matches!(definition, ArmorDefinition::None) {
            return Ok(Self { definition, declaration, host, fields });
        }
        let regular = definition.regular().to_vec();
        let power = definition.power().to_vec();
        let mut regular_items: Vec<&str> = Vec::new();
        for item in &regular {
            if regular_items.contains(&item.item.as_str()) {
                return Err("Native armor selection is ambiguous".to_string());
            }
            regular_items.push(&item.item);
        }
        let mut power_kinds: Vec<&str> = Vec::new();
        for item in &power {
            if power_kinds.contains(&item.kind.as_str()) {
                return Err("Native armor selection is ambiguous".to_string());
            }
            power_kinds.push(&item.kind);
        }
        for selection in regular.iter().map(|item| &item.selection).chain(power.iter().map(|item| &item.selection)) {
            if let Selection::Enum { field, value, none } = selection {
                validate_value(field.encoding, *value)?;
                validate_value(field.encoding, *none)?;
                if value == none {
                    return Err("Native armor selection equals its inactive value".to_string());
                }
                if field.encoding == NativeScalar::Float32
                    && (fround(*value) != *value || fround(*none) != *none)
                {
                    return Err("Native armor selection is not exact in its declared storage".to_string());
                }
            }
        }
        if matches!(definition, ArmorDefinition::Q2 { .. }) {
            for item in &regular {
                let normal = item.normal_protection.ok_or_else(|| "Native armor protection must be finite".to_string())?;
                let energy = item.energy_protection.ok_or_else(|| "Native armor protection must be finite".to_string())?;
                if !normal.is_finite() || !energy.is_finite() {
                    return Err("Native armor protection must be finite".to_string());
                }
            }
        }
        for item in &power {
            if let Some((field, mask)) = &item.enabled {
                if matches!(field.encoding, NativeScalar::Float32 | NativeScalar::Float64)
                    || *mask <= 0
                {
                    return Err("Native power armor requires an integer enabled mask".to_string());
                }
                validate_value(field.encoding, *mask as f64)?;
            }
        }
        Ok(Self { definition, declaration, host, fields })
    }

    fn location(&self, slot: usize, field: &ArmorField) -> Result<Option<Location>, String> {
        let Some(base) = (self.host.base)(&field.record, slot) else {
            return Ok(None);
        };
        (self.host.check)(base + field.offset, field_bytes(field.encoding), "read")?;
        Ok(Some(Location { base, field: field.clone() }))
    }

    fn value(&self, slot: usize, field: &ArmorField) -> Result<Option<f64>, String> {
        let Some(location) = self.location(slot, field)? else {
            return Ok(None);
        };
        let value = (self.host.scalar)(location.base, field.offset, field.encoding, None)?;
        Ok(Some(value))
    }

    fn required(&self, slot: usize, field: &ArmorField) -> Result<f64, String> {
        self.value(slot, field)?.ok_or_else(|| "Selected native armor has no source storage".to_string())
    }

    /// `read` in `native-mod-armor.ts`.
    pub fn read(&self, slot: usize) -> Result<ArmorState, String> {
        self.capture(&|field| self.value(slot, field))
    }

    pub fn capture<F>(&self, read: &F) -> Result<ArmorState, String>
    where
        F: Fn(&ArmorField) -> Result<Option<f64>, String>,
    {
        let definition = &self.definition;
        if matches!(definition, ArmorDefinition::None) {
            return Ok(ArmorState { regular: RegularArmorState::None, powered: PoweredProtectionState::None });
        }
        let required = |field: &ArmorField| -> Result<f64, String> {
            read(field)?.ok_or_else(|| "Selected native armor has no source storage".to_string())
        };
        let selected = |selection: &Selection| -> Result<bool, String> {
            Ok(is_selected(selection, read(selection.field())?))
        };
        let regular = match definition {
            ArmorDefinition::Q2 { regular, .. } => {
                let mut found = None;
                for item in regular {
                    if selected(&item.selection)? {
                        found = Some(item);
                        break;
                    }
                }
                match found {
                    None => RegularArmorState::None,
                    Some(item) => RegularArmorState::Q2 {
                        points: required(&item.points)?,
                        normal_protection: item.normal_protection.unwrap_or(0.0),
                        energy_protection: item.energy_protection.unwrap_or(0.0),
                        item: item.item.clone(),
                    },
                }
            }
            ArmorDefinition::Source { regular, .. } => {
                let mut found = None;
                for item in regular {
                    if selected(&item.selection)? {
                        found = Some(item);
                        break;
                    }
                }
                match found {
                    None => RegularArmorState::None,
                    Some(item) => {
                        let item_name = if item.item.is_empty() { None } else { Some(item.item.clone()) };
                        RegularArmorState::Source { points: required(&item.points)?, item: item_name }
                    }
                }
            }
            ArmorDefinition::None => RegularArmorState::None,
        };
        let mut power = None;
        for item in definition.power() {
            if !selected(&item.selection)? {
                continue;
            }
            let enabled_ok = match &item.enabled {
                None => true,
                Some((field, mask)) => {
                    match required(field) {
                        Ok(current) => ((current as i64) & *mask) != 0,
                        Err(_) => false,
                    }
                }
            };
            if enabled_ok {
                power = Some(item);
                break;
            }
        }
        let powered = match power {
            None => PoweredProtectionState::None,
            Some(item) => {
                let cells = required(&item.cells)?;
                match item.kind.as_str() {
                    "screen" => PoweredProtectionState::Screen { cells },
                    "shield" => PoweredProtectionState::Shield { cells },
                    _ => PoweredProtectionState::None,
                }
            }
        };
        // Undeclared power kind falls back to none only when the item
        // kind string is not a known powered kind (constructor gates
        // duplicates but not vocabulary; TS selection is the source).
        Ok(ArmorState { regular, powered })
    }

    /// `readCount` in `native-mod-armor.ts`.
    pub fn read_count(&self, slot: usize, field: &ArmorField) -> Result<f64, String> {
        self.required(slot, field)
    }

    /// `writeCount` in `native-mod-armor.ts`.
    pub fn write_count(&self, slot: usize, field: &ArmorField, value: f64) -> Result<(), String> {
        validate_value(field.encoding, value)?;
        let Some(location) = self.location(slot, field)? else {
            return Err("Native armor count has no source storage".to_string());
        };
        (self.host.scalar)(location.base, field.offset, field.encoding, Some(value))?;
        Ok(())
    }

    /// `normalizeLegacyArmor` in `native-mod-armor.ts`.
    /// `normalizeLegacyPowerOnlyArmor` in
    /// `world/gameplay/authority.ts` (contracts f64 mirror: strips
    /// a fabricated regular view only when every fingerprint
    /// matches; otherwise keeps the legacy view).
    pub fn normalize_legacy_armor(&self, slot: usize, armor: &ArmorState, item_placeholder: &str) -> ArmorState {
        let definition = &self.definition;
        let Some(power_kind) = (match &armor.powered {
            PoweredProtectionState::None => None,
            PoweredProtectionState::Screen { .. } => Some("screen"),
            PoweredProtectionState::Shield { .. } => Some("shield"),
        }) else {
            return armor.clone();
        };
        let has_item = definition.power().iter().any(|item| item.kind == power_kind);
        if !has_item {
            return armor.clone();
        }
        let Ok(current) = self.read(slot) else {
            return armor.clone();
        };
        let fingerprint = matches!(
            &armor.regular,
            RegularArmorState::Q2 { points, normal_protection, energy_protection, item }
            if *points == 0.0 && *normal_protection == 0.0 && *energy_protection == 0.0 && item == item_placeholder
        );
        let strip = current.regular == RegularArmorState::None
            && fingerprint
            && !matches!(armor.powered, PoweredProtectionState::None)
            && armor.powered == current.powered
            && !matches!(current.powered, PoweredProtectionState::None);
        if strip {
            ArmorState { regular: RegularArmorState::None, powered: armor.powered.clone() }
        } else {
            armor.clone()
        }
    }

    /// `validateWrite` in `native-mod-armor.ts`.
    pub fn validate_write(&self, slot: usize, armor: &ArmorState) -> Result<(), String> {
        self.stores(slot, armor)?;
        Ok(())
    }

    /// `write` in `native-mod-armor.ts`.
    pub fn write(&self, slot: usize, armor: &ArmorState) -> Result<(), String> {
        for store in self.stores(slot, armor)? {
            (self.host.scalar)(store.base, store.field.offset, store.field.encoding, Some(store.value))?;
        }
        Ok(())
    }

    fn stores(&self, slot: usize, armor: &ArmorState) -> Result<Vec<Store>, String> {
        let definition = &self.definition;
        let requested = &armor.regular;
        if matches!(definition, ArmorDefinition::None) {
            if !matches!(requested, RegularArmorState::None)
                || !matches!(armor.powered, PoweredProtectionState::None)
            {
                return Err("Native owned actor declares no armor storage".to_string());
            }
            return Ok(Vec::new());
        }
        let requested_kind = match requested {
            RegularArmorState::None => "none",
            RegularArmorState::Q2 { .. } => "q2",
            RegularArmorState::Source { .. } => "source",
            _ => "other",
        };
        let definition_kind = definition.kind();
        if requested_kind != "none" && requested_kind != definition_kind {
            return Err("Native armor declaration cannot represent another armor family".to_string());
        }
        if requested_kind != "none" && requested_kind != "q2" && requested_kind != "source" {
            return Err("Native armor requires its declared source representation".to_string());
        }
        let regular: Option<&RegularItem> = match requested {
            RegularArmorState::None => None,
            RegularArmorState::Q2 { item, normal_protection, energy_protection, .. } => {
                let found = definition.regular().iter().find(|entry| &entry.item == item);
                if let Some(item) = found {
                    if item.normal_protection != Some(*normal_protection)
                        || item.energy_protection != Some(*energy_protection)
                    {
                        return Err("Armor state differs from its declared native representation".to_string());
                    }
                }
                found
            }
            RegularArmorState::Source { item, .. } => {
                let name = item.clone().unwrap_or_default();
                definition.regular().iter().find(|entry| entry.item == name)
            }
            _ => None,
        };
        let power_kind = match &armor.powered {
            PoweredProtectionState::None => None,
            PoweredProtectionState::Screen { .. } => Some("screen"),
            PoweredProtectionState::Shield { .. } => Some("shield"),
        };
        let power: Option<&PowerItem> = power_kind
            .and_then(|kind| definition.power().iter().find(|item| item.kind == kind));
        if (power_kind.is_some() && power.is_none())
            || (!matches!(requested, RegularArmorState::None) && regular.is_none())
        {
            return Err("Armor state differs from its declared native representation".to_string());
        }
        if matches!(requested, RegularArmorState::Q2 { .. }) && regular.is_none() {
            return Err("Armor state differs from its declared native representation".to_string());
        }

        let mut stores: HashMap<i64, Store> = HashMap::new();
        if matches!(requested, RegularArmorState::None) {
            let mut current_item = None;
            for item in definition.regular() {
                let value = self.value(slot, item.selection.field())?;
                if is_selected(&item.selection, value) {
                    current_item = Some(item);
                    break;
                }
            }
            if let Some(current_item) = current_item {
                self.store_select(slot, &mut stores, &current_item.selection.clone(), false)?;
                self.store_field(slot, &mut stores, &current_item.points.clone(), 0.0)?;
            }
        }
        let current_power = self.read(slot)?.powered;
        let current_power_kind = match &current_power {
            PoweredProtectionState::None => None,
            PoweredProtectionState::Screen { .. } => Some("screen"),
            PoweredProtectionState::Shield { .. } => Some("shield"),
        };
        if current_power_kind != power_kind {
            let items: Vec<PowerItem> = definition.power().to_vec();
            for item in &items {
                self.store_enable(slot, &mut stores, item, false)?;
            }
        }
        if let Some(regular_item) = regular {
            let selection = regular_item.selection.clone();
            let points_field = regular_item.points.clone();
            self.store_select(slot, &mut stores, &selection, true)?;
            let points = match requested {
                RegularArmorState::Q2 { points, .. } | RegularArmorState::Q1 { points, .. } | RegularArmorState::Q3 { points, .. } => *points,
                RegularArmorState::Source { points, .. } => *points,
                RegularArmorState::None => 0.0,
            };
            self.store_field(slot, &mut stores, &points_field, points)?;
        }
        if let (Some(power_item), Some(kind)) = (power, power_kind) {
            if current_power_kind != Some(kind) {
                let power_item = power_item.clone();
                self.store_enable(slot, &mut stores, &power_item, true)?;
            }
            let cells = match &armor.powered {
                PoweredProtectionState::Screen { cells } | PoweredProtectionState::Shield { cells } => *cells,
                PoweredProtectionState::None => 0.0,
            };
            let current_cells = match &current_power {
                PoweredProtectionState::Screen { cells } | PoweredProtectionState::Shield { cells } => Some(*cells),
                PoweredProtectionState::None => None,
            };
            if current_power_kind.is_none()
                || current_power_kind != Some(kind)
                || current_cells != Some(cells)
            {
                let cells_field = power_item.cells.clone();
                self.store_field(slot, &mut stores, &cells_field, cells)?;
            }
        }
        // Final representability check mirrors TS `capture(pending)`.
        let result = self.capture_with(&stores, slot)?;
        let requested_power_kind = power_kind;
        let actual_power_kind = match &result.powered {
            PoweredProtectionState::None => None,
            PoweredProtectionState::Screen { .. } => Some("screen"),
            PoweredProtectionState::Shield { .. } => Some("shield"),
        };
        let requested_points = match requested {
            RegularArmorState::None => 0.0,
            RegularArmorState::Q2 { points, .. } => {
                if regular.map(|item| item.points.encoding) == Some(NativeScalar::Float32) {
                    fround(*points)
                } else {
                    *points
                }
            }
            RegularArmorState::Source { points, .. } => {
                if regular.map(|item| item.points.encoding) == Some(NativeScalar::Float32) {
                    fround(*points)
                } else {
                    *points
                }
            }
            _ => 0.0,
        };
        let requested_cells = match (&armor.powered, power) {
            (PoweredProtectionState::None, _) => 0.0,
            (PoweredProtectionState::Screen { cells }, Some(item)) => {
                if item.cells.encoding == NativeScalar::Float32 { fround(*cells) } else { *cells }
            }
            (PoweredProtectionState::Shield { cells }, Some(item)) => {
                if item.cells.encoding == NativeScalar::Float32 { fround(*cells) } else { *cells }
            }
            _ => 0.0,
        };
        let empty_regular = matches!(requested, RegularArmorState::None)
            || (requested_points == 0.0
                && matches!(
                    regular.map(|item| &item.selection),
                    Some(Selection::Positive { .. })
                )
                && regular.map(|item| (item.selection.field().record.as_str(), item.selection.field().offset))
                    == regular.map(|item| (item.points.record.as_str(), item.points.offset)));
        let actual_points = match &result.regular {
            RegularArmorState::None => 0.0,
            RegularArmorState::Q2 { points, .. }
            | RegularArmorState::Q1 { points, .. }
            | RegularArmorState::Q3 { points, .. }
            | RegularArmorState::Source { points, .. } => *points,
        };
        let actual_cells = match &result.powered {
            PoweredProtectionState::None => 0.0,
            PoweredProtectionState::Screen { cells } | PoweredProtectionState::Shield { cells } => *cells,
        };
        let requested_item = match requested {
            RegularArmorState::Q2 { item, .. } => Some(item.clone()),
            RegularArmorState::Source { item, .. } => item.clone(),
            _ => None,
        };
        let actual_item = match &result.regular {
            RegularArmorState::Q2 { item, .. } => Some(item.clone()),
            RegularArmorState::Source { item, .. } => item.clone(),
            _ => None,
        };
        let regular_ok = empty_regular || matches!(result.regular, RegularArmorState::Q2 { .. } | RegularArmorState::Source { .. }) && actual_item == requested_item;
        if requested_power_kind != actual_power_kind
            || requested_points != actual_points
            || (empty_regular && !matches!(result.regular, RegularArmorState::None))
            || requested_cells != actual_cells
            || !regular_ok
        {
            return Err("Native source selection cannot represent this armor without changing other ownership".to_string());
        }
        Ok(stores.into_values().collect())
    }

    fn capture_with(&self, stores: &HashMap<i64, Store>, slot: usize) -> Result<ArmorState, String> {
        self.capture(&|field: &ArmorField| {
            if let Some(location) = self.location(slot, field)? {
                if let Some(store) = stores.get(&(location.base + field.offset)) {
                    return Ok(Some(store.value));
                }
                return Ok(Some(
                    (self.host.scalar)(location.base, field.offset, field.encoding, None)?,
                ));
            }
            Ok(None)
        })
    }

    fn pending_value(
        &self,
        slot: usize,
        stores: &HashMap<i64, Store>,
        field: &ArmorField,
    ) -> Result<Option<f64>, String> {
        let Some(location) = self.location(slot, field)? else {
            return Ok(None);
        };
        if let Some(store) = stores.get(&(location.base + field.offset)) {
            return Ok(Some(store.value));
        }
        (self.host.scalar)(location.base, field.offset, field.encoding, None).map(Some)
    }

    fn store_field(
        &self,
        slot: usize,
        stores: &mut HashMap<i64, Store>,
        field: &ArmorField,
        value: f64,
    ) -> Result<(), String> {
        validate_value(field.encoding, value)?;
        let Some(location) = self.location(slot, field)? else {
            if value != 0.0 {
                return Err("Native armor write requires its source record".to_string());
            }
            return Ok(());
        };
        (self.host.check)(location.base + field.offset, field_bytes(field.encoding), "write")?;
        let stored = if field.encoding == NativeScalar::Float32 { fround(value) } else { value };
        stores.insert(
            location.base + field.offset,
            Store { base: location.base, field: field.clone(), value: stored },
        );
        Ok(())
    }

    fn store_select(
        &self,
        slot: usize,
        stores: &mut HashMap<i64, Store>,
        selection: &Selection,
        active: bool,
    ) -> Result<(), String> {
        let field = selection.field().clone();
        let value = match selection {
            Selection::Enum { value, none, .. } => if active { *value } else { *none },
            Selection::Positive { .. } => {
                if active {
                    self.required(slot, &field)?.max(1.0)
                } else {
                    0.0
                }
            }
        };
        self.store_field(slot, stores, &field, value)
    }

    fn store_enable(
        &self,
        slot: usize,
        stores: &mut HashMap<i64, Store>,
        item: &PowerItem,
        active: bool,
    ) -> Result<(), String> {
        if item.enabled.is_none() {
            return self.store_select(slot, stores, &item.selection, active);
        }
        let (field, mask) = item.enabled.as_ref().unwrap();
        let current = self.pending_value(slot, stores, field)?;
        let Some(current) = current else {
            if active {
                return Err("Native power armor has no enabled storage".to_string());
            }
            return Ok(());
        };
        let current_bits = current as i64;
        let next = if active { current_bits | *mask } else { current_bits & !mask };
        self.store_field(slot, stores, field, next as f64)?;
        if active {
            self.store_select(slot, stores, &item.selection, true)?;
        }
        Ok(())
    }

    /// `observe` in `native-mod-armor.ts`. Registers one
    /// `observeWrites` hook per base group; the `removed` handle
    /// drops the hooks. In-crate behavior owns the change
    /// comparison; the host memory hook calls `ArmorObserver::check`
    /// with a fresh read (cross-crate remainder: host wiring of
    /// `host.memory.observeWrites` to `check`).
    pub fn observe(
        &self,
        slot: usize,
        changed: Rc<dyn Fn(&ArmorState, &ArmorState)>,
        observe_writes: &(dyn Fn(i64, i64, i64, &dyn Fn()) -> Box<dyn FnOnce()> + 'static),
    ) -> Result<ArmorObserver, String> {
        let mut groups: HashMap<i64, (i64, Vec<ArmorField>)> = HashMap::new();
        for field in &self.fields {
            let Some(location) = self.location(slot, field)? else { continue };
            let entry = groups.entry(location.base).or_insert_with(|| (location.base, Vec::new()));
            entry.1.push(field.clone());
        }
        let previous = Rc::new(RefCell::new(self.read(slot)?));
        let mut removers: Vec<Box<dyn FnOnce()>> = Vec::new();
        for (base, fields) in groups.into_values() {
            let start = fields.iter().map(|field| field.offset).min().unwrap_or(0);
            let end = fields
                .iter()
                .map(|field| field.offset + field_bytes(field.encoding))
                .max()
                .unwrap_or(start);
            // The memory hook body only records the watched range;
            // `check` performs the comparison. Keep the callback
            // empty so the seam bookkeeping stays in the remover.
            let callback = || {};
            let remover = observe_writes(base + start, end - start, 0, &callback);
            removers.push(remover);
        }
        Ok(ArmorObserver { removers, previous, slot, changed })
    }
}

/// Observer handle (`observe` return). `check` re-reads through
/// the scalar seam and invokes `changed` when the state moved.
pub struct ArmorObserver {
    removers: Vec<Box<dyn FnOnce()>>,
    previous: Rc<RefCell<ArmorState>>,
    slot: usize,
    changed: Rc<dyn Fn(&ArmorState, &ArmorState)>,
}

impl ArmorObserver {
    pub fn check(&self, read: &dyn Fn() -> Result<ArmorState, String>) {
        let before = self.previous.borrow().clone();
        let Ok(after) = read() else { return };
        if before != after {
            *self.previous.borrow_mut() = after.clone();
            (self.changed)(&before, &after);
        }
    }

    pub fn slot(&self) -> usize {
        self.slot
    }

    pub fn previous(&self) -> ArmorState {
        self.previous.borrow().clone()
    }
}

impl Drop for ArmorObserver {
    fn drop(&mut self) {
        for remove in std::mem::take(&mut self.removers) {
            remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell as StdRefCell;

    fn field(record: &str, offset: i64, encoding: NativeScalar) -> ArmorField {
        ArmorField { record: record.to_string(), offset, encoding }
    }

    fn declaration() -> ArmorDeclaration {
        ArmorDeclaration {
            entity_record: Some("entity".to_string()),
            actor_records: vec![ActorRecord { id: "entity".to_string(), stride: 64, base_kind: "entities".to_string() }],
        }
    }

    fn host(values: &Rc<StdRefCell<HashMap<(i64, i64), f64>>>) -> ArmorHost {
        let values = values.clone();
        ArmorHost {
            base: Box::new(|record: &str, _slot: usize| {
                if record == "entity" { Some(0x1000) } else { None }
            }),
            check: Box::new(|_addr: i64, _len: i64, _mode: &str| Ok(())),
            scalar: Box::new(move |base: i64, offset: i64, _enc: NativeScalar, value: Option<f64>| {
                let key = (base + offset, offset);
                if let Some(v) = value {
                    values.borrow_mut().insert(key, v);
                    Ok(v)
                } else {
                    Ok(values.borrow().get(&key).cloned().unwrap_or(0.0))
                }
            }),
            observe_writes: Box::new(|_a: i64, _b: i64, _c: i64, _cb: &dyn Fn()| -> Box<dyn FnOnce()> {
                Box::new(|| {})
            }),
        }
    }

    #[test]
    fn validate_value_ranges() {
        assert!(validate_value(NativeScalar::Int32, 5.0).is_ok());
        assert!(validate_value(NativeScalar::Int32, f64::NAN).is_err());
        assert!(validate_value(NativeScalar::Int32, 3e9).is_err());
        assert!(validate_value(NativeScalar::Uint8, -1.0).is_err());
        assert!(validate_value(NativeScalar::Float32, 1e30).is_ok());
        assert!(validate_value(NativeScalar::Float32, 1e39).is_err());
    }

    #[test]
    fn q2_read_and_write_roundtrip() {
        let values = Rc::new(StdRefCell::new(HashMap::new()));
        let def = ArmorDefinition::Q2 {
            regular: vec![RegularItem {
                item: "q2:jacket".to_string(),
                selection: Selection::Positive { field: field("entity", 16, NativeScalar::Int32) },
                points: field("entity", 16, NativeScalar::Int32),
                normal_protection: Some(0.5),
                energy_protection: Some(0.7),
            }],
            power: vec![],
        };
        let values_clone = values.clone();
        let state = NativeModArmorState::new(def, declaration(), host(&values_clone)).unwrap();
        let armor = state.read(0).unwrap();
        assert_eq!(armor.regular, RegularArmorState::None);
        state
            .write(0, &ArmorState {
                regular: RegularArmorState::Q2 {
                    points: 100.0,
                    normal_protection: 0.5,
                    energy_protection: 0.7,
                    item: "q2:jacket".to_string(),
                },
                powered: PoweredProtectionState::None,
            })
            .unwrap();
        let after = state.read(0).unwrap();
        assert_eq!(after.regular, RegularArmorState::Q2 {
            points: 100.0,
            normal_protection: 0.5,
            energy_protection: 0.7,
            item: "q2:jacket".to_string(),
        });
    }

    #[test]
    fn none_definition_rejects_armor() {
        let values = Rc::new(StdRefCell::new(HashMap::new()));
        let state = NativeModArmorState::new(ArmorDefinition::None, declaration(), host(&values)).unwrap();
        let armor = state.read(0).unwrap();
        assert_eq!(armor.regular, RegularArmorState::None);
        let bad = state.write(
            0,
            &ArmorState {
                regular: RegularArmorState::Q2 {
                    points: 10.0,
                    normal_protection: 0.5,
                    energy_protection: 0.7,
                    item: "q2:jacket".to_string(),
                },
                powered: PoweredProtectionState::None,
            },
        );
        assert_eq!(bad.unwrap_err(), "Native owned actor declares no armor storage");
    }

    #[test]
    fn overlapping_fields_rejected() {
        let values = Rc::new(StdRefCell::new(HashMap::new()));
        let def = ArmorDefinition::Q2 {
            regular: vec![
                RegularItem {
                    item: "q2:jacket".to_string(),
                    selection: Selection::Positive { field: field("entity", 16, NativeScalar::Int32) },
                    points: field("entity", 16, NativeScalar::Int32),
                    normal_protection: Some(0.5),
                    energy_protection: Some(0.7),
                },
                RegularItem {
                    item: "q2:other".to_string(),
                    selection: Selection::Positive { field: field("entity", 18, NativeScalar::Int16) },
                    points: field("entity", 18, NativeScalar::Int16),
                    normal_protection: Some(0.5),
                    energy_protection: Some(0.7),
                },
            ],
            power: vec![],
        };
        let error = match NativeModArmorState::new(def, declaration(), host(&values)) {
            Ok(_) => panic!("overlapping armor fields must be rejected"),
            Err(error) => error,
        };
        assert_eq!(error, "Overlapping native armor fields have incompatible storage");
    }

    #[test]
    fn observe_reports_changes() {
        let values = Rc::new(StdRefCell::new(HashMap::new()));
        let def = ArmorDefinition::Q2 {
            regular: vec![RegularItem {
                item: "q2:jacket".to_string(),
                selection: Selection::Positive { field: field("entity", 16, NativeScalar::Int32) },
                points: field("entity", 16, NativeScalar::Int32),
                normal_protection: Some(0.5),
                energy_protection: Some(0.7),
            }],
            power: vec![],
        };
        let values_clone = values.clone();
        let state = NativeModArmorState::new(def, declaration(), host(&values_clone)).unwrap();
        let calls = Rc::new(StdRefCell::new(Vec::new()));
        let calls_clone = calls.clone();
        let changed = Rc::new(move |before: &ArmorState, after: &ArmorState| {
            calls_clone.borrow_mut().push((before.clone(), after.clone()));
        }) as Rc<dyn Fn(&ArmorState, &ArmorState)>;
        let observed = state
            .observe(0, changed, &|_a: i64, _b: i64, _c: i64, _cb: &dyn Fn()| -> Box<dyn FnOnce()> {
                Box::new(|| {})
            })
            .unwrap();
        observed.check(&|| Ok(ArmorState { regular: RegularArmorState::None, powered: PoweredProtectionState::None }));
        assert!(calls.borrow().is_empty());
        observed.check(&|| {
            Ok(ArmorState {
                regular: RegularArmorState::Q2 {
                    points: 50.0,
                    normal_protection: 0.5,
                    energy_protection: 0.7,
                    item: "q2:jacket".to_string(),
                },
                powered: PoweredProtectionState::None,
            })
        });
        assert_eq!(calls.borrow().len(), 1);
    }
}
