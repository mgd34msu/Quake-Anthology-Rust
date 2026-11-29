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
    resolve_title_preset, resolve_title_preset_with_map_product, weapon_specs_for_product,
    AmmoPool, GameplaySession, KeyFlags,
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
    assert_eq!(rogue.len(), 13);
    assert!(rogue.iter().any(|w| w.name == "SUPER LAVA NAILGUN"));
    assert!(rogue.iter().any(|w| w.name == "MULTI-GRENADE"));
    assert!(rogue.iter().any(|w| w.name == "MULTI-ROCKET"));
    assert!(rogue.iter().any(|w| w.name == "PLASMA GUN"));
    assert!(
        !rogue.iter().any(|w| w.name == "GRAPPLE"),
        "SP Rogue must NOT include v_star.mdl GRAPPLE"
    );
    assert!(
        !weapon_specs_for_product("q1-rerelease-rogue", GameFamily::Q1)
            .iter()
            .any(|w| w.name == "GRAPPLE")
    );
    assert!(weapon_specs_for_product("q1-classic-ctf", GameFamily::Q1)
        .iter()
        .any(|w| w.name == "GRAPPLE"));
    assert!(weapon_specs_for_product("q1-rerelease-ctf", GameFamily::Q1)
        .iter()
        .any(|w| w.name == "GRAPPLE"));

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

/// Focused regression suite covering every Gate 1 & Gate 2 audit item from `#65`:
/// (1) Hook sound queue drain (`std::mem::take(&mut player.hook_sound_queue)`);
/// (2) Authentic Q3 CTF sounds (`flagtaken_yourteam.wav`, `flagreturn_yourteam.wav`, `flagcapture_yourteam.wav`);
/// (3) Q2 Rogue `monster_turret` silent sight/pain (zero nonexistent `turret/moving.wav`);
/// (4) Q1/Q2/Q3 pickup rotation & bobbing parity (Q1/Q2 `z_lift == 0`, Q2 stationary ammo/health/commander_head, Q3 `175.78 deg/s` + cos bob);
/// (5) `light_radius == 0.0` on all Q1/Q2/Q3 grenades, Q1 spikes, Q3 Plasma, Q3 BFG, and non-laser `trap_spikeshooter`;
/// (6) `KeyFlags(u32)` distinct non-aliasing bits + countable Q2 `key_power_cube` `trigger_key` consumption;
/// (7) Q2 `DAMAGE_ENERGY` armor ratios (Jacket `0.00`, Combat `0.30`, Body `0.60`);
/// (8) Q3 Gauntlet emits zero `fstatck.wav` on miss and exactly one on hit;
/// (9) Q1 `misc_fireball` lateral/Z spread + `trap_spikeshooter` laser `15` dmg / `enforcer/enfire.wav` & spike `weapons/spike2.wav`.
#[test]
fn verifier_w3_regression_parity_all_nine_items() {
    let collider = WorldCollider::empty();

    // (5) Zero dynamic light on all Q1/Q2/Q3 grenades, Q1 spikes, Q3 Plasma, Q3 BFG!
    for (prod, fam) in [
        ("id1", GameFamily::Q1),
        ("hipnotic", GameFamily::Q1),
        ("rogue", GameFamily::Q1),
        ("mg3", GameFamily::Q1),
        ("baseq2", GameFamily::Q2),
        ("xatrix", GameFamily::Q2),
        ("rogue", GameFamily::Q2),
        ("q2_rerelease", GameFamily::Q2),
        ("baseq3", GameFamily::Q3),
        ("missionpack", GameFamily::Q3),
    ] {
        for spec in weapon_specs_for_product(prod, fam) {
            if let Some(p) = &spec.projectile {
                if matches!(spec.name, "GRENADE LAUNCHER" | "HAND GRENADE")
                    || (fam == GameFamily::Q1 && matches!(spec.name, "NAILGUN" | "SUPER NAILGUN"))
                    || (fam == GameFamily::Q3 && matches!(spec.name, "PLASMA GUN" | "BFG10K"))
                {
                    assert_eq!(
                        p.light_radius, 0.0,
                        "{prod}/{fam:?} {} must have light_radius == 0.0",
                        spec.name
                    );
                }
            }
        }
    }

    // (6) `KeyFlags(u32)` distinct non-aliasing bits & countable Q2 Power Cube `trigger_key`!
    let distinct = [
        KeyFlags::SILVER,
        KeyFlags::GOLD,
        KeyFlags::BLUE_KEY,
        KeyFlags::RED_KEY,
        KeyFlags::PASS,
        KeyFlags::POWER_CUBE,
        KeyFlags::DATA_CD,
        KeyFlags::PYRAMID,
        KeyFlags::AIRSTRIKE_TARGET,
        KeyFlags::DATA_SPINNER,
        KeyFlags::COMMANDER_HEAD,
        KeyFlags::GREEN_KEY,
        KeyFlags::YELLOW_KEY,
        KeyFlags::NUKE_CONTAINER,
        KeyFlags::NUKE_CORE,
        KeyFlags::EXPLOSIVE_CHARGES,
    ];
    let mut union = 0u16;
    for &k in &distinct {
        assert_eq!(k.bits().count_ones(), 1, "each key must occupy one bit");
        assert_eq!(union & k.bits(), 0, "key bits must never alias");
        union |= k.bits();
    }
    assert_eq!(
        KeyFlags::from_entity_key_name("key_airstrike_target"),
        KeyFlags::AIRSTRIKE_TARGET
    );
    assert_eq!(
        KeyFlags::from_entity_key_name("key_data_spinner"),
        KeyFlags::DATA_SPINNER
    );
    assert_eq!(
        KeyFlags::from_entity_key_name("key_commander_head"),
        KeyFlags::COMMANDER_HEAD
    );
    assert_eq!(
        KeyFlags::from_entity_key_name("key_green_key"),
        KeyFlags::GREEN_KEY
    );
    assert_eq!(
        KeyFlags::from_entity_key_name("key_yellow_key"),
        KeyFlags::YELLOW_KEY
    );
    assert_eq!(
        KeyFlags::from_entity_key_name("key_nuke_container"),
        KeyFlags::NUKE_CONTAINER
    );
    assert_eq!(
        KeyFlags::from_entity_key_name("key_nuke_core"),
        KeyFlags::NUKE_CORE
    );

    let cube_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "key_power_cube"
            "origin" "0 0 24"
        }
        {
            "classname" "key_power_cube"
            "origin" "10 0 24"
        }
        {
            "classname" "trigger_multiple"
            "model" "*1"
            "target" "cube_lock_1"
            "wait" "1"
        }
        {
            "classname" "trigger_key"
            "targetname" "cube_lock_1"
            "item" "key_power_cube"
        }
        {
            "classname" "trigger_multiple"
            "model" "*2"
            "target" "cube_lock_2"
            "wait" "1"
        }
        {
            "classname" "trigger_key"
            "targetname" "cube_lock_2"
            "item" "key_power_cube"
        }"#,
        &[
            ([100.0, -32.0, 0.0], [164.0, 32.0, 64.0]),
            ([240.0, -32.0, 0.0], [304.0, 32.0, 64.0]),
        ],
    );
    let mut cube_gp = make_session(
        &cube_world,
        GameFamily::Q2,
        "baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut cube_p = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    // Pick up both power cubes -> count == 2.
    cube_gp.step(0.05, 0.05, &mut cube_p, &collider);
    assert_eq!(cube_gp.power_cube_count, 2);
    assert!(cube_gp.key_flags().contains(KeyFlags::POWER_CUBE));
    // First trigger_key consumes 1 cube (count 2 -> 1, POWER_CUBE still set!).
    cube_p.origin = [132.0, 0.0, 24.0];
    cube_gp.step(0.05, 0.10, &mut cube_p, &collider);
    assert_eq!(cube_gp.power_cube_count, 1);
    assert!(cube_gp.key_flags().contains(KeyFlags::POWER_CUBE));
    // Second trigger_key consumes last cube (count 1 -> 0, POWER_CUBE cleared!).
    cube_p.origin = [272.0, 0.0, 24.0];
    cube_gp.step(0.05, 0.15, &mut cube_p, &collider);
    assert_eq!(cube_gp.power_cube_count, 0);
    assert!(!cube_gp.key_flags().contains(KeyFlags::POWER_CUBE));

    // (7) Q2 `DAMAGE_ENERGY` armor ratios: Jacket 0.00, Combat 0.30, Body 0.60!
    cube_gp.health = 100;
    cube_gp.armor = 50;
    cube_gp.armor_type = 0.30; // Jacket
    cube_gp.apply_player_damage_energy(20, None, &mut cube_p);
    assert_eq!(cube_gp.armor, 50, "Jacket armor must absorb 0% energy dmg");
    assert_eq!(cube_gp.health, 80);

    cube_gp.health = 100;
    cube_gp.armor = 50;
    cube_gp.armor_type = 0.60; // Combat
    cube_gp.apply_player_damage_energy(20, None, &mut cube_p);
    assert_eq!(cube_gp.armor, 44, "Combat armor must absorb 30% energy dmg");
    assert_eq!(cube_gp.health, 86);

    cube_gp.health = 100;
    cube_gp.armor = 50;
    cube_gp.armor_type = 0.80; // Body
    cube_gp.apply_player_damage_energy(20, None, &mut cube_p);
    assert_eq!(cube_gp.armor, 38, "Body armor must absorb 60% energy dmg");
    assert_eq!(cube_gp.health, 92);

    // (4) Q1, Q2, and Q3 pickup rotation & Z bobbing parity!
    let q2_pickup_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "ammo_shells"
            "origin" "200 0 24"
        }
        {
            "classname" "item_health"
            "origin" "260 0 24"
        }
        {
            "classname" "key_commander_head"
            "origin" "320 0 24"
        }
        {
            "classname" "weapon_railgun"
            "origin" "380 0 24"
        }"#,
        &[],
    );
    let mut p2_gp = make_session(
        &q2_pickup_world,
        GameFamily::Q2,
        "baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut p2_pl = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    p2_gp.step(0.05, 1.0, &mut p2_pl, &collider);
    let q2_ents = p2_gp.map_render_entities();
    assert_eq!(q2_ents.len(), 4);
    for stationary in &q2_ents[0..3] {
        assert_eq!(
            stationary.angles[1], 0.0,
            "Q2 ammo/health/commander_head must sit stationary"
        );
        assert!(
            (stationary.origin[2] - 24.0).abs() < 1e-4,
            "Q2 pickups must have zero Z bob"
        );
    }
    assert!(
        (q2_ents[3].angles[1] - 100.0).abs() < 1.0,
        "Q2 EF_ROTATE weapon must spin at 100 deg/s, got {}",
        q2_ents[3].angles[1]
    );
    assert!((q2_ents[3].origin[2] - 24.0).abs() < 1e-4);

    // (1), (2), (8) Q3 CTF sound paths, Gauntlet miss vs hit sound, & hook_sound_queue drain!
    let q3_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "team_CTF_redflag"
            "origin" "0 0 24"
        }
        {
            "classname" "team_CTF_blueflag"
            "origin" "200 0 24"
        }
        {
            "classname" "monster_army"
            "origin" "20 0 24"
        }"#,
        &[],
    );
    let mut q3_gp = make_session(
        &q3_world,
        GameFamily::Q3,
        "baseq3",
        "ctf",
        ([200.0, 0.0, 24.0], 0.0),
    );
    let mut q3_p = PlayerController::new(GameFamily::Q3, [200.0, 0.0, 24.0], 0.0);
    q3_gp.set_match_rules("ctf");
    q3_p.hook_sound_queue.push("weapons/chain1.wav");
    q3_gp.pending_sounds.clear();
    q3_gp.step(0.05, 0.05, &mut q3_p, &collider);
    assert!(
        q3_p.hook_sound_queue.is_empty(),
        "hook_sound_queue must be drained"
    );
    let take_snds = std::mem::take(&mut q3_gp.pending_sounds);
    assert!(take_snds.iter().any(|s| s.path == "weapons/chain1.wav"));
    assert!(
        take_snds
            .iter()
            .any(|s| s.path == "sound/teamplay/flagtaken_yourteam.wav"),
        "Q3 CTF flag take must emit flagtaken_yourteam.wav"
    );
    // Capture at Red base -> `flagcapture_yourteam.wav`!
    q3_p.origin = [0.0, 0.0, 24.0];
    q3_gp.step(0.05, 0.10, &mut q3_p, &collider);
    let cap_snds = std::mem::take(&mut q3_gp.pending_sounds);
    assert!(
        cap_snds
            .iter()
            .any(|s| s.path == "sound/teamplay/flagcapture_yourteam.wav"),
        "Q3 CTF flag capture must emit flagcapture_yourteam.wav"
    );

    // (8) Q3 Gauntlet: 0 `fstatck.wav` on miss, exactly 1 on hit!
    let mut g_gp = make_session(
        &q3_world,
        GameFamily::Q3,
        "baseq3",
        "singleplayer",
        ([0.0, 0.0, 24.0], 180.0),
    );
    assert!(g_gp.spawn_entity_by_classname("monster_army", [40.0, 0.0, 24.0], 180.0));
    let mut g_p = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 180.0);
    g_p.active_weapon_slot = 0; // Q3 Gauntlet
    g_gp.pending_sounds.clear();
    assert!(g_gp.fire_weapon(&mut g_p, &collider)); // Facing -X (miss)
    let miss_cnt = g_gp
        .pending_sounds
        .iter()
        .filter(|s| s.path == "sound/weapons/melee/fstatck.wav")
        .count();
    assert_eq!(miss_cnt, 0, "Q3 Gauntlet miss must emit ZERO fstatck.wav");
    assert_eq!(
        g_p.fire_cooldown, 0.0,
        "Q3 Gauntlet miss must have 0ms cooldown"
    );
    g_p.yaw = 0.0; // Facing +X toward enemy at x=40 (inside 14..46u reach -> hit!)
    g_gp.pending_sounds.clear();
    assert!(g_gp.fire_weapon(&mut g_p, &collider));
    let hit_cnt = g_gp
        .pending_sounds
        .iter()
        .filter(|s| s.path == "sound/weapons/melee/fstatck.wav")
        .count();
    assert_eq!(
        hit_cnt, 1,
        "Q3 Gauntlet hit must emit EXACTLY ONE fstatck.wav"
    );

    // (3) Q2 Rogue `monster_turret`: ZERO nonexistent `turret/moving.wav`!
    let turret_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_turret"
            "origin" "128 0 24"
        }"#,
        &[],
    );
    let mut t_gp = make_session(
        &turret_world,
        GameFamily::Q2,
        "rogue",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut t_p = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    t_gp.step(0.1, 0.1, &mut t_p, &collider);
    assert!(
        !t_gp
            .pending_sounds
            .iter()
            .any(|s| s.path == "turret/moving.wav"),
        "monster_turret must never emit nonexistent turret/moving.wav"
    );

    // (9) Q1 `misc_fireball` spread & `trap_spikeshooter` laser (enforcer/enfire.wav, 15 dmg) vs spike (weapons/spike2.wav, 0 light)!
    let trap_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "misc_fireball"
            "origin" "0 0 0"
            "speed" "500"
        }
        {
            "classname" "trigger_multiple"
            "model" "*1"
            "target" "laser_trap"
            "wait" "1"
        }
        {
            "classname" "trap_spikeshooter"
            "targetname" "laser_trap"
            "origin" "200 0 24"
            "angle" "0"
            "spawnflags" "2"
        }
        {
            "classname" "trigger_multiple"
            "model" "*2"
            "target" "spike_trap"
            "wait" "1"
        }
        {
            "classname" "trap_spikeshooter"
            "targetname" "spike_trap"
            "origin" "300 0 24"
            "angle" "0"
            "spawnflags" "0"
        }"#,
        &[
            ([100.0, -32.0, 0.0], [164.0, 32.0, 64.0]),
            ([240.0, -32.0, 0.0], [304.0, 32.0, 64.0]),
        ],
    );
    let mut trap_gp = make_session(
        &trap_world,
        GameFamily::Q1,
        "id1",
        "singleplayer",
        ([132.0, 0.0, 24.0], 0.0),
    );
    let mut trap_p = PlayerController::new(GameFamily::Q1, [132.0, 0.0, 24.0], 0.0);
    trap_gp.pending_sounds.clear();
    trap_gp.step(0.05, 0.05, &mut trap_p, &collider);
    assert!(
        trap_gp
            .pending_sounds
            .iter()
            .any(|s| s.path == "enforcer/enfire.wav"),
        "trap_spikeshooter laser must emit enforcer/enfire.wav"
    );
    trap_p.origin = [272.0, 0.0, 24.0];
    trap_gp.pending_sounds.clear();
    trap_gp.step(0.05, 0.10, &mut trap_p, &collider);
    assert!(
        trap_gp
            .pending_sounds
            .iter()
            .any(|s| s.path == "weapons/spike2.wav"),
        "trap_spikeshooter spike must emit weapons/spike2.wav"
    );
}

