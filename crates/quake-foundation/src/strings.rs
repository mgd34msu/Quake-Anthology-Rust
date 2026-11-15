// SPDX-License-Identifier: GPL-2.0-or-later
//! Interned string identities.
//! Port of `src/foundation/strings.ts`.
//!
//! Text is admitted once and every runtime comparison afterwards is a
//! `u32` identity check. Name classes are computed at admission, never
//! re-derived per query. Ids belong to this table lifetime; persist the
//! string, never the process-local id.

use std::collections::HashMap;

/// The invalid/absent string identity.
pub const STRING_NONE: u32 = 0;

pub const NAME_MONSTER: u32 = 1 << 0;
pub const NAME_PLAYER_START: u32 = 1 << 1;
pub const NAME_ITEM_FLAG: u32 = 1 << 2;
pub const NAME_BRUSH_PATH: u32 = 1 << 3;
pub const NAME_SEXED_SOUND: u32 = 1 << 4;
pub const NAME_INFO_FLAG: u32 = 1 << 5;
pub const NAME_FUNC: u32 = 1 << 6;
pub const NAME_TEAM_RED_EXACT: u32 = 1 << 7;
pub const NAME_TEAM_BLUE_EXACT: u32 = 1 << 8;
pub const NAME_TEAM_RED_ALIAS: u32 = 1 << 9;
pub const NAME_TEAM_BLUE_ALIAS: u32 = 1 << 10;
pub const NAME_TEAM_COLOR_NAMESPACE: u32 = 1 << 11;
pub const NAME_Q1_AMMO: u32 = 1 << 12;

/// Classifies an admitted name once, mirroring the C table's stored bits.
pub fn quake_name_flags(text: &str) -> u32 {
    let mut flags = 0u32;
    if text.starts_with('*') {
        flags |= NAME_SEXED_SOUND;
    }
    if text.starts_with("monster_") {
        flags |= NAME_MONSTER;
    }
    if text.starts_with("info_player_") {
        flags |= NAME_PLAYER_START;
    }
    if text.starts_with("item_flag_") {
        flags |= NAME_ITEM_FLAG;
    }
    if text.starts_with("info_flag") {
        flags |= NAME_INFO_FLAG;
    }
    if text.starts_with("func") {
        flags |= NAME_FUNC;
    }
    if text.starts_with("q1:ammo/") {
        flags |= NAME_Q1_AMMO;
    }
    if text.len() > 2 && text.starts_with('*') && (text.ends_with('p') || text.ends_with('P')) {
        flags |= NAME_BRUSH_PATH;
    }
    match text {
        "red" | "team:red" => flags |= NAME_TEAM_RED_ALIAS | NAME_TEAM_RED_EXACT,
        "blue" | "team:blue" => flags |= NAME_TEAM_BLUE_ALIAS | NAME_TEAM_BLUE_EXACT,
        "5" | "q2:1" | "q3:1" => flags |= NAME_TEAM_RED_ALIAS,
        "14" | "q2:2" | "q3:2" => flags |= NAME_TEAM_BLUE_ALIAS,
        "q2" | "q3" => flags |= NAME_TEAM_COLOR_NAMESPACE,
        _ => {}
    }
    flags
}

/// Exact byte identity, with no case folding or path normalization;
/// normalize at the domain boundary before interning. The optional
/// classifier runs once per distinct string at admission.
pub struct StringTable {
    ids: HashMap<String, u32>,
    texts: Vec<String>,
    flags: Vec<u32>,
    classify: Box<dyn Fn(&str) -> u32>,
}

impl StringTable {
    pub fn new() -> Self {
        Self::with_classifier(quake_name_flags)
    }

    pub fn with_classifier<F: Fn(&str) -> u32 + 'static>(classify: F) -> Self {
        // `texts[0]` is the empty string backing STRING_NONE.
        Self {
            ids: HashMap::new(),
            texts: vec![String::new()],
            flags: vec![0u32; 64],
            classify: Box::new(classify),
        }
    }

    pub fn count(&self) -> u32 {
        (self.texts.len() - 1) as u32
    }

    pub fn intern(&mut self, text: &str) -> u32 {
        if let Some(&existing) = self.ids.get(text) {
            return existing;
        }
        let id = self.texts.len() as u32;
        // u32 space cannot be exhausted in practice, but mirror the TS guard.
        assert!(id != u32::MAX, "String identity space exhausted");
        self.texts.push(text.to_string());
        if (id as usize) >= self.flags.len() {
            let new_len = self.flags.len() * 2;
            self.flags.resize(new_len, 0);
        }
        let f = (self.classify)(text);
        self.flags[id as usize] = f;
        self.ids.insert(text.to_string(), id);
        id
    }

    /// Returns STRING_NONE without admitting the text.
    pub fn find(&self, text: &str) -> u32 {
        self.ids.get(text).copied().unwrap_or(STRING_NONE)
    }

    /// Binds a static name list once; the returned ids stay valid for the table lifetime.
    pub fn bind_names(&mut self, names: &[&str]) -> Vec<u32> {
        names.iter().map(|n| self.intern(n)).collect()
    }

    pub fn text(&self, id: u32) -> &str {
        self.texts
            .get(id as usize)
            .unwrap_or_else(|| panic!("String id is outside this table: {}", id))
    }

    pub fn name_flags(&self, id: u32) -> u32 {
        self.flags.get(id as usize).copied().unwrap_or(0)
    }
}

impl Default for StringTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intern_round_trips() {
        let mut table = StringTable::new();
        let a = table.intern("monster_ogre");
        let b = table.intern("monster_ogre");
        assert_eq!(a, b);
        assert_eq!(table.text(a), "monster_ogre");
        assert_ne!(table.name_flags(a) & NAME_MONSTER, 0);
        assert_eq!(table.find("missing"), STRING_NONE);
    }

    #[test]
    fn name_flags_match_ts() {
        assert_ne!(quake_name_flags("*sound") & NAME_SEXED_SOUND, 0);
        assert_ne!(
            quake_name_flags("info_player_deathmatch") & NAME_PLAYER_START,
            0
        );
        assert_ne!(quake_name_flags("red") & NAME_TEAM_RED_EXACT, 0);
        assert_ne!(quake_name_flags("q1:ammo/nails") & NAME_Q1_AMMO, 0);
        assert_eq!(
            quake_name_flags("q2") & NAME_TEAM_COLOR_NAMESPACE,
            NAME_TEAM_COLOR_NAMESPACE
        );
    }
}
