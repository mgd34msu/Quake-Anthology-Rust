// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM allocation profile.
//! Port of `src/compat/qvm/allocation.ts` (`QvmAllocation`,
//! `QvmAllocationProfile`) and the `interpreter.ts` allocation
//! closure (`allocate`).

use std::cell::RefCell;
use std::rc::Rc;

/// Request handed to the engine arena (`QvmAllocationProfile::allocate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmAllocationRequest {
    pub purpose: String,
    pub resource: String,
    pub byte_length: usize,
}

impl QvmAllocationRequest {
    pub fn new(purpose: &str, resource: &str, byte_length: usize) -> Self {
        Self {
            purpose: purpose.to_string(),
            resource: resource.to_string(),
            byte_length,
        }
    }
}

/// Engine arena closure: account for `byte_length` zeroed bytes.
pub type QvmAllocatorFn = Rc<dyn Fn(&QvmAllocationRequest) -> QvmAllocation>;

/// One engine-accounted allocation (`QvmAllocation` in
/// `src/compat/qvm/allocation.ts`).
///
/// `bytes` must reject a released allocation: after
/// [`QvmAllocation::release`] every read fails with
/// `"QVM allocation has been released"`, mirroring the TS getter
/// contract and the interpreter's `assertAllocation` walk.
#[derive(Clone)]
pub struct QvmAllocation {
    inner: Rc<RefCell<Option<Vec<u8>>>>,
    byte_length: usize,
}

impl std::fmt::Debug for QvmAllocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QvmAllocation")
            .field("byte_length", &self.byte_length)
            .field("released", &self.is_released())
            .finish()
    }
}

impl QvmAllocation {
    /// Fresh zeroed allocation of `byte_length` bytes.
    pub fn new(byte_length: usize) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Some(vec![0u8; byte_length]))),
            byte_length,
        }
    }

    /// Owned snapshot of the allocation bytes.
    ///
    /// Fails when the allocation has been released.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let borrowed = self.inner.borrow();
        match borrowed.as_ref() {
            Some(bytes) => Ok(bytes.clone()),
            None => Err("QVM allocation has been released".to_string()),
        }
    }

    /// Borrow the live bytes; fails when released.
    pub fn with_bytes<F, T>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&[u8]) -> T,
    {
        let borrowed = self.inner.borrow();
        match borrowed.as_ref() {
            Some(bytes) => Ok(f(bytes)),
            None => Err("QVM allocation has been released".to_string()),
        }
    }

    /// Mutate the live bytes; fails when released.
    pub fn with_bytes_mut<F>(&self, f: F) -> Result<(), String>
    where
        F: FnOnce(&mut Vec<u8>),
    {
        let mut borrowed = self.inner.borrow_mut();
        match borrowed.as_mut() {
            Some(bytes) => {
                f(bytes);
                Ok(())
            }
            None => Err("QVM allocation has been released".to_string()),
        }
    }

    /// Copy `data` at `offset`; fails when released or out of range.
    pub fn copy_from_slice(&self, offset: usize, data: &[u8]) -> Result<(), String> {
        if self.is_released() {
            return Err("QVM allocation has been released".to_string());
        }
        let length = self.byte_length;
        if offset.checked_add(data.len()).is_none_or(|end| end > length) {
            return Err("QVM allocation range exceeds allocation".to_string());
        }
        self.with_bytes_mut(|bytes| {
            bytes[offset..offset + data.len()].copy_from_slice(data);
        })
    }

    /// Fill `length` bytes at `offset` with `value`; fails when
    /// released or out of range.
    pub fn fill(&self, offset: usize, length: usize, value: u8) -> Result<(), String> {
        if self.is_released() {
            return Err("QVM allocation has been released".to_string());
        }
        if offset.checked_add(length).is_none_or(|end| end > self.byte_length) {
            return Err("QVM allocation range exceeds allocation".to_string());
        }
        self.with_bytes_mut(|bytes| {
            bytes[offset..offset + length].fill(value);
        })
    }

    /// Read one little-endian word; fails when released or out of range.
    pub fn read_i32_le(&self, offset: usize) -> Result<i32, String> {
        if self.is_released() {
            return Err("QVM allocation has been released".to_string());
        }
        if offset.checked_add(4).is_none_or(|end| end > self.byte_length) {
            return Err("QVM allocation range exceeds allocation".to_string());
        }
        self.with_bytes(|bytes| {
            i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
        })
    }

    /// Write one little-endian word; fails when released or out of range.
    pub fn write_i32_le(&self, offset: usize, value: i32) -> Result<(), String> {
        if self.is_released() {
            return Err("QVM allocation has been released".to_string());
        }
        if offset.checked_add(4).is_none_or(|end| end > self.byte_length) {
            return Err("QVM allocation range exceeds allocation".to_string());
        }
        self.with_bytes_mut(|bytes| {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        })
    }

    /// Release the allocation; further `bytes` reads fail.
    pub fn release(&self) {
        *self.inner.borrow_mut() = None;
    }

    /// Whether the allocation has been released.
    pub fn is_released(&self) -> bool {
        self.inner.borrow().is_none()
    }

    /// Liveness gate (`assertAllocation` leg for one allocation).
    pub fn assert_live(&self) -> Result<(), String> {
        if self.is_released() {
            return Err("QVM allocation has been released".to_string());
        }
        Ok(())
    }

    /// Declared byte length.
    pub fn byte_length(&self) -> usize {
        self.byte_length
    }
}

