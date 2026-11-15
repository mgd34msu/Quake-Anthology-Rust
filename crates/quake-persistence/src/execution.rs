// SPDX-License-Identifier: GPL-2.0-or-later
//! Execution and guest checkpoint readers.
//! Port of `src/persistence/execution.ts` (`readModule`, `readApi`,
//! `readNativeCallAbi`, `readNativeAbi`, `readLayout`, `readGuest`).

use serde_json::Value;

use quake_contracts::content::is_content_digest;

use crate::save_profiles::read_random;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// A module identity: id, artifact path, digest, revision.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleIdentity {
    pub id: String,
    pub artifact_path: String,
    pub digest: String,
    pub revision: String,
}

/// Game API identities per kind.
#[derive(Clone, Debug, PartialEq)]
pub enum GameApiIdentity {
    Q1Netquake { program_version: i64, system_crc: i64 },
    Q1Quakeworld { program_version: i64, system_crc: i64 },
    Q2ClassicGame { version: i64 },
    Q2RereleaseGame { version: i64 },
    Q2RereleaseCgame { version: i64 },
    Q3Qagame { version: i64 },
    Q3Cgame { version: i64 },
    Q3Ui { version: i64 },
}

/// Native call ABI.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeCallAbi {
    pub kind: String,
    pub image: String,
    pub pointer_bytes: i64,
    pub call: String,
}

/// One guest layout field.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestLayoutField {
    pub name: String,
    pub byte_offset: i64,
    pub storage: String,
    pub count: i64,
}

/// A guest value layout: `GuestLayout` plus its byte-order contract.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestLayout {
    pub id: String,
    pub byte_length: i64,
    pub alignment: i64,
    pub pointer_bytes: i64,
    pub byte_order: String,
    pub fields: Vec<GuestLayoutField>,
}

/// A guest value layout: scalar storage or a full layout.
#[derive(Clone, Debug, PartialEq)]
pub enum GuestValueLayout {
    Scalar { storage: String },
    Aggregate { layout: GuestLayout },
}

/// Saved guest callback reference.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedGuestCallbackReference {
    TypeScript { provider: String, callback: String },
    Quakec { module: ModuleIdentity, function_index: i64 },
    Qvm { module: ModuleIdentity, instruction_index: i64 },
    NativeGuest {
        module: ModuleIdentity,
        byte_offset: i128,
        abi: NativeCallAbi,
    },
}

/// Saved guest callback binding.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedGuestCallbackBinding {
    pub id: String,
    pub reference: SavedGuestCallbackReference,
    pub parameters: Vec<GuestValueLayout>,
    pub result: Option<GuestValueLayout>,
}

/// Guest private state.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestPrivateState {
    pub module: ModuleIdentity,
    pub format: String,
    pub bytes: Vec<u8>,
}

/// Read a module identity.
pub fn read_module(reader: &SaveReader<'_>) -> Result<ModuleIdentity, SaveFormatError> {
    let digest_reader = reader.field("digest")?;
    let digest = match digest_reader.raw() {
        Some(Value::String(text)) if is_content_digest(text) => text.clone(),
        _ => return digest_reader.fail("expected a SHA-256 content digest"),
    };
    Ok(ModuleIdentity {
        id: namespaced(&reader.field("id")?)?,
        artifact_path: reader.field("artifactPath")?.string()?,
        digest,
        revision: reader.field("revision")?.string()?,
    })
}

