// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease knowledge.
use super::*;
#[test]
fn knowledge_aggregates() {
    let files = BotDataFiles {
        weapons: "{\n name nailgun\n number 7\n}\n".to_string(),
        settings: "skill practice\n{\n aiming.max_acceleration 360\n}\n".to_string(),
        characters: "{\n name Ranger\n}\n".to_string(),
        items: "{\n name health\n}\n".to_string(),
        monsters: "{\n classname monster_shambler\n}\n".to_string(),
        interactables: String::new(),
        game_rules: String::new(),
        teams: String::new(),
        chats: String::new(),
        dangers: String::new(),
    };
    let k = BotKnowledge::new(&files, "q1", &|_| None);
    assert_eq!(k.characters_count(), 1);
    assert!(k.weapon_by_name("nailgun").is_some());
    assert!(k.item("health").is_some());
    assert!(k.monster("monster_shambler").is_some());
    assert_eq!(k.skill_names(), vec!["practice"]);
    assert!(k.danger("rocket").is_none());
    let (ty, _, _, _) = k.game_mode(&|_| 0.0);
    assert_eq!(ty, "deathmatch");
    assert_eq!(k.team_index(1.0), -1);
    let pick_ctx = BotWeaponContext {
        items: 128,
        ammo: HashMap::new(),
        range: 500.0,
        height_delta: 0.0,
        in_water: false,
        has_protection: false,
        target_in_water: false,
        allow_melee: true,
    };
    // nailgun (number 7) lacks priority in the fixture -> nothing to pick
    assert!(choose_weapon(&k.weapons, &pick_ctx).is_none());
}

#[test]
fn load_quake1_knowledge_cases() {
    let miss = |_: &str| None::<Vec<u8>>;
    assert_eq!(load_quake1_knowledge(&miss).unwrap().map(|_| ()), None);
    let weapons_only = |path: &str| if path == "bots/weapons.txt" { Some(b"{}".to_vec()) } else { None };
    assert!(load_quake1_knowledge(&weapons_only).is_err());
    let mounted = |path: &str| match path {
        "bots/weapons.txt" => Some(b"{}".to_vec()),
        "bots/settings_PC.txt" => Some(b"skill practice\n{\n aiming.max_acceleration 360\n}\n".to_vec()),
        _ => None,
    };
    let knowledge = load_quake1_knowledge(&mounted).unwrap().expect("mounted knowledge");
    assert_eq!(knowledge.skill_names(), vec!["practice"]);
}

#[test]
fn load_quake1_settings_fallback_chain() {
    // PC absent: Consoles wins; both absent: Nintendo wins.
    let consoles = |path: &str| match path {
        "bots/weapons.txt" => Some(b"{}".to_vec()),
        "bots/settings_Consoles.txt" => Some(b"skill console\n{\n aiming.max_acceleration 360\n}\n".to_vec()),
        _ => None,
    };
    let knowledge = load_quake1_knowledge(&consoles)
        .unwrap()
        .expect("consoles settings");
    assert_eq!(knowledge.skill_names(), vec!["console"]);
    let nintendo = |path: &str| match path {
        "bots/weapons.txt" => Some(b"{}".to_vec()),
        "bots/settings_Nintendo.txt" => Some(b"skill switch\n{\n aiming.max_acceleration 360\n}\n".to_vec()),
        _ => None,
    };
    let knowledge = load_quake1_knowledge(&nintendo)
        .unwrap()
        .expect("nintendo settings");
    assert_eq!(knowledge.skill_names(), vec!["switch"]);
    // PC wins when all three are mounted.
    let all = |path: &str| match path {
        "bots/weapons.txt" => Some(b"{}".to_vec()),
        "bots/settings_PC.txt" => Some(b"skill pc\n{\n aiming.max_acceleration 360\n}\n".to_vec()),
        "bots/settings_Consoles.txt" => Some(b"skill console\n{\n aiming.max_acceleration 360\n}\n".to_vec()),
        "bots/settings_Nintendo.txt" => Some(b"skill switch\n{\n aiming.max_acceleration 360\n}\n".to_vec()),
        _ => None,
    };
    let knowledge = load_quake1_knowledge(&all)
        .unwrap()
        .expect("pc settings win");
    assert_eq!(knowledge.skill_names(), vec!["pc"]);
}

#[test]
fn native_q3_weapon_projection() {
    use crate::behavior::library::weapons::{ProjectileInfo, WeaponInfo};
    let mut info = WeaponInfo::default();
    info.valid = true;
    info.projectile_count = 3;
    info.speed = 100.0;
    info.reload = 0.2;
    info.ammo_amount = 10;
    info.projectile_info = ProjectileInfo {
        damage: 10,
        radius: 2.0,
        gravity: 3.0,
        ..Default::default()
    };
    let weapons = BotKnowledge::native_q3_weapon_knowledge(&[WeaponInfo::default(), WeaponInfo::default(), info]);
    assert_eq!(weapons.len(), 1);
    assert_eq!(weapons[0].entry.name, "q3:weapon/machinegun");
    assert_eq!(weapons[0].entry.damage, 30.0);
    assert_eq!(weapons[0].entry.min_range, 2.0);
    assert!(weapons[0].entry.flags.contains(&"explosive".to_string()));
    assert!(weapons[0].entry.flags.contains(&"parabolic".to_string()));
}

#[test]
fn native_weapon_item_matches_normalized_id() {
    use quake_persistence::unified_frame_values::PlayerUiItem;
    let info = crate::behavior::library::weapons::WeaponInfo {
        valid: true,
        projectile_count: 1,
        projectile_info: crate::behavior::library::weapons::ProjectileInfo {
            damage: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = info;
    let weapons = BotKnowledge::native_q3_weapon_knowledge(&vec![crate::behavior::library::weapons::WeaponInfo::default(); 3]);
    assert!(weapons.is_empty());
    let files = BotDataFiles {
        weapons: "{\n name weapon_nailgun\n}\n".to_string(),
        settings: String::new(),
        characters: String::new(),
        items: String::new(),
        monsters: String::new(),
        interactables: String::new(),
        game_rules: String::new(),
        teams: String::new(),
        chats: String::new(),
        dangers: String::new(),
    };
    let knowledge = BotKnowledge::new(&files, "q2", &|classname| if classname == "weapon_nailgun" { Some(4.0) } else { None });
    assert!(knowledge.weapon_by_name("weapon_nailgun").is_some());
    let item = PlayerUiItem {
        id: "q3:weapon/nailgun".to_string(),
        label: "Nailgun".to_string(),
        kind: "weapon".to_string(),
        source_ordinal: 4,
        owned: true,
        has_ammo: false,
        count: Some(1.0),
        warning_count: 0.0,
    };
    assert_eq!(
        knowledge.native_weapon_item(4.0, &[item]),
        Some("q3:weapon/nailgun".to_string())
    );
}
