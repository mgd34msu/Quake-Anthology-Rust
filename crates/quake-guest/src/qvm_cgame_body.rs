// SPDX-License-Identifier: GPL-2.0-or-later
//! Cgame body submission bindings.
//! Port of `src/compat/qvm/cgame-body.ts` (`QvmBodySubmissions`):
//! constructor validation, `enable`/`close` function-binding hooks
//! (body + mesh scopes over `QvmModule::bind_function`), and
//! `suppress` for `CG_R_ADDREFENTITYTOSCENE`. The sync hook
//! surface carries no caller stack pointer, so `locals` ranges span
//! the allocation and resolve to the innermost live body.
//!
//! Also ports the scene body legs of
//! `src/compat/qvm/mod-presentation.ts` (`bindBody`, the
//! `CG_R_ADDREFENTITYTOSCENE` leg of `sceneSyscall`, and the
//! `eventCheck` restore seeding): per-actor `base`/`passes`
//! aggregation into [`QvmBodyPresentation`] behind
//! [`QvmSceneBodySubmissions`].

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::qvm_body_scope::{qualify_qvm_body_calls, QvmBodyDeclaration, QvmBodyPart};
use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_import::QvmRole;
use crate::qvm_module::{QvmFunctionCall, QvmFunctionHook, QvmModule};
use crate::qvm_render_record::{read_qvm_ref_entity, QvmRefEntity, QVM_REF_ENTITY_BYTES};
use crate::qvm_syscall_host::QvmSyscallHost;

/// `CG_R_ADDREFENTITYTOSCENE` trap (`QvmCgameImport` in `abi.ts`).
pub const CG_R_ADDREFENTITYTOSCENE: i32 = 41;

/// `QvmBodySubmission` in `src/compat/qvm/cgame-body.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmBodySubmission {
    pub entry: usize,
    pub actor_argument: usize,
    pub entity_number_offset: usize,
    pub reference_argument: Option<usize>,
    pub when_argument: Option<usize>,
    pub when_equals: Option<i32>,
    pub mesh: Option<QvmBodyDeclaration>,
}

/// Validated body submission: qualified calls per entry.
#[derive(Clone, Debug, Default)]
pub struct ValidatedBodySubmissions {
    pub calls: BTreeMap<usize, BTreeMap<usize, QvmBodyPart>>,
}

/// `QvmBodySubmissions` constructor checks in
/// `src/compat/qvm/cgame-body.ts`.
pub fn validate_body_submissions(
    image: &QvmImage,
    declarations: &[QvmBodySubmission],
) -> Result<ValidatedBodySubmissions, String> {
    let mut seen = std::collections::HashSet::new();
    let mut calls = BTreeMap::new();
    for declaration in declarations {
        let instruction = image.instructions.get(declaration.entry);
        match instruction {
            Some(instruction)
                if instruction.opcode == QvmOpcode::Enter as u8 && instruction.operand >= 8 => {}
            _ => {
                return Err(
                    "Cgame body declaration requires a unique source function entry".to_string(),
                );
            }
        }
        if !seen.insert(declaration.entry) {
            return Err(
                "Cgame body declaration requires a unique source function entry".to_string(),
            );
        }
        let mut arguments = vec![declaration.actor_argument];
        if let Some(when) = declaration.when_argument {
            arguments.push(when);
        }
        if let Some(reference) = declaration.reference_argument {
            arguments.push(reference);
        }
        if arguments
            .iter()
            .any(|&argument| argument >= QVM_MAX_PRIVATE_ARGUMENT_WORDS)
        {
            return Err("Cgame body argument is outside the source ABI".to_string());
        }
        if declaration.entity_number_offset % 4 != 0 {
            return Err("Cgame body entity number requires an aligned field offset".to_string());
        }
        let qualified = match &declaration.mesh {
            None => BTreeMap::new(),
            Some(mesh) => qualify_qvm_body_calls(image, mesh)?,
        };
        calls.insert(declaration.entry, qualified);
    }
    Ok(ValidatedBodySubmissions { calls })
}

/// `capturesPlayerMeshes` in `src/compat/qvm/cgame-body.ts`.
pub fn captures_player_meshes(declarations: &[QvmBodySubmission]) -> bool {
    declarations
        .iter()
        .any(|declaration| declaration.mesh.is_some())
}

/// Mesh capture seam (`QvmBodyCapture` in `cgame-body.ts`).
pub trait QvmBodyCapture {
    fn selected(&self, entity: i32) -> bool;
    fn submit(&self, entity: i32, part: QvmBodyPart, source: &QvmRefEntity, base: bool) -> bool;
}

/// One live body range (`BodyRange` in `cgame-body.ts`).
#[derive(Clone, Debug)]
pub struct BodyRange {
    pub start: usize,
    pub end: usize,
    pub entity: i32,
    pub state: i64,
    pub hidden: bool,
    pub declaration: QvmBodySubmission,
    pub calls: BTreeMap<usize, QvmBodyPart>,
}

/// One live mesh scope (`meshes` in `cgame-body.ts`).
#[derive(Clone, Debug)]
pub struct MeshScope {
    pub range: Rc<BodyRange>,
    pub pointer: i32,
    pub part: QvmBodyPart,
    pub shader: i32,
}

/// Host-call view for `suppress` (`QvmHostCall` in `syscalls.ts`):
/// engine cgame `CG_R_ADDREFENTITYTOSCENE` with the refEntity
/// pointer word and guest bytes.
pub struct BodyHostCall<'a> {
    pub is_engine: bool,
    pub role: QvmRole,
    pub code: i32,
    pub ptr_word: i32,
    pub guest_bytes: &'a [u8],
}

