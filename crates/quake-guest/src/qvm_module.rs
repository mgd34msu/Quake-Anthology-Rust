// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM module and execution dispatch.
//! Port of `src/compat/qvm/module.ts` (`QvmModule`, `qvmApi`,
//! `qvmNumericProfile`, `qvmSemanticsFromCvar`, `qvmArguments`),
//! `src/compat/qvm/game.ts` (`QvmGame`), `src/compat/qvm/cgame.ts`
//! (`QvmCgame`), `src/compat/qvm/ui.ts` (`QvmUi`) and the
//! `src/compat/qvm/interpreter.ts` resolver / observer / function-call
//! seam (`bindFunctionResolver`, `observeFunction`, `QvmFunctionCall`).
//! Entry dispatch runs the release interpreter over the parsed image;
//! syscalls route through `dispatch_syscall_words` (the
//! `createQvmSystemCall` seam): `G_LOCATE_GAME_DATA` locates locally
//! and is then offered to the host, the optional GameDataView-backed
//! spatial slot answers the qagame spatial traps when installed,
//! and every other trap reaches `qvm_syscall_host` intrinsics and
//! then `QvmSyscallHost::handle_syscall`. Traps no layer handles
//! fault as unbound; see `dispatch_syscall_words` for the full
//! disposition list. `invoke_source_callback` dispatches original
//! OP_CALL convention pointers (source function vs negative syscall
//! pointer) through the same path. The cgame scene-presentation host
//! decorator (`QvmScenePresentationHost` over `sceneSyscall` in
//! `mod-presentation.ts`) answers the original snapshot traps first
//! and delegates the rest to the inner host.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallbackReference, Q3ApiIdentity};
use quake_contracts::numeric::NumericProfile;

use crate::fast_vm::{CompiledQvmProgram, FastQvmOp};
use crate::qvm_cgame_body::{BodyHostCall, QvmSceneBodySubmissions};
use crate::qvm_common::QvmCalendar;
use crate::qvm_game_data::QvmGameData;
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_game_memory::GameMemory;
use crate::qvm_game_state::{write_source_qvm_game_state, QvmGameState, QVM_GAME_STATE_BYTES};
use crate::qvm_image::{parse_qvm, QvmImage, QvmOpcode, QVM_MAGIC};
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_limits::{QVM_INSTRUCTION_BUDGET, QVM_MAX_RETURN_WORDS};
use crate::qvm_memory::QvmMemory;
use crate::qvm_mod_spatial::{spatial_syscall, SlotOf, SpatialHost};
use crate::qvm_operations::{eval_binary, eval_branch, eval_unary};
use crate::qvm_regions::{
    qualify_qvm_region, qualify_qvm_region_evaluation, QvmRegionEvaluation as RegionEvaluation,
};
use crate::qvm_snapshot_record::{qvm_snapshot_bytes, write_source_qvm_snapshot, SourceSnapshot};
use crate::qvm_syscall_host::{
    classify, legacy_supported, run_system_call, word_at, QvmSyscallHost,
};
use crate::qvm_trace_record::QVM_TRACE_BYTES;
use crate::qvm_user_command::QvmAbiProfile;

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

/// Guest `g_public.h` trap number for engine game-data location.
pub const G_LOCATE_GAME_DATA: i32 = 15;

/// Guest `g_public.h` trap number for world trace.
pub const G_TRACE: i32 = 24;
/// Guest `g_public.h` trap number for point contents.
pub const G_POINT_CONTENTS: i32 = 25;
/// Guest `g_public.h` trap number for capsule trace.
pub const G_TRACECAPSULE: i32 = 43;
/// Guest `g_public.h` trap number for entities-in-box queries.
pub const G_ENTITIES_IN_BOX: i32 = 32;
/// Guest `g_public.h` trap number for entity contact.
pub const G_ENTITY_CONTACT: i32 = 33;
/// Guest `g_public.h` trap number for capsule entity contact.
pub const G_ENTITY_CONTACTCAPSULE: i32 = 44;

/// Guest `g_public.h` cgame import for `CG_R_ADDREFENTITYTOSCENE`
/// (`QvmCgameImport` in `abi.ts`).
pub const CG_R_ADDREFENTITYTOSCENE: i32 = 41;
/// Guest `g_public.h` cgame import for `CG_GETGAMESTATE`
/// (`QvmCgameImport` in `abi.ts`).
pub const CG_GETGAMESTATE: i32 = 50;
/// Guest `g_public.h` cgame import for `CG_GETCURRENTSNAPSHOTNUMBER`
/// (`QvmCgameImport` in `abi.ts`).
pub const CG_GETCURRENTSNAPSHOTNUMBER: i32 = 51;
/// Guest `g_public.h` cgame import for `CG_GETSNAPSHOT`
/// (`QvmCgameImport` in `abi.ts`).
pub const CG_GETSNAPSHOT: i32 = 52;
/// Guest `g_public.h` cgame import for `CG_GETSERVERCOMMAND`
/// (`QvmCgameImport` in `abi.ts`).
pub const CG_GETSERVERCOMMAND: i32 = 53;

/// One transient argument-word edit (`mod-actors.ts` `proceed` edits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmWordEdit {
    pub index: usize,
    pub word: i32,
}

/// One function-call view (`QvmFunctionCall` in `interpreter.ts`).
/// The Rust loop is synchronous and single-threaded, so `proceed` is
/// automatic after entry callbacks return, `effect` runs directly,
/// and asynchronous `proceedAsync` / `invokeAsync` stay rejected at
/// the provider sync seam. `words` views the argument words bounded
/// by the caller frame and OP_ARG extent; `memory` is a snapshot of
/// the guest allocation at entry. Edits recorded with `set_word`
/// are applied transiently during the body and restored on return,
/// matching `mod-actors.ts` `proceed(call, edits)`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmFunctionCall {
    pub instruction_index: usize,
    pub caller_instruction: Option<usize>,
    pub argument_bytes: usize,
    pub words: Vec<i32>,
    pub memory: Vec<u8>,
    edits: Vec<QvmWordEdit>,
}

impl QvmFunctionCall {
    /// Argument word at `index`; faults outside the source call.
    pub fn word(&self, index: usize) -> Result<i32, String> {
        self.words
            .get(index)
            .copied()
            .ok_or_else(|| "QVM argument index outside source call".to_string())
    }

    /// Alias for `word` (`QvmFunctionObservation::argument`).
    pub fn argument(&self, index: usize) -> Result<i32, String> {
        self.word(index)
    }

    /// Record a transient edit to be applied during the body.
    pub fn set_word(&mut self, index: usize, word: i32) -> Result<(), String> {
        if index >= self.words.len() {
            return Err("QVM argument index outside source call".to_string());
        }
        self.words[index] = word;
        self.edits.push(QvmWordEdit { index, word });
        Ok(())
    }

    /// Record transient edits to be applied during the body.
    pub fn edit_words(&mut self, edits: &[(usize, i32)]) -> Result<(), String> {
        for (index, word) in edits {
            self.set_word(*index, *word)?;
        }
        Ok(())
    }

    /// Edits recorded so far; the module applies them before the body.
    pub fn edits(&self) -> &[QvmWordEdit] {
        &self.edits
    }

    /// Proceed with the recorded edits (sync model): the original body
    /// runs automatically after this callback returns.
    pub fn proceed_edits(&self) -> &[QvmWordEdit] {
        &self.edits
    }

    /// Deliver a synchronous host effect (sync model).
    pub fn effect(&self, perform: impl FnOnce()) {
        perform();
    }

    /// Invoke a function through the module's entry dispatch. This is
    /// the synchronous view over the existing call machinery; inside
    /// the interpreter loop the module is already active and reentry
    /// faults like `call`.
    pub fn invoke_module<H: QvmSyscallHost>(
        module: &mut QvmModule<H>,
        words: &[i32],
        instruction_index: usize,
    ) -> Result<i32, String> {
        module.call(words, instruction_index)
    }
}

/// Entry observer (`QvmFunctionObserver` in `interpreter.ts`, extended
/// with an exit leg for the sync polling model). Observers share an
/// entry with each other and with its optional replacement hook.
pub trait QvmFunctionObserver {
    /// Called before the body runs, with entry argument words.
    fn on_entry(&mut self, _call: &QvmFunctionCall) {}
    /// Called after the body returns, with the return word.
    fn on_exit(&mut self, _call: &QvmFunctionCall, _result: i32) {}
}

/// QVM evaluation stack reservation (`QvmEvaluationStack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmEvaluationStack {
    pub start: usize,
    pub end: usize,
}

/// Region execution decision (`QvmRegionBinding::run` returns `"execute"` or `"skip"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmRegionDecision {
    Execute,
    Skip,
}

/// Host function hook supplied per invocation (`QvmFunctionHook` in
/// `interpreter.ts`). The interpreter qualifies the declared regions
/// with `qualifyQvmRegion` and consults the hook at every bound
/// branch and region entry during the instruction loop, so host
/// counters can change execution outcome.
pub trait QvmFunctionHook {
    /// Bound regions as `(entry, join)` instruction indexes.
    /// Called once per intercepted invocation, before the original
    /// body runs, while the caller frame is live.
    fn region_declarations(&mut self) -> Vec<(usize, usize)> {
        Vec::new()
    }
    /// Bound conditional instructions as instruction indexes.
    fn branch_declarations(&mut self) -> Vec<usize> {
        Vec::new()
    }
    /// Branch decision (`QvmBranchBinding::decide`); `original_taken`
    /// is the interpreter's `evaluateQvmBranch` result.
    fn decide_branch(&mut self, _instruction_index: usize, original_taken: bool) -> bool {
        original_taken
    }
    /// Region entry decision (`QvmRegionBinding::run`). `memory` is a
    /// snapshot of the guest allocation and `region_stack`/`frame_size`
    /// locate the region's original frame (`QvmRegionControl::localWord`
    /// reads `region.stack + offset`).
    fn decide_region(
        &mut self,
        _entry: usize,
        _join: usize,
        _memory: &[u8],
        _region_stack: usize,
        _frame_size: usize,
    ) -> QvmRegionDecision {
        QvmRegionDecision::Execute
    }
    /// Called when execution reaches a bound region join after running
    /// it (`QvmRegionBinding::completed`).
    fn region_completed(&mut self, _entry: usize, _join: usize) {}
    /// Cooperative cancellation (`QvmCancellationScope`): when the
    /// hook returns true, the intercepted function returns zero to
    /// its caller with operands truncated to its entry depth.
    fn poll_cancel(&mut self) -> bool {
        false
    }
    /// Entry callback (`QvmFunctionCall` in `interpreter.ts`):
    /// record transient argument edits with `call.set_word` before
    /// the body runs. The body proceeds automatically after this
    /// returns (sync model); edits are restored on return.
    fn on_entry(&mut self, _call: &mut QvmFunctionCall) -> Result<(), String> {
        Ok(())
    }
    /// Exit callback: map the body return word (sync `proceed()+n`
    /// equivalent). Default is identity.
    fn on_exit(&mut self, _call: &QvmFunctionCall, result: i32) -> i32 {
        result
    }
    /// Redirect target for resolver hooks (`bindFunctionResolver`):
    /// when present, the caller's original target is replaced by
    /// this entry for this invocation only.
    fn redirected_entry(&mut self) -> Option<usize> {
        None
    }
    /// Replacement value for resolver hooks: when present, the body
    /// is skipped and this word is returned to the caller.
    fn replacement_value(&mut self) -> Option<i32> {
        None
    }
}

struct NoopHook;

impl QvmFunctionHook for NoopHook {}

struct HookEntry {
    scope: BindScope,
    hook: Box<dyn QvmFunctionHook>,
}

struct ObserverEntry {
    id: u64,
    observer: Box<dyn QvmFunctionObserver>,
    active: bool,
}

struct ObserverScope {
    instruction_index: usize,
    stack: usize,
    #[allow(dead_code)]
    return_pc: usize,
    operand_depth: usize,
    call: QvmFunctionCall,
}

struct WordEditScope {
    #[allow(dead_code)]
    stack: usize,
    #[allow(dead_code)]
    return_pc: usize,
    base: usize,
    saved: Vec<(usize, i32)>,
}

struct CounterScope {
    address: usize,
    value: i32,
    functions: HashSet<usize>,
    ranges: Vec<(usize, usize)>,
    stack_start: usize,
    stack_end: usize,
    remaining: u64,
}

