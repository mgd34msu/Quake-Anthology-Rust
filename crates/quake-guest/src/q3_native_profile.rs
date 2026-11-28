// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 native guest image profile classification and preparation.
//! Port of `q3NativeProfile`, `prepareQ3Native`, `Q3NativeImage`,
//! `PreparedQ3Native`, `Q3NativeGuestOptions`, and the
//! `Q3NativeGuestSource` lifecycle guards from
//! `src/app/bootstrap/simulation/q3/native-guest-source.ts`: Windows
//! PE images are `q3-pe`; ELF images are `q3-elf` when they define
//! `vmMain`, and Quake Live ELF otherwise. The live guest process
//! (`GuestCallRunner`, `SparseGuestMemory`, the Windows and SystemV
//! runtimes, `Quake3VmModule` / `QuakeLiveGameModule`, and the trap
//! table) is assembled by the host from sibling modules; this file
//! owns the image shapes, the admission gates, and the source
//! lifecycle guards between calls.

use std::collections::HashSet;

use quake_contracts::content::ResourceProvenance;
use quake_contracts::mods::ModuleIdentity;
use quake_persistence::recipe::ResolvedExecutionModule;

use crate::sparse_memory::{GuestMappingInfo, GuestPermissions};
use crate::{elf, pe};

/// Q3 native guest image profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3NativeProfile {
    Q3Pe,
    Q3Elf,
    QuakeLiveElf,
}

impl Q3NativeProfile {
    pub fn name(self) -> &'static str {
        match self {
            Q3NativeProfile::Q3Pe => "q3-pe",
            Q3NativeProfile::Q3Elf => "q3-elf",
            Q3NativeProfile::QuakeLiveElf => "quake-live-elf",
        }
    }
}

/// `prepareQ3Native` admission: the execution profile must match
/// the image kind and the API version must be 8 or Quake Live.
pub fn prepare_q3_native_valid(
    profile: Q3NativeProfile,
    execution_profile: &str,
    api_version: i64,
) -> Result<(), String> {
    match profile {
        Q3NativeProfile::Q3Pe => {
            if execution_profile != "windows-i386" {
                return Err("Native Q3 1.32 modules require the Windows i386 profile".to_string());
            }
        }
        Q3NativeProfile::Q3Elf => {
            if execution_profile == "windows-i386" || execution_profile == "windows-x86-64" {
                return Err("Native ELF module declared a Windows profile".to_string());
            }
            if execution_profile != "linux-i386" {
                return Err("Native Q3 1.32 modules require the i386 profile".to_string());
            }
        }
        Q3NativeProfile::QuakeLiveElf => {
            if execution_profile == "windows-i386" || execution_profile == "windows-x86-64" {
                return Err("Native ELF module declared a Windows profile".to_string());
            }
        }
    }
    if profile != Q3NativeProfile::QuakeLiveElf && api_version != 8 {
        return Err("Native Q3 server games implement the 1.32 game API (version 8)".to_string());
    }
    Ok(())
}

/// `q3NativeProfile`.
pub fn q3_native_profile(bytes: &[u8]) -> Result<Q3NativeProfile, String> {
    if bytes.len() >= 2 && bytes[0] == 0x4d && bytes[1] == 0x5a {
        return Ok(Q3NativeProfile::Q3Pe);
    }

    if bytes.len() >= 4
        && bytes[0] == 0x7f
        && bytes[1] == b'E'
        && bytes[2] == b'L'
        && bytes[3] == b'F'
    {
        let inspection = elf::inspect_elf(bytes)?;
        if inspection
            .symbols
            .iter()
            .any(|symbol| symbol.name == "vmMain" && symbol.section != 0)
        {
            return Ok(Q3NativeProfile::Q3Elf);
        }
        return Ok(Q3NativeProfile::QuakeLiveElf);
    }

    Err("Native Q3 server game must be a Windows PE or a Linux ELF image".to_string())
}

/// `Q3NativeImage` in `native-guest-source.ts`: a native Q3 or
/// Quake Live module image — its bytes, which API profile its
/// format implies, and the identity every guest call is attributed
/// to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3NativeImage {
    pub bytes: Vec<u8>,
    pub profile: Q3NativeProfile,
    pub module: ModuleIdentity,
}

