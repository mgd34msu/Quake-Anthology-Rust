// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM module and execution dispatch.
//! Port of `src/compat/qvm/module.ts` (`QvmModule`, `qvmApi`,
//! `qvmNumericProfile`, `qvmSemanticsFromCvar`, `qvmArguments`),
//! `src/compat/qvm/game.ts` (`QvmGame`), `src/compat/qvm/cgame.ts`
//! (`QvmCgame`) and `src/compat/qvm/ui.ts` (`QvmUi`). Entry
//! dispatch runs the release interpreter over the parsed image;
//! syscalls route through `qvm_syscall_host`.

use std::collections::HashMap;

use quake_contracts::execution::{GuestCallResult, GuestCallbackReference, Q3ApiIdentity};
use quake_contracts::numeric::NumericProfile;

use crate::qvm_common::QvmCalendar;
use crate::qvm_image::{parse_qvm, QvmImage, QvmOpcode, QVM_MAGIC};
use crate::qvm_image_header::parse_qvm_restart;
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_limits::{QVM_INSTRUCTION_BUDGET, QVM_MAX_RETURN_WORDS};
use crate::qvm_memory::QvmMemory;
use crate::qvm_operations::{eval_binary, eval_branch, eval_unary};
use crate::qvm_syscall_host::{run_system_call, QvmSyscallHost};

/// Instruction semantics (`QvmSemantics`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmSemantics {
    Compiled,
    Interpreted,
}

pub fn qvm_numeric_profile() -> NumericProfile {
    NumericProfile::q3_binary32()
}

/// `qvmApi`: role identity with profile-specific version.
pub fn qvm_api(role: QvmRole, profile: AbiProfile) -> (String, i32) {
    let version = match role {
        QvmRole::Qagame => {
            if profile == AbiProfile::Q3Modern {
                8
            } else {
                7
            }
        }
        QvmRole::Cgame => {
            if profile == AbiProfile::Q3Modern {
                4
            } else {
                3
            }
        }
        QvmRole::Ui => {
            if profile == AbiProfile::Q3Modern {
                6
            } else {
                4
            }
        }
    };
    let kind = match role {
        QvmRole::Qagame => "q3-qagame",
        QvmRole::Cgame => "q3-cgame",
        QvmRole::Ui => "q3-ui",
    };
    (kind.to_string(), version)
}

/// `qvmSemanticsFromCvar`: `vm_game`/`vm_cgame`/`vm_ui` cvar 1
/// selects interpreted semantics; 0 and 2 are compiled.
pub fn qvm_semantics_from_cvar(role: QvmRole, integer_value: i32) -> QvmSemantics {
    let name = match role {
        QvmRole::Qagame => "vm_game",
        QvmRole::Cgame => "vm_cgame",
        QvmRole::Ui => "vm_ui",
    };
    let _ = name;
    if integer_value == 1 {
        QvmSemantics::Interpreted
    } else {
        QvmSemantics::Compiled
    }
}

/// `qvmArguments`: pad to ten words; more than ten faults.
pub fn qvm_arguments(words: &[i32]) -> Result<[i32; 10], String> {
    if words.len() > 10 {
        return Err("QVM entry accepts at most ten argument words".to_string());
    }
    let mut out = [0i32; 10];
    for (index, value) in words.iter().enumerate() {
        out[index] = *value;
    }
    Ok(out)
}

/// Host checkpoint surface (`QvmHostState`).
pub trait QvmHostState {
    fn checkpoint_bytes(&mut self) -> (Vec<u8>, Vec<u8>, Vec<u8>);
    fn restore_bytes(
        &mut self,
        host_bytes: &[u8],
        random_bytes: &[u8],
        callback_bytes: &[u8],
    ) -> Result<(), String>;
}

/// Export numbers (`QvmGameExport` / UI / cgame).
pub mod export {
    pub const GAME_INIT: i32 = 0;
    pub const GAME_SHUTDOWN: i32 = 1;
    pub const GAME_CLIENT_CONNECT: i32 = 2;
    pub const GAME_CLIENT_BEGIN: i32 = 3;
    pub const GAME_CLIENT_USERINFO_CHANGED: i32 = 4;
    pub const GAME_CLIENT_DISCONNECT: i32 = 5;
    pub const GAME_CLIENT_COMMAND: i32 = 6;
    pub const GAME_CLIENT_THINK: i32 = 7;
    pub const GAME_RUN_FRAME: i32 = 8;
    pub const GAME_CONSOLE_COMMAND: i32 = 9;
    pub const BOTAI_START_FRAME: i32 = 10;

    pub const CG_INIT: i32 = 0;
    pub const CG_SHUTDOWN: i32 = 1;
    pub const CG_CONSOLE_COMMAND: i32 = 2;
    pub const CG_DRAW_ACTIVE_FRAME: i32 = 3;
    pub const CG_CROSSHAIR_PLAYER: i32 = 4;
    pub const CG_LAST_ATTACKER: i32 = 5;
    pub const CG_KEY_EVENT: i32 = 6;
    pub const CG_MOUSE_EVENT: i32 = 7;
    pub const CG_EVENT_HANDLING: i32 = 8;
    pub const CG_LAST_ATTACKER_EXPORT: i32 = 5;

    pub const UI_GETAPIVERSION: i32 = 0;
    pub const UI_INIT: i32 = 1;
    pub const UI_SHUTDOWN: i32 = 2;
    pub const UI_KEY_EVENT: i32 = 3;
    pub const UI_MOUSE_EVENT: i32 = 4;
    pub const UI_REFRESH: i32 = 5;
    pub const UI_IS_FULLSCREEN: i32 = 6;
    pub const UI_SET_ACTIVE_MENU: i32 = 7;
    pub const UI_CONSOLE_COMMAND: i32 = 8;
    pub const UI_DRAW_CONNECT_SCREEN: i32 = 9;
    pub const UI_HASUNIQUECDKEY: i32 = 10;
}

/// QVM function hook binding kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindScope {
    Calls,
    Invocations,
}

