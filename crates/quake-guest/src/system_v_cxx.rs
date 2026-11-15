// SPDX-License-Identifier: GPL-2.0-or-later
//! System V C++ runtime: `__cxa_*` services and libstdc++ RTTI data.
//! Port of `src/guest/runtime/system-v/cxx.ts` (`installCxx`) and
//! `src/guest/runtime/system-v/cxx-data.ts` (`CxxAbiData`).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod system_v_cxx;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod system_v_libc;`.
//!
//! Guest addresses are `u64` flat-memory offsets. Guard bytes,
//! exception headers, RTTI objects and vtables follow the Itanium C++
//! ABI layouts used by TS; unsupported virtuals are named (not silent)
//! so the orchestrator can enumerate them (`UnsupportedSystemVService`).

use std::collections::HashMap;

/// `libstdc++.so.6` library name for C++ services.
pub const CXX_LIBRARY: &str = "libstdc++.so.6";
/// `libgcc_s.so.1` is not used directly here; `__cxa_atexit` is `libc`.
pub const GLIBCXX: &str = "GLIBCXX_3.4";
/// `CXXABI_1.3` version for guard/exception services.
pub const CXXABI: &str = "CXXABI_1.3";

/// `__cxa_atexit` / `__cxa_finalize` version by pointer width.
pub fn cxa_version(pointer_bytes: u8) -> &'static str {
    if pointer_bytes == 4 {
        "GLIBC_2.1.3"
    } else {
        "GLIBC_2.2.5"
    }
}

/// Scalar `operator new` name by pointer width (`_Znwm` / `_Znwj`).
pub fn operator_new_name(pointer_bytes: u8) -> &'static str {
    if pointer_bytes == 4 {
        "_Znwj"
    } else {
        "_Znwm"
    }
}

/// Array `operator new[]` name by pointer width.
pub fn operator_new_array_name(pointer_bytes: u8) -> &'static str {
    if pointer_bytes == 4 {
        "_Znaj"
    } else {
        "_Znam"
    }
}

/// Exception header size by pointer width (Itanium/GNU bookkeeping).
pub fn exception_header_size(pointer_bytes: u8) -> usize {
    if pointer_bytes == 4 {
        96
    } else {
        128
    }
}

/// RTTI/vtable service description (`installCxx` bindings table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CxxService {
    pub library: &'static str,
    pub name: String,
    pub version: &'static str,
}

/// All `installCxx` service names for a pointer width (registration order).
pub fn cxx_services(pointer_bytes: u8) -> Vec<CxxService> {
    let cxa = cxa_version(pointer_bytes);
    let mut services = vec![
        CxxService { library: "libc.so.6", name: "__cxa_atexit".to_string(), version: cxa },
        CxxService { library: "libc.so.6", name: "__cxa_finalize".to_string(), version: cxa },
        CxxService { library: CXX_LIBRARY, name: "__cxa_guard_acquire".to_string(), version: CXXABI },
        CxxService { library: CXX_LIBRARY, name: "__cxa_guard_release".to_string(), version: CXXABI },
        CxxService { library: CXX_LIBRARY, name: "__cxa_guard_abort".to_string(), version: CXXABI },
        CxxService { library: CXX_LIBRARY, name: operator_new_name(pointer_bytes).to_string(), version: GLIBCXX },
        CxxService { library: CXX_LIBRARY, name: operator_new_array_name(pointer_bytes).to_string(), version: GLIBCXX },
        CxxService { library: CXX_LIBRARY, name: "_ZdlPv".to_string(), version: GLIBCXX },
        CxxService { library: CXX_LIBRARY, name: "_ZdaPv".to_string(), version: GLIBCXX },
        CxxService { library: CXX_LIBRARY, name: "__cxa_allocate_exception".to_string(), version: CXXABI },
        CxxService { library: CXX_LIBRARY, name: "__cxa_free_exception".to_string(), version: CXXABI },
    ];
    services.retain(|service| true);
    services
}

/// `CxxAbiData` heap + RTTI state (flat memory, `host.allocate` subset).
pub struct CxxAbiData {
    pointer_bytes: u8,
    memory: Vec<u8>,
    live: HashMap<u64, usize>,
    types: HashMap<String, u64>,
    class_vtables: HashMap<String, u64>,
    symbols: HashMap<String, u64>,
}