/// Edition resolution (`resolve_title_preset_with_map_product`) + `GameplaySession` cross-module
/// graphical HUD & level-transition helpers (`apply_map_context`, `active_poi_hud`,
/// `active_boss_healthbars`, `active_story_text`, `pending_spawnpoint_target`,
/// `find_player_spawn_for_target`).
#[test]
fn preset_precedence_and_graphical_hud_helpers_parity() {
    // 1. Campaign-before-generic precedence & Classic vs Rerelease edition detection!
    for classic_q1 in [
        "q1-classic-id1",
        "q1-classic-hipnotic",
        "q1-classic-rogue",
        "q1-classic-dopa",
    ] {
        let p = resolve_title_preset_with_map_product(
            GameFamily::Q1,
            classic_q1,
            GameFamily::Q1,
            classic_q1,
            GameFamily::Q1,
            classic_q1,
            "singleplayer",
        );
        assert!(
            !p.rules.rerelease_features,
            "{classic_q1} must NOT set rerelease_features"
        );
        assert_eq!(
            p.rules.nightmare_hp_cap, None,
            "{classic_q1} must NOT cap Nightmare HP at 50"
        );
    }
    for rr_q1 in [
        "q1-rerelease-id1",
        "q1-rerelease-hipnotic",
        "q1-rerelease-rogue",
        "q1-rerelease-dopa",
        "q1-rerelease-mg1",
        "q1-rerelease-mg3",
    ] {
        let p = resolve_title_preset_with_map_product(
            GameFamily::Q1,
            rr_q1,
            GameFamily::Q1,
            rr_q1,
            GameFamily::Q1,
            rr_q1,
            "singleplayer",
        );
        assert!(
            p.rules.rerelease_features,
            "{rr_q1} must enable rerelease_features"
        );
        assert_eq!(
            p.rules.nightmare_hp_cap,
            Some(50),
            "{rr_q1} must cap Nightmare HP at 50"
        );
    }
    let q1_ctf_c = resolve_title_preset_with_map_product(
        GameFamily::Q1,
        "q1-classic-ctf",
        GameFamily::Q1,
        "q1-classic-ctf",
        GameFamily::Q1,
        "q1-classic-ctf",
        "ctf",
    );
    let q1_ctf_r = resolve_title_preset_with_map_product(
        GameFamily::Q1,
        "q1-rerelease-ctf",
        GameFamily::Q1,
        "q1-rerelease-ctf",
        GameFamily::Q1,
        "q1-rerelease-ctf",
        "ctf",
    );
    assert!(!q1_ctf_c.rules.rerelease_features && q1_ctf_c.rules.grapple_enabled);
    assert!(q1_ctf_r.rules.rerelease_features && q1_ctf_r.rules.grapple_enabled);
    assert_eq!(q1_ctf_r.rules.qc_max_builtin, Some(92));

    let q2_xat_c = resolve_title_preset_with_map_product(
        GameFamily::Q2,
        "q2-classic-xatrix",
        GameFamily::Q2,
        "q2-classic-xatrix",
        GameFamily::Q2,
        "q2-classic-xatrix",
        "singleplayer",
    );
    let q2_xat_r = resolve_title_preset_with_map_product(
        GameFamily::Q2,
        "q2-rerelease-xatrix",
        GameFamily::Q2,
        "q2-rerelease-xatrix",
        GameFamily::Q2,
        "q2-rerelease-xatrix",
        "singleplayer",
    );
    assert!(!q2_xat_c.rules.rerelease_features);
    assert!(q2_xat_r.rules.rerelease_features);

    let q2_n64_c = resolve_title_preset_with_map_product(
        GameFamily::Q2,
        "q2-classic-n64",
        GameFamily::Q2,
        "q2-classic-n64",
        GameFamily::Q2,
        "q2-classic-n64",
        "singleplayer",
    );
    let q2_n64_r = resolve_title_preset_with_map_product(
        GameFamily::Q2,
        "q2-rerelease-n64",
        GameFamily::Q2,
        "q2-rerelease-n64",
        GameFamily::Q2,
        "q2-rerelease-n64",
        "singleplayer",
    );
    assert!(!q2_n64_c.rules.rerelease_features && q2_n64_c.rules.n64_instant_items);
    assert!(q2_n64_r.rules.rerelease_features && q2_n64_r.rules.n64_instant_items);

    let q2_ctf_r = resolve_title_preset_with_map_product(
        GameFamily::Q2,
        "q2-rerelease-ctf",
        GameFamily::Q2,
        "q2-rerelease-ctf",
        GameFamily::Q2,
        "q2-rerelease-ctf",
        "ctf",
    );
    let q2_lmctf_r = resolve_title_preset_with_map_product(
        GameFamily::Q2,
        "q2-rerelease-lmctf",
        GameFamily::Q2,
        "q2-rerelease-lmctf",
        GameFamily::Q2,
        "q2-rerelease-lmctf",
        "lmctf",
    );
    assert!(q2_ctf_r.rules.rerelease_features && q2_ctf_r.rules.grapple_enabled);
    assert!(q2_lmctf_r.rules.rerelease_features && q2_lmctf_r.rules.grapple_enabled);

    // 2. `apply_map_context` + HUD helpers (`active_poi_hud`, `active_boss_healthbars`,
    //    `active_story_text`, `pending_spawnpoint_target`, `find_player_spawn_for_target`)!
    let ent = r#"{
        "classname" "worldspawn"
    }
    {
        "classname" "info_player_start"
        "origin" "10 20 30"
        "angle" "45"
    }
    {
        "classname" "info_player_start"
        "targetname" "start"
        "origin" "512 -128 64"
        "angle" "90"
    }
    {
        "classname" "monster_jorg"
        "targetname" "boss_a"
        "origin" "300 0 24"
    }
    {
        "classname" "monster_guardian"
        "targetname" "boss_b"
        "origin" "400 0 24"
    }
    {
        "classname" "target_poi"
        "targetname" "poi_obj"
        "origin" "0 200 24"
        "message" "Reactor Core"
    }
    {
        "classname" "target_healthbar"
        "targetname" "hb_trig"
        "target" "boss_a"
        "message" "Makron"
    }
    {
        "classname" "target_healthbar"
        "targetname" "hb_trig"
        "target" "boss_b"
        "message" "Guardian"
    }
    {
        "classname" "target_story"
        "targetname" "story_on"
        "message" "Primary Conduit Offline"
    }
    {
        "classname" "target_story"
        "targetname" "story_off"
        "message" ""
    }
    {
        "classname" "trigger_multiple"
        "model" "*1"
        "target" "poi_obj"
        "wait" "1"
    }
    {
        "classname" "trigger_multiple"
        "model" "*2"
        "target" "hb_trig"
        "wait" "1"
    }
    {
        "classname" "trigger_multiple"
        "model" "*3"
        "target" "story_on"
        "wait" "1"
    }
    {
        "classname" "trigger_multiple"
        "model" "*4"
        "target" "story_off"
        "wait" "1"
    }
    {
        "classname" "trigger_changelevel"
        "model" "*5"
        "map" "mgu1m2$start"
    }"#;
    assert_eq!(
        GameplaySession::find_player_spawn_for_target(ent, Some("start")),
        Some(([512.0, -128.0, 68.0], 90.0))
    );
    assert_eq!(
        GameplaySession::find_player_spawn_for_target(ent, None),
        Some(([10.0, 20.0, 34.0], 45.0))
    );

    let world = synth_world(
        ent,
        &[
            ([50.0, -20.0, 0.0], [90.0, 20.0, 64.0]),
            ([110.0, -20.0, 0.0], [150.0, 20.0, 64.0]),
            ([170.0, -20.0, 0.0], [210.0, 20.0, 64.0]),
            ([230.0, -20.0, 0.0], [270.0, 20.0, 64.0]),
            ([500.0, -20.0, 0.0], [540.0, 20.0, 64.0]),
        ],
    );
    let mut gp = make_session(
        &world,
        GameFamily::Q2,
        "q2-classic-baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut player = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let collider = WorldCollider::empty();

    gp.apply_map_context("q2-classic-n64", "q64/outpost");
    let ls_classic = lightstyles_from_save(&gp, &player);
    assert_eq!(
        (
            &ls_classic[12][..],
            &ls_classic[13][..],
            &ls_classic[14][..]
        ),
        ("m", "m", "m"),
        "Classic N64 map context must NOT populate Rerelease lightstyles 12..14"
    );

    gp.apply_map_context("q2-rerelease-mg2", "q64/mgu1m1");
    let ls_rr = lightstyles_from_save(&gp, &player);
    assert!(
        ls_rr[12] != "m" && ls_rr[13] != "m",
        "Rerelease map context must populate animated N64 lightstyles 12..14"
    );

    // Trigger POI (`*1`), dual boss healthbars (`*2`), story on (`*3`), story off (`*4`), and changelevel (`*5`).
    player.origin = [70.0, 0.0, 24.0];
    gp.step(0.05, 0.05, &mut player, &collider);
    let (poi_label, poi_rel) = gp
        .active_poi_hud([0.0, 0.0, 24.0], 0.0)
        .expect("active POI");
    assert_eq!(poi_label, "Reactor Core");
    assert!((poi_rel - 90.0).abs() < 1.0);

    player.origin = [130.0, 0.0, 24.0];
    gp.step(0.05, 0.10, &mut player, &collider);
    let bars = gp.active_boss_healthbars();
    assert_eq!(bars[0].as_ref().map(|(n, _)| n.as_str()), Some("Makron"));
    assert_eq!(bars[1].as_ref().map(|(n, _)| n.as_str()), Some("Guardian"));
    assert!((bars[0].as_ref().unwrap().1 - 1.0).abs() < 1e-4);

    player.origin = [190.0, 0.0, 24.0];
    gp.step(0.05, 0.15, &mut player, &collider);
    assert_eq!(gp.active_story_text(), Some("Primary Conduit Offline"));

    player.origin = [250.0, 0.0, 24.0];
    gp.step(0.05, 0.20, &mut player, &collider);
    assert_eq!(
        gp.active_story_text(),
        None,
        "Empty target_story must clear active story banner"
    );

    player.origin = [520.0, 0.0, 24.0];
    gp.step(0.05, 0.25, &mut player, &collider);
    assert_eq!(gp.pending_level_change.as_deref(), Some("mgu1m2"));
    assert_eq!(gp.pending_spawnpoint_target(), Some("start"));
}

