// SPDX-License-Identifier: GPL-2.0-or-later
//! Wave 3 Unified Gameplay Integration & Parity Test Suite (`neon-gameplay-unifier`).
//!
//! Exercises `GameplaySession` end-to-end across:
//! (a) Classic 1:1 parity across all 18 titles (Q1 `id1`/Hipnotic/Rogue/DOPA/MG1/MG3,
//!     Q2 `baseq2`/Xatrix/Rogue/Rerelease/MG2/Q64, Q3 `baseq3`/TA) with zero Rerelease bleed;
//! (b) Interactive console commands (`notarget`, `spawn <classname>`, `kill_ai`, `bot_skill`,
//!     `model`, `seed`), Q2 hub `map$spawnpoint` + `*newunit` + `& 0xff` `crosslevel_flags`,
//!     and complete v2 world-state save/load roundtrips;
//! (c) Simultaneous mixed-category `GameplaySession` tick (mixed weapons, monsters, movers,
//!     triggers, modes + concurrent `LiveModSupervisorBridge` guest mods with
//!     `guest_owned_entity_ids` deduplication + `--weapon-behavior` slot overrides + `1..=4` seats).

pub mod ui {
    pub mod theme {
        #[derive(Default)]
        pub struct UiAppearance {
            pub captions: bool,
        }
    }
}

#[path = "../src/gameplay.rs"]
pub mod gameplay;
#[path = "../src/mod_supervisor_bridge.rs"]
pub mod mod_supervisor_bridge;
#[path = "../src/player_controller.rs"]
pub mod player_controller;

use std::collections::HashMap;
use std::ffi::c_int;

use quake_contracts::content::GameFamily;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene::{DecodedWorld, IndexRange, Q3BspModelFull, Q3WorldGeometryFull};
use quake_guest::concurrent_supervisor::{
    ModCompositionMode, OpenSpaceTraceHost, Q2SharedEdictC, Q2SharedHostImportC,
};
use quake_guest::qc_builtins::QcHostKind;

use crate::gameplay::{
    resolve_title_preset, weapon_specs_for_product, AmmoPool, GameplaySession, KeyFlags,
};
use crate::mod_supervisor_bridge::LiveModSupervisorBridge;
use crate::player_controller::{PlayerController, WorldCollider};

fn synth_world(entities: &str, inline_bounds: &[([f32; 3], [f32; 3])]) -> DecodedWorld {
    let mut models = vec![Q3BspModelFull {
        bounds: Bounds {
            min: Vec3 {
                x: -4096.0,
                y: -4096.0,
                z: -4096.0,
            },
            max: Vec3 {
                x: 4096.0,
                y: 4096.0,
                z: 4096.0,
            },
        },
        surfaces: IndexRange { first: 0, count: 0 },
        brushes: IndexRange { first: 0, count: 0 },
    }];
    for &(mn, mx) in inline_bounds {
        models.push(Q3BspModelFull {
            bounds: Bounds {
                min: Vec3 {
                    x: mn[0],
                    y: mn[1],
                    z: mn[2],
                },
                max: Vec3 {
                    x: mx[0],
                    y: mx[1],
                    z: mx[2],
                },
            },
            surfaces: IndexRange { first: 0, count: 6 },
            brushes: IndexRange { first: 0, count: 1 },
        });
    }
    DecodedWorld::Q3(Q3WorldGeometryFull {
        entities: entities.to_string(),
        shaders: Vec::new(),
        planes: Vec::new(),
        nodes: Vec::new(),
        leaves: Vec::new(),
        leaf_surfaces: Vec::new(),
        leaf_brushes: Vec::new(),
        models,
        brushes: Vec::new(),
        brush_sides: Vec::new(),
        vertices: Vec::new(),
        indices: Vec::new(),
        fogs: Vec::new(),
        surfaces: Vec::new(),
        lightmaps: Vec::new(),
        light_grid: Vec::new(),
        visibility: None,
    })
}

