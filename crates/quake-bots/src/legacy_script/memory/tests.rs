// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle goldens for script storage (`memory.ts`).
//! Expected values captured from the TypeScript implementation
//! with Bun (`/tmp/oracles/mem_golden.ts`); comparisons exact.

use super::*;
use crate::legacy_script::memory::{
    compress_script_text, storage_allocate, ScriptMemory, ScriptMemoryAllocation,
    SourceScriptStorage,
};

/// Vec-backed `ScriptMemory` mirroring the TS test adapter.
struct VecMemory {
    next: u32,
    blocks: Vec<(u32, Vec<u8>)>,
}

impl VecMemory {
    fn new() -> Self {
        VecMemory {
            next: 1,
            blocks: Vec::new(),
        }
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
        self.blocks
            .retain(|(id, _)| *id as usize != allocation.0.id);
    }

    fn bytes(&self, allocation: ScriptMemoryAllocation) -> &[u8] {
        self.blocks
            .iter()
            .find(|(id, _)| *id as usize == allocation.0.id)
            .map(|(_, b)| b.as_slice())
            .expect("allocation live")
    }

    fn bytes_mut(&mut self, allocation: ScriptMemoryAllocation) -> &mut [u8] {
        self.blocks
            .iter_mut()
            .find(|(id, _)| *id as usize == allocation.0.id)
            .map(|(_, b)| b.as_mut_slice())
            .expect("allocation live")
    }
}

#[test]
fn compress_text_golden() {
    let cases = [
        ("hello world", "hello world"),
        ("a  b\tc", "a b c"),
        ("x\n\n  y", "x\ny"),
        ("// comment\nz", "\nz"),
        ("a /* mid */ b", "a b"),
        ("\"q  u\"end", "\"q  u\"end"),
        ("a//tail", "a"),
        ("a/*one*/b/*two*/c", "abc"),
        ("  \n\n  lead", "\nlead"),
        ("s\"a  b\"c", "s\"a  b\"c"),
        ("a\rb", "a\nb"),
        ("unterminated /* x", "unterminated"),
    ];
    for (input, output) in cases {
        assert_eq!(compress_script_text(input), output, "input: {input:?}");
    }
}

#[test]
fn allocate_golden() {
    let mut memory = VecMemory::new();
    let storage = storage_allocate(11, "/path/to/file.ls", &mut memory).unwrap();
    assert_eq!(storage.path(), "/path/to/file.ls");
    assert_eq!(storage.length(), 11);
    assert_eq!(storage.offset(), 0);
    assert_eq!(storage.last_offset(), 0);
    assert_eq!(storage.line(), 1);
    assert!(!storage.token_available());
    assert_eq!(storage.buffer().len(), 11);
    assert_eq!(storage.next_script(), 0);
    let allocation = storage.allocation;
    drop(storage);
    let bytes = memory.bytes(allocation).to_vec();
    // Header bytes 1024..1076 golden (BUFFER..TOKEN start)
    let header: Vec<u8> = bytes[1024..1076].to_vec();
    assert_eq!(
        header,
        vec![
            100, 8, 0, 0, // BUFFER = 2148
            100, 8, 0, 0, // SCRIPT_POINTER = 2148
            111, 8, 0, 0, // END_POINTER = 2159
            100, 8, 0, 0, // LAST_SCRIPT_POINTER = 2148
            0x00, 0x00, 0x00, 0x00, // whitespace
            0x00, 0x00, 0x00, 0x00, // end whitespace
            0x0b, 0x00, 0x00, 0x00, // LENGTH = 11
            0x01, 0x00, 0x00, 0x00, // LINE = 1
            0x01, 0x00, 0x00, 0x00, // LAST_LINE = 1
            0x00, 0x00, 0x00, 0x00, // TOKEN_AVAILABLE
            0x00, 0x00, 0x00, 0x00, // FLAGS
            0x00, 0x00, 0x00, 0x00, // PUNCTUATIONS
            0x00, 0x00, 0x00, 0x00, // PUNCTUATION_TABLE
        ]
    );
}

#[test]
fn copy_text_golden() {
    let mut memory = VecMemory::new();
    let mut storage = storage_allocate(11, "/path/to/file.ls", &mut memory).unwrap();
    storage.copy_text("hello world").unwrap();
    assert_eq!(storage.text(), "hello world");
    assert_eq!(storage.buffer(), b"hello world".to_vec());
    // Length mismatch error matches TS wording
    let err = storage.copy_text("short").unwrap_err();
    assert_eq!(err, "script text does not match its allocated length");
}

#[test]
fn offset_whitespace_golden() {
    let mut memory = VecMemory::new();
    let mut storage = storage_allocate(11, "/path/to/file.ls", &mut memory).unwrap();
    storage.copy_text("hello world").unwrap();
    storage.set_offset(4);
    storage.set_line(9);
    assert_eq!(storage.offset(), 4);
    assert_eq!(storage.line(), 9);
    // lastOffset untouched (still 0) => linesCrossed = 9 - 1 = 8
    assert_eq!(storage.lines_crossed(), 8);
    storage.begin_token();
    assert_eq!(storage.last_offset(), 4);
    assert_eq!(storage.lines_crossed(), 0);
    storage.set_offset(10);
    storage.end_whitespace();
    // beginToken set last_offset=4; script pointer=10; linesCrossed 0 now
    assert_eq!(storage.last_offset(), 4);
    assert_eq!(storage.lines_crossed(), 0);
    // nextWhitespaceChar: pointer was set to 4 (2148+4) by beginToken, end=10
    let first = storage.next_whitespace_char();
    assert_eq!(first, 'o' as u8 as i32);
    let second = storage.next_whitespace_char();
    assert_eq!(second, ' ' as u8 as i32);
    // pointer at 6, end at 10: 'o','r','l' then 'd'... wait text hello world offset 4='o',5=' ',6='w'
    let third = storage.next_whitespace_char();
    assert_eq!(third, 'w' as u8 as i32);
}

#[test]
fn punctuations_golden() {
    let mut memory = VecMemory::new();
    let mut storage = storage_allocate(3, "c.ls", &mut memory).unwrap();
    let mut heads = vec![0i32; 256];
    heads[65] = 7;
    heads[66] = 9;
    heads[255] = 12345;
    storage.set_default_punctuations(&heads).unwrap();
    assert_eq!(storage.punctuation_head(65), 7);
    assert_eq!(storage.punctuation_head(66), 9);
    assert_eq!(storage.punctuation_head(255), 12345);
    assert_eq!(storage.punctuation_head(0), 0);
}

#[test]
fn compress_storage_golden() {
    let text = "a  // hi\nb /* x */ \"q  q\"  ";
    let mut memory = VecMemory::new();
    let mut storage = storage_allocate(text.len(), "c.ls", &mut memory).unwrap();
    storage.copy_text(text).unwrap();
    storage.compress();
    assert_eq!(
        storage.buffer(),
        vec![
            97, 10, 98, 32, 34, 113, 32, 32, 113, 34, 0, 47, 42, 32, 120, 32, 42, 47, 32, 34, 113,
            32, 32, 113, 34, 32, 32
        ]
    );
    assert_eq!(storage.length(), 10);
    assert_eq!(storage.text(), "a\nb \"q  q\"");
}