/// `PreparedQ3Native` in `native-guest-source.ts`: the image of a
/// selected execution module in the unified provider model.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQ3Native {
    pub bytes: Vec<u8>,
    pub profile: Q3NativeProfile,
    pub module: ModuleIdentity,
    pub execution: ResolvedExecutionModule,
}

/// `prepareQ3Native`: provider admission plus prepared-image
/// assembly. The async mount read stays host-side, so the caller
/// passes the image bytes; the game API version comes from the
/// declaration read and is supplied separately (exact TS message
/// for a mismatch, via [`prepare_q3_native_valid`]). The module
/// identity is the execution owner, the artifact path and digest,
/// and the provenance mount `<id>:<generation>` revision.
pub fn prepare_q3_native(
    execution: &ResolvedExecutionModule,
    bytes: Vec<u8>,
    api_version: i64,
) -> Result<PreparedQ3Native, String> {
    let ResolvedExecutionModule::Native {
        owner,
        artifact,
        profile: execution_profile,
        role,
        api,
    } = execution
    else {
        return Err(
            "Native Q3 guest preparation requires a q3-qagame server-game artifact".to_string(),
        );
    };
    if role != "server-game" || api != "q3-qagame" {
        return Err(
            "Native Q3 guest preparation requires a q3-qagame server-game artifact".to_string(),
        );
    }
    let profile = q3_native_profile(&bytes)?;
    if profile == Q3NativeProfile::Q3Pe {
        let headers = pe::parse_pe(&bytes)?;
        // `pe.abi.kind` is `windows-i386` exactly when the machine
        // is I386 and the optional header is 32-bit (cf. the
        // machine/magic pairing in `crate::pe`).
        let pe_is_i386 = headers.machine == 0x14c && !headers.is_64bit;
        if !pe_is_i386 || execution_profile != "windows-i386" {
            return Err("Native Q3 1.32 modules require the Windows i386 profile".to_string());
        }
    }
    prepare_q3_native_valid(profile, execution_profile, api_version)?;
    let mount = match &artifact.provenance {
        ResourceProvenance::Archive { mount, .. } | ResourceProvenance::Loose { mount, .. } => {
            mount
        }
    };
    let module = ModuleIdentity {
        id: owner.provider.clone(),
        artifact_path: artifact.requested_path.clone(),
        digest: artifact.digest.clone(),
        revision: format!("{}:{}", mount.id, mount.generation),
    };
    Ok(PreparedQ3Native {
        bytes,
        profile,
        module,
        execution: execution.clone(),
    })
}

/// Default instruction budget (`options.instructionBudget ??
/// 5_000_000` in `Q3NativeGuestSource.create`).
pub const Q3_NATIVE_DEFAULT_INSTRUCTION_BUDGET: u64 = 5_000_000;

/// Call-stack bytes mapped by `Q3NativeGuestSource.create`.
pub const Q3_NATIVE_STACK_BYTES: usize = 1_048_576;

/// Mapped guard above the first stack frame (`stackBytes + 4096`).
pub const Q3_NATIVE_STACK_GUARD_BYTES: usize = 4_096;

/// Stack mapping label (`STACK_LABEL`).
pub const Q3_NATIVE_STACK_LABEL: &str = "native Q3 stack";

/// Synthetic return-mapping label (`"native Q3 return"`).
pub const Q3_NATIVE_RETURN_LABEL: &str = "native Q3 return";

/// Engine kind (`readonly kind = "native"` in `Q3GameEngine`).
pub const Q3_NATIVE_KIND: &str = "native";

/// Checkpoint kind (`kind: "native-guest"` in `checkpoint()`).
pub const Q3_NATIVE_CHECKPOINT_KIND: &str = "native-guest";

/// Checkpoint version (`version: 2` in `checkpoint()`).
pub const Q3_NATIVE_CHECKPOINT_VERSION: u32 = 2;

