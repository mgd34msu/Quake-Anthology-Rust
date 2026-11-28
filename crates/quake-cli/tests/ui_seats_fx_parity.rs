// SPDX-License-Identifier: GPL-2.0-or-later
//! Wave 2 Parity Tests: Split-Screen Seats, Console/Cvars/Bindings, Classic Hotkey Isolation,
//! Native Q1/Q2/Q3 HUDs, Q2 `SCR_ExecuteLayoutString` & `cl_inv.c`, Death Cameras,
//! Viewmodels, Pickups, Dlights, 3-Clip Q2 `r_explode`, Eye-Only Underwater Audio / Q1 Ambients,
//! and `.mdl`/`.md2` Monster Animation Clips.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::common::CommandDialect;
use quake_contracts::ui::PhysicalInput;
use quake_core::binding_store::BindingStore;
use quake_core::bindings::{named_physical_input, register_binding_commands};
use quake_core::canonical_supply::{
    expansion_source_supply_for, expansion_supply_for, normalize_canonical_supply_id,
    register_console_catalog_cvars, CONSOLE_CATALOG,
};
use quake_core::command_buffer::CommandBuffer;
use quake_core::cvars::CvarRegistry;
use quake_core::input_buttons::KButton;
use quake_core::seats_fx_hud::{
    can_dismiss_intermission, centerprint_is_instant, compute_split_viewports, death_camera_spec,
    execute_q2_layout_string, finale_visible_prefix, is_modern_hotkey_allowed, pickup_motion,
    projectile_dlight_radius, q1_finale_text, q1_sbar_expansion_icons, q1_v_calc_blend,
    q1_viewmodel_bob_offset, q2_hand_mode, q2_r_explode_clip, q2_viewmodel_gunangles,
    q3_ffa_scorebox, resolve_monster_anim_clips, should_show_par_time, step_q1_leaf_ambients,
    underwater_loop_sound, underwater_muffle_active, GameEditionFamily, ModernHotkey,
    ProjectileDlightKind, Q1SbarVariant, Q2HandMode, Q2InventoryEntry, Q2InventoryState,
    Q2LayoutOp, Q3TeamArenaHudCounters, SeatRuntimeState, Q1_INTERMISSION_LOCKOUT_SECS,
    Q2_WEAPON_ENTITY_FLAGS, Q3_CROSSHAIR_PATHS, Q3_FLAG_BLUE_PATHS, Q3_FLAG_NEUTRAL_PATH,
    Q3_FLAG_RED_PATHS, Q3_HOLDABLE_PATHS, Q3_MEDAL_PATHS, Q3_POWERUP_PATHS, Q3_TA_AMMO_ICON_PATHS,
    Q3_TA_RUNE_PATHS, Q3_TA_WEAPON_ICON_PATHS, Q3_WEAPON_SELECT_DURATION_SECS,
};

