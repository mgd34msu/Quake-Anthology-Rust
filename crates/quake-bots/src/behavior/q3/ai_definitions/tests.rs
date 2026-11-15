// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-definitions constants.

use super::*;

#[test]
fn constants_match_source() {
    assert_eq!(BOT_SETTINGS_PATH_LENGTH, 144);
    assert_eq!(MAX_PROXMINES, 64);
    assert_eq!(BotFlag::STRAFERIGHT as i32, 1);
    assert_eq!(BotLongTermGoal::GETFLAG as i32, 4);
    assert_eq!(TEAM_HELP_TIME, 60);
    assert_eq!(CTF_GETFLAG_TIME, 600);
    assert_eq!(BotPresenceType::CROUCH as i32, 4);
    assert_eq!(BotInventory::ARMOR as i32, 1);
    assert_eq!(BotInventory::ENEMY_HORIZONTAL_DIST as i32, 200);
    assert_eq!(BotInventory::NUM_VISIBLE_TEAMMATES as i32, 203);
    assert_eq!(BotModelIndex::CHAINGUN2 as i32, 53);
    assert_eq!(BotCharacteristic::VIEW_FACTOR as i32, 4);
    assert_eq!(BotCharacteristic::WALKER as i32, 48);
    assert_eq!(BOT_CHAT_ESCAPE, '\u{0019}');
    assert_eq!(BotMatchContext::CTF as i32, 256);
    assert_eq!(BotMessage::CTF as i32, 300);
    assert_eq!(BotMatchSubtype::ONEFLAG_CTF_GOTFLAG, 65535);
    assert_eq!(BotSynonymContext::ALL as u32, 0xffffffff);
}