fn opcode_name(opcode: u8) -> Option<&'static str> {
    Some(match opcode {
        0 => "UNDEF",
        1 => "IGNORE",
        2 => "BREAK",
        3 => "ENTER",
        4 => "LEAVE",
        5 => "CALL",
        6 => "PUSH",
        7 => "POP",
        8 => "CONST",
        9 => "LOCAL",
        10 => "JUMP",
        11 => "EQ",
        12 => "NE",
        13 => "LTI",
        14 => "LEI",
        15 => "GTI",
        16 => "GEI",
        17 => "LTU",
        18 => "LEU",
        19 => "GTU",
        20 => "GEU",
        21 => "EQF",
        22 => "NEF",
        23 => "LTF",
        24 => "LEF",
        25 => "GTF",
        26 => "GEF",
        27 => "LOAD1",
        28 => "LOAD2",
        29 => "LOAD4",
        30 => "STORE1",
        31 => "STORE2",
        32 => "STORE4",
        33 => "ARG",
        34 => "BLOCK_COPY",
        35 => "SEX8",
        36 => "SEX16",
        37 => "NEGI",
        38 => "ADD",
        39 => "SUB",
        40 => "DIVI",
        41 => "DIVU",
        42 => "MODI",
        43 => "MODU",
        44 => "MULI",
        45 => "MULU",
        46 => "BAND",
        47 => "BOR",
        48 => "BXOR",
        49 => "BCOM",
        50 => "LSH",
        51 => "RSHI",
        52 => "RSHU",
        53 => "NEGF",
        54 => "ADDF",
        55 => "SUBF",
        56 => "DIVF",
        57 => "MULF",
        58 => "CVIF",
        59 => "CVFI",
        _ => return None,
    })
}

fn binary_name(opcode: u8) -> Option<&'static str> {
    Some(match opcode {
        38 => "ADD",
        39 => "SUB",
        40 => "DIVI",
        41 => "DIVU",
        42 => "MODI",
        43 => "MODU",
        44 => "MULI",
        45 => "MULU",
        46 => "BAND",
        47 => "BOR",
        48 => "BXOR",
        50 => "LSH",
        51 => "RSHI",
        52 => "RSHU",
        54 => "ADDF",
        55 => "SUBF",
        56 => "DIVF",
        57 => "MULF",
        _ => return None,
    })
}

fn branch_name(opcode: u8) -> Option<&'static str> {
    Some(match opcode {
        11 => "EQ",
        12 => "NE",
        13 => "LTI",
        14 => "LEI",
        15 => "GTI",
        16 => "GEI",
        17 => "LTU",
        18 => "LEU",
        19 => "GTU",
        20 => "GEU",
        21 => "EQF",
        22 => "NEF",
        23 => "LTF",
        24 => "LEF",
        25 => "GTF",
        26 => "GEF",
        _ => return None,
    })
}

struct Operands {
    cells: Vec<Option<i32>>,
}

impl Operands {
    fn new() -> Self {
        Self { cells: Vec::new() }
    }
    fn count(&self) -> usize {
        self.cells.len()
    }
    fn reserve(&mut self) -> Result<(), String> {
        if self.cells.len() >= 255 {
            return Err("QVM operand stack overflow".to_string());
        }
        self.cells.push(None);
        Ok(())
    }
    fn push(&mut self, value: i32) -> Result<(), String> {
        self.reserve()?;
        let depth = self.cells.len() - 1;
        self.cells[depth] = Some(value);
        Ok(())
    }
    fn peek(&self) -> Result<i32, String> {
        match self.cells.last() {
            Some(Some(value)) => Ok(*value),
            Some(None) => Err("QVM reads an uninitialized operand".to_string()),
            None => Err("QVM operand stack underflow".to_string()),
        }
    }
    fn set(&mut self, value: i32) -> Result<(), String> {
        if self.cells.is_empty() {
            return Err("QVM operand stack underflow".to_string());
        }
        let depth = self.cells.len() - 1;
        self.cells[depth] = Some(value);
        Ok(())
    }
    fn pop(&mut self) -> Result<i32, String> {
        let value = self.peek()?;
        self.cells.pop();
        Ok(value)
    }
    fn drop(&mut self) -> Result<(), String> {
        if self.cells.is_empty() {
            return Err("QVM operand stack underflow".to_string());
        }
        self.cells.pop();
        Ok(())
    }
    fn result(&self) -> Result<i32, String> {
        if self.cells.len() != 1 {
            return Err(format!("Interpreter error: opStack = {}", self.cells.len()));
        }
        self.peek()
    }
}

/// One source VM instance (`QvmModule`).
pub struct QvmModule<H: QvmSyscallHost> {
    module: String,
    role: QvmRole,
    abi_profile: AbiProfile,
    semantics: QvmSemantics,
    image: QvmImage,
    code: Vec<u8>,
    memory: QvmMemory,
    host: H,
    host_state: Option<Box<dyn QvmHostState>>,
    program_stack: usize,
    command_arguments: Vec<String>,
    active: bool,
    retired: bool,
    break_count: u32,
    hooks: HashMap<usize, ()>,
    magic: i32,
    api_kind: String,
    api_version: i32,
}

impl<H: QvmSyscallHost> QvmModule<H> {
    /// Load the image, allocate guest memory and validate UI version.
    pub fn load(
        module: String,
        role: QvmRole,
        abi_profile: AbiProfile,
        bytes: &[u8],
        host: H,
    ) -> Result<Self, String> {
        Self::load_with_semantics(module, role, abi_profile, bytes, host, QvmSemantics::Compiled)
    }

    pub fn load_with_semantics(
        module: String,
        role: QvmRole,
        abi_profile: AbiProfile,
        bytes: &[u8],
        host: H,
        semantics: QvmSemantics,
    ) -> Result<Self, String> {
        let image = parse_qvm(bytes)?;
        let start = image.code_offset as usize;
        let end = start + image.code_length as usize;
        let code = bytes[start..end].to_vec();
        let mut allocation = vec![0u8; image.allocated_data_length as usize];
        allocation[..image.initialized_data.len()].copy_from_slice(&image.initialized_data);
        let memory = QvmMemory::new(allocation)?;
        let program_stack = memory.bytes().len();
        let (api_kind, api_version) = qvm_api(role, abi_profile);
        let mut module = Self {
            module: module.clone(),
            role,
            abi_profile,
            semantics,
            image,
            code,
            memory,
            host,
            host_state: None,
            program_stack,
            command_arguments: Vec::new(),
            active: false,
            retired: false,
            break_count: 0,
            hooks: HashMap::new(),
            magic: QVM_MAGIC,
            api_kind,
            api_version,
        };
        if role == QvmRole::Ui {
            let version = module.call(&[export::UI_GETAPIVERSION], 0)?;
            module.validate_ui_version(version)?;
        }
        Ok(module)
    }

