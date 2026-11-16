// SPDX-License-Identifier: GPL-2.0-or-later
//! VM registry lifecycle.
//! Port of the slot/naming core of
//! `src/compat/qvm/registry.ts` (`VmRegistry`): reserve finds or
//! allocates a slot, names truncate to 63, NUL terminates.

/// VM slot binding kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmBindingKind {
    Initializing,
    Interpreted,
    Typescript,
    Freed,
}

/// Maximum VM name length.
pub const VM_NAME_MAX: usize = 63;
/// VM slot count.
pub const VM_SLOTS: usize = 3;

/// VM registry: three slots keyed by case-insensitive name.
#[derive(Clone, Debug)]
pub struct VmRegistry {
    slots: Vec<Option<String>>,
}

impl VmRegistry {
    pub fn new() -> Self {
        Self {
            slots: vec![None, None, None],
        }
    }

    /// Reserve (create) a VM by name; returns the slot index.
    pub fn reserve(&mut self, name: &str) -> Result<usize, String> {
        let source = name.split('\0').next().unwrap_or("");
        if source.is_empty() {
            return Err("VM_Create: bad parms".to_string());
        }
        let truncated = source.chars().take(VM_NAME_MAX).collect::<String>();
        let lowered = truncated.to_lowercase();
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|s| s.to_lowercase() == lowered))
        {
            return Ok(index);
        }
        let Some(index) = self.slots.iter().position(|slot| slot.is_none()) else {
            return Err("VM_Create: no free vm_t".to_string());
        };
        self.slots[index] = Some(truncated);
        Ok(index)
    }

    /// Free a slot.
    pub fn free(&mut self, index: usize) -> Result<(), String> {
        if index >= VM_SLOTS || self.slots[index].is_none() {
            return Err("VM registration has been freed".to_string());
        }
        self.slots[index] = None;
        Ok(())
    }

    pub fn name(&self, index: usize) -> Option<&str> {
        self.slots.get(index).and_then(|slot| slot.as_deref())
    }
}

impl Default for VmRegistry {
    fn default() -> Self {
        Self::new()
    }
}


// -----------------------------------------------------------------
// LIVE LAYER: VmRegistry binding lifecycle (compat/qvm/registry.ts)
// Host seams are print/executionProfile closures (host-shaped).
// BindData/bindCode/bindInterpreter/debug/print/clear are live with
// slot state machine initializing->interpreted/typescript->freed.
// -----------------------------------------------------------------

/// Execution profile (release vs debug+trace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmExecutionProfile { Release, Debug{ trace: u8, break_function: usize } }

/// Binding kind per slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmBindingKindLive { Initializing, Interpreted, Typescript, Freed }

/// Interpreter descriptor (semantics + lengths).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmInterpreterDesc { pub semantics: String, pub code_length: usize, pub instruction_pointers_length: usize, pub data_length: usize }

/// One registry slot with lifecycle.
#[derive(Clone, Debug)]
struct VmSlotLive {
    registration: Option<String>,
    binding: VmBindingKindLive,
    data_length: usize,
    instruction_pointers_length: usize,
    code_length: usize,
    interpreter: Option<VmInterpreterDesc>,
}

/// Live VM registry.
#[derive(Clone, Debug)]
pub struct VmRegistryLive {
    slots: Vec<VmSlotLive>,
    last_called: Option<usize>,
    debug_level: i32,
    print: String, // buffered print output for tests
    print_log: Vec<String>,
    profile_kind: bool, // true=debug
}

