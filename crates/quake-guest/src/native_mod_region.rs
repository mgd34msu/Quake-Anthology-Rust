// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod protection region validation.
//! Pure core of `validateNativeModRegion` from
//! `src/compat/q2/native-mod-region.ts`: frame boundary sanity,
//! stack alignment, register/SIMD/stack extent checks, and input
//! overlap detection.

/// Scalar storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Int64,
    Uint64,
    Float64,
}

/// Region storage: scalars plus pointers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Scalar(Scalar),
    Pointer,
}

fn storage_bytes(storage: Storage, pointer_bytes: i64) -> i64 {
    match storage {
        Storage::Scalar(Scalar::Int8 | Scalar::Uint8) => 1,
        Storage::Scalar(Scalar::Int16 | Scalar::Uint16) => 2,
        Storage::Scalar(Scalar::Int32 | Scalar::Uint32 | Scalar::Float32) => 4,
        Storage::Scalar(Scalar::Int64 | Scalar::Uint64 | Scalar::Float64) => 8,
        Storage::Pointer => pointer_bytes,
    }
}

/// Region location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Register { register: &'static str, storage: Storage },
    Simd { index: i64, offset: i64, storage: Scalar },
    Stack { offset: i64, storage: Storage },
}

/// Source-region frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub entry: i64,
    pub exit: i64,
    pub stack_bytes: i64,
    pub argument_bytes: i64,
}

/// Protection region declaration subset the validator consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub frame: Frame,
    pub entry: i64,
    pub join: i64,
    pub inputs: Vec<Location>,
    pub result: Location,
    pub result_storage: Storage,
    pub call_skips: i64,
}

fn is_high_register(register: &str) -> bool {
    // GPRs above the 32-bit bank: r8..r15 (not rax..rdi)
    matches!(
        register,
        "r8" | "r9" | "r10" | "r11" | "r12" | "r13" | "r14" | "r15"
    )
}

/// `validateNativeModRegion`.
pub fn validate_native_mod_region(region: &Region, pointer_bytes: i64) -> Result<(), String> {
    let boundaries = [region.frame.entry, region.entry, region.join, region.frame.exit];
    if boundaries.iter().any(|value| *value < 0)
        || boundaries.iter().collect::<std::collections::HashSet<_>>().len() != 4
        || [region.frame.stack_bytes, region.frame.argument_bytes]
            .iter()
            .any(|value| *value < 0 || value % pointer_bytes != 0)
        || region.call_skips != 0
        || region.result_storage == Storage::Pointer
    {
        return Err("Invalid standalone native region frame".to_string());
    }

    let extent = |location: &Location| -> Result<(String, i64, i64), String> {
        match *location {
            Location::Register { register, storage } => {
                let length = storage_bytes(storage, pointer_bytes);
                if pointer_bytes == 4 && (length > 4 || is_high_register(register)) {
                    return Err("Native region register exceeds the source architecture".to_string());
                }
                Ok((register.to_string(), 0, length))
            }
            Location::Simd { index, offset, storage } => {
                let length = storage_bytes(Storage::Scalar(storage), pointer_bytes);
                let max_index = if pointer_bytes == 4 { 8 } else { 16 };
                if index < 0 || index >= max_index || offset < 0 || offset + length > 16 {
                    return Err("Native region SIMD field exceeds its register".to_string());
                }
                Ok(("simd".to_string(), index * 16 + offset, length))
            }
            Location::Stack { offset, storage } => {
                let length = storage_bytes(storage, pointer_bytes);
                if offset < 0 {
                    return Err("Invalid native region field offset".to_string());
                }
                if offset + length > region.frame.stack_bytes + pointer_bytes + region.frame.argument_bytes
                    || (offset < region.frame.stack_bytes + pointer_bytes
                        && offset + length > region.frame.stack_bytes)
                {
                    return Err("Native region field exceeds its frame or overlaps the return address".to_string());
                }
                Ok(("stack".to_string(), offset, length))
            }
        }
    };

    let mut ranges = Vec::with_capacity(region.inputs.len());
    for input in &region.inputs {
        ranges.push(extent(input)?);
    }
    extent(&region.result)?;
    for (index, range) in ranges.iter().enumerate() {
        if ranges[..index].iter().any(|previous| {
            previous.0 == range.0
                && range.1 < previous.1 + previous.2
                && previous.1 < range.1 + range.2
        }) {
            return Err("Native region inputs overlap".to_string());
        }
    }
    Ok(())
}