/// Processor layout id (`PROCESSOR_LAYOUT.id`).
pub const Q3_NATIVE_PROCESSOR_ID: &str = "q3:native-processor";

/// Processor layout byte length (`PROCESSOR_LAYOUT.byteLength`).
pub const Q3_NATIVE_PROCESSOR_BYTE_LENGTH: usize = 0;

/// Processor layout alignment (`PROCESSOR_LAYOUT.alignment`).
pub const Q3_NATIVE_PROCESSOR_ALIGNMENT: u64 = 1;

/// Processor layout byte order (`PROCESSOR_LAYOUT.byteOrder`).
pub const Q3_NATIVE_PROCESSOR_BYTE_ORDER: &str = "little-endian";

/// Sentinel mapping base for SystemV guests (`memory.map({ base: 0x30000n, ... })`).
pub const Q3_NATIVE_SENTINEL_BASE: u64 = 0x30000;

/// Sentinel mapping length.
pub const Q3_NATIVE_SENTINEL_LENGTH: usize = 4096;

/// Sentinel fill byte (`new Uint8Array([0xcc])`).
pub const Q3_NATIVE_SENTINEL_BYTE: u8 = 0xcc;

/// Non-Windows allocation base (`allocationBase: 0x50000000n`).
pub const Q3_NATIVE_ALLOCATION_BASE: u64 = 0x50000000;

/// ELF load bias for i386 (`loadBias: width === 4 ? 0x10000000n : 0x100000000n`).
pub const Q3_NATIVE_LOAD_BIAS_I386: u64 = 0x10000000;

/// ELF load bias for x86-64.
pub const Q3_NATIVE_LOAD_BIAS_X64: u64 = 0x100000000;

/// Synthetic return mapping length.
pub const Q3_NATIVE_RETURN_BYTES: usize = 16;

/// Stack allocation alignment (16).
pub const Q3_NATIVE_STACK_ALIGNMENT: u64 = 16;

/// Stack top inset (`stack.byteOffset + BigInt(stackBytes) - 16n`).
pub const Q3_NATIVE_STACK_TOP_OFFSET: u64 = 16;

/// Processor flags word (`flags: 2n`).
pub const Q3_NATIVE_CPU_FLAGS: u64 = 2;

/// x87 control word (`x87ControlWord: 0x37f`).
pub const Q3_NATIVE_CPU_X87_CONTROL_WORD: u64 = 0x37f;

/// MXCSR (`mxcsr: 0x1f80`).
pub const Q3_NATIVE_CPU_MXCSR: u64 = 0x1f80;

/// MXCSR mask (`mxcsrMask: 0xffff`).
pub const Q3_NATIVE_CPU_MXCSR_MASK: u64 = 0xffff;

/// Quake Live refusal message (`unlocatedMemory`).
pub const Q3_NATIVE_UNLOCATED_MEMORY_MESSAGE: &str =
    "The Quake Live table interface locates no Q3 game data";

/// Checkpoint layout mismatch (`"Native Q3 checkpoint memory layout differs from the started module"`).
pub const Q3_NATIVE_LAYOUT_DIFFERS_MESSAGE: &str =
    "Native Q3 checkpoint memory layout differs from the started module";

/// Missing mapping address (`"Native Q3 mapping has no address"`).
pub const Q3_NATIVE_NO_ADDRESS_MESSAGE: &str = "Native Q3 mapping has no address";

/// Windows heap tables absent (`"Native Q3 checkpoint carries no Windows heap tables"`).
pub const Q3_NATIVE_NO_WINDOWS_HEAP_MESSAGE: &str =
    "Native Q3 checkpoint carries no Windows heap tables";

/// `Q3NativeGuestOptions` in `native-guest-source.ts` (host seams
/// excluded): the prepared image and the instruction budget. The
/// server trap table, the Quake Live engine services, the
/// checkpoint host state, and the Windows capabilities stay
/// host-side — `crate::qvm_syscall_host::QvmSyscallHost`,
/// `crate::q3_native_imports::NativeQ3EngineHost`,
/// `crate::qvm_module::QvmHostState`, and
/// `crate::windows_contracts::WindowsCapabilities` respectively
/// (cf. `RereleaseModuleOptions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3NativeGuestOptions {
    pub prepared: Q3NativeImage,
    pub instruction_budget: u64,
}