impl PartialEq for QvmAllocation {
    fn eq(&self, other: &Self) -> bool {
        // Identity is shared ownership; equality is pointer identity so
        // cloned handles compare equal while distinct buffers do not.
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for QvmAllocation {}

/// Default engine arena: zeroed storage, no external accounting.
fn default_arena() -> QvmAllocatorFn {
    Rc::new(|request: &QvmAllocationRequest| QvmAllocation::new(request.byte_length))
}

/// QVM allocation profile: unaccounted or accounted with a purpose
/// (`QvmAllocationProfile` in `src/compat/qvm/allocation.ts`).
#[derive(Clone)]
pub enum QvmAllocationProfile {
    Unaccounted,
    Accounted {
        purpose: String,
        allocate: QvmAllocatorFn,
    },
}

impl std::fmt::Debug for QvmAllocationProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unaccounted => f.debug_tuple("Unaccounted").finish(),
            Self::Accounted { purpose, .. } => {
                f.debug_struct("Accounted").field("purpose", purpose).finish()
            }
        }
    }
}

impl PartialEq for QvmAllocationProfile {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Unaccounted, Self::Unaccounted) => true,
            (Self::Accounted { purpose: a, .. }, Self::Accounted { purpose: b, .. }) => a == b,
            _ => false,
        }
    }
}

impl Eq for QvmAllocationProfile {}

impl QvmAllocationProfile {
    pub fn accounted(purpose: &str) -> Self {
        Self::Accounted {
            purpose: purpose.to_string(),
            allocate: default_arena(),
        }
    }

    pub fn accounted_with_allocator(purpose: &str, allocate: QvmAllocatorFn) -> Self {
        Self::Accounted {
            purpose: purpose.to_string(),
            allocate,
        }
    }

    pub fn unaccounted() -> Self {
        Self::Unaccounted
    }

    pub fn is_accounted(&self) -> bool {
        matches!(self, Self::Accounted { .. })
    }

    pub fn purpose(&self) -> Option<&str> {
        match self {
            Self::Unaccounted => None,
            Self::Accounted { purpose, .. } => Some(purpose),
        }
    }

    /// Engine arena call (`profile.allocate` in `allocation.ts`).
    ///
    /// Unaccounted profiles return an untracked ephemeral allocation;
    /// accounted profiles delegate to the engine arena closure.
    pub fn allocate_request(&self, request: &QvmAllocationRequest) -> QvmAllocation {
        match self {
            Self::Unaccounted => QvmAllocation::new(request.byte_length),
            Self::Accounted { allocate, .. } => allocate(request),
        }
    }

    /// Convenience form mirroring the TS request object.
    pub fn allocate(&self, purpose: &str, resource: &str, byte_length: usize) -> QvmAllocation {
        self.allocate_request(&QvmAllocationRequest::new(purpose, resource, byte_length))
    }
}

