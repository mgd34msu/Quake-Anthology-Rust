// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle goldens for source records (`source-memory.ts`).
//! Expected values captured from the TypeScript implementation
//! with Bun (`/tmp/oracles/source_golden.ts`); comparisons exact.

use super::*;
use crate::behavior::library::memory::{BlockKind, BotMemory, BotMemoryOptions};
use crate::legacy_script::memory::{ScriptMemory, ScriptMemoryAllocation};

/// Vec-backed `ScriptMemory` mirroring the JS test adapter.
/// Ids are 0-based so `BotMemory` checkpoints can reference them.
struct VecMemory {
    next: u32,
    blocks: Vec<(u32, Vec<u8>)>,
}

impl VecMemory {
    fn new() -> Self {
        VecMemory {
            next: 0,
            blocks: Vec::new(),
        }
    }

    fn live(&self) -> usize {
        self.blocks.len()
    }
}

impl ScriptMemory for VecMemory {
    fn allocate(&mut self, size: usize, clear: bool) -> Result<ScriptMemoryAllocation, String> {
        let id = self.next;
        self.next += 1;
        let bytes = if clear {
            vec![0u8; size]
        } else {
            vec![0xAAu8; size]
        };
        self.blocks.push((id, bytes));
        Ok(ScriptMemoryAllocation(
            crate::behavior::library::memory::BotMemoryAllocation { id: id as usize },
        ))
    }

    fn free(&mut self, allocation: ScriptMemoryAllocation) {
        let id = allocation.0.id as u32;
        self.blocks.retain(|(block_id, _)| *block_id != id);
    }

    fn bytes(&self, allocation: ScriptMemoryAllocation) -> &[u8] {
        let id = allocation.0.id as u32;
        self.blocks
            .iter()
            .find(|(block_id, _)| *block_id == id)
            .map(|(_, bytes)| bytes.as_slice())
            .expect("allocation live")
    }

    fn bytes_mut(&mut self, allocation: ScriptMemoryAllocation) -> &mut [u8] {
        let id = allocation.0.id as u32;
        self.blocks
            .iter_mut()
            .find(|(block_id, _)| *block_id == id)
            .map(|(_, bytes)| bytes.as_mut_slice())
            .expect("allocation live")
    }
}

fn capture_for(ids: usize) -> crate::behavior::library::memory::BotMemoryCapture {
    let mut bot = BotMemory::new(BotMemoryOptions {
        host: None,
        debug: None,
    });
    for _ in 0..ids {
        bot.allocate(1, BlockKind::Heap, true, None).unwrap();
    }
    bot.checkpoint().unwrap()
}

#[test]
fn heap_basics_golden() {
    let mut memory = VecMemory::new();
    let mut record = SourceRecord::new_heap("/a/b.ls", 7, &mut memory).unwrap();
    assert_eq!(record.filename(&memory), "/a/b.ls");
    assert_eq!(record.script(&memory), 7);
    assert_eq!(memory.live(), 2);
    assert_eq!(record.tokens(&memory), 0);
    assert_eq!(record.include_path(&memory), "");
    assert_eq!(record.skip(&memory), 0);
    assert!(record.punctuations(&memory).is_none());
    assert_eq!(record.hash_head(42, &memory), 0);
    record.set_hash_head(42, 123, &mut memory);
    assert_eq!(record.hash_head(42, &memory), 123);
    assert_eq!(record.hash_head(43, &memory), 0);
    record.set_hash_head(42, 0, &mut memory);
    assert_eq!(record.hash_head(42, &memory), 0);
    record.set_include_path("/x/y", &mut memory).unwrap();
    assert_eq!(record.include_path(&memory), "/x/y/");
    record.set_include_path("/x/y/", &mut memory).unwrap();
    assert_eq!(record.include_path(&memory), "/x/y/");
    record.set_tokens(5, &mut memory);
    assert_eq!(record.tokens(&memory), 5);
    record.free_hash(&mut memory);
    assert_eq!(memory.live(), 1);
    record.free_record(&mut memory);
    assert_eq!(memory.live(), 0);
}