impl Q3NativeGuestOptions {
    /// Options with the default instruction budget.
    pub fn new(prepared: Q3NativeImage) -> Self {
        Self {
            prepared,
            instruction_budget: Q3_NATIVE_DEFAULT_INSTRUCTION_BUDGET,
        }
    }

    /// Options with an explicit instruction budget
    /// (`options.instructionBudget`).
    pub fn with_instruction_budget(prepared: Q3NativeImage, budget: u64) -> Self {
        Self {
            prepared,
            instruction_budget: budget,
        }
    }

    /// Override the instruction budget
    /// (`options.instructionBudget ?? 5_000_000`).
    pub fn with_budget(mut self, budget: u64) -> Self {
        self.instruction_budget = budget;
        self
    }
}

/// Guest pointer width (`pointerBytes` in
/// `Q3NativeGuestSource.create`): a PE image is always 4 bytes; an
/// ELF image is 8 only for class 2 (`EI_CLASS`), otherwise 4.
pub fn q3_native_pointer_bytes(profile: Q3NativeProfile, bytes: &[u8]) -> u8 {
    if profile == Q3NativeProfile::Q3Pe {
        return 4;
    }
    if bytes.get(4) == Some(&2) {
        8
    } else {
        4
    }
}

/// `writable` in `native-guest-source.ts`: a mapping is writable
/// when its permissions are `read-write` or `read-write-execute`.
pub fn q3_native_is_writable(permissions: GuestPermissions) -> bool {
    permissions == GuestPermissions::ReadWrite || permissions == GuestPermissions::ReadWriteExecute
}

/// `mappingKey` in `native-guest-source.ts`:
/// `${base}:${byteLength}:${permissions}:${label}`.
pub fn q3_native_mapping_key(mapping: &GuestMappingInfo) -> String {
    format!(
        "{}:{}:{}:{}",
        mapping.base,
        mapping.byte_length,
        mapping.permissions.name(),
        mapping.label
    )
}

/// Restore shape key (`shape` in `restore`):
/// `${base}:${byteLength}:${label}` (permissions excluded).
pub fn q3_native_restore_shape(mapping: &GuestMappingInfo) -> String {
    format!("{}:{}:{}", mapping.base, mapping.byte_length, mapping.label)
}

/// `describedMappings` in `native-guest-source.ts`: every mapping
/// except the call stack, which holds nothing between calls.
pub fn q3_native_described_mappings(mappings: &[GuestMappingInfo]) -> Vec<GuestMappingInfo> {
    mappings
        .iter()
        .filter(|mapping| mapping.label != Q3_NATIVE_STACK_LABEL)
        .cloned()
        .collect()
}

/// Checkpoint region selection (`checkpoint` filter): a mapping is
/// captured when it is writable or was not present at baseline
/// (`writable(mapping.permissions) || !baseline.has(mappingKey(mapping))`).
pub fn q3_native_checkpoint_region_selected(
    mapping: &GuestMappingInfo,
    baseline: &HashSet<String>,
) -> bool {
    q3_native_is_writable(mapping.permissions)
        || !baseline.contains(&q3_native_mapping_key(mapping))
}

/// `get active()` in `native-guest-source.ts`:
/// `runner.depth !== 0`.
pub fn q3_native_is_active(runner_depth: usize) -> bool {
    runner_depth != 0
}

/// Native guest phase (`Phase` in `native-guest-source.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3NativeGuestPhase {
    Created,
    Running,
    Closed,
}

