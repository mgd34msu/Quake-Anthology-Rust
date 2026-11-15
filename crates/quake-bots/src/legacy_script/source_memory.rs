// SPDX-License-Identifier: GPL-2.0-or-later
//! Source and indent storage from Quake III Arena
//! `botlib/l_precomp.c/h`. Port of
//! `content/legacy-script/source-memory.ts`.
//!
//! Pointer words resolve owner-local IDs. Hash heads,
//! script/indent links and skip are read from the source
//! allocation at every reached consumer. All memory access
//! passes the owner as an explicit parameter (Rust borrow
//! rules replacing the TS ambient `memory` field).

use std::collections::HashMap;

use quake_persistence::save_value::SaveReader;

use crate::legacy_script::memory::{ScriptMemory, ScriptMemoryAllocation};
use crate::legacy_script::token_memory::{
    SourceTokenContext, SourceTokenMemory, SOURCE_TOKEN_BYTES,
};

pub const SOURCE_RECORD_BYTES: usize = 3144;
pub const SOURCE_DEFINE_HASH_BUCKETS: usize = 1024;
pub const SOURCE_DEFINE_BYTES: usize = 32;
const SOURCE_INDENT_BYTES: usize = 16;
const SOURCE_PATH_BYTES: usize = 64;
const SOURCE_FILENAME: usize = 0;
const SOURCE_INCLUDE_PATH: usize = 1024;
const SOURCE_PUNCTUATIONS: usize = 2048;
const SOURCE_SCRIPT_STACK: usize = 2052;
const SOURCE_TOKENS: usize = 2056;
const SOURCE_DEFINE_HASH: usize = 2064;
const SOURCE_INDENT_STACK: usize = 2068;
const SOURCE_SKIP: usize = 2072;
const SOURCE_TOKEN: usize = 2076;

fn question<T>(
    result: Result<T, quake_persistence::save_value::SaveFormatError>,
) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

fn view_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn view_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn set_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceIndentType {
    If = 1,
    Else = 2,
    Elif = 4,
    Ifdef = 8,
    Ifndef = 16,
}

impl SourceIndentType {
    pub fn from_i32(value: i32) -> Result<SourceIndentType, String> {
        match value {
            1 => Ok(SourceIndentType::If),
            2 => Ok(SourceIndentType::Else),
            4 => Ok(SourceIndentType::Elif),
            8 => Ok(SourceIndentType::Ifdef),
            16 => Ok(SourceIndentType::Ifndef),
            _ => Err("source indent has an unsupported directive type".to_string()),
        }
    }
}

enum IndentBacking {
    Heap {
        allocation: ScriptMemoryAllocation,
    },
    Managed {
        type_id: i32,
        skip: i32,
        script: u32,
        next: u32,
    },
}

pub struct SourceIndent {
    pub id: usize,
    backing: IndentBacking,
}

impl SourceIndent {
    pub fn new_heap(id: usize, allocation: ScriptMemoryAllocation) -> SourceIndent {
        SourceIndent {
            id,
            backing: IndentBacking::Heap { allocation },
        }
    }

    pub fn new_managed(id: usize) -> SourceIndent {
        SourceIndent {
            id,
            backing: IndentBacking::Managed {
                type_id: 0,
                skip: 0,
                script: 0,
                next: 0,
            },
        }
    }

    pub fn type_id(&self, memory: &dyn ScriptMemory) -> i32 {
        match &self.backing {
            IndentBacking::Managed { type_id, .. } => *type_id,
            IndentBacking::Heap { allocation } => view_i32(memory.bytes(*allocation), 0),
        }
    }

    pub fn indent_type(&self, memory: &dyn ScriptMemory) -> SourceIndentType {
        SourceIndentType::from_i32(self.type_id(memory)).expect("indent type")
    }

    pub fn set_type(&mut self, value: SourceIndentType, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            IndentBacking::Managed { type_id, .. } => *type_id = value as i32,
            IndentBacking::Heap { allocation } => {
                set_i32(memory.bytes_mut(*allocation), 0, value as i32)
            }
        }
    }

    pub fn skip(&self, memory: &dyn ScriptMemory) -> i32 {
        match &self.backing {
            IndentBacking::Managed { skip, .. } => *skip,
            IndentBacking::Heap { allocation } => view_i32(memory.bytes(*allocation), 4),
        }
    }

    pub fn set_skip(&mut self, value: i32, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            IndentBacking::Managed { skip, .. } => *skip = value | 0,
            IndentBacking::Heap { allocation } => set_i32(memory.bytes_mut(*allocation), 4, value),
        }
    }

    pub fn script(&self, memory: &dyn ScriptMemory) -> u32 {
        match &self.backing {
            IndentBacking::Managed { script, .. } => *script,
            IndentBacking::Heap { allocation } => view_u32(memory.bytes(*allocation), 8),
        }
    }

    pub fn set_script(&mut self, value: u32, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            IndentBacking::Managed { script, .. } => *script = value,
            IndentBacking::Heap { allocation } => set_u32(memory.bytes_mut(*allocation), 8, value),
        }
    }

    pub fn next(&self, memory: &dyn ScriptMemory) -> u32 {
        match &self.backing {
            IndentBacking::Managed { next, .. } => *next,
            IndentBacking::Heap { allocation } => view_u32(memory.bytes(*allocation), 12),
        }
    }

    pub fn set_next(&mut self, value: u32, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            IndentBacking::Managed { next, .. } => *next = value,
            IndentBacking::Heap { allocation } => set_u32(memory.bytes_mut(*allocation), 12, value),
        }
    }

    pub fn free(&mut self, memory: &mut dyn ScriptMemory) {
        if let IndentBacking::Heap { allocation } = &self.backing {
            memory.free(*allocation);
        }
    }

    pub fn capture_save_state(
        &self,
        capture: &impl Fn(ScriptMemoryAllocation) -> Result<usize, String>,
    ) -> Result<serde_json::Value, String> {
        Ok(match &self.backing {
            IndentBacking::Heap { allocation } => serde_json::json!({
                "kind": "heap",
                "allocation": capture(*allocation)?,
            }),
            IndentBacking::Managed {
                type_id,
                skip,
                script,
                next,
            } => serde_json::json!({
                "kind": "managed",
                "type": type_id,
                "skip": skip,
                "script": script,
                "next": next,
            }),
        })
    }

    pub fn restore_save_state(
        id: usize,
        reader: SaveReader,
        memory: Option<&mut dyn ScriptMemory>,
        restore: &impl Fn(usize) -> Result<ScriptMemoryAllocation, String>,
    ) -> Result<SourceIndent, String> {
        let kind = question(reader.field("kind"))
            .and_then(|field| question(field.choice(&["heap", "managed"])))?;
        if kind == "managed" {
            Ok(SourceIndent {
                id,
                backing: IndentBacking::Managed {
                    type_id: question(reader.field("type"))
                        .and_then(|field| question(field.integer(i32::MIN as i64)))?
                        as i32,
                    skip: question(reader.field("skip"))
                        .and_then(|field| question(field.integer(i32::MIN as i64)))?
                        as i32,
                    script: question(reader.field("script"))
                        .and_then(|field| question(field.integer(0)))?
                        as u32,
                    next: question(reader.field("next"))
                        .and_then(|field| question(field.integer(0)))?
                        as u32,
                },
            })
        } else {
            let allocation_id = question(reader.field("allocation"))
                .and_then(|field| question(field.integer(0)))?;
            let allocation = restore(allocation_id as usize)?;
            let bytes = memory
                .as_deref()
                .ok_or_else(|| "script.indent: heap indent requires memory owner".to_string())?
                .bytes(allocation);
            if bytes.len() != SOURCE_INDENT_BYTES {
                return Err("script.indent: invalid indent extent".to_string());
            }
            Ok(SourceIndent::new_heap(id, allocation))
        }
    }
}