/// Read a game API identity.
pub fn read_api(reader: &SaveReader<'_>) -> Result<GameApiIdentity, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&[
            "q1-netquake",
            "q1-quakeworld",
            "q2-classic-game",
            "q2-rerelease-game",
            "q2-rerelease-cgame",
            "q3-qagame",
            "q3-cgame",
            "q3-ui",
        ])?;
    match kind.as_str() {
        "q1-netquake" => Ok(GameApiIdentity::Q1Netquake {
            program_version: reader.field("programVersion")?.literal_i64(6)?,
            system_crc: reader.field("systemCrc")?.literal_i64(5927)?,
        }),
        "q1-quakeworld" => Ok(GameApiIdentity::Q1Quakeworld {
            program_version: reader.field("programVersion")?.literal_i64(6)?,
            system_crc: reader.field("systemCrc")?.literal_i64(54730)?,
        }),
        "q2-classic-game" => Ok(GameApiIdentity::Q2ClassicGame {
            version: reader.field("version")?.literal_i64(3)?,
        }),
        "q2-rerelease-game" => Ok(GameApiIdentity::Q2RereleaseGame {
            version: reader.field("version")?.literal_i64(2023)?,
        }),
        "q2-rerelease-cgame" => Ok(GameApiIdentity::Q2RereleaseCgame {
            version: reader.field("version")?.literal_i64(2022)?,
        }),
        "q3-qagame" => Ok(GameApiIdentity::Q3Qagame {
            version: reader.field("version")?.choice_i64(&[7, 8])?,
        }),
        "q3-cgame" => Ok(GameApiIdentity::Q3Cgame {
            version: reader.field("version")?.choice_i64(&[3, 4])?,
        }),
        _ => Ok(GameApiIdentity::Q3Ui {
            version: reader.field("version")?.choice_i64(&[4, 6])?,
        }),
    }
}

/// Read a native call ABI.
pub fn read_native_call_abi(reader: &SaveReader<'_>) -> Result<NativeCallAbi, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["windows-i386", "windows-x86-64", "linux-i386", "linux-x86-64"])?;
    match kind.as_str() {
        "windows-i386" => Ok(NativeCallAbi {
            kind,
            image: reader.field("image")?.literal_string("pe32")?,
            pointer_bytes: reader.field("pointerBytes")?.literal_i64(4)?,
            call: reader
                .field("call")?
                .choice(&["cdecl", "stdcall", "thiscall", "fastcall"])?,
        }),
        "windows-x86-64" => Ok(NativeCallAbi {
            kind,
            image: reader.field("image")?.literal_string("pe32+")?,
            pointer_bytes: reader.field("pointerBytes")?.literal_i64(8)?,
            call: reader.field("call")?.literal_string("microsoft-x64")?,
        }),
        "linux-i386" => Ok(NativeCallAbi {
            kind,
            image: reader.field("image")?.literal_string("elf32")?,
            pointer_bytes: reader.field("pointerBytes")?.literal_i64(4)?,
            call: reader.field("call")?.literal_string("system-v-i386")?,
        }),
        _ => Ok(NativeCallAbi {
            kind,
            image: reader.field("image")?.literal_string("elf64")?,
            pointer_bytes: reader.field("pointerBytes")?.literal_i64(8)?,
            call: reader.field("call")?.literal_string("system-v-x86-64")?,
        }),
    }
}

/// Read a native ABI: a windows-i386 entry requires cdecl.
pub fn read_native_abi(reader: &SaveReader<'_>) -> Result<NativeCallAbi, SaveFormatError> {
    let abi = read_native_call_abi(reader)?;
    if abi.kind == "windows-i386" && abi.call != "cdecl" {
        return reader.fail("module entry requires cdecl");
    }
    Ok(abi)
}

fn read_storage(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    reader.choice(&[
        "int8", "uint8", "int16", "uint16", "int32", "uint32", "int64", "uint64", "float32",
        "float64", "pointer",
    ])
}

/// Read a guest layout.
pub fn read_layout(reader: &SaveReader<'_>) -> Result<GuestLayout, SaveFormatError> {
    Ok(GuestLayout {
        id: namespaced(&reader.field("id")?)?,
        byte_length: reader.field("byteLength")?.integer(0)?,
        alignment: reader.field("alignment")?.integer(1)?,
        pointer_bytes: reader.field("pointerBytes")?.choice_i64(&[4, 8])?,
        byte_order: reader.field("byteOrder")?.literal_string("little-endian")?,
        fields: reader.field("fields")?.list(|field| {
            Ok(GuestLayoutField {
                name: field.field("name")?.string()?,
                byte_offset: field.field("byteOffset")?.integer(0)?,
                storage: read_storage(&field.field("storage")?)?,
                count: field.field("count")?.integer(0)?,
            })
        })?,
    })
}