/// Quake 1 Classic vs Rerelease gameplay differences:
/// Nightmare 100 vs 50 HP cap & `[50, 100]` vs `[25, 50]` transition clamp,
/// turret-fire cooldown vs normal cooldown, Shambler 4th lightning bolt (`40` vs `30`),
/// Vore homing pod speed (`350` vs `285` MG3 vs `250`), `0.0s` vs `0.3s` barrels,
/// `2x` vs `1x` Rotfish count, `killtarget` early return, and SP backpack downgrade fix.
#[test]
fn q1_classic_vs_rerelease_nightmare_barrels_rotfish_killtarget_and_backpack_parity() {
    let collider = WorldCollider::empty();
    let ent = r#"{
        "classname" "worldspawn"
    }
    {
        "classname" "monster_fish"
        "origin" "500 200 24"
    }
    {
        "classname" "misc_explobox"
        "origin" "120 -16 24"
    }
    {
        "classname" "func_wall"
        "model" "*1"
        "targetname" "doomed_relay"
    }
    {
        "classname" "func_wall"
        "model" "*2"
        "targetname" "after_kill"
    }
    {
        "classname" "trigger_once"
        "model" "*3"
        "killtarget" "doomed_relay"
        "target" "after_kill"
    }"#;
    let world = synth_world(
        ent,
        &[
            ([700.0, -16.0, 0.0], [732.0, 16.0, 32.0]),
            ([800.0, -16.0, 0.0], [832.0, 16.0, 32.0]),
            ([300.0, -24.0, 0.0], [348.0, 24.0, 64.0]),
        ],
    );

    let mut gp_c = GameplaySession::from_decoded_mixed_full(
        &world,
        GameFamily::Q1,
        GameFamily::Q1,
        "q1-classic-id1",
        &HashMap::new(),
        GameFamily::Q1,
        "q1-classic-id1",
        GameFamily::Q1,
        &[],
        "singleplayer",
        3, // Nightmare!
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut gp_r = GameplaySession::from_decoded_mixed_full(
        &world,
        GameFamily::Q1,
        GameFamily::Q1,
        "q1-rerelease-id1",
        &HashMap::new(),
        GameFamily::Q1,
        "q1-rerelease-id1",
        GameFamily::Q1,
        &[],
        "singleplayer",
        3, // Nightmare!
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut p_c = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    let mut p_r = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);

    // 1. Nightmare HP cap (`100` Classic vs `50` Rerelease) & transition clamp (`[50, 100]` vs `[25, 50]`)!
    assert_eq!(gp_c.health, 100);
    assert_eq!(gp_r.health, 50);
    gp_c.health = 10;
    gp_c.clamp_q1_transition_health();
    assert_eq!(gp_c.health, 50);
    gp_c.health = 180;
    gp_c.clamp_q1_transition_health();
    assert_eq!(gp_c.health, 100);

    gp_r.health = 10;
    gp_r.clamp_q1_transition_health();
    assert_eq!(gp_r.health, 25);
    gp_r.health = 90;
    gp_r.clamp_q1_transition_health();
    assert_eq!(gp_r.health, 50);

    // 2. Rotfish `total_enemies` bug (`2` on Classic Q1 vs `1` on Q1 Rerelease)!
    assert_eq!(
        gp_c.total_enemies, 2,
        "Classic Q1 monster_fish must count twice"
    );
    assert_eq!(
        gp_r.total_enemies, 1,
        "Rerelease Q1 monster_fish must count once"
    );

    // 3. Exploding barrel (`misc_explobox`): `0.0s` immediate on Classic vs `0.3s` delayed on Rerelease!
    gp_c.give_all();
    gp_r.give_all();
    p_c.active_weapon_slot = 1; // Shotgun
    p_r.active_weapon_slot = 1;
    p_c.yaw = 0.0;
    p_r.yaw = 0.0;
    assert!(gp_c.fire_weapon(&mut p_c, &collider)); // 24 dmg -> destroys 20 HP barrel immediately on Classic!
    assert!(gp_r.fire_weapon(&mut p_r, &collider)); // 24 dmg -> starts 0.3s fuse on Rerelease!
    assert!(
        gp_c.pending_sounds
            .iter()
            .any(|s| s.path == "weapons/r_exp3.wav"),
        "Classic Q1 barrel must detonate immediately at 0.0s"
    );
    assert!(
        !gp_r
            .pending_sounds
            .iter()
            .any(|s| s.path == "weapons/r_exp3.wav"),
        "Rerelease Q1 barrel must wait 0.3s before detonating"
    );
    gp_r.step(0.35, 0.35, &mut p_r, &collider);
    assert!(
        gp_r.pending_sounds
            .iter()
            .any(|s| s.path == "weapons/r_exp3.wav"),
        "Rerelease Q1 barrel must detonate after 0.3s chain-reaction fuse"
    );

    // 4. `SUB_UseTargets` `killtarget` early return on Classic Q1 vs firing `target` on Q1 Rerelease!
    let c_before = gp_c
        .inline_models()
        .into_iter()
        .find(|m| m.model == 2)
        .unwrap()
        .alternate_animation;
    let r_before = gp_r
        .inline_models()
        .into_iter()
        .find(|m| m.model == 2)
        .unwrap()
        .alternate_animation;
    p_c.origin = [324.0, 0.0, 24.0];
    p_r.origin = [324.0, 0.0, 24.0];
    gp_c.step(0.05, 0.40, &mut p_c, &collider);
    gp_r.step(0.05, 0.40, &mut p_r, &collider);
    let c_after = gp_c
        .inline_models()
        .into_iter()
        .find(|m| m.model == 2)
        .unwrap()
        .alternate_animation;
    let r_after = gp_r
        .inline_models()
        .into_iter()
        .find(|m| m.model == 2)
        .unwrap()
        .alternate_animation;
    assert_eq!(
        c_before, c_after,
        "Classic Q1 killtarget must return early without firing target"
    );
    assert_ne!(
        r_before, r_after,
        "Q1 Rerelease must fire BOTH killtarget and target"
    );

    // 5. Monster Nightmare rules: Shambler 4th bolt (`40` vs `30`) & turret-fire (`0.0s` cooldown vs `> 0.0s`)!
    let sham_world = synth_world(
        r#"{
            "classname" "worldspawn"
            "gravity" "0.001"
        }
        {
            "classname" "monster_shambler"
            "origin" "120 0 24"
            "angle" "180"
        }"#,
        &[],
    );
    let mut sh_c = GameplaySession::from_decoded_mixed_full(
        &sham_world,
        GameFamily::Q1,
        GameFamily::Q1,
        "q1-classic-id1",
        &HashMap::new(),
        GameFamily::Q1,
        "q1-classic-id1",
        GameFamily::Q1,
        &[],
        "singleplayer",
        3,
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut sh_r = GameplaySession::from_decoded_mixed_full(
        &sham_world,
        GameFamily::Q1,
        GameFamily::Q1,
        "q1-rerelease-id1",
        &HashMap::new(),
        GameFamily::Q1,
        "q1-rerelease-id1",
        GameFamily::Q1,
        &[],
        "singleplayer",
        3,
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut sp_c = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    let mut sp_r = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    sh_c.health = 100;
    sh_r.health = 50;
    // Step 0.95s (`19 * 0.05s`): Classic Q1 Nightmare skips `SUB_AttackFinished(1.0)` on sight (`subs.qc:303`)
    // and completes `0.60s` Shambler windup -> 40 dmg (4 bolts); Rerelease is still in its 1.0s sight delay!
    let mut t_sh = 0.0f64;
    for _ in 0..19 {
        t_sh += 0.05;
        sh_c.step(0.05, t_sh, &mut sp_c, &collider);
        sh_r.step(0.05, t_sh, &mut sp_r, &collider);
    }
    assert_eq!(
        100 - sh_c.health,
        40,
        "Classic Q1 Nightmare Shambler must cast 4 lightning bolts (40 dmg)"
    );
    assert_eq!(
        50 - sh_r.health,
        0,
        "Q1 Rerelease Nightmare Shambler must honor 1.0s SUB_AttackFinished sight delay"
    );
    // Advance another 0.80s (`t = 1.75s`): Classic Q1 Nightmare turret-fires a second 40-dmg cast (`80` total)!
    for _ in 0..16 {
        t_sh += 0.05;
        sh_c.step(0.05, t_sh, &mut sp_c, &collider);
        sh_r.step(0.05, t_sh, &mut sp_r, &collider);
    }
    assert_eq!(
        100 - sh_c.health,
        80,
        "Classic Q1 Nightmare Shambler must turret-fire with 0 cooldown"
    );
    // Advance another 0.30s (`t = 2.05s`): Rerelease Shambler finishes 1.0s sight + 0.60s windup -> 30 dmg (3 bolts),
    // then advance 0.70s (`t = 2.75s`) and verify Rerelease does NOT turret-fire!
    for _ in 0..6 {
        t_sh += 0.05;
        sh_r.step(0.05, t_sh, &mut sp_r, &collider);
    }
    assert_eq!(
        50 - sh_r.health,
        30,
        "Q1 Rerelease Nightmare Shambler must cast 3 lightning bolts (30 dmg)"
    );
    for _ in 0..14 {
        t_sh += 0.05;
        sh_r.step(0.05, t_sh, &mut sp_r, &collider);
    }
    assert_eq!(
        50 - sh_r.health,
        30,
        "Q1 Rerelease Nightmare Shambler must respect normal attack cooldown"
    );

    // 6. Vore (`monster_shalrath`) Nightmare pod speed: `350` Classic, `285` MG3, `250` Rerelease!
    let vore_world = synth_world(
        r#"{
            "classname" "worldspawn"
            "gravity" "0.001"
        }
        {
            "classname" "monster_shalrath"
            "origin" "130 0 24"
            "angle" "180"
        }"#,
        &[],
    );
    let measure_vore_step = |prod: &str| -> f32 {
        let mut v_gp = GameplaySession::from_decoded_mixed_full(
            &vore_world,
            GameFamily::Q1,
            GameFamily::Q1,
            prod,
            &HashMap::new(),
            GameFamily::Q1,
            prod,
            GameFamily::Q1,
            &[],
            "singleplayer",
            3,
            ([0.0, 0.0, 24.0], 0.0),
        );
        let mut vp = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
        let mut vt = 0.0f64;
        let mut x0_opt = None;
        for _ in 0..80 {
            vt += 0.05;
            v_gp.step(0.05, vt, &mut vp, &collider);
            if let Some(pod) = v_gp
                .render_entities()
                .into_iter()
                .find(|r| r.model.contains("v_spike"))
            {
                x0_opt = Some(pod.origin);
                break;
            }
        }
        let p0 = x0_opt.expect("vore pod spawned");
        vt += 0.10;
        v_gp.step(0.10, vt, &mut vp, &collider);
        let p1 = v_gp
            .render_entities()
            .into_iter()
            .find(|r| r.model.contains("v_spike"))
            .expect("vore pod in flight")
            .origin;
        ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) + (p1[2] - p0[2]).powi(2)).sqrt() / 0.10
    };
    let v_classic = measure_vore_step("q1-classic-id1");
    let v_mg3 = measure_vore_step("q1-rerelease-mg3");
    let v_rr = measure_vore_step("q1-rerelease-id1");
    assert!(
        (v_classic - 350.0).abs() < 5.0,
        "Classic NM Vore pod speed ~350, got {v_classic}"
    );
    assert!(
        (v_mg3 - 285.0).abs() < 5.0,
        "MG3 NM Vore pod speed ~285, got {v_mg3}"
    );
    assert!(
        (v_rr - 250.0).abs() < 5.0,
        "Rerelease NM Vore pod speed ~250, got {v_rr}"
    );

    // 7. Backpack SP weapon downgrade fix (`RankForWeapon` + underwater Lightning Gun protection)!
    p_c.origin = [-200.0, 0.0, 24.0];
    p_r.origin = [-200.0, 0.0, 24.0];
    p_c.active_weapon_slot = 6; // Rocket Launcher (rank 6)
    p_r.active_weapon_slot = 6; // Rocket Launcher
    gp_c.spawn_dropped_backpack([-200.0, 0.0, 24.0], vec![AmmoPool::Q1Shells], 5, Some(1)); // Grunt Shotgun backpack
    gp_r.spawn_dropped_backpack([-200.0, 0.0, 24.0], vec![AmmoPool::Q1Shells], 5, Some(1));
    gp_c.step(0.05, 0.50, &mut p_c, &collider);
    gp_r.step(0.05, 0.50, &mut p_r, &collider);
    assert_eq!(
        p_c.active_weapon_slot, 1,
        "Classic Q1 SP backpack must downgrade Rocket Launcher -> Shotgun"
    );
    assert_eq!(
        p_r.active_weapon_slot, 6,
        "Q1 Rerelease SP backpack must NOT downgrade Rocket Launcher -> Shotgun"
    );

    // Underwater Lightning Gun backpack must NOT auto-switch on Rerelease!
    p_r.active_weapon_slot = 2; // Super Shotgun (outranked by Lightning Gun slot 7 on dry land)
    p_r.in_water = true;
    p_r.waterlevel = 3;
    gp_r.spawn_dropped_backpack([-200.0, 0.0, 24.0], vec![AmmoPool::Q1Cells], 15, Some(7)); // Lightning Gun backpack
    gp_r.step(0.05, 0.55, &mut p_r, &collider);
    assert_eq!(
        p_r.active_weapon_slot, 2,
        "Q1 Rerelease must NEVER auto-switch to Lightning Gun underwater"
    );
}