#[test]
fn canonical_expansion_supply_and_console_catalog_parity() {
    // Hipnotic / Rogue / Xatrix / Q2-Rogue / MG1 / MG2 / MG3 / Q64 / TA all resolve 1:1.
    for id in [
        "q1-hipnotic",
        "q1-rogue",
        "q1-mg1",
        "q1-mg3",
        "q2-xatrix",
        "q2-rogue",
        "q2-mg2",
        "q2-q64",
        "q3-missionpack",
        "q3-team-arena",
    ] {
        assert!(
            expansion_supply_for(id).is_some(),
            "missing expansionSupply entry for {id}"
        );
        assert!(
            expansion_source_supply_for(id).is_some(),
            "missing expansionSourceSupply entry for {id}"
        );
    }

    assert_eq!(
        normalize_canonical_supply_id("q1:weapon/hipnotic:prox"),
        "q1:weapon/hipnotic:proximity"
    );
    assert_eq!(
        normalize_canonical_supply_id("q1:ammo/lava_nails"),
        "rogue:ammo/lava-nails"
    );
    assert_eq!(
        normalize_canonical_supply_id("q1:ammo/multi_rockets"),
        "rogue:ammo/multi-rockets"
    );
    assert_eq!(
        normalize_canonical_supply_id("q3:ammo/nails"),
        "q3:ammo/nailgun"
    );
    assert_eq!(
        normalize_canonical_supply_id("q3:ammo/mines"),
        "q3:ammo/proxlauncher"
    );
    assert_eq!(
        normalize_canonical_supply_id("q3:ammo/belt"),
        "q3:ammo/chaingun"
    );
    // Exact canonical IDs from `quake-anthology-ts` `expansion-supply.ts` / `expansion-source-supply.ts`:
    let mg3 = expansion_supply_for("q1-mg3").expect("q1-mg3 supply");
    assert_eq!(
        mg3.weapons,
        &["q1:weapon/mg3:laser", "q1:weapon/mg3:mjolnir"]
    );
    let xatrix = expansion_supply_for("q2-xatrix").expect("q2-xatrix supply");
    assert_eq!(xatrix.weapons, &["q2:weapon_boomer", "q2:weapon_phalanx"]);
    assert_eq!(xatrix.ammo, &["q2:ammo_magslug", "q2:ammo_trap"]);
    let q2_rogue = expansion_supply_for("q2-rogue").expect("q2-rogue supply");
    assert_eq!(
        q2_rogue.weapons,
        &[
            "q2:weapon_chainfist",
            "q2:weapon_etf_rifle",
            "q2:weapon_proxlauncher",
            "q2:weapon_plasmabeam",
            "q2:weapon_disintegrator",
        ]
    );
    assert_eq!(
        q2_rogue.ammo,
        &[
            "q2:ammo_flechettes",
            "q2:ammo_prox",
            "q2:ammo_tesla",
            "q2:ammo_disruptor",
        ]
    );
    let ta = expansion_supply_for("q3-missionpack").expect("q3-missionpack supply");
    assert_eq!(
        ta.weapons,
        &[
            "q3:weapon/nailgun",
            "q3:weapon/proxlauncher",
            "q3:weapon/chaingun"
        ]
    );
    assert_eq!(
        normalize_canonical_supply_id("weapon_boomer"),
        "q2:weapon_boomer"
    );
    assert_eq!(
        normalize_canonical_supply_id("weapon_etf_rifle"),
        "q2:weapon_etf_rifle"
    );
    assert_eq!(
        normalize_canonical_supply_id("weapon_nailgun"),
        "q3:weapon/nailgun"
    );

    // All 24 CONSOLE_CATALOG entries exist and all cvars register cleanly.
    assert_eq!(CONSOLE_CATALOG.len(), 24);
    let q3_buf = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
    let mut cvars = CvarRegistry::new(CommandDialect::Q3, q3_buf.context());
    register_console_catalog_cvars(&mut cvars);
    for name in [
        "music_volume",
        "hud_style",
        "visual_preset",
        "balance_preset",
        "crosshair_style",
        "crosshair_color",
        "anisotropy",
        "msaa",
        "bloom",
        "smooth_anim",
        "dynamic_shadows",
        "spatial_hrtf",
        "efx_reverb",
        "profiler",
        "captions",
        "view_bob",
        "screen_shake",
    ] {
        assert!(cvars.get(name).is_some(), "catalog cvar {name} missing");
    }
}