fn read_value_layout(reader: &SaveReader<'_>) -> Result<GuestValueLayout, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["scalar", "aggregate"])?;
    if kind == "scalar" {
        Ok(GuestValueLayout::Scalar {
            storage: read_storage(&reader.field("storage")?)?,
        })
    } else {
        Ok(GuestValueLayout::Aggregate {
            layout: read_layout(&reader.field("layout")?)?,
        })
    }
}

fn read_callback_reference(
    reader: &SaveReader<'_>,
) -> Result<SavedGuestCallbackReference, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["typescript", "quakec", "qvm", "native-guest"])?;
    match kind.as_str() {
        "typescript" => Ok(SavedGuestCallbackReference::TypeScript {
            provider: namespaced(&reader.field("provider")?)?,
            callback: namespaced(&reader.field("callback")?)?,
        }),
        "quakec" => Ok(SavedGuestCallbackReference::Quakec {
            module: read_module(&reader.field("module")?)?,
            function_index: reader.field("functionIndex")?.integer(0)?,
        }),
        "qvm" => Ok(SavedGuestCallbackReference::Qvm {
            module: read_module(&reader.field("module")?)?,
            instruction_index: reader.field("instructionIndex")?.integer(0)?,
        }),
        _ => Ok(SavedGuestCallbackReference::NativeGuest {
            module: read_module(&reader.field("module")?)?,
            byte_offset: reader.field("byteOffset")?.bigint()?,
            abi: read_native_call_abi(&reader.field("abi")?)?,
        }),
    }
}

fn read_callback(reader: &SaveReader<'_>) -> Result<SavedGuestCallbackBinding, SaveFormatError> {
    let result_field = reader.field("result")?;
    let result = if result_field.raw() == Some(&Value::String("void".to_string())) {
        None
    } else {
        Some(read_value_layout(&result_field)?)
    };
    Ok(SavedGuestCallbackBinding {
        id: namespaced(&reader.field("id")?)?,
        reference: read_callback_reference(&reader.field("reference")?)?,
        parameters: reader
            .field("parameters")?
            .list(|entry| read_value_layout(&entry))?,
        result,
    })
}

fn read_private(reader: &SaveReader<'_>) -> Result<GuestPrivateState, SaveFormatError> {
    Ok(GuestPrivateState {
        module: read_module(&reader.field("module")?)?,
        format: namespaced(&reader.field("format")?)?,
        bytes: reader.field("bytes")?.bytes()?,
    })
}

fn read_region_permissions(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    reader.choice(&[
        "none",
        "read",
        "read-write",
        "read-execute",
        "read-write-execute",
        "execute",
    ])
}

/// One heap layout mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct HeapMapping {
    pub base: i128,
    pub byte_length: i64,
    pub permissions: String,
    pub label: String,
}

/// One allocator hint.
#[derive(Clone, Debug, PartialEq)]
pub struct AllocatorHint {
    pub alignment: i128,
    pub base: i128,
    pub byte_length: i64,
}

/// One allocator slab.
#[derive(Clone, Debug, PartialEq)]
pub struct AllocatorSlab {
    pub base: i128,
    pub used: Vec<u8>,
    pub next: i64,
}

/// One heap block.
#[derive(Clone, Debug, PartialEq)]
pub struct HeapBlock {
    pub base: i128,
    pub size: i64,
    pub heap: i128,
}

/// One windows FLS slot.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowsFlsSlot {
    pub index: i64,
    pub callback: Option<i128>,
    pub value: Option<i128>,
}

/// Windows heap tables.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowsHeapTables {
    pub heaps: Vec<i128>,
    pub reservations: Vec<(i128, i64)>,
    pub tls: Vec<i64>,
    pub fls: Vec<WindowsFlsSlot>,
    pub last_error: i64,
}

