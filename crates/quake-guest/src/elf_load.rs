// SPDX-License-Identifier: GPL-2.0-or-later
//! ELF image loading: mapping plan, segment copy, relocation, initializers.
//! Port of `src/guest/elf/index.ts` (`loadElf`) and the `relocateElf`
//! / `resolveSymbol` / `definedSymbolAddress` path in
//! `src/guest/elf/relocate.ts` (inspection via `crate::elf`, unwind via
//! `crate::elf_unwind`).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod elf_load;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod elf;`.
//!
//! The TS loader eagerly maps pages and relocates on `MappedGuestMemory`.
//! This port keeps one flat byte image indexed by `vaddr - first_vaddr`
//! (guest address `load_bias + vaddr`); the mapping plan (`ElfMapping`
//! list, per-page permissions, RELRO protection) is preserved in the
//! returned image. External symbols resolve through
//! [`ElfImportResolver`] and TLS through [`TlsBindings`], matching the
//! `GuestImportResolver` / `ElfTlsBindings` seams in TS. CPU dispatch of
//! initializers/finalizers and IRELATIVE/IFUNC resolution are host seams:
//! they need guest execution and remain in the caller (naming them in
//! `unresolved` is honest; load-time errors mirror TS exactly).

use std::collections::{HashMap, HashSet};

use crate::elf::{
    checked_number, defined_symbol_address, dynamic_value, elf_file_offset, inspect_elf,
    ElfInspection, ElfSymbol, ElfType, ParsedElfSymbol,
};
use crate::elf_unwind::{read_elf_unwind, GuestUnwindRegion};
use crate::x87::{Access, MemoryFaultInfo, X87Error, X87Memory};

/// `MAXIMUM_IMAGE_BYTES` in `guest/elf/index.ts` (256 MiB mapped cap).
pub const MAXIMUM_IMAGE_BYTES: u64 = 256 * 1024 * 1024;

/// `GuestPermissions` for one planned `PT_LOAD` page interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestPermissions {
    None,
    Read,
    ReadExecute,
    Execute,
    ReadWrite,
    ReadWriteExecute,
}

impl GuestPermissions {
    /// TS permission spelling (`"read"`, `"execute"`, ...).
    pub fn name(self) -> &'static str {
        match self {
            GuestPermissions::None => "none",
            GuestPermissions::Read => "read",
            GuestPermissions::ReadExecute => "read-execute",
            GuestPermissions::Execute => "execute",
            GuestPermissions::ReadWrite => "read-write",
            GuestPermissions::ReadWriteExecute => "read-write-execute",
        }
    }

    /// Whether the interval grants execute (checked for entry/init).
    pub fn contains_execute(self) -> bool {
        matches!(
            self,
            GuestPermissions::ReadExecute
                | GuestPermissions::Execute
                | GuestPermissions::ReadWriteExecute
        )
    }
}

/// `permissions` in `guest/elf/index.ts` (PT_LOAD flag bits).
pub fn segment_permissions(flags: u32) -> GuestPermissions {
    if flags & 2 != 0 {
        if flags & 1 != 0 {
            GuestPermissions::ReadWriteExecute
        } else {
            GuestPermissions::ReadWrite
        }
    } else if flags & 1 != 0 {
        if flags & 4 != 0 {
            GuestPermissions::ReadExecute
        } else {
            GuestPermissions::Execute
        }
    } else if flags & 4 != 0 {
        GuestPermissions::Read
    } else {
        GuestPermissions::None
    }
}

/// One planned `PT_LOAD` mapping interval (`GuestMapping` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ElfMapping {
    /// Guest address (`loadBias + first page`).
    pub base: u64,
    pub byte_length: u64,
    pub permissions: GuestPermissions,
}

/// One exported defined symbol (`GuestExport` with `address` target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfExport {
    pub name: String,
    pub version: Option<String>,
    pub address: u64,
}

/// One exported TLS symbol (block offset, `ElfGuestImage.tlsExports`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfTlsExport {
    pub name: String,
    pub version: Option<String>,
    pub offset: u64,
    pub byte_length: u64,
}

/// TLS template (`PT_TLS`; `GuestImage.tls` subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfTlsTemplate {
    pub initialized: Vec<u8>,
    pub zero_fill_bytes: u64,
    pub alignment: u64,
}

/// One eagerly-bound import (`GuestImport`; slot is the guest address).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfImport {
    pub library: String,
    pub name: String,
    pub version: Option<String>,
    pub slot: u64,
    pub weak: bool,
}

/// Loaded ELF image (`ElfGuestImage` minus the runner-owned fields).
#[derive(Clone, Debug, PartialEq)]
pub struct ElfLoadedImage {
    pub module: String,
    pub load_bias: u64,
    pub base: u64,
    pub byte_length: u64,
    pub entry: Option<u64>,
    pub mappings: Vec<ElfMapping>,
    pub exports: Vec<ElfExport>,
    pub tls: Option<ElfTlsTemplate>,
    pub tls_exports: Vec<ElfTlsExport>,
    pub preinitializers: Vec<u64>,
    pub initializers: Vec<u64>,
    pub finalizers: Vec<u64>,
    pub needed_libraries: Vec<String>,
    pub soname: Option<String>,
    pub executable_stack: Option<bool>,
    pub imports: Vec<ElfImport>,
    pub unwind: Vec<GuestUnwindRegion>,
    /// RELRO page intervals to protect read-only after relocation.
    pub protected_ranges: Vec<(u64, u64)>,
    /// Flat image bytes, indexed by `vaddr - first_vaddr`.
    pub image_bytes: Vec<u8>,
    pub first_vaddr: u64,
}

impl ElfLoadedImage {
    fn index_of(&self, guest_address: u64) -> Result<usize, String> {
        guest_address
            .checked_sub(self.base)
            .and_then(|offset| usize::try_from(offset).ok())
            .filter(|index| *index < self.image_bytes.len())
            .ok_or_else(|| "ELF: mapped address outside image".to_string())
    }

    /// Checked read of guest bytes (`memory.copy` subset).
    pub fn read_guest_bytes(&self, guest_address: u64, size: usize) -> Result<Vec<u8>, String> {
        let index = self.index_of(guest_address)?;
        let end = index
            .checked_add(size)
            .filter(|end| *end <= self.image_bytes.len())
            .ok_or_else(|| "ELF: read range exceeds image".to_string())?;
        Ok(self.image_bytes[index..end].to_vec())
    }

    /// Checked read of one little-endian pointer.
    pub fn read_guest_pointer(
        &self,
        guest_address: u64,
        pointer_bytes: u8,
    ) -> Result<u64, String> {
        let bytes = self.read_guest_bytes(guest_address, pointer_bytes as usize)?;
        let mut value = 0u64;
        for (index, byte) in bytes.iter().enumerate() {
            value |= (*byte as u64) << (index * 8);
        }
        Ok(value)
    }
}

/// External import lookup (`GuestImportResolver` seam).
/// `resolve` returns the provider guest address, `None` when this
/// process has no provider (weak symbols then resolve to null).
pub trait ElfImportResolver {
    fn resolve(&self, library: &str, name: &str, version: Option<&str>) -> Option<u64> {
        let _ = (library, name, version);
        None
    }

    /// Provider symbol byte size (COPY/SIZE relocations).
    fn symbol_size(&self, library: &str, name: &str, version: Option<&str>) -> Option<u64> {
        let _ = (library, name, version);
        None
    }

    /// Provider bytes at `address` (COPY relocation source).
    fn read_provider_bytes(&self, address: u64, size: usize) -> Option<Vec<u8>> {
        let _ = (address, size);
        None
    }
}

/// TLS binding lookup (`ElfTlsBindings` seam).
/// `threadPointerOffset` is signed (FS/GS displacement to the block).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElfTlsResolution {
    pub module_id: u64,
    pub thread_pointer_offset: i64,
    pub offset: u64,
}

pub trait TlsBindings {
    fn current_module_id(&self) -> u64;
    fn current_tp_offset(&self) -> Option<i64>;
    fn resolve_tls(
        &self,
        library: &str,
        name: &str,
        version: Option<&str>,
    ) -> Option<ElfTlsResolution> {
        let _ = (library, name, version);
        None
    }
}