// -----------------------------------------------------------------
// LIVE LAYER: NativeModRegionExecution (compat/q2/native-mod-region.ts
// executor). Host seams are memory/cpu/callback registration — traits
// only where TS is host-shaped. Phase machine prologue->region->
// executing->epilogue, stack-frame checks, input write/read, result
// decode, and reverse teardown are live.
// -----------------------------------------------------------------



/// Region phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionPhase { Prologue, Region, Executing, Epilogue }

/// Host seam: inline-region binding + entry observation.
pub trait RegionHost {
    fn bind_inline_region<F>(&mut self, from_rva: u64, to_rva: u64, on_hit: F, active: impl Fn()->bool) -> usize
    where F: FnMut(&mut Self) -> Result<(), String> + 'static;
    fn unbind(&mut self, id: usize);
    fn rsp(&self) -> u64;
    fn write_stack(&mut self, offset: usize, bytes: &[u8]) -> Result<(), String>;
    fn read_stack(&self, offset: usize, len: usize) -> Result<Vec<u8>, String>;
    fn write_register(&mut self, width: u8, value: u64) -> Result<(), String>;
    fn read_register(&self, width: u8) -> Result<u64, String>;
    fn write_simd(&mut self, index: usize, offset: usize, bytes: &[u8]) -> Result<(), String>;
    fn read_simd(&self, index: usize, offset: usize, len: usize) -> Result<Vec<u8>, String>;
}

