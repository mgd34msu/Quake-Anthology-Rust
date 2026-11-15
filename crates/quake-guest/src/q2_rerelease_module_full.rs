// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease guest module assembly.
//! Port of `src/compat/q2/rerelease/module.ts`
//! (`RereleaseGuestModule`, `fitRereleaseText`, `MissingRereleaseImport`,
//! `guestPointer`/`guestInt`/`guestBool`, `resultPointer`): one
//! interpreter, memory and synchronous runner serve both API tables.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_module_full;` to `lib.rs`.

use std::collections::BTreeMap;

use quake_contracts::execution::{GuestAddress, GuestCallResult, GuestCallValue};
use quake_contracts::protocol::Q2RereleaseUserCommand;

use crate::q2_rerelease_api::{
    cgame_exports, cgame_imports, game_exports, game_imports, get_api_signature, Entry, Signature,
};
use crate::q2_rerelease_bindings::EquipmentMovement;
use crate::q2_rerelease_layout::{
    export_table_layout, field_offset, import_table_layout, GuestLayout,
};
use crate::q2_rerelease_player_state::write_rerelease_user_command;

/// `usercmdLayout.byteLength` in `layouts.ts` (28 bytes).
pub const USERCMD_BYTE_LENGTH: usize = 28;

/// Guest call arguments for one rerelease import.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseImportCall {
    pub api: &'static str,
    pub name: &'static str,
    pub arguments: Vec<GuestCallValue>,
}

/// `MissingRereleaseImport` in `module.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingRereleaseImport {
    pub api: &'static str,
    pub name: &'static str,
    pub callback: Option<u64>,
}

impl std::fmt::Display for MissingRereleaseImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.callback {
            Some(address) => write!(
                f,
                "Missing Q2 rerelease {} import {} at 0x{address:x}",
                self.api, self.name
            ),
            None => write!(
                f,
                "Missing Q2 rerelease {} import {} at unknown",
                self.api, self.name
            ),
        }
    }
}

impl std::error::Error for MissingRereleaseImport {}

/// Runner seam (`GuestCallRunner.invoke` / `invokeLoading`).
pub trait RereleaseRunner {
    fn invoke(
        &mut self,
        target: u64,
        signature: &Signature,
        arguments: &[GuestCallValue],
        instruction_budget: u64,
    ) -> Result<GuestCallResult, String>;
    fn invoke_loading(
        &mut self,
        target: u64,
        signature: &Signature,
        arguments: &[GuestCallValue],
        instruction_budget: u64,
        next_frame: &mut dyn FnMut(),
    ) -> Result<GuestCallResult, String>;
}

/// Import dispatch seam (`options.invokeImport`).
pub trait RereleaseImportHost {
    fn invoke_import(&mut self, call: &RereleaseImportCall) -> Result<GuestCallResult, String>;
}

/// Import callback seam (`runner.options.callbacks.bind`): binds one
/// import slot and returns the guest callback address written into
/// the import table.
pub type RereleaseCallbackBinder<'a> = &'a dyn Fn(&'static str, &'static str, &Signature) -> u64;