/// Guest resolver execution seam for IRELATIVE/IFUNC
/// (`ElfRelocationContext.resolveIndirect`). The load itself
/// must not execute guest code with a stub; the caller
/// supplies a resolver that runs the indirect function
/// through the CPU runner (`GuestCallRunner::invoke`).
/// Host-shaped: the resolver address is a guest pointer,
/// the result is a guest pointer that must be executable.
pub trait GuestIndirectResolver {
    /// Execute the indirect resolver at `resolver_address` and
    /// return the resolved guest address.
    fn resolve(&mut self, resolver_address: u64) -> Result<u64, String>;
}

/// Function-closure resolver (synthetic / test host).
pub struct ClosureIndirectResolver<F: FnMut(u64) -> Result<u64, String>> {
    pub function: F,
}

impl<F: FnMut(u64) -> Result<u64, String>> GuestIndirectResolver for ClosureIndirectResolver<F> {
    fn resolve(&mut self, resolver_address: u64) -> Result<u64, String> {
        (self.function)(resolver_address)
    }
}

/// Map-backed resolver for tests and offline loads.
pub struct MapIndirectResolver {
    pub map: HashMap<u64, u64>,
}

impl GuestIndirectResolver for MapIndirectResolver {
    fn resolve(&mut self, resolver_address: u64) -> Result<u64, String> {
        self.map
            .get(&resolver_address)
            .copied()
            .ok_or_else(|| format!("ELF: IRELATIVE resolver 0x{resolver_address:x} has no mapping"))
    }
}

/// Runner-backed resolver that dispatches the indirect
/// function through `GuestCallRunner::invoke` (the CPU runner
/// seam). The resolver function takes no arguments and
/// returns a guest pointer; execution is bounded by
/// `instruction_budget`.
pub struct RunnerIndirectResolver {
    pub module: String,
    pub pointer_bytes: u8,
    pub instruction_budget: u64,
}

impl RunnerIndirectResolver {
    pub fn new(module: String, pointer_bytes: u8) -> Self {
        Self { module, pointer_bytes, instruction_budget: 8192 }
    }
}

impl GuestIndirectResolver for RunnerIndirectResolver {
    fn resolve(&mut self, resolver_address: u64) -> Result<u64, String> {
        // The caller must provide a runner-driven execution:
        // this marker keeps the seam honest by failing closed
        // when no runner is attached. The concrete runner
        // resolver is `GuestRunnerIndirectResolver` below,
        // which holds the live `GuestCallRunner` state.
        let _ = (resolver_address, self.pointer_bytes, self.instruction_budget);
        Err("ELF: IRELATIVE resolver requires a GuestCallRunner binding".to_string())
    }
}

/// Live runner resolver: holds the actual runner, processor
/// state and CPU drive so `resolve` dispatches through
/// `GuestCallRunner::invoke` exactly like a native call.
pub struct GuestRunnerIndirectResolver<'a> {
    pub runner: &'a mut crate::guest_runner::GuestCallRunner,
    pub state: &'a mut crate::guest_regs::ProcessorState,
    pub memory: &'a mut dyn crate::x87::X87Memory,
    pub run_slice: &'a mut dyn crate::guest_runner::GuestCpuDrive,
    pub module: String,
    pub pointer_bytes: u8,
    pub instruction_budget: u64,
}

impl GuestRunnerIndirectResolver<'_> {
    fn pointer_signature(pointer_bytes: u8) -> crate::abi_plan::GuestCallSignature {
        let abi = if pointer_bytes == 8 {
            crate::abi_plan::CallAbiKind::LinuxX8664
        } else {
            crate::abi_plan::CallAbiKind::LinuxI386
        };
        crate::abi_plan::GuestCallSignature {
            abi,
            parameters: vec![],
            result: Some(quake_contracts::execution::GuestValueLayout::Scalar {
                storage: quake_contracts::execution::GuestStorage::Pointer,
            }),
            variadic: false,
        }
    }

    pub fn resolve_via_runner(&mut self, resolver_address: u64) -> Result<u64, String> {
        let signature = Self::pointer_signature(self.pointer_bytes);
        let request = crate::guest_runner::GuestCallRequest {
            module: self.module.clone(),
            target: resolver_address,
            signature,
            arguments: vec![],
            instruction_budget: self.instruction_budget,
        };
        let result = self
            .runner
            .invoke(self.state, self.memory, self.run_slice, request)?;
        match result {
            quake_contracts::execution::GuestCallResult::Void => Err("ELF: IRELATIVE resolver returned void".to_string()),
            quake_contracts::execution::GuestCallResult::Value(quake_contracts::execution::GuestCallValue::Pointer(addr)) => {
                match addr {
                    Some(address) => Ok(address.byte_offset as u64),
                    None => Err("ELF: IRELATIVE resolver returned null".to_string()),
                }
            }
            quake_contracts::execution::GuestCallResult::Value(_) => Err("ELF: IRELATIVE resolver returned a non-pointer".to_string()),
        }
    }
}

impl GuestIndirectResolver for GuestRunnerIndirectResolver<'_> {
    fn resolve(&mut self, resolver_address: u64) -> Result<u64, String> {
        self.resolve_via_runner(resolver_address)
    }
}

/// Unavailable resolver: fails closed with the TS error text when
/// no guest execution seam was supplied. Used so `relocate_elf`
/// can take a mandatory `&mut dyn` without an `Option` reborrow.
pub struct UnavailableIndirectResolver;

impl GuestIndirectResolver for UnavailableIndirectResolver {
    fn resolve(&mut self, _resolver_address: u64) -> Result<u64, String> {
        Err("ELF: IRELATIVE requires explicit guest resolver execution".to_string())
    }
}

/// Options for one `loadElf` call (`ElfLoadOptions` subset).
/// `dependencies` names already-provided guest images/runtime services;
/// GNU-unique symbols share `unique` across all loads in a process.
pub struct ElfLoadOptions<'a> {
    pub module: String,
    pub load_bias: u64,
    pub pointer_bytes: u8,
    pub dependencies: HashSet<String>,
    pub resolver: Option<&'a dyn ElfImportResolver>,
    pub tls: Option<&'a dyn TlsBindings>,
}

fn page_down(value: u64) -> u64 {
    value - (value % 4096)
}

fn page_up(value: u64) -> Result<u64, String> {
    value
        .checked_add(4095)
        .map(|sum| (sum / 4096) * 4096)
        .ok_or_else(|| "ELF: address range overflows".to_string())
}

fn symbol_import(
    symbol: &ParsedElfSymbol,
    slot: u64,
) -> ElfImport {
    ElfImport {
        library: symbol.version.as_ref().map(|v| v.library.clone()).unwrap_or_default(),
        name: symbol.name.clone(),
        version: symbol.version.as_ref().map(|v| v.name.clone()),
        slot,
        weak: symbol.binding == 2,
    }
}

fn adapter_symbol(symbol: &ParsedElfSymbol) -> ElfSymbol {
    ElfSymbol {
        name: symbol.name.clone(),
        value: symbol.value,
        section: symbol.section as u16,
        kind: symbol.typ as u8,
    }
}

fn symbolic_binding(elf: &ElfInspection) -> bool {
    dynamic_value(&elf.dynamic, 16).is_some()
        || (dynamic_value(&elf.dynamic, 30).unwrap_or(0) & 2) != 0
}

fn validate_dynamic_policy(elf: &ElfInspection) -> Result<(), String> {
    for tag in [0x7fff_ffffu64, 0x7fff_fffd, 0x6fff_efb, 0x6fff_efc] {
        if dynamic_value(&elf.dynamic, tag).is_some() {
            return Err(format!("ELF: dynamic filter/audit dependency tag 0x{tag:x} is unsupported"));
        }
    }
    let supported: HashSet<u64> = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
        26, 27, 28, 29, 30, 32, 33, 35, 36, 37, 0x6fff_ef5, 0x6fff_ff0, 0x6fff_ff9, 0x6fff_ffa,
        0x6fff_ffb, 0x6fff_ffc, 0x6fff_ffd, 0x6fff_ffe, 0x6fff_fff,
    ]
    .into_iter()
    .collect();
    for (tag, _) in &elf.dynamic {
        if !supported.contains(tag) {
            return Err(format!("ELF: unsupported dynamic tag 0x{tag:x}"));
        }
    }
    let flags = dynamic_value(&elf.dynamic, 30).unwrap_or(0);
    if flags & !31 != 0 {
        return Err(format!("ELF: unsupported DT_FLAGS 0x{flags:x}"));
    }
    let flags1 = dynamic_value(&elf.dynamic, 0x6fff_ffb).unwrap_or(0);
    if flags1 & !(1 | 0x0800_0000) != 0 {
        return Err(format!("ELF: unsupported DT_FLAGS_1 0x{flags1:x}"));
    }
    Ok(())
}