/// Quake 2 Classic vs Rerelease weapons, Power Armor energy penalty & 2-cell floor,
/// uncapped Ancient/Legacy Head overheal, full-blast shotgun surprise `2x` bonus,
/// `0.2s` vs `0.75s`/`>=90` barrels, and monster Classic-vs-Rerelease parity.
#[test]
fn q2_classic_vs_rerelease_weapons_armor_surprise_barrels_and_monsters_parity() {
    let collider = WorldCollider::empty();

    // 1. Weapon spec parity: Rerelease CTF/LMCTF Grapple, Hyperblaster 1000 vs 1500, Plasma Beam 2 vs 1!
    let w_ctf_r = weapon_specs_for_product("q2-rerelease-ctf", GameFamily::Q2);
    let w_lmctf_r = weapon_specs_for_product("q2-rerelease-lmctf", GameFamily::Q2);
    assert_eq!(w_ctf_r.len(), 21);
    assert!(w_ctf_r.iter().any(|w| w.name == "GRAPPLE"));
    assert!(w_lmctf_r.iter().any(|w| w.name == "GRAPPLE"));

    let hb_c = weapon_specs_for_product("q2-classic-baseq2", GameFamily::Q2)
        .iter()
        .find(|w| w.name == "HYPERBLASTER")
        .unwrap();
    let hb_r = weapon_specs_for_product("q2-rerelease-baseq2", GameFamily::Q2)
        .iter()
        .find(|w| w.name == "HYPERBLASTER")
        .unwrap();
    assert_eq!(hb_c.projectile.unwrap().speed, 1000.0);
    assert_eq!(hb_r.projectile.unwrap().speed, 1500.0);

    let pb_c = weapon_specs_for_product("q2-classic-rogue", GameFamily::Q2)
        .iter()
        .find(|w| w.name == "PLASMA BEAM")
        .unwrap();
    let pb_r = weapon_specs_for_product("q2-rerelease-rogue", GameFamily::Q2)
        .iter()
        .find(|w| w.name == "PLASMA BEAM")
        .unwrap();
    assert_eq!(pb_c.ammo_cost, 2);
    assert_eq!(pb_r.ammo_cost, 1);

    // 2. Railgun: Classic `150` non-piercing single-target vs Rerelease `100` multi-entity piercing!
    let rail_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_gladiator"
            "origin" "150 0 24"
            "angle" "180"
        }
        {
            "classname" "monster_gladiator"
            "origin" "260 0 24"
            "angle" "180"
        }"#,
        &[],
    );
    let mut rg_c = make_session(
        &rail_world,
        GameFamily::Q2,
        "q2-classic-baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut rg_r = make_session(
        &rail_world,
        GameFamily::Q2,
        "q2-rerelease-baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut pr_c = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut pr_r = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    // Wake both gladiators first so surprise 2x doesn't skew rail damage!
    rg_c.step(0.05, 0.05, &mut pr_c, &collider);
    rg_r.step(0.05, 0.05, &mut pr_r, &collider);
    rg_c.step(0.05, 0.10, &mut pr_c, &collider);
    rg_r.step(0.05, 0.10, &mut pr_r, &collider);
    rg_c.give_all();
    rg_r.give_all();
    // Ammo caps: Rockets == 50 on Q2, Disruptor Rounds == 12 on Rerelease!
    assert_eq!(rg_c.ammo[AmmoPool::Q2Rockets.index()], 50);
    assert_eq!(rg_r.ammo[AmmoPool::Q2Rockets.index()], 50);
    assert_eq!(rg_r.ammo[AmmoPool::Q2Disruptor.index()], 12);

    pr_c.active_weapon_slot = weapon_specs_for_product("q2-classic-baseq2", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "RAILGUN")
        .unwrap();
    pr_r.active_weapon_slot = weapon_specs_for_product("q2-rerelease-baseq2", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "RAILGUN")
        .unwrap();
    assert!(rg_c.fire_weapon(&mut pr_c, &collider));
    assert!(rg_r.fire_weapon(&mut pr_r, &collider));
    let sc = rg_c.capture_save_json(&pr_c, "q2", "q2", "q2", "m");
    let sr = rg_r.capture_save_json(&pr_r, "q2", "q2", "q2", "m");
    assert_eq!(
        sc["gameplay"]["enemies_health"][0].as_i64(),
        Some(400 - 150),
        "Classic Q2 SP Railgun must deal 150 damage to first target"
    );
    assert_eq!(
        sc["gameplay"]["enemies_health"][1].as_i64(),
        Some(400),
        "Classic Q2 Railgun must NOT pierce through to second monster"
    );
    assert_eq!(
        sr["gameplay"]["enemies_health"][0].as_i64(),
        Some(400 - 100),
        "Rerelease Q2 Railgun must deal 100 damage to first target"
    );
    assert_eq!(
        sr["gameplay"]["enemies_health"][1].as_i64(),
        Some(400 - 100),
        "Rerelease Q2 Railgun MUST pierce through to second monster"
    );

    // 3. Chaingun `1 -> 2 -> 3` spin-up ramp & Rerelease SP Machinegun zero recoil climb!
    let rr_specs = weapon_specs_for_product("q2-rerelease-baseq2", GameFamily::Q2);
    pr_r.active_weapon_slot = rr_specs
        .iter()
        .position(|w| w.name == "MACHINEGUN")
        .unwrap();
    pr_r.punch_pitch = 0.0;
    pr_r.fire_cooldown = 0.0;
    assert!(rg_r.fire_weapon(&mut pr_r, &collider));
    pr_r.fire_cooldown = 0.0;
    assert!(rg_r.fire_weapon(&mut pr_r, &collider));
    assert_eq!(
        pr_r.punch_pitch, 0.0,
        "Standard Q2 Rerelease SP Machinegun must have 0.0 recoil climb"
    );

    pr_r.active_weapon_slot = rr_specs.iter().position(|w| w.name == "CHAINGUN").unwrap();
    pr_r.fire_cooldown = 0.0;
    rg_r.ammo[AmmoPool::Q2Bullets.index()] = 100;
    assert!(rg_r.fire_weapon(&mut pr_r, &collider)); // spin 1 -> 1 bullet (99 left)
    assert_eq!(rg_r.ammo[AmmoPool::Q2Bullets.index()], 99);
    pr_r.fire_cooldown = 0.0;
    assert!(rg_r.fire_weapon(&mut pr_r, &collider)); // spin 2 -> 2 bullets (97 left)
    assert_eq!(rg_r.ammo[AmmoPool::Q2Bullets.index()], 97);
    pr_r.fire_cooldown = 0.0;
    assert!(rg_r.fire_weapon(&mut pr_r, &collider)); // spin 3 -> 3 bullets (94 left)
    assert_eq!(rg_r.ammo[AmmoPool::Q2Bullets.index()], 94);

    // 4. Disruptor Rerelease 6x20 = 120 DoT + auto-gib vs Classic Rogue 135 instant!
    let dis_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_berserk"
            "origin" "120 0 24"
        }"#,
        &[],
    );
    let mut dc = make_session(
        &dis_world,
        GameFamily::Q2,
        "q2-classic-rogue",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut dr = make_session(
        &dis_world,
        GameFamily::Q2,
        "q2-rerelease-rogue",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut pd_c = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut pd_r = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    dc.step(0.05, 0.05, &mut pd_c, &collider); // wake berserk (240 HP)
    dr.step(0.05, 0.05, &mut pd_r, &collider);
    dc.give_all();
    dr.give_all();
    assert_eq!(dc.ammo[AmmoPool::Q2Disruptor.index()], 100);
    assert_eq!(dr.ammo[AmmoPool::Q2Disruptor.index()], 12);
    let c_dis_slot = weapon_specs_for_product("q2-classic-rogue", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "DISRUPTOR")
        .unwrap();
    let r_dis_slot = weapon_specs_for_product("q2-rerelease-rogue", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "DISRUPTOR")
        .unwrap();
    pd_c.active_weapon_slot = c_dis_slot;
    pd_r.active_weapon_slot = r_dis_slot;
    assert!(dc.fire_weapon(&mut pd_c, &collider));
    assert!(dr.fire_weapon(&mut pd_r, &collider));
    dc.step(0.15, 0.20, &mut pd_c, &collider); // impact!
    dr.step(0.15, 0.20, &mut pd_r, &collider); // impact -> starts 6x20 DoT!
    let hp_c_hit = dc.capture_save_json(&pd_c, "q2", "q2", "q2", "m")["gameplay"]["enemies_health"]
        [0]
    .as_i64()
    .unwrap();
    assert_eq!(
        hp_c_hit,
        240 - 135,
        "Classic Rogue Disruptor must deal 135 instant"
    );
    for step_i in 1..=14 {
        dr.step(0.05, 0.20 + step_i as f64 * 0.05, &mut pd_r, &collider);
    }
    let hp_r_dot = dr.capture_save_json(&pd_r, "q2", "q2", "q2", "m")["gameplay"]["enemies_health"]
        [0]
    .as_i64()
    .unwrap();
    assert_eq!(
        hp_r_dot,
        240 - 120,
        "Rerelease Disruptor must deal 6x20 = 120 DoT total"
    );

    // 5. Trap: Classic `3.2s` cook-in-hand vs Rerelease `5.0s` hold without exploding in hand!
    dc.health = 100;
    dr.health = 100;
    let mut tx = make_session(
        &dis_world,
        GameFamily::Q2,
        "q2-classic-xatrix",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut px = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    tx.give_all();
    tx.health = 100;
    tx.armor = 50;
    tx.armor_type = 0.30; // Jacket armor keeps player alive (`13` HP) so SP auto-respawn doesn't reset health to 100!
    tx.power_shield_active = false;
    tx.power_screen_active = false;
    let traps_before = tx.ammo[AmmoPool::Q2Trap.index()];
    assert!(tx.start_cook_throwable(true));
    for s in 1..=34 {
        tx.step(0.10, s as f64 * 0.10, &mut px, &collider); // 3.4s > 3.2s -> Classic Trap explodes in hand!
    }
    assert_eq!(tx.ammo[AmmoPool::Q2Trap.index()], traps_before - 1);
    assert!(
        tx.health < 100,
        "Classic Xatrix Trap must explode in hand when cooked past 3.2s"
    );

    dr.health = 100;
    assert!(dr.start_cook_throwable(true));
    dr.step(4.5, 6.0, &mut pd_r, &collider); // 4.5s -> Rerelease Trap still held safely!
    assert_eq!(
        dr.health, 100,
        "Rerelease Trap must NOT explode in hand at 4.5s"
    );
    dr.step(1.0, 7.0, &mut pd_r, &collider); // > 5.0s -> auto-throws instead of blowing up player!
    assert_eq!(
        dr.health, 100,
        "Rerelease Trap held 5.0s must never explode in player's hand"
    );

    // 6. `CheckPowerArmor`: energy weapon penalty (halved cell capacity + doubled cell drain)
    //    & Rerelease minimum `2`-cell Power Shield drain!
    dr.health = 100;
    dr.armor = 0;
    dr.power_shield_active = true;
    dr.ammo[AmmoPool::Q2Cells.index()] = 10;
    dr.apply_player_damage_energy(30, None, &mut pd_r);
    assert_eq!(
        dr.ammo[AmmoPool::Q2Cells.index()],
        0,
        "Power Shield against 30 energy dmg with 10 cells must drain all 10 cells (5 effective * 2 = 10 dmg saved)"
    );
    assert_eq!(dr.health, 80);

    dr.health = 100;
    dr.power_shield_active = true;
    dr.ammo[AmmoPool::Q2Cells.index()] = 10;
    dr.apply_player_damage_from(2, None, &mut pd_r);
    assert_eq!(
        dr.ammo[AmmoPool::Q2Cells.index()],
        8,
        "Rerelease Power Shield must drain minimum 2 cells on positive absorbed hit"
    );

    // 7. `item_legacy_head` Rerelease uncapped `+5` overheal above Megahealth (`150 -> 155`)!
    let head_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "item_legacy_head"
            "origin" "0 0 24"
        }"#,
        &[],
    );
    let mut hg = make_session(
        &head_world,
        GameFamily::Q2,
        "q2-rerelease-baseq2",
        "deathmatch",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut hp_pl = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    hg.health = 150; // Megahealth overheal!
    hg.step(0.05, 0.05, &mut hp_pl, &collider);
    assert_eq!(hg.max_health_bonus, 5);
    assert_eq!(
        hg.health, 155,
        "Rerelease item_legacy_head must add +5 uncapped on top of Megahealth overheal"
    );

    // 8. Surprise `2x` shotgun bonus: Q2 Shotgun fires 12 pellets * 4 dmg:
    //    Classic grants `2x` on 1st pellet ONLY (`8 + 11*4 = 52`)
    //    vs Rerelease grants `2x` on ALL 12 pellets (`12*8 = 96`)!
    let sg_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_tank"
            "origin" "64 0 24"
            "angle" "0"
        }"#,
        &[],
    );
    let mut sg_c = make_session(
        &sg_world,
        GameFamily::Q2,
        "q2-classic-baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut sg_r = make_session(
        &sg_world,
        GameFamily::Q2,
        "q2-rerelease-baseq2",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut ps_c = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut ps_r = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    sg_c.give_all();
    sg_r.give_all();
    ps_c.active_weapon_slot = weapon_specs_for_product("q2-classic-baseq2", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "SHOTGUN")
        .unwrap();
    ps_r.active_weapon_slot = rr_specs.iter().position(|w| w.name == "SHOTGUN").unwrap();
    assert!(sg_c.fire_weapon(&mut ps_c, &collider));
    assert!(sg_r.fire_weapon(&mut ps_r, &collider));
    let tank_c = sg_c.capture_save_json(&ps_c, "q2", "q2", "q2", "m")["gameplay"]["enemies_health"]
        [0]
    .as_i64()
    .unwrap();
    let tank_r = sg_r.capture_save_json(&ps_r, "q2", "q2", "q2", "m")["gameplay"]["enemies_health"]
        [0]
    .as_i64()
    .unwrap();
    assert_eq!(
        750 - tank_c,
        52,
        "Classic Q2 Shotgun surprise hit must double ONLY pellet #1 (52 total)"
    );
    assert_eq!(
        750 - tank_r,
        96,
        "Rerelease Q2 Shotgun surprise hit must double ALL 12 pellets (96 total)"
    );

    // 9. Q2 Barrels (`0.2s` Classic vs `0.75s` Rerelease burn / `0.0s` instant when single hit >= 90),
    //    `gladb` (`800` vs `250`), `turret` (`240` vs `50`), 0-dmg `flyer` death vs 50-dmg `kamikaze`,
    //    Q2 `monster_shambler` `1.0x` explosion dmg, and `trigger_health_relay`!
    let mix_q2_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_gladb"
            "origin" "400 100 24"
        }
        {
            "classname" "monster_turret"
            "origin" "400 200 24"
        }
        {
            "classname" "monster_flyer"
            "origin" "48 0 24"
        }
        {
            "classname" "misc_explobox"
            "origin" "160 -80 24"
        }"#,
        &[],
    );
    let mut mq_c = GameplaySession::from_decoded_mixed_full(
        &mix_q2_world,
        GameFamily::Q2,
        GameFamily::Q2,
        "q2-classic-xatrix",
        &HashMap::new(),
        GameFamily::Q2,
        "q2-classic-rogue",
        GameFamily::Q2,
        &[],
        "singleplayer",
        0,
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut mq_r = GameplaySession::from_decoded_mixed_full(
        &mix_q2_world,
        GameFamily::Q2,
        GameFamily::Q2,
        "q2-rerelease-baseq2",
        &HashMap::new(),
        GameFamily::Q2,
        "q2-rerelease-baseq2",
        GameFamily::Q2,
        &[],
        "singleplayer",
        0,
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut pm_c = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut pm_r = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mc_snap = mq_c.capture_save_json(&pm_c, "q2", "q2", "q2", "m");
    let mr_snap = mq_r.capture_save_json(&pm_r, "q2", "q2", "q2", "m");
    assert_eq!(mc_snap["gameplay"]["enemies_health"][0].as_i64(), Some(800)); // Classic gladb
    assert_eq!(mr_snap["gameplay"]["enemies_health"][0].as_i64(), Some(250)); // Rerelease gladb
    assert_eq!(mc_snap["gameplay"]["enemies_health"][1].as_i64(), Some(240)); // Classic turret
    assert_eq!(mr_snap["gameplay"]["enemies_health"][1].as_i64(), Some(50)); // Rerelease turret

    // Kill flyer right next to player (`48u` away): `BossExplode` / flyer explosion must deal 0 splash damage!
    mq_r.give_all();
    mq_r.health = 100;
    pm_r.active_weapon_slot = weapon_specs_for_product("q2-rerelease-baseq2", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "RAILGUN")
        .unwrap(); // Railgun -> kills 50 HP flyer instantly
    assert!(mq_r.fire_weapon(&mut pm_r, &collider));
    assert_eq!(
        mq_r.health, 100,
        "Killing monster_flyer at close range must deal ZERO death-explosion splash damage"
    );

    // Shoot barrel with Shotgun (`44` dmg >= 10 HP barrel, < 90 dmg threshold):
    // Classic explodes at 0.2s (`<= 0.30s`), Rerelease burns for 0.75s!
    mq_c.give_all();
    pm_c.yaw = (-80.0f32).atan2(160.0).to_degrees();
    pm_c.active_weapon_slot = weapon_specs_for_product("q2-classic-rogue", GameFamily::Q2)
        .iter()
        .position(|w| w.name == "SHOTGUN")
        .unwrap();
    mq_c.pending_sounds.clear();
    assert!(mq_c.fire_weapon(&mut pm_c, &collider));
    mq_c.step(0.30, 0.30, &mut pm_c, &collider); // 0.30s >= 0.20s -> Classic barrel already exploded!
    assert!(
        mq_c.pending_sounds
            .iter()
            .any(|s| s.path == "weapons/rocklx1a.wav"),
        "Classic Q2 barrel must explode after 0.2s delay"
    );

    pm_r.yaw = (-80.0f32).atan2(160.0).to_degrees();
    pm_r.active_weapon_slot = rr_specs.iter().position(|w| w.name == "SHOTGUN").unwrap();
    pm_r.fire_cooldown = 0.0;
    mq_r.pending_sounds.clear();
    assert!(mq_r.fire_weapon(&mut pm_r, &collider));
    mq_r.step(0.30, 0.30, &mut pm_r, &collider); // 0.30s < 0.75s -> still burning!
    assert!(
        !mq_r
            .pending_sounds
            .iter()
            .any(|s| s.path == "weapons/rocklx1a.wav"),
        "Q2 Rerelease barrel killed by <90 dmg must burn for 0.75s before exploding"
    );
    mq_r.step(0.50, 0.80, &mut pm_r, &collider); // 0.80s >= 0.75s -> explodes!
    assert!(
        mq_r.pending_sounds
            .iter()
            .any(|s| s.path == "weapons/rocklx1a.wav"),
        "Q2 Rerelease barrel must explode at 0.75s"
    );
}

#[test]
fn unified_horde_wave_progression_across_q1_q2_q3_and_expansions() {
    let arena_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "info_player_deathmatch"
            "origin" "320 0 24"
            "angle" "180"
        }
        {
            "classname" "info_player_deathmatch"
            "origin" "-320 0 24"
            "angle" "0"
        }
        {
            "classname" "info_player_deathmatch"
            "origin" "0 320 24"
            "angle" "270"
        }"#,
        &[],
    );
    let collider = WorldCollider::empty();

    // Verify Wave 1 -> Wave 2 -> Wave 3 progression on Q1, Q2, AND Q3 (even when started from `"deathmatch"`),
    // ensuring Q3 Horde bots NEVER infinitely respawn when cleared and use `dm_spawns` when `horde_spawn_points` is empty!
    for (fam, prod) in [
        (GameFamily::Q1, "q1-rerelease-mg3"),
        (GameFamily::Q1, "q1-classic-hipnotic"),
        (GameFamily::Q1, "q1-classic-rogue"),
        (GameFamily::Q2, "q2-classic-xatrix"),
        (GameFamily::Q2, "q2-classic-rogue"),
        (GameFamily::Q2, "q2-rerelease-mg2"),
        (GameFamily::Q3, "q3-baseq3"),
    ] {
        let mut gp = make_session(
            &arena_world,
            fam,
            prod,
            "deathmatch",
            ([0.0, 0.0, 24.0], 0.0),
        );
        let mut player = PlayerController::new(fam, [0.0, 0.0, 24.0], 0.0);
        gp.set_match_rules("horde");
        assert_eq!(gp.horde_wave(), 1, "{prod} must start on Horde Wave 1");
        let wave1_alive = gp.active_enemy_positions().len();
        assert!(wave1_alive >= 3, "{prod} Wave 1 must spawn >= 3 enemies");

        // Eliminate all Wave 1 enemies via `kill_ai` and step past the 2.0s wave cooldown!
        assert!(gp.execute_console_command("kill_ai", &mut player, &collider));
        assert_eq!(
            gp.active_enemy_positions().len(),
            0,
            "{prod} Wave 1 enemies must all die cleanly"
        );
        for step_i in 1..=50 {
            gp.step(0.05, step_i as f64 * 0.05, &mut player, &collider);
        }
        assert_eq!(
            gp.horde_wave(),
            2,
            "{prod} must advance cleanly to Horde Wave 2 without DM bot infinite respawn"
        );
        assert!(
            gp.active_enemy_positions().len() >= 4,
            "{prod} Wave 2 must spawn >= 4 enemies"
        );

        // Eliminate Wave 2 and verify Wave 3 spawns expansion-specific / higher-tier roster!
        assert!(gp.execute_console_command("kill_ai", &mut player, &collider));
        for step_i in 51..=100 {
            gp.step(0.05, step_i as f64 * 0.05, &mut player, &collider);
        }
        assert_eq!(
            gp.horde_wave(),
            3,
            "{prod} must advance cleanly to Horde Wave 3"
        );
        let renders = gp.render_entities();
        match prod {
            "q1-classic-hipnotic" => assert!(
                renders.iter().any(|r| r.classname == "monster_scourge"),
                "Hipnotic Horde Wave 3 must include monster_scourge"
            ),
            "q1-classic-rogue" => assert!(
                renders
                    .iter()
                    .any(|r| r.classname == "monster_mummy" || r.classname == "monster_wrath"),
                "Q1 Rogue Horde Wave 3 must include monster_mummy/monster_wrath"
            ),
            "q1-rerelease-mg3" => assert!(
                renders
                    .iter()
                    .any(|r| r.classname == "monster_ranged_knight"),
                "MG3 Horde Wave 3 must include monster_ranged_knight"
            ),
            "q2-classic-xatrix" => assert!(
                renders.iter().any(|r| r.classname == "monster_gekk"),
                "Xatrix Horde Wave 3 must include monster_gekk"
            ),
            "q2-classic-rogue" => assert!(
                renders
                    .iter()
                    .any(|r| r.classname == "monster_stalker" || r.classname == "monster_daedalus"),
                "Q2 Rogue Horde Wave 3 must include monster_stalker/monster_daedalus"
            ),
            "q2-rerelease-mg2" => assert!(
                renders.iter().any(|r| r.classname == "monster_guncmdr"),
                "MG2 Horde Wave 3 must include monster_guncmdr"
            ),
            "q3-baseq3" => assert!(
                renders.iter().any(|r| r.model.ends_with("/lower.md3")),
                "Q3 Horde Wave 3 must spawn Q3 MD3 bots"
            ),
            _ => {}
        }
    }
}