#[allow(dead_code)]
struct ActiveRegionEval {
    instruction_index: usize,
    region: RegionEvaluation,
    inputs: Vec<i32>,
    frame_size: usize,
    entry_pc: usize,
    join_pc: usize,
    evaluation_stack: usize,
    started: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RegionState {
    Ready,
    Running,
    Complete,
}

struct ActiveRegion {
    entry: usize,
    join: usize,
    join_pc: usize,
    enter_frame_size: usize,
    stack: usize,
    state: RegionState,
}

struct ActiveScope {
    instruction_index: usize,
    stack: usize,
    return_pc: usize,
    operand_depth: usize,
    regions: HashMap<usize, ActiveRegion>,
    region_joins: HashMap<usize, usize>,
    branches: HashSet<usize>,
    call: QvmFunctionCall,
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
    fn truncate(&mut self, depth: usize) -> Result<(), String> {
        if depth > self.cells.len() {
            return Err("QVM cancellation lost its caller operands".to_string());
        }
        while self.cells.len() > depth {
            self.cells.pop();
        }
        Ok(())
    }
}

fn abi_for_game_data(profile: AbiProfile) -> QvmAbiProfile {
    match profile {
        AbiProfile::Q3Modern => QvmAbiProfile::Modern,
        AbiProfile::Legacy => QvmAbiProfile::LegacyBase,
    }
}

fn region_instructions(image: &QvmImage) -> Vec<crate::qvm_regions::QvmInstruction> {
    image
        .instructions
        .iter()
        .map(|instruction| crate::qvm_regions::QvmInstruction {
            opcode: instruction.opcode,
            operand: instruction.operand,
            operand_width: instruction.operand_width,
        })
        .collect()
}

fn image_instruction_index(image: &QvmImage, byte_offset: usize) -> Option<usize> {
    image
        .instructions
        .iter()
        .position(|instruction| instruction.byte_offset == byte_offset)
}

fn function_end(image: &QvmImage, owner: usize) -> usize {
    let mut end = owner + 1;
    while end < image.instructions.len() && image.instructions[end].opcode != QvmOpcode::Enter as u8
    {
        end += 1;
    }
    end
}

/// One source VM instance (`QvmModule`).
pub struct QvmModule<H: QvmSyscallHost> {
    module: String,
    role: QvmRole,
    abi_profile: AbiProfile,
    semantics: QvmSemantics,
    image: QvmImage,
    compiled: Option<Rc<CompiledQvmProgram>>,
    code: Vec<u8>,
    memory: QvmMemory,
    host: H,
    host_state: Option<Box<dyn QvmHostState>>,
    program_stack: usize,
    command_arguments: Vec<String>,
    active: bool,
    retired: bool,
    break_count: u32,
    hooks: HashMap<usize, HookEntry>,
    game_data: QvmGameData,
    counter_scope: Option<CounterScope>,
    region_eval: Option<ActiveRegionEval>,
    magic: i32,
    api_kind: String,
    api_version: i32,
    function_resolver:
        Option<Box<dyn FnMut(usize, i32, &[i32]) -> Option<Box<dyn QvmFunctionHook>>>>,
    resolver_binding: u64,
    function_observers: HashMap<usize, Vec<ObserverEntry>>,
    next_binding: u64,
    caller_argument_bytes: HashMap<usize, usize>,
    spatial_host: Option<Box<dyn SpatialHost>>,
    spatial_slot_of: Option<Box<dyn Fn(u64) -> Option<usize>>>,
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
        Self::load_with_semantics(
            module,
            role,
            abi_profile,
            bytes,
            host,
            QvmSemantics::Compiled,
        )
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
        let compiled = CompiledQvmProgram::from_image(&image).ok().map(Rc::new);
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
            compiled,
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
            game_data: QvmGameData::new(),
            counter_scope: None,
            region_eval: None,
            magic: QVM_MAGIC,
            api_kind,
            api_version,
            function_resolver: None,
            resolver_binding: 0,
            function_observers: HashMap::new(),
            next_binding: 1,
            caller_argument_bytes: HashMap::new(),
            spatial_host: None,
            spatial_slot_of: None,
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

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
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

    pub fn memory_mut(&mut self) -> &mut QvmMemory {
        &mut self.memory
    }

    pub fn set_host_state(&mut self, state: Box<dyn QvmHostState>) {
        self.host_state = Some(state);
    }

    fn validate_ui_version(&mut self, version: i32) -> Result<(), String> {
        if self.abi_profile != AbiProfile::Q3Modern && version != 4 {
            return Err(format!(
                "Legacy User Interface is version {}, expected 4",
                version
            ));
        }
        if version != 4 && version != 6 {
            return Err(format!("User Interface is version {}, expected 6", version));
        }
        self.api_version = version;
        Ok(())
    }

    fn live(&self) -> Result<(), String> {
        if self.retired {
            return Err(format!(
                "{} QVM module has been retired",
                role_name(self.role)
            ));
        }
        Ok(())
    }

    fn bind_entry_with_hook(
        &mut self,
        instruction_index: usize,
        scope: BindScope,
        hook: Box<dyn QvmFunctionHook>,
    ) -> Result<(), String> {
        self.live()?;
        let instruction = self.image.instructions.get(instruction_index);
        match instruction {
            Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
            _ => return Err("QVM hook requires a function entry instruction".to_string()),
        }
        if self.hooks.contains_key(&instruction_index) {
            return Err("QVM function already has a hook".to_string());
        }
        self.hooks
            .insert(instruction_index, HookEntry { scope, hook });
        Ok(())
    }

