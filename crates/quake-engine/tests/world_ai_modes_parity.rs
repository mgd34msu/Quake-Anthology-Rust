// SPDX-License-Identifier: GPL-2.0-or-later
//! 1:1 `../qsrc` parity AND simultaneous cross-game coexistence tests for
//! `actors`, `movers`, `triggers`, `modes`, and `profiles`.

use quake_bots::navigation::nav::{KexKind, KexLink, KexNavigationAsset, KexNode};
use quake_engine::actors::{
    ActorDamageInput, ActorEvent, ActorWorld, BossSpecialSpec, FactionId, LocomotionKind,
    MonsterSpeciesSpec, PainRule, ParticipantSnapshot, PowerArmorKind, UnifiedActor,
};
use quake_engine::contracts::{
    vec3, Bounds, ContentMask, DamageFlags, EntityId, MoverSpec, PusherProfile, SurfaceFlags,
    TriggerSpec,
};
use quake_engine::modes::{
    CampaignController, CoopController, DeathballController, DeathmatchFfaController, FlagStatus,
    HarvesterController, HordeController, HunterTagController, LmctfController, ModeDirective,
    ModeEvent, ObeliskController, ObjectivePipeline, OneFlagCtfController, TeamSide,
    ThreewaveCtfController, Tourney1v1Controller, TwoFlagCtfController, OBELISK_DEFAULT_HEALTH,
    SPECTATOR_SCOREBOARD,
};
use quake_engine::movers::{
    HipnoticPivotMode, LinearPhase, MoverEntity, MoverEvent, MoverKind, MoverSystem, PathCorner,
    SecretDoorState, WallToggleMode, WorldKeyStyle,
};
use quake_engine::physics::PusherRider;
use quake_engine::profiles::TitlePreset;
use quake_engine::spatial::{InlineSubmodel, PlanarBrush, UnifiedWorld};
use quake_engine::triggers::{
    compute_jumppad_velocity, parse_changelevel_target, BreakableEntity, CorpseQueue,
    CounterMessageStyle, PushMode, TargetEntity, TargetKind, TeleportExitMode, TriggerEntity,
    TriggerKind, TriggerOccupant, TriggerWorld, WorldTriggerEvent, BODY_QUEUE_SIZE, Q3_GIB_HEALTH,
};

fn default_mover_spec(speed: f32, wait_secs: f32) -> MoverSpec {
    MoverSpec {
        speed,
        lip: 8.0,
        wait_secs,
        crush_damage: 2.0,
        reverse_on_block: true,
        shoot_only: false,
        rotation_axis: None,
        rotation_degrees: 0.0,
        pivot: vec3(0.0, 0.0, 0.0),
        area_portal: None,
    }
}

fn default_trigger_spec() -> TriggerSpec {
    TriggerSpec {
        delay_secs: 0.0,
        wait_secs: 0.2,
        count: 0,
        push_speed: 1000.0,
        hurt_damage: 10.0,
        start_off: false,
        toggleable: false,
        teleport_exit_speed: 300.0,
        filter_mask: ContentMask::MASK_PLAYERSOLID,
    }
}

// ===========================================================================
// 1. ALL 18 TITLE PRESETS + CLASSIC ISOLATION + HYBRID OVERLAY MERGE
// ===========================================================================

#[test]
fn all_18_presets_strict_classic_isolation_and_merge_overlay() {
    let presets = TitlePreset::all_18();
    assert_eq!(presets.len(), 18);

    // Every Classic edition has `rerelease_features == false`!
    for id in [
        "id1",
        "qw",
        "hipnotic",
        "rogue",
        "dopa",
        "q1_ctf",
        "baseq2",
        "xatrix",
        "q2_rogue",
        "q2_ctf",
        "lmctf60",
        "baseq3",
        "missionpack",
    ] {
        let p = TitlePreset::by_id(id).expect("preset must exist");
        assert!(
            !p.rules.rerelease_features,
            "Classic preset `{id}` must never enable rerelease_features"
        );
    }

    // DOPA is pure 8-weapon `id1` (no Hipnotic weapons); MG3 has Laser+Mjolnir but NO Proximity Gun!
    let dopa = TitlePreset::dopa();
    assert_eq!(dopa.weapon_roster.len(), 8);
    assert!(!dopa.weapon_roster.contains(&"proximity_gun"));
    let mg3 = TitlePreset::mg3();
    assert!(mg3.weapon_roster.contains(&"laser_cannon"));
    assert!(mg3.weapon_roster.contains(&"mjolnir"));
    assert!(!mg3.weapon_roster.contains(&"proximity_gun"));

    // Classic Q2 Rogue has ZERO Xatrix weapon bleed, while Q2 Rerelease has all 19 weapons!
    let q2_rogue = TitlePreset::q2_rogue();
    assert!(q2_rogue.weapon_roster.contains(&"chainfist"));
    assert!(!q2_rogue.weapon_roster.contains(&"ion_ripper"));
    assert!(!q2_rogue.weapon_roster.contains(&"phalanx"));
    let q2r = TitlePreset::q2_rerelease();
    assert_eq!(q2r.weapon_roster.len(), 20); // 11 base + 3 xatrix + 6 rogue
    assert_eq!(q2r.rules.jorg_health, 8000);
    assert!(q2r.rules.berserk_jump_slam);
    assert!(q2r.rules.brain_ranged_lasers);
    assert_eq!(q2r.rules.supported_lightstyles, 15);

    // Classic baseq2 strict checks
    let baseq2 = TitlePreset::baseq2();
    assert_eq!(baseq2.rules.jorg_health, 3000);
    assert!(!baseq2.rules.berserk_jump_slam);
    assert!(!baseq2.rules.brain_ranged_lasers);
    assert!(baseq2.rules.sp_machinegun_recoil_climb);
    assert_eq!(baseq2.rules.supported_lightstyles, 12);
    assert_eq!(baseq2.rules.explobox_health, 10);
    assert_eq!(baseq2.rules.func_explosive_default_dmg, 0.0);
    assert_eq!(baseq2.rules.teleport_exit_speed, 0.0);

    // Q64 disables crouch and enables instant items
    let q64 = TitlePreset::q64();
    assert!(q64.rules.n64_instant_items);
    assert_eq!(
        q64.movement.crouch_gate,
        quake_engine::contracts::CrouchGate::Disabled
    );

    // Hybrid composition merges weapons and modes without duplicates
    let hybrid = TitlePreset::id1().merge_overlay(&TitlePreset::missionpack());
    assert!(hybrid.hybrid_composed);
    assert!(hybrid.weapon_roster.contains(&"axe"));
    assert!(hybrid.weapon_roster.contains(&"railgun"));
    assert!(hybrid.weapon_roster.contains(&"prox_launcher"));
    assert!(hybrid.default_modes.contains(&"campaign"));
    assert!(hybrid.default_modes.contains(&"obelisk"));
}

// ===========================================================================
// 2. Q1 & EXPANSION MONSTERS: SPEEDS, STRICT `<` GIB, ZOMBIE INPAIN,
//    NIGHTMARE, INFIGHTING, 100% OGRE/SHAMBLER, VOLLEYS, CHTHON, SHUB
// ===========================================================================

#[test]
fn q1_monster_speeds_gibs_view_ofs_and_nonhuman_heads() {
    let shal = MonsterSpeciesSpec::lookup("monster_shalrath", false, false, 0).unwrap();
    assert!((shal.walk_speed - 35.0 / 1.2).abs() < 0.01);
    assert!((shal.run_speed - 35.0 / 1.2).abs() < 0.01);
    assert_eq!(shal.gib.head_model, Some("progs/h_shal.mdl"));
    assert!(!shal.gib.should_gib(-90)); // strict `< -90`, NOT `<=`!
    assert!(shal.gib.should_gib(-91));

    let tar = MonsterSpeciesSpec::lookup("monster_tarbaby", false, false, 0).unwrap();
    assert_eq!(tar.walk_speed, 12.0);
    assert_eq!(tar.run_speed, 12.0);
    assert!(!tar.gib.should_gib(-500)); // Tarbaby NEVER meat-gibs!
    assert_eq!(tar.gib.head_model, None);

    let zom = MonsterSpeciesSpec::lookup("monster_zombie", false, false, 0).unwrap();
    assert!((zom.walk_speed - 13.0 / 1.9).abs() < 0.01);
    assert!((zom.run_speed - 48.0 / 1.8).abs() < 0.01);
    assert_eq!(zom.gib.head_model, Some("progs/h_zombie.mdl"));

    let fish = MonsterSpeciesSpec::lookup("monster_fish", false, false, 0).unwrap();
    assert_eq!(fish.run_speed, 120.0);
    assert_eq!(fish.perception.view_ofs_z, 10.0); // Swim monster view_ofs = +10z
    assert_eq!(fish.gib.head_model, None); // Never h_player.mdl

    // Non-human species gib head models verified
    for (cls, expected_head) in [
        ("monster_dog", "progs/h_dog.mdl"),
        ("monster_shambler", "progs/h_shams.mdl"),
        ("monster_ogre", "progs/h_ogre.mdl"),
        ("monster_knight", "progs/h_knight.mdl"),
        ("monster_hell_knight", "progs/h_hellkn.mdl"),
        ("monster_wizard", "progs/h_wizard.mdl"),
        ("monster_demon1", "progs/h_demon.mdl"),
    ] {
        let s = MonsterSpeciesSpec::lookup(cls, false, false, 0).unwrap();
        assert_eq!(
            s.gib.head_model,
            Some(expected_head),
            "wrong head for {cls}"
        );
    }

    // Hipnotic Armagon body split + Rogue Morph variants + MG3 models
    let armagon = MonsterSpeciesSpec::lookup("monster_armagon", false, false, 0).unwrap();
    assert!(matches!(
        armagon.special,
        BossSpecialSpec::Armagon {
            body_model: "progs/armabody.mdl",
            ..
        }
    ));
    assert_eq!(armagon.spawn_health(0), 2000);
    assert_eq!(armagon.spawn_health(1), 2500);
    assert_eq!(armagon.spawn_health(2), 3500);

    let morph_az = MonsterSpeciesSpec::lookup("monster_morph", false, false, 2).unwrap();
    assert_eq!(morph_az.model, "progs/morph_az.mdl");
    let morph_gr = MonsterSpeciesSpec::lookup("monster_morph", false, false, 8).unwrap();
    assert_eq!(morph_gr.model, "progs/morph_gr.mdl");

    let infected = MonsterSpeciesSpec::lookup("monster_army_infected", true, false, 0).unwrap();
    assert_eq!(infected.death.transform_into_class, Some("monster_zombie"));
}

#[test]
fn zombie_inpain_knockdown_solid_not_standup_and_gib_rules() {
    let world = UnifiedWorld::new();
    let mut actors = ActorWorld::new();
    let spec = MonsterSpeciesSpec::lookup("monster_zombie", false, false, 0).unwrap();
    let zid = EntityId(10);
    actors.add_actor(UnifiedActor::spawn_monster(
        zid,
        spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        1,
        0,
    ));

    let mut ev = Vec::new();
    // Damage < 9 ignored
    actors.apply_damage(ActorDamageInput::new(zid, 5), &mut ev);
    assert!(actors.actor(zid).unwrap().solid);

    // Damage 30 (`25..59`) knocks Zombie down -> `SOLID_NOT`!
    actors.apply_damage(ActorDamageInput::new(zid, 30), &mut ev);
    assert!(!actors.actor(zid).unwrap().solid);
    assert!(actors.actor(zid).unwrap().alive);
    assert!(ev
        .iter()
        .any(|e| matches!(e, ActorEvent::ZombieKnockedDown { .. })));

    // Step 5.1s -> Zombie stands up, becomes solid again, and heals to full 60 HP!
    let step_ev = actors.step(&world, &[], 5.1);
    assert!(step_ev
        .iter()
        .any(|e| matches!(e, ActorEvent::ZombieStoodUp { .. })));
    let z = actors.actor(zid).unwrap();
    assert!(z.solid);
    assert_eq!(z.health, 60);

    // Single hit `>= 60` gibs Zombie!
    ev.clear();
    actors.apply_damage(ActorDamageInput::new(zid, 60), &mut ev);
    assert!(!actors.actor(zid).unwrap().alive);
    assert!(actors.actor(zid).unwrap().gibbed);
}