impl CxxAbiData {
    /// Build the predeclared RTTI types (`type_info` + class/si/vmi).
    pub fn new(pointer_bytes: u8) -> Result<Self, String> {
        if pointer_bytes != 4 && pointer_bytes != 8 {
            return Err("System V pointer width must be 4 or 8".to_string());
        }
        let mut data = Self {
            pointer_bytes,
            memory: Vec::new(),
            live: HashMap::new(),
            types: HashMap::new(),
            class_vtables: HashMap::new(),
            symbols: HashMap::new(),
        };
        let p = data.pointer_bytes as usize;
        let class_name = "N10__cxxabiv117__class_type_infoE";
        let single_name = "N10__cxxabiv120__si_class_type_infoE";
        let multiple_name = "N10__cxxabiv121__vmi_class_type_infoE";
        let base = data.data("_ZTISt9type_info", 2 * p, GLIBCXX)?;
        let class_info = data.data(&format!("_ZTI{class_name}"), 3 * p, CXXABI)?;
        let single_info = data.data(&format!("_ZTI{single_name}"), 3 * p, CXXABI)?;
        let multiple_info = data.data(&format!("_ZTI{multiple_name}"), 3 * p, CXXABI)?;
        // Registered virtuals in TS: index 2 = `is_pointer`, 3 =
        // `is_function` (both return 0); other indices are unsupported.
        for (form, name, type_address) in [
            ("class", class_name, class_info),
            ("si", single_name, single_info),
            ("vmi", multiple_name, multiple_info),
        ] {
            let table = data.data(&format!("_ZTV{name}"), 11 * p, CXXABI)?;
            data.write_pointer(data.slot(table, p as u64)?, type_address)?;
            for index in 0..9usize {
                let target = match index {
                    2 => data.function("__guest_type_info_is_pointer")?,
                    3 => data.function("__guest_type_info_is_function")?,
                    _ => data.unsupported(&format!("__guest_{form}_type_info_virtual_{index}"))?,
                };
                data.write_pointer(data.slot(table, ((index + 2) * p) as u64)?, target)?;
            }
            data.class_vtables.insert(form.to_string(), data.slot(table, (2 * p) as u64)?);
        }
        let class_vtable = *data
            .class_vtables
            .get("class")
            .ok_or_else(|| "Missing RTTI class tables".to_string())?;
        let single_vtable = *data
            .class_vtables
            .get("si")
            .ok_or_else(|| "Missing RTTI class tables".to_string())?;
        data.write_pointer(base, class_vtable)?;
        let type_name = data.bytes("St9type_info")?;
        data.write_pointer(data.slot(base, p as u64)?, type_name)?;
        for (name, type_address, parent) in [
            (class_name, class_info, base),
            (single_name, single_info, class_info),
            (multiple_name, multiple_info, class_info),
        ] {
            data.write_pointer(type_address, single_vtable)?;
            let name_bytes = data.bytes(name)?;
            data.write_pointer(data.slot(type_address, p as u64)?, name_bytes)?;
            data.write_pointer(data.slot(type_address, (2 * p) as u64)?, parent)?;
            data.types.insert(name.to_string(), type_address);
        }
        data.types.insert("St9type_info".to_string(), base);
        Ok(data)
    }

    /// Raw memory borrow.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    /// Pointer width.
    pub fn pointer_bytes(&self) -> u8 {
        self.pointer_bytes
    }