#[test]
fn indent_stack_golden() {
    let mut memory = VecMemory::new();
    let mut record = SourceRecord::new_heap("c.ls", 3, &mut memory).unwrap();
    record
        .push_indent(SourceIndentType::If, true, &mut memory)
        .unwrap();
    assert_eq!(record.skip(&memory), 1);
    assert_eq!(memory.live(), 3);
    assert!(record.has_current_indent(&memory));
    record
        .push_indent(SourceIndentType::Else, false, &mut memory)
        .unwrap();
    assert_eq!(record.skip(&memory), 1);
    assert_eq!(memory.live(), 4);
    let popped = record.pop_indent(&mut memory).unwrap();
    assert_eq!(popped, (SourceIndentType::Else, 0));
    assert_eq!(record.skip(&memory), 1);
    assert_eq!(memory.live(), 3);
    let popped = record.pop_indent(&mut memory).unwrap();
    assert_eq!(popped, (SourceIndentType::If, 1));
    assert_eq!(record.skip(&memory), 0);
    assert_eq!(memory.live(), 2);
    assert!(record.pop_indent(&mut memory).is_none());
    let before = memory.live();
    record
        .push_indent(SourceIndentType::Ifdef, true, &mut memory)
        .unwrap();
    record
        .push_indent(SourceIndentType::Elif, false, &mut memory)
        .unwrap();
    record
        .push_indent(SourceIndentType::Ifndef, true, &mut memory)
        .unwrap();
    assert_eq!(memory.live(), before + 3);
    record.free_indents(&mut memory);
    assert_eq!(memory.live(), before);
    // freeIndents does not reset skip (matches TS)
    assert_eq!(record.skip(&memory), 2);
}

#[test]
fn managed_golden() {
    let mut memory = VecMemory::new();
    let mut record = SourceRecord::new_managed("m.ls", 9);
    assert_eq!(record.filename(&memory), "m.ls");
    assert_eq!(record.script(&memory), 9);
    assert_eq!(record.include_path(&memory), "");
    assert_eq!(record.tokens(&memory), 0);
    assert_eq!(record.skip(&memory), 0);
    record.set_include_path("dir", &mut memory).unwrap();
    assert_eq!(record.include_path(&memory), "dir/");
    record.set_include_path("dir\\", &mut memory).unwrap();
    assert_eq!(record.include_path(&memory), "dir\\");
    record
        .push_indent(SourceIndentType::If, true, &mut memory)
        .unwrap();
    assert_eq!(record.skip(&memory), 1);
    let popped = record.pop_indent(&mut memory).unwrap();
    assert_eq!(popped, (SourceIndentType::If, 1));
    assert_eq!(record.skip(&memory), 0);
}

#[test]
fn copy_define_chain_golden() {
    let mut memory = VecMemory::new();
    let mut precomp = PrecompMemory::new();
    let define = precomp.allocate_define("MYDEF", true, &mut memory);
    define.set_flags(&mut memory, 1);
    let seed = PrecompToken::local(0);
    let mut token_a = precomp.copy_token(&seed, &mut memory);
    precomp.token_mut(token_a.id).token.write_string("first");
    let mut token_b = precomp.copy_token(&token_a, &mut memory);
    precomp.token_mut(token_b.id).token.write_string("second");
    precomp
        .token_mut(token_a.id)
        .token
        .set_next(token_b.id as u32);
    define.set_tokens(&mut memory, token_a.id as u32);
    let copied = precomp.copy_define(define.id, &mut memory);
    assert_eq!(copied.name(&memory), "MYDEF");
    assert_eq!(copied.flags(&memory), 1);
    let chain: Vec<String> = precomp
        .chain(copied.tokens(&memory))
        .iter()
        .map(|id| precomp.token(*id).token.string())
        .collect();
    assert_eq!(chain, vec!["first".to_string(), "second".to_string()]);
    assert_eq!(copied.next(&memory), 0);
    assert_eq!(copied.hashnext(&memory), 0);
    assert_ne!(copied.id, define.id);
    assert_eq!(memory.live(), 6);
    precomp.free_define(define.id, &mut memory);
    assert_eq!(memory.live(), 3);
}

#[test]
fn capture_restore_heap_golden() {
    let mut memory = VecMemory::new();
    let mut record = SourceRecord::new_heap("/a/b.ls", 7, &mut memory).unwrap();
    record
        .push_indent(SourceIndentType::If, true, &mut memory)
        .unwrap();
    record.set_hash_head(3, 99, &mut memory);
    let capture = capture_for(3);
    let saved = record
        .capture_save_state(&|allocation: ScriptMemoryAllocation| capture.reference(allocation.0))
        .unwrap();
    let restored = SourceRecord::restore_save_state(&saved, &mut memory, &|index: usize| {
        // allocations by live index: 0 record, 1 hash, 2 indent
        Ok(ScriptMemoryAllocation(
            crate::behavior::library::memory::BotMemoryAllocation { id: index },
        ))
    })
    .unwrap();
    assert_eq!(restored.filename(&memory), "/a/b.ls");
    assert_eq!(restored.script(&memory), 7);
    assert_eq!(restored.skip(&memory), 1);
    assert_eq!(restored.hash_head(3, &memory), 99);
    assert!(restored.has_current_indent(&memory));
}