#[test]
fn kbutton_dual_key_hold_and_console_bindings_and_builtins() {
    // 1. kbutton_t::down[2] dual-key hold: releasing one of two bound keys keeps action held!
    let mut forward = KButton::new();
    forward.key_down(b'w' as i32, 100);
    forward.key_down(128, 120); // UPARROW
    assert!(forward.is_down());
    assert_eq!(forward.down, [b'w' as i32, 128]);
    forward.key_up(b'w' as i32, 150);
    assert!(
        forward.is_down(),
        "releasing first key must keep action held while second key is down"
    );
    assert_eq!(forward.down, [0, 128]);
    forward.key_up(128, 200);
    assert!(!forward.is_down());
    assert_eq!(forward.down, [0, 0]);
    assert_eq!(forward.msec, 100);

    // 2. MOUSE1..MOUSE5 and MWHEELUP / MWHEELDOWN physical input mapping.
    for m in ["MOUSE1", "MOUSE2", "MOUSE3", "MOUSE4", "MOUSE5"] {
        assert!(
            matches!(
                named_physical_input(m, 0),
                Some(PhysicalInput::MouseButton { .. })
            ),
            "{m} must map to MouseButton"
        );
    }
    for wheel in ["MWHEELUP", "MWHEELDOWN"] {
        assert!(
            matches!(
                named_physical_input(wheel, 0),
                Some(PhysicalInput::Key { .. })
            ),
            "{wheel} must map to engine KeyCode"
        );
    }

    // 3. CommandBuffer + CvarRegistry + BindingStore: bind/unbind/unbindall/alias/toggle/exec/cvar_restart.
    let store = Rc::new(RefCell::new(BindingStore::new()));
    let mut cmds = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q1Netquake);
    let cvars = Rc::new(RefCell::new(CvarRegistry::new(
        CommandDialect::Q1Netquake,
        cmds.context(),
    )));
    register_console_catalog_cvars(&mut cvars.borrow_mut());
    cmds.install_builtins(Some(Rc::clone(&cvars)));
    let output = Rc::new(RefCell::new(Vec::<String>::new()));
    let out_cb = Rc::clone(&output);
    register_binding_commands(
        &mut cmds,
        Rc::new(|_| None),
        Rc::new(move |msg| out_cb.borrow_mut().push(msg.to_string())),
        Some(Rc::clone(&store)),
    );
    cmds.set_script_reader(Some(Rc::new(|name: &str| {
        if name == "autoexec.cfg" {
            Some("bind mouse1 +attack\nalias rj \"+jump; +attack\"\n".to_string())
        } else {
            None
        }
    })));
    cmds.execute_batch("exec autoexec.cfg; toggle bloom; bind mwheelup weapnext")
        .expect("batch execution");
    cmds.execute_pending().expect("drain exec pending buffer");
    assert_eq!(store.borrow().bindings().len(), 2);
    assert!(cmds.resolve_alias("rj").is_some());
    assert_eq!(cvars.borrow().get("bloom").unwrap().value, "1");

    cmds.execute_batch("unbind mouse1").expect("unbind");
    assert_eq!(store.borrow().bindings().len(), 1);
    cmds.execute_batch("unbindall").expect("unbindall");
    assert!(store.borrow().bindings().is_empty());

    // Q3 cvar_restart resets cvars to defaults.
    let mut q3_cmds = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
    let q3_cvars = Rc::new(RefCell::new(CvarRegistry::new(
        CommandDialect::Q3,
        q3_cmds.context(),
    )));
    register_console_catalog_cvars(&mut q3_cvars.borrow_mut());
    q3_cmds.install_builtins(Some(Rc::clone(&q3_cvars)));
    q3_cmds
        .execute_batch("set bloom 1; cvar_restart")
        .expect("q3 cvar_restart");
    assert_eq!(q3_cvars.borrow().get("bloom").unwrap().value, "0");
}

#[test]
fn split_screen_1_to_4_viewports_and_simultaneous_seat_isolation() {
    let vp1 = compute_split_viewports(1, 1280, 720, false);
    assert_eq!(vp1.len(), 1);
    assert_eq!(
        (vp1[0].x, vp1[0].y, vp1[0].width, vp1[0].height),
        (0, 0, 1280, 720)
    );

    let vp2h = compute_split_viewports(2, 1280, 720, false);
    assert_eq!(vp2h.len(), 2);
    assert_eq!(
        (vp2h[0].y, vp2h[0].height, vp2h[1].y, vp2h[1].height),
        (0, 360, 360, 360)
    );

    let vp2v = compute_split_viewports(2, 1280, 720, true);
    assert_eq!(
        (vp2v[0].x, vp2v[0].width, vp2v[1].x, vp2v[1].width),
        (0, 640, 640, 640)
    );

    let vp3 = compute_split_viewports(3, 1280, 720, false);
    assert_eq!(vp3.len(), 3);
    assert_eq!(
        (vp3[2].x, vp3[2].y, vp3[2].width, vp3[2].height),
        (0, 360, 640, 360)
    );

    let vp4 = compute_split_viewports(4, 1280, 720, false);
    assert_eq!(vp4.len(), 4);
    assert_eq!(
        (vp4[3].x, vp4[3].y, vp4[3].width, vp4[3].height),
        (640, 360, 640, 360)
    );

    // Simultaneous seats with independent families, death cameras, and viewmodels.
    let mut seat_q1 = SeatRuntimeState::new(0, GameEditionFamily::Q1, false, false);
    let mut seat_q2 = SeatRuntimeState::new(1, GameEditionFamily::Q2, false, false);
    let mut seat_q3 = SeatRuntimeState::new(2, GameEditionFamily::Q3, false, false);
    seat_q1.health = 0;
    seat_q2.health = 85;
    seat_q3.health = 0;

    // Wait for button press after respawn delay: dead seat stays dead without button press!
    assert!(!seat_q1.tick_death_state(0.5, false));
    assert!(seat_q1.dead && !seat_q1.show_viewmodel && (seat_q1.roll_deg - 80.0).abs() < 1e-4);
    assert!(!seat_q1.tick_death_state(0.6, false));
    assert!(seat_q1.respawn_ready);
    assert!(seat_q1.tick_death_state(0.1, true));

    // Alive Q2 seat stays unaffected.
    assert!(!seat_q2.tick_death_state(0.5, false));
    assert!(!seat_q2.dead && seat_q2.show_viewmodel);

    // Dead Q3 seat tilts 40° roll / -15° pitch.
    assert!(!seat_q3.tick_death_state(0.5, false));
    assert!((seat_q3.roll_deg - 40.0).abs() < 1e-4);
    assert!((seat_q3.pitch_deg + 15.0).abs() < 1e-4);
}