/// The native heap image.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeGuestHeapImage {
    pub layout: Vec<HeapMapping>,
    pub hints: Vec<AllocatorHint>,
    pub slabs: Vec<AllocatorSlab>,
    pub free_pages: Vec<i64>,
    pub blocks: Vec<HeapBlock>,
    pub windows: Option<WindowsHeapTables>,
}

/// A guest checkpoint.
#[derive(Clone, Debug)]
pub enum GuestCheckpoint {
    TypeScript {
        module: ModuleIdentity,
        random: Vec<quake_contracts::numeric::RandomState>,
        callbacks: Vec<SavedGuestCallbackBinding>,
        api: GameApiIdentity,
        state: GuestPrivateState,
    },
    Quakec {
        module: ModuleIdentity,
        random: Vec<quake_contracts::numeric::RandomState>,
        callbacks: Vec<SavedGuestCallbackBinding>,
        api: GameApiIdentity,
        globals: Vec<u8>,
        entities: Vec<u8>,
        entity_stride_bytes: i64,
        entity_count: i64,
        strings: Vec<u8>,
        statement: i64,
        function_index: i64,
        argument_count: i64,
        call_stack: Vec<(i64, i64)>,
        locals: Vec<u8>,
        host_state: GuestPrivateState,
    },
    Qvm {
        module: ModuleIdentity,
        random: Vec<quake_contracts::numeric::RandomState>,
        callbacks: Vec<SavedGuestCallbackBinding>,
        api: GameApiIdentity,
        abi_profile: String,
        data: Vec<u8>,
        instruction_index: i64,
        program_stack: i64,
        operand_stack: Vec<i64>,
        host_state: GuestPrivateState,
    },
    NativeGuest {
        module: ModuleIdentity,
        random: Vec<quake_contracts::numeric::RandomState>,
        callbacks: Vec<SavedGuestCallbackBinding>,
        version: i64,
        abi: NativeCallAbi,
        regions: Vec<(i128, String, Vec<u8>)>,
        heap: Option<NativeGuestHeapImage>,
        processor_layout: GuestLayout,
        processor_state: Vec<u8>,
        runtime_state: GuestPrivateState,
    },
}

fn read_native_heap(reader: &SaveReader<'_>) -> Result<Option<NativeGuestHeapImage>, SaveFormatError> {
    let version = reader.field("version")?;
    if version.raw().is_none() {
        return Ok(None);
    }
    version.literal_i64(2)?;
    let heap = reader.field("heap")?;
    let allocator = heap.field("allocator")?;
    let windows = heap.field("windows")?.nullable(|windows| {
        let fls_field = windows.field("fls")?;
        let fls = if fls_field.raw().is_none() {
            Vec::new()
        } else {
            fls_field.list(|slot| {
                Ok(WindowsFlsSlot {
                    index: slot.field("index")?.integer(0)?,
                    callback: slot.field("callback")?.nullable(|v| v.bigint())?,
                    value: slot.field("value")?.nullable(|v| v.bigint())?,
                })
            })?
        };
        Ok(WindowsHeapTables {
            heaps: windows.field("heaps")?.list(|value| value.bigint())?,
            reservations: windows.field("reservations")?.list(|entry| {
                Ok((
                    entry.field("base")?.bigint()?,
                    entry.field("size")?.integer(1)?,
                ))
            })?,
            tls: windows.field("tls")?.list(|value| value.integer(0))?,
            fls,
            last_error: windows.field("lastError")?.integer(0)?,
        })
    })?;
    Ok(Some(NativeGuestHeapImage {
        layout: heap.field("layout")?.list(|mapping| {
            Ok(HeapMapping {
                base: mapping.field("base")?.bigint()?,
                byte_length: mapping.field("byteLength")?.integer(1)?,
                permissions: read_region_permissions(&mapping.field("permissions")?)?,
                label: mapping.field("label")?.string()?,
            })
        })?,
        hints: allocator.field("hints")?.list(|hint| {
            Ok(AllocatorHint {
                alignment: hint.field("alignment")?.bigint()?,
                base: hint.field("base")?.bigint()?,
                byte_length: hint.field("byteLength")?.integer(1)?,
            })
        })?,
        slabs: allocator.field("slabs")?.list(|slab| {
            Ok(AllocatorSlab {
                base: slab.field("base")?.bigint()?,
                used: slab.field("used")?.bytes()?,
                next: slab.field("next")?.integer(0)?,
            })
        })?,
        free_pages: allocator.field("freePages")?.list(|page| page.integer(0))?,
        blocks: heap.field("blocks")?.list(|block| {
            Ok(HeapBlock {
                base: block.field("base")?.bigint()?,
                size: block.field("size")?.integer(0)?,
                heap: block.field("heap")?.bigint()?,
            })
        })?,
        windows,
    }))
}