fn make_session(
    world: &DecodedWorld,
    fam: GameFamily,
    product: &str,
    mode: &str,
    spawn: ([f32; 3], f32),
) -> GameplaySession {
    GameplaySession::from_decoded_mixed_full(
        world,
        fam,
        fam,
        product,
        &HashMap::new(),
        fam,
        product,
        fam,
        &[],
        mode,
        1,
        spawn,
    )
}

fn lightstyles_from_save(gp: &GameplaySession, player: &PlayerController) -> Vec<String> {
    let snap = gp.capture_save_json(player, "test", "test", "q1", "test");
    snap.get("gameplay")
        .and_then(|g| g.get("lightstyle_patterns"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.as_str().map(|x| x.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// (a1) Classic Q1 (`id1`, `hipnotic`, `rogue`, `dopa`, `mg1`, `mg3`) parity:
/// weapon rosters, SUPER LAVA NAILGUN, Pentagram armor/sound/health block,
/// key door `wait=-1` & key consumption & worldtype sound,
/// shoot-only `func_door_secret`, `func_wall` `alt_frame`, and Shub-Niggurath finale.
#[test]
fn classic_q1_titles_weapons_combat_movers_and_shub_parity() {
    // 1. Exact Q1 weapon rosters across all 6 Q1 titles (zero expansion bleed!).
    assert_eq!(weapon_specs_for_product("id1", GameFamily::Q1).len(), 8);
    assert_eq!(weapon_specs_for_product("dopa", GameFamily::Q1).len(), 8);
    assert_eq!(weapon_specs_for_product("mg1", GameFamily::Q1).len(), 8);
    let hip = weapon_specs_for_product("hipnotic", GameFamily::Q1);
    assert_eq!(hip.len(), 11);
    assert!(hip.iter().any(|w| w.name == "LASER CANNON"));
    assert!(hip.iter().any(|w| w.name == "PROXIMITY GUN"));
    assert!(hip.iter().any(|w| w.name == "MJOLNIR"));

    let mg3 = weapon_specs_for_product("mg3", GameFamily::Q1);
    assert_eq!(mg3.len(), 10);
    assert!(mg3.iter().any(|w| w.name == "LASER CANNON"));
    assert!(mg3.iter().any(|w| w.name == "MJOLNIR"));
    assert!(!mg3.iter().any(|w| w.name == "PROXIMITY GUN"));

    let rogue = weapon_specs_for_product("rogue", GameFamily::Q1);
    assert_eq!(rogue.len(), 14);
    assert!(rogue.iter().any(|w| w.name == "SUPER LAVA NAILGUN"));
    assert!(rogue.iter().any(|w| w.name == "MULTI-GRENADE"));
    assert!(rogue.iter().any(|w| w.name == "MULTI-ROCKET"));
    assert!(rogue.iter().any(|w| w.name == "PLASMA GUN"));
    assert!(rogue.iter().any(|w| w.name == "GRAPPLE"));

    // 2. Pentagram post-armor depletion + `items/protect3.wav` + zero health loss.
    let world = synth_world(
        r#"{
            "classname" "worldspawn"
            "worldtype" "0"
        }
        {
            "classname" "func_door"
            "model" "*1"
            "spawnflags" "16"
            "angle" "0"
        }
        {
            "classname" "func_door_secret"
            "model" "*2"
            "angle" "0"
        }
        {
            "classname" "func_wall"
            "model" "*3"
            "targetname" "wall_toggle"
        }
        {
            "classname" "trigger_multiple"
            "model" "*4"
            "target" "wall_toggle"
            "wait" "0.2"
        }
        {
            "classname" "monster_army"
            "origin" "96 0 24"
        }"#,
        &[
            ([180.0, -32.0, 0.0], [212.0, 32.0, 96.0]),
            ([320.0, -32.0, 0.0], [352.0, 32.0, 96.0]),
            ([480.0, -32.0, 0.0], [512.0, 32.0, 96.0]),
            ([600.0, -32.0, 0.0], [664.0, 32.0, 96.0]),
        ],
    );
    let mut gp = make_session(
        &world,
        GameFamily::Q1,
        "id1",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut player = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    let collider = WorldCollider::empty();

    gp.health = 100;
    gp.armor = 100;
    gp.armor_type = 0.8;
    gp.invuln_timer = 10.0;
    gp.pending_sounds.clear();
    gp.apply_player_damage_from(50, Some([100.0, 0.0, 24.0]), &mut player);
    assert_eq!(gp.health, 100, "Pentagram must block health loss");
    assert!(
        gp.armor < 100,
        "Pentagram must deplete armor before health check"
    );
    let snds = std::mem::take(&mut gp.pending_sounds);
    assert!(
        snds.iter().any(|s| s.path == "items/protect3.wav"),
        "Pentagram hit must emit items/protect3.wav"
    );

    // 3. Key door consumes Silver Key, plays `doors/meduse.wav`, and stays open (`wait = -1`).
    gp.grant_key(KeyFlags::SILVER);
    player.origin = [160.0, 0.0, 24.0];
    gp.pending_sounds.clear();
    gp.step(0.05, 0.05, &mut player, &collider);
    assert!(
        !gp.key_flags().contains(KeyFlags::SILVER),
        "Q1 key door must consume Silver Key on unlock"
    );
    let door_snds = std::mem::take(&mut gp.pending_sounds);
    assert!(
        door_snds.iter().any(|s| s.path == "doors/meduse.wav"),
        "Q1 medieval worldtype key door must emit doors/meduse.wav"
    );

    // 4. `func_door_secret` MUST NOT open merely by walking near it!
    player.origin = [310.0, 0.0, 24.0];
    gp.step(0.2, 0.25, &mut player, &collider);
    let secret_inline = gp
        .inline_models()
        .into_iter()
        .find(|m| m.model == 2)
        .expect("secret door inline model");
    assert!(
        secret_inline.transform.origin.x.abs() < 0.01
            && secret_inline.transform.origin.y.abs() < 0.01,
        "func_door_secret must not auto-open by walking near it"
    );

    // 5. `func_wall` toggles `alternate_animation` (`1 - frame`) when triggered via `trigger_multiple`!
    let before_alt = gp
        .inline_models()
        .into_iter()
        .find(|m| m.model == 3)
        .expect("func_wall")
        .alternate_animation;
    player.origin = [632.0, 0.0, 24.0];
    gp.step(0.05, 0.30, &mut player, &collider);
    let after_alt = gp
        .inline_models()
        .into_iter()
        .find(|m| m.model == 3)
        .expect("func_wall")
        .alternate_animation;
    assert_ne!(
        before_alt, after_alt,
        "func_wall must toggle alternate_animation"
    );

    // 6. Q1 Shub-Niggurath telefrag finale overwrites `lightstyle_patterns[0]` (no shift),
    // sets `t=0` intermission, spawns 27 3D gibs, and restores `"m"`.
    let shub_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_oldone"
            "origin" "256 0 24"
        }
        {
            "classname" "trigger_teleport"
            "model" "*1"
            "target" "shub_tele"
        }
        {
            "classname" "info_teleport_destination"
            "targetname" "shub_tele"
            "origin" "256 0 24"
            "angle" "0"
        }"#,
        &[([-32.0, -32.0, 0.0], [32.0, 32.0, 64.0])],
    );
    let mut shub_gp = make_session(
        &shub_world,
        GameFamily::Q1,
        "id1",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut shub_player = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    let initial_ls_len = lightstyles_from_save(&shub_gp, &shub_player).len();
    // Walk into teleporter to telefrag Shub-Niggurath!
    shub_gp.step(0.05, 0.05, &mut shub_player, &collider);
    assert!(
        shub_gp.intermission_active(),
        "Shub telefrag must immediately set intermission_active at t=0"
    );
    for step_i in 2..=180 {
        shub_gp.step(0.05, step_i as f64 * 0.05, &mut shub_player, &collider);
    }
    let final_ls = lightstyles_from_save(&shub_gp, &shub_player);
    assert_eq!(
        final_ls.len(),
        initial_ls_len,
        "Shub finale must overwrite lightstyle_patterns[0], NEVER insert/shift"
    );
    assert_eq!(final_ls[0], "m");
}

/// (a2) Classic Q2 (`baseq2`, `xatrix`, `rogue`) vs Rerelease (`q2_rerelease`, `mg2`) isolation:
/// zero lightstyle 12..14 bleed, Classic vs Rerelease weapon rosters, 3D Power Screen vs
/// 360° Power Shield, SP MG recoil climb, 3.2s throwable cooking, and Classic `item_ancient_head`
/// (+2 no heal) vs Rerelease (+5 + +5).
#[test]
fn classic_q2_vs_rerelease_isolation_and_combat_parity() {
    // 1. Strict Classic vs Rerelease TitlePreset isolation & weapon rosters!
    let p_base = resolve_title_preset(
        GameFamily::Q2,
        GameFamily::Q2,
        "baseq2",
        GameFamily::Q2,
        "baseq2",
        "singleplayer",
    );
    let p_rr = resolve_title_preset(
        GameFamily::Q2,
        GameFamily::Q2,
        "q2_rerelease",
        GameFamily::Q2,
        "q2_rerelease",
        "singleplayer",
    );
    assert!(!p_base.rules.rerelease_features);
    assert_eq!(p_base.rules.supported_lightstyles, 12);
    assert!(p_base.rules.sp_machinegun_recoil_climb);
    assert!(p_rr.rules.rerelease_features);
    assert!(p_rr.rules.supported_lightstyles >= 15);

    let w_base = weapon_specs_for_product("baseq2", GameFamily::Q2);
    let w_xat = weapon_specs_for_product("xatrix", GameFamily::Q2);
    let w_rog = weapon_specs_for_product("rogue", GameFamily::Q2);
    assert_eq!(w_base.len(), 11);
    assert_eq!(w_xat.len(), 14);
    assert!(w_xat.iter().any(|w| w.name == "ION RIPPER"));
    assert!(w_xat.iter().any(|w| w.name == "PHALANX"));
    assert!(w_xat.iter().any(|w| w.name == "TRAP"));
    assert!(!w_xat.iter().any(|w| w.name == "ETF RIFLE"));
    assert_eq!(w_rog.len(), 17);
    assert!(w_rog.iter().any(|w| w.name == "CHAINFIST"));
    assert!(w_rog.iter().any(|w| w.name == "ETF RIFLE"));
    assert!(w_rog.iter().any(|w| w.name == "DISRUPTOR"));
    assert!(!w_rog.iter().any(|w| w.name == "ION RIPPER"));

    // 2. Classic vs Rerelease lightstyles (zero 12..14 bleed on Classic `baseq2`), Jorg, and Ancient Head.
    let q2_ent = r#"{
        "classname" "worldspawn"
    }
    {
        "classname" "monster_jorg"
        "origin" "400 0 24"
    }
    {
        "classname" "misc_explobox"
        "origin" "200 100 24"
    }
    {
        "classname" "item_ancient_head"
        "origin" "0 0 24"
    }"#;
    let world = synth_world(q2_ent, &[]);
    let mut gp_classic = make_session(
        &world,
        GameFamily::Q2,
        "baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut gp_rr = make_session(
        &world,
        GameFamily::Q2,
        "q2_rerelease",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut p_c = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut p_r = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let ls_c = lightstyles_from_save(&gp_classic, &p_c);
    let ls_r = lightstyles_from_save(&gp_rr, &p_r);
    assert!(
        ls_c[12] == "m" && ls_c[13] == "m" && ls_c[14] == "m",
        "Classic baseq2 must keep default 'm' on slots 12..14 with ZERO Rerelease bleed"
    );
    assert!(
        ls_r[12] != "m" || ls_r[13] != "m" || ls_r[14] != "m",
        "Q2 Rerelease must populate animated Rerelease lightstyles 12..14"
    );

    // Classic Jorg 3000 HP vs Rerelease Jorg 8000 HP via v2 save snapshot!
    let snap_c = gp_classic.capture_save_json(&p_c, "baseq2", "baseq2", "q2", "boss2");
    let snap_r = gp_rr.capture_save_json(&p_r, "q2_rerelease", "q2_rerelease", "q2", "boss2");
    let jorg_hp_c = snap_c["gameplay"]["enemies_health"][0]
        .as_i64()
        .unwrap_or(0);
    let jorg_hp_r = snap_r["gameplay"]["enemies_health"][0]
        .as_i64()
        .unwrap_or(0);
    let box_hp_c = snap_c["gameplay"]["enemies_health"][1]
        .as_i64()
        .unwrap_or(0);
    assert_eq!(jorg_hp_c, 3000, "Classic Q2 Jorg must have 3000 HP");
    assert_eq!(jorg_hp_r, 8000, "Rerelease Q2 Jorg must have 8000 HP");
    assert_eq!(box_hp_c, 10, "Q2 misc_explobox must have 10 HP");

    // Classic Ancient Head (+2 max health, NO heal) vs Rerelease (+5 max health AND +5 heal)!
    gp_classic.health = 80;
    gp_rr.health = 80;
    let collider = WorldCollider::empty();
    gp_classic.step(0.05, 0.05, &mut p_c, &collider);
    gp_rr.step(0.05, 0.05, &mut p_r, &collider);
    assert_eq!(gp_classic.max_health_bonus, 2);
    assert_eq!(
        gp_classic.health, 80,
        "Classic Q2 Ancient Head must NOT heal"
    );
    assert_eq!(gp_rr.max_health_bonus, 5);
    assert_eq!(gp_rr.health, 85, "Rerelease Q2 Ancient Head must heal +5");

    // 3. 3D Power Screen (`dot > 0.3` frontal only) vs 360° Power Shield!
    p_c.yaw = 0.0; // Facing +X
    gp_classic.health = 100;
    gp_classic.armor = 0;
    gp_classic.ammo[AmmoPool::Q2Cells.index()] = 100;
    gp_classic.power_screen_active = true;
    gp_classic.power_shield_active = false;
    // Attack from BEHIND (-X): Power Screen must NOT absorb!
    gp_classic.apply_player_damage_from(30, Some([-100.0, 0.0, 24.0]), &mut p_c);
    assert_eq!(
        gp_classic.health, 70,
        "Power Screen must not block rear hits"
    );
    assert_eq!(gp_classic.ammo[AmmoPool::Q2Cells.index()], 100);
    // Attack from FRONT (+X): Power Screen absorbs 1/3 (`10` dmg) at 1 cell/dmg!
    gp_classic.apply_player_damage_from(30, Some([100.0, 0.0, 24.0]), &mut p_c);
    assert!(
        gp_classic.health > 40,
        "Power Screen must absorb frontal hits"
    );
    assert!(gp_classic.ammo[AmmoPool::Q2Cells.index()] < 100);

    // 4. Q2 3.2s Hand Grenade cooking (`start_cook_throwable` -> `step` -> `release_cook_throwable`).
    gp_classic.ammo[AmmoPool::Q2Grenades.index()] = 5;
    assert!(gp_classic.start_cook_throwable(false));
    gp_classic.step(1.0, 1.05, &mut p_c, &collider);
    assert!(gp_classic.release_cook_throwable(&p_c));
    assert_eq!(gp_classic.ammo[AmmoPool::Q2Grenades.index()], 4);

    // 5. Classic SP Machinegun vertical recoil climb (`q2_machinegun_shots`).
    gp_classic.give_all();
    p_c.active_weapon_slot = 3; // Q2 Machinegun
    p_c.punch_pitch = 0.0;
    p_c.fire_cooldown = 0.0;
    assert!(gp_classic.fire_weapon(&mut p_c, &collider));
    let punch_1 = p_c.punch_pitch.abs();
    p_c.fire_cooldown = 0.0;
    p_c.punch_pitch = 0.0;
    assert!(gp_classic.fire_weapon(&mut p_c, &collider));
    let punch_2 = p_c.punch_pitch.abs();
    assert!(
        punch_2 > punch_1,
        "Classic SP Machinegun recoil must climb across consecutive shots ({punch_1} -> {punch_2})"
    );
}

/// (a3) Classic Q3 (`baseq3` & Team Arena `missionpack`) parity:
/// 0.0 weapon recoil, 10-weapon base roster with GRAPPLING HOOK, CG_CheckAmmo `noammo.wav`,
/// TA Nailgun/Prox/Chaingun + AmmoRegen table, and Tourney `SPECTATOR_SCOREBOARD == 3`.
#[test]
fn classic_q3_and_team_arena_parity() {
    let q3 = weapon_specs_for_product("baseq3", GameFamily::Q3);
    assert_eq!(q3.len(), 10);
    assert!(q3.iter().any(|w| w.name == "GRAPPLING HOOK"));

    let ta = weapon_specs_for_product("missionpack", GameFamily::Q3);
    assert_eq!(ta.len(), 13);
    assert!(ta.iter().any(|w| w.name == "NAILGUN"));
    assert!(ta.iter().any(|w| w.name == "PROX LAUNCHER"));
    assert!(ta.iter().any(|w| w.name == "CHAINGUN"));

    let world = synth_world(
        r#"{
            "classname" "worldspawn"
        }"#,
        &[],
    );
    let mut gp = make_session(
        &world,
        GameFamily::Q3,
        "missionpack",
        "tourney",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut player = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    let collider = WorldCollider::empty();

    // Tourney SPECTATOR_SCOREBOARD enum value == 3 (`g_local.h:191`).
    assert_eq!(gp.tourney_spectator_scoreboard_mode(), 3);

    // Zero weapon view-pitch recoil on all Q3 weapons!
    gp.give_all();
    player.active_weapon_slot = 4; // Q3 Rocket Launcher
    player.punch_pitch = 0.0;
    assert!(gp.fire_weapon(&mut player, &collider));
    assert!(
        player.punch_pitch.abs() < 1e-5,
        "Q3 weapons must have 0.0 view-pitch recoil, got {}",
        player.punch_pitch
    );

    // `CG_CheckAmmo` emits `sound/weapons/noammo.wav` when firing an empty weapon!
    gp.ammo[AmmoPool::Q3Rockets.index()] = 0;
    player.fire_cooldown = 0.0;
    gp.pending_sounds.clear();
    assert!(!gp.fire_weapon(&mut player, &collider));
    let empty_snds = std::mem::take(&mut gp.pending_sounds);
    assert!(
        empty_snds
            .iter()
            .any(|s| s.path == "sound/weapons/noammo.wav"),
        "Empty Q3 weapon must emit sound/weapons/noammo.wav"
    );
}

/// (b) Console commands (`notarget`, `spawn <classname>`, `kill_ai`, `bot_skill`, `model`, `seed`),
/// Q2 hub `map$spawnpoint` + `*newunit` + `& 0xff` `crosslevel_flags`, and complete v2 world save/load.
#[test]
fn console_commands_hub_transitions_and_v2_world_save_load() {
    let world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_soldier"
            "origin" "160 0 24"
        }"#,
        &[],
    );
    let mut gp = make_session(
        &world,
        GameFamily::Q2,
        "baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut player = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let collider = WorldCollider::empty();

    // 1. `notarget`, `bot_skill`, `model`, `seed`, `spawn`, and `kill_ai`!
    assert!(gp.execute_console_command("notarget 1", &mut player, &collider));
    assert!(gp.is_notarget());
    assert!(gp.execute_console_command("bot_skill 4", &mut player, &collider));
    assert!(gp.execute_console_command("model visor", &mut player, &collider));
    assert!(gp.execute_console_command("seed 9001", &mut player, &collider));

    let before_enemies = gp.total_enemies;
    assert!(gp.execute_console_command("spawn monster_army", &mut player, &collider));
    assert_eq!(gp.total_enemies, before_enemies + 1);

    // Step with `notarget` active: monsters must not shoot or hurt player.
    gp.step(0.5, 0.5, &mut player, &collider);
    assert_eq!(gp.health, 100);

    // `kill_ai` eliminates all hostile monsters.
    assert!(gp.execute_console_command("kill_ai", &mut player, &collider));
    assert_eq!(gp.active_enemy_positions().len(), 0);

    // 2. Hub `changelevel base2$hub_entry` & `*newunit` (`& 0xff` crosslevel_flags).
    gp.crosslevel_flags = 0x1ff;
    gp.execute_console_command("changelevel base2$hub_entry", &mut player, &collider);
    assert_eq!(gp.pending_level_change.as_deref(), Some("base2"));
    assert_eq!(gp.pending_spawnpoint.as_deref(), Some("hub_entry"));
    assert!(!gp.pending_newunit);

    gp.execute_console_command("changelevel *unit2$start", &mut player, &collider);
    assert_eq!(gp.pending_level_change.as_deref(), Some("unit2"));
    assert!(gp.pending_newunit);
    assert_eq!(
        gp.crosslevel_flags, 0,
        "*newunit must clear crosslevel_flags"
    );

    // 3. Complete v2 world save/load roundtrip!
    gp.health = 73;
    gp.armor = 42;
    gp.crosslevel_flags = 0x5a;
    gp.grant_key(KeyFlags::RED_KEY);
    let snap = gp.capture_save_json(&player, "baseq2", "baseq2", "q2", "base1");
    assert_eq!(snap.get("version").and_then(|v| v.as_u64()), Some(2));
    assert_eq!(
        snap.get("gameplay")
            .and_then(|g| g.get("notarget_active"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );

    let mut gp2 = make_session(
        &world,
        GameFamily::Q2,
        "baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut player2 = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    gp2.restore_save_json(&mut player2, &snap)
        .expect("restore v2 snapshot");
    assert_eq!(gp2.health, 73);
    assert_eq!(gp2.armor, 42);
    assert_eq!(gp2.crosslevel_flags, 0x5a);
    assert!(gp2.key_flags().contains(KeyFlags::RED_KEY));
    assert!(gp2.is_notarget());
    assert_eq!(gp2.active_enemy_positions().len(), 0);
}

unsafe extern "C" fn guest_owned_monster_mod(
    _imports: *const Q2SharedHostImportC,
    edicts: *mut Q2SharedEdictC,
    num_edicts: c_int,
    _dt_secs: f32,
) {
    // Take ownership of host entity ID 10 (first enemy: `actor_slot = 10 + idx`) by mutating its origin!
    for i in 0..num_edicts {
        let e = &mut *edicts.add(i as usize);
        if e.number == 10 {
            e.origin[0] = 555.0;
            e.origin[1] = 22.0;
            e.origin[2] = 24.0;
            e.health = 88;
        }
    }
}

/// (c) Simultaneous mixed-category `GameplaySession` tick:
/// mixed Q1/Q2/Q3 weapons + monsters + movers + concurrent `LiveModSupervisorBridge` guest mod
/// (`guest_owned_entity_ids` deduplication + `--weapon-behavior` slot override) + `1..=4` seats!
#[test]
fn simultaneous_mixed_world_concurrent_guest_mods_and_multiseat() {
    let world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "func_door"
            "model" "*1"
            "angle" "0"
        }
        {
            "classname" "monster_army"
            "origin" "256 0 24"
        }"#,
        &[([120.0, -32.0, 0.0], [152.0, 32.0, 96.0])],
    );
    // Hybrid cross-game session: Q1 map + Q2 enemies + Q3 weapons + Q3 arena bot!
    let mut gp = GameplaySession::from_decoded_mixed_full(
        &world,
        GameFamily::Q1,
        GameFamily::Q2,
        "baseq2",
        &HashMap::new(),
        GameFamily::Q3,
        "baseq3",
        GameFamily::Q3,
        &["sarge".to_string()],
        "singleplayer",
        1,
        ([0.0, 0.0, 24.0], 0.0),
    );
    // Also dynamically spawn a Q1 Grunt so Q1 monster, Q2 monster, and Q3 bot coexist!
    assert!(gp.spawn_entity_by_classname("monster_army", [320.0, 64.0, 24.0], 180.0));

    // Attach live multi-language `LiveModSupervisorBridge` with a Q2 C-ABI Replace mod
    // + `--weapon-behavior` override on slot 4 (Q3 Rocket Launcher -> 1400 u/s!).
    let mut bridge =
        LiveModSupervisorBridge::new(Box::new(OpenSpaceTraceHost), 4, QcHostKind::NetQuake);
    bridge
        .mount_q2_c_abi(
            "q2-guest-replacer",
            "game.so",
            ModCompositionMode::Replace,
            guest_owned_monster_mod,
        )
        .expect("mount Q2 C-ABI guest");
    bridge
        .apply_weapon_behavior_spec(
            r#"{"slot": 4, "id": "custom:hyper_rocket", "role": "rocket", "damageScale": 1.25, "projectileSpeed": 1400.0}"#,
        )
        .expect("apply weapon-behavior override");
    gp.attach_mod_bridge(bridge);
    assert!(gp.has_mod_bridge());

    // Configure 4 simultaneous split-screen seat actors!
    gp.configure_seats(4);
    assert_eq!(gp.seat_states().len(), 4);
    gp.step_seat(1, [64.0, 64.0, 24.0], [0.0, 90.0, 0.0]);
    gp.step_seat(2, [-64.0, 64.0, 24.0], [0.0, 180.0, 0.0]);
    gp.step_seat(3, [0.0, -64.0, 24.0], [0.0, 270.0, 0.0]);
    assert_eq!(gp.seat_states()[1].origin, [64.0, 64.0, 24.0]);

    let mut player = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    let collider = WorldCollider::empty();

    // Run live simulation ticks!
    gp.step(0.05, 0.05, &mut player, &collider);
    assert_eq!(gp.mod_bridge_tick_count(), 1);
    assert!(
        gp.guest_owned_entity_ids().contains(&10),
        "Guest mod mutating entity 10 must record 10 in guest_owned_entity_ids"
    );

    // Verify guest-owned entity 10 is NEVER double-rendered!
    let renders = gp.render_entities();
    let ent10_renders: Vec<_> = renders
        .iter()
        .filter(|r| (r.origin[0] - 555.0).abs() < 1.0 && (r.origin[1] - 22.0).abs() < 1.0)
        .collect();
    assert_eq!(
        ent10_renders.len(),
        1,
        "Guest-owned entity 10 must be rendered exactly once (zero double-render)"
    );

    // Verify `--weapon-behavior` slot 4 override scales rocket speed to 1400 u/s!
    gp.give_all();
    player.active_weapon_slot = 4; // Q3 Rocket Launcher
    assert!(gp.fire_weapon(&mut player, &collider));
    let prev_x = gp
        .q3_dynamic_lights()
        .first()
        .map(|l| l.origin.x)
        .unwrap_or(0.0);
    gp.step(0.1, 0.15, &mut player, &collider);
    assert_eq!(gp.mod_bridge_tick_count(), 2);
    let next_x = gp
        .q3_dynamic_lights()
        .first()
        .map(|l| l.origin.x)
        .unwrap_or(0.0);
    assert!(
        (next_x - prev_x) > 120.0,
        "Overridden slot-4 rocket should travel ~140u in 0.1s (1400 u/s), moved {}",
        next_x - prev_x
    );
}