pub struct PrecompToken {
    pub id: usize,
    pub allocation: ScriptMemoryAllocation,
    pub token: SourceTokenMemory,
    pub context: SourceTokenContext,
    pub unsupported: Option<String>,
}

impl PrecompToken {
    pub fn from_allocation(
        id: usize,
        allocation: ScriptMemoryAllocation,
        memory: &dyn ScriptMemory,
    ) -> PrecompToken {
        let bytes = memory.bytes(allocation).to_vec();
        PrecompToken {
            id,
            allocation,
            token: SourceTokenMemory::new(bytes),
            context: SourceTokenContext {
                path: String::new(),
                column: 1,
                leading_whitespace: String::new(),
            },
            unsupported: None,
        }
    }

    pub fn local(id: usize) -> PrecompToken {
        PrecompToken {
            id,
            allocation: ScriptMemoryAllocation(
                crate::behavior::library::memory::BotMemoryAllocation { id: 0 },
            ),
            token: SourceTokenMemory::new_zero(),
            context: SourceTokenContext {
                path: String::new(),
                column: 1,
                leading_whitespace: String::new(),
            },
            unsupported: None,
        }
    }

    pub fn capture_save_state(&self) -> serde_json::Value {
        use base64::Engine;
        let (bytes, extent) = self.token.capture_save_state();
        serde_json::json!({
            "token": {
                "bytes": format!("bytes:{}", base64::engine::general_purpose::STANDARD.encode(&bytes)),
                "textExtent": extent,
            },
            "context": {
                "path": self.context.path,
                "column": self.context.column,
                "leadingWhitespace": self.context.leading_whitespace,
            },
            "unsupported": self.unsupported,
        })
    }

    pub fn restore_save_state(
        &mut self,
        reader: SaveReader,
        verify_bytes: bool,
        expected: Option<&[u8]>,
    ) -> Result<(), String> {
        let context = question(reader.field("context"))?;
        let token_reader = question(reader.field("token"))?;
        self.token
            .restore_save_state(token_reader, verify_bytes, expected)?;
        self.context = SourceTokenContext {
            path: question(context.field("path")).and_then(|field| question(field.string()))?,
            column: question(context.field("column"))
                .and_then(|field| question(field.integer(0)))? as i32,
            leading_whitespace: question(context.field("leadingWhitespace"))
                .and_then(|field| question(field.string()))?,
        };
        self.unsupported = question(reader.field("unsupported")).and_then(|field| {
            field
                .nullable(|cell| cell.string())
                .map_err(|e| e.to_string())
                .map(|text| text)
        })?;
        Ok(())
    }

    pub fn copy_from(&mut self, other: &PrecompToken) {
        self.token.copy_from(&other.token);
        self.context = other.context.clone();
        self.unsupported = other.unsupported.clone();
    }

    pub fn clear_whitespace(&mut self) {
        self.token.set_whitespace_start(0);
        self.token.set_whitespace_end(0);
        self.token.set_lines_crossed(0);
        self.context.leading_whitespace = String::new();
    }
}

pub struct PrecompDefine {
    pub id: usize,
    pub allocation: ScriptMemoryAllocation,
}

impl PrecompDefine {
    pub fn name(&self, memory: &dyn ScriptMemory) -> String {
        let bytes = memory.bytes(self.allocation);
        let start = view_u32(bytes, 0) as usize;
        assert!(
            start < bytes.len(),
            "define name pointer is outside its allocation"
        );
        let mut name = String::new();
        for index in start..bytes.len() {
            let value = bytes[index];
            if value == 0 {
                return name;
            }
            name.push(value as char);
        }
        panic!("define name has no terminator in its allocation");
    }

    pub fn flags(&self, memory: &dyn ScriptMemory) -> i32 {
        view_i32(memory.bytes(self.allocation), 4)
    }

    pub fn set_flags(&self, memory: &mut dyn ScriptMemory, value: i32) {
        set_i32(memory.bytes_mut(self.allocation), 4, value);
    }

    pub fn builtin(&self, memory: &dyn ScriptMemory) -> i32 {
        view_i32(memory.bytes(self.allocation), 8)
    }

    pub fn set_builtin(&self, memory: &mut dyn ScriptMemory, value: i32) {
        set_i32(memory.bytes_mut(self.allocation), 8, value);
    }

    pub fn numparms(&self, memory: &dyn ScriptMemory) -> i32 {
        view_i32(memory.bytes(self.allocation), 12)
    }

    pub fn set_numparms(&self, memory: &mut dyn ScriptMemory, value: i32) {
        set_i32(memory.bytes_mut(self.allocation), 12, value);
    }