struct BodyState {
    ranges: Vec<Rc<BodyRange>>,
    meshes: Vec<Rc<MeshScope>>,
    hidden: Rc<dyn Fn(i32) -> bool>,
    capture: Option<Rc<dyn QvmBodyCapture>>,
}

fn masked_addr(word: i32, length: usize) -> Result<usize, String> {
    if length == 0 {
        return Err("QVM memory span exceeds allocation or has an invalid length".to_string());
    }
    if (length & (length - 1)) != 0 {
        // Non-power-of-two snapshot (test harnesses): fall back to
        // modulo masking so containment still resolves.
        return Ok((word as u32 as usize) % length);
    }
    Ok((word as u32 as usize) & (length - 1))
}

fn read_entity_number(
    bytes: &[u8],
    actor_word: i32,
    entity_number_offset: usize,
) -> Result<i32, String> {
    let base = masked_addr(actor_word, bytes.len())?;
    let address = base
        .checked_add(entity_number_offset)
        .ok_or_else(|| "QVM memory span exceeds allocation or has an invalid length".to_string())?;
    if address.checked_add(4).is_none_or(|end| end > bytes.len()) {
        return Err("QVM memory span exceeds allocation or has an invalid length".to_string());
    }
    Ok(i32::from_le_bytes(
        bytes[address..address + 4].try_into().unwrap(),
    ))
}

fn span_start(bytes: &[u8], word: i32, length: usize) -> Result<usize, String> {
    let start = masked_addr(word, bytes.len())?;
    if start
        .checked_add(length)
        .is_none_or(|end| end > bytes.len())
    {
        return Err("QVM memory span exceeds allocation or has an invalid length".to_string());
    }
    Ok(start)
}

fn read_word_at(bytes: &[u8], word: i32) -> Result<i32, String> {
    let start = span_start(bytes, word, 4)?;
    Ok(i32::from_le_bytes(
        bytes[start..start + 4].try_into().unwrap(),
    ))
}

fn read_i32_at(bytes: &[u8], offset: usize) -> Result<i32, String> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| "QVM memory span exceeds allocation or has an invalid length".to_string())?;
    if end > bytes.len() {
        return Err("QVM memory span exceeds allocation or has an invalid length".to_string());
    }
    Ok(i32::from_le_bytes(
        bytes[offset..offset + 4].try_into().unwrap(),
    ))
}

/// Live body submissions (`QvmBodySubmissions` in `cgame-body.ts`).
pub struct QvmBodySubmissions {
    image: QvmImage,
    role: QvmRole,
    declarations: Vec<QvmBodySubmission>,
    calls: BTreeMap<usize, BTreeMap<usize, QvmBodyPart>>,
    state: Rc<RefCell<BodyState>>,
    bound: Vec<usize>,
}

impl QvmBodySubmissions {
    /// Constructor validation (`new` in `cgame-body.ts`): authored
    /// cgame bytecode, unique `OP_ENTER` entries, ABI arguments,
    /// aligned offsets, qualified mesh calls.
    pub fn new(
        image: &QvmImage,
        role: QvmRole,
        declarations: Vec<QvmBodySubmission>,
        hidden: Box<dyn Fn(i32) -> bool>,
        capture: Option<Box<dyn QvmBodyCapture>>,
    ) -> Result<Self, String> {
        Self::new_rc(
            image,
            role,
            declarations,
            Rc::from(hidden),
            capture.map(Rc::from),
        )
    }

    pub fn new_rc(
        image: &QvmImage,
        role: QvmRole,
        declarations: Vec<QvmBodySubmission>,
        hidden: Rc<dyn Fn(i32) -> bool>,
        capture: Option<Rc<dyn QvmBodyCapture>>,
    ) -> Result<Self, String> {
        if role != QvmRole::Cgame {
            return Err("Body submissions require authored cgame bytecode".to_string());
        }
        let validated = validate_body_submissions(image, &declarations)?;
        Ok(Self {
            image: image.clone(),
            role,
            declarations,
            calls: validated.calls,
            state: Rc::new(RefCell::new(BodyState {
                ranges: Vec::new(),
                meshes: Vec::new(),
                hidden,
                capture,
            })),
            bound: Vec::new(),
        })
    }

    /// `capturesPlayerMeshes` getter.
    pub fn captures_player_meshes(&self) -> bool {
        captures_player_meshes(&self.declarations)
    }

    /// Bound entries mirroring `removals.length`.
    pub fn removals_len(&self) -> usize {
        self.bound.len()
    }

    pub fn is_enabled(&self) -> bool {
        !self.bound.is_empty()
    }

    pub fn bound_entries(&self) -> &[usize] {
        &self.bound
    }

    pub fn ranges_len(&self) -> usize {
        self.state.borrow().ranges.len()
    }

    pub fn meshes_len(&self) -> usize {
        self.state.borrow().meshes.len()
    }