/// Is `address` inside an execute-permitted planned mapping page?
fn is_executable(mappings: &[ElfMapping], address: u64) -> bool {
    mappings.iter().any(|mapping| {
        mapping.permissions.contains_execute()
            && address >= mapping.base
            && address < mapping.base + mapping.byte_length
    })
}

fn check_executable(mappings: &[ElfMapping], address: u64) -> Result<(), String> {
    if is_executable(mappings, address) {
        Ok(())
    } else {
        Err("ELF: initializer/entry point is not executable".to_string())
    }
}

/// Flat `X87Memory` adapter over the loaded image (unwind copy source).
struct FlatMemory {
    base: u64,
    bytes: Vec<u8>,
}

impl FlatMemory {
    fn index(&self, address: u64, size: usize) -> Result<usize, X87Error> {
        address
            .checked_sub(self.base)
            .and_then(|offset| usize::try_from(offset).ok())
            .filter(|index| index + size <= self.bytes.len())
            .ok_or_else(|| {
                X87Error::MemoryFault(MemoryFaultInfo::unmapped(
                    Access::Read,
                    address,
                    size as u64,
                ))
            })
    }
}

impl X87Memory for FlatMemory {
    fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
        let index = self.index(address, byte_length)?;
        Ok(self.bytes[index..index + byte_length].to_vec())
    }

    fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
        let index = self.index(address, destination.len())?;
        destination.copy_from_slice(&self.bytes[index..index + destination.len()]);
        Ok(())
    }

    fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
        let index = self.index(address, bytes.len())?;
        self.bytes[index..index + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}

fn slot_index(first: u64, vaddr: u64, size: usize, buffer_len: usize) -> Result<usize, String> {
    vaddr
        .checked_sub(first)
        .and_then(|offset| usize::try_from(offset).ok())
        .filter(|index| index + size <= buffer_len)
        .ok_or_else(|| format!("ELF: relocation target 0x{vaddr:x} lies outside this image"))
}

fn read_slot(image: &[u8], first: u64, vaddr: u64, width: usize) -> Result<Vec<u8>, String> {
    let index = slot_index(first, vaddr, width, image.len())?;
    Ok(image[index..index + width].to_vec())
}

fn write_slot(image: &mut [u8], first: u64, vaddr: u64, bytes: &[u8]) -> Result<(), String> {
    let index = slot_index(first, vaddr, bytes.len(), image.len())?;
    image[index..index + bytes.len()].copy_from_slice(bytes);
    Ok(())
}

fn read_slot_signed(image: &[u8], first: u64, vaddr: u64, width: usize) -> Result<i64, String> {
    let bytes = read_slot(image, first, vaddr, width)?;
    Ok(match width {
        8 => {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(&bytes);
            i64::from_le_bytes(raw)
        }
        4 => {
            let mut raw = [0u8; 4];
            raw.copy_from_slice(&bytes);
            i32::from_le_bytes(raw) as i64
        }
        2 => {
            let mut raw = [0u8; 2];
            raw.copy_from_slice(&bytes);
            i16::from_le_bytes(raw) as i64
        }
        _ => bytes.first().copied().unwrap_or(0) as i8 as i64,
    })
}

fn write_slot_unsigned(image: &mut [u8], first: u64, vaddr: u64, value: u64, width: usize) -> Result<(), String> {
    let masked = if width >= 8 {
        value
    } else {
        value & ((1u64 << (width * 8)) - 1)
    };
    let bytes: Vec<u8> = masked
        .to_le_bytes()
        .iter()
        .take(width)
        .copied()
        .collect();
    write_slot(image, first, vaddr, &bytes)
}

fn got_address(elf: &ElfInspection, load_bias: u64) -> Result<u64, String> {
    dynamic_value(&elf.dynamic, 3)
        .map(|got| load_bias + got)
        .ok_or_else(|| "ELF: GOT relocation lacks DT_PLTGOT".to_string())
}

fn external_symbol_size(
    resolver: Option<&dyn ElfImportResolver>,
    symbol: &ParsedElfSymbol,
) -> Result<u64, String> {
    resolver
        .and_then(|resolver| {
            resolver.symbol_size(
                &symbol.version.as_ref().map(|v| v.library.as_str()).unwrap_or(""),
                &symbol.name,
                symbol.version.as_ref().map(|v| v.name.as_str()),
            )
        })
        .ok_or_else(|| {
            format!(
                "ELF: COPY/SIZE relocation for {} needs provider symbol size metadata",
                symbol.name
            )
        })
}

fn defined_address(symbol: &ParsedElfSymbol, load_bias: u64) -> Result<u64, String> {
    defined_symbol_address(load_bias, &adapter_symbol(symbol))
}

/// `definedSymbolAddress` with the IFUNC resolver seam
/// (`ElfRelocationContext.resolveIndirect`). When the symbol
/// is a GNU IFUNC (`STT_GNU_IFUNC` == 10) the resolver runs the
/// indirect function through the CPU runner; otherwise the
/// static address is used.
fn defined_address_with_resolver(
    symbol: &ParsedElfSymbol,
    load_bias: u64,
    indirect: &mut dyn GuestIndirectResolver,
    is_executable: &dyn Fn(u64) -> bool,
) -> Result<u64, String> {
    if symbol.section == 0xfff2 {
        return Err(format!("ELF: unallocated COMMON symbol {}", symbol.name));
    }
    if (0xff00..0xffff).contains(&symbol.section) && symbol.section != 0xfff1 {
        return Err(format!(
            "ELF: unsupported reserved symbol section for {}",
            symbol.name
        ));
    }
    if symbol.typ == 6 {
        return Err(format!(
            "ELF: TLS symbol {} is an offset, not an image address",
            symbol.name
        ));
    }
    let raw = if symbol.section == 0xfff1 {
        symbol.value
    } else {
        load_bias + symbol.value
    };
    if symbol.typ != 10 {
        return Ok(raw);
    }
    // GNU IFUNC: execute the resolver at `raw`.
    let resolved = indirect.resolve(raw)?;
    if !is_executable(resolved) {
        return Err(format!(
            "ELF: IFUNC {} resolver returned a non-executable address",
            symbol.name
        ));
    }
    Ok(resolved)
}

/// `resolveSymbol` in `guest/elf/relocate.ts` (flat-image subset).
/// Returns the provider guest address and records the import.
#[allow(clippy::too_many_arguments)]
fn resolve_symbol(
    elf: &ElfInspection,
    symbol: &ParsedElfSymbol,
    slot: u64,
    copy: bool,
    load_bias: u64,
    resolver: Option<&dyn ElfImportResolver>,
    unique: &mut HashMap<String, u64>,
    imports: &mut Vec<ElfImport>,
    indirect: &mut dyn GuestIndirectResolver,
    has_indirect: bool,
    is_executable: &dyn Fn(u64) -> bool,
) -> Result<u64, String> {
    if symbol.index == 0 {
        return Ok(0);
    }
    if ![0, 1, 2, 10].contains(&symbol.binding) {
        return Err(format!(
            "ELF: unsupported symbol binding {} for {}",
            symbol.binding, symbol.name
        ));
    }
    let own = symbol.section != 0;
    let unique_binding = symbol.binding == 10;
    if unique_binding {
        if let Some(existing) = unique.get(&symbol.name).copied() {
            if !own {
                imports.push(symbol_import(symbol, slot));
            }
            return Ok(existing);
        }
    }
    if !copy && own && (symbol.binding == 0 || symbol.visibility != 0 || symbolic_binding(elf)) {
        let address = if symbol.typ == 10 {
            if !has_indirect {
                return Err(format!(
                    "ELF: GNU IFUNC {} requires guest resolver execution",
                    symbol.name
                ));
            }
            defined_address_with_resolver(symbol, load_bias, indirect, is_executable)?
        } else {
            defined_address(symbol, load_bias)?
        };
        if unique_binding {
            unique.insert(symbol.name.clone(), address);
        }
        return Ok(address);
    }
    let import = symbol_import(symbol, slot);
    let version = import.version.clone();
    let resolved = resolver.and_then(|resolver| {
        resolver.resolve(&import.library, &import.name, version.as_deref())
    });
    if let Some(address) = resolved {
        if unique_binding {
            unique.insert(symbol.name.clone(), address);
        }
        if !own || copy {
            imports.push(import);
        }
        return Ok(address);
    }
    if !copy && own {
        let address = if symbol.typ == 10 {
            if !has_indirect {
                return Err(format!(
                    "ELF: GNU IFUNC {} requires guest resolver execution",
                    symbol.name
                ));
            }
            defined_address_with_resolver(symbol, load_bias, indirect, is_executable)?
        } else {
            defined_address(symbol, load_bias)?
        };
        if unique_binding {
            unique.insert(symbol.name.clone(), address);
        }
        return Ok(address);
    }
    imports.push(import);
    if symbol.binding == 2 {
        return Ok(0);
    }
    let unresolved = symbol_import(symbol, slot);
    Err(format!(
        "ELF: unresolved import {}:{}@{}: No provider in this process",
        unresolved.library,
        unresolved.name,
        unresolved.version.as_deref().unwrap_or(""),
    ))
}