    pub fn parms(&self, memory: &dyn ScriptMemory) -> u32 {
        view_u32(memory.bytes(self.allocation), 16)
    }

    pub fn set_parms(&self, memory: &mut dyn ScriptMemory, value: u32) {
        set_u32(memory.bytes_mut(self.allocation), 16, value);
    }

    pub fn tokens(&self, memory: &dyn ScriptMemory) -> u32 {
        view_u32(memory.bytes(self.allocation), 20)
    }

    pub fn set_tokens(&self, memory: &mut dyn ScriptMemory, value: u32) {
        set_u32(memory.bytes_mut(self.allocation), 20, value);
    }

    pub fn next(&self, memory: &dyn ScriptMemory) -> u32 {
        view_u32(memory.bytes(self.allocation), 24)
    }

    pub fn set_next(&self, memory: &mut dyn ScriptMemory, value: u32) {
        set_u32(memory.bytes_mut(self.allocation), 24, value);
    }

    pub fn hashnext(&self, memory: &dyn ScriptMemory) -> u32 {
        view_u32(memory.bytes(self.allocation), 28)
    }

    pub fn set_hashnext(&self, memory: &mut dyn ScriptMemory, value: u32) {
        set_u32(memory.bytes_mut(self.allocation), 28, value);
    }

    pub fn fixed(&self, memory: &dyn ScriptMemory) -> bool {
        (self.flags(memory) & 1) != 0
    }
}

pub struct PrecompMemory {
    tokens: Vec<PrecompToken>,
    defines: Vec<PrecompDefine>,
    next_token: usize,
    next_define: usize,
}

impl PrecompMemory {
    pub fn new() -> PrecompMemory {
        PrecompMemory {
            tokens: Vec::new(),
            defines: Vec::new(),
            next_token: 1,
            next_define: 1,
        }
    }

    fn allocate(&mut self, size: usize, memory: &mut dyn ScriptMemory) -> ScriptMemoryAllocation {
        memory.allocate(size, false).expect("precomp allocation")
    }

    pub fn capture_save_state(
        &self,
        capture: &impl Fn(ScriptMemoryAllocation) -> Result<usize, String>,
    ) -> Result<serde_json::Value, String> {
        let mut tokens = Vec::new();
        for token in &self.tokens {
            tokens.push(serde_json::json!({
                "id": token.id,
                "allocation": capture(token.allocation)?,
                "state": token.capture_save_state(),
            }));
        }
        let mut defines = Vec::new();
        for define in &self.defines {
            defines.push(serde_json::json!({
                "id": define.id,
                "allocation": capture(define.allocation)?,
            }));
        }
        Ok(serde_json::json!({
            "nextToken": self.next_token,
            "nextDefine": self.next_define,
            "tokens": tokens,
            "defines": defines,
        }))
    }