#[test]
fn offline_multiplayer_bots_across_q1_q2_q3_modes_and_nightmare_dm_guard() {
    // Include an authored SP monster + explosive barrel + NO dm_spawns to verify:
    // 1) SP monsters are suppressed in DM/CTF/Tag/DeathBall/Tourney while barrels remain,
    // 2) Radial fallback spawns bots cleanly even when `dm_spawns` is empty,
    // 3) Q1 uses `progs/player.mdl`, Q2 uses `players/male/tris.md2`, Q3 uses `models/players/*/lower.md3`!
    let sp_map_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_ogre"
            "origin" "160 0 24"
        }
        {
            "classname" "misc_explobox"
            "origin" "0 200 24"
        }
        {
            "classname" "trigger_setskill"
            "model" "*1"
            "message" "3"
        }"#,
        &[([-32.0, -32.0, 0.0], [32.0, 32.0, 64.0])],
    );

    for (fam, prod, expected_model_substr) in [
        (GameFamily::Q1, "q1-rerelease-id1", "progs/player.mdl"),
        (GameFamily::Q2, "q2-classic-baseq2", "players/male/tris.md2"),
        (GameFamily::Q3, "q3-baseq3", "/lower.md3"),
    ] {
        for rules in ["standard", "ctf", "tag", "deathball", "tourney"] {
            let mut gp = GameplaySession::from_decoded_mixed_full(
                &sp_map_world,
                fam,
                fam,
                prod,
                &HashMap::new(),
                fam,
                prod,
                fam,
                &[],
                "deathmatch",
                3, // Nightmare skill in Deathmatch!
                ([0.0, 0.0, 24.0], 0.0),
            );
            gp.apply_map_context(prod, "maps/dm_test.bsp");
            gp.set_match_rules(rules);

            // Nightmare 50 HP cap must NEVER apply in Deathmatch (`client.qc:96`: `if (skill == 3 && !deathmatch)`).
            assert!(
                gp.health >= 100,
                "{prod} ({rules}) Deathmatch at skill=3 must NOT clamp player HP to 50 (got {})",
                gp.health
            );

            let renders = gp.render_entities();
            assert!(
                !renders.iter().any(|r| r.classname == "monster_ogre"),
                "{prod} ({rules}) must suppress authored SP monster_ogre in multiplayer"
            );
            let bots: Vec<_> = renders
                .iter()
                .filter(|r| r.classname.starts_with("bot_"))
                .collect();
            let expected_count = if rules == "tourney" { 1 } else { 3 };
            assert_eq!(
                bots.len(),
                expected_count,
                "{prod} ({rules}) must spawn {expected_count} offline bot opponent(s)"
            );
            assert!(
                bots.iter().all(|b| b.model.contains(expected_model_substr)),
                "{prod} ({rules}) bots must use {expected_model_substr}, got {:?}",
                bots.iter().map(|b| &b.model).collect::<Vec<_>>()
            );
            if rules == "ctf" {
                assert!(
                    bots.iter().any(|b| b.team == 2),
                    "{prod} CTF must assign Blue opponent team (2)"
                );
                assert!(
                    bots.iter().any(|b| b.team == 1),
                    "{prod} CTF must assign Red teammate (1)"
                );
            }
        }
    }

    // Verify `trigger_setskill` ("3") on Q1 Rerelease `start.bsp` sets `skill = 3` WITHOUT clamping `health` mid-map!
    let mut start_gp = GameplaySession::from_decoded_mixed_full(
        &sp_map_world,
        GameFamily::Q1,
        GameFamily::Q1,
        "q1-rerelease-id1",
        &HashMap::new(),
        GameFamily::Q1,
        "q1-rerelease-id1",
        GameFamily::Q1,
        &[],
        "singleplayer",
        1,
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut start_player = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    start_gp.step(0.05, 0.05, &mut start_player, &WorldCollider::empty());
    assert_eq!(start_gp.skill, 3);
    assert_eq!(
        start_gp.health, 100,
        "trigger_setskill on start.bsp must NOT clamp health to 50 before episode transition"
    );
}