#[test]
fn classic_hotkey_isolation_blocks_q_f_g_n_unless_bound_or_rerelease() {
    for hk in [
        ModernHotkey::WeaponWheel,
        ModernHotkey::QuickActionF,
        ModernHotkey::QuickGrenade,
        ModernHotkey::CompassPoi,
    ] {
        // Blocked in Classic presets when not explicitly bound!
        assert!(!is_modern_hotkey_allowed(
            "q1-classic-id1",
            false,
            hk,
            false
        ));
        assert!(!is_modern_hotkey_allowed(
            "q2-classic-baseq2",
            false,
            hk,
            false
        ));
        assert!(!is_modern_hotkey_allowed("q3-baseq3", false, hk, false));

        // Allowed if explicitly bound by the user!
        assert!(is_modern_hotkey_allowed("q1-classic-id1", false, hk, true));
        // Allowed in Rerelease / Modern profiles!
        assert!(is_modern_hotkey_allowed(
            "q1-rerelease-id1",
            true,
            hk,
            false
        ));
        assert!(is_modern_hotkey_allowed(
            "q2-rerelease-baseq2",
            true,
            hk,
            false
        ));
    }
}

#[test]
fn q1_hipnotic_rogue_sbar_finale_intermission_and_centerprint() {
    let hip = q1_sbar_expansion_icons(Q1SbarVariant::Hipnotic);
    assert!(hip.iter().any(|i| i.pic_name == "inv_prox" && i.x == 96));
    assert!(hip.iter().any(|i| i.pic_name == "inv_laser" && i.x == 176));
    assert!(hip
        .iter()
        .any(|i| i.pic_name == "inv_mjolnir" && i.x == 200));
    assert!(hip.iter().any(|i| i.pic_name == "sb_wsuit" && i.x == 288));
    assert!(hip.iter().any(|i| i.pic_name == "sb_eshld" && i.x == 304));

    let rog = q1_sbar_expansion_icons(Q1SbarVariant::Rogue);
    assert!(rog.iter().any(|i| i.pic_name == "r_lava" && i.x == 48));
    assert!(rog.iter().any(|i| i.pic_name == "r_plasma" && i.x == 144));
    assert!(rog.iter().any(|i| i.pic_name == "r_shield1" && i.x == 288));
    assert!(rog.iter().any(|i| i.pic_name == "r_agrav1" && i.x == 304));

    // Exact verbatim episode finale texts from `../qsrc` & 10 chars/sec SCR_DrawFinale progression
    for stem in [
        "e1m7", "e2m6", "e3m6", "e4m7", "end", "hip1m4", "hip2m5", "hipend", "r1m7", "r2m8",
    ] {
        let txt = q1_finale_text(stem, 0).expect("finale text present");
        assert!(txt.len() > 50);
        assert_eq!(finale_visible_prefix(txt, 1.0).chars().count(), 10);
    }
    assert!(q1_finale_text("e4m7", 0x0F)
        .unwrap()
        .starts_with("Now, you have all four Runes."));
    assert!(q1_finale_text("hip1m4", 0)
        .unwrap()
        .contains("gigantic teleporter to overload"));
    assert!(q1_finale_text("hip2m5", 0)
        .unwrap()
        .contains("Mortum's\nKeep."));
    assert!(q1_finale_text("hipend", 0)
        .unwrap()
        .starts_with("After the last echoes of Armagon's"));
    assert!(q1_finale_text("r1m7", 0)
        .unwrap()
        .starts_with("Victory! The Overlord's mangled"));
    assert!(q1_finale_text("r2m8", 0)
        .unwrap()
        .contains("The Dissolution of Eternity."));

    // 2.0s intermission lockout
    assert!((Q1_INTERMISSION_LOCKOUT_SECS - 2.0).abs() < 1e-6);
    assert!(!can_dismiss_intermission(1.99));
    assert!(can_dismiss_intermission(2.0));

    // Hide fake par_secs in Classic Q1; allow real par_secs in Rerelease / Q2
    assert!(!should_show_par_time(
        GameEditionFamily::Q1,
        false,
        Some(60.0)
    ));
    assert!(!should_show_par_time(
        GameEditionFamily::Q1,
        true,
        Some(0.0)
    ));
    assert!(should_show_par_time(
        GameEditionFamily::Q1,
        true,
        Some(90.0)
    ));
    assert!(should_show_par_time(
        GameEditionFamily::Q2,
        false,
        Some(120.0)
    ));

    // Instant Classic SCR_CenterPrint (no typewriter bleed in Classic)
    assert!(centerprint_is_instant(false));
    assert!(!centerprint_is_instant(true));
}

