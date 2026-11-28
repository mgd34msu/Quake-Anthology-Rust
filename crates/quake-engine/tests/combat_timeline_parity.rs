// SPDX-License-Identifier: GPL-2.0-or-later
//! Comprehensive 1:1 `../qsrc` parity & simultaneous cross-era combat/timeline tests.
//!
//! Verifies:
//! 1. Pure data-driven execution (zero game-family silos) across Q1, Hipnotic,
//!    Rogue, MG3, Q2 Classic/Rerelease, Xatrix, Q2-Rogue, CTF/LMCTF, Q3, and
//!    Team Arena.
//! 2. Simultaneous same-category & cross-category execution: ONE actor carrying
//!    weapons, stacked armors, buffs, and fighting alongside projectiles from
//!    all three eras in the exact same world and tick.

use quake_engine::combat::{
    evaluate_damage, evaluate_splash, CombatActor, DamageContext, KnockbackRule, SplashEvalParams,
    SurpriseBonusState, ViewKickRule,
};
use quake_engine::contracts::{
    vec3, ContentMask, DamageFlags, DamageSpec, EntityId, SplashSpec, SurfaceFlags,
};
use quake_engine::inventory::{
    ammo_pools, armor_tags, extra_damage_flags, ActiveArmorLayer, AmmoCapModifier,
    AmmoWarningLevel, HoldableKind, InventoryState, PersistentBuff, TimedBuffKind, TimedBuffState,
    WeaponId,
};
use quake_engine::projectiles::{ProjectileBehavior, ProjectileWorld};
use quake_engine::spatial::{DynamicEntity, PlanarBrush, UnifiedWorld};
use quake_engine::timeline::{TimelineEvent, TimelineInput, TimelinePhase, TimelineRunner};
use quake_engine::weapons::{
    check_ammo_and_autoswitch, fire_weapon, full_arsenal_catalog, hipnotic_laser_cannon,
    hipnotic_mjolnir, hipnotic_proximity_gun, q1_axe, q1_grenade_launcher, q1_lightning_gun,
    q1_nailgun, q1_rocket_launcher, q1_shotgun, q1_super_lava_nailgun, q1_super_shotgun, q2_bfg10k,
    q2_chaingun, q2_grapple, q2_hand_grenade, q2_machinegun, q2_rogue_chainfist,
    q2_rogue_disruptor, q2_rogue_etf_rifle, q2_rogue_plasma_beam, q2_rogue_prox_launcher,
    q2_rogue_tesla, q2_super_shotgun, q2_xatrix_ion_ripper, q2_xatrix_phalanx, q2_xatrix_trap,
    q3_gauntlet, q3_machinegun, q3_railgun, q3_rocket_launcher, q3_shotgun, q3_ta_chaingun,
    q3_ta_nailgun, q3_ta_prox_launcher, FireInput, ShooterWeaponState,
};

fn add_actor_to_world(world: &mut UnifiedWorld, actor: &CombatActor) {
    world.upsert_entity(DynamicEntity {
        id: actor.id,
        origin: actor.origin,
        mins: actor.mins,
        maxs: actor.maxs,
        contents: ContentMask::MONSTER,
        surface_flags: SurfaceFlags::NONE,
        owner: None,
        is_bsp: false,
        solid: true,
        aim_eligible: true,
        area: None,
    });
}

fn add_floor(world: &mut UnifiedWorld, z_top: f32) {
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-2048.0, -2048.0, z_top - 64.0),
        vec3(2048.0, 2048.0, z_top),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
}

// ---------------------------------------------------------------------------
// 1. Timeline Parity (Q1 Discrete / Hold-Loop, Q2 10Hz vs 20Hz & Cook, Q3 ms)
// ---------------------------------------------------------------------------

#[test]
fn q1_axe_frame3_windup_plus_origin_and_world_sound() {
    let axe = q1_axe();
    let mut runner = TimelineRunner::new_ready(&axe.timeline);
    let held = TimelineInput {
        attack_held: true,
        attack_latched: true,
        has_ammo: true,
        ..Default::default()
    };

    // t = 0.0 -> frame 1 (no hit yet!)
    let ev0 = runner.step(&axe.timeline, &held, 0.05);
    assert!(ev0
        .iter()
        .any(|e| matches!(e, TimelineEvent::FrameEntered(1))));
    assert!(!ev0.iter().any(|e| matches!(e, TimelineEvent::Fire { .. })));

    // t = 0.10 -> frame 2 (still no hit)
    let ev1 = runner.step(&axe.timeline, &held, 0.05);
    assert!(ev1
        .iter()
        .any(|e| matches!(e, TimelineEvent::FrameEntered(2))));
    assert!(!ev1.iter().any(|e| matches!(e, TimelineEvent::Fire { .. })));

    // t = 0.20 -> frame 3 fires (`+0.2s` windup)!
    let ev2 = runner.step(&axe.timeline, &held, 0.10);
    assert!(ev2
        .iter()
        .any(|e| matches!(e, TimelineEvent::Fire { frame: 3, .. })));

    // Verify Axe trace origin is `+16z` and plays `"player/axhit2.wav"` on world brush hit
    // while playing NO weapon hit sound on monster flesh hit.
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(50.0, -32.0, -32.0),
        vec3(66.0, 32.0, 64.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let mut inv = InventoryState::new();
    let mut st = ShooterWeaponState::new(1);
    let input = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.2,
        gunframe: 3,
        throw_override: None,
        is_hand_grenade: false,
    };
    let mut targets = Vec::new();
    let wall_out = fire_weapon(&world, &axe, &mut inv, &mut st, &input, &mut targets);
    assert_eq!(wall_out.muzzle_origin.z, 16.0);
    assert!(wall_out.melee_hit_world);
    assert!(wall_out.sounds.contains(&"player/axhit2.wav"));

    // Monster hit at 40u: 20 dmg, NO `"weapons/axhit1.wav"` or `"player/axhit2.wav"`.
    let mut world2 = UnifiedWorld::new();
    let mut grunt = CombatActor::new_monster(EntityId(2), vec3(40.0, 0.0, 0.0), 30.0, 200.0);
    add_actor_to_world(&mut world2, &grunt);
    let mut targets2 = vec![grunt.clone()];
    let flesh_out = fire_weapon(&world2, &axe, &mut inv, &mut st, &input, &mut targets2);
    assert!(flesh_out.melee_hit_target);
    assert!(flesh_out.sounds.is_empty());
    grunt.health = targets2[0].health;
    assert_eq!(grunt.health, 10.0);
}

#[test]
fn q1_nailgun_10hz_hold_loop_release_lock_and_parallel_lateral_offset() {
    let ng = q1_nailgun();
    let mut runner = TimelineRunner::new_ready(&ng.timeline);
    let held = TimelineInput {
        attack_held: true,
        attack_latched: true,
        has_ammo: true,
        ..Default::default()
    };

    // Fires immediately on frame 1, then every 0.1s alternating frames 1 and 2.
    let e0 = runner.step(&ng.timeline, &held, 0.01);
    assert!(e0
        .iter()
        .any(|e| matches!(e, TimelineEvent::Fire { frame: 1, .. })));
    let e1 = runner.step(&ng.timeline, &held, 0.10);
    assert!(e1
        .iter()
        .any(|e| matches!(e, TimelineEvent::Fire { frame: 2, .. })));

    // Release attack: 0.2s release lock prevents instant refire.
    let released = TimelineInput {
        attack_held: false,
        attack_latched: false,
        has_ammo: true,
        ..Default::default()
    };
    runner.step(&ng.timeline, &released, 0.10);
    assert_eq!(runner.phase, TimelinePhase::Ready);
    assert!(runner.cooldown_secs > 0.15);

    // Fire twice and verify alternating `±4.0` right offset, `+16z`, `-2` punch, and parallel `1000` velocity.
    let world = UnifiedWorld::new();
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::NAILS, 50);
    let mut st = ShooterWeaponState::new(7);
    let mut targets = Vec::new();
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 1,
        throw_override: None,
        is_hand_grenade: false,
    };
    let s1 = fire_weapon(&world, &ng, &mut inv, &mut st, &fi, &mut targets);
    let s2 = fire_weapon(&world, &ng, &mut inv, &mut st, &fi, &mut targets);
    assert_eq!(s1.view_kick_pitch, -2.0);
    assert_eq!(s1.muzzle_origin.z, 16.0);
    assert!((s1.muzzle_origin.y + s2.muzzle_origin.y).abs() < 1e-4);
    assert!((s1.muzzle_origin.y.abs() - 4.0).abs() < 1e-4);
    // Parallel velocity along +X (no converge_dir ray bending!).
    assert!((s1.spawned_projectiles[0].velocity.x - 1000.0).abs() < 1e-3);
    assert!(s1.spawned_projectiles[0].velocity.y.abs() < 1e-4);
}

