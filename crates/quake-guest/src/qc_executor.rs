// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC executor checkpoint capture/restore and the raw entity table.
//! Port of `src/compat/qc/executor.ts`: `captureQcCheckpoint`,
//! `preflightQcCheckpoint`, `restoreQcCheckpoint`, and
//! `createQcRawEntityTable`.
//!
//! Divergences forced by the in-crate types: `ModuleIdentity` is a
//! single string (TS compares four fields), checkpoint `kind` is the
//! `QuakeC` enum variant (no string check), the entity view carries
//! an owned byte copy (TS `DataView` aliases the live store), and the
//! host format validation mirrors `separator` exactly (identity
//! string, so the check is the colon placement).

use quake_contracts::execution::{
    GuestAddress, GuestLayout, GuestPrivateState, QuakeCApiIdentity, QuakeCCheckpoint,
    SavedGuestCallbackBinding,
};
use quake_contracts::identity::ActorId;
use quake_contracts::numeric::RandomState;

use crate::qc_machine::{QcFault, QcMachine, QcMachineSnapshot};
use std::rc::Rc;

/// `QcHostSavedState` in `executor.ts`.
#[derive(Clone, Debug)]
pub struct QcHostSavedState {
    pub state: GuestPrivateState,
    pub random: Vec<RandomState>,
    pub callbacks: Vec<SavedGuestCallbackBinding>,
}

/// `QcExecutorHost` in `executor.ts`.
pub trait QcExecutorHost {
    fn checkpoint(&mut self) -> QcHostSavedState;
    fn restore(&mut self, saved: QcHostSavedState) -> Result<(), QcFault>;
}

fn api_to_contract(api: &crate::qc_profile::QuakeCApiIdentity) -> QuakeCApiIdentity {
    if api.kind == "q1-quakeworld" {
        QuakeCApiIdentity::Q1Quakeworld {
            program_version: api.program_version,
            system_crc: api.system_crc,
        }
    } else {
        QuakeCApiIdentity::Q1Netquake {
            program_version: api.program_version,
            system_crc: api.system_crc,
        }
    }
}

fn api_matches(
    checkpoint: &QuakeCApiIdentity,
    expected: &crate::qc_profile::QuakeCApiIdentity,
) -> bool {
    checkpoint.kind() == expected.kind
        && match checkpoint {
            QuakeCApiIdentity::Q1Netquake {
                program_version,
                system_crc,
            }
            | QuakeCApiIdentity::Q1Quakeworld {
                program_version,
                system_crc,
            } => {
                *program_version == expected.program_version
                    && *system_crc == expected.system_crc
            }
        }
}

/// `captureQcCheckpoint` in `executor.ts`.
#[allow(clippy::too_many_arguments)]
pub fn capture_qc_checkpoint(
    machine: &QcMachine,
    module: &str,
    host: &mut dyn QcExecutorHost,
    api: &crate::qc_profile::QuakeCApiIdentity,
    entity_stride_bytes: usize,
    variables_offset_bytes: usize,
) -> Result<QuakeCCheckpoint, QcFault> {
    let snapshot = machine.snapshot()?;
    let host_state = host.checkpoint();
    if host_state.state.module != module {
        return Err(machine.fail("host checkpoint belongs to another module"));
    }
    let format = host_state.state.format.as_bytes();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0x3148_4351u32.to_le_bytes());
    bytes.extend_from_slice(&(snapshot.trace_enabled as u32).to_le_bytes());
    bytes.extend_from_slice(&(snapshot.profiling.len() as u32).to_le_bytes());
    for count in &snapshot.profiling {
        bytes.extend_from_slice(&count.to_le_bytes());
    }
    bytes.extend_from_slice(&(format.len() as u32).to_le_bytes());
    bytes.extend_from_slice(format);
    bytes.extend_from_slice(&(host_state.state.bytes.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&host_state.state.bytes);
    bytes.extend_from_slice(&(variables_offset_bytes as u32).to_le_bytes());
    Ok(QuakeCCheckpoint {
        base: quake_contracts::execution::CheckpointBase {
            module: module.to_string(),
            random: host_state.random,
            callbacks: host_state.callbacks,
        },
        api: api_to_contract(api),
        globals: snapshot.globals,
        entities: snapshot.entities,
        entity_stride_bytes,
        entity_count: snapshot.entity_count,
        strings: snapshot.strings,
        statement: snapshot.statement,
        function_index: snapshot.function_index,
        argument_count: snapshot.argument_count,
        call_stack: Vec::new(),
        locals: Vec::new(),
        host_state: GuestPrivateState {
            module: module.to_string(),
            format: "quakec:host-v1".to_string(),
            bytes,
        },
    })
}