    pub fn module_identity(&self) -> &str {
        &self.module
    }

    pub fn role(&self) -> QvmRole {
        self.role
    }

    pub fn abi_profile(&self) -> AbiProfile {
        self.abi_profile
    }

    pub fn api_version(&self) -> i32 {
        self.api_version
    }

    pub fn api_kind(&self) -> &str {
        &self.api_kind
    }

    pub fn magic(&self) -> i32 {
        self.magic
    }

    pub fn numeric(&self) -> NumericProfile {
        qvm_numeric_profile()
    }

    pub fn break_count(&self) -> u32 {
        self.break_count
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_retired(&self) -> bool {
        self.retired
    }

    pub fn memory_bytes(&self) -> &[u8] {
        self.memory.bytes()
    }

    pub fn set_host_state(&mut self, state: Box<dyn QvmHostState>) {
        self.host_state = Some(state);
    }

    fn validate_ui_version(&mut self, version: i32) -> Result<(), String> {
        if self.abi_profile != AbiProfile::Q3Modern && version != 4 {
            return Err(format!("Legacy User Interface is version {}, expected 4", version));
        }
        if version != 4 && version != 6 {
            return Err(format!("User Interface is version {}, expected 6", version));
        }
        self.api_version = version;
        Ok(())
    }

    fn live(&self) -> Result<(), String> {
        if self.retired {
            return Err(format!("{} QVM module has been retired", role_name(self.role)));
        }
        Ok(())
    }

    fn bind_entry(&mut self, instruction_index: usize, _scope: BindScope) -> Result<(), String> {
        self.live()?;
        let instruction = self.image.instructions.get(instruction_index);
        match instruction {
            Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
            _ => return Err("QVM hook requires a function entry instruction".to_string()),
        }
        if self.hooks.contains_key(&instruction_index) {
            return Err("QVM function already has a hook".to_string());
        }
        self.hooks.insert(instruction_index, ());
        Ok(())
    }

    fn unbind_entry(&mut self, instruction_index: usize) {
        self.hooks.remove(&instruction_index);
    }

    /// Bind a source CALL target (original body still runs; the host
    /// hook owns the replacement decision through `host_state`).
    pub fn bind_function(&mut self, instruction_index: usize) -> Result<(), String> {
        self.bind_entry(instruction_index, BindScope::Calls)
    }

    pub fn bind_invocation(&mut self, instruction_index: usize) -> Result<(), String> {
        self.bind_entry(instruction_index, BindScope::Invocations)
    }

    pub fn unbind_function(&mut self, instruction_index: usize) {
        self.unbind_entry(instruction_index);
    }

    fn target_pc(&self, index: usize) -> Result<usize, String> {
        self.image
            .instructions
            .get(index)
            .map(|instruction| instruction.byte_offset)
            .ok_or_else(|| format!("invalid QVM instruction index {}", index))
    }

    fn code_word(&self, pc: usize) -> Result<i32, String> {
        if pc + 4 > self.code.len() {
            return Err("QVM code is truncated".to_string());
        }
        Ok(i32::from_le_bytes([
            self.code[pc],
            self.code[pc + 1],
            self.code[pc + 2],
            self.code[pc + 3],
        ]))
    }

    fn stack(&self, address: usize) -> Result<usize, String> {
        if address % 4 != 0 {
            return Err("QVM program stack is misaligned".to_string());
        }
        if address > self.memory.bytes().len() {
            return Err(format!("QVM program stack {} exceeds allocation", address));
        }
        Ok(address)
    }

    fn read_word(&self, address: usize) -> Result<i32, String> {
        let bytes = self.memory.bytes();
        if address + 4 > bytes.len() {
            return Err("QVM memory access exceeds allocation".to_string());
        }
        Ok(i32::from_le_bytes(bytes[address..address + 4].try_into().unwrap()))
    }

    fn write_word(&mut self, address: usize, value: i32) -> Result<(), String> {
        if address + 4 > self.memory.bytes().len() {
            return Err("QVM memory access exceeds allocation".to_string());
        }
        let position = address;
        self.memory.write_i32_le(position, value)?;
        Ok(())
    }

    fn mask(&self, value: i32) -> usize {
        (value as u32 as usize) & (self.image.data_mask as usize)
    }
}

fn role_name(role: QvmRole) -> &'static str {
    match role {
        QvmRole::Qagame => "qagame",
        QvmRole::Cgame => "cgame",
        QvmRole::Ui => "ui",
    }
}

impl<H: QvmSyscallHost> QvmModule<H> {
    /// Entry dispatch (`call`): ten public words at index 0.
    pub fn call(&mut self, words: &[i32], instruction_index: usize) -> Result<i32, String> {
        self.live()?;
        if self.active {
            return Err("QVM is already active; recursive calls belong to the current syscall".to_string());
        }
        let padded = if instruction_index == 0 || words.len() <= 10 {
            let args = qvm_arguments(words)?;
            args.to_vec()
        } else {
            words.to_vec()
        };
        self.active = true;
        let saved_stack = self.program_stack;
        let result = self.execute_entry(&padded, instruction_index, saved_stack);
        self.program_stack = saved_stack;
        self.active = false;
        result
    }

    pub fn command(&mut self, words: &[i32], arguments: Vec<String>) -> Result<i32, String> {
        let previous = std::mem::replace(&mut self.command_arguments, arguments);
        let result = self.call(words, 0);
        self.command_arguments = previous;
        result
    }

    pub fn invoke_callback(
        &mut self,
        module: &str,
        instruction_index: usize,
        words: &[i32],
    ) -> Result<GuestCallResult, String> {
        if module != self.module {
            return Err("QVM callback belongs to a different execution owner".to_string());
        }
        let result = self.call(words, instruction_index)?;
        Ok(GuestCallResult::Value(
            quake_contracts::execution::GuestCallValue::Int32(result),
        ))
    }

