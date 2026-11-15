// SPDX-License-Identifier: GPL-2.0-or-later
//! MSVC `std::locale` classic/global implementation.
//! Port of `src/guest/runtime/windows/msvc/locale.ts` (`MsvcLocale`):
//! facet vtable, `_Locimp` global, recursive locks, `_Locinfo`
//! yarn construction/teardown, and the `_Getcvt` shape.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod windows_msvc_locale;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod windows_crt;`.
//!
//! Guest addresses are `u64` flat-memory offsets. `vtable read-only`
//! protection is recorded as a protected range; the guest CPU may
//! still read the vtable (dispatch goes through the table entries).

/// MSVC library for the locale services.
pub const MSVC_LIBRARY: &str = "msvcp140.dll";

/// Import implementation slot (`GuestCallValue`-independent strings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsvcService {
    pub name: String,
    pub parameters: Vec<&'static str>,
    pub result: &'static str,
}

/// `installMsvcStreams` locale-service catalog (registration order).
pub fn msvc_locale_services() -> Vec<MsvcService> {
    vec![
        MsvcService { name: "?_Incref@facet@locale@std@@UEAAXXZ".to_string(), parameters: vec!["pointer"], result: "void" },
        MsvcService { name: "?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ".to_string(), parameters: vec!["pointer"], result: "pointer" },
        MsvcService { name: "??1facet@locale@std@@MEAA@XZ".to_string(), parameters: vec!["pointer"], result: "void" },
        MsvcService { name: "runtime:facet-delete".to_string(), parameters: vec!["pointer", "uint32"], result: "pointer" },
        MsvcService { name: "??0facet@locale@std@@IEAA@_K@Z".to_string(), parameters: vec!["pointer", "uint64"], result: "pointer" },
        MsvcService { name: "?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z".to_string(), parameters: vec!["uint32"], result: "pointer" },
        MsvcService { name: "?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ".to_string(), parameters: vec![], result: "pointer" },
        MsvcService { name: "??0_Lockit@std@@QEAA@H@Z".to_string(), parameters: vec!["pointer", "int32"], result: "pointer" },
        MsvcService { name: "??1_Lockit@std@@QEAA@XZ".to_string(), parameters: vec!["pointer"], result: "void" },
        MsvcService { name: "??0_Locinfo@std@@QEAA@PEBD@Z".to_string(), parameters: vec!["pointer", "pointer"], result: "pointer" },
        MsvcService { name: "??1_Locinfo@std@@QEAA@XZ".to_string(), parameters: vec!["pointer"], result: "void" },
        MsvcService { name: "?_Gettrue@_Locinfo@std@@QEBAPEBDXZ".to_string(), parameters: vec!["pointer"], result: "pointer" },
        MsvcService { name: "?_Getfalse@_Locinfo@std@@QEBAPEBDXZ".to_string(), parameters: vec!["pointer"], result: "pointer" },
        MsvcService { name: "?_Getlconv@_Locinfo@std@@QEBAPEBUlconv@@XZ".to_string(), parameters: vec!["pointer"], result: "pointer" },
        MsvcService { name: "?_Getcvt@_Locinfo@std@@QEBA?AU_Cvtvec@@XZ".to_string(), parameters: vec!["pointer", "pointer"], result: "pointer" },
    ]
}

/// `MsvcLocale` flat-memory process state (see TS class).
pub struct MsvcLocale {
    memory: Vec<u8>,
    /// `_Locimp` global implementation (56 bytes).
    pub global: u64,
    /// Facet vftable (24 bytes, read-only).
    pub facet_vtable: u64,
    /// Recursive library locks (64 bytes, 8 slots).
    locks: u64,
    thread_id: u32,
    /// Live allocations (`host.allocate` / `host.free`).
    live: std::collections::HashMap<u64, usize>,
    /// Protected (read-only) ranges: vtable + name strings.
    protected: Vec<(u64, usize)>,
}