#[test]
fn grunt_same_class_infighting_ogre_100pct_and_nightmare_refire() {
    let world = UnifiedWorld::new();
    let mut actors = ActorWorld::new();
    let grunt_spec = MonsterSpeciesSpec::lookup("monster_army", false, false, 0).unwrap();
    let ogre_spec = MonsterSpeciesSpec::lookup("monster_ogre", false, false, 0).unwrap();

    let g1 = EntityId(1);
    let g2 = EntityId(2);
    let ogre = EntityId(3);
    actors.add_actor(UnifiedActor::spawn_monster(
        g1,
        grunt_spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        3, // Nightmare!
        0,
    ));
    actors.add_actor(UnifiedActor::spawn_monster(
        g2,
        grunt_spec,
        vec3(100.0, 0.0, 0.0),
        vec3(0.0, 180.0, 0.0),
        1,
        0,
    ));
    actors.add_actor(UnifiedActor::spawn_monster(
        ogre,
        ogre_spec,
        vec3(0.0, 200.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        1,
        0,
    ));

    // Grunt-vs-Grunt same-class infighting IS allowed (`army` exception)!
    let mut ev = Vec::new();
    actors.apply_damage(
        ActorDamageInput {
            attacker_id: Some(g2),
            ..ActorDamageInput::new(g1, 4)
        },
        &mut ev,
    );
    assert_eq!(actors.actor(g1).unwrap().target, Some(g2));

    // Ogre at 400u with LOS fires with 100% probability (`OgreCheckAttack`)
    let player = ParticipantSnapshot {
        id: EntityId(99),
        faction: FactionId::PLAYER,
        owner: None,
        origin: vec3(400.0, 200.0, 0.0),
        view_ofs_z: 22.0,
        alive: true,
        invisible: false,
        carrying_flag: false,
        recently_fired: false,
    };
    let _ = actors.step(&world, &[player], 0.1);
    // Advance past Ogre's 0.3s windup -> volley fires!
    let ev2 = actors.step(&world, &[player], 0.35);
    assert!(ev2
        .iter()
        .any(|e| matches!(e, ActorEvent::VolleyShotFired { actor, .. } if *actor == ogre)));
}

#[test]
fn chthon_electrode_window_boss_killable_and_shub_finale_parity() {
    let world = UnifiedWorld::new();
    let mut actors = ActorWorld::new();

    // Classic Chthon (spawnflags = 0): immune to normal weapons, dies to 1.0s electrode window
    let c_classic = EntityId(20);
    let classic_spec = MonsterSpeciesSpec::lookup("monster_boss", false, false, 0).unwrap();
    actors.add_actor(UnifiedActor::spawn_monster(
        c_classic,
        classic_spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        0, // Easy: 1 shock kills!
        0,
    ));

    let mut ev = Vec::new();
    assert_eq!(
        actors.apply_damage(ActorDamageInput::new(c_classic, 500), &mut ev),
        0
    );
    // First electrode arms 1.0s window; second electrode at +0.5s shocks & kills!
    assert!(!actors.trigger_chthon_electrode(c_classic, &mut ev));
    actors.sim_time += 0.5;
    assert!(actors.trigger_chthon_electrode(c_classic, &mut ev));
    assert!(!actors.actor(c_classic).unwrap().alive);

    // MG1/MG3 `BOSS_KILLABLE` Chthon (`spawnflags = 2`): takes damage from ALL weapons!
    let c_killable = EntityId(21);
    let kill_spec = MonsterSpeciesSpec::lookup("monster_boss", true, false, 2).unwrap();
    actors.add_actor(UnifiedActor::spawn_monster(
        c_killable,
        kill_spec,
        vec3(300.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        1,
        2,
    ));
    let dealt = actors.apply_damage(
        ActorDamageInput {
            hit_point: vec3(300.0, 0.0, 0.0),
            ..ActorDamageInput::new(c_killable, 100)
        },
        &mut ev,
    );
    assert_eq!(dealt, 100);
    assert_eq!(actors.actor(c_killable).unwrap().health, 3900);

    // Shub-Niggurath: `< 40000` resets HP; `>= 40000` telefrag triggers t=0 intermission snap,
    // overwrites `lightstyle_patterns[0]` (preserving length!), and emits 27 3D gib burst!
    let shub = EntityId(22);
    let shub_spec = MonsterSpeciesSpec::lookup("monster_oldone", false, false, 0).unwrap();
    actors.add_actor(UnifiedActor::spawn_monster(
        shub,
        shub_spec,
        vec3(600.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        1,
        0,
    ));
    let initial_ls_len = actors.lightstyle_patterns.len();
    actors.apply_damage(
        ActorDamageInput {
            hit_point: vec3(600.0, 0.0, 0.0),
            ..ActorDamageInput::new(shub, 500)
        },
        &mut ev,
    );
    assert_eq!(actors.actor(shub).unwrap().health, 40_000);

    ev.clear();
    actors.apply_damage(
        ActorDamageInput {
            dflags: DamageFlags::TELEFRAG,
            hit_point: vec3(600.0, 0.0, 0.0),
            ..ActorDamageInput::new(shub, 50_000)
        },
        &mut ev,
    );
    assert!(ev
        .iter()
        .any(|e| matches!(e, ActorEvent::ShubIntermissionSnap { actor } if *actor == shub)));

    let mut gib_count = 0usize;
    let mut light_updates: Vec<&'static str> = Vec::new();
    for _ in 0..55 {
        let step_ev = actors.step(&world, &[], 0.1);
        for e in step_ev {
            match e {
                ActorEvent::ShubLightstyleUpdate { pattern, .. } => {
                    light_updates.push(pattern);
                }
                ActorEvent::ShubGibBurstAndFinale { gib_origins, .. } => {
                    gib_count = gib_origins.len();
                }
                _ => {}
            }
        }
    }
    assert_eq!(gib_count, 27);
    // 3 loops * 15 frames (45) + 4 tail frames ("g","c","b","a") + 1 finale_4 restore ("m") = 50!
    assert_eq!(light_updates.len(), 50);
    assert_eq!(light_updates[45..49], ["g", "c", "b", "a"]);
    assert_eq!(light_updates[49], "m");
    assert_eq!(actors.lightstyle_patterns.len(), initial_ls_len); // NEVER `.insert(0, ...)`!
    assert_eq!(actors.lightstyle_patterns[0], "m"); // Restored to `"m"` on `finale_4`!
}

// ===========================================================================
// 3. Q2 MONSTERS: PRE-LOCKED `pos1` RAILGUN, 3000 HP JORG + 0-DMG BOSSEXPLODE,
//    CLASSIC BERSERK/BRAIN, BLOODY SKIN, POWER SCREEN CONE, ZERO FAKE DROPS
// ===========================================================================

#[test]
fn q2_prelocked_railgun_jorg_classic_vs_rerelease_and_zero_fake_drops() {
    let world = UnifiedWorld::new();
    let mut actors = ActorWorld::new();

    // Gladiator locks `pos1` 0.3s prior and fires at SAVED `pos1` even after player strafes away!
    let glad = EntityId(30);
    let glad_spec = MonsterSpeciesSpec::lookup("monster_gladiator", false, false, 0).unwrap();
    assert_eq!(glad_spec.perception.melee_distance, 80.0);
    actors.add_actor(UnifiedActor::spawn_monster(
        glad,
        glad_spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        2,
        0,
    ));

    let mut player = ParticipantSnapshot {
        id: EntityId(99),
        faction: FactionId::PLAYER,
        owner: None,
        origin: vec3(300.0, 0.0, 0.0),
        view_ofs_z: 22.0,
        alive: true,
        invisible: false,
        carrying_flag: false,
        recently_fired: false,
    };

    let mut locked_pos = None;
    for _ in 0..40 {
        let step_ev = actors.step(&world, &[player], 0.05);
        for e in step_ev {
            if let ActorEvent::PreLockRailLocked { locked_pos1, .. } = e {
                locked_pos = Some(locked_pos1);
            }
        }
        if locked_pos.is_some() {
            break;
        }
    }
    let saved_pos1 = locked_pos.expect("gladiator should lock pos1");
    assert_eq!(saved_pos1, vec3(300.0, 0.0, 22.0));

    // Player dodges far to the side BEFORE the 0.3s fire frame!
    player.origin = vec3(300.0, 200.0, 0.0);
    let mut fired_pos = None;
    for _ in 0..10 {
        let step_ev = actors.step(&world, &[player], 0.05);
        for e in step_ev {
            if let ActorEvent::PreLockRailFired { locked_pos1, .. } = e {
                fired_pos = Some(locked_pos1);
            }
        }
    }
    // Railgun fired at the PRE-LOCKED position (dodgeable!), NOT player's live y=200!
    assert_eq!(fired_pos, Some(saved_pos1));

    // Classic Jorg (3000 HP) vs Rerelease Jorg (8000 HP) + 0-damage BossExplode AFTER 5.0s death anim
    let jorg_classic = MonsterSpeciesSpec::lookup("monster_jorg", false, false, 0).unwrap();
    let jorg_rr = MonsterSpeciesSpec::lookup("monster_jorg", true, false, 0).unwrap();
    assert_eq!(jorg_classic.max_health, 3000);
    assert_eq!(jorg_rr.max_health, 8000);

    let jid = EntityId(31);
    actors.add_actor(UnifiedActor::spawn_monster(
        jid,
        jorg_classic,
        vec3(0.0, 400.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        1,
        0,
    ));
    let mut ev = Vec::new();
    // Exact `m_soldier.c:414`: bloody skin swap triggers strictly at `health < max_health / 2`!
    actors.apply_damage(
        ActorDamageInput {
            hit_point: vec3(0.0, 400.0, 0.0),
            ..ActorDamageInput::new(jid, 1500) // health == 1500 == max_health / 2 -> still skin 0!
        },
        &mut ev,
    );
    assert_eq!(actors.actor(jid).unwrap().skin, 0);
    actors.apply_damage(
        ActorDamageInput {
            hit_point: vec3(0.0, 400.0, 0.0),
            ..ActorDamageInput::new(jid, 1) // health == 1499 < 1500 -> bloody skin 1!
        },
        &mut ev,
    );
    assert_eq!(actors.actor(jid).unwrap().skin, 1);

    // Kill Jorg -> zero fake ammo drop, NO explosion at t=0, visual-only 0-dmg explosion AFTER 5.0s!
    ev.clear();
    actors.apply_damage(
        ActorDamageInput {
            hit_point: vec3(0.0, 400.0, 0.0),
            ..ActorDamageInput::new(jid, 1499)
        },
        &mut ev,
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        ActorEvent::Died {
            drop_item: None,
            ..
        }
    )));
    assert!(!ev
        .iter()
        .any(|e| matches!(e, ActorEvent::DeathExplosion { .. })));

    let mid_ev = actors.step(&world, &[], 2.5);
    assert!(!mid_ev
        .iter()
        .any(|e| matches!(e, ActorEvent::DeathExplosion { .. })));
    let end_ev = actors.step(&world, &[], 2.6);
    assert!(end_ev.iter().any(|e| matches!(
        e,
        ActorEvent::DeathExplosion {
            actor,
            damage,
            visual_only: true,
            ..
        } if *actor == jid && *damage == 0.0
    )));

    // Classic melee-only Berserk & Classic baseq2 Brain (no lasers) vs Rerelease/Xatrix
    let berserk_classic = MonsterSpeciesSpec::lookup("monster_berserk", false, false, 0).unwrap();
    let berserk_rr = MonsterSpeciesSpec::lookup("monster_berserk", true, false, 0).unwrap();
    assert!(matches!(
        berserk_classic.special,
        BossSpecialSpec::BerserkSlam { enabled: false, .. }
    ));
    assert!(matches!(
        berserk_rr.special,
        BossSpecialSpec::BerserkSlam { enabled: true, .. }
    ));

    let brain_classic = MonsterSpeciesSpec::lookup("monster_brain", false, false, 0).unwrap();
    let brain_xatrix = MonsterSpeciesSpec::lookup("monster_brain", false, true, 0).unwrap();
    assert!(brain_classic.volley.is_none());
    assert!(brain_xatrix.volley.is_some());
    assert_eq!(brain_classic.power_armor.kind, PowerArmorKind::Screen);

    // Non-combat `monster_boss3_stand` and friendly `misc_insane` excluded from total_monsters
    let b3 = MonsterSpeciesSpec::lookup("monster_boss3_stand", false, false, 0).unwrap();
    let insane = MonsterSpeciesSpec::lookup("misc_insane", false, false, 0).unwrap();
    assert!(!b3.counts_in_total_monsters);
    assert!(!insane.counts_in_total_monsters);

    // Q2R `monster_guncmdr` 1.25 scale & Xatrix `monster_gladb` 800 HP + 400 Shield
    let guncmdr = MonsterSpeciesSpec::lookup("monster_guncmdr", true, true, 0).unwrap();
    assert_eq!(guncmdr.model_scale, 1.25);
    let gladb = MonsterSpeciesSpec::lookup("monster_gladb", false, true, 0).unwrap();
    assert_eq!(gladb.max_health, 800);
    assert_eq!(gladb.power_armor.kind, PowerArmorKind::Shield);
    assert_eq!(gladb.power_armor.cells, 400);
}

// ===========================================================================
// 4. MOVERS: KEY DOORS (`wait=-1`, `worldtype`, AREA PORTALS), SECRET DOOR
//    SHOOT-ONLY, `func_train_find`, HIPNOTIC PIVOT, `func_object` DROP
// ===========================================================================

#[test]
fn movers_key_doors_secret_shoot_only_train_snap_hipnotic_and_func_object() {
    let mut world = UnifiedWorld::new();
    world.set_area_count(2);
    let portal_id = world.add_area_portal(0, 1, false);
    assert!(!world.areas_connected(0, 1));

    // Floor brush at z = -16..0 for `func_object` landing test
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-500.0, -500.0, -16.0),
        vec3(500.0, 500.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    let mut movers = MoverSystem::new();

    // 1. Key door (`worldtype = 2` Base -> keycard) with area portal hook
    let door_id = EntityId(100);
    let mut door_sm = InlineSubmodel::new(
        0,
        door_id,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    door_sm.add_brush(PlanarBrush::from_aabb(
        vec3(0.0, 0.0, 0.0),
        vec3(16.0, 64.0, 96.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let door_sm_id = world.add_submodel(door_sm);
    let mut door_spec = default_mover_spec(100.0, 3.0);
    door_spec.area_portal = Some(portal_id);
    movers.add(
        MoverEntity {
            id: door_id,
            submodel_id: door_sm_id,
            targetname: None,
            target: None,
            message: None,
            spec: door_spec,
            pusher_profile: PusherProfile::default(),
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::LinearDoor {
                phase: LinearPhase::Bottom,
                pos_closed: vec3(0.0, 0.0, 0.0),
                pos_open: vec3(0.0, 0.0, 88.0),
                wait_timer: 0.0,
                start_open: false,
                toggle: false,
                no_monster: false,
                dont_link: false,
                link_group: Some(1),
                required_key_mask: 1,
                key_is_gold: false,
                consume_key_on_unlock: true,
                world_key_style: WorldKeyStyle::from_worldtype(2),
                health: 0,
                max_health: 0,
            },
        },
        &mut world,
    );
    // Key doors force `wait = -1.0`!
    assert_eq!(movers.mover(door_id).unwrap().spec.wait_secs, -1.0);

    let mut keys = 0u32;
    let mut ev = Vec::new();
    assert!(!movers.touch_mover(door_id, false, &mut keys, &mut world, &mut ev));
    assert!(ev.iter().any(|e| matches!(
        e,
        MoverEvent::DoorLocked {
            message: "You need the silver keycard",
            sound: "doors/basetry.wav",
            ..
        }
    )));

    keys = 1;
    ev.clear();
    assert!(movers.touch_mover(door_id, false, &mut keys, &mut world, &mut ev));
    assert_eq!(keys, 0); // Consumed in Q1 SP!
    assert!(world.areas_connected(0, 1)); // Area portal opened!
    assert!(ev.iter().any(|e| matches!(
        e,
        MoverEvent::DoorUnlocked {
            sound: "doors/baseuse.wav",
            ..
        }
    )));

    // 2. Secret door: NEVER opens on walk-up touch; opens ONLY when shot!
    let sec_id = EntityId(101);
    let mut sec_sm = InlineSubmodel::new(
        0,
        sec_id,
        vec3(200.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    sec_sm.add_brush(PlanarBrush::from_aabb(
        vec3(0.0, 0.0, 0.0),
        vec3(32.0, 64.0, 64.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let sec_sm_id = world.add_submodel(sec_sm);
    movers.add(
        MoverEntity {
            id: sec_id,
            submodel_id: sec_sm_id,
            targetname: None,
            target: None,
            message: Some("This door is sealed".to_string()),
            spec: default_mover_spec(50.0, 5.0),
            pusher_profile: PusherProfile::default(),
            origin: vec3(200.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::SecretDoor(SecretDoorState::from_q1_spawnflags(
                vec3(200.0, 0.0, 0.0),
                vec3(1.0, 0.0, 0.0),
                vec3(0.0, 1.0, 0.0),
                32.0,
                64.0,
                0,
                false,
            )),
        },
        &mut world,
    );
    assert!(!movers.touch_mover(sec_id, false, &mut keys, &mut world, &mut ev));
    assert!(movers.damage_mover(sec_id, 10, &mut world, &mut ev));

    // 3. `func_train` snaps immediately to `first_stop.origin - local_mins` (`func_train_find`)!
    let train_id = EntityId(102);
    let mut train_sm = InlineSubmodel::new(
        0,
        train_id,
        vec3(-999.0, -999.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    train_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-16.0, -16.0, 0.0),
        vec3(16.0, 16.0, 16.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let train_sm_id = world.add_submodel(train_sm);
    movers.add(
        MoverEntity {
            id: train_id,
            submodel_id: train_sm_id,
            targetname: None,
            target: None,
            message: None,
            spec: default_mover_spec(100.0, 0.0),
            pusher_profile: PusherProfile::default(),
            origin: vec3(-999.0, -999.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::Train {
                stops: vec![
                    PathCorner {
                        name: "p1".to_string(),
                        origin: vec3(100.0, 100.0, 0.0),
                        next: Some("p2".to_string()),
                        pathtarget: None,
                        wait_secs: 0.0,
                        speed: None,
                        rotate_deg_per_sec: None,
                        teleport: false,
                    },
                    PathCorner {
                        name: "p2".to_string(),
                        origin: vec3(200.0, 100.0, 0.0),
                        next: Some("p1".to_string()),
                        pathtarget: Some("arrived_p2".to_string()),
                        wait_secs: -1.0,
                        speed: None,
                        rotate_deg_per_sec: None,
                        teleport: false,
                    },
                ],
                current_stop: 0,
                active: false,
                initialized_snap: false,
                wait_timer: 0.0,
                toggle_use: false,
                block_stops: false,
                local_mins: vec3(-16.0, -16.0, 0.0),
            },
        },
        &mut world,
    );
    movers.init_trains(&mut world);
    assert_eq!(
        movers.mover(train_id).unwrap().origin,
        vec3(116.0, 116.0, 0.0)
    );

    // 4. `func_object` falls under gravity when released!
    let obj_id = EntityId(103);
    let mut obj_sm = InlineSubmodel::new(
        0,
        obj_id,
        vec3(-200.0, 0.0, 120.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    obj_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-16.0, -16.0, 0.0),
        vec3(16.0, 16.0, 32.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let obj_sm_id = world.add_submodel(obj_sm);
    movers.add(
        MoverEntity {
            id: obj_id,
            submodel_id: obj_sm_id,
            targetname: Some("drop_crate".to_string()),
            target: None,
            message: None,
            spec: MoverSpec {
                crush_damage: 100.0,
                ..default_mover_spec(0.0, 0.0)
            },
            pusher_profile: PusherProfile::default(),
            origin: vec3(-200.0, 0.0, 120.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::FallingObject {
                released: false,
                release_delay: 0.0,
                gravity: 800.0,
                velocity: vec3(0.0, 0.0, 0.0),
                landed: false,
                trigger_spawn: false,
            },
        },
        &mut world,
    );
    movers.use_by_targetname("drop_crate", &mut world, &mut ev);
    let mut riders: Vec<PusherRider> = Vec::new();
    for _ in 0..15 {
        movers.step(&mut world, &mut riders, 0.05);
    }
    assert!(movers.mover(obj_id).unwrap().origin.z < 50.0);

    // 5. Q1 `func_wall` toggles `alt_frame = 1 - alt_frame`
    let wall_id = EntityId(104);
    let wall_sm_id = world.add_submodel(InlineSubmodel::new(
        0,
        wall_id,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    ));
    movers.add(
        MoverEntity {
            id: wall_id,
            submodel_id: wall_sm_id,
            targetname: Some("q1_wall".to_string()),
            target: None,
            message: None,
            spec: default_mover_spec(0.0, 0.0),
            pusher_profile: PusherProfile::default(),
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::Wall {
                mode: WallToggleMode::ToggleTextureFrame,
                alt_frame: 0,
            },
        },
        &mut world,
    );
    movers.use_by_targetname("q1_wall", &mut world, &mut ev);
    assert!(matches!(
        movers.mover(wall_id).unwrap().kind,
        MoverKind::Wall { alt_frame: 1, .. }
    ));
}

// ===========================================================================
// 5. TRIGGERS, TARGETS, BREAKABLES, HUB PERSISTENCE & CORPSE QUEUE
// ===========================================================================

#[test]
fn triggers_teleports_breakables_changelevel_and_corpse_queue_parity() {
    let mut tw = TriggerWorld::new("base1");

    // 1. `target_changelevel` `map$spawnpoint`, `*` new-unit wipe, `& 0xff` crosslevel_flags!
    tw.hub.set_crosslevel_bits(0x0000_0505); // Upper difficulty bits `0x500` MUST be masked out!
    assert_eq!(tw.hub.crosslevel_flags, 0x05);
    assert!(tw.hub.matches_crosslevel_bits(0x0000_0F05));

    let p1 = parse_changelevel_target("base1", "base2$base1");
    assert_eq!(p1.map, "base2");
    assert_eq!(p1.spawnpoint, "base1");
    assert!(!p1.clear_crosslevel_unit);

    let p2 = tw.hub.apply_changelevel("*bunk1$start");
    assert_eq!(p2.map, "bunk1");
    assert_eq!(p2.spawnpoint, "start");
    assert!(p2.clear_crosslevel_unit);
    assert_eq!(tw.hub.crosslevel_flags, 0); // Wiped on `*` new unit!

    // 2. Q1 `300`, Q2 `0`, Q3 `400` teleporters + `trigger_monsterjump` monsters-only
    tw.add_trigger(TriggerEntity {
        id: EntityId(201),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(-16.0, -16.0, 0.0),
            max: vec3(16.0, 16.0, 64.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Teleport {
            dest_origin: vec3(100.0, 0.0, 0.0),
            dest_angles: vec3(0.0, 0.0, 0.0),
            player_only: false,
            exit_mode: TeleportExitMode::ForwardSpeed {
                speed: 300.0,
                dest_z_offset: 27.0,
                targeted_pulse_secs: None,
            },
            pulse_until: None,
        },
    });
    tw.add_trigger(TriggerEntity {
        id: EntityId(202),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(200.0, -16.0, 0.0),
            max: vec3(232.0, 16.0, 64.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Teleport {
            dest_origin: vec3(300.0, 0.0, 0.0),
            dest_angles: vec3(0.0, 0.0, 0.0),
            player_only: false,
            exit_mode: TeleportExitMode::ZeroVelocity {
                dest_z_offset: 10.0,
                spawn_dmspot: true,
                pm_time_ms: 160,
            },
            pulse_until: None,
        },
    });
    tw.add_trigger(TriggerEntity {
        id: EntityId(203),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(400.0, -16.0, 0.0),
            max: vec3(432.0, 16.0, 64.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Teleport {
            dest_origin: vec3(500.0, 0.0, 0.0),
            dest_angles: vec3(0.0, 0.0, 0.0),
            player_only: false,
            exit_mode: TeleportExitMode::Forward3DTelefrag {
                speed: 400.0,
                dest_z_offset: 1.0,
                knockback_ms: 160,
            },
            pulse_until: None,
        },
    });
    tw.add_trigger(TriggerEntity {
        id: EntityId(204),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(600.0, -16.0, 0.0),
            max: vec3(632.0, 16.0, 64.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::MonsterJump {
            movedir: vec3(1.0, 0.0, 0.0),
            speed: 200.0,
            height: 200.0,
        },
    });

    let mut occs = vec![
        TriggerOccupant {
            id: EntityId(1),
            origin: vec3(0.0, 0.0, 10.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        TriggerOccupant {
            id: EntityId(2),
            origin: vec3(210.0, 0.0, 10.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(150.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        TriggerOccupant {
            id: EntityId(3),
            origin: vec3(410.0, 0.0, 10.0),
            mins: vec3(-15.0, -15.0, -24.0),
            maxs: vec3(15.0, 15.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        TriggerOccupant {
            id: EntityId(4),
            origin: vec3(610.0, 0.0, 10.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true, // Player MUST NOT be launched by `trigger_monsterjump`!
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        TriggerOccupant {
            id: EntityId(5),
            origin: vec3(615.0, 0.0, 10.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: false,
            is_monster: true, // Walking monster IS launched by `trigger_monsterjump`!
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
    ];
    let _ = tw.step(&mut occs, 0.1);
    assert!((occs[0].velocity.x - 300.0).abs() < 0.01); // Q1 = 300
    assert_eq!(occs[1].velocity, vec3(0.0, 0.0, 0.0)); // Q2 = 0
    assert!((occs[2].velocity.x - 400.0).abs() < 0.01); // Q3 = 400
    assert_eq!(occs[3].velocity, vec3(0.0, 0.0, 0.0)); // Player unaffected by monsterjump
    assert_eq!(occs[4].velocity, vec3(200.0, 0.0, 200.0)); // Monster launched!

    // 3. `misc_explobox` (`10` HP Q2, `150` dmg, `0.2s` delay) & `func_explosive` (`0` default dmg!)
    let barrel = BreakableEntity::q2_explobox(EntityId(210), vec3(0.0, 0.0, 0.0), None, None);
    assert_eq!(barrel.health, 10);
    assert_eq!(barrel.explosion_damage, 150.0);
    let glass = BreakableEntity::q2_func_explosive(
        EntityId(211),
        vec3(50.0, 0.0, 0.0),
        Bounds {
            min: vec3(-8.0, -8.0, 0.0),
            max: vec3(8.0, 8.0, 32.0),
        },
        None,
        0,
        None,
        None,
    );
    assert_eq!(glass.explosion_damage, 0.0); // Glass window is NOT a 100-dmg bomb!
    tw.add_breakable(barrel);
    tw.add_breakable(glass);

    let mut bev = Vec::new();
    tw.damage_breakable(EntityId(210), 10, &mut bev);
    assert!(bev.is_empty()); // 0.2s chain delay!
    let delayed = tw.step(&mut [], 0.25);
    assert!(delayed.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::BreakableExploded {
            breakable,
            damage,
            ..
        } if *breakable == EntityId(210) && *damage == 150.0
    )));

    // 4. Q1 `trigger_counter` exact message: `>= 4` -> "There are more to go..."
    tw.add_trigger(TriggerEntity {
        id: EntityId(212),
        targetname: Some("cnt".to_string()),
        target: Some("goal1".to_string()),
        killtarget: None,
        message: None,
        bounds: Bounds::default(),
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Counter {
            remaining: 5,
            style: CounterMessageStyle::ClassicQ1,
        },
    });
    tw.add_target(TargetEntity {
        id: EntityId(213),
        targetname: "goal1".to_string(),
        target: None,
        killtarget: None,
        message: None,
        origin: vec3(0.0, 0.0, 0.0),
        kind: TargetKind::Goal {
            sound: "misc/secret.wav".to_string(),
            completed: false,
        },
    });
    let mut cev = Vec::new();
    tw.activate_targetname("cnt", None, &mut cev);
    assert!(cev.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::Message { text, .. } if text == "There are more to go..."
    )));

    // 5. Q3 midpoint jumppad velocity (no `max(64)` clamp) & `BODY_QUEUE_SIZE = 8` + `-40` corpse gib
    let pad_vel = compute_jumppad_velocity(
        Bounds {
            min: vec3(-32.0, -32.0, 0.0),
            max: vec3(32.0, 32.0, 16.0),
        },
        vec3(200.0, 0.0, 32.0), // height = 32 - 8 = 24 (< 64, NOT clamped to 64!)
        800.0,
    );
    let expected_t = (24.0_f32 / 400.0).sqrt();
    assert!((pad_vel.z - expected_t * 800.0).abs() < 0.1);

    let mut queue = CorpseQueue::new(BODY_QUEUE_SIZE, Q3_GIB_HEALTH, true);
    for i in 1..=10 {
        queue.push_corpse(EntityId(500 + i), vec3(0.0, 0.0, 0.0), 0);
    }
    assert_eq!(queue.len(), BODY_QUEUE_SIZE);
    let sound = queue.damage_corpse(EntityId(510), 40, 1); // `-40 <= -40` inclusive gib!
    assert_eq!(sound, Some("sound/player/gibimp2.wav"));
}

// ===========================================================================
// 6. ALL GAME MODES: TOURNEY `SPECTATOR_SCOREBOARD == 3`, OBELISK `2500`+`15/s`,
//    HARVESTER, TAG, DEATHBALL, LMCTF, THREEWAVE, ONE-FLAG, HORDE
// ===========================================================================

#[test]
fn mode_controllers_tourney_obelisk_harvester_lmctf_tag_and_deathball() {
    assert_eq!(SPECTATOR_SCOREBOARD, 3);
    assert_eq!(OBELISK_DEFAULT_HEALTH, 2500);

    // Tourney 1v1 queue rotation
    let mut tourney = ObjectivePipeline::new();
    tourney.add(Tourney1v1Controller::new(1));
    let _ = tourney.dispatch(&ModeEvent::PlayerJoined {
        player: EntityId(1),
        team: TeamSide::Neutral,
    });
    let _ = tourney.dispatch(&ModeEvent::PlayerJoined {
        player: EntityId(2),
        team: TeamSide::Neutral,
    });
    let j3 = tourney.dispatch(&ModeEvent::PlayerJoined {
        player: EntityId(3),
        team: TeamSide::Neutral,
    });
    assert!(j3.iter().any(|d| matches!(
        d,
        ModeDirective::SetSpectatorState {
            player,
            spectator_state: 3
        } if *player == EntityId(3)
    )));
    // Player 1 beats Player 2 -> Player 2 moves to SPECTATOR_SCOREBOARD (3), Player 3 promoted!
    let k = tourney.dispatch(&ModeEvent::Kill {
        attacker: Some(EntityId(1)),
        victim: EntityId(2),
        victim_team: TeamSide::Neutral,
        attacker_team: TeamSide::Neutral,
        victim_is_monster: false,
    });
    assert!(k.iter().any(|d| matches!(
        d,
        ModeDirective::SetSpectatorState {
            player,
            spectator_state: 3
        } if *player == EntityId(2)
    )));
    assert!(k.iter().any(|d| matches!(
        d,
        ModeDirective::SetSpectatorState {
            player,
            spectator_state: 0
        } if *player == EntityId(3)
    )));

    // Obelisk 2500 HP + 15/s regen + destruction scoring
    let mut ob = ObeliskController::default();
    let mut out = Vec::new();
    use quake_engine::modes::ObjectiveController;
    ob.on_event(
        &ModeEvent::ObeliskDamaged {
            obelisk_team: TeamSide::Red,
            attacker: EntityId(1),
            attacker_team: TeamSide::Blue,
            damage: 500,
        },
        0.0,
        &mut out,
    );
    assert_eq!(ob.red_health, 2000);
    ob.tick(2.0, 2.0, &mut out); // +30 HP regen (15/s * 2s)
    assert_eq!(ob.red_health, 2030);
    ob.on_event(
        &ModeEvent::ObeliskDamaged {
            obelisk_team: TeamSide::Red,
            attacker: EntityId(1),
            attacker_team: TeamSide::Blue,
            damage: 2500,
        },
        2.0,
        &mut out,
    );
    assert_eq!(ob.blue_score, 1);
    assert!(out
        .iter()
        .any(|d| matches!(d, ModeDirective::ObeliskDestroyed { .. })));

    // Harvester skull generator + deposit
    let mut harv = ObjectivePipeline::new();
    harv.add(HarvesterController::default());
    harv.dispatch(&ModeEvent::Kill {
        attacker: Some(EntityId(1)),
        victim: EntityId(2),
        victim_team: TeamSide::Blue,
        attacker_team: TeamSide::Red,
        victim_is_monster: false,
    });
    harv.dispatch(&ModeEvent::SkullPickedUp {
        player: EntityId(1),
        player_team: TeamSide::Red,
        skull_team: TeamSide::Blue,
    });
    let dep = harv.dispatch(&ModeEvent::SkullDeposited {
        player: EntityId(1),
        player_team: TeamSide::Red,
    });
    assert!(dep.iter().any(|d| matches!(
        d,
        ModeDirective::AwardTeamScore {
            team: TeamSide::Red,
            delta: 1,
            reason: "harvester_deposit"
        }
    )));

    // LMCTF shootout + vote + radio, HunterTag, Deathball, OneFlag, Threewave, Campaign, FFA
    let mut lm = LmctfController::new(5);
    let mut lout = Vec::new();
    lm.start_shootout(120.0, 10.0, &mut lout);
    assert!(lout
        .iter()
        .any(|d| matches!(d, ModeDirective::EquipRailgunShootout)));
    lm.start_vote("q2ctf2", 2, 10.0);
    lm.on_event(
        &ModeEvent::VoteCast {
            voter: EntityId(1),
            yes: true,
        },
        11.0,
        &mut lout,
    );
    lm.on_event(
        &ModeEvent::VoteCast {
            voter: EntityId(2),
            yes: true,
        },
        11.5,
        &mut lout,
    );
    assert!(lout
        .iter()
        .any(|d| matches!(d, ModeDirective::VoteResolved { passed: true, .. })));

    let mut extra = ObjectivePipeline::new();
    extra.add(CampaignController::default());
    extra.add(DeathmatchFfaController::new(20, 600.0));
    extra.add(OneFlagCtfController::new(5, 30.0));
    extra.add(ThreewaveCtfController::new(5));
    extra.add(HunterTagController::default());
    extra.add(DeathballController::default());
    let d_ball = extra.dispatch(&ModeEvent::BallScored {
        scorer: EntityId(1),
        scoring_team: TeamSide::Blue,
    });
    assert!(d_ball.iter().any(|d| matches!(
        d,
        ModeDirective::AwardTeamScore {
            reason: "deathball_goal",
            ..
        }
    )));
}

// ===========================================================================
// 7. SIMULTANEOUS COEXISTENCE: ONE WORLD + ONE TICK RUNNING Q1 ZOMBIE +
//    Q2 GLADIATOR + CHARMED ALLY + KEX .nav BOT + Q3 AAS BOT + HIPNOTIC
//    ROTATING MOVER + Q2 `func_object` + Q3 JUMPPAD + COOP + CTF + HORDE!
// ===========================================================================

#[test]
fn simultaneous_coexistence_single_world_and_single_tick() {
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-1000.0, -1000.0, -32.0),
        vec3(1000.0, 1000.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    // --- 1. Unified ActorWorld: Q1 Zombie + Q2 Gladiator + Charmed Ally + KEX .nav Bot + Q3 Bot ---
    let mut actors = ActorWorld::new();
    let player_id = EntityId(1);
    let zombie_id = EntityId(10);
    let gladiator_id = EntityId(11);
    let charmed_id = EntityId(12);
    let kex_bot_id = EntityId(13);
    let q3_bot_id = EntityId(14);

    actors.add_actor(UnifiedActor::spawn_monster(
        zombie_id,
        MonsterSpeciesSpec::lookup("monster_zombie", false, false, 0).unwrap(),
        vec3(100.0, 0.0, 24.0),
        vec3(0.0, 180.0, 0.0),
        1,
        0,
    ));
    actors.add_actor(UnifiedActor::spawn_monster(
        gladiator_id,
        MonsterSpeciesSpec::lookup("monster_gladiator", false, false, 0).unwrap(),
        vec3(250.0, 0.0, 24.0),
        vec3(0.0, 180.0, 0.0),
        2,
        0,
    ));
    actors.add_actor(UnifiedActor::spawn_charmed_ally(
        charmed_id,
        player_id,
        MonsterSpeciesSpec::lookup("monster_ogre", false, false, 0).unwrap(),
        vec3(-40.0, 0.0, 24.0),
        vec3(0.0, 0.0, 0.0),
        1,
        Some(60.0),
    ));
    let kex_nav = KexNavigationAsset {
        kind: KexKind::Nav2,
        source: "hybrid_arena.nav".to_string(),
        version: 18,
        heuristic: 1.0,
        nodes: vec![
            KexNode {
                flags: 0,
                first_link: 0,
                link_count: 1,
                radius: 32,
                origin: vec3(-100.0, 200.0, 24.0),
            },
            KexNode {
                flags: 0,
                first_link: 0,
                link_count: 0,
                radius: 32,
                origin: vec3(100.0, 200.0, 24.0),
            },
        ],
        links: vec![KexLink {
            target: 1,
            travel_type: 0,
            flags: 0,
            stored_flags: 0,
            traversal: None,
        }],
        traversals: Vec::new(),
        entities: Vec::new(),
    };
    actors.add_actor(UnifiedActor::spawn_kex_bot(
        kex_bot_id,
        FactionId::TEAM_RED,
        vec3(-100.0, 200.0, 24.0),
        vec3(0.0, 0.0, 0.0),
        Some(kex_nav),
    ));
    actors.add_actor(UnifiedActor::spawn_q3_bot(
        q3_bot_id,
        FactionId::TEAM_BLUE,
        "Sarge",
        vec3(200.0, 200.0, 24.0),
        vec3(0.0, 180.0, 0.0),
        4.0,
        true,
    ));

    // --- 2. Unified MoverSystem: Hipnotic Rotating Mover + Q2 `func_object` ---
    let mut movers = MoverSystem::new();
    let hip_id = EntityId(20);
    let mut hip_sm = InlineSubmodel::new(
        0,
        hip_id,
        vec3(0.0, -200.0, 16.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    hip_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-64.0, -64.0, -8.0),
        vec3(64.0, 64.0, 8.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let hip_sm_id = world.add_submodel(hip_sm);
    movers.add(
        MoverEntity {
            id: hip_id,
            submodel_id: hip_sm_id,
            targetname: None,
            target: None,
            message: None,
            spec: default_mover_spec(90.0, 0.0),
            pusher_profile: PusherProfile::default(),
            origin: vec3(0.0, -200.0, 16.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::HipnoticPivot {
                mode: HipnoticPivotMode::RotateEntity,
                pivot: vec3(0.0, 0.0, 0.0),
                base_angles: vec3(0.0, 0.0, 0.0),
                target_angles: vec3(0.0, 90.0, 0.0),
                duration_secs: 2.0,
                progress: 0.0,
                opening: true,
                active: true,
                movewall_visible: true,
                movewall_touch_damage: false,
                movewall_nonblocking: false,
                stops: Vec::new(),
                current_stop: 0,
            },
        },
        &mut world,
    );

    let falling_id = EntityId(21);
    let mut fall_sm = InlineSubmodel::new(
        0,
        falling_id,
        vec3(-300.0, -200.0, 200.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    fall_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-16.0, -16.0, 0.0),
        vec3(16.0, 16.0, 32.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let fall_sm_id = world.add_submodel(fall_sm);
    movers.add(
        MoverEntity {
            id: falling_id,
            submodel_id: fall_sm_id,
            targetname: None,
            target: None,
            message: None,
            spec: MoverSpec {
                crush_damage: 100.0,
                ..default_mover_spec(0.0, 0.0)
            },
            pusher_profile: PusherProfile::default(),
            origin: vec3(-300.0, -200.0, 200.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::FallingObject {
                released: true,
                release_delay: 0.0,
                gravity: 800.0,
                velocity: vec3(0.0, 0.0, 0.0),
                landed: false,
                trigger_spawn: false,
            },
        },
        &mut world,
    );

    // --- 3. Unified TriggerWorld: Q3 Parabolic Jump-Pad ---
    let mut triggers = TriggerWorld::new("hybrid_arena");
    triggers.add_trigger(TriggerEntity {
        id: EntityId(30),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(400.0, -32.0, 0.0),
            max: vec3(464.0, 32.0, 16.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Push(PushMode::ParabolicJumpPad {
            target_origin: vec3(600.0, 0.0, 256.0),
            gravity: 800.0,
            blocked_by_flight: true,
        }),
    });

    // --- 4. Composable ObjectivePipeline: Coop + TwoFlagCtf + Horde active simultaneously! ---
    let mut modes = ObjectivePipeline::new();
    modes.add(CoopController::default());
    modes.add(TwoFlagCtfController::new(3, 15.0));
    modes.add(HordeController::new(2));
    assert_eq!(
        modes.controller_ids(),
        vec!["coop", "two_flag_ctf", "horde"]
    );

    // --- Execute ONE unified tick across ALL 4 subsystems simultaneously! ---
    let player_snap = ParticipantSnapshot {
        id: player_id,
        faction: FactionId::PLAYER,
        owner: None,
        origin: vec3(0.0, 0.0, 24.0),
        view_ofs_z: 22.0,
        alive: true,
        invisible: false,
        carrying_flag: false,
        recently_fired: false,
    };
    let actor_events = actors.step(&world, &[player_snap], 0.1);

    let mut riders = vec![PusherRider {
        id: player_id,
        origin: vec3(32.0, -200.0, 48.0),
        angles: vec3(0.0, 0.0, 0.0),
        mins: vec3(-16.0, -16.0, -24.0),
        maxs: vec3(16.0, 16.0, 32.0),
        on_ground: true,
        ground_entity: Some(hip_id),
        is_walker: true,
        pushable: true,
        nonsolid_or_trigger: false,
    }];
    let _mover_events = movers.step(&mut world, &mut riders, 0.1);

    let mut pad_occupants = vec![TriggerOccupant {
        id: q3_bot_id,
        origin: vec3(432.0, 0.0, 24.0),
        mins: vec3(-15.0, -15.0, -24.0),
        maxs: vec3(15.0, 15.0, 32.0),
        velocity: vec3(0.0, 0.0, 0.0),
        on_ground: true,
        is_player: true,
        is_monster: false,
        is_flying_or_swimming: false,
        is_grenade: false,
        has_flight_powerup: false,
        immune_to_laser: false,
        alive: true,
    }];
    let trig_events = triggers.step(&mut pad_occupants, 0.1);
    let mode_tick_dirs = modes.step(0.1);

    // Verify EVERY system executed cleanly in the same tick:
    // 1) Actors: Q1 Zombie alerted, Q2 Gladiator alerted, Charmed Ogre targeted hostile monster (NOT player!), KEX & Q3 bots made decisions!
    assert_eq!(actors.actor(zombie_id).unwrap().target, Some(player_id));
    assert_eq!(actors.actor(gladiator_id).unwrap().target, Some(player_id));
    let charmed_target = actors.actor(charmed_id).unwrap().target;
    assert_ne!(charmed_target, Some(player_id));
    assert!(charmed_target.is_some());
    assert!(actor_events
        .iter()
        .any(|e| matches!(e, ActorEvent::BotDecision { actor, .. } if *actor == kex_bot_id)));
    assert!(actor_events
        .iter()
        .any(|e| matches!(e, ActorEvent::BotDecision { actor, .. } if *actor == q3_bot_id)));

    // 2) Movers: Hipnotic rotator rotated carried rider + Q2 `func_object` fell!
    assert!(riders[0].angles.y > 0.0);
    assert!(movers.mover(falling_id).unwrap().origin.z < 200.0);

    // 3) Triggers: Q3 jumppad launched Q3 bot upward toward z=256!
    assert!(pad_occupants[0].velocity.z > 400.0);
    assert!(trig_events.iter().any(
        |e| matches!(e, WorldTriggerEvent::Pushed { occupant, .. } if *occupant == q3_bot_id)
    ));

    // 4) Modes: Horde spawned Wave 1 while Coop & TwoFlagCtf also respond to live events in the SAME pipeline!
    assert!(mode_tick_dirs
        .iter()
        .any(|d| matches!(d, ModeDirective::SpawnHordeWave { wave_number: 1, .. })));
    let coop_kill_dirs = modes.dispatch(&ModeEvent::Kill {
        attacker: Some(player_id),
        victim: zombie_id,
        victim_team: TeamSide::Neutral,
        attacker_team: TeamSide::Red,
        victim_is_monster: true,
    });
    assert!(coop_kill_dirs.iter().any(|d| matches!(
        d,
        ModeDirective::AwardPlayerScore {
            reason: "coop_monster_kill",
            ..
        }
    )));
    let flag_dirs = modes.dispatch(&ModeEvent::FlagTouched {
        player: player_id,
        player_team: TeamSide::Red,
        flag_team: TeamSide::Blue,
    });
    assert!(flag_dirs.iter().any(|d| matches!(
        d,
        ModeDirective::FlagStateChanged {
            flag_team: TeamSide::Blue,
            status: FlagStatus::Carried(p),
        } if *p == player_id
    )));
}

// ===========================================================================
// 8. VERIFIER-W2 #41 PARITY REGRESSIONS: 16 Q2/XATRIX/ROGUE MONSTERS,
//    `target_laser`, Q1 MONSTER-ON-PLAYER TELEFRAG, DOOR TARGET/PORTAL TIMING
// ===========================================================================

#[test]
fn q2_xatrix_rogue_full_roster_16_species_parity() {
    let expected: &[(&str, i32, i32, f32)] = &[
        ("monster_gunner", 175, -70, 200.0),
        ("monster_infantry", 100, -40, 200.0),
        ("monster_parasite", 175, -50, 250.0),
        ("monster_flyer", 50, -40, 50.0),
        ("monster_hover", 240, -100, 150.0),
        ("monster_daedalus", 450, -100, 225.0),
        ("monster_medic", 300, -130, 400.0),
        ("monster_medic_commander", 600, -130, 600.0),
        ("monster_mutant", 300, -120, 300.0),
        ("monster_chick", 175, -70, 200.0),
        ("monster_chick_heat", 175, -70, 200.0),
        ("monster_tank", 750, -200, 500.0),
        ("monster_tank_commander", 1000, -225, 500.0),
        ("monster_floater", 200, -80, 300.0),
        ("monster_flipper", 50, -30, 100.0),
        ("monster_boss2", 2000, -200, 1000.0),
    ];

    for &(classname, hp, gib, mass) in expected {
        let spec = MonsterSpeciesSpec::lookup(classname, false, true, 0)
            .unwrap_or_else(|| panic!("missing species {classname}"));
        assert_eq!(spec.max_health, hp, "{classname} max_health");
        assert_eq!(spec.gib.gib_health, gib, "{classname} gib_health");
        assert_eq!(spec.mass, mass, "{classname} mass");
    }

    // Daedalus (`original/rogue/m_hover.c:748-752`): POWER_ARMOR_SCREEN (100 cells), Fly
    let daedalus = MonsterSpeciesSpec::lookup("monster_daedalus", false, true, 0).unwrap();
    assert_eq!(daedalus.power_armor.kind, PowerArmorKind::Screen);
    assert_eq!(daedalus.power_armor.cells, 100);
    assert_eq!(daedalus.locomotion, LocomotionKind::Fly);

    // Xatrix `monster_chick_heat` (`original/xatrix/m_chick.c:642,671`): skin 3 -> 2
    let chick_heat = MonsterSpeciesSpec::lookup("monster_chick_heat", false, true, 0).unwrap();
    assert_eq!(chick_heat.default_skin, 3);
    assert!(matches!(
        chick_heat.pain,
        PainRule::ThresholdWithBloodySkin {
            damaged_skin: 2,
            ..
        }
    ));

    // `monster_tank_commander` (`m_tank.c:801-834`): skin 2 -> 3
    let tank_cmdr = MonsterSpeciesSpec::lookup("monster_tank_commander", false, false, 0).unwrap();
    assert_eq!(tank_cmdr.default_skin, 2);
    assert!(matches!(
        tank_cmdr.pain,
        PainRule::ThresholdWithBloodySkin {
            damaged_skin: 3,
            ..
        }
    ));

    // `monster_flipper`: Swim locomotion
    let flipper = MonsterSpeciesSpec::lookup("monster_flipper", false, false, 0).unwrap();
    assert_eq!(flipper.locomotion, LocomotionKind::Swim);

    // `monster_boss2`: Fly, immune_to_laser, 4.9s visual-only BossExplode
    let boss2 = MonsterSpeciesSpec::lookup("monster_boss2", false, false, 0).unwrap();
    assert_eq!(boss2.locomotion, LocomotionKind::Fly);
    assert!(boss2.immune_to_laser);
    assert!(boss2.death.visual_boss_explode_after_anim);
    assert_eq!(boss2.death.explosion_damage, 0.0);
    assert!((boss2.death.death_anim_secs - 4.9).abs() < 1e-4);
}

#[test]
fn target_laser_cadence_piercing_zap_sparks_colors_and_toggle_parity() {
    let mut tw = TriggerWorld::new("bunk1");
    // Color skins (bits 2..=32) & diameter (bit 64 -> 16 vs 4)
    let laser_red_fat = TargetEntity::laser(
        EntityId(301),
        "beam_red",
        vec3(0.0, 0.0, 32.0),
        vec3(1.0, 0.0, 0.0),
        None,       // default dmg = 1.0
        1 | 2 | 64, // START_ON | RED | FAT(16)
    );
    let laser_green_thin = TargetEntity::laser(
        EntityId(302),
        "beam_green",
        vec3(0.0, 100.0, 32.0),
        vec3(1.0, 0.0, 0.0),
        Some(5.0),
        4, // OFF initially | GREEN | thin(4)
    );
    let laser_blue = TargetEntity::laser(
        EntityId(303),
        "b",
        vec3(0.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        None,
        8,
    );
    let laser_yellow = TargetEntity::laser(
        EntityId(304),
        "y",
        vec3(0.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        None,
        16,
    );
    let laser_orange = TargetEntity::laser(
        EntityId(305),
        "o",
        vec3(0.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        None,
        32,
    );
    assert!(matches!(
        laser_blue.kind,
        TargetKind::Laser {
            color_skin: 0xf3f3_f1f1,
            diameter: 4,
            ..
        }
    ));
    assert!(matches!(
        laser_yellow.kind,
        TargetKind::Laser {
            color_skin: 0xdcdd_dedf,
            ..
        }
    ));
    assert!(matches!(
        laser_orange.kind,
        TargetKind::Laser {
            color_skin: 0xe0e1_e2e3,
            ..
        }
    ));

    tw.add_target(laser_red_fat);
    tw.add_target(laser_green_thin);

    let mut occs = vec![
        TriggerOccupant {
            id: EntityId(401),
            origin: vec3(100.0, 0.0, 32.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        // Immune Boss2 in the middle — skipped!
        TriggerOccupant {
            id: EntityId(402),
            origin: vec3(200.0, 0.0, 32.0),
            mins: vec3(-56.0, -56.0, 0.0),
            maxs: vec3(56.0, 56.0, 80.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: false,
            is_player: false,
            is_monster: true,
            is_flying_or_swimming: true,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: true,
            alive: true,
        },
        // Second living creature behind Boss2 — pierced!
        TriggerOccupant {
            id: EntityId(403),
            origin: vec3(320.0, 0.0, 32.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: false,
            is_monster: true,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
    ];

    // Tick 1 (activation): `0x8000_0000` zap bit -> 8 sparks, dmg = 1.0, ENERGY, pierces 401 & 403 (skips 402)
    let ev1 = tw.step(&mut occs, 0.05);
    let tick1 = ev1.iter().find_map(|e| match e {
        WorldTriggerEvent::LaserBeamTick {
            target_id,
            damage,
            flags,
            victims,
            spark_count,
            diameter,
            color_skin,
            ..
        } if *target_id == EntityId(301) => Some((
            *damage,
            *flags,
            victims.clone(),
            *spark_count,
            *diameter,
            *color_skin,
        )),
        _ => None,
    });
    assert_eq!(
        tick1,
        Some((
            1.0,
            DamageFlags::ENERGY,
            vec![EntityId(401), EntityId(403)],
            8,
            16,
            0xf2f2_f0f0
        ))
    );
    // Green laser is OFF -> no beam event
    assert!(!ev1.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::LaserBeamTick { target_id, .. } if *target_id == EntityId(302)
    )));

    // 0.05s later (< 0.1s FRAMETIME) -> no beam tick yet
    let ev_mid = tw.step(&mut occs, 0.05);
    assert!(!ev_mid
        .iter()
        .any(|e| matches!(e, WorldTriggerEvent::LaserBeamTick { .. })));

    // Another 0.05s later (>= 0.1s since tick 1) -> steady tick with 4 sparks!
    let ev2 = tw.step(&mut occs, 0.05);
    assert!(ev2.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::LaserBeamTick {
            target_id,
            spark_count: 4,
            ..
        } if *target_id == EntityId(301)
    )));

    // Re-aim red laser (`movedir` changes) -> restores `0x8000_0000` zap bit -> 8 sparks again!
    if let TargetKind::Laser { aim_target, .. } = &mut tw.targets[0].kind {
        *aim_target = Some(vec3(100.0, 100.0, 32.0));
    }
    let ev3 = tw.step(&mut occs, 0.1);
    assert!(ev3.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::LaserBeamTick {
            target_id,
            spark_count: 8,
            ..
        } if *target_id == EntityId(301)
    )));

    // Toggle red OFF and green ON via targetname!
    let mut use_ev = Vec::new();
    tw.activate_targetname("beam_red", None, &mut use_ev);
    tw.activate_targetname("beam_green", None, &mut use_ev);
    let ev4 = tw.step(&mut occs, 0.1);
    assert!(!ev4.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::LaserBeamTick { target_id, .. } if *target_id == EntityId(301)
    )));
    assert!(ev4.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::LaserBeamTick {
            target_id,
            damage,
            spark_count: 8,
            diameter: 4,
            color_skin: 0xd0d1_d2d3,
            ..
        } if *target_id == EntityId(302) && (*damage - 5.0).abs() < 1e-4
    )));
}

#[test]
fn q1_teleport_monster_on_player_telefrags_monster_never_player() {
    let mut tw = TriggerWorld::new("e1m1");
    tw.add_trigger(TriggerEntity {
        id: EntityId(350),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(-16.0, -16.0, 0.0),
            max: vec3(16.0, 16.0, 64.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Teleport {
            dest_origin: vec3(300.0, 0.0, 0.0),
            dest_angles: vec3(0.0, 0.0, 0.0),
            player_only: false,
            exit_mode: TeleportExitMode::ForwardSpeed {
                speed: 300.0,
                dest_z_offset: 27.0,
                targeted_pulse_secs: None,
            },
            pulse_until: None,
        },
    });

    // Monster enters teleporter while Player stands at destination `(300, 0, 27)`!
    let mut occs = vec![
        TriggerOccupant {
            id: EntityId(501), // Monster entering teleporter
            origin: vec3(0.0, 0.0, 16.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: false,
            is_monster: true,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        TriggerOccupant {
            id: EntityId(502), // Player standing at destination
            origin: vec3(300.0, 0.0, 27.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
    ];

    let ev = tw.step(&mut occs, 0.1);
    // Exact `triggers.qc:318-340`: monster dies, player survives!
    assert!(!occs[0].alive, "monster teleporting onto player must die");
    assert!(
        occs[1].alive,
        "player at destination must NOT be telefragged by monster"
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::Teleported {
            occupant,
            telefrag_victims,
            ..
        } if *occupant == EntityId(501) && telefrag_victims == &vec![EntityId(501)]
    )));
}

#[test]
fn func_door_fires_target_immediately_and_start_open_inverts_area_portal() {
    let mut world = UnifiedWorld::new();
    world.set_area_count(3);
    let portal_normal = world.add_area_portal(0, 1, false);
    let portal_start_open = world.add_area_portal(1, 2, false);
    let mut movers = MoverSystem::new();

    // 1. Normal door with `target`: must emit `FireTarget` immediately on `MovingUp` start (before Top!)
    let norm_id = EntityId(601);
    let mut norm_sm = InlineSubmodel::new(
        0,
        norm_id,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    norm_sm.add_brush(PlanarBrush::from_aabb(
        vec3(0.0, 0.0, 0.0),
        vec3(16.0, 64.0, 64.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let norm_sm_id = world.add_submodel(norm_sm);
    let mut norm_spec = default_mover_spec(64.0, 1.0);
    norm_spec.area_portal = Some(portal_normal);
    movers.add(
        MoverEntity {
            id: norm_id,
            submodel_id: norm_sm_id,
            targetname: Some("d_norm".to_string()),
            target: Some("on_door_start".to_string()),
            message: None,
            spec: norm_spec,
            pusher_profile: PusherProfile::default(),
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::LinearDoor {
                phase: LinearPhase::Bottom,
                pos_closed: vec3(0.0, 0.0, 0.0),
                pos_open: vec3(0.0, 0.0, 64.0),
                wait_timer: 0.0,
                start_open: false,
                toggle: false,
                no_monster: false,
                dont_link: true,
                link_group: None,
                required_key_mask: 0,
                key_is_gold: false,
                consume_key_on_unlock: false,
                world_key_style: WorldKeyStyle::from_worldtype(0),
                health: 0,
                max_health: 0,
            },
        },
        &mut world,
    );
    assert!(!world.areas_connected(0, 1));
    let mut ev = Vec::new();
    movers.use_by_targetname("d_norm", &mut world, &mut ev);
    // Fired IMMEDIATELY upon opening start (phase = MovingUp, before stepping to Top)!
    assert!(ev.iter().any(|e| matches!(
        e,
        MoverEvent::FireTarget { mover, target } if *mover == norm_id && target == "on_door_start"
    )));
    assert!(world.areas_connected(0, 1));

    // Step to Top — must NOT fire target a second time!
    let mut riders: Vec<PusherRider> = Vec::new();
    let step_ev = movers.step(&mut world, &mut riders, 1.5);
    assert!(!step_ev.iter().any(|e| matches!(
        e,
        MoverEvent::FireTarget { mover, .. } if *mover == norm_id
    )));

    // 2. `START_OPEN` door: area portal inverted (`true` at spawn -> `true` MovingUp -> `false` at Top -> `true` MovingDown -> `true` Bottom)
    let so_id = EntityId(602);
    let mut so_sm = InlineSubmodel::new(
        0,
        so_id,
        vec3(100.0, 0.0, 64.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    so_sm.add_brush(PlanarBrush::from_aabb(
        vec3(0.0, 0.0, 0.0),
        vec3(16.0, 64.0, 64.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let so_sm_id = world.add_submodel(so_sm);
    let mut so_spec = default_mover_spec(64.0, 0.5);
    so_spec.area_portal = Some(portal_start_open);
    movers.add(
        MoverEntity {
            id: so_id,
            submodel_id: so_sm_id,
            targetname: Some("d_start_open".to_string()),
            target: None,
            message: None,
            spec: so_spec,
            pusher_profile: PusherProfile::default(),
            origin: vec3(100.0, 0.0, 64.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::LinearDoor {
                phase: LinearPhase::Bottom,
                pos_closed: vec3(100.0, 0.0, 64.0),
                pos_open: vec3(100.0, 0.0, 0.0),
                wait_timer: 0.0,
                start_open: true,
                toggle: false,
                no_monster: false,
                dont_link: true,
                link_group: None,
                required_key_mask: 0,
                key_is_gold: false,
                consume_key_on_unlock: false,
                world_key_style: WorldKeyStyle::from_worldtype(0),
                health: 0,
                max_health: 0,
            },
        },
        &mut world,
    );
    // Starts OPEN!
    assert!(world.areas_connected(1, 2));

    // Trigger -> MovingUp toward closed `Top` position (portal stays open while moving!)
    ev.clear();
    movers.use_by_targetname("d_start_open", &mut world, &mut ev);
    assert!(world.areas_connected(1, 2));

    // Reach `Top` (sealed shut) -> portal CLOSES (`false`)!
    let _ = movers.step(&mut world, &mut riders, 1.1);
    assert!(!world.areas_connected(1, 2));

    // Wait timer (`0.5s`) expires -> transitions to `MovingDown` -> portal RE-OPENS (`true`)!
    let _ = movers.step(&mut world, &mut riders, 0.6);
    assert!(world.areas_connected(1, 2));

    // Reach `Bottom` (open resting position) -> portal STAYS OPEN (`true`)!
    let _ = movers.step(&mut world, &mut riders, 1.5);
    assert!(world.areas_connected(1, 2));
}

// ===========================================================================
// 9. CLASSIC VS RERELEASE PARITY: Q1/Q2 SHAMBLER ERA LOOKUP, NIGHTMARE RULES,
//    PERCEPTION & RANGE CHANCE TABLES, POWER ARMOR ENERGY/CELL FLOOR,
//    Q2 NIGHTMARE CHAINFIST PAIN, FULL Q2 RERELEASE MONSTER DIFFS,
//    EXPLOBOX DELAYS & CLASSIC `killtarget_skips_target`
// ===========================================================================

#[test]
fn q1_vs_rerelease_actors_and_q2_shambler_era_lookup_parity() {
    use quake_engine::actors::{AttackCheckMode, EntityEra, MOD_TESLA};

    // 1. Q1 Classic vs Rerelease `q1_nightmare`, `monster_shambler`, `monster_shalrath`, `monster_fish`
    let army_cl = MonsterSpeciesSpec::lookup("monster_army", false, false, 0).unwrap();
    let army_rr = MonsterSpeciesSpec::lookup("monster_army", true, false, 0).unwrap();
    assert!(army_cl.nightmare.skip_attack_finished);
    assert!(!army_rr.nightmare.skip_attack_finished);

    let sham_cl =
        MonsterSpeciesSpec::lookup_with_era("monster_shambler", EntityEra::Q1, false, false, 0)
            .unwrap();
    let sham_q1_rr =
        MonsterSpeciesSpec::lookup_with_era("monster_shambler", EntityEra::Q1, true, false, 0)
            .unwrap();
    assert_eq!(sham_cl.model, "progs/shambler.mdl");
    assert!(sham_cl.half_explosion_damage);
    assert_eq!(sham_cl.volley.unwrap().nightmare_extra_shots, 1);
    assert_eq!(sham_q1_rr.volley.unwrap().nightmare_extra_shots, 0);

    // 2. Q2 Rerelease / MG2 `monster_shambler` (`EntityEra::Q2`)
    let sham_q2 =
        MonsterSpeciesSpec::lookup_with_era("monster_shambler", EntityEra::Q2, true, true, 0)
            .unwrap();
    assert_eq!(sham_q2, MonsterSpeciesSpec::q2_shambler(0));
    assert_eq!(sham_q2.model, "models/monsters/shambler/tris.md2");
    assert_eq!(sham_q2.max_health, 600);
    assert_eq!(sham_q2.mass, 500.0);
    assert!(!sham_q2.half_explosion_damage);
    let q2_v = sham_q2.volley.unwrap();
    assert_eq!(q2_v.shot_count, 3);
    assert_eq!(q2_v.nightmare_extra_shots, 0);
    assert_eq!(q2_v.projectile_speed, 0.0); // Hitscan!
    assert!(matches!(
        sham_q2.attack_check,
        AttackCheckMode::UnconditionalInRange { max_range, .. } if max_range >= 8192.0
    ));
    assert_eq!(
        sham_q2.special,
        BossSpecialSpec::Q2Shambler {
            lightning_damage_min: 8,
            lightning_damage_max: 11,
            lightning_mod: MOD_TESLA,
            smash_damage: 115.0,
            claw_damage: 75.0,
        }
    );

    // 3. Q1 `monster_shalrath`: `250.0` pod homing speed in Rerelease vs `350.0` on Classic Nightmare
    let shal_cl = MonsterSpeciesSpec::lookup("monster_shalrath", false, false, 0).unwrap();
    let shal_rr = MonsterSpeciesSpec::lookup("monster_shalrath", true, false, 0).unwrap();
    assert_eq!(shal_cl.pod_homing_speed(1), Some(250.0));
    assert_eq!(shal_cl.pod_homing_speed(3), Some(350.0));
    assert_eq!(shal_rr.pod_homing_speed(1), Some(250.0));
    assert_eq!(shal_rr.pod_homing_speed(3), Some(250.0));

    // 4. Q1 `monster_fish`: ONLY Hipnotic (`xatrix_or_rogue == true`) gibs at `-20`!
    let fish_id1 = MonsterSpeciesSpec::lookup("monster_fish", false, false, 0).unwrap();
    let fish_q1_rr = MonsterSpeciesSpec::lookup("monster_fish", true, false, 0).unwrap();
    let fish_hip = MonsterSpeciesSpec::lookup("monster_fish", false, true, 0).unwrap();
    assert!(fish_id1.gib.never_meat_gib);
    assert_eq!(fish_id1.gib.gib_health, i32::MIN);
    assert!(!fish_id1.gib.should_gib(-500));
    assert!(fish_q1_rr.gib.never_meat_gib);
    assert_eq!(fish_q1_rr.gib.gib_health, i32::MIN);
    assert!(!fish_hip.gib.never_meat_gib);
    assert_eq!(fish_hip.gib.gib_health, -20);
    assert!(!fish_hip.gib.should_gib(-20));
    assert!(fish_hip.gib.should_gib(-21));
}

#[test]
fn q2_classic_vs_rerelease_perception_pain_power_armor_and_species_parity() {
    use quake_engine::actors::{PerceptionSpec, PowerArmorSpec, RangeChanceTable, MOD_CHAINFIST};

    // 1. `PerceptionSpec::q2_rerelease()` & `RangeChanceTable::q2_rerelease()`
    let p_cl = PerceptionSpec::q2_standard(25.0);
    let p_rr = PerceptionSpec::q2_rerelease();
    assert_eq!(
        (p_rr.melee_distance, p_rr.near_distance, p_rr.mid_distance),
        (20.0, 440.0, 940.0)
    );
    assert!((p_rr.fov_cos - (-0.30)).abs() < 1e-6);
    assert!((p_rr.ambush_fov_cos - 0.15).abs() < 1e-6);
    assert!(p_cl.concealed_by_darkness(5));
    assert!(!p_rr.concealed_by_darkness(0)); // NO `light_level <= 5` stealth in Rerelease!

    let rc_rr = RangeChanceTable::q2_rerelease();
    assert_eq!(
        (rc_rr.melee, rc_rr.near, rc_rr.mid, rc_rr.stand_ground),
        (0.40, 0.25, 0.06, 0.70)
    );
    assert_eq!(
        (
            rc_rr.easy_scale,
            rc_rr.hard_scale,
            rc_rr.easy_melee_skip_prob
        ),
        (1.0, 1.0, 0.0)
    );

    // 2. `PowerArmorSpec::absorb`: `DAMAGE_ENERGY` `0.5x` max-save / `2x` cell drain + `max(damage_per_cell, used)` floor
    let shield = PowerArmorSpec {
        kind: PowerArmorKind::Shield,
        cells: 10,
        frontal_cone_dot: 0.3,
        disabled_during_attack2: false,
        skill3_bonus_cells: 0,
    };
    // 10 cells * 2 dpc = 20 max normal save, halved to 10 on DAMAGE_ENERGY, draining (10/2)*2 = 10 cells!
    let (e_save, e_cells) = shield.absorb(
        10,
        30,
        DamageFlags::ENERGY,
        vec3(1.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        false,
    );
    assert_eq!((e_save, e_cells), (10, 10));
    // Tiny 2-damage hit saves 1 point and enforces `max(damage_per_cell = 2, used)` cell floor!
    let (tiny_save, tiny_cells) = shield.absorb(
        10,
        2,
        DamageFlags::NONE,
        vec3(1.0, 0.0, 0.0),
        vec3(1.0, 0.0, 0.0),
        false,
    );
    assert_eq!((tiny_save, tiny_cells), (1, 2));

    // 3. Q2 Nightmare (`skill >= 3`) pain immunity EXCEPT `MOD_CHAINFIST`
    let mut actors = ActorWorld::new();
    let gunner_id = EntityId(700);
    actors.add_actor(UnifiedActor::spawn_monster(
        gunner_id,
        MonsterSpeciesSpec::lookup("monster_gunner", true, true, 0).unwrap(),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        3, // Nightmare!
        0,
    ));
    let mut ev = Vec::new();
    actors.apply_damage(ActorDamageInput::new(gunner_id, 40), &mut ev);
    assert!(
        !ev.iter()
            .any(|e| matches!(e, ActorEvent::PainFlinch { .. })),
        "Q2 Nightmare monster must suppress non-Chainfist pain flinch"
    );
    actors.sim_time += 4.0;
    ev.clear();
    actors.apply_damage(
        ActorDamageInput::new(gunner_id, 40).with_means_of_death(MOD_CHAINFIST),
        &mut ev,
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, ActorEvent::PainFlinch { .. })),
        "MOD_CHAINFIST must bypass Q2 Nightmare pain suppression"
    );

    // 4. Classic vs Rerelease Q2 Monster Roster Diffs
    let gladb_cl = MonsterSpeciesSpec::lookup("monster_gladb", false, true, 0).unwrap();
    let gladb_rr = MonsterSpeciesSpec::lookup("monster_gladb", true, true, 0).unwrap();
    assert_eq!(
        (
            gladb_cl.max_health,
            gladb_cl.power_armor.cells,
            gladb_cl.model,
            gladb_cl.default_skin,
            gladb_cl.maxs.z,
            gladb_cl.volley.unwrap().damage_per_shot
        ),
        (800, 400, "models/monsters/gladb/tris.md2", 0, 64.0, 100.0)
    );
    assert_eq!(
        (
            gladb_rr.max_health,
            gladb_rr.power_armor.cells,
            gladb_rr.model,
            gladb_rr.default_skin,
            gladb_rr.maxs.z,
            gladb_rr.volley.unwrap().damage_per_shot
        ),
        (250, 250, "models/monsters/gladiatr/tris.md2", 2, 42.0, 35.0)
    );

    let tur_cl_b = MonsterSpeciesSpec::lookup("monster_turret", false, true, 8).unwrap();
    let tur_rr_b = MonsterSpeciesSpec::lookup("monster_turret", true, true, 8).unwrap();
    let tur_rr_mg = MonsterSpeciesSpec::lookup("monster_turret", true, true, 16).unwrap();
    let tur_rr_rk = MonsterSpeciesSpec::lookup("monster_turret", true, true, 32).unwrap();
    assert_eq!(
        (
            tur_cl_b.max_health,
            tur_cl_b.combat_armor(),
            tur_cl_b.volley.unwrap().damage_per_shot
        ),
        (240, 0, 20.0)
    );
    assert_eq!(
        (
            tur_rr_b.max_health,
            tur_rr_b.combat_armor(),
            tur_rr_b.volley.unwrap().damage_per_shot
        ),
        (50, 50, 8.0)
    );
    assert_eq!(tur_rr_mg.volley.unwrap().damage_per_shot, 2.0);
    assert_eq!(tur_rr_rk.volley.unwrap().damage_per_shot, 40.0);
    assert!(MonsterSpeciesSpec::lookup("turret_invisible_brain", true, true, 0).is_some());

    let st_rr = MonsterSpeciesSpec::lookup("monster_supertank", true, true, 0).unwrap();
    let st_rr_sh = MonsterSpeciesSpec::lookup("monster_supertank", true, true, 8).unwrap();
    let b5_cl = MonsterSpeciesSpec::lookup("monster_boss5", false, true, 0).unwrap();
    let b5_rr = MonsterSpeciesSpec::lookup("monster_boss5", true, true, 0).unwrap();
    assert_eq!(
        (
            st_rr.power_armor.kind,
            st_rr.volley.unwrap().projectile_speed,
            st_rr.volley.unwrap().damage_per_shot
        ),
        (PowerArmorKind::None, 750.0, 50.0)
    );
    assert_eq!(
        (
            st_rr_sh.power_armor.cells,
            st_rr_sh.volley.unwrap().damage_per_shot
        ),
        (400, 40.0)
    );
    assert_eq!(
        (
            b5_cl.power_armor.cells,
            b5_cl.volley.unwrap().damage_per_shot,
            b5_cl.special
        ),
        (
            400,
            50.0,
            BossSpecialSpec::Supertank {
                homing_rockets: false
            }
        )
    );
    assert_eq!(
        (
            b5_rr.power_armor.cells,
            b5_rr.volley.unwrap().damage_per_shot,
            b5_rr.special
        ),
        (
            400,
            40.0,
            BossSpecialSpec::Supertank {
                homing_rockets: true
            }
        )
    );

    // Widow / Widow2 Shield strictly on `skill == 3` & Carrier `2000/2000/3000/4000`
    let widow_spec = MonsterSpeciesSpec::lookup("monster_widow", true, true, 0).unwrap();
    let widow2_spec = MonsterSpeciesSpec::lookup("monster_widow2", true, true, 0).unwrap();
    let w_s2 = UnifiedActor::spawn_monster(
        EntityId(701),
        widow_spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        2,
        0,
    );
    let w_s3 = UnifiedActor::spawn_monster(
        EntityId(702),
        widow_spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        3,
        0,
    );
    let w2_s3 = UnifiedActor::spawn_monster(
        EntityId(703),
        widow2_spec,
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
        3,
        0,
    );
    if let quake_engine::actors::ActorBrain::Monster(m) = w_s2.brain {
        assert_eq!(m.power_armor_cells, 0);
    }
    if let quake_engine::actors::ActorBrain::Monster(m) = w_s3.brain {
        assert_eq!(m.power_armor_cells, 500);
    }
    if let quake_engine::actors::ActorBrain::Monster(m) = w2_s3.brain {
        assert_eq!(m.power_armor_cells, 750);
    }
    let carrier = MonsterSpeciesSpec::lookup("monster_carrier", true, true, 0).unwrap();
    assert_eq!(
        [
            carrier.spawn_health(0),
            carrier.spawn_health(1),
            carrier.spawn_health(2),
            carrier.spawn_health(3)
        ],
        [2000, 2000, 3000, 4000]
    );

    // Berserk (`slam_damage: 8.0`, flag `8` `NOJUMPING`), Mutant, Infantry, Gunner, Gladiator, Chick, Tank, Flyer, Floater, Flipper, Boss2, Gekk, Stalker, Guardian, misc_actor, monster_commander_body
    let berserk_rr = MonsterSpeciesSpec::lookup("monster_berserk", true, true, 0).unwrap();
    let berserk_nojump = MonsterSpeciesSpec::lookup("monster_berserk", true, true, 8).unwrap();
    assert!(
        matches!(berserk_rr.special, BossSpecialSpec::BerserkSlam { enabled: true, slam_damage, .. } if (slam_damage - 8.0).abs() < 1e-5)
    );
    assert!(matches!(
        berserk_nojump.special,
        BossSpecialSpec::BerserkSlam { enabled: false, .. }
    ));

    let mut_rr = MonsterSpeciesSpec::lookup("monster_mutant", true, true, 0).unwrap();
    assert_eq!(
        (mut_rr.mins, mut_rr.maxs, mut_rr.melee_damage),
        (vec3(-18.0, -18.0, -24.0), vec3(18.0, 18.0, 30.0), 9.5)
    );
    assert!(matches!(
        mut_rr.special,
        BossSpecialSpec::MutantLeap { enabled: true, .. }
    ));

    let inf_rr = MonsterSpeciesSpec::lookup("monster_infantry_handler", true, true, 0).unwrap();
    assert_eq!(inf_rr.gib.gib_health, -65);
    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_gunner", true, true, 0)
            .unwrap()
            .maxs
            .z,
        36.0
    );
    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_gladiator", true, true, 0)
            .unwrap()
            .maxs
            .z,
        42.0
    );
    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_chick", true, true, 0)
            .unwrap()
            .volley
            .unwrap()
            .projectile_speed,
        650.0
    );
    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_chick_heat", true, true, 0)
            .unwrap()
            .default_skin,
        2
    );

    let tank_rr = MonsterSpeciesSpec::lookup("monster_tank", true, true, 0).unwrap();
    let tank_n64 =
        MonsterSpeciesSpec::lookup("monster_tank_commander", true, true, 8 | 16).unwrap();
    assert_eq!(
        (tank_rr.maxs.z, tank_rr.volley.unwrap().projectile_speed),
        (64.0, 650.0)
    );
    assert_eq!(
        (tank_n64.max_health, tank_n64.model_scale, tank_n64.special),
        (
            1500,
            1.5,
            BossSpecialSpec::Supertank {
                homing_rockets: true
            }
        )
    );
    assert!(MonsterSpeciesSpec::lookup("monster_tank_stand", true, true, 0).is_some());

    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_flyer", true, true, 0)
            .unwrap()
            .maxs
            .z,
        16.0
    );
    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_floater", true, true, 0)
            .unwrap()
            .maxs
            .z,
        48.0
    );
    let flip_rr = MonsterSpeciesSpec::lookup("monster_flipper", true, true, 0).unwrap();
    assert_eq!((flip_rr.mins.z, flip_rr.maxs.z), (-8.0, 20.0));

    let boss2_rr = MonsterSpeciesSpec::lookup("monster_boss2", true, true, 0).unwrap();
    let boss2_n64 = MonsterSpeciesSpec::lookup("monster_boss2", true, true, 8).unwrap();
    assert_eq!(
        (
            boss2_rr.yaw_speed,
            boss2_rr.volley.unwrap().projectile_speed,
            boss2_rr.volley.unwrap().damage_per_shot
        ),
        (50.0, 750.0, 50.0)
    );
    assert_eq!(boss2_n64.volley.unwrap().damage_per_shot, 35.0);

    let gekk_rr = MonsterSpeciesSpec::lookup("monster_gekk", true, true, 0).unwrap();
    assert_eq!(
        (gekk_rr.mins.x, gekk_rr.maxs.x, gekk_rr.melee_damage),
        (-18.0, 18.0, 7.0)
    );
    assert_eq!(
        MonsterSpeciesSpec::lookup("monster_stalker", true, true, 0)
            .unwrap()
            .volley
            .unwrap()
            .damage_per_shot,
        5.0
    );
    let guard = MonsterSpeciesSpec::lookup("monster_guardian", true, true, 0).unwrap();
    assert_eq!(
        (
            guard.mass,
            guard.melee_damage,
            guard.volley.unwrap().damage_per_shot
        ),
        (850.0, 85.0, 25.0)
    );
    assert!(MonsterSpeciesSpec::lookup("misc_actor", true, true, 0).is_some());
    assert!(MonsterSpeciesSpec::lookup("monster_commander_body", true, true, 0).is_some());
}

#[test]
fn rerelease_explobox_delays_instant_90_threshold_and_classic_killtarget_skips_target() {
    let mut tw = TriggerWorld::new("e1m1").with_killtarget_skips_target(true);

    // 1. Q1 Rerelease `misc_explobox`: `0.3s` delay + `pushable: true`
    let q1_rr_box = BreakableEntity::q1_explobox_rerelease(EntityId(801), vec3(0.0, 0.0, 0.0));
    assert!(q1_rr_box.pushable);
    assert!((q1_rr_box.explode_delay_secs - 0.3).abs() < 1e-5);
    tw.add_breakable(q1_rr_box);

    // 2. Q2 Rerelease `misc_explobox`: `0.75s` delay on `< 90` dmg vs instant detonate on `>= 90` dmg!
    let q2_rr_slow =
        BreakableEntity::q2_explobox_rerelease(EntityId(802), vec3(64.0, 0.0, 0.0), None, None);
    let q2_rr_fast =
        BreakableEntity::q2_explobox_rerelease(EntityId(803), vec3(128.0, 0.0, 0.0), None, None);
    tw.add_breakable(q2_rr_slow);
    tw.add_breakable(q2_rr_fast);

    let mut ev = Vec::new();
    tw.damage_breakable(EntityId(801), 20, &mut ev);
    tw.damage_breakable(EntityId(802), 20, &mut ev); // < 90 -> 0.75s burn!
    assert!(ev.is_empty());

    tw.damage_breakable(EntityId(803), 100, &mut ev); // >= 90 -> instant boom!
    assert!(ev.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::BreakableExploded { breakable, .. } if *breakable == EntityId(803)
    )));

    let ev_035 = tw.step(&mut [], 0.35);
    assert!(ev_035.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::BreakableExploded { breakable, .. } if *breakable == EntityId(801)
    )));
    assert!(!ev_035.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::BreakableExploded { breakable, .. } if *breakable == EntityId(802)
    )));

    let ev_080 = tw.step(&mut [], 0.45);
    assert!(ev_080.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::BreakableExploded { breakable, .. } if *breakable == EntityId(802)
    )));

    // 3. Classic `id1` `killtarget_skips_target == true` vs Rerelease `false`
    tw.add_trigger(TriggerEntity {
        id: EntityId(810),
        targetname: Some("classic_relay".to_string()),
        target: Some("should_be_skipped".to_string()),
        killtarget: Some("doomed_goal".to_string()),
        message: None,
        bounds: Bounds::default(),
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Relay,
    });
    tw.add_target(TargetEntity {
        id: EntityId(811),
        targetname: "doomed_goal".to_string(),
        target: None,
        killtarget: None,
        message: None,
        origin: vec3(0.0, 0.0, 0.0),
        kind: TargetKind::Goal {
            sound: "misc/secret.wav".to_string(),
            completed: false,
        },
    });
    ev.clear();
    tw.activate_targetname("classic_relay", None, &mut ev);
    assert!(ev.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::KillTarget { killtarget, .. } if killtarget == "doomed_goal"
    )));
    assert!(
        !ev.iter().any(|e| matches!(
            e,
            WorldTriggerEvent::FireTarget { target, .. } if target == "should_be_skipped"
        )),
        "Classic id1 SUB_UseTargets must return after killtarget without firing target"
    );
    assert!(tw.targets.iter().all(|t| t.targetname != "doomed_goal"));

    // Rerelease / Hipnotic / Rogue / Q2 (`killtarget_skips_target == false`): fires BOTH!
    let mut tw_rr = TriggerWorld::new("e1m1");
    tw_rr.add_trigger(TriggerEntity {
        id: EntityId(820),
        targetname: Some("rr_relay".to_string()),
        target: Some("fires_after_kill".to_string()),
        killtarget: Some("doomed_2".to_string()),
        message: None,
        bounds: Bounds::default(),
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Relay,
    });
    ev.clear();
    tw_rr.activate_targetname("rr_relay", None, &mut ev);
    assert!(ev.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::KillTarget { killtarget, .. } if killtarget == "doomed_2"
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        WorldTriggerEvent::FireTarget { target, .. } if target == "fires_after_kill"
    )));
}
