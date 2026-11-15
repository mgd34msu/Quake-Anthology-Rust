// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease world consts.
use super::*;
#[test]
fn world_consts() {
    assert_eq!(ENTITY_KIND_PLAYER, 0);
    assert_eq!(CONTENTS_LAVA, 4);
    assert_eq!(BOT_BUTTON_ATTACK, 1);
    assert_eq!(BOT_BUTTON_JUMP, 2);
    assert_eq!(BOT_BUTTON_USE, 4);
    let c = BotUsercmd::empty();
    assert_eq!(c.buttons, 0);
    assert_eq!(c.view_angles, (0.0, 0.0, 0.0));
    assert_eq!(entity_kind(true, "monster_ogre", false), ENTITY_KIND_PLAYER);
    assert_eq!(entity_kind(false, "monster_ogre", false), ENTITY_KIND_MONSTER);
    assert_eq!(entity_kind(false, "item_health", true), ENTITY_KIND_ITEM);
    assert_eq!(entity_kind(false, "func_door", false), ENTITY_KIND_INTERACTABLE);
    assert_eq!(entity_center((10.0, 20.0, 30.0), (-16.0, -16.0, -24.0), (16.0, 16.0, 32.0)), (10.0, 20.0, 34.0));
    assert_eq!(entity_head((10.0, 20.0, 30.0), (16.0, 16.0, 32.0)), (10.0, 20.0, 62.0));
    assert_eq!(entity_feet((10.0, 20.0, 30.0), (-16.0, -16.0, -24.0)), (10.0, 20.0, 6.0));
}