/// `preflightQcCheckpoint` in `executor.ts`.
#[derive(Debug)]
pub struct QcPreflight {
    pub snapshot: QcMachineSnapshot,
    pub state: GuestPrivateState,
}

fn reader_u32(bytes: &[u8], cursor: &mut usize) -> Option<u32> {
    if bytes.len() - *cursor < 4 {
        return None;
    }
    let value = u32::from_le_bytes([
        bytes[*cursor],
        bytes[*cursor + 1],
        bytes[*cursor + 2],
        bytes[*cursor + 3],
    ]);
    *cursor += 4;
    Some(value)
}

fn reader_bytes(bytes: &[u8], cursor: &mut usize, length: u32) -> Option<Vec<u8>> {
    let length = length as usize;
    if bytes.len() - *cursor < length {
        return None;
    }
    let value = bytes[*cursor..*cursor + length].to_vec();
    *cursor += length;
    Some(value)
}

#[allow(clippy::too_many_arguments)]
pub fn preflight_qc_checkpoint(
    machine: &QcMachine,
    module: &str,
    checkpoint: &QuakeCCheckpoint,
    api: &crate::qc_profile::QuakeCApiIdentity,
    entity_stride_bytes: usize,
    variables_offset_bytes: usize,
) -> Result<QcPreflight, QcFault> {
    if checkpoint.base.module != module
        || checkpoint.host_state.module != module
        || !api_matches(&checkpoint.api, api)
    {
        return Err(machine.fail("incompatible QuakeC checkpoint"));
    }
    if !checkpoint.call_stack.is_empty()
        || !checkpoint.locals.is_empty()
        || checkpoint.function_index != 0
    {
        return Err(machine.fail("checkpoint is not at an idle callback boundary"));
    }
    if checkpoint.entity_stride_bytes != entity_stride_bytes
        || checkpoint.host_state.format != "quakec:host-v1"
    {
        return Err(machine.fail("checkpoint layout mismatch"));
    }
    let bytes = &checkpoint.host_state.bytes;
    let mut cursor = 0usize;
    let magic = reader_u32(bytes, &mut cursor)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    if magic != 0x3148_4351 {
        return Err(machine.fail("unknown QuakeC host checkpoint"));
    }
    let trace_enabled = reader_u32(bytes, &mut cursor)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?
        != 0;
    let count = reader_u32(bytes, &mut cursor)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    let mut profiling = Vec::new();
    for _ in 0..count {
        profiling.push(reader_u32(bytes, &mut cursor).ok_or_else(|| {
            machine.fail("unknown QuakeC host checkpoint")
        })?);
    }
    let format_len = reader_u32(bytes, &mut cursor)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    let format_bytes = reader_bytes(bytes, &mut cursor, format_len)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    let format = String::from_utf8(format_bytes).map_err(|_| {
        machine.fail("invalid host state format")
    })?;
    let state_len = reader_u32(bytes, &mut cursor)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    let state_bytes = reader_bytes(bytes, &mut cursor, state_len)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    let offset = reader_u32(bytes, &mut cursor)
        .ok_or_else(|| machine.fail("unknown QuakeC host checkpoint"))?;
    if offset as usize != variables_offset_bytes || bytes.len() - cursor != 0 {
        return Err(machine.fail("checkpoint entity variable offset mismatch"));
    }
    let separator = format.find(':').ok_or_else(|| {
        machine.fail("invalid host state format")
    })?;
    if separator < 1 || separator == format.len() - 1 {
        return Err(machine.fail("invalid host state format"));
    }
    let snapshot = QcMachineSnapshot {
        globals: checkpoint.globals.clone(),
        entities: checkpoint.entities.clone(),
        entity_count: checkpoint.entity_count,
        strings: checkpoint.strings.clone(),
        statement: checkpoint.statement,
        function_index: checkpoint.function_index,
        argument_count: checkpoint.argument_count,
        profiling,
        trace_enabled,
    };
    machine.validate_snapshot(&snapshot)?;
    Ok(QcPreflight {
        snapshot,
        state: GuestPrivateState {
            module: module.to_string(),
            format,
            bytes: state_bytes,
        },
    })
}

/// `restoreQcCheckpoint` in `executor.ts`.
#[allow(clippy::too_many_arguments)]
pub fn restore_qc_checkpoint(
    machine: &mut QcMachine,
    module: &str,
    host: &mut dyn QcExecutorHost,
    checkpoint: &QuakeCCheckpoint,
    api: &crate::qc_profile::QuakeCApiIdentity,
    entity_stride_bytes: usize,
    variables_offset_bytes: usize,
) -> Result<(), QcFault> {
    let preflight = preflight_qc_checkpoint(
        machine,
        module,
        checkpoint,
        api,
        entity_stride_bytes,
        variables_offset_bytes,
    )?;
    machine.restore(preflight.snapshot)?;
    host.restore(QcHostSavedState {
        random: checkpoint.base.random.clone(),
        callbacks: checkpoint.base.callbacks.clone(),
        state: preflight.state,
    })
}