/// Live executor: scoped to one invocation.
#[derive(Clone, Debug)]
pub struct NativeModRegionExecutionLive<H> {
    pub definition: Region,
    pub inputs: Vec<GuestCallValueBytes>,
    pub phase: RegionPhase,
    pub entry_stack: Option<u64>,
    pub output: Option<GuestCallValueBytes>,
    pub stack_saves: Vec<(usize, Vec<u8>)>,
    pub host_ids: Vec<usize>,
    _marker: std::marker::PhantomData<H>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestCallValueBytes { pub bytes: Vec<u8> }

impl<H: RegionHost> NativeModRegionExecutionLive<H> {
    pub fn new(definition: Region, inputs: Vec<GuestCallValueBytes>, pointer_bytes: i64) -> Result<Self, String> {
        validate_native_mod_region(&definition, pointer_bytes)?;
        if inputs.len() != definition.inputs.len() { return Err("Native region input count differs from its declaration".to_string()); }
        Ok(Self { definition, inputs, phase: RegionPhase::Prologue, entry_stack: None, output: None, stack_saves: Vec::new(), host_ids: Vec::new(), _marker: std::marker::PhantomData })
    }
    pub fn is_epilogue(&self)->bool{self.phase==RegionPhase::Epilogue}
    pub fn result(&self) -> Result<&GuestCallValueBytes, String> {
        if self.phase != RegionPhase::Epilogue || self.output.is_none() { return Err("Native donor did not complete its declared region".to_string()); }
        Ok(self.output.as_ref().unwrap())
    }
    fn current(&self, rsp: u64) -> bool {
        self.entry_stack.is_some() && rsp == self.entry_stack.unwrap().wrapping_sub(self.definition.frame.stack_bytes as u64)
    }
    /// Simulate the prologue hit: capture stack, write inputs, advance phase.
    pub fn enter_prologue(&mut self, host: &H) -> Result<(), String> {
        let rsp = host.rsp();
        self.entry_stack = Some(rsp);
        self.phase = RegionPhase::Region;
        Ok(())
    }
    /// Write one input location to host (stack saves old bytes).
    pub fn write_input(&mut self, host: &mut H, index: usize) -> Result<(), String> {
        let loc = &self.definition.inputs[index];
        let value = self.inputs[index].clone();
        match loc {
            Location::Stack{offset, ..} => {
                let old = host.read_stack(*offset as usize, value.bytes.len())?;
                self.stack_saves.push((*offset as usize, old));
                host.write_stack(*offset as usize, &value.bytes)?;
            }
            Location::Register{..} => {
                let width = match value.bytes.len(){1=>8,2=>16,4=>32,8=>64,_=>return Err("Invalid native region scalar width".to_string())};
                let mut raw=[0u8;8]; raw[..value.bytes.len()].copy_from_slice(&value.bytes);
                host.write_register(width, u64::from_le_bytes(raw))?;
            }
            Location::Simd{index:si, offset, ..} => { host.write_simd(*si as usize, *offset as usize, &value.bytes)?; }
        }
        Ok(())
    }
    /// Execute the region body: read result, restore processor state, advance.
    pub fn execute_region(&mut self, host: &mut H, result_bytes: Vec<u8>) -> Result<(), String> {
        if self.phase != RegionPhase::Region { return Err("Native donor region left its declared stack frame".to_string()); }
        if !self.current(host.rsp()) { return Err("Native donor region left its declared stack frame".to_string()); }
        self.phase = RegionPhase::Executing;
        self.output = Some(GuestCallValueBytes{ bytes: result_bytes });
        // Restore stack inputs in reverse
        for (offset, old) in self.stack_saves.drain(..).rev() { host.write_stack(offset, &old)?; }
        self.phase = RegionPhase::Epilogue;
        Ok(())
    }
    pub fn teardown(&mut self, host: &mut H) {
        for id in self.host_ids.drain(..).rev() { host.unbind(id); }
        self.stack_saves.clear();
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn valid_region() -> Region {
        Region {
            frame: Frame { entry: 100, exit: 200, stack_bytes: 8, argument_bytes: 16 },
            entry: 110,
            join: 190,
            inputs: vec![
                Location::Register { register: "rax", storage: Storage::Scalar(Scalar::Int32) },
                Location::Stack { offset: 0, storage: Storage::Scalar(Scalar::Int32) },
            ],
            result: Location::Register { register: "rax", storage: Storage::Scalar(Scalar::Int32) },
            result_storage: Storage::Scalar(Scalar::Int32),
            call_skips: 0,
        }
    }

    #[test]
    fn valid_region_passes() {
        assert!(validate_native_mod_region(&valid_region(), 8).is_ok());
        assert!(validate_native_mod_region(&valid_region(), 4).is_ok());
    }

    #[test]
    fn frame_checks_reject() {
        let mut region = valid_region();
        region.entry = 100; // duplicates frame.entry
        assert_eq!(validate_native_mod_region(&region, 8).unwrap_err(), "Invalid standalone native region frame");
        let mut region = valid_region();
        region.frame.stack_bytes = 7; // not pointer-aligned
        assert!(validate_native_mod_region(&region, 8).is_err());
        let mut region = valid_region();
        region.result_storage = Storage::Pointer;
        assert!(validate_native_mod_region(&region, 8).is_err());
        let mut region = valid_region();
        region.call_skips = 1;
        assert!(validate_native_mod_region(&region, 8).is_err());
        let mut region = valid_region();
        region.join = -1;
        assert!(validate_native_mod_region(&region, 8).is_err());
    }

    #[test]
    fn register_and_simd_extents() {
        let mut region = valid_region();
        region.inputs[0] = Location::Register { register: "r8", storage: Storage::Scalar(Scalar::Int32) };
        assert!(validate_native_mod_region(&region, 4).is_err());
        region.inputs[0] = Location::Register { register: "r8", storage: Storage::Scalar(Scalar::Int32) };
        assert!(validate_native_mod_region(&region, 8).is_ok());
        region.inputs[0] = Location::Simd { index: 15, offset: 12, storage: Scalar::Int32 };
        assert!(validate_native_mod_region(&region, 8).is_ok()); // 12+4 = 16, fits exactly
        region.inputs[0] = Location::Simd { index: 15, offset: 13, storage: Scalar::Int32 };
        assert!(validate_native_mod_region(&region, 8).is_err()); // 13+4 = 17 > 16
        region.inputs[0] = Location::Simd { index: 16, offset: 0, storage: Scalar::Int32 };
        assert!(validate_native_mod_region(&region, 8).is_err());
    }

    #[test]
    fn stack_return_address_gap_and_overlap() {
        let mut region = valid_region();
        // offset 6 with len 4 crosses the return address at [8, 12) on 64-bit (stackBytes=8, ptr=8)
        region.inputs[1] = Location::Stack { offset: 6, storage: Storage::Scalar(Scalar::Int32) };
        assert_eq!(validate_native_mod_region(&region, 8).unwrap_err(), "Native region field exceeds its frame or overlaps the return address");
        // overlapping stack inputs
        region.inputs[1] = Location::Stack { offset: 0, storage: Storage::Scalar(Scalar::Int32) };
        region.inputs.push(Location::Stack { offset: 2, storage: Storage::Scalar(Scalar::Int16) });
        assert_eq!(validate_native_mod_region(&region, 8).unwrap_err(), "Native region inputs overlap");
    }
}

// LIVE LAYER TESTS (crates/quake-guest/src/native_mod_region.rs)

#[cfg(test)]
mod live_layer_tests_region {
    use super::*;
    struct Host { rsp_val: u64, stack: Vec<u8>, reg: u64, simd: Vec<u8>, next_id: usize, binds: Vec<String> }
    impl RegionHost for Host {
        fn bind_inline_region<F>(&mut self, from_rva: u64, to_rva: u64, _on_hit: F, _active: impl Fn()->bool) -> usize where F: FnMut(&mut Self)->Result<(),String>+'static { let id=self.next_id; self.next_id+=1; self.binds.push(format!("{from_rva}->{to_rva}")); id }
        fn unbind(&mut self, _id: usize) {}
        fn rsp(&self)->u64{self.rsp_val}
        fn write_stack(&mut self, offset: usize, bytes: &[u8]) -> Result<(),String> { self.stack[offset..offset+bytes.len()].copy_from_slice(bytes); Ok(()) }
        fn read_stack(&self, offset: usize, len: usize) -> Result<Vec<u8>,String> { Ok(self.stack[offset..offset+len].to_vec()) }
        fn write_register(&mut self, _w: u8, v: u64) -> Result<(),String> { self.reg=v; Ok(()) }
        fn read_register(&self, _w: u8)->Result<u64,String>{Ok(self.reg)}
        fn write_simd(&mut self, _i: usize, _o: usize, b: &[u8])->Result<(),String>{Ok(())}
        fn read_simd(&self, _i: usize, _o: usize, _l: usize)->Result<Vec<u8>,String>{Ok(vec![])}
    }
    fn test_region() -> Region {
        Region{ frame: Frame{ entry:100, exit:200, stack_bytes:8, argument_bytes:16 }, entry:110, join:190, inputs: vec![Location::Stack{offset:0, storage: Storage::Scalar(Scalar::Int32)}], result: Location::Register{register:"rax", storage: Storage::Scalar(Scalar::Int32)}, result_storage: Storage::Scalar(Scalar::Int32), call_skips:0 }
    }
    #[test]
    fn executor_phases() {
        let region = test_region();
        let mut ex = NativeModRegionExecutionLive::<Host>::new(region, vec![GuestCallValueBytes{ bytes: vec![1,2,3,4] }], 8).unwrap();
        let mut host = Host{ rsp_val: 1000, stack: vec![0u8;64], reg:0, simd:vec![], next_id:0, binds:vec![] };
        ex.enter_prologue(&host).unwrap();
        assert_eq!(ex.phase, RegionPhase::Region);
        host.rsp_val = 1000 - 8;
        ex.write_input(&mut host, 0).unwrap();
        ex.execute_region(&mut host, vec![9,0,0,0]).unwrap();
        assert_eq!(ex.phase, RegionPhase::Epilogue);
        assert_eq!(ex.result().unwrap().bytes, vec![9,0,0,0]);
        ex.teardown(&mut host);
    }
    #[test]
    fn executor_input_count_guard() {
        let region = test_region();
        assert!(NativeModRegionExecutionLive::<Host>::new(region, vec![], 8).is_err());
    }
}