/// `Q3NativeGuestSource` in `native-guest-source.ts`: the prepared
/// image, the instruction budget, and the lifecycle phase. The
/// live guest process (memory, processor, syscall dispatch,
/// runtimes, and the vm/import modules) is hosted by the caller
/// from sibling modules; this shell owns the phase transitions,
/// the `kind`/`active` accessors, every `live`-gated lifecycle
/// method's exact gate message, the mapping helpers
/// (`writable`, `mappingKey`, the restore shape,
/// `describedMappings`, and the checkpoint region filter), and
/// the `create` constants (`PROCESSOR_LAYOUT`, sentinel,
/// allocation base, load biases, and processor init words). The
/// mapping/allocator/processor capture and overlay, heap
/// capture/restore, file and memory teardown, and the trap table
/// stay host-side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3NativeGuestSource {
    prepared: Q3NativeImage,
    phase: Q3NativeGuestPhase,
    instruction_budget: u64,
}

impl Q3NativeGuestSource {
    /// `Q3NativeGuestSource.create`: starts in the `created` phase
    /// with the options image and budget. The memory, processor,
    /// and runtime construction is host-side.
    pub fn create(options: Q3NativeGuestOptions) -> Self {
        Self {
            prepared: options.prepared,
            phase: Q3NativeGuestPhase::Created,
            instruction_budget: options.instruction_budget,
        }
    }

    /// Prepared image (`prepared`).
    pub fn prepared(&self) -> &Q3NativeImage {
        &self.prepared
    }

    /// Image profile (`get profile()`).
    pub fn profile(&self) -> Q3NativeProfile {
        self.prepared.profile
    }