#[test]
fn q2_classic_10hz_vs_rerelease_20hz_quick_switch_and_pause_frames() {
    let b_classic = q2_bfg10k(false, false);
    let b_rr = q2_bfg10k(false, true);

    // Classic 10Hz activation (frames 0..8 -> 9 ticks = 0.9s) vs Rerelease 20Hz quick-switch (0.45s).
    let mut r_classic = TimelineRunner::new(&b_classic.timeline);
    let mut r_rr = TimelineRunner::new(&b_rr.timeline);
    let idle = TimelineInput::default();

    let ev_rr = r_rr.step(&b_rr.timeline, &idle, 0.50);
    assert!(ev_rr.iter().any(|e| matches!(e, TimelineEvent::Activated)));
    assert_eq!(r_rr.phase, TimelinePhase::Ready);

    let ev_cl = r_classic.step(&b_classic.timeline, &idle, 0.50);
    assert!(!ev_cl.iter().any(|e| matches!(e, TimelineEvent::Activated)));
    assert_eq!(r_classic.phase, TimelinePhase::Activating);

    let ev_cl2 = r_classic.step(&b_classic.timeline, &idle, 0.50);
    assert!(ev_cl2.iter().any(|e| matches!(e, TimelineEvent::Activated)));

    // Fire BFG: frame 9 emits Charge, frame 17 emits Fire.
    let fire_in = TimelineInput {
        attack_held: true,
        attack_latched: true,
        has_ammo: true,
        ..Default::default()
    };
    let ev_fire = r_classic.step(&b_classic.timeline, &fire_in, 1.0);
    assert!(ev_fire
        .iter()
        .any(|e| matches!(e, TimelineEvent::Charge { frame: 9 })));
    assert!(ev_fire
        .iter()
        .any(|e| matches!(e, TimelineEvent::Fire { frame: 17, .. })));
}

#[test]
fn q2_hand_grenade_and_xatrix_trap_3_2s_cook_in_hand_explosion_and_throw_speed() {
    let hg = q2_hand_grenade(false);
    let trap = q2_xatrix_trap(false, false);

    // 1. Overcook hand grenade past 3.2s -> ExplodedInHand!
    let mut r1 = TimelineRunner::new_ready(&hg.timeline);
    let hold = TimelineInput {
        attack_held: true,
        attack_latched: true,
        has_ammo: true,
        ..Default::default()
    };
    // Frames 1..11 = 1.1s, then 3.2s cook on frame 11 -> total 4.4s.
    let evs = r1.step(&hg.timeline, &hold, 4.5);
    assert!(evs
        .iter()
        .any(|e| matches!(e, TimelineEvent::CookStarted { frame: 11 })));
    assert!(evs
        .iter()
        .any(|e| matches!(e, TimelineEvent::ExplodedInHand)));

    // 2. Cook Xatrix Trap for 1.5s then release -> linear speed between 400 and 800, remaining fuse ~1.7s.
    let mut r2 = TimelineRunner::new_ready(&trap.timeline);
    r2.step(&trap.timeline, &hold, 2.6); // 1.1s to frame 11 + ~1.5s cook
    let release = TimelineInput {
        attack_held: false,
        attack_latched: false,
        has_ammo: true,
        ..Default::default()
    };
    let ev_throw = r2.step(&trap.timeline, &release, 0.3);
    let thrown = ev_throw.iter().find_map(|e| match *e {
        TimelineEvent::Thrown {
            remaining_fuse_secs,
            throw_speed,
            forced_by_switch,
        } => Some((remaining_fuse_secs, throw_speed, forced_by_switch)),
        _ => None,
    });
    let (fuse, speed, forced) = thrown.expect("trap should throw upon release");
    assert!(!forced);
    assert!(fuse > 1.0 && fuse < 2.2, "unexpected fuse {fuse}");
    assert!(speed > 550.0 && speed < 700.0, "unexpected speed {speed}");

    // 3. Weapon switch mid-cook forces throw (`ChangeWeapon` parity).
    let mut r3 = TimelineRunner::new_ready(&hg.timeline);
    r3.step(&hg.timeline, &hold, 2.0);
    let ev_sw = r3.force_weapon_switch(&hg.timeline);
    assert!(ev_sw.iter().any(|e| matches!(
        e,
        TimelineEvent::Thrown {
            forced_by_switch: true,
            ..
        }
    )));
}

#[test]
fn q3_continuous_weapon_time_haste_scout_and_gauntlet_0ms_contact_beam() {
    let gaunt = q3_gauntlet();
    let mut r = TimelineRunner::new_ready(&gaunt.timeline);

    // Holding attack with NO contact hit -> 0ms cooldown and NO Fire event!
    let miss_in = TimelineInput {
        attack_held: true,
        has_ammo: true,
        contact_hit: false,
        ..Default::default()
    };
    let ev_miss = r.step(&gaunt.timeline, &miss_in, 0.05);
    assert!(ev_miss.is_empty());
    assert_eq!(r.weapon_time_ms(), 0);

    // Contact hit -> fires immediately and commits 400ms cooldown!
    let hit_in = TimelineInput {
        attack_held: true,
        has_ammo: true,
        contact_hit: true,
        ..Default::default()
    };
    let ev_hit = r.step(&gaunt.timeline, &hit_in, 0.01);
    assert!(ev_hit
        .iter()
        .any(|e| matches!(e, TimelineEvent::Fire { .. })));
    assert_eq!(r.weapon_time_ms(), 400);

    // Verify Gauntlet 46u reach (+14 muzzle + 32 trace) & 50 dmg & 0.0 recoil!
    let mut world = UnifiedWorld::new();
    let victim = CombatActor::new_player(EntityId(2), vec3(55.0, 0.0, 0.0)); // center x=55, mins.x=-16 -> face at x=39 (within 46u!)
    add_actor_to_world(&mut world, &victim);
    let mut targets = vec![victim];
    let mut inv = InventoryState::new();
    let mut st = ShooterWeaponState::new(3);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 0,
        throw_override: None,
        is_hand_grenade: false,
    };
    let fout = fire_weapon(&world, &gaunt, &mut inv, &mut st, &fi, &mut targets);
    assert!(fout.melee_hit_target);
    assert_eq!(fout.view_kick_pitch, 0.0);
    assert_eq!(targets[0].health, 50.0);

    // Verify Q3 Scout (`/1.5`), Haste (`/1.3`), and Q2 QuadFire (`2.0`) rate scaling.
    let rg = q3_railgun();
    let mut inv_buffs = InventoryState::new();
    inv_buffs
        .buffs
        .grant_timed_default(TimedBuffKind::Haste, 30.0);
    assert!((inv_buffs.buffs.fire_rate_multiplier() - 1.3).abs() < 1e-4);
    // Adding Scout overrides Haste (non-stacking Q3 hierarchy -> 1.5, NOT 1.95!).
    inv_buffs.buffs.grant_persistent(PersistentBuff::Scout);
    assert!((inv_buffs.buffs.fire_rate_multiplier() - 1.5).abs() < 1e-4);
    let mut r_rg = TimelineRunner::new_ready(&rg.timeline);
    let ev = r_rg.step(
        &rg.timeline,
        &TimelineInput {
            attack_held: true,
            has_ammo: true,
            rate_scale: inv_buffs.buffs.fire_rate_multiplier(),
            ..Default::default()
        },
        0.01,
    );
    assert!(ev.iter().any(|e| matches!(e, TimelineEvent::Fire { .. })));
    assert_eq!(r_rg.weapon_time_ms(), 1000); // 1500 / 1.5 = 1000ms!
}