    pub fn restore_save_state(
        &mut self,
        value: &serde_json::Value,
        memory: &mut dyn ScriptMemory,
        restore: &impl Fn(usize) -> Result<ScriptMemoryAllocation, String>,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "script.heap");
        self.next_token = question(reader.field("nextToken"))
            .and_then(|field| question(field.integer(1)))? as usize;
        self.next_define = question(reader.field("nextDefine"))
            .and_then(|field| question(field.integer(1)))? as usize;
        self.tokens.clear();
        self.defines.clear();
        let entries = question(reader.field("tokens"))
            .and_then(|field| field.list(|cell| Ok(cell)).map_err(|e| e.to_string()))?;
        for entry in entries {
            let id =
                question(entry.field("id")).and_then(|field| question(field.integer(1)))? as usize;
            if id >= self.next_token || self.tokens.iter().any(|t| t.id == id) {
                return Err("script.heap.tokens: invalid token identity".to_string());
            }
            let allocation_id =
                question(entry.field("allocation")).and_then(|field| question(field.integer(0)))?;
            let allocation = restore(allocation_id as usize)?;
            let mut token = PrecompToken::from_allocation(id, allocation, memory);
            let state = question(entry.field("state"))?;
            let expected = memory.bytes(allocation).to_vec();
            token.restore_save_state(state, true, Some(&expected))?;
            self.tokens.push(token);
        }
        let define_entries = question(reader.field("defines"))
            .and_then(|field| field.list(|cell| Ok(cell)).map_err(|e| e.to_string()))?;
        for entry in define_entries {
            let id =
                question(entry.field("id")).and_then(|field| question(field.integer(1)))? as usize;
            if id >= self.next_define || self.defines.iter().any(|d| d.id == id) {
                return Err("script.heap.defines: invalid define identity".to_string());
            }
            let allocation_id =
                question(entry.field("allocation")).and_then(|field| question(field.integer(0)))?;
            let allocation = restore(allocation_id as usize)?;
            if memory.bytes(allocation).len() < SOURCE_DEFINE_BYTES + 1 {
                return Err("script.heap.defines: invalid define extent".to_string());
            }
            self.defines.push(PrecompDefine { id, allocation });
        }
        Ok(())
    }

    pub fn copy_token(
        &mut self,
        token: &PrecompToken,
        memory: &mut dyn ScriptMemory,
    ) -> PrecompToken {
        let id = self.next_token;
        self.next_token += 1;
        let allocation = self.allocate(SOURCE_TOKEN_BYTES, memory);
        let mut copied = PrecompToken::from_allocation(id, allocation, memory);
        copied.copy_from(token);
        copied.token.set_next(0);
        // Keep the allocation bytes in sync with the struct token,
        // like the TS memory-resident token (checkpoint byte-verify
        // reads the allocation).
        memory.bytes_mut(allocation)[..SOURCE_TOKEN_BYTES]
            .copy_from_slice(&copied.token.bytes()[..SOURCE_TOKEN_BYTES]);
        self.tokens.push(copied);
        self.token(id).clone_for_return()
    }

    pub fn token(&self, id: usize) -> &PrecompToken {
        self.tokens
            .iter()
            .find(|token| token.id == id)
            .expect("source token pointer does not identify a live token")
    }

    pub fn token_mut(&mut self, id: usize) -> &mut PrecompToken {
        self.tokens
            .iter_mut()
            .find(|token| token.id == id)
            .expect("source token pointer does not identify a live token")
    }

    pub fn chain(&self, head: u32) -> Vec<usize> {
        let mut ids = Vec::new();
        let mut remaining = self.tokens.len() + 1;
        let mut id = head as usize;
        while id != 0 {
            remaining -= 1;
            if remaining == 0 {
                panic!("source token chain contains a cycle");
            }
            let token = self.token(id);
            ids.push(id);
            id = token.token.next() as usize;
        }
        ids
    }

    pub fn free_token(&mut self, token_id: usize, memory: &mut dyn ScriptMemory) {
        if let Some(position) = self.tokens.iter().position(|t| t.id == token_id) {
            let token = self.tokens.remove(position);
            memory.free(token.allocation);
        }
    }

    pub fn free_tokens(&mut self, head: u32, memory: &mut dyn ScriptMemory) {
        let mut id = head as usize;
        while id != 0 {
            let next = self.token(id).token.next();
            self.free_token(id, memory);
            id = next as usize;
        }
    }

    pub fn allocate_define(
        &mut self,
        name: &str,
        clear: bool,
        memory: &mut dyn ScriptMemory,
    ) -> PrecompDefine {
        let id = self.next_define;
        self.next_define += 1;
        let allocation = memory
            .allocate(SOURCE_DEFINE_BYTES + name.len() + 1, false)
            .expect("define allocation");
        let define = PrecompDefine { id, allocation };
        {
            let bytes = memory.bytes_mut(allocation);
            if clear {
                bytes[..SOURCE_DEFINE_BYTES].fill(0);
            }
            set_u32(bytes, 0, SOURCE_DEFINE_BYTES as u32);
            assert!(
                SOURCE_DEFINE_BYTES + name.len() < bytes.len(),
                "copied define name exceeds its reached allocation"
            );
            for (index, character) in name.chars().enumerate() {
                let value = character as u32;
                assert!(value <= 255, "define name must contain source bytes");
                bytes[SOURCE_DEFINE_BYTES + index] = value as u8;
            }
            bytes[SOURCE_DEFINE_BYTES + name.len()] = 0;
        }
        self.defines.push(define);
        self.define(id).clone()
    }

    pub fn define(&self, id: usize) -> &PrecompDefine {
        self.defines
            .iter()
            .find(|define| define.id == id)
            .expect("source define pointer does not identify a live definition")
    }

    pub fn copy_define(
        &mut self,
        define_id: usize,
        memory: &mut dyn ScriptMemory,
    ) -> PrecompDefine {
        let source = {
            let (name, flags, builtin, numparms) = {
                let define = self.define(define_id);
                (
                    define.name(memory),
                    define.flags(memory),
                    define.builtin(memory),
                    define.numparms(memory),
                )
            };
            let (tokens, parms) = {
                let define = self.define(define_id);
                (define.tokens(memory), define.parms(memory))
            };
            (name, flags, builtin, numparms, tokens, parms)
        };
        let (name, flags, builtin, numparms, tokens, parms) = source;
        let mut copied = self.allocate_define(&name, false, memory);
        copied.set_flags(memory, flags);
        copied.set_builtin(memory, builtin);
        copied.set_numparms(memory, numparms);
        copied.set_next(memory, 0);
        copied.set_hashnext(memory, 0);
        copied.set_tokens(memory, 0);
        let token_chain = self.chain(tokens);
        let mut last: Option<usize> = None;
        for id in token_chain {
            let original = self.token(id).clone();
            let copied_token = self.copy_token(&original, memory);
            let copied_id = copied_token.id;
            if let Some(previous) = last {
                let previous_token = self
                    .tokens
                    .iter_mut()
                    .find(|token| token.id == previous)
                    .expect("copied token");
                previous_token.token.set_next(copied_id as u32);
            } else {
                copied.set_tokens(memory, copied_id as u32);
            }
            last = Some(copied_id);
        }
        copied.set_parms(memory, 0);
        let parms_chain = self.chain(parms);
        let mut last: Option<usize> = None;
        for id in parms_chain {
            let original = self.token(id).clone();
            let copied_token = self.copy_token(&original, memory);
            let copied_id = copied_token.id;
            if let Some(previous) = last {
                let previous_token = self
                    .tokens
                    .iter_mut()
                    .find(|token| token.id == previous)
                    .expect("copied token");
                previous_token.token.set_next(copied_id as u32);
            } else {
                copied.set_parms(memory, copied_id as u32);
            }
            last = Some(copied_id);
        }
        copied
    }

    /// Cross-heap define copy: globals defines are copied into an
    /// engine heap, whose macro table owns fresh IDs. Source
    /// bytes are read through `source_memory`, copies allocated
    /// through `memory`.
    pub fn copy_define_from(
        &mut self,
        source: &PrecompMemory,
        source_memory: &dyn ScriptMemory,
        define_id: usize,
        memory: &mut dyn ScriptMemory,
    ) -> PrecompDefine {
        self.copy_define_inner_from(source, source_memory, define_id, memory)
    }

    pub fn free_define(&mut self, define_id: usize, memory: &mut dyn ScriptMemory) {
        let (parms, tokens) = {
            let define = self.define(define_id);
            (define.parms(memory), define.tokens(memory))
        };
        self.free_tokens(parms, memory);
        self.free_tokens(tokens, memory);
        if let Some(position) = self.defines.iter().position(|d| d.id == define_id) {
            let define = self.defines.remove(position);
            memory.free(define.allocation);
        }
    }
}