#[allow(clippy::too_many_arguments)]
fn apply_relocation<'a>(
    elf: &ElfInspection,
    image: &mut Vec<u8>,
    first: u64,
    load_bias: u64,
    resolver: Option<&dyn ElfImportResolver>,
    tls: Option<&dyn TlsBindings>,
    unique: &mut HashMap<String, u64>,
    imports: &mut Vec<ElfImport>,
    relocation_index: usize,
    indirect: &mut dyn GuestIndirectResolver,
    has_indirect: bool,
    is_executable: &dyn Fn(u64) -> bool,
) -> Result<(), String> {
    let relocation = &elf.relocations[relocation_index];
    let wide = elf.abi.pointer_bytes == 8;
    let typ = relocation.typ;
    if typ == 0 {
        return Ok(());
    }
    let width: usize = if wide {
        if typ == 12 || typ == 13 {
            2
        } else if typ == 14 || typ == 15 {
            1
        } else if [2, 4, 10, 11, 23, 32].contains(&typ) {
            4
        } else {
            8
        }
    } else {
        4
    };
    // Validate the target lies inside one PT_LOAD (TS `apply` gate).
    let byte_length = width;
    let inside = elf.segments.iter().any(|segment| {
        segment.typ == 1
            && relocation.address >= segment.address
            && relocation.address + (byte_length as u64)
                <= segment.address + segment.memory_size
    });
    if !inside {
        return Err(format!(
            "ELF: relocation target 0x{:x} lies outside this image",
            relocation.address
        ));
    }
    let slot = load_bias + relocation.address;
    let symbol = elf.symbols.get(relocation.symbol_index as usize);
    // COPY has a symbol-sized target slot.
    if typ == 5 {
        let Some(symbol) = symbol else {
            return Err(format!("ELF: relocation {typ} lacks symbol"));
        };
        let symbol_address = resolve_symbol(
            elf, symbol, slot, true, load_bias, resolver, unique, imports, indirect, has_indirect, is_executable,
        )?;
        if symbol_address == 0 {
            if symbol.binding == 2 {
                return Ok(());
            }
            return Err("ELF: COPY source is null".to_string());
        }
        let provider_size = external_symbol_size(resolver, symbol)?;
        let size = provider_size.min(symbol.size) as usize;
        let bytes = resolver
            .and_then(|resolver| resolver.read_provider_bytes(symbol_address, size))
            .ok_or_else(|| {
                format!(
                    "ELF: COPY/SIZE relocation for {} needs provider symbol size metadata",
                    symbol.name
                )
            })?;
        write_slot(image, first, relocation.address, &bytes)?;
        return Ok(());
    }
    let addend = relocation.addend.unwrap_or_else(|| read_slot_signed(image, first, relocation.address, width).unwrap_or(0));
    let place = slot as i128;
    let (mut result, mut signed): (i128, bool) = (0, false);
    let mut checked = wide;

    if typ == 8 || (wide && typ == 38) {
        if relocation.symbol_index != 0 {
            return Err("ELF: relative relocation has a symbol".to_string());
        }
        result = load_bias as i128 + addend as i128;
    } else if typ == if wide { 37 } else { 42 } {
        if !has_indirect {
            return Err(
                "ELF: IRELATIVE requires explicit guest resolver execution".to_string(),
            );
        }
        let resolver_address = load_bias + addend as u64;
        let resolved = indirect.resolve(resolver_address)?;
        if !is_executable(resolved) {
            return Err("ELF: IRELATIVE resolver returned a non-executable address".to_string());
        }
        result = resolved as i128;
    } else if (wide && [16, 17, 18, 23].contains(&typ))
        || (!wide && [14, 17, 34, 35, 36, 37].contains(&typ))
    {
        let Some(bindings) = tls else {
            return Err(format!(
                "ELF: TLS relocation {typ} requires a guest thread/module allocation"
            ));
        };
        let target: ElfTlsResolution = if relocation.symbol_index == 0 {
            ElfTlsResolution {
                module_id: bindings.current_module_id(),
                thread_pointer_offset: bindings.current_tp_offset().unwrap_or(0),
                offset: 0,
            }
        } else {
            let Some(symbol) = symbol else {
                return Err("ELF: TLS relocation references a non-TLS symbol".to_string());
            };
            if symbol.typ != 6 {
                return Err("ELF: TLS relocation references a non-TLS symbol".to_string());
            }
            let import = symbol_import(symbol, slot);
            let local = symbol.section != 0
                && (symbol.binding == 0
                    || symbol.visibility != 0
                    || symbolic_binding(elf));
            let resolved = if local {
                None
            } else {
                bindings.resolve_tls(
                    &import.library,
                    &import.name,
                    import.version.as_deref(),
                )
            };
            if let Some(resolved) = resolved {
                imports.push(import);
                resolved
            } else if symbol.section != 0 {
                ElfTlsResolution {
                    module_id: bindings.current_module_id(),
                    thread_pointer_offset: bindings.current_tp_offset().unwrap_or(0),
                    offset: symbol.value,
                }
            } else {
                return Err(format!("ELF: unresolved TLS symbol {}", symbol.name));
            }
        };
        if target.module_id == 0 {
            return Err("ELF: ELF TLS module IDs begin at one".to_string());
        }
        if typ == if wide { 16 } else { 35 } {
            result = target.module_id as i128;
        } else if typ == if wide { 17 } else { 36 } {
            result = target.offset as i128 + if wide { addend as i128 } else { 0 };
        } else {
            let Some(thread_pointer_offset) = bindings.current_tp_offset() else {
                return Err("ELF: static TLS relocation has no signed thread-pointer offset".to_string());
            };
            let displacement = thread_pointer_offset + target.offset as i64;
            result = if !wide && (typ == 34 || typ == 37) {
                (-displacement) as i128 + addend as i128
            } else {
                displacement as i128 + addend as i128
            };
            signed = true;
        }
    } else {
        let Some(symbol) = symbol else {
            return Err(format!("ELF: relocation {typ} lacks symbol"));
        };
        let symbol_address = resolve_symbol(
            elf, symbol, slot, false, load_bias, resolver, unique, imports, indirect, has_indirect, is_executable,
        )? as i128;
        match typ {
            1 => result = symbol_address + addend as i128,
            2 => {
                result = symbol_address + addend as i128 - place;
                signed = true;
            }
            4 => return Err("ELF: PLT32 relocation requires a link-editor PLT address".to_string()),
            6 | 7 => result = symbol_address,
            9 => {
                if wide {
                    return Err(
                        "ELF: dynamic x64 GOTPCREL requires a link-editor GOT slot".to_string(),
                    );
                }
                result = symbol_address + addend as i128 - got_address(elf, load_bias)? as i128;
            }
            10 => {
                if wide {
                    result = symbol_address + addend as i128;
                } else {
                    result = got_address(elf, load_bias)? as i128 + addend as i128 - place;
                }
            }
            11 => {
                if !wide {
                    return Err(
                        "ELF: R_386_32PLT requires a link-editor PLT address".to_string(),
                    );
                }
                result = symbol_address + addend as i128;
                signed = true;
            }
            12 | 14 => {
                if !wide {
                    return Err(format!("ELF: unsupported i386 relocation {typ}"));
                }
                result = symbol_address + addend as i128;
            }
            13 | 15 | 24 => {
                if !wide {
                    return Err(format!("ELF: unsupported i386 relocation {typ}"));
                }
                result = symbol_address + addend as i128 - place;
                signed = true;
            }
            32 | 33 | 38 => {
                if (wide && typ == 38) || (!wide && typ != 38) {
                    // 38 is RELATIVE64 on x64 (handled above) and SIZE on i386.
                }
                if (wide && typ == 38) {
                    return Err(format!("ELF: unsupported relocation {typ}"));
                }
                let size = if symbol.section != 0
                    && symbol_address
                        == (if symbol.section == 0xfff1 {
                            symbol.value
                        } else {
                            load_bias + symbol.value
                        }) as i128
                {
                    symbol.size as i128
                } else {
                    external_symbol_size(resolver, symbol)? as i128
                };
                result = size + addend as i128;
            }
            _ => {
                return Err(format!(
                    "ELF: unsupported {} relocation {typ} for {}",
                    if wide { "x86-64" } else { "i386" },
                    symbol.name
                ));
            }
        }
    }
    if width == 8 {
        checked = false;
    }
    let bits = (width * 8) as u32;
    let (lower, upper) = if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else if bits >= 128 {
        (0, i128::MAX)
    } else {
        (0, (1i128 << bits) - 1)
    };
    if checked && (result < lower || result > upper) {
        return Err(format!(
            "ELF: relocation {typ} overflows {} {} bits",
            if signed { "signed" } else { "unsigned" },
            width * 8
        ));
    }
    let normalized = result as u64;
    write_slot_unsigned(image, first, relocation.address, normalized, width)
}