/// `RawEntityView` in `executor.ts`.
pub struct QcRawEntityView {
    pub module: String,
    pub slot: usize,
    pub address: GuestAddress,
    pub stride_bytes: usize,
    pub public_layout: GuestLayout,
    /// Row bytes at `atSlot` time (decoded copy; TS aliases the
    /// live store through a `DataView`).
    pub bytes: Vec<u8>,
    resolve_actor: Rc<dyn Fn(usize) -> Option<ActorId>>,
}

impl QcRawEntityView {
    /// `currentActor()` in `executor.ts`, resolved on access.
    pub fn current_actor(&self) -> Option<ActorId> {
        (self.resolve_actor)(self.slot)
    }
}

/// `RawEntityTable` in `executor.ts`.
pub struct QcRawEntityTable {
    pub module: String,
    pub base: GuestAddress,
    pub stride_bytes: usize,
    pub layout: GuestLayout,
    entities: Rc<std::cell::RefCell<crate::qc_entities::QcEntityMemory>>,
    address_space: String,
    resolve_actor: Rc<dyn Fn(usize) -> Option<ActorId>>,
}

impl QcRawEntityTable {
    /// `count` getter in `executor.ts`.
    pub fn count(&self) -> usize {
        self.entities.borrow().count()
    }

    /// `capacity` in `executor.ts`.
    pub fn capacity(&self) -> usize {
        self.entities.borrow().capacity()
    }

    /// `atSlot(slot)` in `executor.ts`.
    pub fn at_slot(&self, slot: usize) -> Result<QcRawEntityView, QcFault> {
        let offset = self.entities.borrow().reference(slot).map_err(|error| {
            self.table_fault(&error)
        })?;
        let store = self.entities.borrow();
        let bytes = store.bytes()[offset..offset + self.stride_bytes].to_vec();
        Ok(QcRawEntityView {
            module: self.module.clone(),
            slot,
            address: GuestAddress {
                address_space: self.address_space.clone(),
                byte_offset: offset as i64,
            },
            stride_bytes: self.stride_bytes,
            public_layout: self.layout.clone(),
            bytes,
            resolve_actor: Rc::clone(&self.resolve_actor),
        })
    }

    /// `fromPointer(address)` in `executor.ts`.
    pub fn from_pointer(&self, address: &GuestAddress) -> Result<QcRawEntityView, QcFault> {
        if address.address_space != self.address_space
            || address.byte_offset < 0
            || address.byte_offset > 0x7fff_ffff
        {
            return Err(self.table_fault("entity address belongs to another address space"));
        }
        let slot = self
            .entities
            .borrow()
            .slot(address.byte_offset)
            .map_err(|error| self.table_fault(&error))?;
        self.at_slot(slot)
    }

    fn table_fault(&self, message: &str) -> QcFault {
        // `RawEntityTable` has no machine to fail through; the fault
        // reports the table call site (statement 0, function 0).
        QcFault {
            message: message.to_string(),
            statement: 0,
            function_index: 0,
            call_stack: Vec::new(),
        }
    }
}