impl PrecompMemory {
    fn copy_define_inner_from(
        &mut self,
        source: &PrecompMemory,
        source_memory: &dyn ScriptMemory,
        define_id: usize,
        memory: &mut dyn ScriptMemory,
    ) -> PrecompDefine {
        // Phase one reads only through the source memory, so a
        // caller may serve both arenas from one allocation.
        let (name, flags, builtin, numparms, token_chain, parms_chain) = {
            let define = source.define(define_id);
            (
                define.name(source_memory),
                define.flags(source_memory),
                define.builtin(source_memory),
                define.numparms(source_memory),
                source.chain(define.tokens(source_memory)),
                source.chain(define.parms(source_memory)),
            )
        };
        let tokens: Vec<PrecompToken> = token_chain
            .iter()
            .map(|id| source.token(*id).clone())
            .collect();
        let parms: Vec<PrecompToken> = parms_chain
            .iter()
            .map(|id| source.token(*id).clone())
            .collect();
        // Phase two writes only through the target memory.
        let mut copied = self.allocate_define(&name, false, memory);
        copied.set_flags(memory, flags);
        copied.set_builtin(memory, builtin);
        copied.set_numparms(memory, numparms);
        copied.set_next(memory, 0);
        copied.set_hashnext(memory, 0);
        copied.set_tokens(memory, 0);
        // Copy the token chain, re-linking each copied next word.
        let mut last: Option<usize> = None;
        for original in tokens {
            let copied_token = self.copy_token(&original, memory);
            let copied_id = copied_token.id;
            if let Some(previous) = last {
                let previous_token = self
                    .tokens
                    .iter_mut()
                    .find(|token| token.id == previous)
                    .expect("copied token");
                previous_token.token.set_next(copied_id as u32);
            } else {
                copied.set_tokens(memory, copied_id as u32);
            }
            last = Some(copied_id);
        }
        copied.set_parms(memory, 0);
        let mut last: Option<usize> = None;
        for original in parms {
            let copied_token = self.copy_token(&original, memory);
            let copied_id = copied_token.id;
            if let Some(previous) = last {
                let previous_token = self
                    .tokens
                    .iter_mut()
                    .find(|token| token.id == previous)
                    .expect("copied token");
                previous_token.token.set_next(copied_id as u32);
            } else {
                copied.set_parms(memory, copied_id as u32);
            }
            last = Some(copied_id);
        }
        copied
    }
}

impl Clone for PrecompToken {
    fn clone(&self) -> Self {
        PrecompToken {
            id: self.id,
            allocation: self.allocation,
            token: SourceTokenMemory::new(self.token.bytes().to_vec()),
            context: self.context.clone(),
            unsupported: self.unsupported.clone(),
        }
    }
}

impl Clone for PrecompDefine {
    fn clone(&self) -> Self {
        PrecompDefine {
            id: self.id,
            allocation: self.allocation,
        }
    }
}

impl PrecompToken {
    fn clone_for_return(&self) -> PrecompToken {
        self.clone()
    }
}

pub enum SourceBacking {
    Heap {
        allocation: ScriptMemoryAllocation,
    },
    Managed {
        filename: String,
        include_path: String,
        script: u32,
        tokens: u32,
        indent: u32,
        skip: i32,
    },
}

pub enum HashBacking {
    Heap { allocation: ScriptMemoryAllocation },
    Managed { heads: HashMap<i32, u32> },
}

pub struct SourceRecord {
    pub token: PrecompToken,
    backing: SourceBacking,
    hash: HashBacking,
    indents: Vec<SourceIndent>,
    next_indent: usize,
    borrowed_punctuations: Option<Vec<(String, i32)>>,
}

impl SourceRecord {
    /// Keep the heap token bytes in sync with the struct token,
    /// like the TS memory-resident token (checkpoint byte-verify
    /// reads the allocation at `SOURCE_TOKEN`).
    pub fn sync_token_bytes(&self, memory: &mut dyn ScriptMemory) {
        if let SourceBacking::Heap { allocation } = &self.backing {
            memory.bytes_mut(*allocation)[SOURCE_TOKEN..SOURCE_RECORD_BYTES]
                .copy_from_slice(&self.token.token.bytes());
        }
    }

    pub fn new_heap(
        filename: &str,
        script: u32,
        memory: &mut dyn ScriptMemory,
    ) -> Result<SourceRecord, String> {
        let allocation = memory.allocate(SOURCE_RECORD_BYTES, false)?;
        memory.bytes_mut(allocation)[..].fill(0);
        let mut record = SourceRecord {
            token: PrecompToken::local(0),
            backing: SourceBacking::Heap { allocation },
            hash: HashBacking::Managed {
                heads: HashMap::new(),
            },
            indents: Vec::new(),
            next_indent: 1,
            borrowed_punctuations: None,
        };
        record.copy_path(SOURCE_FILENAME, filename, memory);
        record.set_script(script, memory);
        let hash = memory.allocate(SOURCE_DEFINE_HASH_BUCKETS * 4, true)?;
        record.hash = HashBacking::Heap { allocation: hash };
        {
            let SourceBacking::Heap { allocation } = &record.backing else {
                unreachable!()
            };
            set_u32(memory.bytes_mut(*allocation), SOURCE_DEFINE_HASH, 1);
        }
        Ok(record)
    }

    pub fn new_managed(filename: &str, script: u32) -> SourceRecord {
        SourceRecord {
            token: PrecompToken::local(0),
            backing: SourceBacking::Managed {
                filename: filename.to_string(),
                include_path: String::new(),
                script,
                tokens: 0,
                indent: 0,
                skip: 0,
            },
            hash: HashBacking::Managed {
                heads: HashMap::new(),
            },
            indents: Vec::new(),
            next_indent: 1,
            borrowed_punctuations: None,
        }
    }

    pub fn filename(&self, memory: &dyn ScriptMemory) -> String {
        match &self.backing {
            SourceBacking::Heap { allocation } => {
                self.read_path(SOURCE_FILENAME, memory.bytes(*allocation))
            }
            SourceBacking::Managed { filename, .. } => filename.clone(),
        }
    }

    pub fn set_punctuations(
        &mut self,
        punctuations: Option<Vec<(String, i32)>>,
        memory: &mut dyn ScriptMemory,
    ) {
        if let SourceBacking::Heap { allocation } = &self.backing {
            set_u32(
                memory.bytes_mut(*allocation),
                SOURCE_PUNCTUATIONS,
                if punctuations.is_none() { 0 } else { 1 },
            );
        }
        self.borrowed_punctuations = punctuations;
    }

    pub fn punctuations(&self, memory: &dyn ScriptMemory) -> Option<&Vec<(String, i32)>> {
        if matches!(self.backing, SourceBacking::Managed { .. }) {
            return self.borrowed_punctuations.as_ref();
        }
        let SourceBacking::Heap { allocation } = &self.backing else {
            unreachable!()
        };
        let bytes = memory.bytes(*allocation);
        let pointer = view_u32(bytes, SOURCE_PUNCTUATIONS);
        if pointer == 0 {
            return None;
        }
        if pointer != 1 || self.borrowed_punctuations.is_none() {
            panic!("source punctuation pointer does not identify its borrowed table");
        }
        self.borrowed_punctuations.as_ref()
    }

