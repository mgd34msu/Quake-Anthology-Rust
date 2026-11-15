// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease botdata.
use super::*;
#[test]
fn weapons_schema() {
    let result = parse_weapons("{\n name nailgun\n number 7\n damage 10\n}\n", "q1");
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].name, "nailgun");
    assert_eq!(result.entries[0].identity_bit, 7.0);
    assert!(result.entries[0].identity_is_q1);
    let q2 = parse_weapons("{\n name blaster\n}\n", "q2");
    assert!(!q2.entries[0].identity_is_q1);
    assert_eq!(q2.entries[0].identity_classname, "blaster");
}
#[test]
fn items_and_monsters_schema() {
    let items = parse_items("{\n name health\n spawnflags 2 = mega_item\n}\n");
    assert_eq!(items.entries.len(), 1);
    assert_eq!(items.entries[0].spawnflags.len(), 1);
    let monsters = parse_monsters("{\n classname monster_shambler\n flags melee | tank\n}\n");
    assert_eq!(monsters.entries[0].classname, "monster_shambler");
    assert_eq!(monsters.entries[0].flags, vec!["melee", "tank"]);
}
#[test]
fn interactables_schema() {
    let r = parse_interactables("{\n name door\n health true\n bounds { 0 0 0 } { 8 8 8 }\n}\n");
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].health, Some(true));
    assert_eq!(
        r.entries[0].bounds,
        Some(([0.0, 0.0, 0.0], [8.0, 8.0, 8.0]))
    );
}
#[test]
fn game_rules_and_teams_schema() {
    let rules = parse_game_rules("{\n cvar dmflags\n value 8\n logic_op or\n}\n");
    assert_eq!(rules.entries.len(), 1);
    assert_eq!(rules.entries[0].conditions.len(), 1);
    let teams = parse_teams("{\n value 1\n name red\n}\n");
    assert_eq!(teams.entries[0].name, "red");
}
#[test]
fn dangers_schema() {
    let r = parse_dangers("{\n name rocket\n}\n");
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].name, "rocket");
}
#[test]
fn chats_schema() {
    let r = parse_chats("{\n locstring $bye\n chance 50\n team true\n}\n");
    assert_eq!(r.entries[0].locstring, "$bye");
    assert!(r.entries[0].team);
}
#[test]
fn settings_schema() {
    let r = parse_bot_settings("skill practice\n{\n aiming.max_acceleration 360\n}\n");
    assert_eq!(r.skills.len(), 1);
    assert_eq!(r.skills[0].skill, "practice");
    assert_eq!(r.skills[0].aiming.max_acceleration, 360.0);
    let bad = parse_bot_settings("{\n aiming.max_acceleration 1\n}\n");
    assert_eq!(bad.skills.len(), 0);
    assert_eq!(bad.errors.len(), 1);
}
#[test]
fn characters_schema() {
    let result = parse_characters("{\n name Ranger\n shirt_color 3\n bogus 1\n}\n");
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].name, "Ranger");
    assert_eq!(result.entries[0].shirt_color, 3.0);
    assert_eq!(result.entries[0].unknown.len(), 1);
    assert_eq!(result.errors.len(), 1);
}