#[test]
fn q2_layout_string_interpreter_and_inventory() {
    let mut stats = [0i16; 32];
    stats[1] = 20; // STAT_HEALTH (<= 25 -> red color=1)
    stats[2] = 1; // STAT_AMMO_ICON
    stats[3] = 4; // STAT_AMMO (<= 5 -> red color=1)
    stats[4] = 2; // STAT_ARMOR_ICON
    stats[5] = 75; // STAT_ARMOR
    stats[10] = 0; // conditional false
    stats[11] = 1; // conditional true
    stats[12] = 32; // stat_string index

    let mut cs = HashMap::new();
    cs.insert(544 + 1, "a_shells".to_string());
    cs.insert(32, "BASE COMMAND".to_string());
    let clients = vec!["Bitterman".to_string(), "Makron".to_string()];

    let layout = "xv 0 yb -24 hnum xv 50 picn i_health \
                  if 10 string \"HIDDEN\" endif \
                  if 11 xv 100 anum xv 150 pic 2 xv 200 rnum endif \
                  xl 8 yt 8 stat_string 12 \
                  xv 0 yv 40 cstring \"VICTORY\" \
                  client 0 60 0 15 24 5 \
                  ctf 0 100 1 12 40";
    let ops = execute_q2_layout_string(layout, 640, 480, &stats, &cs, &clients);

    assert!(ops.contains(&Q2LayoutOp::Num {
        x: 160,
        y: 456,
        width: 3,
        value: 20,
        color: 1,
    }));
    assert!(ops.contains(&Q2LayoutOp::Pic {
        x: 210,
        y: 456,
        name: "i_health".to_string(),
    }));
    assert!(!ops
        .iter()
        .any(|op| matches!(op, Q2LayoutOp::Text { text, .. } if text == "HIDDEN")));
    assert!(ops.contains(&Q2LayoutOp::Pic {
        x: 310,
        y: 456,
        name: "a_shells".to_string(),
    }));
    assert!(ops.contains(&Q2LayoutOp::Text {
        x: 8,
        y: 8,
        text: "BASE COMMAND".to_string(),
        alt_color: false,
        centered: false,
    }));
    assert!(ops.iter().any(|op| matches!(
        op,
        Q2LayoutOp::ClientBlock { name, score: 15, ping: 24, time: 5, .. } if name == "Bitterman"
    )));
    assert!(ops.iter().any(|op| matches!(
        op,
        Q2LayoutOp::CtfBlock { name, score: 12, ping: 40, .. } if name == "Makron"
    )));

    // cl_inv.c toggleable item inventory (17 rows Classic, 19 rows Rerelease)
    let mut inv = Q2InventoryState::new(false);
    assert_eq!(inv.visible_rows, 17);
    assert_eq!(Q2InventoryState::new(true).visible_rows, 19);
    inv.items = vec![
        Q2InventoryEntry {
            name: "Quad Damage".to_string(),
            count: 1,
            usable: true,
            droppable: true,
        },
        Q2InventoryEntry {
            name: "Power Shield".to_string(),
            count: 2,
            usable: true,
            droppable: true,
        },
    ];
    inv.toggle_inven();
    assert!(inv.open);
    inv.inv_next();
    assert_eq!(inv.selected, 1);
    assert_eq!(inv.inv_use().as_deref(), Some("Power Shield"));
    assert_eq!(inv.items[1].count, 1);
    assert_eq!(inv.inv_drop().as_deref(), Some("Power Shield"));
    assert_eq!(inv.items[1].count, 0);
    inv.inv_prev();
    assert_eq!(inv.selected, 0);
}