impl MsvcLocale {
    /// Build the classic locale (`global` refcount 2, alloc vendor 63).
    pub fn new(thread_id: u32) -> Result<Self, String> {
        let mut locale = Self {
            memory: Vec::new(),
            global: 0,
            facet_vtable: 0,
            locks: 0,
            thread_id,
            live: std::collections::HashMap::new(),
            protected: Vec::new(),
        };
        locale.locks = locale.allocate(64)?;
        // Vtable slots first (addresses of the bound services).
        locale.facet_vtable = locale.allocate(24)?;
        let delete_slot = locale.allocate(8)?;
        let incref_slot = locale.allocate(8)?;
        let decref_slot = locale.allocate(8)?;
        let methods = [delete_slot, incref_slot, decref_slot];
        for (index, method) in methods.iter().enumerate() {
            locale.write_pointer(locale.facet_vtable + (index as u64) * 8, *method)?;
        }
        locale.protect(locale.facet_vtable, 24);
        locale.global = locale.allocate(56)?;
        locale.write_pointer(locale.global, locale.facet_vtable)?;
        locale.write_u32(locale.global + 8, 2)?;
        locale.write_u32(locale.global + 32, 63)?;
        let name = locale.allocate(2)?;
        locale.write_bytes(name, b"C\0")?;
        locale.write_pointer(locale.global + 40, name)?;
        locale.protect(name, 2);
        Ok(locale)
    }

    /// Current thread id used by recursive locks.
    pub fn thread_id(&self) -> u32 {
        self.thread_id
    }

    /// Whether `address` lies in a read-only protected range.
    pub fn is_protected(&self, address: u64) -> bool {
        self.protected
            .iter()
            .any(|(base, length)| address >= *base && address < base + (*length as u64))
    }

    fn protect(&mut self, address: u64, length: usize) {
        self.protected.push((address, length));
    }

    fn ensure(&mut self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "MSVC guest range overflows".to_string())?;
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

    /// `host.allocate` (size cap `0x10000000`).
    pub fn allocate(&mut self, size: usize) -> Result<u64, String> {
        if size > 0x1000_0000 {
            return Err("MSVC allocation failed".to_string());
        }
        let actual = size.max(1);
        let base = self.memory.len() as u64;
        self.memory.resize((base + actual as u64) as usize, 0);
        self.live.insert(base, actual);
        Ok(base)
    }

