// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for behavior assets.
use super::*;
use std::collections::HashSet;
#[test]
fn keys_and_lists() {
    assert_eq!(
        asset_key("Bots\\NAVIGation\\X.txt"),
        "bots/navigation/x.txt"
    );
    assert_eq!(asset_key("./Bots/x.txt"), "bots/x.txt");
    let paths = ["bots/a.txt", "bots/b.txt", "other/c.txt"].map(str::to_string);
    let listed = asset_list(&paths, &HashSet::new(), "bots", ".txt");
    assert_eq!(listed, vec!["a.txt", "b.txt"]);
    let entry = asset_hash_entry("a", b"bc");
    assert_eq!(entry.len(), 8 + 1 + 2);
}