/// `fitRereleaseText` in `module.ts`: peers supply userinfo and social
/// IDs, so oversized text is cut to the guest buffer rather than
/// refused.
pub fn fit_rerelease_text(text: &str, capacity: usize) -> String {
    let terminated = match text.find('\0') {
        Some(end) => &text[..end],
        None => text,
    };
    if terminated.len() < capacity {
        return terminated.to_string();
    }
    // TS module.ts searches UTF-16 units and measures the UTF-8 length of
    // each prefix; byte-index slicing would split multi-byte chars.
    let char_count = terminated.chars().count();
    let mut low = 0usize;
    let mut high = char_count;
    while low < high {
        let middle = (low + high).div_ceil(2);
        let prefix_bytes: usize = terminated
            .chars()
            .take(middle)
            .map(char::len_utf8)
            .sum();
        if prefix_bytes < capacity {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    terminated.chars().take(low).collect()
}

/// `guestPointer` in `module.ts`.
pub fn guest_pointer(value: Option<u64>) -> GuestCallValue {
    GuestCallValue::Pointer(value.map(|address| GuestAddress {
        address_space: "q2-rerelease".to_string(),
        byte_offset: address as i64,
    }))
}

/// `guestInt` in `module.ts`.
pub fn guest_int(value: i32) -> GuestCallValue {
    GuestCallValue::Int32(value)
}

/// `guestBool` in `module.ts`.
pub fn guest_bool(value: bool) -> GuestCallValue {
    GuestCallValue::Uint32(if value { 1 } else { 0 })
}

/// `resultPointer` in `module.ts`.
pub fn result_pointer(result: &GuestCallResult) -> Result<Option<u64>, String> {
    match result {
        GuestCallResult::Value(GuestCallValue::Pointer(address)) => {
            Ok(address.as_ref().map(|item| item.byte_offset as u64))
        }
        _ => Err("Guest pointer return required".to_string()),
    }
}

/// Guest memory backing the module: one allocation image with the
/// import/export tables living inside it.
pub struct RereleaseMemory {
    bytes: Vec<u8>,
    cursor: usize,
    free: Vec<(usize, usize)>,
    live: BTreeMap<u64, usize>,
}

impl RereleaseMemory {
    pub fn new(byte_length: usize) -> Self {
        Self {
            bytes: vec![0u8; byte_length],
            cursor: 0,
            free: Vec::new(),
            live: BTreeMap::new(),
        }
    }

    pub fn allocate(&mut self, byte_length: usize) -> u64 {
        if let Some(position) = self
            .free
            .iter()
            .position(|(_, length)| *length == byte_length)
        {
            let (offset, _) = self.free.remove(position);
            self.live.insert(offset as u64, byte_length);
            return offset as u64;
        }
        let offset = self.cursor;
        self.cursor += byte_length;
        if self.cursor > self.bytes.len() {
            // Bump overflow mirrors the TS allocator failure mode: the
            // image is undersized for this table.
            panic!(
                "Rerelease guest image exhausted: {} of {} bytes",
                self.cursor,
                self.bytes.len()
            );
        }
        self.live.insert(offset as u64, byte_length);
        offset as u64
    }

    pub fn unmap(&mut self, address: u64, byte_length: usize) {
        if self.live.remove(&address).is_some() {
            self.free.push((address as usize, byte_length));
        }
    }

    pub fn check(&self, address: u64, byte_length: usize) -> Result<(), String> {
        let offset = address as usize;
        let end = offset.checked_add(byte_length);
        if end.is_none_or(|end| end > self.bytes.len()) {
            return Err(format!(
                "Rerelease guest address 0x{address:x} spans {byte_length} bytes outside the image"
            ));
        }
        Ok(())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    pub fn read_pointer(&self, address: u64) -> Option<u64> {
        self.check(address, 8).ok()?;
        let offset = address as usize;
        let value = u64::from_le_bytes(self.bytes[offset..offset + 8].try_into().unwrap());
        if value == 0 {
            None
        } else {
            Some(value)
        }
    }

    pub fn write_pointer(&mut self, address: u64, value: Option<u64>) {
        self.check(address, 8)
            .unwrap_or_else(|error| panic!("{error}"));
        let offset = address as usize;
        self.bytes[offset..offset + 8].copy_from_slice(&value.unwrap_or(0).to_le_bytes());
    }

    pub fn read_int32(&self, address: u64) -> i32 {
        self.check(address, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        let offset = address as usize;
        i32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap())
    }

    pub fn write_int32(&mut self, address: u64, value: i32) {
        self.check(address, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        let offset = address as usize;
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_float32(&mut self, address: u64, value: f32) {
        self.check(address, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        let offset = address as usize;
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) {
        self.check(address, bytes.len())
            .unwrap_or_else(|error| panic!("{error}"));
        let offset = address as usize;
        self.bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
    }
}

/// `RereleaseModuleOptions` in `module.ts` (host seams excluded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseModuleOptions {
    pub frame_milliseconds: Option<i64>,
    pub instruction_budget: u64,
    pub loading_instruction_budget: u64,
    pub serialization_instruction_budget: u64,
}

impl Default for RereleaseModuleOptions {
    fn default() -> Self {
        Self {
            frame_milliseconds: None,
            instruction_budget: 2_000_000,
            loading_instruction_budget: 50_000_000,
            serialization_instruction_budget: 100_000_000,
        }
    }
}

/// Guest entry points of the image (`options.getGameApi` /
/// `options.getCgameApi`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseModuleEntry {
    pub game_api: u64,
    pub cgame_api: u64,
}

/// One entity slot of the live export table (`RawEntityView`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityView {
    pub slot: usize,
    pub address: u64,
    pub stride_bytes: usize,
}

/// `RawEntityTable` in `module.ts` (live export fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityTable {
    pub base: u64,
    pub stride_bytes: usize,
    pub count: usize,
    pub capacity: usize,
}

impl EntityTable {
    pub fn at_slot(&self, slot: usize) -> Result<EntityView, String> {
        if slot >= self.capacity {
            return Err("Q2 edict slot is outside source capacity".to_string());
        }
        Ok(EntityView {
            slot,
            address: self.base + slot as u64 * self.stride_bytes as u64,
            stride_bytes: self.stride_bytes,
        })
    }

    pub fn from_pointer(&self, address: u64) -> Result<EntityView, String> {
        if address < self.base {
            return Err("Pointer does not identify a Q2 edict".to_string());
        }
        let delta = address - self.base;
        let stride = self.stride_bytes as u64;
        if delta % stride != 0 || delta / stride >= self.capacity as u64 {
            return Err("Pointer does not identify a Q2 edict".to_string());
        }
        self.at_slot((delta / stride) as usize)
    }
}

#[allow(dead_code)]
struct EquipmentScope {
    client: u64,
    value: EquipmentMovement,
    applied: bool,
}

/// `RereleaseGuestModule` in `module.ts`.
pub struct RereleaseGuestModule<R, H> {
    memory: RereleaseMemory,
    runner: R,
    host: H,
    options: RereleaseModuleOptions,
    entry: RereleaseModuleEntry,
    game_import_address: u64,
    cgame_import_address: u64,
    game: Option<u64>,
    cgame: Option<u64>,
    command_records: Vec<u64>,
    command_depth: usize,
    movement: Option<u64>,
    input_bound: bool,
    equipment: Vec<EquipmentScope>,
}

impl<R: RereleaseRunner, H: RereleaseImportHost> RereleaseGuestModule<R, H> {
    pub fn new(
        mut memory: RereleaseMemory,
        runner: R,
        host: H,
        options: RereleaseModuleOptions,
        entry: RereleaseModuleEntry,
        bind_callback: RereleaseCallbackBinder<'_>,
    ) -> Result<Self, String> {
        let milliseconds = options.frame_milliseconds.unwrap_or(25);
        if milliseconds <= 0 || 1000 % milliseconds != 0 {
            return Err("Q2 source frame duration requires an integral tick rate".to_string());
        }
        let game_import_address = import_table(
            &mut memory,
            "game",
            &game_imports(),
            milliseconds,
            bind_callback,
        );
        let cgame_import_address = import_table(
            &mut memory,
            "cgame",
            &cgame_imports(),
            milliseconds,
            bind_callback,
        );
        Ok(Self {
            memory,
            runner,
            host,
            options,
            entry,
            game_import_address,
            cgame_import_address,
            game: None,
            cgame: None,
            command_records: Vec::new(),
            command_depth: 0,
            movement: None,
            input_bound: false,
            equipment: Vec::new(),
        })
    }

    pub fn memory(&self) -> &RereleaseMemory {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut RereleaseMemory {
        &mut self.memory
    }

    pub fn game_import_address(&self) -> u64 {
        self.game_import_address
    }

    pub fn cgame_import_address(&self) -> u64 {
        self.cgame_import_address
    }

    fn invoke(
        &mut self,
        target: u64,
        signature: &Signature,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let budget = self.options.instruction_budget;
        self.runner.invoke(target, signature, arguments, budget)
    }

    pub fn import_call(
        &mut self,
        api: &'static str,
        name: &'static str,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        self.host.invoke_import(&RereleaseImportCall {
            api,
            name,
            arguments: arguments.to_vec(),
        })
    }

    fn export_function(&self, table: u64, layout: &GuestLayout, name: &str) -> Result<u64, String> {
        let offset = field_offset(layout, name)?;
        let address = self
            .memory
            .read_pointer(table + offset as u64)
            .ok_or_else(|| format!("Q2 rerelease export {name} is null"))?;
        self.memory.check(address, 1)?;
        Ok(address)
    }

    fn entry<'a>(entries: &'a [Entry], api: &str, name: &str) -> Result<&'a Entry, String> {
        entries
            .iter()
            .find(|entry| entry.name == name)
            .ok_or_else(|| format!("Unknown {api} export {name}"))
    }

    pub fn bind_game(&mut self) -> Result<u64, String> {
        if let Some(game) = self.game {
            return Ok(game);
        }
        let table = self.game_import_address;
        let entry = self.entry.game_api;
        let result = self.invoke(entry, &get_api_signature(), &[guest_pointer(Some(table))])?;
        let address =
            result_pointer(&result)?.ok_or_else(|| "GetGameAPI returned null".to_string())?;
        self.memory.check(
            address,
            export_table_layout("game", &export_names(&game_exports())).byte_length,
        )?;
        if self.memory.read_int32(address) != 2023 {
            return Err("Q2 rerelease game API must be 2023".to_string());
        }
        self.game = Some(address);
        Ok(address)
    }

    pub fn bind_cgame(&mut self) -> Result<u64, String> {
        if let Some(cgame) = self.cgame {
            return Ok(cgame);
        }
        let table = self.cgame_import_address;
        let entry = self.entry.cgame_api;
        let result = self.invoke(entry, &get_api_signature(), &[guest_pointer(Some(table))])?;
        let address =
            result_pointer(&result)?.ok_or_else(|| "GetCGameAPI returned null".to_string())?;
        self.memory.check(
            address,
            export_table_layout("cgame", &export_names(&cgame_exports())).byte_length,
        )?;
        if self.memory.read_int32(address) != 2022 {
            return Err("Q2 rerelease cgame API must be 2022".to_string());
        }
        self.cgame = Some(address);
        Ok(address)
    }

    pub fn call_game(
        &mut self,
        name: &str,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let table = self.bind_game()?;
        let entry = Self::entry(&game_exports(), "game", name)?.clone();
        let address = self.export_function(
            table,
            &export_table_layout("game", &export_names(&game_exports())),
            name,
        )?;
        self.invoke(address, &entry.signature, arguments)
    }

    pub fn call_game_loading(
        &mut self,
        name: &str,
        arguments: &[GuestCallValue],
        next_frame: &mut dyn FnMut(),
    ) -> Result<GuestCallResult, String> {
        let budget = self.options.loading_instruction_budget;
        if self.game.is_none() {
            let entry = self.entry.game_api;
            let table = self.game_import_address;
            let result = self.runner.invoke_loading(
                entry,
                &get_api_signature(),
                &[guest_pointer(Some(table))],
                budget,
                next_frame,
            )?;
            let address =
                result_pointer(&result)?.ok_or_else(|| "GetGameAPI returned null".to_string())?;
            self.memory.check(
                address,
                export_table_layout("game", &export_names(&game_exports())).byte_length,
            )?;
            if self.memory.read_int32(address) != 2023 {
                return Err("Q2 rerelease game API must be 2023".to_string());
            }
            self.game = Some(address);
        }
        let table = self.game.unwrap();
        let entry = Self::entry(&game_exports(), "game", name)?.clone();
        let address = self.export_function(
            table,
            &export_table_layout("game", &export_names(&game_exports())),
            name,
        )?;
        let budget = match name {
            "WriteGameJson" | "WriteLevelJson" | "ReadGameJson" | "ReadLevelJson" => {
                self.options.serialization_instruction_budget
            }
            _ => self.options.loading_instruction_budget,
        };
        self.runner
            .invoke_loading(address, &entry.signature, arguments, budget, next_frame)
    }

    pub fn call_cgame(
        &mut self,
        name: &str,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let table = self.bind_cgame()?;
        let entry = Self::entry(&cgame_exports(), "cgame", name)?.clone();
        let address = self.export_function(
            table,
            &export_table_layout("cgame", &export_names(&cgame_exports())),
            name,
        )?;
        self.invoke(address, &entry.signature, arguments)
    }

    pub fn pre_init(&mut self) -> Result<(), String> {
        self.call_game("PreInit", &[])?;
        Ok(())
    }

    pub fn init(&mut self) -> Result<(), String> {
        self.call_game("Init", &[])?;
        Ok(())
    }

    pub fn prep_frame(&mut self) -> Result<(), String> {
        self.call_game("PrepFrame", &[])?;
        Ok(())
    }

    pub fn run_frame(&mut self, main_loop: bool) -> Result<(), String> {
        self.call_game("RunFrame", &[guest_bool(main_loop)])?;
        Ok(())
    }

    pub fn client_connect(
        &mut self,
        slot: usize,
        requested_userinfo: &str,
        requested_social_id: &str,
        is_bot: bool,
    ) -> Result<(bool, String), String> {
        let userinfo = fit_rerelease_text(requested_userinfo, 2048);
        let social_id = fit_rerelease_text(requested_social_id, 256);
        if userinfo.len() >= 2048
            || social_id.len() >= 256
            || userinfo.contains('\0')
            || social_id.contains('\0')
        {
            return Err("Rerelease client identity exceeds its source string limits".to_string());
        }
        let client = self.entities()?.at_slot(slot)?;
        let info = self.memory.allocate(2048);
        let social = self.string(&social_id);
        self.memory.write_bytes(info, userinfo.as_bytes());
        let result = self.call_game(
            "ClientConnect",
            &[
                guest_pointer(Some(client.address)),
                guest_pointer(Some(info)),
                guest_pointer(Some(social)),
                guest_bool(is_bot),
            ],
        );
        let output = self
            .memory
            .bytes()
            .get(info as usize..info as usize + 2048)
            .unwrap_or(&[])
            .to_vec();
        self.memory.unmap(info, 2048);
        self.memory
            .unmap(social, native_allocation_bytes(social_id.len() + 1));
        let result = result?;
        let GuestCallResult::Value(GuestCallValue::Uint32(accepted)) = result else {
            return Err("ClientConnect did not return its native boolean".to_string());
        };
        let end = output
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| "ClientConnect returned unterminated userinfo".to_string())?;
        Ok((
            accepted != 0,
            String::from_utf8_lossy(&output[..end]).to_string(),
        ))
    }

    pub fn client_begin(&mut self, slot: usize) -> Result<(), String> {
        let client = self.entities()?.at_slot(slot)?;
        self.call_game("ClientBegin", &[guest_pointer(Some(client.address))])?;
        Ok(())
    }

    pub fn client_disconnect(&mut self, slot: usize) -> Result<(), String> {
        let client = self.entities()?.at_slot(slot)?;
        self.call_game("ClientDisconnect", &[guest_pointer(Some(client.address))])?;
        Ok(())
    }

    /// `bindInputMovement` in `module.ts`: the movement `Pmove`
    /// entry is wrapped by the bound input owner. Errors on a second
    /// owner, exactly as TS.
    pub fn bind_input_movement(&mut self) -> Result<(), String> {
        if self.input_bound {
            return Err("Native Pmove already has an input owner".to_string());
        }
        self.input_bound = true;
        self.bind_movement()
    }

    /// The `Pmove` entry binding close in TS (the input boundary).
    pub fn release_input_movement(&mut self) {
        self.input_bound = false;
        self.release_movement();
    }

    fn release_movement(&mut self) {
        if self.input_bound || !self.equipment.is_empty() {
            return;
        }
        self.movement = None;
    }

    /// `#bindMovement` in `module.ts`: the `Pmove` entry interception
    /// state. The interception itself runs through the runner seam.
    fn bind_movement(&mut self) -> Result<(), String> {
        let table = self.bind_game()?;
        let address = self.export_function(
            table,
            &export_table_layout("game", &export_names(&game_exports())),
            "Pmove",
        )?;
        if self.movement.is_none() {
            self.movement = Some(address);
        }
        Ok(())
    }

    pub fn client_think(
        &mut self,
        slot: usize,
        command: Q2RereleaseUserCommand,
        equipment: Option<EquipmentMovement>,
    ) -> Result<(), String> {
        let client = self.entities()?.at_slot(slot)?;
        self.command_depth += 1;
        let depth = self.command_depth - 1;
        if depth >= self.command_records.len() {
            let address = self.memory.allocate(USERCMD_BYTE_LENGTH);
            self.command_records.push(address);
        }
        let address = self.command_records[depth];
        if equipment.is_some() || self.input_bound {
            self.bind_movement()?;
        }
        let mut buffer = vec![0u8; USERCMD_BYTE_LENGTH];
        write_rerelease_user_command(&mut buffer, &command);
        self.memory.write_bytes(address, &buffer);
        if let Some(value) = equipment {
            self.equipment.push(EquipmentScope {
                client: client.address,
                value,
                applied: false,
            });
        }
        let result = self.call_game(
            "ClientThink",
            &[
                guest_pointer(Some(client.address)),
                guest_pointer(Some(address)),
            ],
        );
        self.equipment.pop();
        self.release_movement();
        self.command_depth -= 1;
        result?;
        Ok(())
    }

    pub fn spawn_entities(
        &mut self,
        map: &str,
        entities: &str,
        spawnpoint: &str,
    ) -> Result<(), String> {
        let texts = [map, entities, spawnpoint];
        let addresses: Vec<u64> = texts.iter().map(|text| self.string(text)).collect();
        let arguments: Vec<GuestCallValue> = addresses
            .iter()
            .map(|address| guest_pointer(Some(*address)))
            .collect();
        let result = self.call_game("SpawnEntities", &arguments);
        for (index, address) in addresses.iter().enumerate() {
            let text = texts[index];
            self.memory
                .unmap(*address, native_allocation_bytes(text.len() + 1));
        }
        result?;
        Ok(())
    }

    pub fn string(&mut self, text: &str) -> u64 {
        let address = self.memory.allocate(text.len() + 1);
        self.memory.write_bytes(address, text.as_bytes());
        address
    }

    /// Export fields stay live: Init, spawn, load and frames can change
    /// this table.
    pub fn entities(&mut self) -> Result<EntityTable, String> {
        let table = self.bind_game()?;
        let layout = export_table_layout("game", &export_names(&game_exports()));
        let at =
            |name: &str| -> Result<u64, String> { Ok(table + field_offset(&layout, name)? as u64) };
        let base = self
            .memory
            .read_pointer(at("edicts")?)
            .ok_or_else(|| "Q2 game edicts are not initialized".to_string())?;
        let stride = read_u64_at(&self.memory, at("edict_size")?);
        let count = self.memory.read_int32(at("num_edicts")?);
        let capacity = self.memory.read_int32(at("max_edicts")?);
        let edict_length = crate::q2_rerelease_public_state::edict_layout().byte_length;
        if stride < edict_length as u64 || count < 0 || count > capacity {
            return Err("Invalid Q2 rerelease edict table".to_string());
        }
        Ok(EntityTable {
            base,
            stride_bytes: stride as usize,
            count: count as usize,
            capacity: capacity as usize,
        })
    }
}