    /// `host.free` (`true` on success, `false` when unknown).
    pub fn free(&mut self, address: Option<u64>) -> bool {
        match address {
            None => true,
            Some(address) => self.live.remove(&address).is_some(),
        }
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, String> {
        self.check_range(address, 4)?;
        let at = address as usize;
        Ok(u32::from_le_bytes(self.memory[at..at + 4].try_into().unwrap()))
    }

    pub fn read_i32(&self, address: u64) -> Result<i32, String> {
        Ok(self.read_u32(address)? as i32)
    }

    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), String> {
        self.ensure(address, 4)?;
        let at = address as usize;
        self.memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn write_i32(&mut self, address: u64, value: i32) -> Result<(), String> {
        self.write_u32(address, value as u32)
    }

    pub fn read_pointer(&self, address: u64) -> Result<u64, String> {
        self.check_range(address, 8)?;
        let at = address as usize;
        Ok(u64::from_le_bytes(self.memory[at..at + 8].try_into().unwrap()))
    }

    pub fn write_pointer(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.write_u64(address, value)
    }

    pub fn write_u64(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.ensure(address, 8)?;
        let at = address as usize;
        self.memory[at..at + 8].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) -> Result<(), String> {
        self.ensure(address, bytes.len())?;
        let at = address as usize;
        self.memory[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// Raw memory borrow.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }
}

impl MsvcLocale {
    /// `incref`: facet refcount at `+8` (u32).
    pub fn incref(&mut self, facet: u64) -> Result<(), String> {
        let slot = facet + 8;
        let value = self.read_u32(slot)?;
        self.write_u32(slot, value + 1)
    }

    /// `decref`: returns the facet when the last reference drops.
    pub fn decref(&mut self, facet: u64) -> Result<Option<u64>, String> {
        let slot = facet + 8;
        let refs = self.read_u32(slot)?;
        if refs == 0 {
            return Err("MSVC facet reference underflow".to_string());
        }
        self.write_u32(slot, refs - 1)?;
        Ok(if refs == 1 { Some(facet) } else { None })
    }

    /// `facet` constructor body (`??0facet@...IEAA@_K@Z`).
    pub fn construct_facet(&mut self, facet: u64, references: u32) -> Result<(), String> {
        self.write_pointer(facet, self.facet_vtable)?;
        self.write_u32(facet + 8, references)
    }

    /// `create`: wrapper locale holding the global implementation.
    pub fn create(&mut self) -> Result<u64, String> {
        let wrapper = self.allocate(8)?;
        self.incref(self.global)?;
        self.write_pointer(wrapper, self.global)?;
        Ok(wrapper)
    }

    /// `destroy`: drop a locale wrapper; only the C implementation
    /// is accepted, and its owner references must remain.
    pub fn destroy(&mut self, locale: Option<u64>) -> Result<(), String> {
        let Some(locale) = locale else {
            return Ok(());
        };
        let facet = self.read_pointer(locale)?;
        if facet != self.global {
            return Err(format!(
                "Unsupported Windows guest import {MSVC_LIBRARY}!locale destructor: non-C locale implementation destructor is not implemented"
            ));
        }
        if self.decref(facet)?.is_some() {
            return Err("MSVC process locale lost its owner references".to_string());
        }
        if !self.free(Some(locale)) {
            return Err("Invalid MSVC locale allocation".to_string());
        }
        Ok(())
    }

    /// `_Lockit` body: record the kind, recurse for known categories.
    pub fn lock(&mut self, object: u64, kind: i32) -> Result<(), String> {
        self.write_i32(object, kind)?;
        if kind < 0 || kind >= 8 {
            return Ok(());
        }
        let slot = self.locks + (kind as u64) * 8;
        let depth_slot = slot + 4;
        let owner = self.read_u32(slot)?;
        if owner != 0 && owner != self.thread_id {
            return Err("MSVC lock contention requires thread scheduling".to_string());
        }
        self.write_u32(slot, self.thread_id)?;
        let depth = self.read_u32(depth_slot)?;
        self.write_u32(depth_slot, depth + 1)
    }

    /// `_Lockit` destructor body.
    pub fn unlock(&mut self, object: u64) -> Result<(), String> {
        let kind = self.read_i32(object)?;
        if kind < 0 || kind >= 8 {
            return Ok(());
        }
        let slot = self.locks + (kind as u64) * 8;
        let depth_slot = slot + 4;
        let depth = self.read_u32(depth_slot)?;
        if self.read_u32(slot)? != self.thread_id || depth == 0 {
            return Err("Unowned MSVC lock release".to_string());
        }
        self.write_u32(depth_slot, depth - 1)?;
        if depth == 1 {
            self.write_u32(slot, 0)?;
        }
        Ok(())
    }

    /// `_Locinfo` constructor (104 bytes, `"C"` yarns at +72/+88).
    pub fn construct_locinfo(&mut self, object: u64, requested: Option<&str>) -> Result<(), String> {
        match requested {
            Some("C") | Some("") | None => {}
            Some(other) => {
                return Err(format!(
                    "Unsupported Windows guest import {MSVC_LIBRARY}!_Locinfo: locale {other} is not implemented"
                ));
            }
        }
        self.write_bytes(object, &[0u8; 104])?;
        self.lock(object, 0)?;
        for offset in [72u64, 88] {
            let yarn = self.allocate(2)?;
            self.write_bytes(yarn, b"C\0")?;
            self.write_pointer(object + offset, yarn)?;
        }
        Ok(())
    }

    /// `_Locinfo` destructor: free the six yarn slots, unlock.
    /// Null slots (`free(null)`) are a no-op like TS.
    pub fn destroy_locinfo(&mut self, object: u64) -> Result<(), String> {
        let mut offset = 8u64;
        while offset <= 88 {
            let allocation = self.read_pointer(object + offset)?;
            if allocation != 0 && !self.free(Some(allocation)) {
                return Err("Invalid _Locinfo yarn allocation".to_string());
            }
            self.write_pointer(object + offset, 0)?;
            offset += 16;
        }
        self.unlock(object)
    }

    /// `_Gettrue` / `_Getfalse`: "true"/"false" string storage.
    pub fn word(&mut self, wide: bool, text: &str) -> Result<u64, String> {
        let mut bytes = Vec::new();
        if wide {
            for ch in text.chars() {
                bytes.extend_from_slice(&(ch as u16).to_le_bytes());
            }
        } else {
            bytes.extend_from_slice(text.as_bytes());
        }
        bytes.push(0);
        if wide {
            bytes.push(0);
        }
        let address = self.allocate(bytes.len())?;
        self.write_bytes(address, &bytes)?;
        Ok(address)
    }

    /// `_Getcvt`: 44-byte `_Cvtvec` (`{0,1,1}` shape from TS).
    pub fn construct_cvt(&mut self, result: u64) -> Result<(), String> {
        self.write_bytes(result, &[0u8; 44])?;
        self.write_u32(result + 4, 1)?;
        self.write_u32(result + 8, 1)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_locale_layout() {
        let locale = MsvcLocale::new(7).unwrap();
        assert_eq!(locale.read_pointer(locale.global).unwrap(), locale.facet_vtable);
        assert_eq!(locale.read_u32(locale.global + 8).unwrap(), 2);
        assert_eq!(locale.read_u32(locale.global + 32).unwrap(), 63);
        assert!(locale.is_protected(locale.facet_vtable));
        assert_eq!(locale.thread_id(), 7);
    }

    #[test]
    fn facet_refcount_sequences() {
        let mut locale = MsvcLocale::new(1).unwrap();
        let facet = locale.allocate(16).unwrap();
        locale.construct_facet(facet, 2).unwrap();
        assert_eq!(locale.read_u32(facet + 8).unwrap(), 2);
        locale.incref(facet).unwrap();
        assert_eq!(locale.read_u32(facet + 8).unwrap(), 3);
        assert_eq!(locale.decref(facet).unwrap(), None);
        locale.decref(facet).unwrap();
        assert_eq!(locale.decref(facet).unwrap(), Some(facet));
        assert!(locale.decref(facet).is_err());
    }

    #[test]
    fn locks_recurse_and_reject_foreign() {
        let mut locale = MsvcLocale::new(1).unwrap();
        let object = locale.allocate(8).unwrap();
        locale.lock(object, 3).unwrap();
        locale.lock(object, 3).unwrap();
        locale.unlock(object).unwrap();
        locale.unlock(object).unwrap();
        assert!(locale.unlock(object).is_err());
        // Out-of-range categories are ignored (TS _Lockit behavior).
        locale.lock(object, 99).unwrap();
        locale.unlock(object).unwrap();
    }

    #[test]
    fn locinfo_and_cvt() {
        let mut locale = MsvcLocale::new(1).unwrap();
        assert!(locale.construct_locinfo(0x1, Some("fr")).is_err());
        let object = locale.allocate(104).unwrap();
        assert!(locale.construct_locinfo(object, Some("C")).is_ok());
        assert_eq!(locale.read_i32(object).unwrap(), 0);
        assert_ne!(locale.read_pointer(object + 72).unwrap(), 0);
        assert_ne!(locale.read_pointer(object + 88).unwrap(), 0);
        assert!(locale.destroy_locinfo(object).is_ok());
        let result = locale.allocate(44).unwrap();
        locale.construct_cvt(result).unwrap();
        assert_eq!(locale.read_u32(result + 4).unwrap(), 1);
        assert_eq!(locale.read_u32(result + 8).unwrap(), 1);
    }

    #[test]
    fn locale_wrapper_destroy() {
        let mut locale = MsvcLocale::new(1).unwrap();
        let wrapper = locale.create().unwrap();
        assert_eq!(locale.read_pointer(wrapper).unwrap(), locale.global);
        assert_eq!(locale.read_u32(locale.global + 8).unwrap(), 3);
        assert!(locale.destroy(Some(wrapper)).is_ok());
        assert_eq!(locale.read_u32(locale.global + 8).unwrap(), 2);
        assert!(locale.destroy(None).is_ok());
    }
}
