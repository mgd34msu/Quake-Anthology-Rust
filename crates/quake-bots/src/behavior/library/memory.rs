// SPDX-License-Identifier: GPL-2.0-or-later
//! Botlib `l_memory.c` release32 allocation IDs and heap/hunk
//! lifetime. Port of `bots/behavior/library/memory.ts`.
//!
//! Owns parser/state bytes plus the checkpoint arena structs
//! (handles/references) used by the TS callers. Optional arenas
//! and their capacity belong to the host.

use std::collections::HashMap;

const PREFIX_BYTES: usize = 4;
const HEAP_ID: u32 = 0x12345678;
const HUNK_ID: u32 = 0x87654321;

/// Allocation kind (`"heap"` | `"hunk"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heap,
    Hunk,
}

impl BlockKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BlockKind::Heap => "heap",
            BlockKind::Hunk => "hunk",
        }
    }

    pub fn from_str(text: &str) -> Option<BlockKind> {
        match text {
            "heap" => Some(BlockKind::Heap),
            "hunk" => Some(BlockKind::Hunk),
            _ => None,
        }
    }
}

/// Allocation provenance (debug builds).
#[derive(Clone, Debug, PartialEq)]
pub struct BotProvenance {
    pub file: String,
    pub line: i64,
    pub label: String,
}

/// Debug print profile (`"message"` | `"fatal"`).
pub trait BotMemoryDebug {
    fn print(&self, severity: &str, text: &str);
    fn write_log(&self, text: &str);
}

/// Optional arena host (capacity accounting lives here).
pub trait BotMemoryHost {
    fn allocate(&self, size: usize, kind: BlockKind, clear: bool) -> Vec<u8>;
    fn release(&self, backing: &[u8], kind: BlockKind);
    fn available_memory(&self) -> usize;
}

pub struct BotMemoryOptions<'a> {
    pub host: Option<&'a dyn BotMemoryHost>,
    pub debug: Option<&'a dyn BotMemoryDebug>,
}

/// Opaque allocation handle (owner-local ID).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BotMemoryAllocation {
    pub id: usize,
}

struct AllocationRecord {
    kind: BlockKind,
    size: usize,
    provenance: Option<BotProvenance>,
    live: bool,
    backing: Vec<u8>,
}

/// One checkpoint allocation entry (`version: 1` image).
#[derive(Clone, Debug, PartialEq)]
pub struct CheckpointAllocation {
    pub kind: BlockKind,
    pub bytes: Vec<u8>,
    pub provenance: Option<BotProvenance>,
}

/// Bot memory checkpoint image (`version: 1`).
#[derive(Clone, Debug, PartialEq)]
pub struct BotMemoryCheckpoint {
    pub version: i64,
    pub allocations: Vec<CheckpointAllocation>,
}