    fn bind_entry(&mut self, instruction_index: usize, scope: BindScope) -> Result<(), String> {
        self.bind_entry_with_hook(instruction_index, scope, Box::new(NoopHook))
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

    /// Bind a source CALL target with a host hook whose counters
    /// decide bound branches and regions during the loop.
    pub fn bind_function_with_hook(
        &mut self,
        instruction_index: usize,
        hook: Box<dyn QvmFunctionHook>,
    ) -> Result<(), String> {
        self.bind_entry_with_hook(instruction_index, BindScope::Calls, hook)
    }

    /// Bind a direct host invocation with a host hook.
    pub fn bind_invocation_with_hook(
        &mut self,
        instruction_index: usize,
        hook: Box<dyn QvmFunctionHook>,
    ) -> Result<(), String> {
        self.bind_entry_with_hook(instruction_index, BindScope::Invocations, hook)
    }

    pub fn unbind_function(&mut self, instruction_index: usize) {
        self.unbind_entry(instruction_index);
    }

    /// Bind a function resolver (`bindFunctionResolver`). The resolver
    /// sees each live OP_CALL target only when no explicit hook is
    /// bound; it may return a hook that redirects, replaces, edits or
    /// votes on that invocation. Returns a binding id for unbinding.
    pub fn bind_function_resolver(
        &mut self,
        resolver: Box<dyn FnMut(usize, i32, &[i32]) -> Option<Box<dyn QvmFunctionHook>>>,
    ) -> Result<u64, String> {
        self.live()?;
        if self.function_resolver.is_some() {
            return Err("QVM already has a function resolver".to_string());
        }
        let id = self.next_binding;
        self.next_binding += 1;
        self.function_resolver = Some(resolver);
        self.resolver_binding = id;
        Ok(id)
    }

    /// Remove a resolver binding; idempotent and binding-scoped.
    pub fn unbind_function_resolver(&mut self, binding_id: u64) {
        if self.resolver_binding == binding_id && binding_id != 0 {
            self.function_resolver = None;
            self.resolver_binding = 0;
        }
    }

    /// Whether a resolver is installed.
    pub fn has_function_resolver(&self) -> bool {
        self.function_resolver.is_some()
    }

    /// Observe a function (`observeFunction`). Observers share an
    /// entry with each other and with its optional replacement hook;
    /// they see entry and exit. Returns a binding id for unbinding.
    pub fn observe_function(
        &mut self,
        instruction_index: usize,
        observer: Box<dyn QvmFunctionObserver>,
    ) -> Result<u64, String> {
        self.live()?;
        let instruction = self.image.instructions.get(instruction_index);
        match instruction {
            Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
            _ => {
                return Err("QVM observer requires a function entry instruction".to_string());
            }
        }
        let id = self.next_binding;
        self.next_binding += 1;
        self.function_observers
            .entry(instruction_index)
            .or_default()
            .push(ObserverEntry {
                id,
                observer,
                active: true,
            });
        Ok(id)
    }

    /// Remove one observer binding; idempotent and binding-scoped.
    pub fn unobserve_function(&mut self, binding_id: u64) {
        if binding_id == 0 {
            return;
        }
        for (index, entries) in self.function_observers.iter_mut() {
            let _ = index;
            for entry in entries.iter_mut() {
                if entry.id == binding_id {
                    entry.active = false;
                }
            }
            entries.retain(|entry| entry.active);
        }
        self.function_observers
            .retain(|_, entries| !entries.is_empty());
    }

    /// Install the optional spatial provider (GameDataView-backed
    /// `SpatialHost`). When installed, the qagame spatial traps
    /// (`G_TRACE` / `G_TRACECAPSULE` / `G_POINT_CONTENTS` /
    /// `G_ENTITIES_IN_BOX` / `G_ENTITY_CONTACT` /
    /// `G_ENTITY_CONTACTCAPSULE`) are answered from it; without a
    /// provider they reach `QvmSyscallHost::handle_syscall` like
    /// every other trap and fault as unbound only when the host
    /// also declines them, matching `rejectQvmSyscall`.
    pub fn set_spatial_host(
        &mut self,
        host: Box<dyn SpatialHost>,
        slot_of: Box<dyn Fn(u64) -> Option<usize>>,
    ) -> Result<(), String> {
        self.live()?;
        self.spatial_host = Some(host);
        self.spatial_slot_of = Some(slot_of);
        Ok(())
    }

    /// Remove the spatial provider.
    pub fn clear_spatial_host(&mut self) {
        self.spatial_host = None;
        self.spatial_slot_of = None;
    }

    /// Whether a spatial provider is installed.
    pub fn has_spatial_host(&self) -> bool {
        self.spatial_host.is_some()
    }

    /// Game-data table located by `G_LOCATE_GAME_DATA`.
    pub fn game_data(&self) -> &QvmGameData {
        &self.game_data
    }

    /// Locate engine game data (`QvmGameData::locate`).
    pub fn locate_game_data(
        &mut self,
        entities_word: i32,
        num_entities: i32,
        entity_stride: i32,
        clients_word: i32,
        client_stride: i32,
    ) -> Result<(), String> {
        self.live()?;
        self.game_data.locate(
            entities_word as i64 as u64,
            num_entities as i64,
            entity_stride as i64,
            clients_word as i64 as u64,
            client_stride as i64,
            abi_for_game_data(self.abi_profile),
        )
    }

    /// Qualify a forward original region (`qualifyQvmRegion`).
    pub fn qualify_region(
        &self,
        instruction_index: usize,
        entry: usize,
        join: usize,
    ) -> Result<usize, String> {
        self.live()?;
        let instructions = region_instructions(&self.image);
        qualify_qvm_region(&instructions, instruction_index, entry, join)
    }

    /// Qualify a standalone region evaluation frame
    /// (`qualifyQvmRegionEvaluation`).
    pub fn qualify_region_evaluation(
        &self,
        instruction_index: usize,
        region: &RegionEvaluation,
        read_only: bool,
    ) -> Result<usize, String> {
        self.live()?;
        let instructions = region_instructions(&self.image);
        qualify_qvm_region_evaluation(&instructions, instruction_index, region, read_only)
    }

    fn source_data_end(&self) -> usize {
        (self.image.data_length as usize)
            + (self.image.literal_length as usize)
            + (self.image.bss_length as usize)
    }

    fn evaluation_stack_start(&self, stack: Option<QvmEvaluationStack>) -> Result<usize, String> {
        let Some(stack) = stack else {
            return Ok(self.source_data_end().div_ceil(4) * 4);
        };
        if stack.start % 4 != 0
            || stack.end % 4 != 0
            || stack.start < self.source_data_end()
            || stack.start >= stack.end
            || stack.end > self.memory.bytes().len()
            || self.program_stack > stack.end
        {
            return Err(
                "QVM evaluation stack is outside its declared source reservation or active caller"
                    .to_string(),
            );
        }
        Ok(stack.start)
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
        if !address.is_multiple_of(4) {
            return Err("QVM program stack is misaligned".to_string());
        }
        if address > self.memory.bytes().len() {
            return Err(format!("QVM program stack {} exceeds allocation", address));
        }
        Ok(address)
    }

    fn read_word(&self, address: usize) -> Result<i32, String> {
        if let Some(scope) = &self.counter_scope {
            if address == scope.address {
                return Ok(scope.value);
            }
        }
        let bytes = self.memory.bytes();
        if address + 4 > bytes.len() {
            return Err("QVM memory access exceeds allocation".to_string());
        }
        Ok(i32::from_le_bytes(
            bytes[address..address + 4].try_into().unwrap(),
        ))
    }

    fn write_word(&mut self, address: usize, value: i32) -> Result<(), String> {
        if let Some(scope) = self.counter_scope.as_mut() {
            if address == scope.address {
                scope.value = value;
                return Ok(());
            }
            if address < scope.stack_start || address + 4 > scope.stack_end {
                return Err(
                    "QVM counter evaluation attempted an unrelated source write".to_string()
                );
            }
        }
        if address + 4 > self.memory.bytes().len() {
            return Err("QVM memory access exceeds allocation".to_string());
        }
        let position = address;
        self.memory.write_i32_le(position, value)?;
        Ok(())
    }

    fn counter_read_span(&self, address: usize, length: usize) -> Result<Option<i32>, String> {
        let Some(scope) = &self.counter_scope else {
            return Ok(None);
        };
        if address + length <= scope.address || address >= scope.address + 4 {
            return Ok(None);
        }
        if address != scope.address || length != 4 {
            return Err(
                "QVM counter evaluation cannot partially read its isolated word".to_string(),
            );
        }
        Ok(Some(scope.value))
    }

    fn counter_write_span(
        &mut self,
        address: usize,
        length: usize,
        value: i32,
    ) -> Result<bool, String> {
        let Some(scope) = self.counter_scope.as_mut() else {
            return Ok(false);
        };
        if address == scope.address && length == 4 {
            scope.value = value;
            return Ok(true);
        }
        if address < scope.stack_start || address + length > scope.stack_end {
            return Err("QVM counter evaluation attempted an unrelated source write".to_string());
        }
        Ok(false)
    }

    fn counter_tick(&mut self, pc: usize) -> Result<(), String> {
        if self.counter_scope.is_none() {
            return Ok(());
        }
        let (inside, remaining) = {
            let scope = self.counter_scope.as_ref().unwrap();
            (
                scope
                    .ranges
                    .iter()
                    .any(|(start, end)| pc >= *start && pc < *end),
                scope.remaining,
            )
        };
        if remaining == 0 || !inside {
            return Err(
                "QVM counter evaluation escaped its admitted original functions or instruction budget"
                    .to_string(),
            );
        }
        self.counter_scope.as_mut().unwrap().remaining = remaining - 1;
        Ok(())
    }

    fn mask(&self, value: i32) -> usize {
        (value as u32 as usize) & (self.image.data_mask as usize)
    }

    /// Evaluate an original counter leaf (`evaluateCounter` in
    /// `interpreter.ts`): runs `words` at `instruction_index` with
    /// one virtual word at `address` isolated from guest memory and
    /// execution confined to `functions`.
    pub fn evaluate_counter(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        address: usize,
        functions: &[usize],
    ) -> Result<i32, String> {
        self.live()?;
        if !functions.contains(&instruction_index) {
            return Err("Counter operation lacks its original entry".to_string());
        }
        if self.counter_scope.is_some() {
            return Err(
                "QVM counter evaluation requires one live aligned source word and a fresh scope"
                    .to_string(),
            );
        }
        if functions.is_empty() {
            return Err("QVM counter evaluation requires distinct original functions".to_string());
        }
        let mut seen = HashSet::new();
        for entry in functions {
            if !seen.insert(*entry) {
                return Err(
                    "QVM counter evaluation requires distinct original functions".to_string(),
                );
            }
            let instruction = self.image.instructions.get(*entry);
            match instruction {
                Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
                _ => {
                    return Err(
                        "QVM counter evaluation entry is not an original function".to_string()
                    )
                }
            }
        }
        let source_end = self.source_data_end();
        if !address.is_multiple_of(4) || address + 4 > source_end {
            return Err(
                "QVM counter evaluation requires one live aligned source word and a fresh scope"
                    .to_string(),
            );
        }
        let stack_start = self.evaluation_stack_start(None)?;
        if address + 4 > stack_start {
            return Err("QVM counter word overlaps its evaluation stack".to_string());
        }
        let mut ranges = Vec::with_capacity(functions.len());
        for entry in functions {
            let start = self.target_pc(*entry)?;
            let end = function_end(&self.image, *entry);
            let end_pc = if end < self.image.instructions.len() {
                let end_instruction = self.image.instructions.get(end).unwrap();
                end_instruction.byte_offset
            } else {
                self.code.len()
            };
            ranges.push((start, end_pc));
        }
        let stack_end = self.program_stack;
        self.counter_scope = Some(CounterScope {
            address,
            value: 0,
            functions: functions.iter().copied().collect(),
            ranges,
            stack_start,
            stack_end,
            remaining: 100_000,
        });
        let result = self.call(words, instruction_index);
        let value = self
            .counter_scope
            .as_ref()
            .map(|scope| scope.value)
            .unwrap_or(0);
        self.counter_scope = None;
        result?;
        Ok(value)
    }

    /// Evaluate a qualified standalone region (`evaluateRegion`
    /// in `interpreter.ts`): runs `words` at `instruction_index`
    /// with the region's scalar live-ins injected into its frame.
    pub fn evaluate_region(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        region: RegionEvaluation,
        inputs: &[i32],
    ) -> Result<i32, String> {
        self.evaluate_region_inner(words, instruction_index, region, inputs, false, None)
    }

    /// Read-only region evaluation (no calls or outside writes).
    pub fn evaluate_region_read_only(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        region: RegionEvaluation,
        inputs: &[i32],
    ) -> Result<i32, String> {
        self.evaluate_region_inner(words, instruction_index, region, inputs, true, None)
    }

    fn evaluate_region_inner(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        region: RegionEvaluation,
        inputs: &[i32],
        read_only: bool,
        stack: Option<QvmEvaluationStack>,
    ) -> Result<i32, String> {
        self.live()?;
        if self.region_eval.is_some() {
            return Err("QVM region evaluation requires a fresh scope".to_string());
        }
        let frame_size = self.qualify_region_evaluation(instruction_index, &region, read_only)?;
        if inputs.len() != region.inputs.len() {
            return Err("QVM region live-ins differ from its qualified frame".to_string());
        }
        let entry_pc = self.target_pc(region.entry)?;
        let join_pc = self.target_pc(region.join)?;
        let stack_start = self.evaluation_stack_start(stack)?;
        let _ = stack_start;
        let evaluation_stack = self
            .program_stack
            .saturating_sub(8 + 10 * 4)
            .max(stack_start);
        self.region_eval = Some(ActiveRegionEval {
            instruction_index,
            region: region.clone(),
            inputs: inputs.to_vec(),
            frame_size,
            entry_pc,
            join_pc,
            evaluation_stack,
            started: false,
        });
        let result = self.call(words, instruction_index);
        self.region_eval = None;
        result
    }

    fn argument_bytes_for_caller(&mut self, caller_index: usize) -> usize {
        if let Some(bytes) = self.caller_argument_bytes.get(&caller_index) {
            return *bytes;
        }
        let mut index = caller_index;
        loop {
            let instruction = self.image.instructions.get(index);
            if let Some(instruction) = instruction {
                if instruction.opcode == QvmOpcode::Enter as u8 {
                    let frame = instruction.operand;
                    if frame < 8 || frame % 4 != 0 {
                        return 0;
                    }
                    let bytes = ((frame - 8) as usize)
                        .min(crate::qvm_image::QVM_MAX_PRIVATE_ARGUMENT_WORDS * 4);
                    self.caller_argument_bytes.insert(caller_index, bytes);
                    return bytes;
                }
            }
            if index == 0 {
                return 0;
            }
            index -= 1;
        }
    }

    fn build_function_call(
        &self,
        instruction_index: usize,
        caller_instruction: Option<usize>,
        argument_bytes: usize,
        base: usize,
    ) -> Result<QvmFunctionCall, String> {
        let memory_len = self.memory.bytes().len();
        if argument_bytes != 0
            && base
                .checked_add(argument_bytes)
                .is_none_or(|end| end > memory_len)
        {
            return Err("QVM memory access exceeds allocation".to_string());
        }
        let mut words = Vec::with_capacity(argument_bytes / 4);
        for offset in (0..argument_bytes).step_by(4) {
            let at = base + offset;
            words.push(i32::from_le_bytes(
                self.memory.bytes()[at..at + 4].try_into().unwrap(),
            ));
        }
        Ok(QvmFunctionCall {
            instruction_index,
            caller_instruction,
            argument_bytes,
            words,
            memory: self.memory.bytes().to_vec(),
            edits: Vec::new(),
        })
    }

    fn apply_word_edits(
        &mut self,
        base: usize,
        argument_bytes: usize,
        edits: &[QvmWordEdit],
    ) -> Result<Vec<(usize, i32)>, String> {
        let mut saved = Vec::with_capacity(edits.len());
        for edit in edits {
            if edit.index * 4 + 4 > argument_bytes {
                return Err("QVM argument index outside source call".to_string());
            }
            saved.push((edit.index, self.read_word(base + edit.index * 4)?));
        }
        for edit in edits {
            self.write_word(base + edit.index * 4, edit.word)?;
        }
        Ok(saved)
    }

    fn restore_word_edits(&mut self, base: usize, saved: &[(usize, i32)]) -> Result<(), String> {
        for (index, word) in saved {
            self.write_word(base + index * 4, *word)?;
        }
        Ok(())
    }

    fn build_active_scope(
        &mut self,
        instruction_index: usize,
        stack: usize,
        return_pc: usize,
        operand_depth: usize,
        call: QvmFunctionCall,
    ) -> Result<ActiveScope, String> {
        let declarations = {
            let entry = self
                .hooks
                .get_mut(&instruction_index)
                .ok_or_else(|| "QVM function has no hook".to_string())?;
            (
                entry.hook.region_declarations(),
                entry.hook.branch_declarations(),
            )
        };
        let (region_decls, branch_decls) = declarations;
        self.build_active_scope_from_declarations(
            instruction_index,
            stack,
            return_pc,
            operand_depth,
            region_decls,
            branch_decls,
            call,
        )
    }

    fn build_active_scope_from_declarations(
        &mut self,
        instruction_index: usize,
        stack: usize,
        return_pc: usize,
        operand_depth: usize,
        region_decls: Vec<(usize, usize)>,
        branch_decls: Vec<usize>,
        call: QvmFunctionCall,
    ) -> Result<ActiveScope, String> {
        let instructions = region_instructions(&self.image);
        let mut regions: HashMap<usize, ActiveRegion> = HashMap::new();
        let mut region_joins: HashMap<usize, usize> = HashMap::new();
        let mut sorted = region_decls.clone();
        sorted.sort_by_key(|(entry, _)| *entry);
        let mut previous = instruction_index;
        for (entry, join) in &sorted {
            if *entry < previous {
                return Err("QVM original regions overlap".to_string());
            }
            let frame_size = qualify_qvm_region(&instructions, instruction_index, *entry, *join)?;
            let entry_pc = self.target_pc(*entry)?;
            let join_pc = self.target_pc(*join)?;
            let region = ActiveRegion {
                entry: *entry,
                join: *join,
                join_pc,
                enter_frame_size: frame_size,
                stack: stack - frame_size,
                state: RegionState::Ready,
            };
            regions.insert(entry_pc, region);
            region_joins.insert(join_pc, entry_pc);
            previous = *join;
        }
        let end = function_end(&self.image, instruction_index);
        let mut branches: HashSet<usize> = HashSet::new();
        for branch in branch_decls {
            if branch <= instruction_index || branch >= end {
                return Err("QVM branch is outside its owning function".to_string());
            }
            let pc = self.target_pc(branch)?;
            let instruction = self.image.instructions.get(branch).unwrap();
            if instruction.opcode < 11 || instruction.opcode > 26 || instruction.operand_width != 4
            {
                return Err(
                    "QVM branch requires a distinct original conditional instruction".to_string(),
                );
            }
            if !branches.insert(pc) {
                return Err(
                    "QVM branch requires a distinct original conditional instruction".to_string(),
                );
            }
        }
        Ok(ActiveScope {
            instruction_index,
            stack,
            return_pc,
            operand_depth,
            regions,
            region_joins,
            branches,
            call,
        })
    }

    /// Dispatch the qagame spatial traps (`G_TRACE` /
    /// `G_TRACECAPSULE` / `G_POINT_CONTENTS` / `G_ENTITIES_IN_BOX` /
    /// `G_ENTITY_CONTACT` / `G_ENTITY_CONTACTCAPSULE`) to the
    /// optional spatial provider. The provider answers through a
    /// [`GameDataView`] snapshot (`GameMemory` over the guest bytes)
    /// so the existing `spatial_syscall` seam runs unchanged; trace
    /// record bytes and entities-in-box slot words are copied back
    /// to the live allocation. `dispatch_syscall_words` calls this
    /// only when a provider is installed; the unbound fault here
    /// guards direct misuse.
    fn dispatch_spatial(&mut self, trap: i32, words_bytes: &[u8]) -> Result<i32, String> {
        if self.abi_profile != AbiProfile::Q3Modern && !legacy_supported(self.role, trap) {
            return Err(format!(
                "Legacy QVM ABI service {}/{} is not implemented",
                role_name(self.role),
                trap
            ));
        }
        if self.spatial_host.is_none() {
            return Err(format!(
                "Unbound {} QVM syscall {}",
                role_name(self.role),
                trap
            ));
        }
        let word_count = words_bytes.len() / 4;
        let words: Vec<i32> = (0..word_count).map(|i| word_at(words_bytes, i)).collect();
        let profile = abi_for_game_data(self.abi_profile);
        let snapshot = QvmMemory::new(self.memory.bytes().to_vec())?;
        let mut view = GameDataView::new(GameMemory::new(snapshot), profile);
        let default_slot = |_: u64| -> Option<usize> { None };
        let result = {
            let host: &dyn SpatialHost = self.spatial_host.as_deref().unwrap();
            let slot_of: &SlotOf = match self.spatial_slot_of.as_deref() {
                Some(slot) => slot,
                None => &default_slot,
            };
            spatial_syscall(&mut view, host, trap, &words, slot_of)?
        };
        let value = result
            .ok_or_else(|| format!("Unbound {} QVM syscall {}", role_name(self.role), trap))?;
        if trap == G_TRACE || trap == G_TRACECAPSULE {
            let output = words.get(1).copied().unwrap_or(0);
            let record = view.memory().copy_bytes(output as usize, QVM_TRACE_BYTES)?;
            self.memory.write_bytes(output as usize, &record)?;
        } else if trap == G_ENTITIES_IN_BOX {
            let output = words.get(3).copied().unwrap_or(0);
            let count = value.max(0) as usize;
            if count != 0 {
                let slots = view.memory().copy_bytes(output as usize, count * 4)?;
                self.memory.write_bytes(output as usize, &slots)?;
            }
        }
        Ok(value)
    }

    /// One system call over a trap-word window (trap number first):
    /// `createQvmSystemCall` in `syscalls.ts`, the `QvmGame` locate
    /// wrap in `game.ts`, and the optional spatial slot. Guest
    /// OP_CALL traps and `invoke_source_callback` share this path.
    ///
    /// Trap disposition, in order:
    ///
    /// 1. `G_LOCATE_GAME_DATA` (15, qagame only): the entities and
    ///    clients tables are located locally, then the trap is
    ///    offered to `QvmSyscallHost::handle_syscall`; a host
    ///    `Some` wins and a host `None` completes with 0, matching
    ///    the TS `QvmGame` host wrap.
    /// 2. Qagame spatial traps (24/25/32/33/43/44) when a spatial
    ///    provider is installed: answered by `dispatch_spatial`.
    /// 3. Every remaining trap: `run_system_call` applies the
    ///    legacy ABI gate, runs the engine intrinsics (the
    ///    memory/math/vector/snap trap family in
    ///    `qvm_syscall_host`), and reaches the host.
    ///
    /// Genuinely unimplemented traps are exactly those no layer
    /// handles: non-intrinsic traps the installed host declines
    /// with `None` fault as `Unbound {role} QVM syscall {trap}`,
    /// and legacy-ABI traps outside `legacy_supported` fault with
    /// `Legacy QVM ABI service {role}/{trap} is not implemented`
    /// before the host is reached.
    fn dispatch_syscall_words(&mut self, words_bytes: &[u8]) -> Result<i32, String> {
        if words_bytes.len() < 4 {
            return Err("QVM syscall is truncated".to_string());
        }
        let trap = word_at(words_bytes, 0);
        if self.role == QvmRole::Qagame && trap == G_LOCATE_GAME_DATA {
            if words_bytes.len() < 24 {
                return Err("QVM syscall is truncated".to_string());
            }
            let entities_word = word_at(words_bytes, 1);
            let num_entities = word_at(words_bytes, 2);
            let entity_stride = word_at(words_bytes, 3);
            let clients_word = word_at(words_bytes, 4);
            let client_stride = word_at(words_bytes, 5);
            let abi_profile = abi_for_game_data(self.abi_profile);
            self.game_data.locate(
                entities_word as i64 as u64,
                num_entities as i64,
                entity_stride as i64,
                clients_word as i64 as u64,
                client_stride as i64,
                abi_profile,
            )?;
            let role = self.role;
            let abi = self.abi_profile;
            let classified = classify(role, abi, trap);
            let command_args = self.command_arguments.clone();
            let offered = {
                let memory = &mut self.memory;
                self.host.handle_syscall(
                    role,
                    abi,
                    classified,
                    trap,
                    words_bytes,
                    memory,
                    &command_args,
                )?
            };
            return Ok(offered.unwrap_or(0));
        }
        if self.role == QvmRole::Qagame
            && self.spatial_host.is_some()
            && matches!(
                trap,
                G_TRACE
                    | G_POINT_CONTENTS
                    | G_TRACECAPSULE
                    | G_ENTITIES_IN_BOX
                    | G_ENTITY_CONTACT
                    | G_ENTITY_CONTACTCAPSULE
            )
        {
            return self.dispatch_spatial(trap, words_bytes);
        }
        let role = self.role;
        let abi = self.abi_profile;
        let command_args = self.command_arguments.clone();
        let memory = &mut self.memory;
        run_system_call(
            role,
            abi,
            &mut self.host,
            words_bytes,
            memory,
            &command_args,
        )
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
            return Err(
                "QVM is already active; recursive calls belong to the current syscall".to_string(),
            );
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
        let GuestCallbackReference::Qvm {
            module,
            instruction_index,
        } = reference
        else {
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
                    words.push(*word as i32);
                }
                quake_contracts::execution::GuestCallValue::Float32(value) => {
                    words.push(value.to_bits() as i32);
                }
                quake_contracts::execution::GuestCallValue::Pointer(address) => match address {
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
                },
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

    /// Original OP_CALL callback (`invokeSourceCallback` in
    /// `module.ts`): the convention permits both source functions
    /// and negative syscall pointers. A nonnegative `pointer`
    /// invokes the source function at that instruction index with
    /// `args`; a negative `pointer` builds the trap words
    /// (`-1 - pointer` first, then `args`) and dispatches them
    /// through the same locate/spatial/intrinsic/host path as
    /// interpreter traps (`dispatch_syscall_words`, the TS
    /// `sourceSystemCall`). Rust `i32` words enforce the TS
    /// integer-range check (`Invalid original QVM callback words`)
    /// by type. The Rust loop is synchronous, so this runs between
    /// source calls and reentry while active faults like `call`;
    /// TS threads it through the suspended `QvmFunctionCall` and
    /// may answer asynchronously.
    pub fn invoke_source_callback(&mut self, pointer: i32, args: &[i32]) -> Result<i32, String> {
        self.live()?;
        if pointer >= 0 {
            return self.call(args, pointer as usize);
        }
        if self.counter_scope.is_some() {
            return Err("QVM counter evaluation cannot call an engine service".to_string());
        }
        let trap = (-1i32).wrapping_sub(pointer);
        let mut words_bytes = Vec::with_capacity((args.len() + 1) * 4);
        words_bytes.extend_from_slice(&trap.to_le_bytes());
        for value in args {
            words_bytes.extend_from_slice(&value.to_le_bytes());
        }
        self.dispatch_syscall_words(&words_bytes)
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
        self.memory.write_bytes(0, &vec![0u8; length])?;
        self.memory.write_bytes(0, &image.initialized_data)?;
        self.game_data.clear();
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
        out.extend_from_slice(self.memory.bytes());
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
        let read_slice = |cursor: &mut usize| -> Result<&[u8], String> {
            let end_len = cursor
                .checked_add(4)
                .ok_or_else(|| "QVM checkpoint length overflow".to_string())?;
            if end_len > checkpoint.len() {
                return Err("QVM checkpoint is truncated".to_string());
            }
            let len = u32::from_le_bytes(checkpoint[*cursor..end_len].try_into().unwrap()) as usize;
            *cursor = end_len;
            let end_slice = cursor
                .checked_add(len)
                .ok_or_else(|| "QVM checkpoint slice overflow".to_string())?;
            if end_slice > checkpoint.len() {
                return Err("QVM checkpoint is truncated".to_string());
            }
            let slice = &checkpoint[*cursor..end_slice];
            *cursor = end_slice;
            Ok(slice)
        };
        let host = read_slice(&mut cursor)?;
        let random = read_slice(&mut cursor)?;
        let callbacks = read_slice(&mut cursor)?;
        let stack_end = cursor
            .checked_add(4)
            .ok_or_else(|| "QVM checkpoint stack overflow".to_string())?;
        if stack_end > checkpoint.len() {
            return Err("QVM checkpoint is truncated".to_string());
        }
        let stack = u32::from_le_bytes(checkpoint[cursor..stack_end].try_into().unwrap()) as usize;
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
                _ => {
                    return Err(
                        "QVM private invocation requires an original function entry".to_string()
                    )
                }
            }
        }
        let argument_words = args.len().max(10);
        let frame_bytes = argument_words
            .checked_mul(4)
            .and_then(|bytes| bytes.checked_add(8))
            .ok_or_else(|| "QVM stack frame overflow".to_string())?;
        let raw_sp = entry_stack
            .checked_sub(frame_bytes)
            .ok_or_else(|| "QVM program stack underflow".to_string())?;
        let sp = self.stack(raw_sp)?;
        self.write_word(sp, -1)?;
        self.write_word(sp + 4, 0)?;
        for (index, value) in args.iter().enumerate() {
            self.write_word(sp + 8 + index * 4, *value)?;
        }
        self.program_stack = sp
            .checked_sub(4)
            .ok_or_else(|| "QVM program stack underflow".to_string())?;
        let result = if self.can_use_fast_vm() {
            self.run_fast_loop(sp, instruction_index)
        } else {
            self.run_loop(sp, instruction_index, argument_words)
        };
        self.program_stack = entry_stack;
        result
    }