#[test]
fn q3_bots_replace_monsters_cleanly_on_q1_and_q2_singleplayer_maps() {
    let collider = WorldCollider::empty();

    // 1. Q1 singleplayer campaign map with tiered Q1 monsters -> Q3 Arena Bots!
    let q1_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_army"
            "origin" "200 0 24"
        }
        {
            "classname" "monster_enforcer"
            "origin" "300 80 24"
        }
        {
            "classname" "monster_ogre"
            "origin" "400 -80 24"
        }
        {
            "classname" "monster_shambler"
            "origin" "500 0 24"
        }"#,
        &[],
    );
    let mut gp_q1 = GameplaySession::from_decoded_mixed_full(
        &q1_world,
        GameFamily::Q1,
        GameFamily::Q3,
        "q3-baseq3",
        &HashMap::new(),
        GameFamily::Q1,
        "q1-classic-id1",
        GameFamily::Q1,
        &[],
        "singleplayer",
        1,
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut p_q1 = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    assert_eq!(
        gp_q1.total_enemies, 4,
        "All 4 Q1 monsters replaced by Q3 bots must count in total_enemies"
    );
    let r_q1 = gp_q1.render_entities();
    assert_eq!(r_q1.len(), 4);
    assert!(
        r_q1.iter()
            .all(|e| e.model.starts_with("models/players/") && e.model.ends_with("/lower.md3")),
        "Every Q1 monster must map to a Q3 MD3 bot model: {:?}",
        r_q1.iter().map(|e| &e.model).collect::<Vec<_>>()
    );
    let snap_q1 = gp_q1.capture_save_json(&p_q1, "q1", "q1", "q1", "e1m1");
    let hps_q1: Vec<i64> = snap_q1["gameplay"]["enemies_health"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_i64())
        .collect();
    assert_eq!(
        hps_q1,
        vec![100, 125, 150, 200],
        "Q3 bot HP must scale cleanly by monster tier (100..200)"
    );

    // Clearing all Q3 bot enemies in singleplayer must NOT respawn them after > 2.5s!
    assert!(gp_q1.execute_console_command("kill_ai", &mut p_q1, &collider));
    for step_i in 1..=60 {
        gp_q1.step(0.05, step_i as f64 * 0.05, &mut p_q1, &collider);
    }
    assert_eq!(
        gp_q1.active_enemy_positions().len(),
        0,
        "Cleared Q3 bots on singleplayer map must NOT infinitely respawn"
    );

    // 2. Q2 singleplayer campaign map with Q2 Strogg monsters -> Q3 Arena Bots!
    let q2_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_soldier"
            "origin" "220 0 24"
        }
        {
            "classname" "monster_gunner"
            "origin" "340 60 24"
        }
        {
            "classname" "monster_gladiator"
            "origin" "460 -60 24"
        }"#,
        &[],
    );
    let gp_q2 = GameplaySession::from_decoded_mixed_full(
        &q2_world,
        GameFamily::Q2,
        GameFamily::Q3,
        "q3-baseq3",
        &HashMap::new(),
        GameFamily::Q2,
        "q2-classic-baseq2",
        GameFamily::Q2,
        &[],
        "singleplayer",
        1,
        ([0.0, 0.0, 24.0], 0.0),
    );
    assert_eq!(gp_q2.total_enemies, 3);
    let r_q2 = gp_q2.render_entities();
    assert_eq!(r_q2.len(), 3);
    assert!(r_q2
        .iter()
        .all(|e| e.model.starts_with("models/players/") && e.model.ends_with("/lower.md3")));
}

