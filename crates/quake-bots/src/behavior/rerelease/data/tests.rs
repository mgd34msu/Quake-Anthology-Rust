// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease data.
use super::*;
#[test]
fn flags_and_text() {
    assert_eq!(ITEM_FLAGS.len(), 15);
    assert_eq!(WEAPON_FLAGS[10], "rocket_jump");
    assert_eq!(INTERACTIONS.len(), 5);
    let read = |_: &str| -> Option<Vec<u8>> { Some(vec![b'a', b'b', 0, 0]) };
    assert_eq!(read_bot_source_text(&read, "x"), Some("ab".to_string()));
    assert_eq!(BOT_WEAPON_BINDINGS.len(), 21);
    assert_eq!(BOT_WEAPON_BINDINGS[0].name, "blaster");
    assert_eq!(BOT_WEAPON_BINDINGS[20].classname, "weapon_grapple");
    let miss = |_: &str| -> Option<Vec<u8>> { None };
    assert_eq!(read_bot_source_text(&miss, "x"), None);
}