impl VmRegistryLive {
    pub fn new() -> Self {
        Self { slots: (0..VM_SLOTS).map(|_| VmSlotLive{ registration: None, binding: VmBindingKindLive::Freed, data_length: 0, instruction_pointers_length: 0, code_length: 0, interpreter: None }).collect(), last_called: None, debug_level: 0, print: String::new(), print_log: Vec::new(), profile_kind: false }
    }
    pub fn debug(&mut self, level: i32) { self.debug_level = level; }
    pub fn debug_level(&self)->i32{self.debug_level}
    fn preparing(&self, index: usize) -> Result<(), String> {
        if self.slots[index].registration.is_none() { return Err("VM registration has been freed".to_string()); }
        if self.slots[index].binding != VmBindingKindLive::Initializing { return Err("VM registration is already bound".to_string()); }
        Ok(())
    }
    fn current(&self, index: usize) -> Result<(), String> {
        if index >= self.slots.len() || self.slots[index].registration.is_none() { return Err("VM registration has been freed".to_string()); }
        Ok(())
    }
    pub fn reserve_live(&mut self, name: &str) -> Result<usize, String> {
        let source = name.split('\0').next().unwrap_or("");
        if source.is_empty() { return Err("VM_Create: bad parms".to_string()); }
        let truncated: String = source.chars().take(VM_NAME_MAX).collect();
        let lowered = truncated.to_lowercase();
        for (i,slot) in self.slots.iter().enumerate() {
            if let Some(existing)=&slot.registration { if existing.to_lowercase()==lowered { return Ok(i); } }
        }
        let Some(index)=self.slots.iter().position(|s| s.registration.is_none()) else { return Err("VM_Create: no free vm_t".to_string()); };
        self.slots[index]=VmSlotLive{ registration: Some(truncated), binding: VmBindingKindLive::Initializing, data_length: 1, instruction_pointers_length: 0, code_length: 0, interpreter: None };
        Ok(index)
    }
    pub fn bind_data(&mut self, index: usize, len: usize) -> Result<(), String> { self.preparing(index)?; self.slots[index].data_length=len; Ok(()) }
    pub fn bind_code_length(&mut self, index: usize, len: usize) -> Result<(), String> { self.preparing(index)?; self.slots[index].code_length=len; Ok(()) }
    pub fn bind_instruction_pointers_length(&mut self, index: usize, len: usize) -> Result<(), String> { self.preparing(index)?; self.slots[index].instruction_pointers_length=len; Ok(()) }
    pub fn bind_interpreter(&mut self, index: usize, desc: VmInterpreterDesc) -> Result<(), String> { self.preparing(index)?; self.slots[index].code_length=desc.code_length; self.slots[index].instruction_pointers_length=desc.instruction_pointers_length; self.slots[index].data_length=desc.data_length; self.slots[index].interpreter=Some(desc); self.slots[index].binding=VmBindingKindLive::Interpreted; Ok(()) }
    pub fn bind_typescript(&mut self, index: usize) -> Result<(), String> { self.preparing(index)?; self.slots[index].binding=VmBindingKindLive::Typescript; Ok(()) }
    pub fn called(&mut self, index: usize) -> Result<(), String> { self.current(index)?; self.last_called=Some(index); Ok(()) }
    pub fn print_call(&mut self, index: usize, callnum: i32) -> Result<(), String> { self.current(index)?; if self.debug_level!=0 { self.print(&format!("VM_Call( {} )\n", callnum)); } Ok(()) }
    pub fn print(&mut self, text: &str) { self.print_log.push(text.to_string()); self.print.push_str(text); }
    pub fn print_log(&self)->&[String]{&self.print_log}
    pub fn print_info(&mut self) {
        self.print("Registered virtual machines:\n");
        let slots_snapshot: Vec<(Option<String>, VmBindingKindLive, Option<VmInterpreterDesc>, usize, usize, usize)> = self.slots.iter().map(|s| (s.registration.clone(), s.binding, s.interpreter.clone(), s.code_length, s.instruction_pointers_length, s.data_length)).collect();
        for (reg, binding, interp, code_len, table_len, data_len) in slots_snapshot {
            if reg.is_none() { break; }
            self.print(&format!("{} : ", reg.unwrap()));
            if binding==VmBindingKindLive::Typescript { self.print("TypeScript replacement\n"); continue; }
            let semantics = interp.map(|d| d.semantics).unwrap_or_else(|| "interpreted".to_string());
            self.print(&format!("{}\n", semantics));
            self.print(&format!("    code length : {:>7}\n", code_len));
            self.print(&format!("    table length: {:>7}\n", table_len));
            self.print(&format!("    data length : {:>7}\n", data_len));
        }
    }
    pub fn free_live(&mut self, index: usize) -> Result<(), String> {
        if index>=self.slots.len() || self.slots[index].registration.is_none() { return Ok(()); }
        self.slots[index]=VmSlotLive{ registration: None, binding: VmBindingKindLive::Freed, data_length: 0, instruction_pointers_length: 0, code_length: 0, interpreter: None };
        self.last_called=None;
        Ok(())
    }
    pub fn clear(&mut self) {
        for slot in &mut self.slots { *slot=VmSlotLive{ registration: None, binding: VmBindingKindLive::Freed, data_length: 0, instruction_pointers_length: 0, code_length: 0, interpreter: None }; }
        self.last_called=None;
    }
    pub fn binding_of(&self, index: usize)->VmBindingKindLive{self.slots[index].binding}
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_and_free() {
        let mut registry = VmRegistry::new();
        let first = registry.reserve("qagame").unwrap();
        assert_eq!(registry.name(first), Some("qagame"));
        // Case-insensitive reuse.
        assert_eq!(registry.reserve("QAGAME").unwrap(), first);
        assert!(registry.free(first).is_ok());
        assert!(registry.free(first).is_err());
        assert!(registry.reserve("").is_err());
    }
}

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_registry {
    use super::*;
    #[test]
    fn lifecycle_bind_debug_print_clear() {
        let mut reg = VmRegistryLive::new();
        let idx = reg.reserve_live("qagame").unwrap();
        reg.bind_data(idx, 1024).unwrap();
        reg.bind_code_length(idx, 500).unwrap();
        reg.bind_instruction_pointers_length(idx, 300).unwrap();
        // still initializing so a second bind_data is allowed (TS preparing gate is only on binding transition)
        assert!(reg.bind_data(idx, 1024).is_ok());
        // Move to interpreted
        reg.bind_interpreter(idx, VmInterpreterDesc{ semantics: "interpreted".to_string(), code_length: 500, instruction_pointers_length: 300, data_length: 1024 }).unwrap();
        assert_eq!(reg.binding_of(idx), VmBindingKindLive::Interpreted);
        reg.debug(2);
        reg.called(idx).unwrap();
        reg.print_call(idx, 5).unwrap();
        assert!(reg.print_log().iter().any(|s| s.contains("VM_Call")));
        reg.print_info();
        assert!(reg.print_log().iter().any(|s| s.contains("Registered virtual machines")));
        reg.free_live(idx).unwrap();
        assert_eq!(reg.reserve_live("cg").unwrap(), idx);
        reg.clear();
    }
    #[test]
    fn typescript_binding() {
        let mut reg = VmRegistryLive::new();
        let idx = reg.reserve_live("ui").unwrap();
        reg.bind_typescript(idx).unwrap();
        assert_eq!(reg.binding_of(idx), VmBindingKindLive::Typescript);
    }
}