/// `createQcRawEntityTable` in `executor.ts`.
pub fn create_qc_raw_entity_table(
    machine: &QcMachine,
    module: &str,
    layout: GuestLayout,
    current_actor: Rc<dyn Fn(usize) -> Option<ActorId>>,
) -> Result<QcRawEntityTable, QcFault> {
    let entities = machine
        .entities_handle()
        .ok_or_else(|| machine.fail("missing entity store"))?;
    let stride_bytes = entities.borrow().layout().stride_bytes as usize;
    if layout.byte_length > stride_bytes {
        return Err(machine.fail("public layout exceeds QuakeC entity record"));
    }
    let address_space = format!("quakec:{module}");
    Ok(QcRawEntityTable {
        module: module.to_string(),
        base: GuestAddress {
            address_space: address_space.clone(),
            byte_offset: 0,
        },
        stride_bytes,
        layout,
        entities,
        address_space,
        resolve_actor: current_actor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_entities::{QcEntityLayout, QcEntityMemory};
    use crate::qc_machine::{QcFunction, QcOpcode, QcStatement};
    use quake_contracts::execution::{GuestFieldLayout, GuestStorage};

    struct TestHost {
        state: GuestPrivateState,
        random: Vec<RandomState>,
        callbacks: Vec<SavedGuestCallbackBinding>,
        restored: Vec<QcHostSavedState>,
    }

    impl TestHost {
        fn new() -> Self {
            Self {
                state: GuestPrivateState {
                    module: "test-mod".to_string(),
                    format: "test:host".to_string(),
                    bytes: vec![1, 2, 3],
                },
                random: Vec::new(),
                callbacks: Vec::new(),
                restored: Vec::new(),
            }
        }
    }

    impl QcExecutorHost for TestHost {
        fn checkpoint(&mut self) -> QcHostSavedState {
            QcHostSavedState {
                state: self.state.clone(),
                random: self.random.clone(),
                callbacks: self.callbacks.clone(),
            }
        }

        fn restore(&mut self, saved: QcHostSavedState) -> Result<(), QcFault> {
            self.restored.push(QcHostSavedState {
                state: saved.state.clone(),
                random: saved.random.clone(),
                callbacks: saved.callbacks.clone(),
            });
            self.state = saved.state;
            self.random = saved.random;
            self.callbacks = saved.callbacks;
            Ok(())
        }
    }

    fn machine() -> (QcMachine, crate::qc_profile::QuakeCApiIdentity) {
        let mut qc_machine = QcMachine::new(
            vec![0u32; 64],
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::AddF,
                    a: 10,
                    b: 11,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        qc_machine.set_entities(
            QcEntityMemory::new(
                QcEntityLayout {
                    stride_bytes: 200,
                    variables_offset_bytes: 96,
                    field_words: 8,
                },
                4,
                4,
            )
            .unwrap(),
        );
        qc_machine.set_float(10, 2.0);
        qc_machine.set_float(11, 3.0);
        qc_machine.execute(0, 0).unwrap();
        let api = crate::qc_profile::QuakeCApiIdentity {
            kind: "q1-netquake",
            program_version: 6,
            system_crc: 5927,
        };
        (qc_machine, api)
    }

    #[test]
    fn checkpoint_round_trips() {
        let (mut qc_machine, api) = machine();
        assert_eq!(qc_machine.get_float(1), 5.0);
        let mut host = TestHost::new();
        let checkpoint = capture_qc_checkpoint(
            &qc_machine, "test-mod", &mut host, &api, 200, 96,
        )
        .unwrap();
        assert_eq!(checkpoint.entity_stride_bytes, 200);
        assert_eq!(checkpoint.entity_count, 4);
        qc_machine.set_float(1, 999.0);
        host.state.bytes = vec![9, 9, 9];
        restore_qc_checkpoint(
            &mut qc_machine, "test-mod", &mut host, &checkpoint, &api, 200, 96,
        )
        .unwrap();
        assert_eq!(qc_machine.get_float(1), 5.0);
        assert_eq!(host.state.bytes, vec![1, 2, 3]);
        assert_eq!(host.restored.len(), 1);
    }

    #[test]
    fn preflight_rejects_corrupt_checkpoint() {
        let (qc_machine, api) = machine();
        let mut host = TestHost::new();
        let checkpoint = capture_qc_checkpoint(
            &qc_machine, "test-mod", &mut host, &api, 200, 96,
        )
        .unwrap();
        let mut corrupt = checkpoint.clone();
        corrupt.host_state.bytes[0] = 0;
        let error = preflight_qc_checkpoint(
            &qc_machine, "test-mod", &corrupt, &api, 200, 96,
        )
        .unwrap_err();
        assert_eq!(error.message, "unknown QuakeC host checkpoint");
        let mut foreign = checkpoint.clone();
        foreign.base.module = "other".to_string();
        assert_eq!(
            preflight_qc_checkpoint(&qc_machine, "test-mod", &foreign, &api, 200, 96)
                .unwrap_err()
                .message,
            "incompatible QuakeC checkpoint"
        );
    }

    #[test]
    fn raw_entity_table_masks_slots() {
        let (qc_machine, _api) = machine();
        let layout = GuestLayout {
            id: "test:rows".to_string(),
            byte_length: 32,
            alignment: 4,
            pointer_bytes: 4,
            fields: vec![GuestFieldLayout {
                name: "health".to_string(),
                byte_offset: 0,
                storage: GuestStorage::Float32,
                count: 1,
            }],
        };
        let table = create_qc_raw_entity_table(
            &qc_machine,
            "test-mod",
            layout,
            Rc::new(|slot| {
                if slot == 1 {
                    None
                } else {
                    None
                }
            }),
        )
        .unwrap();
        assert_eq!(table.count(), 4);
        assert_eq!(table.capacity(), 4);
        assert_eq!(table.stride_bytes, 200);
        let view = table.at_slot(1).unwrap();
        assert_eq!(view.slot, 1);
        assert_eq!(view.bytes.len(), 200);
        assert_eq!(view.address.byte_offset, 200);
        assert!(view.current_actor().is_none());
        let via_pointer = table.from_pointer(&view.address).unwrap();
        assert_eq!(via_pointer.slot, 1);
        assert!(table.at_slot(9).is_err());
    }
}