#[test]
fn q3_ta_hud_icon_paths_scorebox_and_counters() {
    assert_eq!(Q3_MEDAL_PATHS.len(), 6);
    assert_eq!(Q3_POWERUP_PATHS.len(), 6);
    assert_eq!(Q3_CROSSHAIR_PATHS.len(), 10);
    assert_eq!(Q3_FLAG_RED_PATHS.len(), 3);
    assert_eq!(Q3_FLAG_BLUE_PATHS.len(), 3);
    assert_eq!(Q3_FLAG_NEUTRAL_PATH, "icons/iconf_neutral1.tga");
    assert_eq!(Q3_HOLDABLE_PATHS.len(), 5);
    assert_eq!(Q3_TA_RUNE_PATHS.len(), 4);
    assert_eq!(Q3_TA_WEAPON_ICON_PATHS[0], "icons/iconw_nailgun.tga");
    assert_eq!(Q3_TA_WEAPON_ICON_PATHS[1], "icons/iconw_proxlauncher.tga");
    assert_eq!(Q3_TA_WEAPON_ICON_PATHS[2], "icons/iconw_chaingun.tga");
    assert_eq!(Q3_TA_AMMO_ICON_PATHS[0], "icons/icona_nailgun.tga");
    assert!((Q3_WEAPON_SELECT_DURATION_SECS - 1.4).abs() < 1e-6);

    let sb_first = q3_ffa_scorebox(15, 15, 9, 20);
    assert!(sb_first.player_is_first && sb_first.show_frag_limit);
    assert_eq!((sb_first.primary_score, sb_first.secondary_score), (15, 9));

    let sb_nolimit = q3_ffa_scorebox(4, 10, 8, 0);
    assert!(!sb_nolimit.player_is_first && !sb_nolimit.show_frag_limit);
    assert_eq!(
        (sb_nolimit.primary_score, sb_nolimit.secondary_score),
        (10, 4)
    );

    let ta = Q3TeamArenaHudCounters {
        red_obelisk_health: 2500,
        blue_obelisk_health: 1800,
        red_skulls: 3,
        blue_skulls: 2,
        carried_skulls: 4,
        active_ta_rune: Some(1),
        active_holdable: Some(2),
    };
    assert_eq!(ta.red_obelisk_health, 2500);
    assert_eq!(ta.carried_skulls, 4);
}