    pub fn tokens(&self, memory: &dyn ScriptMemory) -> u32 {
        match &self.backing {
            SourceBacking::Heap { allocation } => {
                view_u32(memory.bytes(*allocation), SOURCE_TOKENS)
            }
            SourceBacking::Managed { tokens, .. } => *tokens,
        }
    }

    pub fn set_tokens(&mut self, value: u32, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            SourceBacking::Heap { allocation } => {
                set_u32(memory.bytes_mut(*allocation), SOURCE_TOKENS, value)
            }
            SourceBacking::Managed { tokens, .. } => *tokens = value,
        }
    }

    pub fn include_path(&self, memory: &dyn ScriptMemory) -> String {
        match &self.backing {
            SourceBacking::Heap { allocation } => {
                self.read_path(SOURCE_INCLUDE_PATH, memory.bytes(*allocation))
            }
            SourceBacking::Managed { include_path, .. } => include_path.clone(),
        }
    }

    pub fn set_include_path(
        &mut self,
        path: &str,
        memory: &mut dyn ScriptMemory,
    ) -> Result<(), String> {
        if let SourceBacking::Managed { include_path, .. } = &mut self.backing {
            let zero = path.find('\0');
            let value: String = path
                .get(..zero.unwrap_or(path.len()))
                .unwrap()
                .chars()
                .take(SOURCE_PATH_BYTES)
                .collect();
            *include_path = if value.ends_with('/') || value.ends_with('\\') {
                value
            } else {
                format!("{}/", value)
            };
            return Ok(());
        }
        let SourceBacking::Heap { allocation } = &self.backing else {
            unreachable!()
        };
        let allocation = *allocation;
        self.copy_path(SOURCE_INCLUDE_PATH, path, memory);
        let value = self.include_path(memory);
        if !value.ends_with('/') && !value.ends_with('\\') {
            if value.len() + 1 >= 1024 {
                return Err("source include path exceeds its allocation".to_string());
            }
            let bytes = memory.bytes_mut(allocation);
            bytes[SOURCE_INCLUDE_PATH + value.len()] = 47;
            bytes[SOURCE_INCLUDE_PATH + value.len() + 1] = 0;
        }
        Ok(())
    }

    pub fn script(&self, memory: &dyn ScriptMemory) -> u32 {
        match &self.backing {
            SourceBacking::Heap { allocation } => {
                view_u32(memory.bytes(*allocation), SOURCE_SCRIPT_STACK)
            }
            SourceBacking::Managed { script, .. } => *script,
        }
    }

    pub fn set_script(&mut self, value: u32, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            SourceBacking::Heap { allocation } => {
                set_u32(memory.bytes_mut(*allocation), SOURCE_SCRIPT_STACK, value)
            }
            SourceBacking::Managed { script, .. } => *script = value,
        }
    }

    pub fn skip(&self, memory: &dyn ScriptMemory) -> i32 {
        match &self.backing {
            SourceBacking::Heap { allocation } => view_i32(memory.bytes(*allocation), SOURCE_SKIP),
            SourceBacking::Managed { skip, .. } => *skip,
        }
    }

    pub fn set_skip(&mut self, value: i32, memory: &mut dyn ScriptMemory) {
        match &mut self.backing {
            SourceBacking::Heap { allocation } => {
                set_i32(memory.bytes_mut(*allocation), SOURCE_SKIP, value)
            }
            SourceBacking::Managed { skip, .. } => *skip = value | 0,
        }
    }

    pub fn hash_head(&self, bucket: i32, memory: &dyn ScriptMemory) -> u32 {
        match &self.hash {
            HashBacking::Managed { heads } => heads.get(&bucket).copied().unwrap_or(0),
            HashBacking::Heap { allocation } => {
                if let SourceBacking::Heap { allocation: record } = &self.backing {
                    if view_u32(memory.bytes(*record), SOURCE_DEFINE_HASH) != 1 {
                        panic!("source define hash pointer does not identify its allocation");
                    }
                }
                view_u32(memory.bytes(*allocation), (bucket as usize) * 4)
            }
        }
    }

    pub fn set_hash_head(&mut self, bucket: i32, id: u32, memory: &mut dyn ScriptMemory) {
        match &mut self.hash {
            HashBacking::Managed { heads } => {
                if id == 0 {
                    heads.remove(&bucket);
                } else {
                    heads.insert(bucket, id);
                }
            }
            HashBacking::Heap { allocation } => {
                let allocation = *allocation;
                set_u32(memory.bytes_mut(allocation), (bucket as usize) * 4, id);
            }
        }
    }

    pub fn has_current_indent(&self, memory: &dyn ScriptMemory) -> bool {
        self.top_indent(Some(memory))
            .map(|indent| indent.script(memory) == self.script(memory))
            .unwrap_or(false)
    }

    pub fn push_indent(
        &mut self,
        type_id: SourceIndentType,
        skip: bool,
        memory: &mut dyn ScriptMemory,
    ) -> Result<usize, String> {
        let heap = matches!(self.backing, SourceBacking::Heap { .. });
        let id = if heap {
            let allocation = memory.allocate(SOURCE_INDENT_BYTES, false)?;
            let id = self.next_indent;
            self.next_indent += 1;
            let mut indent = SourceIndent::new_heap(id, allocation);
            let top = self.indent_top(Some(&*memory));
            indent.set_next(top, &mut *memory);
            let script = self.script(&*memory);
            indent.set_script(script, &mut *memory);
            indent.set_type(type_id, &mut *memory);
            indent.set_skip(if skip { 1 } else { 0 }, &mut *memory);
            let indent_skip = indent.skip(&*memory);
            self.set_skip(self.skip(&*memory) + indent_skip, &mut *memory);
            self.set_indent_top(id as u32, Some(&mut *memory));
            self.indents.push(indent);
            id
        } else {
            let id = self.next_indent;
            self.next_indent += 1;
            let script = match &self.backing {
                SourceBacking::Managed { script, .. } => *script,
                SourceBacking::Heap { .. } => unreachable!(),
            };
            let top = self.indent_top(None);
            let indent = SourceIndent {
                id,
                backing: IndentBacking::Managed {
                    type_id: type_id as i32,
                    skip: if skip { 1 } else { 0 },
                    script,
                    next: top,
                },
            };
            if let SourceBacking::Managed {
                skip: backing_skip, ..
            } = &mut self.backing
            {
                *backing_skip += if skip { 1 } else { 0 };
            }
            self.set_indent_top(id as u32, Some(&mut *memory));
            self.indents.push(indent);
            id
        };
        Ok(id)
    }

    pub fn pop_indent(&mut self, memory: &mut dyn ScriptMemory) -> Option<(SourceIndentType, i32)> {
        let (indent_type, skip, id, indent_script) = {
            let top_id = self.indent_top(Some(&*memory)) as usize;
            if top_id == 0 {
                return None;
            }
            let position = self.indents.iter().position(|i| i.id == top_id)?;
            let indent = &self.indents[position];
            let indent_type = indent.indent_type(&*memory);
            let skip = indent.skip(&*memory);
            let indent_script = indent.script(&*memory);
            (indent_type, skip, top_id, indent_script)
        };
        if self.script(&*memory) != indent_script {
            return None;
        }
        let position = self.indents.iter().position(|i| i.id == id)?;
        let next = self.indents[position].next(&*memory);
        self.set_indent_top(next, Some(&mut *memory));
        let mut popped = self.indents.remove(position);
        popped.free(&mut *memory);
        let skip_now = self.skip(&*memory);
        self.set_skip(skip_now - skip, &mut *memory);
        Some((indent_type, skip))
    }

    pub fn free_indents(&mut self, memory: &mut dyn ScriptMemory) {
        let mut top = self.indent_top(Some(&*memory));
        while top != 0 {
            let id = top as usize;
            let position = self
                .indents
                .iter()
                .position(|i| i.id == id)
                .expect("indent live");
            let next = self.indents[position].next(&*memory);
            self.set_indent_top(next, Some(&mut *memory));
            let mut popped = self.indents.remove(position);
            popped.free(&mut *memory);
            top = next;
        }
    }

    pub fn free_hash(&mut self, memory: &mut dyn ScriptMemory) {
        if let HashBacking::Heap { allocation } = &self.hash {
            let allocation = *allocation;
            if matches!(self.backing, SourceBacking::Heap { .. }) {
                let SourceBacking::Heap { allocation: record } = &self.backing else {
                    unreachable!()
                };
                let bytes = memory.bytes(*record).to_vec();
                let pointer = view_u32(&bytes, SOURCE_DEFINE_HASH);
                if pointer == 0 {
                    return;
                }
                if pointer != 1 {
                    panic!("source define hash pointer does not identify its allocation");
                }
            }
            memory.free(allocation);
        }
    }

    pub fn free_record(&mut self, memory: &mut dyn ScriptMemory) {
        if let SourceBacking::Heap { allocation } = &self.backing {
            memory.free(*allocation);
        }
    }

    pub fn capture_save_state(
        &self,
        capture: &impl Fn(ScriptMemoryAllocation) -> Result<usize, String>,
    ) -> Result<serde_json::Value, String> {
        let backing = match &self.backing {
            SourceBacking::Heap { allocation } => serde_json::json!({
                "kind": "heap",
                "allocation": capture(*allocation)?,
            }),
            SourceBacking::Managed {
                filename,
                include_path,
                script,
                tokens,
                indent,
                skip,
            } => serde_json::json!({
                "kind": "managed",
                "filename": filename,
                "includePath": include_path,
                "script": script,
                "tokens": tokens,
                "indent": indent,
                "skip": skip,
            }),
        };
        let hash = match &self.hash {
            HashBacking::Heap { allocation } => serde_json::json!({
                "kind": "heap",
                "allocation": capture(*allocation)?,
            }),
            HashBacking::Managed { heads } => {
                let mut entries: Vec<(i32, u32)> = heads.iter().map(|(k, v)| (*k, *v)).collect();
                entries.sort();
                serde_json::json!({
                    "kind": "managed",
                    "heads": entries.into_iter().map(|(bucket, id)| serde_json::json!({"bucket": bucket, "id": id})).collect::<Vec<_>>(),
                })
            }
        };
        let mut indents = Vec::new();
        for indent in &self.indents {
            indents.push(serde_json::json!({
                "id": indent.id,
                "state": indent.capture_save_state(capture)?,
            }));
        }
        Ok(serde_json::json!({
            "backing": backing,
            "hash": hash,
            "nextIndent": self.next_indent,
            "indents": indents,
            "token": self.token.capture_save_state(),
            "punctuations": self.borrowed_punctuations,
        }))
    }

    pub fn restore_save_state(
        value: &serde_json::Value,
        memory: &mut dyn ScriptMemory,
        restore: &impl Fn(usize) -> Result<ScriptMemoryAllocation, String>,
    ) -> Result<SourceRecord, String> {
        let reader = SaveReader::with_path(value, "script.source");
        let backing_reader = question(reader.field("backing"))?;
        let (backing, token) = match question(backing_reader.field("kind"))
            .and_then(|field| question(field.choice(&["heap", "managed"])))?
            .as_str()
        {
            "heap" => {
                let allocation = restore(
                    question(backing_reader.field("allocation"))
                        .and_then(|field| question(field.integer(0)))? as usize,
                )?;
                if memory.bytes(allocation).len() != SOURCE_RECORD_BYTES {
                    return Err("script.source: invalid source extent".to_string());
                }
                let record_bytes = memory.bytes(allocation).to_vec();
                let token = PrecompToken {
                    id: 0,
                    allocation,
                    token: SourceTokenMemory::new(
                        record_bytes[SOURCE_TOKEN..SOURCE_RECORD_BYTES].to_vec(),
                    ),
                    context: SourceTokenContext {
                        path: String::new(),
                        column: 1,
                        leading_whitespace: String::new(),
                    },
                    unsupported: None,
                };
                (SourceBacking::Heap { allocation }, token)
            }
            _ => {
                let backing = SourceBacking::Managed {
                    filename: question(backing_reader.field("filename"))
                        .and_then(|field| question(field.string()))?,
                    include_path: question(backing_reader.field("includePath"))
                        .and_then(|field| question(field.string()))?,
                    script: question(backing_reader.field("script"))
                        .and_then(|field| question(field.integer(0)))?
                        as u32,
                    tokens: question(backing_reader.field("tokens"))
                        .and_then(|field| question(field.integer(0)))?
                        as u32,
                    indent: question(backing_reader.field("indent"))
                        .and_then(|field| question(field.integer(0)))?
                        as u32,
                    skip: question(backing_reader.field("skip"))
                        .and_then(|field| question(field.integer(i32::MIN as i64)))?
                        as i32,
                };
                (backing, PrecompToken::local(0))
            }
        };
        let hash_reader = question(reader.field("hash"))?;
        let hash = match question(hash_reader.field("kind"))
            .and_then(|field| question(field.choice(&["heap", "managed"])))?
            .as_str()
        {
            "heap" => {
                let allocation = restore(
                    question(hash_reader.field("allocation"))
                        .and_then(|field| question(field.integer(0)))? as usize,
                )?;
                if memory.bytes(allocation).len() != SOURCE_DEFINE_HASH_BUCKETS * 4 {
                    return Err("script.source: invalid define hash extent".to_string());
                }
                HashBacking::Heap { allocation }
            }
            _ => {
                let mut heads: HashMap<i32, u32> = HashMap::new();
                let entries = question(hash_reader.field("heads"))
                    .and_then(|field| field.list(|cell| Ok(cell)).map_err(|e| e.to_string()))?;
                for entry in entries {
                    let bucket = question(entry.field("bucket"))
                        .and_then(|field| question(field.integer(0)))?
                        as i32;
                    if bucket < 0
                        || bucket >= SOURCE_DEFINE_HASH_BUCKETS as i32
                        || heads.contains_key(&bucket)
                    {
                        return Err("script.source: invalid hash bucket".to_string());
                    }
                    let id = question(entry.field("id"))
                        .and_then(|field| question(field.integer(0)))?
                        as u32;
                    heads.insert(bucket, id);
                }
                HashBacking::Managed { heads }
            }
        };
        let next_indent = question(reader.field("nextIndent"))
            .and_then(|field| question(field.integer(1)))? as usize;
        let mut indents: Vec<SourceIndent> = Vec::new();
        let indent_entries = question(reader.field("indents"))
            .and_then(|field| field.list(|cell| Ok(cell)).map_err(|e| e.to_string()))?;
        for entry in indent_entries {
            let id =
                question(entry.field("id")).and_then(|field| question(field.integer(1)))? as usize;
            if id >= next_indent || indents.iter().any(|indent| indent.id == id) {
                return Err("script.source: invalid indent identity".to_string());
            }
            let state = question(entry.field("state"))?;
            let indent = SourceIndent::restore_save_state(id, state, Some(&mut *memory), restore)?;
            indents.push(indent);
        }
        let mut record = SourceRecord {
            token,
            backing,
            hash,
            indents,
            next_indent,
            borrowed_punctuations: None,
        };
        let heap = matches!(record.backing, SourceBacking::Heap { .. });
        {
            // Restore token state; heap records verify against allocation.
            let token_reader = question(reader.field("token"))?;
            let expected = match &record.backing {
                SourceBacking::Heap { allocation } => {
                    Some(memory.bytes(*allocation)[SOURCE_TOKEN..].to_vec())
                }
                SourceBacking::Managed { .. } => None,
            };
            let _ = heap;
            let restored = record
                .token
                .restore_save_state(token_reader, true, expected.as_deref())
                .map_err(|e| e)?;
            let _ = restored;
        }
        record.borrowed_punctuations = {
            let field = question(reader.field("punctuations"))?;
            field
                .nullable(|cell| {
                    cell.list(|entry| {
                        let text = entry.field("text")?.string()?;
                        let punctuation =
                            entry.field("punctuation")?.integer(i32::MIN as i64)? as i32;
                        Ok((text, punctuation))
                    })
                })
                .map_err(|e| e.to_string())?
        };
        Ok(record)
    }

    fn indent_top(&self, memory: Option<&dyn ScriptMemory>) -> u32 {
        match &self.backing {
            SourceBacking::Heap { allocation } => view_u32(
                memory
                    .expect("source indent stack requires heap memory")
                    .bytes(*allocation),
                SOURCE_INDENT_STACK,
            ),
            SourceBacking::Managed { indent, .. } => *indent,
        }
    }

    fn set_indent_top(&mut self, value: u32, memory: Option<&mut dyn ScriptMemory>) {
        match &mut self.backing {
            SourceBacking::Heap { allocation } => set_u32(
                memory
                    .expect("source indent stack requires heap memory")
                    .bytes_mut(*allocation),
                SOURCE_INDENT_STACK,
                value,
            ),
            SourceBacking::Managed { indent, .. } => *indent = value,
        }
    }

    fn top_indent(&self, memory: Option<&dyn ScriptMemory>) -> Option<&SourceIndent> {
        let id = self.indent_top(memory);
        if id == 0 {
            return None;
        }
        let found = self.indents.iter().find(|indent| indent.id == id as usize);
        match found {
            Some(indent) => Some(indent),
            None => panic!("source indent pointer does not identify a live allocation"),
        }
    }

    fn copy_path(&self, offset: usize, path: &str, memory: &mut dyn ScriptMemory) {
        let SourceBacking::Heap { allocation } = &self.backing else {
            panic!("stack source has no heap path");
        };
        let bytes = memory.bytes_mut(*allocation);
        let mut ended = false;
        for index in 0..SOURCE_PATH_BYTES {
            let character = if ended || index >= path.len() {
                0
            } else {
                path.chars().nth(index).unwrap() as u32
            };
            assert!(
                character <= 255,
                "source path requires source byte characters"
            );
            bytes[offset + index] = character as u8;
            if character == 0 {
                ended = true;
            }
        }
    }

    fn read_path(&self, offset: usize, bytes: &[u8]) -> String {
        let mut text = String::new();
        for index in 0..1024 {
            let character = *bytes
                .get(offset + index)
                .expect("source path is outside its allocation");
            if character == 0 {
                return text;
            }
            text.push(character as char);
        }
        panic!("source path lacks its terminator");
    }
}

#[cfg(test)]
mod tests;