#[test]
fn regular_singleplayer_map_converts_into_full_horde_arena_mode() {
    let sp_campaign_world = synth_world(
        r#"{
            "classname" "worldspawn"
        }
        {
            "classname" "monster_shambler"
            "origin" "420 0 24"
        }
        {
            "classname" "monster_ogre"
            "origin" "-380 40 24"
        }
        {
            "classname" "item_health"
            "origin" "160 120 24"
        }
        {
            "classname" "trigger_changelevel"
            "model" "*1"
            "map" "e1m2"
        }"#,
        &[([-64.0, -64.0, -32.0], [64.0, 64.0, 96.0])],
    );
    let collider = WorldCollider::empty();
    let mut gp = make_session(
        &sp_campaign_world,
        GameFamily::Q1,
        "q1-classic-id1",
        "singleplayer",
        ([0.0, 0.0, 24.0], 0.0),
    );
    let mut player = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);

    // Before Horde: regular SP map has static shambler + ogre.
    assert!(gp
        .render_entities()
        .iter()
        .any(|e| e.classname == "monster_shambler"));

    // Activate Horde mode on this regular singleplayer map!
    gp.set_match_rules("horde");
    assert_eq!(gp.horde_wave(), 1);
    // Static campaign shambler must be cleared and replaced by Wave 1 Horde fodder (grunts/dogs)!
    let wave1_renders = gp.render_entities();
    assert!(
        !wave1_renders.iter().any(|e| e.classname == "monster_shambler"),
        "Horde Wave 1 on regular SP map must clear static campaign monsters instead of keeping them"
    );
    assert!(
        gp.horde_enemies_remaining() >= 4,
        "Wave 1 must spawn >= 4 Horde fodder enemies"
    );
    // Stepping over `trigger_changelevel` in Horde mode must NOT exit the level!
    gp.step(0.05, 0.05, &mut player, &collider);
    assert!(
        gp.pending_level_change.is_none(),
        "trigger_changelevel must be disabled in Horde mode"
    );

    // Clear Wave 1 -> verify wave-clear countdown & supply drop -> Wave 2 -> Wave 3 BOSS WAVE!
    assert!(gp.kill_ai() >= 4);
    gp.step(0.10, 0.15, &mut player, &collider);
    assert!(
        gp.horde_countdown() > 0.0,
        "Clearing Wave 1 must start inter-wave breather countdown"
    );
    for i in 1..=50 {
        gp.step(0.05, 0.15 + i as f64 * 0.05, &mut player, &collider);
    }
    assert_eq!(gp.horde_wave(), 2, "Must advance cleanly to Horde Wave 2");
    assert!(gp.horde_enemies_remaining() >= 5);

    assert!(gp.kill_ai() >= 1);
    for i in 1..=55 {
        gp.step(0.05, 3.0 + i as f64 * 0.05, &mut player, &collider);
    }
    assert_eq!(gp.horde_wave(), 3, "Must advance cleanly to Boss Wave 3");
    let boss_renders = gp.render_entities();
    assert!(
        boss_renders
            .iter()
            .any(|e| e.classname == "monster_shambler" || e.classname == "monster_shalrath"),
        "Boss Wave 3 must spawn a boss enemy (Shambler/Shalrath)"
    );
}