#[test]
fn death_cameras_viewmodels_pickups_dlights_explosions_and_audio() {
    // Death camera specs across Q1, QW, Q2, Q3
    let q1d = death_camera_spec(GameEditionFamily::Q1, false);
    assert_eq!(
        (q1d.view_height, q1d.roll_deg, q1d.pitch_deg),
        (-8.0, 80.0, 0.0)
    );
    assert!(q1d.hide_viewmodel && q1d.wait_for_button);

    let qwd = death_camera_spec(GameEditionFamily::Q1, true);
    assert_eq!(
        (qwd.view_height, qwd.roll_deg, qwd.pitch_deg),
        (-8.0, 80.0, 0.0)
    );

    let q2d = death_camera_spec(GameEditionFamily::Q2, false);
    assert_eq!(
        (q2d.view_height, q2d.roll_deg, q2d.pitch_deg),
        (-2.0, 40.0, -15.0)
    );

    let q3d = death_camera_spec(GameEditionFamily::Q3, false);
    assert_eq!(
        (q3d.view_height, q3d.roll_deg, q3d.pitch_deg),
        (-16.0, 40.0, -15.0)
    );

    // Viewmodel bob & Q2 RF_MINLIGHT / hand modes & single-pass Q1 V_CalcBlend
    assert_eq!(q1_viewmodel_bob_offset(5.0, 100), (2.0, 2.0));
    let ga = q2_viewmodel_gunangles(300.0, 1.0, 1);
    assert!(ga[0] > 0.0 && ga[1] < 0.0 && ga[2] < 0.0);
    assert_eq!(Q2_WEAPON_ENTITY_FLAGS, 21);
    assert_eq!(q2_hand_mode(0), Q2HandMode::Right);
    assert_eq!(q2_hand_mode(1), Q2HandMode::LeftMirror);
    assert_eq!(q2_hand_mode(2), Q2HandMode::CenterHidden);

    let blend = q1_v_calc_blend(true, true, true, true, [0.0; 4], 0.0);
    // Single-pass `else if` priority: Quad wins (pure blue tint, not stacked green/grey/yellow)
    assert!(blend[2] > 0.99 && blend[0] < 0.01 && blend[1] < 0.01);

    // Pickup bob: 0.0 in Q1/Q2 (100 deg/s yaw only when EF_ROTATE), nonzero bob + 175.78 deg/s in Q3
    let q1_box = pickup_motion(GameEditionFamily::Q1, false, 1.5, 0);
    assert_eq!((q1_box.z_lift, q1_box.yaw_deg), (0.0, 0.0));
    let q1_rot = pickup_motion(GameEditionFamily::Q1, true, 1.5, 0);
    assert_eq!(q1_rot.z_lift, 0.0);
    assert!((q1_rot.yaw_deg - 150.0).abs() < 1e-4);
    let q2_rot = pickup_motion(GameEditionFamily::Q2, true, 1.5, 0);
    assert_eq!(q2_rot.z_lift, 0.0);
    let q3_pick = pickup_motion(GameEditionFamily::Q3, true, 0.5, 0);
    assert!(q3_pick.z_lift > 0.0);

    // Dlights: 0.0 on grenades, Q1 spikes/nails, Q3 plasma/BFG; 200.0 on Q2 blaster & rockets
    assert_eq!(
        projectile_dlight_radius(GameEditionFamily::Q1, ProjectileDlightKind::Grenade),
        0.0
    );
    assert_eq!(
        projectile_dlight_radius(GameEditionFamily::Q2, ProjectileDlightKind::Grenade),
        0.0
    );
    assert_eq!(
        projectile_dlight_radius(GameEditionFamily::Q1, ProjectileDlightKind::SpikeOrNail),
        0.0
    );
    assert_eq!(
        projectile_dlight_radius(GameEditionFamily::Q3, ProjectileDlightKind::Q3Plasma),
        0.0
    );
    assert_eq!(
        projectile_dlight_radius(GameEditionFamily::Q2, ProjectileDlightKind::Q2Blaster),
        200.0
    );
    assert_eq!(
        projectile_dlight_radius(GameEditionFamily::Q1, ProjectileDlightKind::Rocket),
        200.0
    );

    // 3-clip Q2 r_explode/tris.md2 (0..=14, 15..=29, 30..=48) + sound + 350u orange dlight
    let r_a = q2_r_explode_clip(false, false, false);
    assert_eq!(
        (r_a.start_frame, r_a.end_frame, r_a.sound_path),
        (0, 14, "weapons/rocklx1a.wav")
    );
    assert_eq!(r_a.dlight_radius, 350.0);
    let r_b = q2_r_explode_clip(false, false, true);
    assert_eq!((r_b.start_frame, r_b.end_frame), (15, 29));
    let g_air = q2_r_explode_clip(true, true, false);
    assert_eq!(
        (g_air.start_frame, g_air.end_frame, g_air.sound_path),
        (30, 48, "weapons/grenlx1a.wav")
    );

    // Eye-only underwater muffle & Q1 leaf ambient fade
    assert!(!underwater_muffle_active(1, false));
    assert!(!underwater_muffle_active(2, false));
    assert!(underwater_muffle_active(3, false));
    assert!(underwater_muffle_active(0, true));
    assert_eq!(
        underwater_loop_sound(GameEditionFamily::Q1),
        "ambience/water1.wav"
    );
    assert_eq!(
        underwater_loop_sound(GameEditionFamily::Q2),
        "player/watr_un.wav"
    );
    assert_eq!(
        underwater_loop_sound(GameEditionFamily::Q3),
        "sound/player/underwater.wav"
    );

    let mut amb = [0.0f32; 4];
    step_q1_leaf_ambients(&mut amb, [255, 0, 128, 0], 1.0);
    assert!((amb[0] - 0.3).abs() < 1e-4);
    assert_eq!(amb[1], 0.0);
    assert!(amb[2] > 0.14);
}