    /// Enable/disable the function bindings (`enable` in `cgame-body.ts`).
    pub fn enable<H: QvmSyscallHost>(
        &mut self,
        module: &mut QvmModule<H>,
        active: bool,
    ) -> Result<(), String> {
        if !self.state.borrow().ranges.is_empty() {
            return Err("Cannot change body submissions during source rendering".to_string());
        }
        if !active {
            let bound = std::mem::take(&mut self.bound);
            for entry in bound {
                module.unbind_function(entry);
            }
            return Ok(());
        }
        if !self.bound.is_empty() {
            return Ok(());
        }
        if self.role != QvmRole::Cgame {
            return Err("Cgame source artifact changed".to_string());
        }
        let mut newly_bound: Vec<usize> = Vec::new();
        let mut failure: Option<String> = None;
        let mut mesh_entries: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for declaration in self.declarations.clone() {
            let instruction = self.image.instructions.get(declaration.entry);
            match instruction {
                Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
                _ => {
                    failure = Some("Cgame body entry changed".to_string());
                    break;
                }
            }
            let frame_bytes = self.image.instructions[declaration.entry].operand as usize;
            let qualified = match self.calls.get(&declaration.entry) {
                Some(calls) => calls.clone(),
                None => {
                    failure = Some("Cgame body declaration lost its qualified calls".to_string());
                    break;
                }
            };
            let hook = BodyHook {
                state: Rc::clone(&self.state),
                declaration: declaration.clone(),
                calls: qualified,
                frame_bytes,
                pending: Vec::new(),
            };
            if let Err(error) = module.bind_function_with_hook(declaration.entry, Box::new(hook)) {
                failure = Some(error);
                break;
            }
            newly_bound.push(declaration.entry);
            if let Some(mesh) = declaration.mesh.clone() {
                let mesh_entry = mesh.mesh_entry as usize;
                if !mesh_entries.contains(&mesh_entry) {
                    mesh_entries.insert(mesh_entry);
                    let mesh_hook = MeshHook {
                        state: Rc::clone(&self.state),
                        mesh: mesh.clone(),
                        pending: Vec::new(),
                    };
                    if let Err(error) =
                        module.bind_function_with_hook(mesh_entry, Box::new(mesh_hook))
                    {
                        failure = Some(error);
                        break;
                    }
                    newly_bound.push(mesh_entry);
                }
            }
        }
        if let Some(error) = failure {
            for entry in newly_bound {
                module.unbind_function(entry);
            }
            return Err(error);
        }
        self.bound = newly_bound;
        Ok(())
    }

    /// `close` (`enable(false)` in `cgame-body.ts`).
    pub fn close<H: QvmSyscallHost>(&mut self, module: &mut QvmModule<H>) -> Result<(), String> {
        self.enable(module, false)
    }

