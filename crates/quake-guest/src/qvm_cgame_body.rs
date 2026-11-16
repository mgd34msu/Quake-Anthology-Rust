// SPDX-License-Identifier: GPL-2.0-or-later
//! Cgame body submission bindings.
//! Port of `src/compat/qvm/cgame-body.ts` (`QvmBodySubmissions`):
//! constructor validation, `enable`/`close` function-binding hooks
//! (body + mesh scopes over `QvmModule::bind_function`), and
//! `suppress` for `CG_R_ADDREFENTITYTOSCENE`. The sync hook
//! surface carries no caller stack pointer, so `locals` ranges span
//! the allocation and resolve to the innermost live body.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::qvm_body_scope::{qualify_qvm_body_calls, QvmBodyDeclaration, QvmBodyPart};
use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_import::QvmRole;
use crate::qvm_module::{QvmFunctionCall, QvmFunctionHook, QvmModule};
use crate::qvm_syscall_host::QvmSyscallHost;
use crate::qvm_render_record::{QVM_REF_ENTITY_BYTES, QvmRefEntity, read_qvm_ref_entity};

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
                return Err("Cgame body declaration requires a unique source function entry".to_string());
            }
        }
        if !seen.insert(declaration.entry) {
            return Err("Cgame body declaration requires a unique source function entry".to_string());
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
    declarations.iter().any(|declaration| declaration.mesh.is_some())
}

/// Mesh capture seam (`QvmBodyCapture` in `cgame-body.ts`).
pub trait QvmBodyCapture {
    fn selected(&self, entity: i32) -> bool;
    fn submit(
        &self,
        entity: i32,
        part: QvmBodyPart,
        source: &QvmRefEntity,
        base: bool,
    ) -> bool;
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
    if start.checked_add(length).is_none_or(|end| end > bytes.len()) {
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
        Self::new_rc(image, role, declarations, Rc::from(hidden), capture.map(Rc::from))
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
                    if let Err(error) = module.bind_function_with_hook(mesh_entry, Box::new(mesh_hook)) {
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
        Self::enter_mesh_scope(&self.state, &mesh, caller_instruction, call_words, call_memory)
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
        if let (Some(when_argument), Some(when_equals)) = (declaration.when_argument, declaration.when_equals)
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
        let entity = read_entity_number(&call.memory, actor_word, self.declaration.entity_number_offset)?;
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
        let declaration_mesh_entry = range
            .declaration
            .mesh
            .as_ref()
            .map(|mesh| mesh.mesh_entry);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn instruction(opcode: QvmOpcode, operand: i32) -> crate::qvm_image::QvmInstruction {
        crate::qvm_image::QvmInstruction {
            byte_offset: 0,
            opcode: opcode as u8,
            operand_width: 4,
            operand,
        }
    }

    fn fixture() -> QvmImage {
        QvmImage {
            instructions: vec![
                instruction(QvmOpcode::Enter, 8),
                instruction(QvmOpcode::Enter, 8),
                instruction(QvmOpcode::Const, 3),
                instruction(QvmOpcode::Call, 0),
                instruction(QvmOpcode::Enter, 8),
            ],
            code_offset: 0,
            code_length: 0,
            initialized_data: Vec::new(),
            data_length: 0,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: 1,
            data_mask: 0,
        }
    }

    fn submission(entry: usize) -> QvmBodySubmission {
        QvmBodySubmission {
            entry,
            actor_argument: 0,
            entity_number_offset: 4,
            reference_argument: None,
            when_argument: None,
            when_equals: None,
            mesh: None,
        }
    }

    #[test]
    fn validates_declarations() {
        let image = fixture();
        let declarations = vec![submission(0), submission(1)];
        assert!(validate_body_submissions(&image, &declarations).is_ok());
        assert!(!captures_player_meshes(&declarations));
        // Entry that is not an OP_ENTER.
        assert!(validate_body_submissions(&image, &[submission(2)]).is_err());
        // Frame smaller than 8 bytes.
        let mut small = fixture();
        small.instructions[0] = instruction(QvmOpcode::Enter, 4);
        assert!(validate_body_submissions(&small, &[submission(0)]).is_err());
        // Duplicate entry.
        let duplicates = vec![submission(0), submission(0)];
        assert!(validate_body_submissions(&image, &duplicates).is_err());
        // Argument outside ABI.
        let mut bad = submission(0);
        bad.actor_argument = QVM_MAX_PRIVATE_ARGUMENT_WORDS;
        assert!(validate_body_submissions(&image, &[bad]).is_err());
        // Unaligned entity number offset.
        let mut bad = submission(0);
        bad.entity_number_offset = 2;
        assert!(validate_body_submissions(&image, &[bad]).is_err());
    }
}