#[test]
fn mdl_and_md2_monster_animation_clip_ranges() {
    // 1. knight.mdl duplicate `attackb1` stays in one contiguous attackb clip, distinct from runattack!
    let knight_frames: Vec<String> = vec![
        "stand1",
        "stand2",
        "walk1",
        "walk2",
        "runb1",
        "runb2",
        "runattack1",
        "runattack2",
        "runattack3",
        "attackb1",
        "attackb1",
        "attackb2",
        "attackb3",
        "death1",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let k = resolve_monster_anim_clips("progs/knight.mdl", &knight_frames);
    assert_eq!((k.attack.start, k.attack.end_inclusive()), (9, 12));
    assert_eq!(
        (k.attack_melee.start, k.attack_melee.end_inclusive()),
        (6, 8)
    );

    // 2. 1-frame Stand on tarbaby / shalrath / wrath
    let tb_frames: Vec<String> = ["walk1", "walk2", "walk3", "jump1", "exp"]
        .into_iter()
        .map(String::from)
        .collect();
    let tb = resolve_monster_anim_clips("progs/tarbaby.mdl", &tb_frames);
    assert_eq!(tb.stand.count, 1);

    // 3. Q2 infantry (`stand50..71`), soldier (`walk205..224`, `run03..08`, `attak401..406`),
    //    insane (`stand60..65`), stalker (`attack01..08` melee vs `run01..04` ranged),
    //    chick (`attak201..216` vs `attak101..132`), gekk (`clawatk3_01..09` vs `spit_01..07`).
    let mut inf_frames = Vec::new();
    for i in 1..=71 {
        inf_frames.push(format!("stand{i:02}"));
    }
    for i in 1..=15 {
        inf_frames.push(format!("attak1{i:02}"));
    }
    for i in 1..=8 {
        inf_frames.push(format!("attak2{i:02}"));
    }
    let inf = resolve_monster_anim_clips("models/monsters/infantry/tris.md2", &inf_frames);
    assert_eq!((inf.stand.start, inf.stand.end_inclusive()), (49, 70));
    assert_eq!(inf.attack.count, 15);
    assert_eq!(inf.attack_melee.count, 8);

    let stalker_frames: Vec<String> = (1..=4)
        .map(|i| format!("run{i:02}"))
        .chain((1..=8).map(|i| format!("attack{i:02}")))
        .collect();
    let st = resolve_monster_anim_clips("models/monsters/stalker/tris.md2", &stalker_frames);
    assert_eq!((st.attack.start, st.attack.end_inclusive()), (0, 3));
    assert_eq!(
        (st.attack_melee.start, st.attack_melee.end_inclusive()),
        (4, 11)
    );

    let gekk_frames: Vec<String> = (1..=7)
        .map(|i| format!("spit_{i:02}"))
        .chain((1..=9).map(|i| format!("clawatk3_{i:02}")))
        .collect();
    let gk = resolve_monster_anim_clips("models/monsters/gekk/tris.md2", &gekk_frames);
    assert_eq!((gk.attack.start, gk.attack.end_inclusive()), (0, 6));
    assert_eq!(
        (gk.attack_melee.start, gk.attack_melee.end_inclusive()),
        (7, 15)
    );
}
