// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM entity token source.
//! Port of `src/compat/qvm/entity-tokens.ts` (`QvmEntityTokens`,
//! `qvmEntityTokenSyscall`): each source instance consumes its
//! own declared input with the engine's COM_Parse semantics.

use quake_core::common_parse::{CommonParseCursor, CommonParseState, ParserSaveState};

/// `QvmGameImport.G_GET_ENTITY_TOKEN` from `src/compat/qvm/abi.ts`.
pub const G_GET_ENTITY_TOKEN: i32 = 37;

/// One consumed input token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityToken {
    pub token: String,
    pub ended: bool,
}

/// Each source instance consumes its own declared input.
pub struct QvmEntityTokens {
    cursor: CommonParseCursor,
    parser: CommonParseState,
}

impl QvmEntityTokens {
    pub fn new(source: &str) -> Self {
        Self {
            cursor: CommonParseCursor::new(source),
            parser: CommonParseState::new(),
        }
    }

    pub fn entity_token(&mut self) -> EntityToken {
        let token = self.parser.parse(&mut self.cursor, true);
        let ended = self.cursor.offset().is_none();
        EntityToken { token, ended }
    }

    pub fn capture_save_state(&self) -> (String, Option<usize>, ParserSaveState) {
        (
            self.cursor.source().to_string(),
            self.cursor.offset(),
            self.parser.capture_save_state(),
        )
    }

    pub fn restore_save_state(
        &mut self,
        source: &str,
        cursor: Option<usize>,
        parser: ParserSaveState,
    ) -> Result<(), String> {
        if self.cursor.source() != source {
            return Err("entity token source changed".to_string());
        }
        self.cursor.set_offset(cursor);
        self.parser.restore_save_state(parser);
        Ok(())
    }
}

/// `qvmEntityTokenSyscall`: one token consumed into the guest
/// string buffer; returns 1 while a token remains.
pub fn qvm_entity_token_syscall(
    memory: &mut crate::qvm_memory::QvmMemory,
    code: i32,
    destination: i32,
    capacity: i32,
    tokens: &mut QvmEntityTokens,
) -> Result<Option<i32>, String> {
    if code != G_GET_ENTITY_TOKEN {
        return Ok(None);
    }
    let result = tokens.entity_token();
    write_guest_string(memory, destination, &result.token, capacity)?;
    Ok(Some(if !result.ended || !result.token.is_empty() {
        1
    } else {
        0
    }))
}

fn write_guest_string(
    memory: &mut crate::qvm_memory::QvmMemory,
    word: i32,
    text: &str,
    capacity: i32,
) -> Result<(), String> {
    let Some(offset) = memory.pointer(word)? else {
        return Err("QVM string requires a nonnull pointer".to_string());
    };
    let capacity = capacity as usize;
    let mut buffer = vec![0u8; capacity];
    crate::qvm_memory::q_strncpyz(&mut buffer, text, capacity)?;
    memory.write_bytes(offset, &buffer)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consumes_tokens_in_order() {
        let mut tokens = QvmEntityTokens::new("hello world");
        assert_eq!(tokens.entity_token().token, "hello");
        assert_eq!(tokens.entity_token().token, "world");
        let ended = tokens.entity_token();
        assert!(ended.token.is_empty());
        assert!(ended.ended);
    }

    #[test]
    fn restores_saved_cursor() {
        let mut tokens = QvmEntityTokens::new("one two");
        assert_eq!(tokens.entity_token().token, "one");
        let (source, cursor, parser) = tokens.capture_save_state();
        let mut fresh = QvmEntityTokens::new(&source);
        fresh.restore_save_state(&source, cursor, parser).unwrap();
        assert_eq!(fresh.entity_token().token, "two");
    }

    #[test]
    fn syscall_publishes_token() {
        let mut memory = crate::qvm_memory::QvmMemory::new(vec![0u8; 64]).unwrap();
        let mut tokens = QvmEntityTokens::new("spawn");
        assert_eq!(
            qvm_entity_token_syscall(&mut memory, G_GET_ENTITY_TOKEN, 1, 8, &mut tokens).unwrap(),
            Some(1)
        );
        assert_eq!(&memory.bytes()[1..6], b"spawn");
        assert_eq!(
            qvm_entity_token_syscall(&mut memory, 999, 1, 8, &mut tokens).unwrap(),
            None
        );
    }
}