    /// `suppress` in `cgame-body.ts`: true when the host call must be
    /// suppressed (hidden body or captured mesh submission).
    pub fn suppress(&self, call: &BodyHostCall) -> Result<bool, String> {
        let state = self.state.borrow();
        if state.ranges.is_empty() {
            return Ok(false);
        }
        if !call.is_engine || call.role != QvmRole::Cgame || call.code != CG_R_ADDREFENTITYTOSCENE {
            return Ok(false);
        }
        let guest_bytes = call.guest_bytes;
        if guest_bytes.is_empty() {
            return Err("QVM memory span exceeds allocation or has an invalid length".to_string());
        }
        let start = span_start(guest_bytes, call.ptr_word, QVM_REF_ENTITY_BYTES)?;
        let mut found: Option<Rc<BodyRange>> = None;
        for candidate in state.ranges.iter().rev() {
            if start >= candidate.start && start + QVM_REF_ENTITY_BYTES <= candidate.end {
                found = Some(Rc::clone(candidate));
                break;
            }
        }
        let Some(range) = found else {
            return Ok(false);
        };
        if !range.hidden {
            if let Some(active) = state.meshes.last() {
                if Rc::ptr_eq(&active.range, &range) && active.pointer == call.ptr_word {
                    if let Some(capture) = &state.capture {
                        if capture.selected(range.entity) {
                            let slice = &guest_bytes[start..start + QVM_REF_ENTITY_BYTES];
                            let source = read_qvm_ref_entity(slice)?;
                            if source.kind == "model"
                                && capture.submit(
                                    range.entity,
                                    active.part,
                                    &source,
                                    source.custom_shader == active.shader,
                                )
                            {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        }
        Ok(range.hidden)
    }

    /// Explicit body entry without `QvmModule` (host-driven
    /// `enable` hooks, for hosts/tests that supply the caller stack).
    /// Returns whether a range was pushed.
    pub fn enter_body(
        &mut self,
        declaration_entry: usize,
        call_words: &[i32],
        call_memory: &[u8],
        caller_stack: usize,
    ) -> Result<bool, String> {
        let declaration = self
            .declarations
            .iter()
            .find(|declaration| declaration.entry == declaration_entry)
            .ok_or_else(|| "Cgame body declaration lost its qualified calls".to_string())?
            .clone();
        let calls = self
            .calls
            .get(&declaration_entry)
            .cloned()
            .unwrap_or_default();
        let frame_bytes = self
            .image
            .instructions
            .get(declaration_entry)
            .map(|instruction| instruction.operand as usize)
            .unwrap_or(0);
        Self::enter_range(
            &self.state,
            &declaration,
            &calls,
            frame_bytes,
            call_words,
            call_memory,
            caller_stack,
        )
    }

    /// Exit the innermost body range (`finally` pop in `cgame-body.ts`).
    pub fn exit_body(&mut self) -> Result<(), String> {
        Self::exit_range(&self.state)
    }

    pub fn enter_mesh(
        &mut self,
        mesh_entry: usize,
        caller_instruction: Option<usize>,
        call_words: &[i32],
        call_memory: &[u8],
    ) -> Result<bool, String> {
        let mesh = self
            .declarations
            .iter()
            .filter_map(|declaration| declaration.mesh.clone())
            .find(|mesh| mesh.mesh_entry as usize == mesh_entry)
            .ok_or_else(|| "Cgame body declaration lost its qualified calls".to_string())?;
        Self::enter_mesh_scope(
            &self.state,
            &mesh,
            caller_instruction,
            call_words,
            call_memory,
        )
    }

    pub fn exit_mesh(&mut self) -> Result<(), String> {
        Self::exit_mesh_scope(&self.state)
    }

    fn enter_range(
        state: &Rc<RefCell<BodyState>>,
        declaration: &QvmBodySubmission,
        calls: &BTreeMap<usize, QvmBodyPart>,
        frame_bytes: usize,
        call_words: &[i32],
        call_memory: &[u8],
        caller_stack: usize,
    ) -> Result<bool, String> {
        if let (Some(when_argument), Some(when_equals)) =
            (declaration.when_argument, declaration.when_equals)
        {
            let word = call_words
                .get(when_argument)
                .copied()
                .ok_or_else(|| "QVM argument index outside source call".to_string())?;
            if word != when_equals {
                return Ok(false);
            }
        }
        let actor_word = call_words
            .get(declaration.actor_argument)
            .copied()
            .ok_or_else(|| "QVM argument index outside source call".to_string())?;
        let entity = read_entity_number(call_memory, actor_word, declaration.entity_number_offset)?;
        let hidden = (state.borrow().hidden)(entity);
        let selected = state
            .borrow()
            .capture
            .as_ref()
            .is_some_and(|capture| capture.selected(entity));
        if !hidden && !selected {
            return Ok(false);
        }
        if selected && declaration.mesh.is_none() && !hidden {
            return Ok(false);
        }
        let (start, end) = match declaration.reference_argument {
            None => (caller_stack.saturating_sub(frame_bytes), caller_stack),
            Some(reference_index) => {
                let reference_word = call_words
                    .get(reference_index)
                    .copied()
                    .ok_or_else(|| "QVM argument index outside source call".to_string())?;
                let start = span_start(call_memory, reference_word, QVM_REF_ENTITY_BYTES)?;
                (start, start + QVM_REF_ENTITY_BYTES)
            }
        };
        let state_word = (actor_word as i64) + (declaration.entity_number_offset as i64);
        let range = Rc::new(BodyRange {
            start,
            end,
            entity,
            state: state_word,
            hidden,
            declaration: declaration.clone(),
            calls: calls.clone(),
        });
        state.borrow_mut().ranges.push(Rc::clone(&range));
        Ok(true)
    }

    fn exit_range(state: &Rc<RefCell<BodyState>>) -> Result<(), String> {
        let mut borrowed = state.borrow_mut();
        if borrowed.ranges.pop().is_none() {
            return Err("Cgame body submission scopes unwound out of order".to_string());
        }
        Ok(())
    }

    fn enter_mesh_scope(
        state: &Rc<RefCell<BodyState>>,
        mesh: &QvmBodyDeclaration,
        caller_instruction: Option<usize>,
        call_words: &[i32],
        call_memory: &[u8],
    ) -> Result<bool, String> {
        let range = state.borrow().ranges.last().cloned();
        let Some(range) = range else {
            return Ok(false);
        };
        let Some(caller) = caller_instruction else {
            return Ok(false);
        };
        let Some(part) = range.calls.get(&caller).copied() else {
            return Ok(false);
        };
        let declaration_mesh_entry = range
            .declaration
            .mesh
            .as_ref()
            .map(|declaration_mesh| declaration_mesh.mesh_entry);
        if declaration_mesh_entry != Some(mesh.mesh_entry) {
            return Ok(false);
        }
        let state_word = call_words
            .get(mesh.mesh_state_argument as usize)
            .copied()
            .ok_or_else(|| "QVM argument index outside source call".to_string())?;
        if (state_word as i64) != range.state {
            return Ok(false);
        }
        let pointer = call_words
            .get(mesh.mesh_entity_argument as usize)
            .copied()
            .ok_or_else(|| "QVM argument index outside source call".to_string())?;
        let shader_word = pointer.wrapping_add(mesh.shader_offset as i32);
        let shader = read_word_at(call_memory, shader_word)?;
        let scope = Rc::new(MeshScope {
            range: Rc::clone(&range),
            pointer,
            part,
            shader,
        });
        state.borrow_mut().meshes.push(scope);
        Ok(true)
    }

    fn exit_mesh_scope(state: &Rc<RefCell<BodyState>>) -> Result<(), String> {
        let mut borrowed = state.borrow_mut();
        if borrowed.meshes.pop().is_none() {
            return Err("Cgame body mesh scopes unwound out of order".to_string());
        }
        Ok(())
    }
}

struct BodyHook {
    state: Rc<RefCell<BodyState>>,
    declaration: QvmBodySubmission,
    calls: BTreeMap<usize, QvmBodyPart>,
    frame_bytes: usize,
    pending: Vec<Rc<BodyRange>>,
}

impl QvmFunctionHook for BodyHook {
    fn on_entry(&mut self, call: &mut QvmFunctionCall) -> Result<(), String> {
        // Rust hook surface carries no caller stack pointer; approximate
        // the caller stack as the allocation length so `locals` ranges
        // resolve to the innermost live body.
        let caller_stack = call.memory.len();
        // When/alias checks first, without pushing a range.
        if let (Some(when_argument), Some(when_equals)) =
            (self.declaration.when_argument, self.declaration.when_equals)
        {
            if call.word(when_argument)? != when_equals {
                return Ok(());
            }
        }
        let actor_word = call.word(self.declaration.actor_argument)?;
        let entity = read_entity_number(
            &call.memory,
            actor_word,
            self.declaration.entity_number_offset,
        )?;
        let hidden = (self.state.borrow().hidden)(entity);
        let selected = self
            .state
            .borrow()
            .capture
            .as_ref()
            .is_some_and(|capture| capture.selected(entity));
        if !hidden && !selected {
            return Ok(());
        }
        if selected && self.declaration.mesh.is_none() && !hidden {
            return Ok(());
        }
        let (start, end) = match self.declaration.reference_argument {
            None => (caller_stack.saturating_sub(self.frame_bytes), caller_stack),
            Some(reference_index) => {
                let reference_word = call.word(reference_index)?;
                let start = span_start(&call.memory, reference_word, QVM_REF_ENTITY_BYTES)?;
                (start, start + QVM_REF_ENTITY_BYTES)
            }
        };
        let state_word = (actor_word as i64) + (self.declaration.entity_number_offset as i64);
        let range = Rc::new(BodyRange {
            start,
            end,
            entity,
            state: state_word,
            hidden,
            declaration: self.declaration.clone(),
            calls: self.calls.clone(),
        });
        self.state.borrow_mut().ranges.push(Rc::clone(&range));
        self.pending.push(range);
        Ok(())
    }

    fn on_exit(&mut self, _call: &QvmFunctionCall, result: i32) -> i32 {
        let Some(expected) = self.pending.pop() else {
            return result;
        };
        let popped = self.state.borrow_mut().ranges.pop();
        match popped {
            Some(actual) if Rc::ptr_eq(&actual, &expected) => {}
            _ => {
                // TS throws past this point; the sync hook has no
                // `Result` leg, so unwind is a host-contract fault.
                panic!("Cgame body submission scopes unwound out of order");
            }
        }
        result
    }
}

struct MeshHook {
    state: Rc<RefCell<BodyState>>,
    mesh: QvmBodyDeclaration,
    pending: Vec<Rc<MeshScope>>,
}

impl QvmFunctionHook for MeshHook {
    fn on_entry(&mut self, call: &mut QvmFunctionCall) -> Result<(), String> {
        let range = self.state.borrow().ranges.last().cloned();
        let Some(range) = range else {
            return Ok(());
        };
        let Some(caller) = call.caller_instruction else {
            return Ok(());
        };
        let Some(part) = range.calls.get(&caller).copied() else {
            return Ok(());
        };
        let declaration_mesh_entry = range.declaration.mesh.as_ref().map(|mesh| mesh.mesh_entry);
        if declaration_mesh_entry != Some(self.mesh.mesh_entry) {
            return Ok(());
        }
        let state_word = call.word(self.mesh.mesh_state_argument as usize)?;
        if (state_word as i64) != range.state {
            return Ok(());
        }
        let pointer = call.word(self.mesh.mesh_entity_argument as usize)?;
        let shader_word = pointer.wrapping_add(self.mesh.shader_offset as i32);
        let shader = read_word_at(&call.memory, shader_word)?;
        let scope = Rc::new(MeshScope {
            range: Rc::clone(&range),
            pointer,
            part,
            shader,
        });
        self.state.borrow_mut().meshes.push(Rc::clone(&scope));
        self.pending.push(scope);
        Ok(())
    }

    fn on_exit(&mut self, _call: &QvmFunctionCall, result: i32) -> i32 {
        let Some(expected) = self.pending.pop() else {
            return result;
        };
        let popped = self.state.borrow_mut().meshes.pop();
        match popped {
            Some(actual) if Rc::ptr_eq(&actual, &expected) => {}
            _ => {
                panic!("Cgame body mesh scopes unwound out of order");
            }
        }
        result
    }
}

// -----------------------------------------------------------------
// Scene body legs of `mod-presentation.ts`: `QvmBodyMesh` /
// `QvmBodyPresentation`, `bindBody` (player / mesh / eventCheck)
// and the `CG_R_ADDREFENTITYTOSCENE` leg of `sceneSyscall`.
// -----------------------------------------------------------------

/// One mesh submission through the scene body scope
/// (`QvmBodyMesh` in `src/compat/qvm/mod-presentation.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmBodyMesh {
    pub part: QvmBodyPart,
    pub base: bool,
    pub passes: Vec<QvmRefEntity>,
}

/// One posed body for a scene actor
/// (`QvmBodyPresentation` in `mod-presentation.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmBodyPresentation {
    pub actor: u64,
    pub parts: Vec<QvmBodyMesh>,
}

/// Scene body declaration: the qualified body
/// (`QvmScenePresentation.body`) plus the restore-only event
/// cursor check (`eventCheck`, `eventEntityType`, and the centity
/// record offsets the hook reads and writes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmSceneBodyDeclaration {
    pub body: QvmBodyDeclaration,
    pub event_check_entry: usize,
    pub event_check_argument: i64,
    pub centity_state: usize,
    pub previous_event: usize,
    pub event_entity_type: i32,
}

/// `validateQvmModPresentation` scene-body checks: qualified
/// player/mesh calls plus the event-check entry and argument.
pub fn validate_scene_body(
    image: &QvmImage,
    declaration: &QvmSceneBodyDeclaration,
) -> Result<BTreeMap<usize, QvmBodyPart>, String> {
    match image.instructions.get(declaration.event_check_entry) {
        Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
        _ => {
            return Err("Source mesh scope has no original function entry".to_string());
        }
    }
    if declaration.event_check_argument < 0
        || (declaration.event_check_argument as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS
    {
        return Err("Source mesh scope has an invalid argument".to_string());
    }
    qualify_qvm_body_calls(image, &declaration.body)
}

/// Restore seeding of one centity cursor
/// (`eventCheck` in `mod-presentation.ts`): event-sourced entity
/// states reseed to `1`, otherwise the snapshot's event survives.
/// Offsets `4`/`180` are the `entityState_t` `eType`/`event`
/// words (`qvm_entity_record.rs`).
pub fn scene_event_previous(entity_state: &[u8], event_entity_type: i32) -> Result<i32, String> {
    let e_type = read_i32_at(entity_state, 4)?;
    let event = read_i32_at(entity_state, 180)?;
    Ok(if e_type > event_entity_type { 1 } else { event })
}

struct ScenePlayerScope {
    actor: u64,
    state: i32,
    parts: RefCell<Vec<Rc<RefCell<QvmBodyMesh>>>>,
    pending: RefCell<BTreeMap<usize, Rc<RefCell<QvmBodyMesh>>>>,
}

struct SceneMeshScope {
    player: Rc<ScenePlayerScope>,
    pointer: i32,
    shader: i32,
    output: Rc<RefCell<QvmBodyMesh>>,
}

struct SceneBodyState {
    players: Vec<Option<Rc<ScenePlayerScope>>>,
    meshes: Vec<Option<Rc<SceneMeshScope>>>,
    actors: BTreeMap<i32, (u64, bool)>,
    frame: Vec<QvmBodyPresentation>,
    restoring: bool,
    actor_of: Rc<dyn Fn(i32) -> Option<u64>>,
    is_live: Rc<dyn Fn(u64) -> bool>,
    event_writes: Vec<(i32, i32)>,
}

fn scene_word(words: &[i32], argument: i64) -> Result<i32, String> {
    if argument < 0 || (argument as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err("Source mesh scope has an invalid argument".to_string());
    }
    words
        .get(argument as usize)
        .copied()
        .ok_or_else(|| "QVM argument index outside source call".to_string())
}

/// `bindBody` player hook (`mod-presentation.ts`): resolve the
/// centity slot, gate on the scene actor row / live callbacks,
/// and pre-allocate one empty mesh per qualified call. Returns
/// whether a row matched (blocks always stack so scopes pair).
fn enter_scene_player(
    state: &Rc<RefCell<SceneBodyState>>,
    declaration: &QvmSceneBodyDeclaration,
    calls: &BTreeMap<usize, QvmBodyPart>,
    call_words: &[i32],
    call_memory: &[u8],
) -> Result<bool, String> {
    let body = &declaration.body;
    let centity = scene_word(call_words, body.player_argument)?;
    let pointer = centity.wrapping_add(declaration.centity_state as i32);
    let number = read_word_at(call_memory, pointer)?;
    let row = state.borrow().actors.get(&number).copied();
    let matched = row.is_some_and(|(actor, owned)| {
        !owned
            && (state.borrow().actor_of)(number) == Some(actor)
            && (state.borrow().is_live)(actor)
    });
    let pending: BTreeMap<usize, Rc<RefCell<QvmBodyMesh>>> = calls
        .iter()
        .map(|(site, part)| {
            (
                *site,
                Rc::new(RefCell::new(QvmBodyMesh {
                    part: *part,
                    base: false,
                    passes: Vec::new(),
                })),
            )
        })
        .collect();
    let parts: Vec<Rc<RefCell<QvmBodyMesh>>> = pending.values().cloned().collect();
    let scope = matched.then(|| {
        Rc::new(ScenePlayerScope {
            actor: row.map(|(actor, _)| actor).unwrap_or(0),
            state: pointer,
            parts: RefCell::new(parts),
            pending: RefCell::new(pending),
        })
    });
    let active = scope.is_some();
    state.borrow_mut().players.push(scope);
    Ok(active)
}

/// `bindBody` player exit: publish the frame entry when the
/// actor stayed live in the meantime.
fn exit_scene_player(state: &Rc<RefCell<SceneBodyState>>) -> Result<(), String> {
    let mut borrowed = state.borrow_mut();
    let scope = borrowed
        .players
        .pop()
        .ok_or_else(|| "Cgame body submission scopes unwound out of order".to_string())?;
    if let Some(scope) = scope {
        if (borrowed.is_live)(scope.actor) {
            let parts = scope
                .parts
                .borrow()
                .iter()
                .map(|mesh| mesh.borrow().clone())
                .collect();
            borrowed.frame.push(QvmBodyPresentation {
                actor: scope.actor,
                parts,
            });
        }
    }
    Ok(())
}

/// `bindBody` mesh hook: the first visit to a call site adopts
/// its pre-allocated mesh; repeats append a fresh one.
fn enter_scene_mesh(
    state: &Rc<RefCell<SceneBodyState>>,
    declaration: &QvmSceneBodyDeclaration,
    calls: &BTreeMap<usize, QvmBodyPart>,
    caller_instruction: Option<usize>,
    call_words: &[i32],
    call_memory: &[u8],
) -> Result<bool, String> {
    let body = &declaration.body;
    let pointer = scene_word(call_words, body.mesh_entity_argument)?;
    let state_word = scene_word(call_words, body.mesh_state_argument)?;
    let player = state.borrow().players.last().cloned().flatten();
    let part = caller_instruction.and_then(|caller| calls.get(&caller).copied());
    let mut output: Option<Rc<RefCell<QvmBodyMesh>>> = None;
    if let (Some(player), Some(part), Some(caller)) = (player.clone(), part, caller_instruction) {
        if state_word == player.state {
            // First visit adopts the pre-allocated mesh; a repeat
            // visit appends a fresh one (`pending.delete` / push
            // in TS).
            if let Some(adopted) = player.pending.borrow_mut().remove(&caller) {
                output = Some(adopted);
            } else {
                let fresh = Rc::new(RefCell::new(QvmBodyMesh {
                    part,
                    base: false,
                    passes: Vec::new(),
                }));
                player.parts.borrow_mut().push(Rc::clone(&fresh));
                output = Some(fresh);
            }
        }
    }
    let scope = match (player, output) {
        (Some(player), Some(output)) => {
            let shader =
                read_word_at(call_memory, pointer.wrapping_add(body.shader_offset as i32))?;
            Some(Rc::new(SceneMeshScope {
                player,
                pointer,
                shader,
                output,
            }))
        }
        _ => None,
    };
    let active = scope.is_some();
    state.borrow_mut().meshes.push(scope);
    Ok(active)
}

fn exit_scene_mesh(state: &Rc<RefCell<SceneBodyState>>) -> Result<(), String> {
    if state.borrow_mut().meshes.pop().is_none() {
        return Err("Cgame body mesh scopes unwound out of order".to_string());
    }
    Ok(())
}

/// Live scene body aggregation (`bindBody` + the
/// `CG_R_ADDREFENTITYTOSCENE` leg of `sceneSyscall` in
/// `mod-presentation.ts`).
pub struct QvmSceneBodySubmissions {
    image: QvmImage,
    declaration: QvmSceneBodyDeclaration,
    calls: BTreeMap<usize, QvmBodyPart>,
    state: Rc<RefCell<SceneBodyState>>,
    bound: Vec<usize>,
}

impl QvmSceneBodySubmissions {
    /// `validateQvmBodyCalls`-style constructor validation with
    /// the scene actor/live seams of `QvmModPresentationOptions`.
    pub fn new_rc(
        image: &QvmImage,
        role: QvmRole,
        declaration: QvmSceneBodyDeclaration,
        actor_of: Rc<dyn Fn(i32) -> Option<u64>>,
        is_live: Rc<dyn Fn(u64) -> bool>,
    ) -> Result<Self, String> {
        Self::new(image, role, declaration, actor_of, is_live)
    }

    pub fn new(
        image: &QvmImage,
        role: QvmRole,
        declaration: QvmSceneBodyDeclaration,
        actor_of: Rc<dyn Fn(i32) -> Option<u64>>,
        is_live: Rc<dyn Fn(u64) -> bool>,
    ) -> Result<Self, String> {
        if role != QvmRole::Cgame {
            return Err("Body submissions require authored cgame bytecode".to_string());
        }
        let calls = validate_scene_body(image, &declaration)?;
        Ok(Self {
            image: image.clone(),
            declaration,
            calls,
            state: Rc::new(RefCell::new(SceneBodyState {
                players: Vec::new(),
                meshes: Vec::new(),
                actors: BTreeMap::new(),
                frame: Vec::new(),
                restoring: false,
                actor_of,
                is_live,
                event_writes: Vec::new(),
            })),
            bound: Vec::new(),
        })
    }

    /// Scene actors (`sceneActors` in `mod-presentation.ts`):
    /// slot -> (actor, owned).
    pub fn set_scene_actors(&mut self, actors: &[(i32, u64, bool)]) {
        let mut rows = BTreeMap::new();
        for (slot, actor, owned) in actors {
            rows.insert(*slot, (*actor, *owned));
        }
        self.state.borrow_mut().actors = rows;
    }

    /// Frame start (`advance` resets `bodyFrame`).
    pub fn begin_frame(&mut self) {
        self.state.borrow_mut().frame.clear();
    }

    /// `bodies` getter: the current frame's posed bodies.
    pub fn bodies(&self) -> Vec<QvmBodyPresentation> {
        self.state.borrow().frame.clone()
    }

    pub fn set_restoring(&mut self, restoring: bool) {
        self.state.borrow_mut().restoring = restoring;
    }

    /// Pending `previousEvent` writes queued by the event-check
    /// hook, as (centity address word, value); the host applies
    /// them to module memory (the hook body sees a snapshot).
    pub fn drain_event_writes(&mut self) -> Vec<(i32, i32)> {
        std::mem::take(&mut self.state.borrow_mut().event_writes)
    }

    /// `enable` in `cgame-body.ts` (`bindBody` in
    /// `mod-presentation.ts`): bind player / mesh / event-check.
    pub fn enable<H: QvmSyscallHost>(
        &mut self,
        module: &mut QvmModule<H>,
        active: bool,
    ) -> Result<(), String> {
        if !self.state.borrow().players.is_empty() {
            return Err("Cannot change body submissions during source rendering".to_string());
        }
        if !active {
            let bound = std::mem::take(&mut self.bound);
            for entry in bound {
                module.unbind_function(entry);
            }
            return Ok(());
        }
        if !self.bound.is_empty() {
            return Ok(());
        }
        let body = &self.declaration.body;
        let entries = [
            body.player_entry,
            body.mesh_entry as usize,
            self.declaration.event_check_entry,
        ];
        for entry in entries {
            match self.image.instructions.get(entry) {
                Some(instruction) if instruction.opcode == QvmOpcode::Enter as u8 => {}
                _ => return Err("Cgame body entry changed".to_string()),
            }
        }
        let mut newly_bound: Vec<usize> = Vec::new();
        let mut failure: Option<String> = None;
        for (index, entry) in entries.iter().enumerate() {
            let result = match index {
                0 => module.bind_function_with_hook(
                    *entry,
                    Box::new(ScenePlayerHook {
                        state: Rc::clone(&self.state),
                        declaration: self.declaration.clone(),
                        calls: self.calls.clone(),
                    }),
                ),
                1 => module.bind_function_with_hook(
                    *entry,
                    Box::new(SceneMeshHook {
                        state: Rc::clone(&self.state),
                        declaration: self.declaration.clone(),
                        calls: self.calls.clone(),
                    }),
                ),
                _ => module.bind_function_with_hook(
                    *entry,
                    Box::new(SceneEventCheckHook {
                        state: Rc::clone(&self.state),
                        declaration: self.declaration.clone(),
                    }),
                ),
            };
            if let Err(error) = result {
                failure = Some(error);
                break;
            }
            newly_bound.push(*entry);
        }
        if let Some(error) = failure {
            for entry in newly_bound {
                module.unbind_function(entry);
            }
            return Err(error);
        }
        self.bound = newly_bound;
        Ok(())
    }

    /// `close` (`enable(false)`).
    pub fn close<H: QvmSyscallHost>(&mut self, module: &mut QvmModule<H>) -> Result<(), String> {
        self.enable(module, false)
    }

    /// Host-driven player entry (session-layer seam, mirroring
    /// `enter_body`).
    pub fn enter_scene_player_host(
        &mut self,
        call_words: &[i32],
        call_memory: &[u8],
    ) -> Result<bool, String> {
        enter_scene_player(
            &self.state,
            &self.declaration,
            &self.calls,
            call_words,
            call_memory,
        )
    }

    pub fn exit_scene_player_host(&mut self) -> Result<(), String> {
        exit_scene_player(&self.state)
    }

    pub fn enter_scene_mesh_host(
        &mut self,
        caller_instruction: Option<usize>,
        call_words: &[i32],
        call_memory: &[u8],
    ) -> Result<bool, String> {
        enter_scene_mesh(
            &self.state,
            &self.declaration,
            &self.calls,
            caller_instruction,
            call_words,
            call_memory,
        )
    }

    pub fn exit_scene_mesh_host(&mut self) -> Result<(), String> {
        exit_scene_mesh(&self.state)
    }

    /// `sceneSyscall` in `mod-presentation.ts` (body leg only):
    /// `true` when the refEntity was captured as the base pass or
    /// appended to extra passes and the host call is suppressed.
    pub fn scene_syscall(&self, call: &BodyHostCall) -> Result<bool, String> {
        if !call.is_engine || call.role != QvmRole::Cgame || call.code != CG_R_ADDREFENTITYTOSCENE {
            return Ok(false);
        }
        let (mesh, player) = {
            let borrowed = self.state.borrow();
            (
                borrowed.meshes.last().cloned().flatten(),
                borrowed.players.last().cloned().flatten(),
            )
        };
        let (Some(mesh), Some(player)) = (mesh, player) else {
            return Ok(false);
        };
        if !Rc::ptr_eq(&mesh.player, &player) {
            return Ok(false);
        }
        if !(self.state.borrow().is_live)(mesh.player.actor) {
            return Ok(false);
        }
        if call.ptr_word != mesh.pointer {
            return Ok(false);
        }
        let start = span_start(call.guest_bytes, mesh.pointer, QVM_REF_ENTITY_BYTES)?;
        let number = read_word_at(call.guest_bytes, mesh.player.state)?;
        if (self.state.borrow().actor_of)(number) != Some(mesh.player.actor) {
            return Ok(false);
        }
        let source = read_qvm_ref_entity(&call.guest_bytes[start..start + QVM_REF_ENTITY_BYTES])?;
        if source.kind != "model" {
            return Ok(false);
        }
        if source.custom_shader == mesh.shader {
            mesh.output.borrow_mut().base = true;
        } else {
            mesh.output.borrow_mut().passes.push(source);
        }
        Ok(true)
    }
}

struct ScenePlayerHook {
    state: Rc<RefCell<SceneBodyState>>,
    declaration: QvmSceneBodyDeclaration,
    calls: BTreeMap<usize, QvmBodyPart>,
}

impl QvmFunctionHook for ScenePlayerHook {
    fn on_entry(&mut self, call: &mut QvmFunctionCall) -> Result<(), String> {
        enter_scene_player(
            &self.state,
            &self.declaration,
            &self.calls,
            &call.words,
            &call.memory,
        )?;
        Ok(())
    }

    fn on_exit(&mut self, _call: &QvmFunctionCall, result: i32) -> i32 {
        if exit_scene_player(&self.state).is_err() {
            panic!("Cgame body submission scopes unwound out of order");
        }
        result
    }
}

struct SceneMeshHook {
    state: Rc<RefCell<SceneBodyState>>,
    declaration: QvmSceneBodyDeclaration,
    calls: BTreeMap<usize, QvmBodyPart>,
}

impl QvmFunctionHook for SceneMeshHook {
    fn on_entry(&mut self, call: &mut QvmFunctionCall) -> Result<(), String> {
        enter_scene_mesh(
            &self.state,
            &self.declaration,
            &self.calls,
            call.caller_instruction,
            &call.words,
            &call.memory,
        )?;
        Ok(())
    }

    fn on_exit(&mut self, _call: &QvmFunctionCall, result: i32) -> i32 {
        if exit_scene_mesh(&self.state).is_err() {
            panic!("Cgame body mesh scopes unwound out of order");
        }
        result
    }
}

struct SceneEventCheckHook {
    state: Rc<RefCell<SceneBodyState>>,
    declaration: QvmSceneBodyDeclaration,
}

impl QvmFunctionHook for SceneEventCheckHook {
    fn on_entry(&mut self, call: &mut QvmFunctionCall) -> Result<(), String> {
        if !self.state.borrow().restoring {
            return Ok(());
        }
        let pointer = scene_word(&call.words, self.declaration.event_check_argument)?;
        let state_word = pointer.wrapping_add(self.declaration.centity_state as i32);
        let start = span_start(&call.memory, state_word, 208)?;
        let previous = scene_event_previous(
            &call.memory[start..start + 208],
            self.declaration.event_entity_type,
        )?;
        self.state.borrow_mut().event_writes.push((
            pointer.wrapping_add(self.declaration.previous_event as i32),
            previous,
        ));
        Ok(())
    }
}