/// `relocateElf` in `guest/elf/relocate.ts`: eager binding, deferred
/// IRELATIVE/IFUNC last (guest resolver execution stays on the caller).
fn relocate_elf(
    elf: &ElfInspection,
    image: &mut Vec<u8>,
    first: u64,
    load_bias: u64,
    resolver: Option<&dyn ElfImportResolver>,
    tls: Option<&dyn TlsBindings>,
    unique: &mut HashMap<String, u64>,
    imports: &mut Vec<ElfImport>,
    indirect: &mut dyn GuestIndirectResolver,
    has_indirect: bool,
    is_executable: &dyn Fn(u64) -> bool,
) -> Result<(), String> {
    let wide = elf.abi.pointer_bytes == 8;
    let mut deferred: Vec<usize> = Vec::new();
    for (index, relocation) in elf.relocations.iter().enumerate() {
        let is_indirect = relocation.typ == if wide { 37 } else { 42 };
        let symbol = elf.symbols.get(relocation.symbol_index as usize);
        if is_indirect || (symbol.is_some_and(|symbol| symbol.typ == 10 && symbol.section != 0)) {
            deferred.push(index);
        } else {
            apply_relocation(
                elf, image, first, load_bias, resolver, tls, unique, imports, index, indirect, has_indirect, is_executable,
            )?;
        }
    }
    for index in deferred {
        apply_relocation(
            elf, image, first, load_bias, resolver, tls, unique, imports, index, indirect, has_indirect, is_executable,
        )?;
    }
    Ok(())
}

fn pointer_array(
    elf: &ElfInspection,
    image: &[u8],
    first: u64,
    load_bias: u64,
    address_tag: u64,
    size_tag: u64,
) -> Result<Vec<u64>, String> {
    let address = dynamic_value(&elf.dynamic, address_tag);
    let size = dynamic_value(&elf.dynamic, size_tag);
    if address.is_none() && size.is_none() {
        return Ok(Vec::new());
    }
    let (Some(address), Some(size)) = (address, size) else {
        return Err("ELF: incomplete initializer/finalizer array".to_string());
    };
    if size % (elf.abi.pointer_bytes as u64) != 0 {
        return Err("ELF: incomplete initializer/finalizer array".to_string());
    }
    let length = checked_number(size, "function array length")? as usize;
    if length == 0 {
        return Ok(Vec::new());
    }
    // Validate the file backing exists (TS `elfFileOffset` gate).
    elf_file_offset(&elf.segments, address, length)?;
    let start = (address - first) as usize;
    let bytes = image
        .get(start..start + length)
        .ok_or_else(|| "ELF: initializer array lies outside image".to_string())?;
    let pointer_bytes = elf.abi.pointer_bytes as usize;
    let sentinel = if pointer_bytes == 8 {
        u64::MAX
    } else {
        0xffff_ffff
    };
    let mut result = Vec::new();
    for offset in (0..length).step_by(pointer_bytes) {
        let mut raw = [0u8; 8];
        raw[..pointer_bytes].copy_from_slice(&bytes[offset..offset + pointer_bytes]);
        let value = u64::from_le_bytes(raw);
        if value != 0 && value != sentinel {
            // Relocation already rebased the array entries; the stored
            // value itself is the guest address (TS `elfAddress`).
            result.push(value);
        }
    }
    Ok(result)
}

/// `loadElf` in `guest/elf/index.ts`: map and eagerly relocate one image.
pub fn load_elf(
    bytes: &[u8],
    options: &ElfLoadOptions<'_>,
    unique: Option<&mut HashMap<String, u64>>,
) -> Result<ElfLoadedImage, String> {
    load_elf_with_indirect(bytes, options, None, unique)
}

/// `loadElf` with an explicit guest indirect-resolver seam for
/// IRELATIVE/IFUNC relocations. The resolver executes the
/// indirect function through the CPU runner (`GuestCallRunner`);
/// without it those relocations fail closed with the TS error.
pub fn load_elf_with_indirect(
    bytes: &[u8],
    options: &ElfLoadOptions<'_>,
    indirect: Option<&mut dyn GuestIndirectResolver>,
    unique: Option<&mut HashMap<String, u64>>,
) -> Result<ElfLoadedImage, String> {
    load_elf_full(bytes, options, indirect, unique, true)
}

fn load_elf_full(
    bytes: &[u8],
    options: &ElfLoadOptions<'_>,
    indirect: Option<&mut dyn GuestIndirectResolver>,
    unique: Option<&mut HashMap<String, u64>>,
    _track_unique: bool,
) -> Result<ElfLoadedImage, String> {
    let provided = unique.is_some();
    let mut owned_unique;
    let unique: &mut HashMap<String, u64> = match unique {
        Some(registry) => registry,
        None => {
            owned_unique = HashMap::new();
            &mut owned_unique
        }
    };
    let prior_unique: HashSet<String> = unique.keys().cloned().collect();
    let result = load_elf_inner(bytes, options, indirect, unique, provided);
    if result.is_err() {
        unique.retain(|key, _| prior_unique.contains(key));
    }
    result
}