// ---------------------------------------------------------------------------
// 2. Combat, Quad Order, Pentagram, ArmorStack 3D Cone, Surprise & Dual-LOS BFG
// ---------------------------------------------------------------------------

#[test]
fn post_falloff_q1_quad_vs_pre_falloff_q2_q3_splash_and_shambler_resistance() {
    let world = UnifiedWorld::new();
    let explosion = vec3(0.0, 0.0, 0.0);
    let splash_q1 = SplashSpec {
        radius: 160.0,
        max_damage: 120.0,
        falloff_per_unit: 0.5,
        damage_scale: 1.0,
        self_scale: 0.5,
        require_dual_los: false,
        knockback_scale: 1.0,
    };

    // Victim AABB center is at x = 100 (since mins.z = -24, maxs.z = 32 -> center z = +4; set origin.z = -4 so center = (100,0,0)).
    let mut victim_q1 = CombatActor::new_player(EntityId(2), vec3(100.0, 0.0, -4.0));
    victim_q1.health = 500.0;
    let mut shambler = CombatActor::new_monster(EntityId(3), vec3(100.0, 0.0, -4.0), 600.0, 400.0);
    shambler.explosion_damage_scale = 0.5;

    let mut targets_q1 = vec![victim_q1, shambler];
    let params_q1 = SplashEvalParams::q1_explosion(EntityId(1), EntityId(99), 4.0);
    let hits_q1 = evaluate_splash(
        &world,
        explosion,
        explosion,
        &splash_q1,
        &params_q1,
        &mut targets_q1,
    );
    // Q1 PostFalloff Quad: `4 * (120 - 0.5 * 100) = 4 * 70 = 280` (NOT 480 - 50 = 430!).
    assert!((hits_q1[0].outcome.health_taken - 280.0).abs() < 1e-3);
    // Shambler takes 0.5x explosion resistance -> `140`!
    assert!((hits_q1[1].outcome.health_taken - 140.0).abs() < 1e-3);

    // Q2 PreFalloff Quad: `(120 * 4) - 0.5 * 100 = 480 - 50 = 430`!
    let mut victim_q2 = CombatActor::new_player(EntityId(4), vec3(100.0, 0.0, -4.0));
    victim_q2.health = 500.0;
    let mut targets_q2 = vec![victim_q2];
    let params_q2 = SplashEvalParams::q2_explosion(EntityId(1), EntityId(99), 4.0);
    let hits_q2 = evaluate_splash(
        &world,
        explosion,
        explosion,
        &splash_q1,
        &params_q2,
        &mut targets_q2,
    );
    assert!((hits_q2[0].outcome.health_taken - 430.0).abs() < 1e-3);
}