    /// Engine kind (`readonly kind = "native"`).
    pub fn kind(&self) -> &'static str {
        Q3_NATIVE_KIND
    }

    /// Module identity (`get module()`).
    pub fn module(&self) -> &ModuleIdentity {
        &self.prepared.module
    }

    /// `get active()` (`runner.depth !== 0`): true while a call
    /// into the module is running. `runner_depth` is the host
    /// runner's depth (`GuestCallRunner::depth`).
    pub fn is_active(&self, runner_depth: usize) -> bool {
        q3_native_is_active(runner_depth)
    }

    /// Current lifecycle phase.
    pub fn phase(&self) -> Q3NativeGuestPhase {
        self.phase
    }

    /// Instruction budget for guest calls.
    pub fn instruction_budget(&self) -> u64 {
        self.instruction_budget
    }

    /// Shared `live` gate (`private live`): every game call
    /// requires a running game.
    pub fn live(&self) -> Result<(), String> {
        if self.phase == Q3NativeGuestPhase::Closed {
            return Err("Native Q3 guest is closed".to_string());
        }
        if self.phase != Q3NativeGuestPhase::Running {
            return Err("Native Q3 guest has not run GAME_INIT".to_string());
        }
        Ok(())
    }

    /// `initializeAsync` phase gate: a closed guest is dead; any
    /// other phase but `created` needs an explicit restart. The
    /// active-call leg (`runner.depth !== 0`) is host-side, since
    /// the runner lives with the host-assembled process; on
    /// success the phase becomes `running` (the `GAME_INIT` call
    /// itself is hosted).
    pub fn initialize(&mut self, restart: bool) -> Result<(), String> {
        if self.phase == Q3NativeGuestPhase::Closed {
            return Err("Native Q3 guest is closed".to_string());
        }
        if self.phase != Q3NativeGuestPhase::Created && !restart {
            return Err("Native Q3 GAME_INIT requires a fresh game or a restart".to_string());
        }
        self.phase = Q3NativeGuestPhase::Running;
        Ok(())
    }

    /// `initializeAsync` with the active-call leg: the guest must
    /// have no active call (`runner.depth !== 0` errs as
    /// `"Native Q3 guest has an active call"`). The `GAME_INIT`
    /// call itself is hosted.
    pub fn initialize_checked(&mut self, restart: bool, runner_depth: usize) -> Result<(), String> {
        if q3_native_is_active(runner_depth) {
            return Err("Native Q3 guest has an active call".to_string());
        }
        self.initialize(restart)
    }

    /// Sync `clientCommand` gate: same message as `live`, in one
    /// place (`clientCommand` in `native-guest-source.ts`).
    pub fn client_command(&self) -> Result<(), String> {
        self.live()
    }

    /// `shutdownAsync` gate (`live` + host lifecycle shutdown).
    pub fn shutdown(&self) -> Result<(), String> {
        self.live()
    }

    /// `clientConnectAsync` gate.
    pub fn client_connect(&self) -> Result<(), String> {
        self.live()
    }

    /// `clientBeginAsync` gate.
    pub fn client_begin(&self) -> Result<(), String> {
        self.live()
    }

    /// `clientUserinfoChangedAsync` gate.
    pub fn client_userinfo_changed(&self) -> Result<(), String> {
        self.live()
    }

    /// `clientDisconnectAsync` gate.
    pub fn client_disconnect(&self) -> Result<(), String> {
        self.live()
    }

    /// `clientCommandAsync` gate.
    pub fn client_command_async(&self) -> Result<(), String> {
        self.live()
    }

    /// `clientThinkAsync` gate.
    pub fn client_think(&self) -> Result<(), String> {
        self.live()
    }

    /// `runFrameAsync` gate.
    pub fn run_frame(&self) -> Result<(), String> {
        self.live()
    }

    /// `consoleCommandAsync` gate.
    pub fn console_command(&self) -> Result<(), String> {
        self.live()
    }

    /// `botFrameAsync` gate (Quake Live table has no bot frame;
    /// the lifecycle `botFrame` is a no-op for that profile).
    pub fn bot_frame(&self) -> Result<(), String> {
        self.live()
    }

    /// `checkpoint` guards: the game must be initialized and the
    /// checkpoint host services bound (`host_bound` is the
    /// `hostState` field). The completed-call leg and the mapping
    /// capture are host-side.
    pub fn checkpoint(&self, host_bound: bool) -> Result<(), String> {
        if self.phase != Q3NativeGuestPhase::Running {
            return Err("Native Q3 checkpoint requires an initialized game".to_string());
        }
        if !host_bound {
            return Err("Native Q3 host has not bound checkpoint services".to_string());
        }
        Ok(())
    }

    /// `checkpoint` with the completed-call leg: checkpointing
    /// during an active call errs as
    /// `"Native Q3 checkpoint requires a completed game call"`.
    pub fn checkpoint_checked(&self, host_bound: bool, runner_depth: usize) -> Result<(), String> {
        if q3_native_is_active(runner_depth) {
            return Err("Native Q3 checkpoint requires a completed game call".to_string());
        }
        self.checkpoint(host_bound)
    }

    /// `restore` guards: a native-guest checkpoint, a freshly
    /// started module, bound checkpoint services, and a matching
    /// module identity. The mapping/allocator/processor overlay is
    /// host-side; on success the phase becomes `running`.
    pub fn restore(
        &mut self,
        kind: &str,
        saved_module: &ModuleIdentity,
        host_bound: bool,
    ) -> Result<(), String> {
        if kind != "native-guest" {
            return Err("Native Q3 restore requires a native-guest checkpoint".to_string());
        }
        if self.phase != Q3NativeGuestPhase::Created {
            return Err("Native Q3 restore requires a freshly started module".to_string());
        }
        if !host_bound {
            return Err("Native Q3 host has not bound checkpoint services".to_string());
        }
        if saved_module != &self.prepared.module {
            return Err("Native Q3 checkpoint belongs to a different module".to_string());
        }
        self.phase = Q3NativeGuestPhase::Running;
        Ok(())
    }

    /// `retire`: releases the guest process. A closed guest is
    /// already retired. The finalizer, file, and memory teardown
    /// is host-side.
    pub fn retire(&mut self) {
        if self.phase == Q3NativeGuestPhase::Closed {
            return;
        }
        self.phase = Q3NativeGuestPhase::Closed;
    }

    /// `retire` with the completed-call leg: retiring during an
    /// active call errs as
    /// `"Native Q3 guest retirement requires a completed game call"`.
    pub fn retire_checked(&mut self, runner_depth: usize) -> Result<(), String> {
        if self.phase != Q3NativeGuestPhase::Closed && q3_native_is_active(runner_depth) {
            return Err("Native Q3 guest retirement requires a completed game call".to_string());
        }
        self.retire();
        Ok(())
    }

    /// `close`: shuts the running game down (host-side), then
    /// retires the process.
    pub fn close(&mut self) {
        self.retire();
    }
}