/// `assertAllocation` walk over a tracked allocation list
/// (`for (const allocation of this.allocations) void allocation.bytes`
/// in `interpreter.ts`).
pub fn assert_allocation_live(allocations: &[QvmAllocation]) -> Result<(), String> {
    for allocation in allocations {
        allocation.assert_live()?;
    }
    Ok(())
}

/// Interpreter allocation pool (`allocations` + `allocate` closure
/// in `src/compat/qvm/interpreter.ts`).
///
/// The pool mirrors the TS constructor's four call sites:
/// `VM_Create:dataBase`, `VM_Create:instructionPointers`,
/// `VM_PrepareInterpreter` and `VM_LoadSymbols`. Unaccounted pools
/// return fresh zeroed buffers without tracking; accounted pools
/// delegate every call to the engine arena and retain each
/// [`QvmAllocation`] so [`QvmInterpreterAllocations::assert_live`]
/// rejects a released allocation.
pub struct QvmInterpreterAllocations {
    profile: QvmAllocationProfile,
    source: String,
    allocations: Vec<QvmAllocation>,
}

impl QvmInterpreterAllocations {
    pub fn new(profile: QvmAllocationProfile, source: &str) -> Self {
        Self {
            profile,
            source: source.to_string(),
            allocations: Vec::new(),
        }
    }

    pub fn unaccounted(source: &str) -> Self {
        Self::new(QvmAllocationProfile::Unaccounted, source)
    }

    pub fn accounted(purpose: &str, source: &str) -> Self {
        Self::new(QvmAllocationProfile::accounted(purpose), source)
    }

    pub fn accounted_with_allocator(
        purpose: &str,
        source: &str,
        allocate: QvmAllocatorFn,
    ) -> Self {
        Self::new(QvmAllocationProfile::accounted_with_allocator(purpose, allocate), source)
    }

    /// The `allocate` closure from `interpreter.ts`:
    /// `(source, bytes, resource = image.source) => Uint8Array`.
    /// The `allocation.bytes` read faults when the arena returned a
    /// released handle, exactly like the TS getter.
    pub fn allocate(
        &mut self,
        source: &str,
        byte_length: usize,
        resource: &str,
    ) -> Result<Vec<u8>, String> {
        match &self.profile {
            QvmAllocationProfile::Unaccounted => Ok(vec![0u8; byte_length]),
            QvmAllocationProfile::Accounted { allocate, .. } => {
                let request = QvmAllocationRequest::new(source, resource, byte_length);
                let allocation = allocate(&request);
                // Track before reading bytes so a released arena handle
                // still surfaces through assert_live.
                self.allocations.push(allocation.clone());
                allocation.bytes()
            }
        }
    }

    /// Allocate with the default resource (`image.source`), matching
    /// the TS closure's default parameter.
    pub fn allocate_default_resource(
        &mut self,
        source: &str,
        byte_length: usize,
    ) -> Result<Vec<u8>, String> {
        let resource = self.source.clone();
        self.allocate(source, byte_length, &resource)
    }

    /// `VM_LoadSymbols` leg: `(bytes, resource) => allocate(...)`.
    pub fn allocate_symbols(
        &mut self,
        byte_length: usize,
        resource: &str,
    ) -> Result<Vec<u8>, String> {
        self.allocate("VM_LoadSymbols", byte_length, resource)
    }

    /// Tracked allocations (`this.allocations` in TS).
    pub fn allocations(&self) -> &[QvmAllocation] {
        &self.allocations
    }

    pub fn profile(&self) -> &QvmAllocationProfile {
        &self.profile
    }

    /// Liveness walk (`assertAllocation`).
    pub fn assert_live(&self) -> Result<(), String> {
        assert_allocation_live(&self.allocations)
    }

    /// Drop tracked allocations (test/host teardown).
    pub fn clear(&mut self) {
        self.allocations.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_kinds() {
        assert!(!QvmAllocationProfile::Unaccounted.is_accounted());
        let profile = QvmAllocationProfile::accounted("qagame");
        assert!(profile.is_accounted());
        assert_eq!(profile.purpose(), Some("qagame"));
    }
}