    fn can_use_fast_vm(&self) -> bool {
        self.semantics == QvmSemantics::Compiled
            && self.compiled.is_some()
            && self.hooks.is_empty()
            && self.function_resolver.is_none()
            && self.function_observers.is_empty()
            && self.counter_scope.is_none()
            && self.region_eval.is_none()
            && self.memory.bytes().len() == (self.image.data_mask as usize).saturating_add(1)
            && self.memory.bytes().len().is_power_of_two()
            && self.memory.bytes().len() >= 64
    }

    /// Pre-decoded `fast_vm.rs` execution loop running directly on `self.memory`
    /// with zero per-instruction decode and zero-allocation 16-word syscall slices.
    fn run_fast_loop(&mut self, entry_sp: usize, instruction_index: usize) -> Result<i32, String> {
        let Some(compiled) = self.compiled.clone() else {
            return self.run_loop(entry_sp, instruction_index, 10);
        };
        if self.memory.bytes_mut_if_unwatched().is_none() {
            return self.run_loop(entry_sp, instruction_index, 10);
        }
        let ops = compiled.ops.as_slice();
        let jump_table = compiled.jump_table.as_slice();
        let ops_len = ops.len();
        if instruction_index >= jump_table.len() {
            return Err(format!("invalid QVM instruction index {instruction_index}"));
        }
        let mask = self.image.data_mask as usize;
        let mut pc = jump_table[instruction_index];
        let mut sp = entry_sp;
        let mut op_stack = [0i32; 256];
        let mut op_sp: usize = 0;
        let mut returns: Vec<(usize, usize)> = Vec::with_capacity(64);
        let mut executed: u64 = 0;

        macro_rules! push {
            ($v:expr) => {{
                if op_sp == 255 {
                    return Err("QVM operand stack overflow".to_string());
                }
                op_sp += 1;
                op_stack[op_sp] = $v;
            }};
        }
        macro_rules! pop {
            () => {{
                if op_sp == 0 {
                    return Err("QVM operand stack underflow".to_string());
                }
                let v = op_stack[op_sp];
                op_sp -= 1;
                v
            }};
        }

        loop {
            executed += 1;
            if executed > QVM_INSTRUCTION_BUDGET as u64 {
                return Err("VM instruction budget exceeded".to_string());
            }
            if pc >= ops_len {
                return Err("VM pc out of range".to_string());
            }
            let op = ops[pc];
            pc += 1;

            let Some(mem) = self.memory.bytes_mut_if_unwatched() else {
                return Err("QVM memory became watched during fast execution".to_string());
            };
            macro_rules! read_w {
                ($addr:expr) => {{
                    let a = ($addr) & mask & !3;
                    i32::from_le_bytes([mem[a], mem[a + 1], mem[a + 2], mem[a + 3]])
                }};
            }
            macro_rules! write_w {
                ($addr:expr, $val:expr) => {{
                    let a = ($addr) & mask & !3;
                    let b = ($val as i32).to_le_bytes();
                    mem[a] = b[0];
                    mem[a + 1] = b[1];
                    mem[a + 2] = b[2];
                    mem[a + 3] = b[3];
                }};
            }

            match op {
                FastQvmOp::Undef | FastQvmOp::Ignore => {}
                FastQvmOp::Break => {
                    self.break_count = self.break_count.wrapping_add(1);
                }
                FastQvmOp::Enter(size) => {
                    let Some(next) = sp.checked_sub(size as usize) else {
                        return Err("QVM program stack is misaligned".to_string());
                    };
                    if !next.is_multiple_of(4) || next >= mem.len() {
                        return Err("QVM program stack is misaligned".to_string());
                    }
                    sp = next;
                }
                FastQvmOp::Leave(size) => {
                    let next = sp.wrapping_add(size as usize);
                    if !next.is_multiple_of(4) || next >= mem.len() {
                        return Err("QVM program stack is misaligned".to_string());
                    }
                    sp = next;
                    if let Some((caller_sp, return_pc)) = returns.pop() {
                        if caller_sp != sp {
                            return Err(
                                "QVM function returned with an invalid program stack".to_string()
                            );
                        }
                        pc = return_pc;
                    } else if sp == entry_sp {
                        if op_sp == 0 {
                            return Err("QVM operand stack underflow".to_string());
                        }
                        return Ok(op_stack[op_sp]);
                    } else {
                        let target = read_w!(sp);
                        if target == -1 {
                            if op_sp != 1 {
                                return Err(format!("Interpreter error: opStack = {op_sp}"));
                            }
                            return Ok(op_stack[1]);
                        }
                        if target < 0 || (target as usize) >= jump_table.len() {
                            return Err(format!("invalid QVM instruction index {target}"));
                        }
                        pc = jump_table[target as usize];
                    }
                }
                FastQvmOp::Call => {
                    let return_pc = pc;
                    write_w!(sp, return_pc as i32);
                    let target = pop!();
                    if target >= 0 {
                        let target_idx = target as usize;
                        if target_idx >= jump_table.len() {
                            return Err(format!("invalid QVM instruction index {target}"));
                        }
                        if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                            return Err("VM call depth exceeded".to_string());
                        }
                        returns.push((sp, return_pc));
                        pc = jump_table[target_idx];
                    } else {
                        let trap_number = -1 - target;
                        write_w!(sp + 4, trap_number);
                        let window_start = sp + 4;
                        let mut window_bytes = [0u8; 64];
                        let window_len = mem
                            .len()
                            .saturating_sub(window_start)
                            .min(window_bytes.len());
                        window_bytes[..window_len]
                            .copy_from_slice(&mem[window_start..window_start + window_len]);
                        let saved_ps = self.program_stack;
                        self.program_stack = sp.wrapping_sub(4);
                        let host_result = self.dispatch_syscall_words(&window_bytes[..window_len]);
                        self.program_stack = saved_ps;
                        let value = host_result?;
                        push!(value);
                        pc = return_pc;
                    }
                }
                FastQvmOp::Push => {
                    if op_sp == 255 {
                        return Err("QVM operand stack overflow".to_string());
                    }
                    op_sp += 1;
                }
                FastQvmOp::Pop => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_sp -= 1;
                }
                FastQvmOp::Const(v) => push!(v),
                FastQvmOp::Local(off) => push!((sp as i32).wrapping_add(off)),
                FastQvmOp::Jump => {
                    let target = pop!();
                    if target < 0 || (target as usize) >= jump_table.len() {
                        return Err(format!("invalid QVM instruction index {target}"));
                    }
                    pc = jump_table[target as usize];
                }
                FastQvmOp::Eq(t) => {
                    let r = pop!();
                    if pop!() == r {
                        pc = t;
                    }
                }
                FastQvmOp::Ne(t) => {
                    let r = pop!();
                    if pop!() != r {
                        pc = t;
                    }
                }
                FastQvmOp::Lti(t) => {
                    let r = pop!();
                    if pop!() < r {
                        pc = t;
                    }
                }
                FastQvmOp::Lei(t) => {
                    let r = pop!();
                    if pop!() <= r {
                        pc = t;
                    }
                }
                FastQvmOp::Gti(t) => {
                    let r = pop!();
                    if pop!() > r {
                        pc = t;
                    }
                }
                FastQvmOp::Gei(t) => {
                    let r = pop!();
                    if pop!() >= r {
                        pc = t;
                    }
                }
                FastQvmOp::Ltu(t) => {
                    let r = pop!() as u32;
                    if (pop!() as u32) < r {
                        pc = t;
                    }
                }
                FastQvmOp::Leu(t) => {
                    let r = pop!() as u32;
                    if (pop!() as u32) <= r {
                        pc = t;
                    }
                }
                FastQvmOp::Gtu(t) => {
                    let r = pop!() as u32;
                    if (pop!() as u32) > r {
                        pc = t;
                    }
                }
                FastQvmOp::Geu(t) => {
                    let r = pop!() as u32;
                    if (pop!() as u32) >= r {
                        pc = t;
                    }
                }
                FastQvmOp::Eqf(t) => {
                    let r = f32::from_bits(pop!() as u32);
                    if f32::from_bits(pop!() as u32) == r {
                        pc = t;
                    }
                }
                FastQvmOp::Nef(t) => {
                    let r = f32::from_bits(pop!() as u32);
                    if f32::from_bits(pop!() as u32) != r {
                        pc = t;
                    }
                }
                FastQvmOp::Ltf(t) => {
                    let r = f32::from_bits(pop!() as u32);
                    if f32::from_bits(pop!() as u32) < r {
                        pc = t;
                    }
                }
                FastQvmOp::Lef(t) => {
                    let r = f32::from_bits(pop!() as u32);
                    if f32::from_bits(pop!() as u32) <= r {
                        pc = t;
                    }
                }
                FastQvmOp::Gtf(t) => {
                    let r = f32::from_bits(pop!() as u32);
                    if f32::from_bits(pop!() as u32) > r {
                        pc = t;
                    }
                }
                FastQvmOp::Gef(t) => {
                    let r = f32::from_bits(pop!() as u32);
                    if f32::from_bits(pop!() as u32) >= r {
                        pc = t;
                    }
                }
                FastQvmOp::Load1 => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    let a = (op_stack[op_sp] as u32 as usize) & mask;
                    op_stack[op_sp] = mem[a] as i32;
                }
                FastQvmOp::Load2 => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    let a = (op_stack[op_sp] as u32 as usize) & mask & !1;
                    op_stack[op_sp] = u16::from_le_bytes([mem[a], mem[a + 1]]) as i32;
                }
                FastQvmOp::Load4 => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    let a = (op_stack[op_sp] as u32 as usize) & mask & !3;
                    op_stack[op_sp] =
                        i32::from_le_bytes([mem[a], mem[a + 1], mem[a + 2], mem[a + 3]]);
                }
                FastQvmOp::Store1 => {
                    let v = pop!();
                    let a = (pop!() as u32 as usize) & mask;
                    mem[a] = v as u8;
                }
                FastQvmOp::Store2 => {
                    let v = pop!();
                    let a = (pop!() as u32 as usize) & mask & !1;
                    let b = (v as u16).to_le_bytes();
                    mem[a] = b[0];
                    mem[a + 1] = b[1];
                }
                FastQvmOp::Store4 => {
                    let v = pop!();
                    let a = (pop!() as u32 as usize) & mask & !3;
                    write_w!(a, v);
                }
                FastQvmOp::Arg(off) => {
                    let v = pop!();
                    let a = (sp as i32).wrapping_add(off as i32) as usize;
                    write_w!(a, v);
                }
                FastQvmOp::BlockCopy(count) => {
                    let src_raw = pop!();
                    let dst_raw = pop!();
                    let word_bytes = ((count >> 2) << 2) as usize;
                    let from = (src_raw as u32 as usize) & mask;
                    let to = (dst_raw as u32 as usize) & mask;
                    let mem_len = mask.saturating_add(1).min(mem.len());
                    if from.saturating_add(word_bytes) > mem_len
                        || to.saturating_add(word_bytes) > mem_len
                    {
                        return Err("OP_BLOCK_COPY out of range".to_string());
                    }
                    // Forward 32-bit word copy matching `vm_x86.c:1018-1038` (`rep movsd`, DF=0).
                    for off in (0..word_bytes).step_by(4) {
                        let word = [
                            mem[from + off],
                            mem[from + off + 1],
                            mem[from + off + 2],
                            mem[from + off + 3],
                        ];
                        mem[to + off..to + off + 4].copy_from_slice(&word);
                    }
                }
                FastQvmOp::Sex8 => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (op_stack[op_sp] << 24) >> 24;
                }
                FastQvmOp::Sex16 => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (op_stack[op_sp] << 16) >> 16;
                }
                FastQvmOp::NegI => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = op_stack[op_sp].wrapping_neg();
                }
                FastQvmOp::Bcom => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = !op_stack[op_sp];
                }
                FastQvmOp::NegF => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (-f32::from_bits(op_stack[op_sp] as u32)).to_bits() as i32;
                }
                FastQvmOp::CvIf => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (op_stack[op_sp] as f32).to_bits() as i32;
                }
                FastQvmOp::CvFi => {
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] =
                        crate::qvm_operations::qvm_cvfi(f32::from_bits(op_stack[op_sp] as u32));
                }
                FastQvmOp::Add => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = op_stack[op_sp].wrapping_add(r);
                }
                FastQvmOp::Sub => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = op_stack[op_sp].wrapping_sub(r);
                }
                FastQvmOp::MulI | FastQvmOp::MulU => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = op_stack[op_sp].wrapping_mul(r);
                }
                FastQvmOp::DivI => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    let l = op_stack[op_sp];
                    if r == 0 {
                        return Err("QVM integer division or modulo by zero".to_string());
                    }
                    if l == i32::MIN && r == -1 {
                        return Err("QVM signed division or modulo overflow".to_string());
                    }
                    op_stack[op_sp] = l.wrapping_div(r);
                }
                FastQvmOp::ModI => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    let l = op_stack[op_sp];
                    if r == 0 {
                        return Err("QVM integer division or modulo by zero".to_string());
                    }
                    if l == i32::MIN && r == -1 {
                        return Err("QVM signed division or modulo overflow".to_string());
                    }
                    op_stack[op_sp] = l.wrapping_rem(r);
                }
                FastQvmOp::DivU => {
                    let r = pop!() as u32;
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    if r == 0 {
                        return Err("QVM integer division or modulo by zero".to_string());
                    }
                    op_stack[op_sp] = ((op_stack[op_sp] as u32) / r) as i32;
                }
                FastQvmOp::ModU => {
                    let r = pop!() as u32;
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    if r == 0 {
                        return Err("QVM integer division or modulo by zero".to_string());
                    }
                    op_stack[op_sp] = ((op_stack[op_sp] as u32) % r) as i32;
                }
                FastQvmOp::Band => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] &= r;
                }
                FastQvmOp::Bor => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] |= r;
                }
                FastQvmOp::Bxor => {
                    let r = pop!();
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] ^= r;
                }
                FastQvmOp::Lsh => {
                    let r = pop!() as u32 & 31;
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] <<= r;
                }
                FastQvmOp::Rshi => {
                    let r = pop!() as u32 & 31;
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] >>= r;
                }
                FastQvmOp::Rshu => {
                    let r = pop!() as u32 & 31;
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = ((op_stack[op_sp] as u32) >> r) as i32;
                }
                FastQvmOp::AddF => {
                    let r = f32::from_bits(pop!() as u32);
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (f32::from_bits(op_stack[op_sp] as u32) + r).to_bits() as i32;
                }
                FastQvmOp::SubF => {
                    let r = f32::from_bits(pop!() as u32);
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (f32::from_bits(op_stack[op_sp] as u32) - r).to_bits() as i32;
                }
                FastQvmOp::MulF => {
                    let r = f32::from_bits(pop!() as u32);
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (f32::from_bits(op_stack[op_sp] as u32) * r).to_bits() as i32;
                }
                FastQvmOp::DivF => {
                    let r = f32::from_bits(pop!() as u32);
                    if op_sp == 0 {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    op_stack[op_sp] = (f32::from_bits(op_stack[op_sp] as u32) / r).to_bits() as i32;
                }
            }
        }
    }

    fn run_loop(
        &mut self,
        entry_sp: usize,
        instruction_index: usize,
        argument_words: usize,
    ) -> Result<i32, String> {
        let mut pc = self.target_pc(instruction_index)?;
        let mut sp = entry_sp;
        let mut operands = Operands::new();
        let mut returns: Vec<(usize, usize)> = Vec::new();
        let mut executed: u64 = 0;
        let mut active_scopes: Vec<ActiveScope> = Vec::new();
        let mut active_observers: Vec<ObserverScope> = Vec::new();
        let mut edit_scopes: Vec<WordEditScope> = Vec::new();
        let mut transient_hooks: Vec<(usize, Box<dyn QvmFunctionHook>)> = Vec::new();
        if instruction_index != 0 {
            let is_invocation_hook = self
                .hooks
                .get(&instruction_index)
                .map(|entry| entry.scope == BindScope::Invocations)
                .unwrap_or(false);
            if is_invocation_hook {
                let argument_bytes = argument_words * 4;
                let mut call = self.build_function_call(
                    instruction_index,
                    None,
                    argument_bytes,
                    entry_sp + 8,
                )?;
                if let Some(hook) = self
                    .hooks
                    .get_mut(&instruction_index)
                    .map(|entry| &mut *entry.hook)
                {
                    hook.on_entry(&mut call)?;
                }
                let edits = call.edits().to_vec();
                if !edits.is_empty() {
                    let saved = self.apply_word_edits(entry_sp + 8, argument_bytes, &edits)?;
                    edit_scopes.push(WordEditScope {
                        stack: entry_sp,
                        return_pc: usize::MAX,
                        base: entry_sp + 8,
                        saved,
                    });
                }
                let scope =
                    self.build_active_scope(instruction_index, entry_sp, usize::MAX, 0, call)?;
                active_scopes.push(scope);
            }
        }
        if let Some(eval) = self.region_eval.as_mut() {
            eval.evaluation_stack = entry_sp;
        }
        loop {
            executed += 1;
            if executed > QVM_INSTRUCTION_BUDGET as u64 {
                return Err("VM instruction budget exceeded".to_string());
            }
            self.counter_tick(pc)?;
            if let Some(eval) = &self.region_eval {
                if eval.started
                    && sp == eval.evaluation_stack - eval.frame_size
                    && pc == eval.join_pc
                {
                    if operands.count() != 0 {
                        return Err("QVM region evaluation lost its caller operands".to_string());
                    }
                    if let Some(offset) = eval.region.result {
                        return self.read_word(sp + offset);
                    }
                    return Ok(0);
                }
            }
            {
                let should_cancel = active_scopes.last().map(|scope| scope.instruction_index);
                if let Some(hook_index) = should_cancel {
                    let cancel = if let Some((_, hook)) = transient_hooks
                        .iter_mut()
                        .find(|(index, _)| *index == hook_index)
                    {
                        hook.poll_cancel()
                    } else {
                        self.hooks
                            .get_mut(&hook_index)
                            .map(|entry| entry.hook.poll_cancel())
                            .unwrap_or(false)
                    };
                    if cancel {
                        let cancelled = active_scopes.pop().unwrap();
                        if let Some(index) = edit_scopes
                            .last()
                            .map(|scope| scope.stack)
                            .filter(|stack| *stack == cancelled.stack)
                        {
                            let _ = index;
                            let edit_scope = edit_scopes.pop().unwrap();
                            self.restore_word_edits(edit_scope.base, &edit_scope.saved)?;
                        }
                        if let Some(observer_scope) =
                            active_observers.pop_if(|scope| scope.stack == cancelled.stack)
                        {
                            let index = observer_scope.instruction_index;
                            if let Some(entries) = self.function_observers.get_mut(&index) {
                                for entry in entries.iter_mut() {
                                    if entry.active {
                                        entry.observer.on_exit(&observer_scope.call, 0);
                                    }
                                }
                            }
                        }
                        if let Some(position) = transient_hooks
                            .iter()
                            .rposition(|(index, _)| *index == cancelled.instruction_index)
                        {
                            transient_hooks.remove(position);
                        }
                        if cancelled.return_pc == usize::MAX {
                            return Ok(0);
                        }
                        operands.truncate(cancelled.operand_depth)?;
                        if self.semantics == QvmSemantics::Compiled {
                            if let Some((caller_sp, caller_pc)) = returns.last() {
                                if *caller_sp == cancelled.stack
                                    && *caller_pc == cancelled.return_pc
                                {
                                    returns.pop();
                                }
                            }
                        }
                        sp = cancelled.stack;
                        operands.push(0)?;
                        pc = cancelled.return_pc;
                        continue;
                    }
                }
            }
            {
                let join_entry = active_scopes
                    .last()
                    .and_then(|scope| scope.region_joins.get(&pc).copied());
                if let Some(entry_pc) = join_entry {
                    let (entry, join, region_stack, state) = {
                        let scope = active_scopes.last().unwrap();
                        let region = scope.regions.get(&entry_pc).unwrap();
                        (region.entry, region.join, region.stack, region.state)
                    };
                    // TS region() validates the operand boundary at both
                    // enter and complete phases; check it on join as well.
                    if state == RegionState::Running && sp == region_stack {
                        let depth = active_scopes
                            .last()
                            .map(|scope| scope.operand_depth)
                            .unwrap_or(0);
                        if operands.count() != depth {
                            return Err("QVM region lost its original frame or operand boundary"
                                .to_string());
                        }
                        let hook_index = active_scopes.last().unwrap().instruction_index;
                        if let Some((_, hook)) = transient_hooks
                            .iter_mut()
                            .find(|(index, _)| *index == hook_index)
                        {
                            hook.region_completed(entry, join);
                        } else if let Some(hook) = self
                            .hooks
                            .get_mut(&hook_index)
                            .map(|entry| &mut *entry.hook)
                        {
                            hook.region_completed(entry, join);
                        }
                        if let Some(scope) = active_scopes.last_mut() {
                            if let Some(region) = scope.regions.get_mut(&entry_pc) {
                                region.state = RegionState::Complete;
                            }
                        }
                    }
                }
                let region_info = active_scopes.last().and_then(|scope| {
                    scope.regions.get(&pc).map(|region| {
                        (
                            region.entry,
                            region.join,
                            region.join_pc,
                            region.stack,
                            region.state,
                        )
                    })
                });
                if let Some((entry, join, join_pc, region_stack, state)) = region_info {
                    // TS interpreter.ts checks only sp at the lookup
                    // (regions.get(pc) && sp === region.stack) and
                    // validates the operand boundary inside region(),
                    // throwing on mismatch. Match that split instead
                    // of silently ignoring an operand mismatch here.
                    if sp == region_stack {
                        let depth = active_scopes
                            .last()
                            .map(|scope| scope.operand_depth)
                            .unwrap_or(0);
                        if operands.count() != depth {
                            return Err("QVM region lost its original frame or operand boundary"
                                .to_string());
                        }
                        if state != RegionState::Ready {
                            return Err(
                                "QVM region can execute only once per invocation".to_string()
                            );
                        }
                        let snapshot = self.memory.bytes().to_vec();
                        let frame_size = active_scopes
                            .last()
                            .unwrap()
                            .regions
                            .get(&pc)
                            .unwrap()
                            .enter_frame_size;
                        let decision = {
                            let hook_index = active_scopes.last().unwrap().instruction_index;
                            if let Some((_, hook)) = transient_hooks
                                .iter_mut()
                                .find(|(index, _)| *index == hook_index)
                            {
                                hook.decide_region(entry, join, &snapshot, region_stack, frame_size)
                            } else {
                                let hook = self.hooks.get_mut(&hook_index).unwrap().hook.as_mut();
                                hook.decide_region(entry, join, &snapshot, region_stack, frame_size)
                            }
                        };
                        if decision == QvmRegionDecision::Skip {
                            if let Some(scope) = active_scopes.last_mut() {
                                if let Some(region) = scope.regions.get_mut(&pc) {
                                    region.state = RegionState::Complete;
                                }
                            }
                            pc = join_pc;
                            continue;
                        }
                        if let Some(scope) = active_scopes.last_mut() {
                            if let Some(region) = scope.regions.get_mut(&pc) {
                                region.state = RegionState::Running;
                            }
                        }
                    }
                }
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
                    if self.counter_scope.is_some() {
                        return Err(
                            "QVM counter evaluation cannot trigger a debug break".to_string()
                        );
                    }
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
                    let next = sp
                        .checked_sub(size as usize)
                        .ok_or("QVM program stack is misaligned")?;
                    if let Some(scope) = &self.counter_scope {
                        if next < scope.stack_start {
                            return Err(
                                "QVM evaluation stack would overlap source data".to_string()
                            );
                        }
                    }
                    if let Some(eval) = &self.region_eval {
                        let floor = (self.source_data_end().div_ceil(4)) * 4;
                        if next < floor {
                            return Err(
                                "QVM evaluation stack would overlap source data".to_string()
                            );
                        }
                        let _ = eval;
                    }
                    sp = self.stack(next)?;
                    {
                        let entry_pc = self.target_pc(instruction_index)?;
                        let needs = self
                            .region_eval
                            .as_ref()
                            .map(|eval| !eval.started && pc - 5 == entry_pc)
                            .unwrap_or(false);
                        if needs {
                            let (region_inputs, values, eval_entry) = {
                                let eval = self.region_eval.as_ref().unwrap();
                                (
                                    eval.region.inputs.clone(),
                                    eval.inputs.clone(),
                                    eval.entry_pc,
                                )
                            };
                            for (index, offset) in region_inputs.iter().enumerate() {
                                let value = values
                                    .get(index)
                                    .copied()
                                    .ok_or("Missing QVM region live-in".to_string())?;
                                let at = sp + *offset;
                                self.write_word(at, value)?;
                            }
                            if let Some(eval) = self.region_eval.as_mut() {
                                eval.started = true;
                            }
                            pc = eval_entry;
                        }
                    }
                }
                4 => {
                    let size = self.code_word(pc)?;
                    let _ = pc + 4;
                    sp = self.stack(sp + size as usize)?;
                    let completes_hooked = active_scopes
                        .last()
                        .map(|scope| sp == scope.stack)
                        .unwrap_or(false);
                    if completes_hooked {
                        let scope = active_scopes.pop().unwrap();
                        if scope.return_pc == usize::MAX {
                            if operands.count() != scope.operand_depth + 1 {
                                return Err("QVM function returned with an invalid caller stack"
                                    .to_string());
                            }
                            let result = operands.peek()?;
                            let restore_edit = edit_scopes
                                .last()
                                .map(|edit| edit.stack == scope.stack)
                                .unwrap_or(false);
                            if restore_edit {
                                let edit_scope = edit_scopes.pop().unwrap();
                                self.restore_word_edits(edit_scope.base, &edit_scope.saved)?;
                            }
                            let mapped = if let Some((_, hook)) = transient_hooks
                                .iter_mut()
                                .find(|(index, _)| *index == scope.instruction_index)
                            {
                                hook.on_exit(&scope.call, result)
                            } else if let Some(hook) = self
                                .hooks
                                .get_mut(&scope.instruction_index)
                                .map(|entry| &mut *entry.hook)
                            {
                                hook.on_exit(&scope.call, result)
                            } else {
                                result
                            };
                            if let Some(position) = transient_hooks
                                .iter()
                                .rposition(|(index, _)| *index == scope.instruction_index)
                            {
                                transient_hooks.remove(position);
                            }
                            operands.set(mapped)?;
                            return operands.pop();
                        }
                        if operands.count() != scope.operand_depth + 1 {
                            return Err(
                                "QVM function returned with an invalid caller stack".to_string()
                            );
                        }
                        let restore_edit = edit_scopes
                            .last()
                            .map(|edit| edit.stack == scope.stack)
                            .unwrap_or(false);
                        if restore_edit {
                            let edit_scope = edit_scopes.pop().unwrap();
                            self.restore_word_edits(edit_scope.base, &edit_scope.saved)?;
                        }
                        let result = operands.peek()?;
                        let mapped = if let Some((_, hook)) = transient_hooks
                            .iter_mut()
                            .find(|(index, _)| *index == scope.instruction_index)
                        {
                            hook.on_exit(&scope.call, result)
                        } else if let Some(hook) = self
                            .hooks
                            .get_mut(&scope.instruction_index)
                            .map(|entry| &mut *entry.hook)
                        {
                            hook.on_exit(&scope.call, result)
                        } else {
                            result
                        };
                        operands.set(mapped)?;
                        if let Some(position) = transient_hooks
                            .iter()
                            .rposition(|(index, _)| *index == scope.instruction_index)
                        {
                            transient_hooks.remove(position);
                        }
                        if let Some(observer_scope) =
                            active_observers.pop_if(|observer| observer.stack == scope.stack)
                        {
                            let index = observer_scope.instruction_index;
                            if let Some(entries) = self.function_observers.get_mut(&index) {
                                for entry in entries.iter_mut() {
                                    if entry.active {
                                        entry.observer.on_exit(&observer_scope.call, mapped);
                                    }
                                }
                            }
                        }
                        if self.semantics == QvmSemantics::Compiled {
                            if let Some((caller_sp, caller_pc)) = returns.pop() {
                                if caller_sp != sp || caller_pc != scope.return_pc {
                                    return Err(
                                        "QVM function returned with an invalid program stack"
                                            .to_string(),
                                    );
                                }
                            } else {
                                return Err("QVM function returned with an invalid program stack"
                                    .to_string());
                            }
                            pc = scope.return_pc;
                            continue;
                        }
                        let target = self.read_word(sp)?;
                        if target as usize != scope.return_pc {
                            return Err(
                                "QVM function returned with an invalid program stack".to_string()
                            );
                        }
                        pc = scope.return_pc;
                        continue;
                    }
                    if active_observers
                        .last()
                        .map(|observer| observer.stack == sp)
                        .unwrap_or(false)
                        || edit_scopes
                            .last()
                            .map(|edit| edit.stack == sp)
                            .unwrap_or(false)
                    {
                        let observer_scope = if active_observers
                            .last()
                            .map(|observer| observer.stack == sp)
                            .unwrap_or(false)
                        {
                            Some(active_observers.pop().unwrap())
                        } else {
                            None
                        };
                        let restore_edit = edit_scopes
                            .last()
                            .map(|edit| edit.stack == sp)
                            .unwrap_or(false);
                        if restore_edit {
                            let edit_scope = edit_scopes.pop().unwrap();
                            self.restore_word_edits(edit_scope.base, &edit_scope.saved)?;
                        }
                        if let Some(observer_scope) = observer_scope {
                            if operands.count() != observer_scope.operand_depth + 1 {
                                return Err("QVM function returned with an invalid caller stack"
                                    .to_string());
                            }
                            let result = operands.peek()?;
                            let index = observer_scope.instruction_index;
                            if let Some(entries) = self.function_observers.get_mut(&index) {
                                for entry in entries.iter_mut() {
                                    if entry.active {
                                        entry.observer.on_exit(&observer_scope.call, result);
                                    }
                                }
                            }
                        }
                    }
                    if let Some((caller_sp, return_pc)) = returns.pop() {
                        if caller_sp != sp {
                            return Err(
                                "QVM function returned with an invalid program stack".to_string()
                            );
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
                        if self.counter_scope.is_some() {
                            let admitted = self
                                .counter_scope
                                .as_ref()
                                .map(|scope| scope.functions.contains(&target_index))
                                .unwrap_or(false);
                            if !admitted {
                                return Err(
                                    "QVM counter evaluation called an undeclared source function"
                                        .to_string(),
                                );
                            }
                        }
                        let counter_active = self.counter_scope.is_some();
                        let explicit_hook = self
                            .hooks
                            .get(&target_index)
                            .map(|entry| entry.scope == BindScope::Calls)
                            .unwrap_or(false);
                        let observed = self
                            .function_observers
                            .get(&target_index)
                            .map(|entries| entries.iter().any(|entry| entry.active))
                            .unwrap_or(false);
                        let has_resolver = self.function_resolver.is_some();
                        if !counter_active && (explicit_hook || observed || has_resolver) {
                            let caller_index = return_pc
                                .checked_sub(1)
                                .and_then(|at| image_instruction_index(&self.image, at));
                            let argument_bytes = caller_index
                                .map(|index| self.argument_bytes_for_caller(index))
                                .unwrap_or(0);
                            let mut call = self.build_function_call(
                                target_index,
                                caller_index,
                                argument_bytes,
                                sp + 8,
                            )?;
                            call.instruction_index = target_index;
                            if observed {
                                if let Some(entries) =
                                    self.function_observers.get_mut(&target_index)
                                {
                                    for entry in entries.iter_mut() {
                                        if entry.active {
                                            entry.observer.on_entry(&call);
                                        }
                                    }
                                }
                            }
                            let mut replacement: Option<i32> = None;
                            let mut effective_index = target_index;
                            let mut effective_byte = target_byte;
                            let mut transient: Option<Box<dyn QvmFunctionHook>> = None;
                            if explicit_hook {
                                if let Some(hook) = self
                                    .hooks
                                    .get_mut(&target_index)
                                    .map(|entry| &mut *entry.hook)
                                {
                                    hook.on_entry(&mut call)?;
                                }
                                replacement = self
                                    .hooks
                                    .get_mut(&target_index)
                                    .and_then(|entry| entry.hook.replacement_value());
                            } else if has_resolver {
                                let first = call.words.first().copied().unwrap_or(0);
                                let words = call.words.clone();
                                let resolved = {
                                    let resolver = self.function_resolver.as_mut().unwrap();
                                    resolver(target_index, first, &words)
                                };
                                if let Some(mut hook) = resolved {
                                    hook.on_entry(&mut call)?;
                                    replacement = hook.replacement_value();
                                    if let Some(redirect) = hook.redirected_entry() {
                                        let instruction = self.image.instructions.get(redirect);
                                        match instruction {
                                            Some(instruction)
                                                if instruction.opcode == QvmOpcode::Enter as u8 => {
                                            }
                                            _ => {
                                                return Err("QVM resolver requires a function entry instruction".to_string());
                                            }
                                        }
                                        effective_index = redirect;
                                        effective_byte = self.target_pc(redirect)?;
                                    }
                                    if replacement.is_none() {
                                        transient = Some(hook);
                                    }
                                }
                            }
                            if let Some(value) = replacement {
                                if observed {
                                    if let Some(entries) =
                                        self.function_observers.get_mut(&target_index)
                                    {
                                        for entry in entries.iter_mut() {
                                            if entry.active {
                                                entry.observer.on_exit(&call, value);
                                            }
                                        }
                                    }
                                }
                                operands.push(value)?;
                                pc = if self.semantics == QvmSemantics::Compiled {
                                    return_pc
                                } else {
                                    self.read_word(sp)? as usize
                                };
                                continue;
                            }
                            let edits = call.edits().to_vec();
                            if !edits.is_empty() {
                                let saved =
                                    self.apply_word_edits(sp + 8, argument_bytes, &edits)?;
                                edit_scopes.push(WordEditScope {
                                    stack: sp,
                                    return_pc,
                                    base: sp + 8,
                                    saved,
                                });
                            }
                            let operand_depth = operands.count();
                            if let Some(mut hook) = transient {
                                let region_decls = hook.region_declarations();
                                let branch_decls = hook.branch_declarations();
                                let scope = self.build_active_scope_from_declarations(
                                    effective_index,
                                    sp,
                                    return_pc,
                                    operand_depth,
                                    region_decls,
                                    branch_decls,
                                    call.clone(),
                                )?;
                                if self.semantics == QvmSemantics::Compiled {
                                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                        return Err("VM call depth exceeded".to_string());
                                    }
                                    returns.push((sp, return_pc));
                                }
                                active_scopes.push(scope);
                                transient_hooks.push((effective_index, hook));
                                if observed {
                                    active_observers.push(ObserverScope {
                                        instruction_index: target_index,
                                        stack: sp,
                                        return_pc,
                                        operand_depth,
                                        call,
                                    });
                                }
                                pc = effective_byte;
                            } else if explicit_hook {
                                let scope = self.build_active_scope(
                                    target_index,
                                    sp,
                                    return_pc,
                                    operand_depth,
                                    call.clone(),
                                )?;
                                if self.semantics == QvmSemantics::Compiled {
                                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                        return Err("VM call depth exceeded".to_string());
                                    }
                                    returns.push((sp, return_pc));
                                }
                                active_scopes.push(scope);
                                if observed {
                                    active_observers.push(ObserverScope {
                                        instruction_index: target_index,
                                        stack: sp,
                                        return_pc,
                                        operand_depth,
                                        call,
                                    });
                                }
                                pc = target_byte;
                            } else if observed {
                                if self.semantics == QvmSemantics::Compiled {
                                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                        return Err("VM call depth exceeded".to_string());
                                    }
                                    returns.push((sp, return_pc));
                                }
                                active_observers.push(ObserverScope {
                                    instruction_index: target_index,
                                    stack: sp,
                                    return_pc,
                                    operand_depth,
                                    call,
                                });
                                pc = target_byte;
                            } else {
                                if self.semantics == QvmSemantics::Compiled {
                                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                        return Err("VM call depth exceeded".to_string());
                                    }
                                    returns.push((sp, return_pc));
                                }
                                pc = target_byte;
                            }
                        } else {
                            let is_hooked = self
                                .hooks
                                .get(&target_index)
                                .map(|entry| entry.scope == BindScope::Calls)
                                .unwrap_or(false);
                            if is_hooked {
                                let scope = self.build_active_scope(
                                    target_index,
                                    sp,
                                    return_pc,
                                    operands.count(),
                                    QvmFunctionCall {
                                        instruction_index: target_index,
                                        caller_instruction: None,
                                        argument_bytes: 0,
                                        words: Vec::new(),
                                        memory: Vec::new(),
                                        edits: Vec::new(),
                                    },
                                )?;
                                if self.semantics == QvmSemantics::Compiled {
                                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                        return Err("VM call depth exceeded".to_string());
                                    }
                                    returns.push((sp, return_pc));
                                }
                                active_scopes.push(scope);
                                pc = target_byte;
                            } else {
                                if self.semantics == QvmSemantics::Compiled {
                                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                                        return Err("VM call depth exceeded".to_string());
                                    }
                                    returns.push((sp, return_pc));
                                }
                                pc = target_byte;
                            }
                        }
                    } else {
                        if self.counter_scope.is_some() {
                            return Err(
                                "QVM counter evaluation cannot call an engine service".to_string()
                            );
                        }
                        let trap_number = -1 - target;
                        self.write_word(sp + 4, trap_number)?;
                        let window_start = sp + 4;
                        let mut window_bytes = [0u8; 64];
                        let window_len = {
                            let bytes = self.memory.bytes();
                            let avail = bytes
                                .len()
                                .saturating_sub(window_start)
                                .min(window_bytes.len());
                            window_bytes[..avail]
                                .copy_from_slice(&bytes[window_start..window_start + avail]);
                            avail
                        };
                        let program_stack = self.program_stack;
                        self.program_stack = sp - 4;
                        let host_result = self.dispatch_syscall_words(&window_bytes[..window_len]);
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
                    let branch_pc = pc - 1;
                    let target = self.code_word(pc)?;
                    let original = eval_branch(branch_name(opcode).unwrap(), left, right)?;
                    let decided = {
                        let bound = active_scopes
                            .last()
                            .map(|scope| scope.branches.contains(&branch_pc))
                            .unwrap_or(false);
                        if bound {
                            let branch_index = image_instruction_index(&self.image, branch_pc)
                                .unwrap_or(usize::MAX);
                            let hook_index = active_scopes.last().unwrap().instruction_index;
                            if let Some((_, hook)) = transient_hooks
                                .iter_mut()
                                .find(|(index, _)| *index == hook_index)
                            {
                                hook.decide_branch(branch_index, original)
                            } else {
                                let hook = self.hooks.get_mut(&hook_index).unwrap().hook.as_mut();
                                hook.decide_branch(branch_index, original)
                            }
                        } else {
                            original
                        }
                    };
                    pc += 4;
                    if decided {
                        if target < 0 {
                            return Err(format!("invalid QVM instruction index {}", target));
                        }
                        pc = self.target_pc(target as usize)?;
                    }
                }
                27 => {
                    let address = self.mask(operands.peek()?);
                    if let Some(value) = self.counter_read_span(address, 1)? {
                        operands.set(value)?;
                        continue;
                    }
                    let bytes = self.memory.bytes();
                    if address >= bytes.len() {
                        return Err("QVM data load is out of range".to_string());
                    }
                    operands.set(bytes[address] as i32)?;
                }
                28 => {
                    let address = self.mask(operands.peek()?);
                    if let Some(value) = self.counter_read_span(address, 2)? {
                        operands.set(value)?;
                        continue;
                    }
                    let bytes = self.memory.bytes();
                    if address + 2 > bytes.len() {
                        return Err("QVM memory access exceeds allocation".to_string());
                    }
                    operands.set(u16::from_le_bytes(
                        bytes[address..address + 2].try_into().unwrap(),
                    ) as i32)?;
                }
                29 => {
                    let address = self.mask(operands.peek()?);
                    operands.set(self.read_word(address)?)?;
                }
                30 => {
                    let value = operands.pop()?;
                    let address = self.mask(operands.pop()?);
                    if self.counter_write_span(address, 1, value)? {
                        continue;
                    }
                    if address >= self.memory.bytes().len() {
                        return Err("QVM data store is out of range".to_string());
                    }
                    self.memory.write_bytes(address, &[value as u8])?;
                }
                31 => {
                    let value = operands.pop()?;
                    let address = self.mask(operands.pop()?) & !1;
                    if self.counter_write_span(address, 2, value)? {
                        continue;
                    }
                    if address + 2 > self.memory.bytes().len() {
                        return Err("QVM memory access exceeds allocation".to_string());
                    }
                    self.memory
                        .write_bytes(address, &(value as u16).to_le_bytes())?;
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
                    if self.counter_scope.is_some() {
                        return Err("QVM counter evaluation cannot copy source memory".to_string());
                    }
                    let source = operands.pop()?;
                    let destination = operands.pop()?;
                    let count = self.code_word(pc)?;
                    pc += 4;
                    if self.semantics == QvmSemantics::Interpreted {
                        let from = self.mask(source);
                        let to = self.mask(destination);
                        let mask = self.image.data_mask as i32;
                        let srci = from as i32;
                        let desti = to as i32;
                        let source_count = (srci.wrapping_add(count) & mask).wrapping_sub(srci);
                        let copied_i = if source_count > 0 {
                            (desti.wrapping_add(source_count) & mask).wrapping_sub(desti)
                        } else {
                            0
                        };
                        if ((from as i32) | (to as i32) | copied_i) & 3 != 0 {
                            return Err("OP_BLOCK_COPY not dword aligned".to_string());
                        }
                        if copied_i > 0 {
                            let copied = copied_i as usize;
                            // Descending 32-bit word copy matching `vm_interpreted.c:486-487`
                            // (`for (i = count - 1; i >= 0; i--) dest[i] = src[i];`).
                            for word in (0..copied).step_by(4).rev() {
                                let value = self.read_word(from + word)?;
                                self.write_word(to + word, value)?;
                            }
                        }
                        continue;
                    }
                    if count < 0 {
                        return Err("OP_BLOCK_COPY out of range".to_string());
                    }
                    let word_bytes = ((count >> 2) << 2) as usize;
                    let from = self.mask(source);
                    let to = self.mask(destination);
                    let mem_len = (self.image.data_mask as usize)
                        .saturating_add(1)
                        .min(self.memory.bytes().len());
                    if from.saturating_add(word_bytes) > mem_len
                        || to.saturating_add(word_bytes) > mem_len
                    {
                        return Err("OP_BLOCK_COPY out of range".to_string());
                    }
                    // Forward 32-bit word copy matching `vm_x86.c:1018-1038` (`rep movsd`, DF=0).
                    for offset in (0..word_bytes).step_by(4) {
                        let bytes = &self.memory.bytes()[from + offset..from + offset + 4];
                        let word = [bytes[0], bytes[1], bytes[2], bytes[3]];
                        self.memory.write_bytes(to + offset, &word)?;
                    }
                }
                35..=37 => {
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
                38 | 39 | 40 | 41 | 42 | 43 | 44 | 45 | 46 | 47 | 48 | 50 | 51 | 52 | 54 | 55
                | 56 | 57 => {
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

// ---------------------------------------------------------------------
// Cgame scene-presentation host (`QvmModPresentation` host wrap +
// `sceneSyscall` in `mod-presentation.ts`, `sceneSyscall(call) ??
// options.host(call)`): the `QvmSyscallHost` decorator that answers
// the original cgame snapshot traps from the retained source records
// first and delegates every other trap to the inner host. The
// `CG_R_ADDREFENTITYTOSCENE` leg forwards to the installed body
// submissions (`QvmSceneBodySubmissions::scene_syscall`, the
// `bindBody` mesh scopes); without them it delegates like any
// unhandled trap, matching `sceneSyscall` returning null outside a
// mesh scope. Presentation phase gating (`current()`) stays with the
// caller, like `ModPresentationExecutor::current`.
// ---------------------------------------------------------------------

/// Shared scene-presentation state (`currentGameState`,
/// `snapshotNumber`, `snapshots`, `commands` and `arguments_` in
/// `QvmModPresentation`, `mod-presentation.ts`): the source records
/// the scene traps read. The session layer owns the module and
/// publishes into this state between frames (the `acceptScene` +
/// `context()` publication); the host below answers the cgame scene
/// traps from it. Fields are public like `ModPresentationExecutor`'s
/// so publication needs no setter API.
#[derive(Clone, Debug)]
pub struct ScenePresentationState {
    /// `declaration.runtime === "qvm-scene"` (`sceneSyscall` gate).
    pub scene_runtime: bool,
    /// `currentGameState` (`context()` publishes it each frame).
    pub current_game_state: Option<QvmGameState>,
    /// `snapshotNumber` (the retained-ring cursor).
    pub snapshot_number: i32,
    /// `snapshots` ring (published snapshots by number).
    pub snapshots: HashMap<i32, SourceSnapshot>,
    /// `commands` retained server-command history by sequence.
    pub commands: HashMap<i32, Vec<String>>,
    /// `arguments_` (the last `CG_GETSERVERCOMMAND` argv).
    pub arguments: Vec<String>,
}

impl ScenePresentationState {
    pub fn new(scene_runtime: bool) -> Self {
        Self {
            scene_runtime,
            current_game_state: None,
            snapshot_number: 0,
            snapshots: HashMap::new(),
            commands: HashMap::new(),
            arguments: Vec::new(),
        }
    }
}

/// Cgame scene-presentation host: the `QvmModPresentation` host wrap
/// (`host: call => sceneSyscall(call) ?? options.host(call)` in
/// `mod-presentation.ts`). Install as the module's host,
/// `QvmModule<QvmScenePresentationHost<Inner>>`; the session keeps a
/// clone of `state` (and of `body` when installed below) to publish
/// per-frame source records between module calls.
pub struct QvmScenePresentationHost<Inner: QvmSyscallHost> {
    inner: Inner,
    state: Rc<RefCell<ScenePresentationState>>,
    body: Option<Rc<RefCell<QvmSceneBodySubmissions>>>,
}

impl<Inner: QvmSyscallHost> QvmScenePresentationHost<Inner> {
    /// `body` carries the `CG_R_ADDREFENTITYTOSCENE` capture when the
    /// scene body scopes are installed (`QvmSceneBodySubmissions`,
    /// enabled with `enable`); `None` delegates that trap like any
    /// sceneSyscall miss.
    pub fn new(
        inner: Inner,
        state: Rc<RefCell<ScenePresentationState>>,
        body: Option<Rc<RefCell<QvmSceneBodySubmissions>>>,
    ) -> Self {
        Self { inner, state, body }
    }
}

impl<Inner: QvmSyscallHost> QvmSyscallHost for QvmScenePresentationHost<Inner> {
    fn handle_syscall(
        &mut self,
        role: QvmRole,
        abi_profile: AbiProfile,
        classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        // `sceneSyscall` gate: qvm-scene cgame engine traps only.
        if role != QvmRole::Cgame || !self.state.borrow().scene_runtime {
            return self.inner.handle_syscall(
                role,
                abi_profile,
                classified,
                raw_trap,
                words,
                memory,
                command_arguments,
            );
        }
        let Some(code) = classified else {
            return self.inner.handle_syscall(
                role,
                abi_profile,
                classified,
                raw_trap,
                words,
                memory,
                command_arguments,
            );
        };
        match code {
            CG_GETGAMESTATE => {
                let borrowed = self.state.borrow();
                let Some(state) = borrowed.current_game_state.as_ref() else {
                    return Err("Component cgame has no active source gameState".to_string());
                };
                let (offset, _) = memory.span(word_at(words, 1), QVM_GAME_STATE_BYTES, 0)?;
                write_source_qvm_game_state(memory, offset, state)?;
                Ok(Some(0))
            }
            CG_GETCURRENTSNAPSHOTNUMBER => {
                let borrowed = self.state.borrow();
                let number = borrowed.snapshot_number;
                let server_time = borrowed
                    .snapshots
                    .get(&number)
                    .map(|snapshot| snapshot.server_time)
                    .unwrap_or(0);
                let (number_offset, _) = memory.span(word_at(words, 1), 4, 0)?;
                let (time_offset, _) = memory.span(word_at(words, 2), 4, 0)?;
                memory.write_i32_le(number_offset, number)?;
                memory.write_i32_le(time_offset, server_time)?;
                Ok(Some(0))
            }
            CG_GETSNAPSHOT => {
                let number = word_at(words, 1);
                let borrowed = self.state.borrow();
                if number > borrowed.snapshot_number {
                    return Err("Component cgame requested a future snapshot".to_string());
                }
                let Some(snapshot) = borrowed.snapshots.get(&number) else {
                    return Ok(Some(0));
                };
                let profile = abi_for_game_data(abi_profile);
                let (offset, _) = memory.span(word_at(words, 2), qvm_snapshot_bytes(profile), 0)?;
                write_source_qvm_snapshot(memory, offset, snapshot, profile)?;
                Ok(Some(1))
            }
            CG_GETSERVERCOMMAND => {
                let mut borrowed = self.state.borrow_mut();
                let Some(arguments) = borrowed.commands.get(&word_at(words, 1)).cloned() else {
                    return Err(
                        "Component cgame server command fell outside retained source history"
                            .to_string(),
                    );
                };
                let empty = arguments.is_empty();
                borrowed.arguments = arguments;
                Ok(Some(if empty { 0 } else { 1 }))
            }
            CG_R_ADDREFENTITYTOSCENE => {
                let Some(body) = self.body.as_ref() else {
                    return self.inner.handle_syscall(
                        role,
                        abi_profile,
                        classified,
                        raw_trap,
                        words,
                        memory,
                        command_arguments,
                    );
                };
                let call = BodyHostCall {
                    is_engine: true,
                    role,
                    code,
                    ptr_word: word_at(words, 1),
                    guest_bytes: memory.bytes(),
                };
                let captured = body.borrow().scene_syscall(&call)?;
                if captured {
                    Ok(Some(0))
                } else {
                    self.inner.handle_syscall(
                        role,
                        abi_profile,
                        classified,
                        raw_trap,
                        words,
                        memory,
                        command_arguments,
                    )
                }
            }
            _ => self.inner.handle_syscall(
                role,
                abi_profile,
                classified,
                raw_trap,
                words,
                memory,
                command_arguments,
            ),
        }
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
    pub fn initialize(
        &mut self,
        level_time: i32,
        random_seed: i32,
        restart: bool,
    ) -> Result<(), String> {
        self.module.call(
            &[export::GAME_INIT, level_time, random_seed, restart as i32],
            0,
        )?;
        Ok(())
    }
    pub fn shutdown(&mut self, restart: bool) -> Result<(), String> {
        self.module
            .call(&[export::GAME_SHUTDOWN, restart as i32], 0)?;
        Ok(())
    }
    pub fn client_connect(
        &mut self,
        client: i32,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<i32>, String> {
        let denied = self.module.call(
            &[
                export::GAME_CLIENT_CONNECT,
                client,
                first_time as i32,
                is_bot as i32,
            ],
            0,
        )?;
        Ok(if denied == 0 { None } else { Some(denied) })
    }
    pub fn client_begin(&mut self, client: i32) -> Result<(), String> {
        self.module.call(&[export::GAME_CLIENT_BEGIN, client], 0)?;
        Ok(())
    }
    pub fn client_userinfo_changed(&mut self, client: i32) -> Result<(), String> {
        self.module
            .call(&[export::GAME_CLIENT_USERINFO_CHANGED, client], 0)?;
        Ok(())
    }
    pub fn client_disconnect(&mut self, client: i32) -> Result<(), String> {
        self.module
            .call(&[export::GAME_CLIENT_DISCONNECT, client], 0)?;
        Ok(())
    }
    pub fn client_command(&mut self, client: i32, arguments: Vec<String>) -> Result<(), String> {
        self.module
            .command(&[export::GAME_CLIENT_COMMAND, client], arguments)?;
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
        Ok(self
            .module
            .command(&[export::GAME_CONSOLE_COMMAND], arguments)?
            != 0)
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
        Ok(Self {
            module,
            phase: CgamePhase::Created,
            generation: 0,
        })
    }
    pub fn supports_input_events(&self) -> bool {
        self.module.api_version() >= 4
    }
    pub fn init(
        &mut self,
        server_message: i64,
        _seq: i64,
        _client: i64,
        lifetime: &mut dyn QvmCgameLifetime,
    ) -> Result<(), String> {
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
        self.module.call(
            &[
                export::CG_INIT,
                server_message as i32,
                _seq as i32,
                _client as i32,
            ],
            0,
        )?;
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
        Ok(self
            .module
            .command(&[export::CG_CONSOLE_COMMAND], arguments)?
            != 0)
    }
    pub fn draw_active_frame(&mut self, time: i32, stereo: i32, demo: bool) -> Result<(), String> {
        self.module.call(
            &[export::CG_DRAW_ACTIVE_FRAME, time, stereo, demo as i32],
            0,
        )?;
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
        self.module
            .call(&[export::CG_KEY_EVENT, key, down as i32], 0)?;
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
        self.module
            .call(&[export::UI_KEY_EVENT, key, down as i32], 0)?;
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
        Ok(self
            .module
            .command(&[export::UI_CONSOLE_COMMAND, time], arguments)?
            != 0)
    }
    pub fn draw_connect_screen(&mut self, overlay: bool) -> Result<(), String> {
        self.module
            .call(&[export::UI_DRAW_CONNECT_SCREEN, overlay as i32], 0)?;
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