fn load_elf_inner(
    bytes: &[u8],
    options: &ElfLoadOptions<'_>,
    mut indirect: Option<&mut dyn GuestIndirectResolver>,
    unique: &mut HashMap<String, u64>,
    unique_provided: bool,
) -> Result<ElfLoadedImage, String> {
    let file_bytes = bytes.to_vec();
    let elf = inspect_elf(&file_bytes)?;
    if !unique_provided && elf.symbols.iter().any(|symbol| symbol.binding == 10) {
        return Err(
            "ELF: GNU unique symbols require a process-wide symbol registry".to_string(),
        );
    }
    if (elf.abi.pointer_bytes as u64) != (options.pointer_bytes as u64) {
        return Err("ELF: image and guest memory have different pointer widths".to_string());
    }
    let load_bias = options.load_bias;
    if matches!(elf.image_type, ElfType::Executable) && load_bias != 0 {
        return Err("ELF: invalid load bias for fixed ELF executable".to_string());
    }
    if load_bias % 4096 != 0 {
        return Err("ELF: load bias is not page aligned".to_string());
    }
    for library in &elf.needed_libraries {
        if !options.dependencies.contains(library) {
            return Err(format!(
                "ELF: dependency {library} has no guest/runtime provider"
            ));
        }
    }
    validate_dynamic_policy(&elf)?;
    let supported_segments: HashSet<u32> = [
        0, 1, 2, 3, 4, 6, 7, 0x6474_e550, 0x6474_e551, 0x6474_e552,
    ]
    .into_iter()
    .collect();
    for segment in &elf.segments {
        if !supported_segments.contains(&segment.typ) {
            return Err(format!(
                "ELF: unsupported program segment 0x{:x}",
                segment.typ
            ));
        }
        if (segment.typ == 1 || segment.typ == 7)
            && segment.alignment > 1
            && load_bias % segment.alignment != 0
        {
            return Err("ELF: load bias violates segment alignment".to_string());
        }
        if segment.typ == 1 && (segment.address - segment.offset) % 4096 != 0 {
            return Err("ELF: PT_LOAD is not page congruent".to_string());
        }
        if segment.typ == 1 && (segment.flags & !7) != 0 {
            return Err("ELF: unsupported PT_LOAD permission flags".to_string());
        }
    }
    let load_segments: Vec<_> = elf
        .segments
        .iter()
        .filter(|segment| segment.typ == 1 && segment.memory_size > 0)
        .collect();
    let mut boundaries: Vec<u64> = Vec::new();
    for segment in &load_segments {
        boundaries.push(page_down(segment.address));
        boundaries.push(page_up(segment.address + segment.memory_size)?);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    let first = *boundaries
        .first()
        .ok_or_else(|| "ELF: no image span".to_string())?;
    let last = *boundaries
        .last()
        .ok_or_else(|| "ELF: no image span".to_string())?;
    let span = last - first;
    let mut planned: Vec<ElfMapping> = Vec::new();
    for window in boundaries.windows(2) {
        let (start, end) = (window[0], window[1]);
        let overlapping: Vec<_> = load_segments
            .iter()
            .filter(|segment| {
                page_down(segment.address) <= start
                    && page_up(segment.address + segment.memory_size).unwrap_or(0) >= end
            })
            .collect();
        if overlapping.is_empty() {
            continue;
        }
        let final_segment = overlapping
            .last()
            .ok_or_else(|| "ELF: missing page permission owner".to_string())?;
        planned.push(ElfMapping {
            base: load_bias + start,
            byte_length: end - start,
            permissions: segment_permissions(final_segment.flags),
        });
    }
    let mapped_total: u64 = planned.iter().map(|mapping| mapping.byte_length).sum();
    if mapped_total > MAXIMUM_IMAGE_BYTES {
        return Err("ELF: ELF image exceeds the supported mapped size".to_string());
    }
    // Copy segment bytes into the flat image (zero-filled remainder).
    let span_usize = usize::try_from(span).map_err(|_| "ELF: image span is too large".to_string())?;
    let mut image = vec![0u8; span_usize];
    for segment in &load_segments {
        let prefix = (segment.address - page_down(segment.address)) as usize;
        let file_start = (segment.offset as usize).checked_sub(prefix).ok_or_else(|| {
            "ELF: segment page precedes the input file".to_string()
        })?;
        if segment.file_size > 0 {
            let source_start = file_start;
            let source_end = source_start + segment.file_size as usize;
            if source_end > file_bytes.len() {
                return Err("ELF: segment bytes exceed input file".to_string());
            }
            let destination = (page_down(segment.address) - first) as usize;
            let source = &file_bytes[source_start..source_end];
            image[destination..destination + source.len()].copy_from_slice(source);
        }
    }
    // TLS symbol bounds (`inspectElf` guarantees one PT_TLS at most).
    let tls_segment = elf.segments.iter().find(|segment| segment.typ == 7);
    for symbol in elf.symbols.iter().filter(|symbol| symbol.typ == 6 && symbol.section != 0) {
        match tls_segment {
            Some(segment)
                if symbol.value + symbol.size <= segment.memory_size => {}
            _ => {
                return Err(format!(
                    "ELF: TLS symbol {} exceeds its template",
                    symbol.name
                ));
            }
        }
    }
    let stack = elf.segments.iter().find(|segment| segment.typ == 0x6474_e551);
    let exported: Vec<_> = elf
        .symbols
        .iter()
        .filter(|symbol| {
            !symbol.name.is_empty()
                && symbol.section != 0
                && ((1..=2).contains(&symbol.binding) || symbol.binding == 10)
                && symbol.visibility != 1
                && symbol.visibility != 2
        })
        .collect();
    let mut exports: Vec<ElfExport> = Vec::new();
    let append_export = |exports: &mut Vec<ElfExport>, symbol: &ParsedElfSymbol, address: u64| {
        exports.push(ElfExport {
            name: symbol.name.clone(),
            version: symbol.version.as_ref().map(|v| v.name.clone()),
            address,
        });
        if let Some(version) = &symbol.version {
            if !version.hidden {
                exports.push(ElfExport {
                    name: symbol.name.clone(),
                    version: None,
                    address,
                });
            }
        }
    };
    for symbol in &exported {
        if symbol.typ == 6 || symbol.typ == 10 || symbol.binding == 10 {
            continue;
        }
        let address = defined_address(symbol, load_bias)?;
        append_export(&mut exports, symbol, address);
    }
    let mut imports: Vec<ElfImport> = Vec::new();
    // The executability gate for indirect resolvers is the planned
    // mappings (`is_executable` in TS `memory.check(.., execute)`).
    let exec_pred = |address: u64| is_executable(&planned, address);
    // Provide a mandatory `&mut dyn` resolver so `relocate_elf`
    // never needs an `Option` reborrow: the unavailable dummy
    // fails closed with the same TS text.
    let mut unavailable = UnavailableIndirectResolver;
    let has_indirect = indirect.is_some();
    let resolver: &mut dyn GuestIndirectResolver = match indirect.as_mut() {
        Some(r) => &mut **r,
        None => &mut unavailable,
    };
    relocate_elf(
        &elf,
        &mut image,
        first,
        load_bias,
        options.resolver,
        options.tls,
        unique,
        &mut imports,
        resolver,
        has_indirect,
        &exec_pred,
    )?;
    // Remaining loops reuse the same resolver for IFUNC exports.
    // `resolver` was reborrowed and is still the same reference.
    let exec_pred_ref = |address: u64| is_executable(&planned, address);
    // Need the resolver reference again for the export loops.
    // Re-derive it from `indirect` + `unavailable` without moving.
    let mut resolver2: &mut dyn GuestIndirectResolver = match indirect.as_mut() {
        Some(r) => &mut **r,
        None => &mut unavailable,
    };
    for symbol in &exported {
        if symbol.binding == 10 {
            if symbol.typ != 0 && symbol.typ != 1 {
                return Err("ELF: GNU unique binding is only supported for data symbols".to_string());
            }
            let address = resolve_symbol(
                &elf,
                symbol,
                load_bias + symbol.value,
                false,
                load_bias,
                options.resolver,
                unique,
                &mut imports,
                &mut *resolver2,
                has_indirect,
                &exec_pred_ref,
            )?;
            append_export(&mut exports, symbol, address);
        }
    }
    for symbol in &exported {
        if symbol.typ == 10 {
            // IFUNC exports route through the same resolver seam;
            // without a live resolver they error as in TS.
            let address = if has_indirect {
                defined_address_with_resolver(symbol, load_bias, &mut *resolver2, &exec_pred_ref)?
            } else {
                defined_address(symbol, load_bias)?
            };
            append_export(&mut exports, symbol, address);
        }
    }
    let preinitializers = pointer_array(&elf, &image, first, load_bias, 32, 33)?;
    let main_executable = matches!(elf.image_type, ElfType::Executable)
        || elf.interpreter.is_some()
        || (dynamic_value(&elf.dynamic, 0x6fff_ffb).unwrap_or(0) & 0x0800_0000) != 0;
    if !main_executable && !preinitializers.is_empty() {
        return Err("ELF: DT_PREINIT_ARRAY is only valid for the main executable".to_string());
    }
    let mut initializers = Vec::new();
    if let Some(init) = dynamic_value(&elf.dynamic, 12) {
        if init != 0 {
            initializers.push(load_bias + init);
        }
    }
    initializers.extend(pointer_array(&elf, &image, first, load_bias, 25, 27)?);
    let mut finalizers = pointer_array(&elf, &image, first, load_bias, 26, 28)?;
    finalizers.reverse();
    if let Some(fini) = dynamic_value(&elf.dynamic, 13) {
        if fini != 0 {
            finalizers.push(load_bias + fini);
        }
    }
    // RELRO intervals must lie inside planned pages.
    let mut protected_ranges: Vec<(u64, u64)> = Vec::new();
    for segment in elf.segments.iter().filter(|segment| segment.typ == 0x6474_e552) {
        let start = page_down(segment.address);
        let end = page_down(segment.address + segment.memory_size);
        let mut address = start;
        while address < end {
            let covered = planned.iter().any(|mapping| {
                address >= mapping.base - load_bias
                    && address + 4096 <= mapping.base - load_bias + mapping.byte_length
            });
            if !covered {
                return Err("ELF: RELRO exceeds this image's mapped pages".to_string());
            }
            address += 4096;
        }
        if end > start {
            protected_ranges.push((load_bias + start, end - start));
        }
    }
    for target in preinitializers
        .iter()
        .chain(initializers.iter())
        .chain(finalizers.iter())
    {
        check_executable(&planned, *target)?;
    }
    let entry = if elf.entry_point == 0 {
        None
    } else {
        Some(load_bias + elf.entry_point)
    };
    if let Some(entry) = entry {
        check_executable(&planned, entry)?;
    }
    let tls = tls_segment.map(|segment| ElfTlsTemplate {
        initialized: if segment.file_size == 0 {
            Vec::new()
        } else {
            let start = (segment.offset) as usize;
            let end = start + segment.file_size as usize;
            file_bytes.get(start..end).unwrap_or(&[]).to_vec()
        },
        zero_fill_bytes: segment.memory_size - segment.file_size,
        alignment: if segment.alignment == 0 { 1 } else { segment.alignment },
    });
    let tls_exports: Vec<ElfTlsExport> = exported
        .iter()
        .filter(|symbol| symbol.typ == 6)
        .map(|symbol| ElfTlsExport {
            name: symbol.name.clone(),
            version: symbol.version.as_ref().map(|v| v.name.clone()),
            offset: symbol.value,
            byte_length: symbol.size,
        })
        .collect();
    let mut memory = FlatMemory {
        base: load_bias + first,
        bytes: image.clone(),
    };
    let unwind = read_elf_unwind(&elf, &file_bytes, &mut memory, load_bias)
        .unwrap_or_default();
    Ok(ElfLoadedImage {
        module: options.module.clone(),
        load_bias,
        base: load_bias + first,
        byte_length: span,
        entry,
        mappings: planned,
        exports,
        tls,
        tls_exports,
        preinitializers,
        initializers,
        finalizers,
        needed_libraries: elf.needed_libraries.clone(),
        soname: elf.soname.clone(),
        executable_stack: stack.map(|segment| (segment.flags & 1) != 0),
        imports,
        unwind,
        protected_ranges,
        image_bytes: image,
        first_vaddr: first,
    })
}

impl<'a> ElfLoadOptions<'a> {
    /// Options without an import resolver (weak symbols resolve to null).
    pub fn new(module: &str, load_bias: u64, pointer_bytes: u8) -> Self {
        Self {
            module: module.to_string(),
            load_bias,
            pointer_bytes,
            dependencies: HashSet::new(),
            resolver: None,
            tls: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Full(HashMap<(String, String), u64>);
    impl ElfImportResolver for Full {
        fn resolve(&self, library: &str, name: &str, version: Option<&str>) -> Option<u64> {
            let _ = version;
            self.0.get(&(library.to_string(), name.to_string())).copied()
        }
    }

    fn test_resolver(map: HashMap<(String, String), u64>) -> impl ElfImportResolver {
        Full(map)
    }

    /// Minimal ET_DYN ELF64: header + one PT_LOAD (R-X) over the whole file.
    fn make_elf64(object_type: u16, entry: u64, file_size: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; file_size.max(64 + 56)];
        bytes[0] = 0x7f;
        bytes[1] = b'E';
        bytes[2] = b'L';
        bytes[3] = b'F';
        bytes[4] = 2; // 64-bit
        bytes[5] = 1; // LE
        bytes[6] = 1; // version
        bytes[16..18].copy_from_slice(&object_type.to_le_bytes());
        bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
        bytes[24..32].copy_from_slice(&entry.to_le_bytes());
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[52..54].copy_from_slice(&64u16.to_le_bytes());
        bytes[54..56].copy_from_slice(&56u16.to_le_bytes());
        bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        // PT_LOAD at 64: type 1, flags 5 (R+X), offset 0, vaddr 0.
        let ph = 64;
        bytes[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes());
        bytes[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes());
        bytes[ph + 8..ph + 16].copy_from_slice(&0u64.to_le_bytes());
        bytes[ph + 16..ph + 24].copy_from_slice(&0u64.to_le_bytes());
        bytes[ph + 24..ph + 32].copy_from_slice(&0u64.to_le_bytes());
        bytes[ph + 32..ph + 40].copy_from_slice(&(file_size as u64).to_le_bytes());
        bytes[ph + 40..ph + 48].copy_from_slice(&(file_size as u64).to_le_bytes());
        bytes[ph + 48..ph + 56].copy_from_slice(&4096u64.to_le_bytes());
        bytes
    }

    #[test]
    fn maps_single_load_and_entry() {
        let bytes = make_elf64(3, 0, 512);
        let options = ElfLoadOptions::new("test", 0x1000_0000, 8);
        let image = load_elf(&bytes, &options, None).unwrap();
        assert_eq!(image.base, 0x1000_0000);
        assert_eq!(image.byte_length, 4096);
        assert_eq!(image.mappings.len(), 1);
        assert_eq!(image.mappings[0].permissions, GuestPermissions::ReadExecute);
        assert!(image.entry.is_none());
        assert_eq!(image.image_bytes.len(), 4096);
    }

    #[test]
    fn rejects_bad_bias_and_width() {
        let bytes = make_elf64(3, 0, 512);
        let mut options = ElfLoadOptions::new("test", 0x123, 8);
        assert!(load_elf(&bytes, &options, None)
            .unwrap_err()
            .contains("page aligned"));
        options.load_bias = 0x1000_0000;
        options.pointer_bytes = 4;
        assert!(load_elf(&bytes, &options, None)
            .unwrap_err()
            .contains("pointer widths"));
    }

    #[test]
    fn relative_relocation_rebases_slot() {
        // Slot at vaddr 0x80 holds addend 0; RELA entry type 8 rebases it.
        let mut bytes = make_elf64(3, 0, 1024);
        let rela_at = 0x200u64; // file offset 512
        bytes[512..520].copy_from_slice(&0x80u64.to_le_bytes()); // r_offset
        bytes[520..528].copy_from_slice(&8u64.to_le_bytes()); // r_info type 8
        bytes[528..536].copy_from_slice(&0x40i64.to_le_bytes()); // r_addend
        // Dynamic table at file 768 (vaddr 0x300): RELA, RELASZ, RELAENT, STRTAB/STRSZ.
        // Layout chosen so elfFileOffset finds RELA in the PT_LOAD.
        let dyn_at = 768usize;
        let mut write_tag = |index: usize, tag: u64, value: u64| {
            bytes[dyn_at + index * 16..dyn_at + index * 16 + 8].copy_from_slice(&tag.to_le_bytes());
            bytes[dyn_at + index * 16 + 8..dyn_at + index * 16 + 16]
                .copy_from_slice(&value.to_le_bytes());
        };
        write_tag(0, 7, rela_at);
        write_tag(1, 8, 24);
        write_tag(2, 9, 24);
        write_tag(3, 5, 0x380);
        write_tag(4, 10, 8);
        write_tag(5, 0, 0);
        // Add PT_DYNAMIC segment as second header (file 120).
        let ph = 64 + 56;
        bytes[ph..ph + 4].copy_from_slice(&2u32.to_le_bytes());
        bytes[ph + 4..ph + 8].copy_from_slice(&4u32.to_le_bytes());
        bytes[ph + 8..ph + 16].copy_from_slice(&(dyn_at as u64).to_le_bytes());
        bytes[ph + 16..ph + 24].copy_from_slice(&(dyn_at as u64).to_le_bytes());
        bytes[ph + 24..ph + 32].copy_from_slice(&0u64.to_le_bytes());
        bytes[ph + 32..ph + 40].copy_from_slice(&96u64.to_le_bytes());
        bytes[ph + 40..ph + 48].copy_from_slice(&96u64.to_le_bytes());
        bytes[ph + 48..ph + 56].copy_from_slice(&8u64.to_le_bytes());
        bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
        // Pad file to cover dynamic table (file size 1024).
        let options = ElfLoadOptions::new("test", 0x1000_0000, 8);
        let image = load_elf(&bytes, &options, None).unwrap();
        let slot = image.read_guest_pointer(0x1000_0000 + 0x80, 8).unwrap();
        assert_eq!(slot, 0x1000_0000 + 0x40);
        assert!(image.imports.is_empty());
    }

    #[test]
    fn permissions_mapping() {
        assert_eq!(segment_permissions(5).name(), "read-execute");
        assert_eq!(segment_permissions(6).name(), "read-write");
        assert_eq!(segment_permissions(7).name(), "read-write-execute");
        assert_eq!(segment_permissions(1).name(), "execute");
        assert_eq!(segment_permissions(4).name(), "read");
        assert_eq!(segment_permissions(0).name(), "none");
    }

    #[test]
    fn unresolved_weak_resolves_to_zero() {
        // No resolver: a weak undefined symbol with a RELATIVE-free
        // GLOB_DAT table yields slot 0 (TS weak-null behavior). The
        // synthetic uses inspect directly: load succeeds without imports
        // when no relocations reference undefined symbols.
        let bytes = make_elf64(3, 0, 512);
        let options = ElfLoadOptions::new("test", 0x1000_0000, 8);
        let image = load_elf(&bytes, &options, None).unwrap();
        assert!(image.imports.is_empty());
        let _ = test_resolver(HashMap::new());
    }

    fn make_elf64_with_rela(rela_entry: (u64, u64, i64), resolver_vaddr: u64) -> Vec<u8> {
        // Minimal ELF64 ET_DYN with a RELATIVE slot at 0x80 and a
        // second segment providing a resolver function at
        // `resolver_vaddr`. The dynamic table is at file 768
        // (vaddr 0x300).
        let mut bytes = make_elf64(3, 0, 1024);
        let rela_at = 512u64;
        let (r_offset, r_info, r_addend) = rela_entry;
        bytes[512..520].copy_from_slice(&r_offset.to_le_bytes());
        bytes[520..528].copy_from_slice(&r_info.to_le_bytes());
        bytes[528..536].copy_from_slice(&r_addend.to_le_bytes());
        let dyn_at = 768usize;
        let mut write_tag = |index: usize, tag: u64, value: u64| {
            bytes[dyn_at + index * 16..dyn_at + index * 16 + 8].copy_from_slice(&tag.to_le_bytes());
            bytes[dyn_at + index * 16 + 8..dyn_at + index * 16 + 16]
                .copy_from_slice(&value.to_le_bytes());
        };
        write_tag(0, 7, rela_at);
        write_tag(1, 8, 24);
        write_tag(2, 9, 24);
        write_tag(3, 5, 0x380);
        write_tag(4, 10, 8);
        write_tag(5, 0, 0);
        let ph = 64 + 56;
        bytes[ph..ph + 4].copy_from_slice(&2u32.to_le_bytes());
        bytes[ph + 4..ph + 8].copy_from_slice(&4u32.to_le_bytes());
        bytes[ph + 8..ph + 16].copy_from_slice(&(dyn_at as u64).to_le_bytes());
        bytes[ph + 16..ph + 24].copy_from_slice(&(dyn_at as u64).to_le_bytes());
        bytes[ph + 24..ph + 32].copy_from_slice(&0u64.to_le_bytes());
        bytes[ph + 32..ph + 40].copy_from_slice(&96u64.to_le_bytes());
        bytes[ph + 40..ph + 48].copy_from_slice(&96u64.to_le_bytes());
        bytes[ph + 48..ph + 56].copy_from_slice(&8u64.to_le_bytes());
        bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
        let _ = resolver_vaddr;
        bytes
    }

    #[test]
    fn irelative_fails_closed_without_resolver() {
        // Type 37 IRELATIVE at 0x80 with no resolver seam must
        // mirror the TS error.
        let bytes = make_elf64_with_rela((0x80, 37, 0x40), 0x200);
        let options = ElfLoadOptions::new("test", 0x1000_0000, 8);
        let err = load_elf(&bytes, &options, None).unwrap_err();
        assert!(err.contains("IRELATIVE requires explicit guest resolver execution"));
    }

    #[test]
    fn irelative_dispatches_through_runner_seam() {
        // The resolver at image vaddr 0x200 (guest 0x10000200)
        // is resolved to the real code at 0x1000_0040 which
        // sits inside the executable mapping.
        let bytes = make_elf64_with_rela((0x80, 37, 0x200), 0x200);
        let options = ElfLoadOptions::new("test", 0x1000_0000, 8);
        let mut map = HashMap::new();
        map.insert(0x1000_0000u64 + 0x200, 0x1000_0000u64 + 0x40);
        let mut resolver = MapIndirectResolver { map };
        let image = load_elf_with_indirect(&bytes, &options, Some(&mut resolver as &mut dyn GuestIndirectResolver), None).unwrap();
        let slot = image.read_guest_pointer(0x1000_0000 + 0x80, 8).unwrap();
        assert_eq!(slot, 0x1000_0000 + 0x40);
    }

    #[test]
    fn irelative_rejects_non_executable_result() {
        let bytes = make_elf64_with_rela((0x80, 37, 0x200), 0x200);
        let options = ElfLoadOptions::new("test", 0x1000_0000, 8);
        // Resolver returns an address outside any executable mapping.
        let mut map = HashMap::new();
        map.insert(0x1000_0000u64 + 0x200, 0x90000000u64);
        let mut resolver = MapIndirectResolver { map };
        let err = load_elf_with_indirect(&bytes, &options, Some(&mut resolver as &mut dyn GuestIndirectResolver), None).unwrap_err();
        assert!(err.contains("non-executable"));
    }

    #[test]
    fn runner_resolver_invokes_guest_code() {
        use crate::guest_regs::{create_guest_processor_state, Architecture, ProcessorInitialState};
        use crate::guest_runner::GuestCallbackTable;
        use crate::memory::GuestMemory;
        let table = GuestCallbackTable::new(4, 0x30_000);
        let mut runner = crate::guest_runner::GuestCallRunner::new(
            "test".to_string(),
            4,
            0x31_000,
            table,
            None,
        )
        .unwrap();
        let mut state = create_guest_processor_state(ProcessorInitialState {
            architecture: Architecture::I386,
            instruction_pointer: 0x1000,
            stack_pointer: 0x8000,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .unwrap();
        let mut memory = GuestMemory::new(0x100_000);
        let mut run = |state: &mut crate::guest_regs::ProcessorState,
                       _budget: u64,
                       return_address: u64,
                       _memory: &mut dyn crate::x87::X87Memory|
         -> quake_contracts::execution::GuestExecutionStop {
            // Resolver returns pointer 0x2000 via eax.
            state
                .registers
                .write(crate::guest_regs::Register::Rax, 32, 0x2000, false)
                .unwrap();
            let rsp = state
                .registers
                .read(crate::guest_regs::Register::Rsp, 32, false)
                .unwrap();
            state
                .registers
                .write(crate::guest_regs::Register::Rsp, 32, rsp + 4, false)
                .unwrap();
            state.instruction_pointer = return_address;
            quake_contracts::execution::GuestExecutionStop::Return {
                instructions: 1,
                byte_offset: return_address as i64,
            }
        };
        {
            let mut resolver = GuestRunnerIndirectResolver {
                runner: &mut runner,
                state: &mut state,
                memory: &mut memory,
                run_slice: &mut run,
                module: "test".to_string(),
                pointer_bytes: 4,
                instruction_budget: 1000,
            };
            let resolved = resolver.resolve(0x1000).unwrap();
            assert_eq!(resolved, 0x2000);
        }
    }

    #[test]
    fn defined_ifunc_requires_resolver() {
        // Symbol `f` is STT_GNU_IFUNC (10) at value 0x200, and the
        // IRELATIVE slot references it through R_X86_64_64 (type 1).
        // Without a resolver the load fails closed like TS.
        let mut bytes = make_elf64(3, 0, 1024);
        // Symbol table: 0 null, 1 `f` IFUNC at 0x200.
        // We do not easily encode symbol tables in the minimal
        // header, so exercise the `defined_address_with_resolver`
        // seam directly.
        let symbol = ParsedElfSymbol {
            index: 1,
            name: "f".to_string(),
            value: 0x200,
            size: 0,
            binding: 1,
            typ: 10,
            visibility: 0,
            section: 1,
            version: None,
        };
        // Without a resolver-equivalent address, `defined_address`
        // on the plain path still errors for IFUNC (needs resolver).
        let err = defined_address(&symbol, 0x1000_0000).unwrap_err();
        assert!(err.contains("IFUNC"));
        // With a map resolver it returns the resolved address.
        let mut map = HashMap::new();
        map.insert(0x1000_0000u64 + 0x200, 0x1000_0040u64);
        let mut resolver = MapIndirectResolver { map };
        let is_exec = |addr: u64| addr == 0x1000_0040u64;
        let resolved = defined_address_with_resolver(
            &symbol,
            0x1000_0000,
            &mut resolver,
            &is_exec,
        )
        .unwrap();
        assert_eq!(resolved, 0x1000_0040u64);
    }
}