#[test]
fn pentagram_depletes_armor_and_applies_knockback_before_blocking_health_with_protect3() {
    let mut player = CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 0.0));
    player
        .inventory
        .armor
        .push_layer(ActiveArmorLayer::q1_red(200.0));
    player
        .inventory
        .buffs
        .grant_timed_default(TimedBuffKind::Pentagram, 30.0);

    let mut dctx = DamageContext::direct(
        EntityId(1),
        vec3(0.0, 0.0, -32.0),
        vec3(0.0, 0.0, -24.0),
        vec3(0.0, 0.0, 1.0),
        DamageSpec {
            amount: 50.0,
            knockback: 50.0,
            flags: DamageFlags::RADIUS,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    dctx.knockback_rule = KnockbackRule::q1_walk();
    dctx.time_secs = 1.0;

    let out = evaluate_damage(&mut player, &mut dctx);
    assert!(out.blocked_by_invuln);
    assert_eq!(out.health_taken, 0.0);
    assert_eq!(player.health, 100.0);
    // Armor STILL depleted by ceil(0.8 * 50) = 40!
    assert_eq!(out.armor_saved, 40.0);
    assert_eq!(player.inventory.armor.total_regular_points(), 160.0);
    // Rocket-jump knockback STILL applied (`50 * 8 = 400 u/s` upward)!
    assert!((player.velocity.z - 400.0).abs() < 1e-3);
    // Emits `"items/protect3.wav"`!
    assert!(out.sounds.contains(&"items/protect3.wav"));
}

#[test]
fn q2_power_screen_3d_frontal_cone_and_energy_armor_ratios() {
    let mut victim = CombatActor::new_player(EntityId(2), vec3(0.0, 0.0, 0.0));
    victim.forward = vec3(1.0, 0.0, 0.0);
    victim.inventory.ammo.set_count(ammo_pools::CELLS, 50);
    victim
        .inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_power_screen());
    victim
        .inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_jacket(50.0));

    // 1. Direct frontal hit (+X, dot = 1.0 > 0.3): Power Screen absorbs 30/3 = 10, Jacket absorbs ceil(0.3*20) = 6 -> 14 hp.
    let mut front_ctx = DamageContext::direct(
        EntityId(1),
        vec3(100.0, 0.0, 0.0),
        vec3(16.0, 0.0, 0.0),
        vec3(-1.0, 0.0, 0.0),
        DamageSpec {
            amount: 30.0,
            knockback: 10.0,
            flags: DamageFlags::BULLET,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    let r_front = evaluate_damage(&mut victim, &mut front_ctx);
    assert_eq!(r_front.armor_saved, 16.0);
    assert_eq!(r_front.health_taken, 14.0);
    assert_eq!(victim.inventory.ammo.count(ammo_pools::CELLS), 40);

    // 2. Steep overhead hit (x=+10, z=+100 -> 2D XY forward dot = +1.0, but 3D dot = 0.0995 <= 0.3!):
    // Power Screen MUST NOT block it! And with `DAMAGE_ENERGY`, Jacket energy_save_ratio = 0.0!
    let mut top_ctx = DamageContext::direct(
        EntityId(1),
        vec3(10.0, 0.0, 100.0),
        vec3(10.0, 0.0, 100.0),
        vec3(0.0, 0.0, -1.0),
        DamageSpec {
            amount: 20.0,
            knockback: 0.0,
            flags: DamageFlags::ENERGY,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    let r_top = evaluate_damage(&mut victim, &mut top_ctx);
    assert_eq!(r_top.armor_saved, 0.0);
    assert_eq!(r_top.health_taken, 20.0);
    assert_eq!(victim.inventory.ammo.count(ammo_pools::CELLS), 40);

    // 3. Power Shield 360° coverage with 1:1 CTF/Rogue drain + `"misc/power2.wav"` shutoff at 0 cells.
    let mut shield_victim = CombatActor::new_player(EntityId(3), vec3(0.0, 0.0, 0.0));
    shield_victim.forward = vec3(1.0, 0.0, 0.0);
    shield_victim
        .inventory
        .ammo
        .set_count(ammo_pools::CELLS, 20);
    shield_victim
        .inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_power_shield(true));
    // Attack from directly behind (-X): 360° Power Shield still absorbs (2*30)/3 = 20, draining all 20 cells!
    let mut rear_ctx = DamageContext::direct(
        EntityId(1),
        vec3(-100.0, 0.0, 0.0),
        vec3(-16.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        DamageSpec {
            amount: 30.0,
            knockback: 0.0,
            flags: DamageFlags::NONE,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    let r_rear = evaluate_damage(&mut shield_victim, &mut rear_ctx);
    assert_eq!(r_rear.armor_saved, 20.0);
    assert_eq!(r_rear.health_taken, 10.0);
    assert_eq!(shield_victim.inventory.ammo.count(ammo_pools::CELLS), 0);
    assert!(r_rear.sounds.contains(&"misc/power2.wav"));
}

#[test]
fn q2_ssg_single_pellet_2x_surprise_bonus_not_all_20_pellets() {
    let mut world = UnifiedWorld::new();
    let monster = CombatActor::new_monster(EntityId(2), vec3(32.0, 0.0, 0.0), 300.0, 200.0);
    add_actor_to_world(&mut world, &monster);
    let mut targets = vec![monster];

    // Stand point-blank so all 20 pellets hit the unalerted monster.
    let ssg = q2_super_shotgun(false);
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::SHELLS, 20);
    let mut st = ShooterWeaponState::new(42);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 7,
        throw_override: None,
        is_hand_grenade: false,
    };
    let out = fire_weapon(&world, &ssg, &mut inv, &mut st, &fi, &mut targets);
    let surprise_count = out
        .direct_hits
        .iter()
        .filter(|(_, o)| o.surprise_triggered)
        .count();
    assert_eq!(surprise_count, 1, "only pellet #1 may trigger 2x surprise!");
    let total_dmg: f32 = out.direct_hits.iter().map(|(_, o)| o.health_taken).sum();
    let expected = (out.direct_hits.len() as f32) * 6.0 + 6.0; // +6 for first pellet only
    assert!((total_dmg - expected).abs() < 1e-3);

    // Also verify `DAMAGE_RADIUS` never triggers surprise bonus.
    let mut m2 = CombatActor::new_monster(EntityId(3), vec3(32.0, 0.0, 0.0), 200.0, 200.0);
    let mut rad_ctx = DamageContext::direct(
        EntityId(1),
        vec3(0.0, 0.0, 0.0),
        vec3(32.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        DamageSpec {
            amount: 100.0,
            knockback: 100.0,
            flags: DamageFlags::RADIUS,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    rad_ctx.surprise_bonus = Some(SurpriseBonusState::q2_double());
    let r = evaluate_damage(&mut m2, &mut rad_ctx);
    assert!(!r.surprise_triggered);
    assert_eq!(r.health_taken, 100.0);
}

#[test]
fn zombie_one_hit_gib_and_strict_vs_inclusive_gib_thresholds() {
    let mut zombie = CombatActor::new_monster(EntityId(10), vec3(0.0, 0.0, 0.0), 60.0, 200.0);
    zombie.zombie_one_hit_gib_threshold = Some(60.0);
    zombie.gib_threshold = -5.0;

    // 59 dmg knocks zombie down without killing it.
    let mut c1 = DamageContext::direct(
        EntityId(1),
        vec3(-50.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        DamageSpec {
            amount: 59.0,
            knockback: 0.0,
            flags: DamageFlags::NONE,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    let r1 = evaluate_damage(&mut zombie, &mut c1);
    assert!(r1.zombie_knockdown);
    assert!(!r1.killed);
    assert!(!r1.gibbed);

    // 60 dmg gibs zombie immediately!
    let mut c2 = c1;
    c2.spec.amount = 60.0;
    let r2 = evaluate_damage(&mut zombie, &mut c2);
    assert!(r2.killed && r2.gibbed);

    // Strict `<` (Q1/Q2 `-40`) vs `<=` (Q3 `-40`).
    let mut q1_ent = CombatActor::new_player(EntityId(11), vec3(0.0, 0.0, 0.0));
    q1_ent.health = 10.0;
    q1_ent.gib_threshold = -40.0;
    q1_ent.gib_strict_lt = true;
    let mut c50 = c1;
    c50.spec.amount = 50.0;
    let rq1 = evaluate_damage(&mut q1_ent, &mut c50);
    assert_eq!(q1_ent.health, -40.0);
    assert!(
        rq1.killed && !rq1.gibbed,
        "strict `< -40` must not gib at -40"
    );

    let mut q3_ent = CombatActor::new_player(EntityId(12), vec3(0.0, 0.0, 0.0));
    q3_ent.health = 10.0;
    q3_ent.gib_threshold = -40.0;
    q3_ent.gib_strict_lt = false;
    let rq3 = evaluate_damage(&mut q3_ent, &mut c50);
    assert_eq!(q3_ent.health, -40.0);
    assert!(rq3.killed && rq3.gibbed, "Q3 `<= -40` must gib at -40");
}

#[test]
fn q2_bfg_explode_requires_dual_los_from_both_ball_and_player() {
    let mut world = UnifiedWorld::new();
    // Wall blocking LOS between player (0,0,0) and hidden enemy (200, 100, 0),
    // while BFG explosion at (200, 0, 0) has direct LOS to BOTH enemies!
    world.add_brush(PlanarBrush::from_aabb(
        vec3(80.0, 40.0, -64.0),
        vec3(120.0, 200.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    let player = CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 0.0));
    let visible_enemy =
        CombatActor::new_monster(EntityId(2), vec3(200.0, -100.0, 0.0), 1000.0, 200.0);
    let hidden_enemy =
        CombatActor::new_monster(EntityId(3), vec3(200.0, 100.0, 0.0), 1000.0, 200.0);
    // Solid wall at x=210 to detonate the BFG ball right at x≈200!
    world.add_brush(PlanarBrush::from_aabb(
        vec3(205.0, -32.0, -64.0),
        vec3(220.0, 32.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    let mut targets = vec![player, visible_enemy, hidden_enemy];
    let bfg = q2_bfg10k(false, false);
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::CELLS, 100);
    let mut st = ShooterWeaponState::new(9);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 17,
        throw_override: None,
        is_hand_grenade: false,
    };
    let fout = fire_weapon(&world, &bfg, &mut inv, &mut st, &fi, &mut targets);
    assert_eq!(fout.ammo_consumed, 50);

    let mut pworld = ProjectileWorld::new();
    pworld.spawn(fout.spawned_projectiles[0]);

    // Step until impact (~0.5s at 400 u/s) plus +0.1s delayed `bfg_explode`.
    let mut hit_visible = false;
    let mut hit_hidden = false;
    for step_idx in 0..10 {
        let sum = pworld.step(&world, &mut targets, step_idx as f32 * 0.1, 0.1);
        for (_, sh) in &sum.splash_hits {
            if sh.target_id == EntityId(2) {
                hit_visible = true;
            }
            if sh.target_id == EntityId(3) {
                hit_hidden = true;
            }
        }
    }
    assert!(
        hit_visible,
        "visible enemy must be hit by dual-LOS bfg_explode"
    );
    assert!(
        !hit_hidden,
        "enemy occluded from player must NOT be hit by dual-LOS bfg_explode"
    );
}

// ---------------------------------------------------------------------------
// 3. Mission Pack, Expansion, LMCTF & Team Arena Weapon/Projectile Parity
// ---------------------------------------------------------------------------

#[test]
fn xatrix_trap_vortex_suction_chew_and_foodcube_spawn_vs_heavy_mass() {
    let mut world = UnifiedWorld::new();
    add_floor(&mut world, 0.0);

    let trap_def = q2_xatrix_trap(false, false);
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::TRAP, 5);
    let mut st = ShooterWeaponState::new(11);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 24.0),
        view_angles: vec3(30.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 12,
        throw_override: Some((2.5, 450.0)),
        is_hand_grenade: false,
    };
    let mut empty = Vec::new();
    let fout = fire_weapon(&world, &trap_def, &mut inv, &mut st, &fi, &mut empty);
    let mut pworld = ProjectileWorld::new();
    let tid = pworld.spawn(fout.spawned_projectiles[0]);

    // Let trap bounce and settle on the floor + arm (>1.0s).
    for i in 0..35 {
        pworld.step(&world, &mut empty, i as f32 * 0.1, 0.1);
    }
    let trap_pos = pworld.get(tid).expect("trap alive").state.origin;
    assert!(pworld.get(tid).unwrap().armed);

    // Place a 200-mass soldier inside capture radius (20u): chewed -> spawns foodcube (200/10 = 20 HP)!
    let soldier = CombatActor::new_monster(
        EntityId(2),
        vec3(trap_pos.x + 20.0, trap_pos.y, trap_pos.z),
        80.0,
        200.0,
    );
    let mut targets = vec![soldier];
    let mut spawned_cubes = Vec::new();
    for i in 35..70 {
        let sum = pworld.step(&world, &mut targets, i as f32 * 0.1, 0.1);
        spawned_cubes.extend(sum.foodcubes);
    }
    assert!(targets[0].health <= 0.0);
    assert_eq!(spawned_cubes.len(), 1);
    assert_eq!(spawned_cubes[0].heal_amount, 20.0);
    assert_eq!(spawned_cubes[0].sound, "items/s_health.wav");

    // Second Trap vs heavy 450-mass boss (`mass >= 400`): breaks harmlessly with 0 foodcubes & boss unharmed!
    let fout2 = fire_weapon(&world, &trap_def, &mut inv, &mut st, &fi, &mut empty);
    let tid2 = pworld.spawn(fout2.spawned_projectiles[0]);
    for i in 0..35 {
        pworld.step(&world, &mut empty, i as f32 * 0.1, 0.1);
    }
    let tp2 = pworld.get(tid2).expect("trap2 alive").state.origin;
    let heavy =
        CombatActor::new_monster(EntityId(3), vec3(tp2.x + 16.0, tp2.y, tp2.z), 800.0, 450.0);
    let mut heavy_targets = vec![heavy];
    let sum_heavy = pworld.step(&world, &mut heavy_targets, 3.6, 0.1);
    assert!(pworld.get(tid2).is_none());
    assert!(sum_heavy.foodcubes.is_empty());
    assert_eq!(heavy_targets[0].health, 800.0);
}

#[test]
fn q3_railgun_multi_pierce_impressive_and_cg_check_ammo_noammo_wav() {
    let mut world = UnifiedWorld::new();
    let e1 = CombatActor::new_monster(EntityId(2), vec3(100.0, 0.0, 0.0), 100.0, 200.0);
    let e2 = CombatActor::new_monster(EntityId(3), vec3(200.0, 0.0, 0.0), 100.0, 200.0);
    let e3 = CombatActor::new_monster(EntityId(4), vec3(300.0, 0.0, 0.0), 100.0, 200.0);
    add_actor_to_world(&mut world, &e1);
    add_actor_to_world(&mut world, &e2);
    add_actor_to_world(&mut world, &e3);
    let mut targets = vec![e1, e2, e3];

    let rg = q3_railgun();
    let mut inv = InventoryState::new();
    inv.grant_weapon(rg.to_owned_weapon());
    inv.grant_weapon(q3_gauntlet().to_owned_weapon());
    inv.ammo.set_count(ammo_pools::SLUGS, 1);
    let mut st = ShooterWeaponState::new(5);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 0,
        throw_override: None,
        is_hand_grenade: false,
    };

    // Single rail shot piercing 3 enemies awards `Impressive` immediately!
    let fout = fire_weapon(&world, &rg, &mut inv, &mut st, &fi, &mut targets);
    assert_eq!(fout.direct_hits.len(), 3);
    assert!(fout.impressive_awarded);
    assert_eq!(st.impressive_awards, 1);
    assert_eq!(st.rail_accurate_count, 1); // 3 - 2 = 1 remaining toward next Impressive!
    assert_eq!(fout.view_kick_pitch, 0.0);

    // Slugs are now 0 -> `CG_CheckAmmo` returns `OutOfAmmo` + `"sound/weapons/noammo.wav"` and auto-switches to Gauntlet!
    let (warn_lvl, warn_snd, switched) = check_ammo_and_autoswitch(&mut inv);
    assert_eq!(warn_lvl, AmmoWarningLevel::OutOfAmmo);
    assert_eq!(warn_snd, Some("sound/weapons/noammo.wav"));
    assert_eq!(switched, Some(WeaponId::from("q3_gauntlet")));
}

#[test]
fn q1_lg_unconditional_side_sweep_and_underwater_discharge_plus_wetsuit_immunity() {
    let mut world = UnifiedWorld::new();
    // Place enemy offset +14u laterally so center ray misses, while +16u side ray hits!
    let mut enemy = CombatActor::new_monster(EntityId(2), vec3(200.0, 26.0, 0.0), 100.0, 200.0);
    enemy.mins = vec3(-12.0, -12.0, -24.0);
    enemy.maxs = vec3(12.0, 12.0, 32.0);
    add_actor_to_world(&mut world, &enemy);
    let mut targets = vec![enemy];

    let lg = q1_lightning_gun();
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::CELLS, 10);
    let mut st = ShooterWeaponState::new(1);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 1,
        throw_override: None,
        is_hand_grenade: false,
    };
    let out = fire_weapon(&world, &lg, &mut inv, &mut st, &fi, &mut targets);
    assert_eq!(
        out.direct_hits.len(),
        1,
        "unconditional ±16u side ray must hit"
    );
    assert_eq!(targets[0].health, 70.0);
    assert_eq!(out.view_kick_pitch, -2.0);

    // Underwater discharge drains all 9 remaining cells -> `35 * 9 = 315` splash!
    // Shooter wearing Hipnotic Wetsuit is immune; nearby enemy takes full discharge!
    let mut shooter = CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 0.0));
    shooter
        .inventory
        .buffs
        .grant_timed_default(TimedBuffKind::Wetsuit, 30.0);
    let bystander = CombatActor::new_monster(EntityId(3), vec3(50.0, 0.0, 0.0), 400.0, 200.0);
    let mut uw_targets = vec![shooter, bystander];
    let mut fi_uw = fi;
    fi_uw.water_level = 2;
    let out_uw = fire_weapon(&world, &lg, &mut inv, &mut st, &fi_uw, &mut uw_targets);
    assert_eq!(inv.ammo.count(ammo_pools::CELLS), 0);
    assert_eq!(out_uw.ammo_consumed, 9);
    assert_eq!(
        uw_targets[0].health, 100.0,
        "Wetsuit grants underwater discharge immunity"
    );
    assert!(uw_targets[1].health < 200.0);
}

#[test]
fn q2_bandolier_pack_caps_breather_airout_lmctf_59hp_hook_and_rogue_weapons() {
    let mut inv = InventoryState::new();
    inv.ammo
        .apply_modifier(&AmmoCapModifier::bandolier_classic());
    assert_eq!(inv.ammo.cap(ammo_pools::BULLETS), 250);
    assert_eq!(inv.ammo.cap(ammo_pools::SHELLS), 150);
    assert_eq!(inv.ammo.cap(ammo_pools::ROCKETS), 50); // default base rockets cap 50 (`p_client.cpp:851`)
    assert_eq!(inv.ammo.cap(ammo_pools::SLUGS), 75);

    inv.ammo
        .apply_modifier(&AmmoCapModifier::ammo_pack_classic());
    assert_eq!(inv.ammo.cap(ammo_pools::BULLETS), 300);
    assert_eq!(inv.ammo.cap(ammo_pools::SHELLS), 200);
    assert_eq!(inv.ammo.cap(ammo_pools::ROCKETS), 100);
    assert_eq!(inv.ammo.cap(ammo_pools::SLUGS), 100);
    assert_eq!(inv.ammo.cap(ammo_pools::DISRUPTOR), 200);

    // Breather plays `"items/airout.wav"` warning at 3s remaining (`p_view.c:471`, `g_items.c:1777`).
    inv.buffs.grant_timed_default(TimedBuffKind::Breather, 3.5);
    let mut hp = 100.0;
    let tick_res = inv.tick(1.0, &mut hp, 100.0);
    assert!(tick_res.sounds.contains(&"items/airout.wav"));

    // LMCTF Grapple hook has 59 HP shootable bolt and `<50u` zero-gravity hang!
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(40.0, -32.0, -32.0),
        vec3(56.0, 32.0, 64.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let lm_hook = q2_grapple(true);
    let mut st = ShooterWeaponState::new(2);
    let mut targets = vec![CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 0.0))];
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 6,
        throw_override: None,
        is_hand_grenade: false,
    };
    let fout = fire_weapon(&world, &lm_hook, &mut inv, &mut st, &fi, &mut targets);
    let mut pworld = ProjectileWorld::new();
    let hid = pworld.spawn(fout.spawned_projectiles[0]);
    assert_eq!(pworld.get(hid).unwrap().health, Some(59.0));

    // Anchor into wall at x=40 (<50u from player at x=0) -> zero_gravity_hang = true!
    pworld.step(&world, &mut targets, 0.1, 0.1);
    let pull_sum = pworld.step(&world, &mut targets, 0.2, 0.1);
    assert_eq!(pull_sum.grapple_pulls.len(), 1);
    assert!(pull_sum.grapple_pulls[0].zero_gravity_hang);

    // Shooting the hook for 58 dmg leaves 1 HP; 1 more dmg destroys it!
    assert!(!pworld.damage_projectile(hid, 58.0));
    assert!(pworld.damage_projectile(hid, 1.0));

    // Verify Rogue Disruptor pain daemon + Power Armor bypass + auto-gib (Rerelease 6-tick DoT vs Classic 135 instant).
    let mut p_armor_monster =
        CombatActor::new_monster(EntityId(5), vec3(60.0, 0.0, 0.0), 30.0, 200.0);
    p_armor_monster
        .inventory
        .ammo
        .set_count(ammo_pools::CELLS, 100);
    p_armor_monster
        .inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_power_shield(false));
    let mut w_dis = UnifiedWorld::new();
    add_actor_to_world(&mut w_dis, &p_armor_monster);
    let mut d_targets = vec![p_armor_monster];
    let dis = q2_rogue_disruptor(false, true);
    inv.ammo.set_count(ammo_pools::DISRUPTOR, 5);
    let dfout = fire_weapon(&w_dis, &dis, &mut inv, &mut st, &fi, &mut d_targets);
    let mut dpw = ProjectileWorld::new();
    dpw.spawn(dfout.spawned_projectiles[0]);
    let mut gibbed_by_daemon = false;
    for i in 0..8 {
        let sum = dpw.step(&w_dis, &mut d_targets, i as f32 * 0.1, 0.1);
        if sum.pain_daemon_hits.iter().any(|(_, o)| o.gibbed) {
            gibbed_by_daemon = true;
        }
    }
    // Power Shield cells untouched (Disruptor bypasses Power Armor!) and monster auto-gibbed!
    assert_eq!(d_targets[0].inventory.ammo.count(ammo_pools::CELLS), 100);
    assert!(gibbed_by_daemon);

    // Verify Rogue Super Lava Nailgun canonical name & fallback, plus Q2 SP MG vertical climb.
    assert_eq!(q1_super_lava_nailgun().display_name, "SUPER LAVA NAILGUN");
    assert_eq!(
        q1_super_lava_nailgun().low_ammo_fallback,
        Some("q1_lava_nailgun")
    );
    let mg_sp = q2_machinegun(false, false);
    inv.ammo.set_count(ammo_pools::BULLETS, 50);
    let mut st_mg = ShooterWeaponState::new(3);
    let m1 = fire_weapon(&world, &mg_sp, &mut inv, &mut st_mg, &fi, &mut targets);
    let m2 = fire_weapon(&world, &mg_sp, &mut inv, &mut st_mg, &fi, &mut targets);
    assert!((m1.view_kick_pitch - (-1.5)).abs() < 1e-4);
    assert!((m2.view_kick_pitch - (-3.0)).abs() < 1e-4);

    // Verify Q2 Chaingun spinup 1..3 shots/frame and Q2 Rogue Chainfist lunge + view shake.
    let cg = q2_chaingun(true, false);
    let mut fi_cg = fi;
    fi_cg.gunframe = 16;
    let cg_out = fire_weapon(&world, &cg, &mut inv, &mut st_mg, &fi_cg, &mut targets);
    assert_eq!(cg_out.ammo_consumed, 3);

    let cf_classic = q2_rogue_chainfist(false, false);
    let cf_rr = q2_rogue_chainfist(false, true);
    assert_ne!(cf_classic.delivery, cf_rr.delivery);
}

#[test]
fn q3_ta_prox_stick_juiced_no_self_splash_and_rogue_cluster_plasma_laser_mjolnir_catalog() {
    // Verify full catalog loads all 48+ weapons across all 3 eras & mission packs simultaneously.
    let catalog = full_arsenal_catalog();
    assert!(catalog.len() >= 48);
    assert!(catalog.contains_key(&WeaponId::from("q1_axe")));
    assert!(catalog.contains_key(&WeaponId::from("hipnotic_laser_cannon")));
    assert!(catalog.contains_key(&WeaponId::from("hipnotic_proximity_gun")));
    assert!(catalog.contains_key(&WeaponId::from("mg3_mjolnir")));
    assert!(catalog.contains_key(&WeaponId::from("rogue_multi_grenade_launcher")));
    assert!(catalog.contains_key(&WeaponId::from("rogue_multi_rocket_launcher")));
    assert!(catalog.contains_key(&WeaponId::from("rogue_plasma_gun")));
    assert!(catalog.contains_key(&WeaponId::from("q2_xatrix_ion_ripper")));
    assert!(catalog.contains_key(&WeaponId::from("q2_xatrix_phalanx")));
    assert!(catalog.contains_key(&WeaponId::from("q2_xatrix_trap")));
    assert!(catalog.contains_key(&WeaponId::from("q2_rogue_etf_rifle")));
    assert!(catalog.contains_key(&WeaponId::from("q2_rogue_prox_launcher")));
    assert!(catalog.contains_key(&WeaponId::from("q2_rogue_plasma_beam")));
    assert!(catalog.contains_key(&WeaponId::from("q2_rogue_tesla")));
    assert!(catalog.contains_key(&WeaponId::from("q3_ta_nailgun")));
    assert!(catalog.contains_key(&WeaponId::from("q3_ta_prox_launcher")));
    assert!(catalog.contains_key(&WeaponId::from("q3_ta_chaingun")));

    // Verify Q3 TA Prox Mine sticks to an InvulnerabilitySphere actor and triggers 2s MOD_JUICED kill!
    let mut world = UnifiedWorld::new();
    let mut invuln_enemy = CombatActor::new_player(EntityId(2), vec3(80.0, 0.0, 0.0));
    invuln_enemy.health = 100.0;
    invuln_enemy
        .inventory
        .buffs
        .grant_timed_default(TimedBuffKind::InvulnerabilitySphere, 10.0);
    add_actor_to_world(&mut world, &invuln_enemy);

    let owner = CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 0.0));
    let mut targets = vec![owner, invuln_enemy];
    let prox = q3_ta_prox_launcher();
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::Q3_PROX, 5);
    let mut st = ShooterWeaponState::new(17);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: Some(1),
        origin: vec3(0.0, 0.0, 0.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 0,
        throw_override: None,
        is_hand_grenade: false,
    };
    let fout = fire_weapon(&world, &prox, &mut inv, &mut st, &fi, &mut targets);
    let mut pw = ProjectileWorld::new();
    let pid = pw.spawn(fout.spawned_projectiles[0]);
    for i in 0..25 {
        pw.step(&world, &mut targets, i as f32 * 0.1, 0.1);
    }
    assert!(pw.get(pid).is_none());
    assert!(
        targets[1].health <= 0.0,
        "MOD_JUICED must pierce InvulnerabilitySphere"
    );
    assert_eq!(targets[0].health, 100.0, "Q3 TA Prox must not splash owner");

    // Verify Rogue Multi-GL splits into 5 `mini_grenade` children after 1.0s!
    let mgl = catalog
        .get(&WeaponId::from("rogue_multi_grenade_launcher"))
        .unwrap();
    inv.ammo.set_count(ammo_pools::MULTI_ROCKETS, 10);
    let empty_world = UnifiedWorld::new();
    let mut no_targets = Vec::new();
    let mf = fire_weapon(&empty_world, mgl, &mut inv, &mut st, &fi, &mut no_targets);
    let mut pw2 = ProjectileWorld::new();
    pw2.spawn(mf.spawned_projectiles[0]);
    let mut children_spawned = 0usize;
    for i in 0..12 {
        let sum = pw2.step(&empty_world, &mut no_targets, i as f32 * 0.1, 0.1);
        children_spawned += sum.spawned_children.len();
    }
    assert_eq!(children_spawned, 5);

    // Verify Hipnotic Laser Cannon & Xatrix Ion Ripper bounce behaviors, plus MG3 Mjolnir double-hit combo.
    assert!(matches!(
        hipnotic_laser_cannon().delivery,
        quake_engine::weapons::FireDelivery::Projectile {
            spec,
            ..
        } if matches!(spec.behavior, ProjectileBehavior::WallBounceLaser { repeat_victim_scale, .. } if (repeat_victim_scale - 0.5).abs() < 1e-4)
    ));
    assert!(matches!(
        q2_xatrix_ion_ripper(false, false).delivery,
        quake_engine::weapons::FireDelivery::Projectile {
            spec,
            ..
        } if spec.ballistic.max_bounces.is_none()
    ));
    assert!(matches!(
        hipnotic_mjolnir(true).delivery,
        quake_engine::weapons::FireDelivery::Melee {
            floor_slam: Some(s),
            ..
        } if s.allow_with_melee_hit
    ));
    assert!(matches!(
        q2_rogue_etf_rifle(false).delivery,
        quake_engine::weapons::FireDelivery::Projectile {
            spec,
            ..
        } if spec.direct_flags.contains(extra_damage_flags::NO_REG_ARMOR)
    ));
    assert_eq!(q1_shotgun().muzzle.z_offset, 15.2);
    assert_eq!(q1_super_shotgun().view_kick_pitch, -4.0);
    assert_eq!(q1_grenade_launcher().ammo_per_shot, 1);
    assert_eq!(q1_rocket_launcher().muzzle.forward_offset, 8.0);
    assert_eq!(hipnotic_proximity_gun().display_name, "PROXIMITY GUN");
    assert_eq!(
        q2_xatrix_phalanx(false).ammo_pool,
        Some(ammo_pools::MAG_SLUGS)
    );
    assert_eq!(
        q2_rogue_prox_launcher(false).ammo_pool,
        Some(ammo_pools::PROX)
    );
    assert_eq!(q2_rogue_plasma_beam(false, false).ammo_per_shot, 2);
    assert_eq!(q2_rogue_tesla(false).ammo_pool, Some(ammo_pools::TESLA));
    assert_eq!(q3_machinegun(true).view_kick_pitch, 0.0);
    assert_eq!(q3_shotgun().view_kick_pitch, 0.0);
    assert_eq!(q3_rocket_launcher().view_kick_pitch, 0.0);
    assert_eq!(q3_ta_nailgun().ammo_pool, Some(ammo_pools::Q3_NAILS));
    assert_eq!(q3_ta_chaingun().ammo_pool, Some(ammo_pools::BELT));
}