    fn ensure(&mut self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "C++ guest range overflows".to_string())?;
        if end > self.memory.len() {
            self.memory.resize(end, 0);
        }
        Ok(())
    }

    fn check_range(&self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        if start.checked_add(size).is_none_or(|end| end > self.memory.len()) {
            return Err(format!("guest range {start}+{size} is out of range"));
        }
        Ok(())
    }

    /// `host.allocate`.
    pub fn allocate(&mut self, size: usize) -> Result<u64, String> {
        if size > 0x1000_0000 {
            return Err("System V guest allocation exceeds supported size".to_string());
        }
        let actual = size.max(1);
        let base = self.memory.len() as u64;
        self.memory.resize((base + actual as u64) as usize, 0);
        self.live.insert(base, actual);
        Ok(base)
    }

    /// `host.free` (`None` no-op, unknown `Err`).
    pub fn free(&mut self, address: Option<u64>) -> Result<(), String> {
        let Some(address) = address else {
            return Ok(());
        };
        if self.live.remove(&address).is_none() {
            return Err("System V free of a non-live allocation".to_string());
        }
        Ok(())
    }

    pub fn allocation_size(&self, address: u64) -> Option<usize> {
        self.live.get(&address).copied()
    }

    /// `memory.offset`.
    pub fn slot(&self, address: u64, offset: u64) -> Result<u64, String> {
        address
            .checked_add(offset)
            .ok_or_else(|| "C++ guest address overflows".to_string())
    }

    pub fn read_pointer(&self, address: u64) -> Result<u64, String> {
        let width = self.pointer_bytes as usize;
        self.check_range(address, width)?;
        let at = address as usize;
        let mut value = 0u64;
        for (index, byte) in self.memory[at..at + width].iter().enumerate() {
            value |= (*byte as u64) << (index * 8);
        }
        Ok(value)
    }

    pub fn write_pointer(&mut self, address: u64, value: u64) -> Result<(), String> {
        let width = self.pointer_bytes as usize;
        self.ensure(address, width)?;
        let at = address as usize;
        self.memory[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
        Ok(())
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, String> {
        self.check_range(address, 4)?;
        let at = address as usize;
        Ok(u32::from_le_bytes(self.memory[at..at + 4].try_into().unwrap()))
    }

    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), String> {
        self.ensure(address, 4)?;
        let at = address as usize;
        self.memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn read_u64(&self, address: u64) -> Result<u64, String> {
        self.check_range(address, 8)?;
        let at = address as usize;
        Ok(u64::from_le_bytes(self.memory[at..at + 8].try_into().unwrap()))
    }

    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) -> Result<(), String> {
        self.ensure(address, bytes.len())?;
        let at = address as usize;
        self.memory[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// `bytes`: NUL-terminated copy of a borrowed string.
    pub fn bytes(&mut self, text: &str) -> Result<u64, String> {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(0);
        let address = self.allocate(bytes.len())?;
        self.write_bytes(address, &bytes)?;
        Ok(address)
    }

    /// `data`: allocate + register one symbol.
    pub fn data(&mut self, name: &str, size: usize, version: &str) -> Result<u64, String> {
        let key = format!("{name}@{version}");
        if self.symbols.contains_key(&key) {
            return Err(format!("Duplicate System V data {key}"));
        }
        let address = self.allocate(size)?;
        self.symbols.insert(key, address);
        Ok(address)
    }

    /// `resolveAddress` (`libstdc++.so.6`).
    pub fn resolve_address(&self, name: &str, version: &str) -> Option<u64> {
        self.symbols.get(&format!("{name}@{version}")).copied()
    }

    /// `function`: register a callable service, return its address.
    pub fn function(&mut self, name: &str) -> Result<u64, String> {
        let key = format!("{name}@{GLIBCXX}");
        if let Some(existing) = self.symbols.get(&key).copied() {
            return Ok(existing);
        }
        let address = self.allocate(8)?;
        self.symbols.insert(key, address);
        Ok(address)
    }

    /// `unsupported`: named not-implemented virtual.
    pub fn unsupported(&mut self, name: &str) -> Result<u64, String> {
        let key = format!("{name}@{GLIBCXX}");
        if let Some(existing) = self.symbols.get(&key).copied() {
            return Ok(existing);
        }
        let address = self.allocate(8)?;
        self.symbols.insert(key, address);
        Ok(address)
    }
}

/// One base-class entry for `type()` (`CxxAbiData.type` parameter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CxxBase {
    pub type_address: u64,
    pub offset: i64,
    pub flags: u32,
}

impl CxxAbiData {
    /// Guard byte access (`__cxa_guard_*`).
    fn guard_byte(&self, guard: u64, index: u64) -> Result<u8, String> {
        self.check_range(guard + index, 1)?;
        Ok(self.memory[(guard + index) as usize])
    }

    fn set_guard_byte(&mut self, guard: u64, index: u64, value: u8) -> Result<(), String> {
        self.ensure(guard + index, 1)?;
        self.memory[(guard + index) as usize] = value;
        Ok(())
    }

    /// `__cxa_guard_acquire`: 0 if initialized, 1 if caller must init.
    pub fn guard_acquire(&mut self, guard: u64) -> Result<i32, String> {
        if self.guard_byte(guard, 0)? != 0 {
            return Ok(0);
        }
        if self.guard_byte(guard, 1)? != 0 {
            return Err(format!(
                "Unsupported System V guest service {CXX_LIBRARY}:__cxa_guard_acquire@{CXXABI}: recursive local static initialization"
            ));
        }
        self.set_guard_byte(guard, 1, 1)?;
        Ok(1)
    }

    /// `__cxa_guard_release`.
    pub fn guard_release(&mut self, guard: u64) -> Result<(), String> {
        self.set_guard_byte(guard, 0, 1)?;
        self.set_guard_byte(guard, 1, 0)
    }

    /// `__cxa_guard_abort`.
    pub fn guard_abort(&mut self, guard: u64) -> Result<(), String> {
        self.set_guard_byte(guard, 1, 0)
    }

    /// `operator new` / `new[]` (`_Znwm` / `_Znwj` / `_Znam` / `_Znaj`).
    pub fn operator_new(&mut self, size: usize) -> Result<u64, String> {
        self.allocate(size)
    }

    /// `operator delete` / `delete[]` (`_ZdlPv` / `_ZdaPv`).
    pub fn operator_delete(&mut self, address: Option<u64>) -> Result<(), String> {
        self.free(address)
    }

    /// `__cxa_allocate_exception`: user object behind the header.
    pub fn allocate_exception(&mut self, size: usize) -> Result<u64, String> {
        let header = exception_header_size(self.pointer_bytes);
        let allocation = self.allocate(size + header)?;
        allocation
            .checked_add(header as u64)
            .ok_or_else(|| "C++ exception allocation overflows".to_string())
    }

    /// `__cxa_free_exception` (inverse of `allocate_exception`).
    pub fn free_exception(&mut self, exception: u64) -> Result<(), String> {
        let header = exception_header_size(self.pointer_bytes);
        exception
            .checked_sub(header as u64)
            .ok_or_else(|| "C++ exception pointer underflows header".to_string())
            .and_then(|allocation| self.free(Some(allocation)))
    }

    /// `type`: concrete class RTTI (class/si/vmi by base shape).
    pub fn type_info(&mut self, name: &str, bases: &[CxxBase]) -> Result<u64, String> {
        if let Some(existing) = self.types.get(name).copied() {
            return Ok(existing);
        }
        let p = self.pointer_bytes as usize;
        let form = if bases.is_empty() {
            "class"
        } else if bases.len() == 1 && bases[0].offset == 0 && bases[0].flags == 2 {
            "si"
        } else {
            "vmi"
        };
        let vtable = *self
            .class_vtables
            .get(form)
            .ok_or_else(|| "Missing RTTI class table".to_string())?;
        let size = match form {
            "class" => 2 * p,
            "si" => 3 * p,
            _ => 2 * p + 8 + bases.len() * 2 * p,
        };
        let address = self.data(&format!("_ZTI{name}"), size, GLIBCXX)?;
        let text = self.bytes(name)?;
        self.write_pointer(address, vtable)?;
        self.write_pointer(self.slot(address, p as u64)?, text)?;
        if form == "si" {
            let base = bases
                .first()
                .ok_or_else(|| "Missing single RTTI base".to_string())?;
            self.write_pointer(self.slot(address, (2 * p) as u64)?, base.type_address)?;
        } else if form == "vmi" {
            self.write_u32(self.slot(address, (2 * p) as u64)?, 0)?;
            self.write_u32(
                self.slot(address, (2 * p + 4) as u64)?,
                bases.len() as u32,
            )?;
            for (index, base) in bases.iter().enumerate() {
                let slot = (2 * p + 8 + index * 2 * p) as u64;
                self.write_pointer(self.slot(address, slot)?, base.type_address)?;
                let packing = ((base.offset as i128 * 256) | (base.flags as i128)) as u64;
                self.write_unsigned_at(self.slot(address, (3 * p + 8 + index * 2 * p) as u64)?, p, packing)?;
            }
        }
        self.types.insert(name.to_string(), address);
        Ok(address)
    }

    fn write_unsigned_at(&mut self, address: u64, width: usize, value: u64) -> Result<(), String> {
        self.ensure(address, width)?;
        let at = address as usize;
        self.memory[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
        Ok(())
    }

    /// `vtable`: build a vtable object; returns the address point.
    pub fn vtable(
        &mut self,
        name: &str,
        type_address: u64,
        entries: &[u64],
    ) -> Result<u64, String> {
        let p = self.pointer_bytes as usize;
        let table = self.data(&format!("_ZTV{name}"), (entries.len() + 2) * p, GLIBCXX)?;
        self.write_pointer(self.slot(table, p as u64)?, type_address)?;
        for (index, entry) in entries.iter().enumerate() {
            self.write_pointer(self.slot(table, ((index + 2) * p) as u64)?, *entry)?;
        }
        self.slot(table, (2 * p) as u64)
    }

    /// Look up a logical type (`type()` cache).
    pub fn type_address(&self, name: &str) -> Option<u64> {
        self.types.get(name).copied()
    }
}

/// Dispatch one predeclared `type_info` virtual (`CxxAbiData` table).
/// Index 2 (`is_pointer`) and 3 (`is_function`) return 0, like TS;
/// any other slot is a named unsupported virtual.
pub fn call_type_info_virtual(form: &str, index: usize) -> Result<i32, String> {
    if index == 2 || index == 3 {
        return Ok(0);
    }
    Err(format!(
        "Unsupported System V guest service {CXX_LIBRARY}:__guest_{form}_type_info_virtual_{index}@{GLIBCXX}: this C++ virtual operation is not implemented"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_versions_by_width() {
        assert_eq!(cxa_version(4), "GLIBC_2.1.3");
        assert_eq!(cxa_version(8), "GLIBC_2.2.5");
        assert_eq!(operator_new_name(8), "_Znwm");
        assert_eq!(operator_new_name(4), "_Znwj");
        assert_eq!(exception_header_size(8), 128);
        assert_eq!(exception_header_size(4), 96);
        let names: Vec<_> = cxx_services(8)
            .iter()
            .map(|service| service.name.clone())
            .collect();
        assert!(names.contains(&"_Znwm".to_string()));
        assert!(!names.contains(&"_Znwj".to_string()));
        let names4: Vec<_> = cxx_services(4)
            .iter()
            .map(|service| service.name.clone())
            .collect();
        assert!(names4.contains(&"_Znwj".to_string()));
    }

    #[test]
    fn guard_state_machine() {
        let mut data = CxxAbiData::new(8).unwrap();
        let guard = data.allocate(8).unwrap();
        // Fresh guard: acquire says "initialize" (1), then 0 at same guard.
        assert_eq!(data.guard_acquire(guard).unwrap(), 1);
        // Recursive acquire while waiting fails.
        assert!(data.guard_acquire(guard).is_err());
        data.guard_release(guard).unwrap();
        assert_eq!(data.guard_acquire(guard).unwrap(), 0);
        let other = data.allocate(8).unwrap();
        assert_eq!(data.guard_acquire(other).unwrap(), 1);
        data.guard_abort(other).unwrap();
        assert_eq!(data.guard_acquire(other).unwrap(), 1);
    }

    #[test]
    fn exception_header_roundtrip() {
        let mut data = CxxAbiData::new(8).unwrap();
        let exception = data.allocate_exception(24).unwrap();
        assert_eq!(data.allocation_size(exception - 128), Some(24 + 128));
        data.free_exception(exception).unwrap();
        assert_eq!(data.allocation_size(exception - 128), None);
        let mut small = CxxAbiData::new(4).unwrap();
        let exception_small = small.allocate_exception(8).unwrap();
        assert_eq!(small.allocation_size(exception_small - 96), Some(8 + 96));
    }

    #[test]
    fn rtti_single_and_multiple_layout() {
        let mut data = CxxAbiData::new(8).unwrap();
        let base = data.type_info("Base", &[]).unwrap();
        let vtable = data.read_pointer(base).unwrap();
        assert_ne!(vtable, 0);
        // Name pointer at +8 holds the NUL-terminated mangled name.
        let name = data.read_pointer(base + 8).unwrap();
        let bytes = &data.memory()[name as usize..name as usize + 5];
        assert_eq!(bytes, b"Base\0");
        let single = data
            .type_info("Single", &[CxxBase { type_address: base, offset: 0, flags: 2 }])
            .unwrap();
        assert_eq!(single, data.type_info("Single", &[CxxBase { type_address: base, offset: 0, flags: 2 }]).unwrap());
        assert_eq!(data.read_pointer(single + 16).unwrap(), base);
        let multi = data
            .type_info("Multi", &[CxxBase { type_address: base, offset: -16, flags: 3 }, CxxBase { type_address: base, offset: 0, flags: 2 }])
            .unwrap();
        // vmi: flags 0, count 2, then packed offset|flags words.
        assert_eq!(data.read_u32(multi + 16).unwrap(), 0);
        assert_eq!(data.read_u32(multi + 20).unwrap(), 2);
        let packed0 = data.read_pointer(multi + 8 * 3 + 8).unwrap();
        assert_eq!(packed0, ((-16i128 * 256) | 3) as u64);
        // Vtable object: type at +8 relative to table, entries from +16.
        let address_point = data.vtable("Foo", base, &[0x111, 0x222]).unwrap();
        assert_eq!(data.read_pointer(address_point).unwrap(), 0x111);
        assert_eq!(data.read_pointer(address_point + 8).unwrap(), 0x222);
        assert_eq!(call_type_info_virtual("class", 2).unwrap(), 0);
        assert!(call_type_info_virtual("class", 0).is_err());
    }
}