fn read_u64_at(memory: &RereleaseMemory, address: u64) -> u64 {
    let offset = address as usize;
    u64::from_le_bytes(memory.bytes()[offset..offset + 8].try_into().unwrap())
}

fn import_table(
    memory: &mut RereleaseMemory,
    api: &'static str,
    entries: &[Entry],
    milliseconds: i64,
    bind_callback: RereleaseCallbackBinder<'_>,
) -> u64 {
    let names: Vec<&str> = entries.iter().map(|entry| entry.name).collect();
    let layout = import_table_layout(api, &names);
    let address = memory.allocate(layout.byte_length);
    memory.write_int32(address, (1000 / milliseconds) as i32);
    memory.write_float32(address + 4, milliseconds as f32 / 1000.0);
    memory.write_int32(address + 8, milliseconds as i32);
    for entry in entries {
        let offset = field_offset(&layout, entry.name).unwrap_or_else(|error| panic!("{error}"));
        let callback = bind_callback(api, entry.name, &entry.signature);
        memory.write_pointer(address + offset as u64, Some(callback));
    }
    address
}

fn export_names(entries: &[Entry]) -> Vec<&'static str> {
    entries.iter().map(|entry| entry.name).collect()
}

/// `nativeAllocationBytes` in `guest/runtime/common/memory.ts`:
/// the byte length of a string allocation including its terminator.
pub fn native_allocation_bytes(byte_length: usize) -> usize {
    byte_length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_text_cuts_to_capacity() {
        assert_eq!(fit_rerelease_text("abc", 2048), "abc");
        assert_eq!(fit_rerelease_text("a\0b", 2048), "a");
        let long = "é".repeat(2000);
        assert!(fit_rerelease_text(&long, 256).len() < 256);
        // TS returns "hél" (3 chars, 4 bytes); .len() is bytes.
        assert_eq!(fit_rerelease_text("héllo", 5).chars().count(), 3);
    }

    #[test]
    fn call_values_encode() {
        assert_eq!(guest_int(1), GuestCallValue::Int32(1));
        assert_eq!(guest_bool(true), GuestCallValue::Uint32(1));
        let pointer = guest_pointer(Some(16));
        assert!(matches!(pointer, GuestCallValue::Pointer(Some(_))));
        assert_eq!(
            result_pointer(&GuestCallResult::Value(pointer)).unwrap(),
            Some(16)
        );
        assert!(result_pointer(&GuestCallResult::Void).is_err());
    }

    #[test]
    fn memory_round_trip() {
        let mut memory = RereleaseMemory::new(1024);
        let address = memory.allocate(256);
        assert_eq!(address, 0);
        memory.write_int32(address, 7);
        assert_eq!(memory.read_int32(address), 7);
        memory.write_pointer(address + 8, Some(4));
        assert_eq!(memory.read_pointer(address + 8), Some(4));
        memory.write_pointer(address + 8, None);
        assert_eq!(memory.read_pointer(address + 8), None);
        memory.unmap(address, 256);
        assert_eq!(memory.allocate(256), address, "unmapped slots recycle");
        assert!(memory.check(2048, 1).is_err());
    }

    #[test]
    fn entity_table_from_pointer() {
        let table = EntityTable {
            base: 100,
            stride_bytes: 64,
            count: 4,
            capacity: 8,
        };
        assert_eq!(table.at_slot(2).unwrap().address, 228);
        assert_eq!(table.from_pointer(228).unwrap().slot, 2);
        assert!(table.from_pointer(101).is_err());
        assert!(table.at_slot(8).is_err());
    }

    #[test]
    fn missing_import_message() {
        let error = MissingRereleaseImport {
            api: "game",
            name: "Broadcast_Print",
            callback: Some(0x1a2b),
        };
        assert_eq!(
            error.to_string(),
            "Missing Q2 rerelease game import Broadcast_Print at 0x1a2b"
        );
        let unknown = MissingRereleaseImport {
            api: "cgame",
            name: "Draw",
            callback: None,
        };
        assert!(unknown.to_string().ends_with("at unknown"));
    }
}