// ---------------------------------------------------------------------------
// 4. Simultaneous Same-Category & Cross-Category Unified Execution!
// ---------------------------------------------------------------------------

#[test]
fn single_actor_simultaneous_cross_era_arsenal_stacked_armor_buffs_and_live_projectiles() {
    let mut world = UnifiedWorld::new();
    add_floor(&mut world, 0.0);

    // ONE actor simultaneously carrying Q1 Axe + Rogue Multi-RL + Q2 Xatrix Trap + Q3 Railgun!
    let mut hero = CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 24.0));
    hero.forward = vec3(1.0, 0.0, 0.0);
    hero.right = vec3(0.0, -1.0, 0.0);

    let w_axe = q1_axe();
    let w_mrl = full_arsenal_catalog()
        .remove(&WeaponId::from("rogue_multi_rocket_launcher"))
        .unwrap();
    let w_trap = q2_xatrix_trap(false, false);
    let w_rail = q3_railgun();

    hero.inventory.grant_weapon(w_axe.to_owned_weapon());
    hero.inventory.grant_weapon(w_mrl.to_owned_weapon());
    hero.inventory.grant_weapon(w_trap.to_owned_weapon());
    hero.inventory.grant_weapon(w_rail.to_owned_weapon());
    hero.inventory.ammo.set_count(ammo_pools::MULTI_ROCKETS, 10);
    hero.inventory.ammo.set_count(ammo_pools::TRAP, 3);
    hero.inventory.ammo.set_count(ammo_pools::SLUGS, 10);
    hero.inventory.ammo.set_count(ammo_pools::CELLS, 60);

    // Simultaneously wearing stacked Q2 Power Screen + Q1 Red Armor + Q3 decaying shards!
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_power_screen());
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q1_red(100.0));
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q3_armor(150.0));

    // Simultaneously holding Pentagram + Haste + EmpathyShields + Double + Q3 Medkit holdable!
    hero.inventory
        .buffs
        .grant_timed_default(TimedBuffKind::Pentagram, 20.0);
    hero.inventory
        .buffs
        .grant_timed_default(TimedBuffKind::Haste, 20.0);
    hero.inventory
        .buffs
        .grant_timed_default(TimedBuffKind::EmpathyShields, 20.0);
    hero.inventory
        .buffs
        .grant_timed(TimedBuffKind::Double, TimedBuffState::new(20.0, 2.0, None));
    assert!(hero.inventory.buffs.store_holdable(HoldableKind::Medkit, 1));
    assert_eq!(hero.inventory.weapons.len(), 4);
    assert!((hero.inventory.buffs.fire_rate_multiplier() - 1.3).abs() < 1e-4);
    assert!((hero.inventory.buffs.outgoing_damage_multiplier() - 2.0).abs() < 1e-4);

    // Test incoming frontal hit against hero's stacked armor + Empathy + Pentagram:
    // 100 raw dmg -> Empathy splits to 50 dmg + 50 reflected ->
    // Power Screen absorbs 50/3 = 16 (remaining 34) ->
    // Q1 Red absorbs ceil(0.8 * 34) = 28 (remaining 6) ->
    // Q3 Armor absorbs ceil(0.66 * 6) = 4 (remaining 2) ->
    // Pentagram blocks final 2 HP loss AND emits `"items/protect3.wav"` + `"hipitems/empathy2.wav"`!
    let mut incoming = DamageContext::direct(
        EntityId(99),
        vec3(100.0, 0.0, 24.0),
        vec3(16.0, 0.0, 24.0),
        vec3(-1.0, 0.0, 0.0),
        DamageSpec {
            amount: 100.0,
            knockback: 100.0,
            flags: DamageFlags::BULLET,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    incoming.knockback_rule = KnockbackRule::q3_mass_scaled();
    incoming.view_kick_rule = ViewKickRule::q3();
    let hit_res = evaluate_damage(&mut hero, &mut incoming);
    assert_eq!(hit_res.reflected_damage, 50.0);
    assert_eq!(hit_res.armor_saved, 16.0 + 28.0 + 4.0);
    assert!(hit_res.blocked_by_invuln);
    assert_eq!(hero.health, 100.0);
    assert!(hit_res.sounds.contains(&"hipitems/empathy2.wav"));
    assert!(hit_res.sounds.contains(&"items/protect3.wav"));
    // Knockback still applied (`1000 * 100 / 200 = 500 u/s` in -X)!
    assert!((hero.velocity.x - (-500.0)).abs() < 1e-3);

    // Tick hero inventory for 1.0s: Q3 shard layer (was 146) decays by 1.0 to 145 while Q1 Red (72) does NOT decay!
    let mut hp = hero.health;
    hero.inventory.tick(1.0, &mut hp, 100.0);
    let q1_red_pts = hero
        .inventory
        .armor
        .layers()
        .iter()
        .find(|l| l.spec.kind_tag == armor_tags::Q1_RED)
        .unwrap()
        .points;
    let q3_pts = hero
        .inventory
        .armor
        .layers()
        .iter()
        .find(|l| l.spec.kind_tag == armor_tags::Q3_ARMOR)
        .unwrap()
        .points;
    assert_eq!(q1_red_pts, 72.0);
    assert_eq!(q3_pts, 145.0);

    // Now fire projectiles from ALL 3 eras (Q1 Rogue Multi-RL + Q2 Xatrix Trap + Q3 RL)
    // AND execute a Q3 Railgun shot in the exact same tick & world!
    let enemy = CombatActor::new_monster(EntityId(2), vec3(300.0, 0.0, 24.0), 500.0, 200.0);
    add_actor_to_world(&mut world, &enemy);
    let mut targets = vec![enemy];
    let mut st = ShooterWeaponState::new(99);
    let fi = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: hero.origin,
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 1.0,
        gunframe: 12,
        throw_override: Some((2.5, 500.0)),
        is_hand_grenade: false,
    };

    let mrl_out = fire_weapon(
        &world,
        &w_mrl,
        &mut hero.inventory,
        &mut st,
        &fi,
        &mut targets,
    );
    let trap_out = fire_weapon(
        &world,
        &w_trap,
        &mut hero.inventory,
        &mut st,
        &fi,
        &mut targets,
    );
    let q3_rl = q3_rocket_launcher();
    hero.inventory.ammo.set_count(ammo_pools::ROCKETS, 5);
    let q3rl_out = fire_weapon(
        &world,
        &q3_rl,
        &mut hero.inventory,
        &mut st,
        &fi,
        &mut targets,
    );
    let rail_out = fire_weapon(
        &world,
        &w_rail,
        &mut hero.inventory,
        &mut st,
        &fi,
        &mut targets,
    );

    // Railgun dealt 100 * 2 (Double) = 200 immediately!
    assert_eq!(rail_out.direct_hits.len(), 1);
    assert_eq!(targets[0].health, 300.0);

    // Spawn all 4 Rogue Multi-Rockets + Q2 Xatrix Trap + Q3 Rocket into ONE unified `ProjectileWorld`!
    let mut pworld = ProjectileWorld::new();
    for sp in mrl_out.spawned_projectiles {
        pworld.spawn(sp);
    }
    for sp in trap_out.spawned_projectiles {
        pworld.spawn(sp);
    }
    for sp in q3rl_out.spawned_projectiles {
        pworld.spawn(sp);
    }
    assert_eq!(pworld.projectiles.len(), 6);

    // Step unified world: Q1 Multi-Rockets & Q3 Rocket fly simultaneously and strike the enemy!
    let mut total_proj_hits = 0usize;
    for i in 0..6 {
        let sum = pworld.step(&world, &mut targets, 1.0 + i as f32 * 0.1, 0.1);
        total_proj_hits += sum.direct_hits.len() + sum.splash_hits.len();
    }
    assert!(
        total_proj_hits > 0,
        "cross-era projectiles must collide and deal damage together"
    );
    assert!(targets[0].health < 300.0);
}