    pub fn invoke_guest(
        &mut self,
        reference: &GuestCallbackReference,
        arguments: &[quake_contracts::execution::GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let GuestCallbackReference::Qvm { module, instruction_index } = reference else {
            return Err("QVM callback belongs to a different execution owner".to_string());
        };
        if module != &self.module {
            return Err("QVM callback belongs to a different execution owner".to_string());
        }
        let mut words = Vec::with_capacity(arguments.len());
        for value in arguments {
            match value {
                quake_contracts::execution::GuestCallValue::Int32(word) => words.push(*word),
                quake_contracts::execution::GuestCallValue::Uint32(word) => {
                    if *word > 0xffff_ffff {
                        return Err("Invalid QVM unsigned word".to_string());
                    }
                    words.push(*word as i32);
                }
                quake_contracts::execution::GuestCallValue::Float32(value) => {
                    words.push(value.to_bits() as i32);
                }
                quake_contracts::execution::GuestCallValue::Pointer(address) => {
                    match address {
                        None => words.push(0),
                        Some(address) => {
                            let offset = address.byte_offset;
                            if offset < 0 || offset > self.memory.bytes().len() as i64 {
                                return Err("QVM address exceeds allocation".to_string());
                            }
                            words.push(if offset == 0 {
                                self.memory.bytes().len() as i32
                            } else {
                                offset as i32
                            });
                        }
                    }
                }
                other => {
                    return Err(format!(
                        "QVM callback requires ABI lowering for {}",
                        guest_value_kind(other)
                    ));
                }
            }
        }
        self.invoke_callback(module, *instruction_index, &words)
    }

    pub fn restart(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.live()?;
        if self.active {
            return Err("Cannot restart an active QVM".to_string());
        }
        let image = crate::qvm_image_header::parse_qvm_restart(bytes)?;
        if image.allocated_data_length > self.memory.bytes().len() as i64 {
            return Err("QVM restart would exceed its original allocation".to_string());
        }
        let length = self.memory.bytes().len();
        for offset in 0..length {
            self.memory.write_bytes(offset, &[0u8; 1])?;
        }
        self.memory.write_bytes(0, &image.initialized_data)?;
        Ok(())
    }

    pub fn checkpoint(&mut self) -> Result<Vec<u8>, String> {
        self.live()?;
        if self.active {
            return Err("QVM checkpoints require a completed source call".to_string());
        }
        let Some(state) = self.host_state.as_mut() else {
            return Err("QVM host has not bound checkpoint services".to_string());
        };
        let (host, random, callbacks) = state.checkpoint_bytes();
        let mut out = Vec::new();
        out.extend_from_slice(&self.memory.bytes());
        out.extend_from_slice(&(host.len() as u32).to_le_bytes());
        out.extend_from_slice(&host);
        out.extend_from_slice(&(random.len() as u32).to_le_bytes());
        out.extend_from_slice(&random);
        out.extend_from_slice(&(callbacks.len() as u32).to_le_bytes());
        out.extend_from_slice(&callbacks);
        out.extend_from_slice(&(self.program_stack as u32).to_le_bytes());
        Ok(out)
    }

    pub fn restore(&mut self, checkpoint: &[u8]) -> Result<(), String> {
        self.live()?;
        if self.active {
            return Err("Cannot restore an active QVM".to_string());
        }
        let memory_len = self.memory.bytes().len();
        if checkpoint.len() < memory_len + 16 {
            return Err("QVM checkpoint is truncated".to_string());
        }
        let data = &checkpoint[..memory_len];
        let mut cursor = memory_len;
        let host_len = u32::from_le_bytes(checkpoint[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        let host = &checkpoint[cursor..cursor + host_len];
        cursor += host_len;
        let random_len = u32::from_le_bytes(checkpoint[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        let random = &checkpoint[cursor..cursor + random_len];
        cursor += random_len;
        let callbacks_len = u32::from_le_bytes(checkpoint[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        let callbacks = &checkpoint[cursor..cursor + callbacks_len];
        cursor += callbacks_len;
        let stack = u32::from_le_bytes(checkpoint[cursor..cursor + 4].try_into().unwrap()) as usize;
        if stack != memory_len {
            return Err("QVM checkpoint contains a suspended execution stack".to_string());
        }
        let Some(state) = self.host_state.as_mut() else {
            return Err("QVM host has not bound checkpoint services".to_string());
        };
        self.memory.write_bytes(0, data)?;
        state.restore_bytes(host, random, callbacks)?;
        self.program_stack = stack;
        Ok(())
    }

    pub fn retire(&mut self) -> Result<(), String> {
        self.memory.close()?;
        self.retired = true;
        Ok(())
    }

    fn execute_entry(
        &mut self,
        args: &[i32],
        instruction_index: usize,
        entry_stack: usize,
    ) -> Result<i32, String> {
        if instruction_index == 0 && args.len() != 10 {
            return Err("QVM vmMain requires ten public argument words".to_string());
        }
        if instruction_index != 0 {
            if args.len() > crate::qvm_image::QVM_MAX_PRIVATE_ARGUMENT_WORDS {
                return Err("QVM private call exceeds OP_ARG argument capacity".to_string());
            }
            let instruction = self.image.instructions.get(instruction_index);
            match instruction {
                Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
                _ => return Err("QVM private invocation requires an original function entry".to_string()),
            }
        }
        let argument_words = args.len().max(10);
        let sp = self.stack(entry_stack - 8 - argument_words * 4)?;
        self.write_word(sp, -1)?;
        self.write_word(sp + 4, 0)?;
        for (index, value) in args.iter().enumerate() {
            self.write_word(sp + 8 + index * 4, *value)?;
        }
        self.program_stack = sp - 4;
        let result = self.run_loop(sp, instruction_index);
        self.program_stack = entry_stack;
        result
    }

    fn run_loop(&mut self, entry_sp: usize, instruction_index: usize) -> Result<i32, String> {
        let mut pc = self.target_pc(instruction_index)?;
        let mut sp = entry_sp;
        let mut operands = Operands::new();
        let mut returns: Vec<(usize, usize)> = Vec::new();
        let mut executed: u64 = 0;
        loop {
            executed += 1;
            if executed > QVM_INSTRUCTION_BUDGET as u64 {
                return Err("VM instruction budget exceeded".to_string());
            }
            if pc >= self.code.len() {
                return Err("VM pc out of range".to_string());
            }
            let opcode = self.code[pc];
            pc += 1;
            let _ = opcode_name(opcode);
            match opcode {
                0 | 1 => {}
                2 => {
                    self.break_count = self.break_count.wrapping_add(1);
                }
                8 => {
                    let value = self.code_word(pc)?;
                    pc += 4;
                    operands.push(value)?;
                }
                9 => {
                    let offset = self.code_word(pc)?;
                    pc += 4;
                    operands.push((sp as i32).wrapping_add(offset))?;
                }
                6 => {
                    operands.reserve()?;
                }
                7 => {
                    operands.drop()?;
                }
                3 => {
                    let size = self.code_word(pc)?;
                    pc += 4;
                    if size < 0 || size % 4 != 0 {
                        return Err("QVM evaluation stack would overlap source data".to_string());
                    }
                    sp = self.stack(sp.checked_sub(size as usize).ok_or("QVM program stack is misaligned")?)?;
                }
                4 => {
                    let size = self.code_word(pc)?;
                    pc += 4;
                    sp = self.stack(sp + size as usize)?;
                    if let Some((caller_sp, return_pc)) = returns.pop() {
                        if caller_sp != sp {
                            return Err("QVM function returned with an invalid program stack".to_string());
                        }
                        pc = return_pc;
                        continue;
                    }
                    if sp == entry_sp {
                        return operands.pop();
                    }
                    let target = self.read_word(sp)?;
                    if target == -1 {
                        return operands.result();
                    }
                    pc = target as usize;
                }
                5 => {
                    let return_pc = pc;
                    self.write_word(sp, pc as i32)?;
                    let target = operands.pop()?;
                    if target >= 0 {
                        let target_index = target as usize;
                        let target_byte = self.target_pc(target_index)?;
                        if self.semantics == QvmSemantics::Compiled {
                            if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                return Err("VM call depth exceeded".to_string());
                            }
                            returns.push((sp, return_pc));
                        }
                        pc = target_byte;
                    } else {
                        let trap_number = -1 - target;
                        self.write_word(sp + 4, trap_number)?;
                        let window_start = sp + 4;
                        let window_len = self.memory.bytes().len() - window_start;
                        let words_bytes = self.memory.bytes()[window_start..window_start + window_len].to_vec();
                        let role = self.role;
                        let abi = self.abi_profile;
                        let command_args = self.command_arguments.clone();
                        let program_stack = self.program_stack;
                        self.program_stack = sp - 4;
                        let host_result = {
                            let memory = &mut self.memory;
                            run_system_call(role, abi, &mut self.host, &words_bytes, memory, &command_args)
                        };
                        self.program_stack = program_stack;
                        let value = host_result?;
                        operands.push(value)?;
                        pc = if self.semantics == QvmSemantics::Compiled {
                            return_pc
                        } else {
                            self.read_word(sp)? as usize
                        };
                    }
                }
                10 => {
                    let target = operands.pop()?;
                    if target < 0 {
                        return Err(format!("invalid QVM instruction index {}", target));
                    }
                    pc = self.target_pc(target as usize)?;
                }
                11..=26 => {
                    let right = operands.pop()?;
                    let left = operands.pop()?;
                    let target = self.code_word(pc)?;
                    let taken = eval_branch(branch_name(opcode).unwrap(), left, right)?;
                    pc += 4;
                    if taken {
                        if target < 0 {
                            return Err(format!("invalid QVM instruction index {}", target));
                        }
                        pc = self.target_pc(target as usize)?;
                    }
                }
                27 => {
                    let address = self.mask(operands.peek()?);
                    let bytes = self.memory.bytes();
                    if address >= bytes.len() {
                        return Err("QVM data load is out of range".to_string());
                    }
                    operands.set(bytes[address] as i32)?;
                }
                28 => {
                    let address = self.mask(operands.peek()?);
                    let bytes = self.memory.bytes();
                    if address + 2 > bytes.len() {
                        return Err("QVM memory access exceeds allocation".to_string());
                    }
                    operands.set(u16::from_le_bytes(bytes[address..address + 2].try_into().unwrap()) as i32)?;
                }
                29 => {
                    let address = self.mask(operands.peek()?);
                    operands.set(self.read_word(address)?)?;
                }
                30 => {
                    let value = operands.pop()?;
                    let address = self.mask(operands.pop()?);
                    if address >= self.memory.bytes().len() {
                        return Err("QVM data store is out of range".to_string());
                    }
                    self.memory.write_bytes(address, &[value as u8])?;
                }
                31 => {
                    let value = operands.pop()?;
                    let address = self.mask(operands.pop()?) & !1;
                    if address + 2 > self.memory.bytes().len() {
                        return Err("QVM memory access exceeds allocation".to_string());
                    }
                    self.memory.write_bytes(address, &(value as u16).to_le_bytes())?;
                }
                32 => {
                    let value = operands.pop()?;
                    let address = self.mask(operands.pop()?) & !3;
                    self.write_word(address, value)?;
                }
                33 => {
                    if pc >= self.code.len() {
                        return Err("QVM code is truncated".to_string());
                    }
                    let offset = self.code[pc] as i32;
                    pc += 1;
                    let value = operands.pop()?;
                    self.write_word((sp as i32).wrapping_add(offset) as usize, value)?;
                }
                34 => {
                    let source = operands.pop()?;
                    let destination = operands.pop()?;
                    let count = self.code_word(pc)?;
                    pc += 4;
                    if self.semantics == QvmSemantics::Interpreted {
                        let from = self.mask(source);
                        let to = self.mask(destination);
                        let mask = self.image.data_mask as usize;
                        let source_count = ((from + count as usize) & mask) - from;
                        let copied = ((to + source_count) & mask) - to;
                        if (from | to | copied) & 3 != 0 {
                            return Err("OP_BLOCK_COPY not dword aligned".to_string());
                        }
                        if copied % 4 != 0 {
                            return Err("OP_BLOCK_COPY not dword aligned".to_string());
                        }
                        for word in (0..copied).step_by(4) {
                            let value = self.read_word(from + word)?;
                            self.write_word(to + word, value)?;
                        }
                        continue;
                    }
                    if count < 0 || source < 0 || destination < 0 {
                        return Err("OP_BLOCK_COPY out of range".to_string());
                    }
                    let mask = self.image.data_mask;
                    if source as i64 + count as i64 > mask || destination as i64 + count as i64 > mask {
                        return Err("OP_BLOCK_COPY out of range".to_string());
                    }
                    let word_bytes = ((count >> 2) << 2) as usize;
                    let from = self.mask(source);
                    let to = self.mask(destination);
                    if to > from && to < from + word_bytes {
                        for offset in (0..word_bytes).step_by(4) {
                            let value = self.read_word(from + offset)?;
                            self.write_word(to + offset, value)?;
                        }
                    } else {
                        let bytes = self.memory.bytes()[from..from + word_bytes].to_vec();
                        self.memory.write_bytes(to, &bytes)?;
                    }
                }
                35 | 36 | 37 => {
                    let name = match opcode {
                        35 => "SEX8",
                        36 => "SEX16",
                        _ => "NEGI",
                    };
                    operands.set(eval_unary(name, operands.peek()?)?)?;
                }
                49 => {
                    operands.set(!operands.peek()?)?;
                }
                53 => {
                    operands.set(eval_unary("NEGF", operands.peek()?)?)?;
                }
                58 => {
                    operands.set(eval_unary("CVIF", operands.peek()?)?)?;
                }
                59 => {
                    operands.set(eval_unary("CVFI", operands.peek()?)?)?;
                }
                38 | 39 | 40 | 41 | 42 | 43 | 44 | 45 | 46 | 47 | 48 | 50 | 51 | 52 | 54 | 55 | 56 | 57 => {
                    let right = operands.pop()?;
                    let left = operands.peek()?;
                    let result = eval_binary(binary_name(opcode).unwrap(), left, right)?;
                    operands.set(result)?;
                }
                _ => {}
            }
        }
    }
}

fn guest_value_kind(value: &quake_contracts::execution::GuestCallValue) -> &'static str {
    match value {
        quake_contracts::execution::GuestCallValue::Int32(_) => "int32",
        quake_contracts::execution::GuestCallValue::Uint32(_) => "uint32",
        quake_contracts::execution::GuestCallValue::Int64(_) => "int64",
        quake_contracts::execution::GuestCallValue::Uint64(_) => "uint64",
        quake_contracts::execution::GuestCallValue::Float32(_) => "float32",
        quake_contracts::execution::GuestCallValue::Float64(_) => "float64",
        quake_contracts::execution::GuestCallValue::Pointer(_) => "pointer",
        quake_contracts::execution::GuestCallValue::Aggregate { .. } => "aggregate",
    }
}

/// Q3 server game role wrapper (`QvmGame`).
pub struct QvmGame<H: QvmSyscallHost> {
    pub module: QvmModule<H>,
}

impl<H: QvmSyscallHost> QvmGame<H> {
    pub fn new(module: QvmModule<H>) -> Result<Self, String> {
        if module.role() != QvmRole::Qagame {
            return Err("QvmGame requires a qagame artifact".to_string());
        }
        Ok(Self { module })
    }
    pub fn initialize(&mut self, level_time: i32, random_seed: i32, restart: bool) -> Result<(), String> {
        self.module.call(&[export::GAME_INIT, level_time, random_seed, restart as i32], 0)?;
        Ok(())
    }
    pub fn shutdown(&mut self, restart: bool) -> Result<(), String> {
        self.module.call(&[export::GAME_SHUTDOWN, restart as i32], 0)?;
        Ok(())
    }
    pub fn client_connect(&mut self, client: i32, first_time: bool, is_bot: bool) -> Result<Option<i32>, String> {
        let denied = self.module.call(&[export::GAME_CLIENT_CONNECT, client, first_time as i32, is_bot as i32], 0)?;
        Ok(if denied == 0 { None } else { Some(denied) })
    }
    pub fn client_begin(&mut self, client: i32) -> Result<(), String> {
        self.module.call(&[export::GAME_CLIENT_BEGIN, client], 0)?;
        Ok(())
    }
    pub fn client_userinfo_changed(&mut self, client: i32) -> Result<(), String> {
        self.module.call(&[export::GAME_CLIENT_USERINFO_CHANGED, client], 0)?;
        Ok(())
    }
    pub fn client_disconnect(&mut self, client: i32) -> Result<(), String> {
        self.module.call(&[export::GAME_CLIENT_DISCONNECT, client], 0)?;
        Ok(())
    }
    pub fn client_command(&mut self, client: i32, arguments: Vec<String>) -> Result<(), String> {
        self.module.command(&[export::GAME_CLIENT_COMMAND, client], arguments)?;
        Ok(())
    }
    pub fn client_think(&mut self, client: i32) -> Result<(), String> {
        self.module.call(&[export::GAME_CLIENT_THINK, client], 0)?;
        Ok(())
    }
    pub fn run_frame(&mut self, time: i32) -> Result<(), String> {
        self.module.call(&[export::GAME_RUN_FRAME, time], 0)?;
        Ok(())
    }
    pub fn console_command(&mut self, arguments: Vec<String>) -> Result<bool, String> {
        Ok(self.module.command(&[export::GAME_CONSOLE_COMMAND], arguments)? != 0)
    }
    pub fn bot_frame(&mut self, time: i32) -> Result<(), String> {
        self.module.call(&[export::BOTAI_START_FRAME, time], 0)?;
        Ok(())
    }
    pub fn restart(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.module.restart(bytes)
    }
    pub fn retire(&mut self) -> Result<(), String> {
        self.module.retire()
    }
}

/// Cgame lifetime guard (`QvmCgameLifetime`).
pub trait QvmCgameLifetime {
    fn assert_current_operation(&self) -> Result<(), String>;
    fn generation(&self) -> i64;
    fn server_message(&self) -> i64;
    fn begin_loading(&mut self) -> Result<(), String>;
    fn prime(&mut self, generation: i64) -> Result<(), String>;
}

/// Cgame role wrapper (`QvmCgame`).
pub struct QvmCgame<H: QvmSyscallHost> {
    pub module: QvmModule<H>,
    phase: CgamePhase,
    generation: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CgamePhase {
    Created,
    Retired,
    Initializing,
    Initialized,
}

impl<H: QvmSyscallHost> QvmCgame<H> {
    pub fn new(module: QvmModule<H>) -> Result<Self, String> {
        if module.role() != QvmRole::Cgame {
            return Err("QvmCgame requires a cgame artifact".to_string());
        }
        Ok(Self { module, phase: CgamePhase::Created, generation: 0 })
    }
    pub fn supports_input_events(&self) -> bool {
        self.module.api_version() >= 4
    }
    pub fn init(&mut self, server_message: i64, _seq: i64, _client: i64, lifetime: &mut dyn QvmCgameLifetime) -> Result<(), String> {
        lifetime.assert_current_operation()?;
        if self.phase == CgamePhase::Retired || self.phase == CgamePhase::Initializing {
            return Err("Cgame cannot initialize in its current lifecycle".to_string());
        }
        let generation = lifetime.generation();
        if generation == 0 {
            return Err("CG_Init requires a live engine gamestate".to_string());
        }
        if lifetime.server_message() != server_message {
            return Err("CG_Init message differs from the active engine message".to_string());
        }
        self.phase = CgamePhase::Initializing;
        self.generation = generation;
        lifetime.begin_loading()?;
        self.module.call(&[export::CG_INIT, server_message as i32, _seq as i32, _client as i32], 0)?;
        if lifetime.server_message() != server_message {
            self.retire();
            return Err("Engine server message parsing must serialize behind CG_Init".to_string());
        }
        lifetime.prime(generation)?;
        self.phase = CgamePhase::Initialized;
        Ok(())
    }
    pub fn shutdown(&mut self) -> Result<(), String> {
        self.module.call(&[export::CG_SHUTDOWN], 0)?;
        Ok(())
    }
    pub fn retire(&mut self) {
        self.phase = CgamePhase::Retired;
        let _ = self.module.retire();
    }
    pub fn console_command(&mut self, arguments: Vec<String>) -> Result<bool, String> {
        Ok(self.module.command(&[export::CG_CONSOLE_COMMAND], arguments)? != 0)
    }
    pub fn draw_active_frame(&mut self, time: i32, stereo: i32, demo: bool) -> Result<(), String> {
        self.module.call(&[export::CG_DRAW_ACTIVE_FRAME, time, stereo, demo as i32], 0)?;
        Ok(())
    }
    pub fn crosshair_player(&mut self) -> Result<Option<i32>, String> {
        let value = self.module.call(&[export::CG_CROSSHAIR_PLAYER], 0)?;
        Ok(if value < 0 { None } else { Some(value) })
    }
    pub fn last_attacker(&mut self) -> Result<Option<i32>, String> {
        let value = self.module.call(&[export::CG_LAST_ATTACKER], 0)?;
        Ok(if value < 0 { None } else { Some(value) })
    }
    pub fn key_event(&mut self, key: i32, down: bool) -> Result<(), String> {
        self.module.call(&[export::CG_KEY_EVENT, key, down as i32], 0)?;
        Ok(())
    }
    pub fn mouse_event(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        self.module.call(&[export::CG_MOUSE_EVENT, dx, dy], 0)?;
        Ok(())
    }
    pub fn event_handling(&mut self, mode: i32) -> Result<(), String> {
        self.module.call(&[export::CG_EVENT_HANDLING, mode], 0)?;
        Ok(())
    }
}

/// UI role wrapper (`QvmUi`).
pub struct QvmUi<H: QvmSyscallHost> {
    pub module: QvmModule<H>,
}

impl<H: QvmSyscallHost> QvmUi<H> {
    pub fn new(module: QvmModule<H>) -> Result<Self, String> {
        if module.role() != QvmRole::Ui {
            return Err("QvmUi requires a ui artifact".to_string());
        }
        Ok(Self { module })
    }
    pub fn init(&mut self, connecting: bool) -> Result<(), String> {
        self.module.call(&[export::UI_INIT, connecting as i32], 0)?;
        Ok(())
    }
    pub fn shutdown(&mut self) -> Result<(), String> {
        self.module.call(&[export::UI_SHUTDOWN], 0)?;
        Ok(())
    }
    pub fn retire(&mut self) -> Result<(), String> {
        self.module.retire()
    }
    pub fn key_event(&mut self, key: i32, down: bool) -> Result<(), String> {
        self.module.call(&[export::UI_KEY_EVENT, key, down as i32], 0)?;
        Ok(())
    }
    pub fn mouse_event(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        self.module.call(&[export::UI_MOUSE_EVENT, dx, dy], 0)?;
        Ok(())
    }
    pub fn refresh(&mut self, time: i32) -> Result<(), String> {
        self.module.call(&[export::UI_REFRESH, time], 0)?;
        Ok(())
    }
    pub fn is_fullscreen(&mut self) -> Result<bool, String> {
        Ok(self.module.call(&[export::UI_IS_FULLSCREEN], 0)? != 0)
    }
    pub fn set_active_menu(&mut self, menu: i32) -> Result<(), String> {
        if self.module.abi_profile() != AbiProfile::Q3Modern && menu > 4 {
            return Err(format!("Legacy UI does not implement menu {}", menu));
        }
        self.module.call(&[export::UI_SET_ACTIVE_MENU, menu], 0)?;
        Ok(())
    }
    pub fn console_command(&mut self, time: i32, arguments: Vec<String>) -> Result<bool, String> {
        Ok(self.module.command(&[export::UI_CONSOLE_COMMAND, time], arguments)? != 0)
    }
    pub fn draw_connect_screen(&mut self, overlay: bool) -> Result<(), String> {
        self.module.call(&[export::UI_DRAW_CONNECT_SCREEN, overlay as i32], 0)?;
        Ok(())
    }
    pub fn has_unique_cd_key(&mut self) -> Result<bool, String> {
        if self.module.abi_profile() != AbiProfile::Q3Modern {
            return Err("Legacy UI does not export UI_HASUNIQUECDKEY".to_string());
        }
        Ok(self.module.call(&[export::UI_HASUNIQUECDKEY], 0)? != 0)
    }
}

/// Q3 API identity for contract interop.
pub fn qvm_api_identity(role: QvmRole, profile: AbiProfile) -> Q3ApiIdentity {
    let (_, version) = qvm_api(role, profile);
    match role {
        QvmRole::Qagame => Q3ApiIdentity::Q3Qagame { version },
        QvmRole::Cgame => Q3ApiIdentity::Q3Cgame { version },
        QvmRole::Ui => Q3ApiIdentity::Q3Ui { version },
    }
}

#[allow(dead_code)]
fn _assert_types() {
    let _: fn() = || {
        let _: QvmCalendar = QvmCalendar {
            second: 0,
            minute: 0,
            hour: 0,
            day: 0,
            month: 0,
            year: 0,
            weekday: 0,
            year_day: 0,
            is_dst: 0,
        };
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_syscall_host::word_at;

    struct RecordHost {
        traps: Vec<i32>,
    }

    impl QvmSyscallHost for RecordHost {
        fn handle_syscall(
            &mut self,
            _role: QvmRole,
            _abi_profile: AbiProfile,
            _classified: Option<i32>,
            raw_trap: i32,
            words: &[u8],
            _memory: &mut QvmMemory,
            _command_arguments: &[String],
        ) -> Result<Option<i32>, String> {
            let trap = word_at(words, 0);
            assert_eq!(trap, raw_trap);
            self.traps.push(trap);
            // G_MILLISECONDS (2) returns 42; BOTLIB_SETUP (200) returns 7.
            Ok(Some(match trap {
                2 => 42,
                200 => 7,
                _ => 0,
            }))
        }
    }

    fn const_op(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    fn enter_op(size: i32) -> Vec<u8> {
        let mut out = vec![3u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }

    fn leave_op(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }

    fn image(code: &[u8], instruction_count: i32) -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[4..8].copy_from_slice(&instruction_count.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&64i32.to_le_bytes());
        bytes[24..28].copy_from_slice(&0i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(code);
        bytes.extend(vec![0u8; 64]);
        bytes
    }

    #[test]
    fn api_and_argument_helpers() {
        assert_eq!(qvm_api(QvmRole::Qagame, AbiProfile::Q3Modern), ("q3-qagame".to_string(), 8));
        assert_eq!(qvm_api(QvmRole::Qagame, AbiProfile::Legacy), ("q3-qagame".to_string(), 7));
        assert_eq!(qvm_api(QvmRole::Ui, AbiProfile::Q3Modern), ("q3-ui".to_string(), 6));
        assert_eq!(qvm_api(QvmRole::Ui, AbiProfile::Legacy), ("q3-ui".to_string(), 4));
        assert_eq!(qvm_arguments(&[1, 2]).unwrap(), [1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(qvm_arguments(&[0; 11]).is_err());
        assert_eq!(qvm_semantics_from_cvar(QvmRole::Qagame, 1), QvmSemantics::Interpreted);
        assert_eq!(qvm_semantics_from_cvar(QvmRole::Qagame, 2), QvmSemantics::Compiled);
        assert_eq!(qvm_numeric_profile().id, "q3:binary32");
    }

    #[test]
    fn entry_dispatch_returns_const() {
        let mut code = enter_op(0);
        code.extend(const_op(42));
        code.extend(leave_op(0));
        let bytes = image(&code, 3);
        let mut module = QvmModule::load(
            "test:qagame".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &bytes,
            RecordHost { traps: vec![] },
        )
        .unwrap();
        assert_eq!(module.call(&[0, 1, 2], 0).unwrap(), 42);
        assert_eq!(module.magic(), QVM_MAGIC);
        assert!(module.module_identity() == "test:qagame");
    }

    #[test]
    fn syscall_trap_reaches_test_host() {
        let mut code = enter_op(0);
        code.extend(const_op(-3)); // target -3 => trap 2 (G_MILLISECONDS)
        code.extend(vec![5u8]); // CALL
        code.extend(leave_op(0));
        let bytes = image(&code, 4);
        let mut module = QvmModule::load(
            "test:qagame".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &bytes,
            RecordHost { traps: vec![] },
        )
        .unwrap();
        assert_eq!(module.call(&[0], 0).unwrap(), 42);
        // Direct host access via memory is private; the trap path was exercised.
        assert_eq!(module.call(&[0], 0).unwrap(), 42);
    }

    #[test]
    fn ui_version_validated_at_load() {
        let mut code = enter_op(0);
        code.extend(const_op(6));
        code.extend(leave_op(0));
        let bytes = image(&code, 3);
        let module = QvmModule::load(
            "test:ui".to_string(),
            QvmRole::Ui,
            AbiProfile::Q3Modern,
            &bytes,
            RecordHost { traps: vec![] },
        )
        .unwrap();
        assert_eq!(module.api_version(), 6);
        // Legacy UI version 6 faults.
        let result = QvmModule::load(
            "test:ui".to_string(),
            QvmRole::Ui,
            AbiProfile::Legacy,
            &bytes,
            RecordHost { traps: vec![] },
        );
        assert!(result.is_err());
    }

    #[test]
    fn game_wrapper_runs_exports() {
        let mut code = enter_op(0);
        code.extend(const_op(1));
        code.extend(leave_op(0));
        let bytes = image(&code, 3);
        let module = QvmModule::load(
            "test:qagame".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &bytes,
            RecordHost { traps: vec![] },
        )
        .unwrap();
        let mut game = QvmGame::new(module).unwrap();
        game.initialize(100, 7, false).unwrap();
        game.run_frame(200).unwrap();
        assert!(game.console_command(vec!["x".to_string()]).unwrap());
    }

    #[test]
    fn bind_rejects_non_entry() {
        let mut code = enter_op(0);
        code.extend(const_op(1));
        code.extend(leave_op(0));
        let bytes = image(&code, 3);
        let mut module = QvmModule::load(
            "test:qagame".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &bytes,
            RecordHost { traps: vec![] },
        )
        .unwrap();
        assert!(module.bind_function(0).is_ok());
        assert!(module.bind_function(1).is_err());
        assert!(module.bind_function(0).is_err());
    }
}
