// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client parse-entity ring.
//! Port of `src/network/q3/parse-entities.ts`
//! (`SourceParseEntities`, `MAX_PARSE_ENTITIES`).

use crate::q3_state::EntityState;

/// `MAX_PARSE_ENTITIES` in `src/network/q3/parse-entities.ts`.
pub const MAX_PARSE_ENTITIES: i32 = 2048;

/// Client-active allocation, including the partially written next
/// entity cell.
pub struct SourceParseEntities {
    cells: Vec<EntityState>,
    pub number: i32,
}

impl SourceParseEntities {
    pub fn new() -> Self {
        Self {
            cells: vec![EntityState::zero(0); MAX_PARSE_ENTITIES as usize],
            number: 0,
        }
    }

    /// Ring cell at `absolute_index & (MAX_PARSE_ENTITIES - 1)`.
    pub fn at(&self, absolute_index: i32) -> &EntityState {
        &self.cells[(absolute_index & (MAX_PARSE_ENTITIES - 1)) as usize]
    }

    pub fn at_mut(&mut self, absolute_index: i32) -> &mut EntityState {
        let index = (absolute_index & (MAX_PARSE_ENTITIES - 1)) as usize;
        &mut self.cells[index]
    }

    pub fn advance(&mut self) {
        self.number = self.number.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        let zero = EntityState::zero(0);
        for cell in &mut self.cells {
            cell.copy_from(&zero);
        }
        self.number = 0;
    }
}

impl Default for SourceParseEntities {
    fn default() -> Self {
        Self::new()
    }
}