#[test]
fn q2_chaingun_full_5_to_21_q3_spread_bounds_and_rogue_prox_gravity_arc() {
    // 1. Q2 Chaingun fires on EVERY frame 5..=21 (all 17 frames!) with exact spinup boundaries:
    //    5..=9 => 1 shot, 10..=14 => 2 shots, 15..=21 => 3 shots (`p_weapon.c:1098-1107, 1170`).
    let cg = q2_chaingun(true, false);
    let mut runner = TimelineRunner::new_ready(&cg.timeline);
    let hold = TimelineInput {
        attack_held: true,
        attack_latched: true,
        has_ammo: true,
        ..Default::default()
    };
    let mut fired_frames = Vec::new();
    for _ in 0..17 {
        let evs = runner.step(&cg.timeline, &hold, 0.10);
        for e in evs {
            if let TimelineEvent::Fire { frame, .. } = e {
                fired_frames.push(frame);
            }
        }
    }
    let expected_frames: Vec<u16> = (5..=21).collect();
    assert_eq!(fired_frames, expected_frames);

    let world = UnifiedWorld::new();
    let mut inv = InventoryState::new();
    inv.ammo.set_count(ammo_pools::BULLETS, 100);
    let mut st = ShooterWeaponState::new(33);
    let mut targets = Vec::new();
    for frame in 5u16..=21u16 {
        let fi = FireInput {
            shooter: EntityId(1),
            shooter_team: None,
            origin: vec3(0.0, 0.0, 0.0),
            view_angles: vec3(0.0, 0.0, 0.0),
            water_level: 0,
            time_secs: 0.0,
            gunframe: frame,
            throw_override: None,
            is_hand_grenade: false,
        };
        let out = fire_weapon(&world, &cg, &mut inv, &mut st, &fi, &mut targets);
        let expected_shots = match frame {
            5..=9 => 1,
            10..=14 => 2,
            15..=21 => 3,
            _ => unreachable!(),
        };
        assert_eq!(
            out.ammo_consumed, expected_shots,
            "chaingun frame {frame} must fire {expected_shots} shots"
        );
    }

    // 2. Q3 MG (`200 / 8192`) & TA Chaingun (`600 / 8192`) polar spread bounds (`g_weapon.c:173-178`).
    assert!(matches!(
        q3_machinegun(false).delivery,
        quake_engine::weapons::FireDelivery::Hitscan {
            spread: quake_engine::weapons::SpreadLaw::PolarDualCrandom { spread },
            ..
        } if (spread - 200.0 / 8192.0).abs() < 1e-6
    ));
    assert!(matches!(
        q3_ta_chaingun().delivery,
        quake_engine::weapons::FireDelivery::Hitscan {
            spread: quake_engine::weapons::SpreadLaw::PolarDualCrandom { spread },
            ..
        } if (spread - 600.0 / 8192.0).abs() < 1e-6
    ));

    // 3. Q2 Rogue Prox Launcher uses 800 gravity (`MOVETYPE_BOUNCE`) so mines arc down onto the floor.
    let mut floor_world = UnifiedWorld::new();
    add_floor(&mut floor_world, 0.0);
    let prox = q2_rogue_prox_launcher(false);
    inv.ammo.set_count(ammo_pools::PROX, 5);
    let fi_prox = FireInput {
        shooter: EntityId(1),
        shooter_team: None,
        origin: vec3(0.0, 0.0, 24.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 0.0,
        gunframe: 6,
        throw_override: None,
        is_hand_grenade: false,
    };
    let pout = fire_weapon(
        &floor_world,
        &prox,
        &mut inv,
        &mut st,
        &fi_prox,
        &mut targets,
    );
    assert_eq!(pout.spawned_projectiles[0].spec.ballistic.gravity, 800.0);
    let mut pworld = ProjectileWorld::new();
    let pid = pworld.spawn(pout.spawned_projectiles[0]);
    for i in 0..10 {
        pworld.step(&floor_world, &mut targets, i as f32 * 0.1, 0.1);
    }
    let mine = pworld.get(pid).expect("prox mine should stick to floor");
    assert!(
        mine.state.at_rest,
        "prox mine must arc down and stick to floor"
    );
    assert!(
        mine.state.origin.z <= 1.0,
        "prox mine must land on z=0 floor"
    );
}