/// Serialize a checkpoint image (TS `bot.memory` shape).
pub fn image_to_json(image: &BotMemoryCheckpoint) -> serde_json::Value {
    use base64::Engine;
    let allocations = image
        .allocations
        .iter()
        .map(|entry| {
            serde_json::json!({
                "kind": match entry.kind {
                    BlockKind::Heap => "heap",
                    BlockKind::Hunk => "hunk",
                },
                "bytes": format!(
                    "bytes:{}",
                    base64::engine::general_purpose::STANDARD.encode(&entry.bytes)
                ),
                "provenance": entry.provenance.as_ref().map(|item| serde_json::json!({
                    "file": item.file,
                    "line": item.line,
                    "label": item.label,
                })),
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "version": image.version,
        "allocations": allocations,
    })
}

/// Deserialize a checkpoint image (TS `bot.memory` shape).
pub fn image_from_json(value: &serde_json::Value) -> Result<BotMemoryCheckpoint, String> {
    use quake_persistence::save_value::SaveReader;
    let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
    let reader = SaveReader::with_path(value, "bot.memory");
    let version = reader
        .field("version")
        .map_err(err)?
        .integer(1)
        .map_err(err)?;
    let allocations = reader
        .field("allocations")
        .map_err(err)?
        .list(|entry| {
            Ok(CheckpointAllocation {
                kind: match entry.field("kind")?.choice(&["heap", "hunk"])?.as_str() {
                    "heap" => BlockKind::Heap,
                    _ => BlockKind::Hunk,
                },
                bytes: entry.field("bytes")?.bytes()?,
                provenance: entry.field("provenance")?.nullable(|source| {
                    Ok(BotProvenance {
                        file: source.field("file")?.string()?,
                        line: source.field("line")?.integer(0)?,
                        label: source.field("label")?.string()?,
                    })
                })?,
            })
        })
        .map_err(err)?;
    Ok(BotMemoryCheckpoint {
        version,
        allocations,
    })
}

/// Capture: image plus live-allocation reference map.
pub struct BotMemoryCapture {
    pub image: BotMemoryCheckpoint,
    references: HashMap<usize, usize>,
}

/// Restore handle set over freshly allocated buffers.
pub struct BotMemoryRestore {
    allocations: Vec<BotMemoryAllocation>,
}

impl BotMemoryRestore {
    pub fn allocation(&self, reference: usize) -> Result<BotMemoryAllocation, String> {
        if reference < self.allocations.len() {
            Ok(self.allocations[reference])
        } else {
            Err("Saved bot allocation reference is invalid".to_string())
        }
    }
}

pub struct BotMemory<'a> {
    records: Vec<AllocationRecord>,
    live: Vec<usize>,
    disposed: bool,
    host: Option<&'a dyn BotMemoryHost>,
    debug: Option<&'a dyn BotMemoryDebug>,
}

impl<'a> BotMemory<'a> {
    pub fn new(options: BotMemoryOptions<'a>) -> Self {
        BotMemory {
            records: Vec::new(),
            live: Vec::new(),
            disposed: false,
            host: options.host,
            debug: options.debug,
        }
    }

    fn record(&self, allocation: BotMemoryAllocation) -> Result<&AllocationRecord, String> {
        match self.records.get(allocation.id) {
            Some(record) if record.live => Ok(record),
            _ => Err("Bot memory allocation has been freed".to_string()),
        }
    }

    fn record_mut(
        &mut self,
        allocation: BotMemoryAllocation,
    ) -> Result<&mut AllocationRecord, String> {
        match self.records.get_mut(allocation.id) {
            Some(record) if record.live => Ok(record),
            _ => Err("Bot memory allocation has been freed".to_string()),
        }
    }

    /// Payload bytes (without the four-byte prefix); panics when
    /// the allocation was freed, matching the TS getter.
    pub fn bytes(&self, allocation: BotMemoryAllocation) -> &[u8] {
        &self
            .record(allocation)
            .expect("Bot memory allocation has been freed")
            .backing[PREFIX_BYTES..]
    }

    pub fn bytes_mut(&mut self, allocation: BotMemoryAllocation) -> &mut [u8] {
        &mut self
            .record_mut(allocation)
            .expect("Bot memory allocation has been freed")
            .backing[PREFIX_BYTES..]
    }

    pub fn allocate(
        &mut self,
        size: usize,
        kind: BlockKind,
        clear: bool,
        provenance: Option<BotProvenance>,
    ) -> Result<BotMemoryAllocation, String> {
        if self.disposed {
            return Err("Bot memory owner is disposed".to_string());
        }
        if size > 0x7fffffff_usize - PREFIX_BYTES {
            return Err(
                "Bot memory allocation must fit a signed source size with its four-byte prefix"
                    .to_string(),
            );
        }
        let mut backing = match self.host {
            Some(host) => host.allocate(size + PREFIX_BYTES, kind, clear),
            None => vec![0; size + PREFIX_BYTES],
        };
        if backing.len() != size + PREFIX_BYTES {
            return Err("Bot memory host returned an allocation of the wrong size".to_string());
        }
        backing[..4].copy_from_slice(
            &if kind == BlockKind::Heap {
                HEAP_ID
            } else {
                HUNK_ID
            }
            .to_le_bytes(),
        );
        if clear {
            backing[PREFIX_BYTES..].fill(0);
        }
        let id = self.records.len();
        self.records.push(AllocationRecord {
            kind,
            size,
            provenance,
            live: true,
            backing,
        });
        self.live.push(id);
        Ok(BotMemoryAllocation { id })
    }

    pub fn free(&mut self, allocation: Option<BotMemoryAllocation>) -> Result<(), String> {
        let Some(allocation) = allocation else {
            if let Some(debug) = self.debug {
                debug.print("fatal", "FreeMemory: invalid memory block\n");
                return Ok(());
            }
            return Err(
                "Bot memory allocation belongs to another owner or has been freed".to_string(),
            );
        };
        let Some(record) = self.records.get(allocation.id) else {
            if let Some(debug) = self.debug {
                debug.print("fatal", "FreeMemory: invalid memory block\n");
                return Ok(());
            }
            return Err(
                "Bot memory allocation belongs to another owner or has been freed".to_string(),
            );
        };
        if !record.live {
            if let Some(debug) = self.debug {
                debug.print("fatal", "FreeMemory: invalid memory block\n");
                return Ok(());
            }
            return Err(
                "Bot memory allocation belongs to another owner or has been freed".to_string(),
            );
        }
        let id = u32::from_le_bytes([
            record.backing[0],
            record.backing[1],
            record.backing[2],
            record.backing[3],
        ]);
        if id != HEAP_ID {
            return Ok(());
        }
        if record.kind != BlockKind::Heap {
            return Err("Bot memory heap ID does not belong to a heap allocation".to_string());
        }
        let Some(record) = self.records.get_mut(allocation.id) else {
            return Err(
                "Bot memory allocation belongs to another owner or has been freed".to_string(),
            );
        };
        let host = self.host.map(|host| host as &dyn BotMemoryHost);
        Self::release_inner(host, record);
        record.live = false;
        self.live.retain(|live| *live != allocation.id);
        Ok(())
    }

    fn release_inner(host: Option<&dyn BotMemoryHost>, record: &mut AllocationRecord) {
        if let Some(host) = host {
            host.release(&record.backing, record.kind);
            return;
        }
        record.backing.fill(0xaa);
    }

    pub fn reset_hunk(&mut self) {
        let hunk: Vec<usize> = self
            .live
            .iter()
            .copied()
            .filter(|id| self.records[*id].kind == BlockKind::Hunk)
            .collect();
        let host = self.host.map(|host| host as &dyn BotMemoryHost);
        for id in hunk {
            if let Some(record) = self.records.get_mut(id) {
                Self::release_inner(host, record);
                record.live = false;
            }
        }
        self.live.retain(|id| self.records[*id].live);
    }

    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        let host = self.host.map(|host| host as &dyn BotMemoryHost);
        for id in self.live.clone() {
            if let Some(record) = self.records.get_mut(id) {
                Self::release_inner(host, record);
                record.live = false;
            }
        }
        self.live.clear();
        self.disposed = true;
    }

    pub fn available_memory(&self) -> Result<usize, String> {
        match self.host {
            Some(host) => Ok(host.available_memory()),
            None => Err(
                "Bot AvailableMemory requires a host arena with capacity accounting".to_string(),
            ),
        }
    }

    pub fn live_allocations(&self) -> usize {
        self.live.len()
    }

    pub fn allocated_bytes(&self) -> usize {
        self.live.iter().map(|id| self.records[*id].size).sum()
    }

    pub fn print_used_memory_size(&self) {
        let Some(debug) = self.debug else {
            return;
        };
        debug.print(
            "message",
            &format!(
                "total allocated memory: {} KB\n",
                self.allocated_bytes() >> 10
            ),
        );
        debug.print(
            "message",
            &format!(
                "total botlib memory: {} KB\n",
                (self.allocated_bytes() + PREFIX_BYTES * self.live.len()) >> 10
            ),
        );
        debug.print(
            "message",
            &format!("total memory blocks: {}\n", self.live.len()),
        );
    }

    pub fn memory_byte_size(
        &self,
        allocation: Option<BotMemoryAllocation>,
    ) -> Result<usize, String> {
        if self.debug.is_none() {
            return Err("MemoryByteSize requires the bot memory manager profile".to_string());
        }
        match allocation.and_then(|allocation| self.records.get(allocation.id)) {
            Some(record) if record.live => Ok(record.size + PREFIX_BYTES),
            _ => Ok(0),
        }
    }

    pub fn checkpoint(&self) -> Result<BotMemoryCapture, String> {
        if self.disposed {
            return Err("Cannot checkpoint disposed bot memory".to_string());
        }
        let mut references = HashMap::new();
        let mut allocations = Vec::new();
        for (index, id) in self.live.iter().enumerate() {
            let record = &self.records[*id];
            references.insert(*id, index);
            allocations.push(CheckpointAllocation {
                kind: record.kind,
                bytes: record.backing[PREFIX_BYTES..].to_vec(),
                provenance: record.provenance.clone(),
            });
        }
        Ok(BotMemoryCapture {
            image: BotMemoryCheckpoint {
                version: 1,
                allocations,
            },
            references,
        })
    }

    pub fn restore(&mut self, image: &BotMemoryCheckpoint) -> Result<BotMemoryRestore, String> {
        if self.disposed || !self.live.is_empty() || image.version != 1 {
            return Err(
                "Bot memory restore requires a fresh owner and supported image".to_string(),
            );
        }
        for entry in &image.allocations {
            if entry.bytes.len() > 0x7fffffff_usize - PREFIX_BYTES {
                return Err("Invalid saved bot allocation".to_string());
            }
        }
        let mut allocations = Vec::new();
        for entry in &image.allocations {
            let allocation = self.allocate(
                entry.bytes.len(),
                entry.kind,
                false,
                entry.provenance.clone(),
            )?;
            self.bytes_mut(allocation).copy_from_slice(&entry.bytes);
            allocations.push(allocation);
        }
        Ok(BotMemoryRestore { allocations })
    }
}

impl BotMemoryCapture {
    pub fn from_reference_map(
        references: HashMap<usize, usize>,
        image: BotMemoryCheckpoint,
    ) -> BotMemoryCapture {
        BotMemoryCapture { image, references }
    }

    pub fn reference(&self, allocation: BotMemoryAllocation) -> Result<usize, String> {
        self.references
            .get(&allocation.id)
            .copied()
            .ok_or_else(|| "Bot checkpoint references an unowned or freed allocation".to_string())
    }
}