/// Read a guest checkpoint.
pub fn read_guest(reader: &SaveReader<'_>) -> Result<GuestCheckpoint, SaveFormatError> {
    let module = read_module(&reader.field("module")?)?;
    let random = reader.field("random")?.list(|entry| read_random(&entry))?;
    let callbacks = reader
        .field("callbacks")?
        .list(|entry| read_callback(&entry))?;
    let kind = reader
        .field("kind")?
        .choice(&["typescript", "quakec", "qvm", "native-guest"])?;
    match kind.as_str() {
        "typescript" => Ok(GuestCheckpoint::TypeScript {
            module,
            random,
            callbacks,
            api: read_api(&reader.field("api")?)?,
            state: read_private(&reader.field("state")?)?,
        }),
        "quakec" => {
            let api = read_api(&reader.field("api")?)?;
            match &api {
                GameApiIdentity::Q1Netquake { .. } | GameApiIdentity::Q1Quakeworld { .. } => {}
                _ => return reader.fail("QuakeC checkpoint requires a Q1 API"),
            }
            Ok(GuestCheckpoint::Quakec {
                module,
                random,
                callbacks,
                api,
                globals: reader.field("globals")?.bytes()?,
                entities: reader.field("entities")?.bytes()?,
                entity_stride_bytes: reader.field("entityStrideBytes")?.integer(1)?,
                entity_count: reader.field("entityCount")?.integer(0)?,
                strings: reader.field("strings")?.bytes()?,
                statement: reader.field("statement")?.integer(i64::MIN)?,
                function_index: reader.field("functionIndex")?.integer(0)?,
                argument_count: reader.field("argumentCount")?.integer(0)?,
                call_stack: reader.field("callStack")?.list(|frame| {
                    Ok((
                        frame.field("statement")?.integer(i64::MIN)?,
                        frame.field("functionIndex")?.integer(0)?,
                    ))
                })?,
                locals: reader.field("locals")?.bytes()?,
                host_state: read_private(&reader.field("hostState")?)?,
            })
        }
        "qvm" => {
            let api = read_api(&reader.field("api")?)?;
            match &api {
                GameApiIdentity::Q3Qagame { .. }
                | GameApiIdentity::Q3Cgame { .. }
                | GameApiIdentity::Q3Ui { .. } => {}
                _ => return reader.fail("QVM checkpoint requires a Q3 API"),
            }
            let abi_reader = reader.field("abiProfile")?;
            let abi_profile = if abi_reader.raw().is_none() {
                "q3-modern".to_string()
            } else {
                abi_reader.choice(&["q3-modern", "q3-1.16n-base"])?
            };
            Ok(GuestCheckpoint::Qvm {
                module,
                random,
                callbacks,
                api,
                abi_profile,
                data: reader.field("data")?.bytes()?,
                instruction_index: reader.field("instructionIndex")?.integer(i64::MIN)?,
                program_stack: reader.field("programStack")?.integer(0)?,
                operand_stack: reader
                    .field("operandStack")?
                    .list(|value| value.integer(i64::MIN))?,
                host_state: read_private(&reader.field("hostState")?)?,
            })
        }
        _ => Ok(GuestCheckpoint::NativeGuest {
            module,
            random,
            callbacks,
            version: 2,
            abi: read_native_abi(&reader.field("abi")?)?,
            regions: reader.field("regions")?.list(|region| {
                Ok((
                    region.field("base")?.bigint()?,
                    read_region_permissions(&region.field("permissions")?)?,
                    region.field("bytes")?.bytes()?,
                ))
            })?,
            heap: read_native_heap(reader)?,
            processor_layout: read_layout(&reader.field("processorLayout")?)?,
            processor_state: reader.field("processorState")?.bytes()?,
            runtime_state: read_private(&reader.field("runtimeState")?)?,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn module_value() -> Value {
        json!({
            "id": "q3:mod",
            "artifactPath": "mods/q3/mod.qvm",
            "digest": format!("sha256:{}", "a".repeat(64)),
            "revision": "1",
        })
    }

    #[test]
    fn module_and_api() {
        let value = module_value();
        let reader = SaveReader::with_path(&value, "module");
        let parsed = read_module(&reader).unwrap();
        assert_eq!(parsed.id, "q3:mod");
        assert_eq!(parsed.digest.len(), 71);
        let api = json!({"kind": "q3-qagame", "version": 7});
        let api = read_api(&SaveReader::with_path(&api, "api")).unwrap();
        assert_eq!(api, GameApiIdentity::Q3Qagame { version: 7 });
        let abi = json!({"kind": "linux-x86-64", "image": "elf64", "pointerBytes": 8, "call": "system-v-x86-64"});
        let abi = read_native_abi(&SaveReader::with_path(&abi, "abi")).unwrap();
        assert_eq!(abi.kind, "linux-x86-64");
        let bad = json!({"kind": "windows-i386", "image": "pe32", "pointerBytes": 4, "call": "stdcall"});
        assert!(read_native_abi(&SaveReader::with_path(&bad, "abi")).is_err());
    }

    #[test]
    fn layout_and_callbacks() {
        let layout = json!({
            "id": "guest:layout",
            "byteLength": 16,
            "alignment": 4,
            "pointerBytes": 4,
            "byteOrder": "little-endian",
            "fields": [{"name": "x", "byteOffset": 0, "storage": "int32", "count": 1}],
        });
        let parsed = read_layout(&SaveReader::with_path(&layout, "layout")).unwrap();
        assert_eq!(parsed.fields[0].storage, "int32");
        let callback = json!({
            "id": "guest:cb",
            "reference": {"kind": "typescript", "provider": "q3:core", "callback": "q3:think"},
            "parameters": [{"kind": "scalar", "storage": "int32"}],
            "result": "void",
        });
        let bound = read_callback(&SaveReader::with_path(&callback, "cb")).unwrap();
        assert_eq!(bound.reference, SavedGuestCallbackReference::TypeScript {
            provider: "q3:core".to_string(),
            callback: "q3:think".to_string(),
        });
        assert_eq!(bound.result, None);
    }

    #[test]
    fn guest_kinds() {
        let base = json!({
            "module": module_value(),
            "random": [],
            "callbacks": [],
        });
        let mut qvm = base.clone();
        qvm["kind"] = json!("qvm");
        qvm["api"] = json!({"kind": "q3-cgame", "version": 3});
        qvm["data"] = json!("bytes:AQ==");
        qvm["instructionIndex"] = json!(7);
        qvm["programStack"] = json!(0);
        qvm["operandStack"] = json!([]);
        qvm["hostState"] = json!({
            "module": module_value(),
            "format": "qvm:state",
            "bytes": "bytes:AQ==",
        });
        let parsed = read_guest(&SaveReader::with_path(&qvm, "guest")).unwrap();
        match parsed {
            GuestCheckpoint::Qvm { api, abi_profile, .. } => {
                assert_eq!(api, GameApiIdentity::Q3Cgame { version: 3 });
                assert_eq!(abi_profile, "q3-modern");
            }
            _ => panic!("expected qvm"),
        }
        let mut wrong_api = qvm.clone();
        wrong_api["api"] = json!({"kind": "q1-netquake", "programVersion": 6, "systemCrc": 5927});
        assert!(read_guest(&SaveReader::with_path(&wrong_api, "guest")).is_err());
    }
}
