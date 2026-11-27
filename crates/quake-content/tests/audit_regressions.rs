// SPDX-License-Identifier: GPL-2.0-or-later
//! Regression tests covering every audited fix in `quake-content`.

use std::collections::{HashMap, HashSet};

use quake_content::game_state::{perfect_score, EntityPool};
use quake_content::q2_chat_rules::{
    lmctf_replace_location, lmctf_string_replace, LmctfChatContext, LmctfLandmark,
};
use quake_content::q2_ctf::{
    ctf_teleport_destination_origin, ctf_teleport_noise_origin, ctf_teleport_touch_plan,
    spawn_trigger_ctf_teleport, PMF_TIME_TELEPORT,
};
use quake_content::q2_horde::WAVE_POOLS;
use quake_content::q2_lmctf_grapple::{
    LmctfGrapple, LmctfGrappleEquipment, HOOK_DIE_CALLBACK, HOOK_HEALTH, HOOK_TOUCH_CALLBACK,
};
use quake_content::q2_lmctf_match::{
    compute_lmctf_mvps, lmctf_team_string, LmctfMatch, LmctfMvpCandidate, MatchPhase,
};
use quake_content::q2_lmctf_vote::{LmctfVote, LmctfVoteKind};
use quake_content::q2_missionpack_projectiles::{
    tracker_fly_schedule, BeamPlan, BoltDamage, BoltDodge, BoltLiveHost, BoltRadiusDamage,
    BoltTrace, EffectPlan, ProjectileSpawn, Q2MissionPackBoltsLive, TRACE_Q2,
};
use quake_content::q2_missionpack_state::{Edition, Q2GameServices};
use quake_content::q2_missionpack_weapons::Q2MissionPackMonsterWeapons;
use quake_content::q2_monster_director::{
    AttackState, GroundTrace, HostTraceResult, Q2MonsterDirector, Q2MonsterHost,
};
use quake_content::q2_monster_types::CombatRules;
use quake_content::q2_mp_ctf::LiveMpHost;
use quake_content::q2_rerelease_entities::{
    hologram_alpha, lavaball_fire_fly, lavaball_speed, lavaball_touch, misc_hologram_think,
    nav_lock_toggle_door, FuncAnimationState, PlayerMannequinState, FL_LOCKED,
    RERELEASE_ENTITY_CLASSNAMES, SPAWNFLAG_LAVABALL_NO_EXPLODE, SVF_DOOR,
};
use quake_content::q2_rerelease_guncmdr::GUNCMDR_SCALE;
use quake_content::q2_rerelease_species::SPECIES;
use quake_content::q2_runtime::{MockQ2Host, Q2Foundation, Q2GameOptions};
use quake_content::q2_turrets::{
    turret_brain_link_offset, turret_brain_spawn_valid, TurretInvisibleBrain,
    SPAWNFLAG_TURRET_BRAIN_IGNORE_SIGHT,
};
use quake_content::q3_arenas::{ArenaRuntime, PostgameStats};
use quake_content::q3_hitscan::{
    HitscanRuntime, Q3TraceHost, Q3TraceResult, DEFAULT_BULLET_SPREAD, SURF_NOIMPACT,
};
use quake_content::q3_match::{select_tournament_candidate, RankInput};
use quake_content::q3_session::{
    SPECTATOR_FREE, SPECTATOR_NOT, SPECTATOR_SCOREBOARD, TEAM_SPECTATOR,
};
use quake_content::q3_weapon::{
    WeaponAttack, WeaponRuntime, EV_BULLET_HIT_WALL, EV_MISSILE_HIT, WP_GAUNTLET, WP_MACHINEGUN,
};

// ---------------------------------------------------------------------------
// 1. Q2 Monster Director fixes
// ---------------------------------------------------------------------------

type TraceRecord = ([f64; 3], [f64; 3], i32);

struct MockMonsterHost {
    now: f64,
    rerelease: bool,
    skill: i32,
    rng: f64,
    origins: HashMap<u32, [f64; 3]>,
    bounds: HashMap<u32, ([f64; 3], [f64; 3])>,
    view_heights: HashMap<u32, f64>,
    body_yaws: HashMap<u32, f64>,
    healths: HashMap<u32, f64>,
    cloaks: HashMap<u32, f64>,
    trace_result: HostTraceResult,
    ground_result: GroundTrace,
    last_trace_from_to: std::cell::RefCell<Option<TraceRecord>>,
}

impl MockMonsterHost {
    fn new(rerelease: bool) -> Self {
        Self {
            now: 10.0,
            rerelease,
            skill: 2,
            rng: 0.0,
            origins: HashMap::new(),
            bounds: HashMap::new(),
            view_heights: HashMap::new(),
            body_yaws: HashMap::new(),
            healths: HashMap::new(),
            cloaks: HashMap::new(),
            trace_result: HostTraceResult {
                fraction: 1.0,
                hit_actor: None,
                hit_world: false,
            },
            ground_result: GroundTrace {
                fraction: 0.5,
                end: [0.0; 3],
                start_solid: false,
                all_solid: false,
                contact_is_plane: true,
                normal_z: 1.0,
                hit_actor: None,
            },
            last_trace_from_to: std::cell::RefCell::new(None),
        }
    }
}

impl Q2MonsterHost for MockMonsterHost {
    fn now(&self) -> f64 {
        self.now
    }
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    fn random(&mut self) -> f64 {
        self.rng
    }
    fn is_player(&self, actor: u32) -> bool {
        actor == 2
    }
    fn is_monster(&self, actor: u32) -> bool {
        actor == 1
    }
    fn is_live(&self, actor: u32) -> bool {
        self.health(actor) > 0.0
    }
    fn health(&self, actor: u32) -> f64 {
        *self.healths.get(&actor).unwrap_or(&100.0)
    }
    fn origin(&self, actor: u32) -> [f64; 3] {
        *self.origins.get(&actor).unwrap_or(&[0.0; 3])
    }
    fn bounds(&self, actor: u32) -> ([f64; 3], [f64; 3]) {
        *self
            .bounds
            .get(&actor)
            .unwrap_or(&([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]))
    }
    fn view_height(&self, actor: u32) -> f64 {
        *self.view_heights.get(&actor).unwrap_or(&22.0)
    }
    fn notarget(&self, _actor: u32) -> bool {
        false
    }
    fn light_level(&self, _actor: u32) -> Option<f64> {
        Some(128.0)
    }
    fn cloak_alpha(&self, actor: u32) -> Option<f64> {
        self.cloaks.get(&actor).copied()
    }
    fn trace_visible(
        &self,
        from: [f64; 3],
        to: [f64; 3],
        _ignore: u32,
        mask: i32,
    ) -> HostTraceResult {
        *self.last_trace_from_to.borrow_mut() = Some((from, to, mask));
        self.trace_result
    }
    fn trace_ground(
        &self,
        _from: [f64; 3],
        _to: [f64; 3],
        _ignore: u32,
        _mask: i32,
    ) -> GroundTrace {
        self.ground_result
    }
    fn players(&self) -> Vec<u32> {
        vec![2]
    }
    fn deathmatch(&self) -> bool {
        false
    }
    fn skill(&self) -> i32 {
        self.skill
    }
    fn edition_rerelease(&self) -> bool {
        self.rerelease
    }
    fn body_yaw(&self, actor: u32) -> f64 {
        *self.body_yaws.get(&actor).unwrap_or(&0.0)
    }
}

#[test]
fn q2_check_attack_traces_eye_to_eye_and_blocks_walls_and_cloaked_enemies() {
    let mut dir = Q2MonsterDirector::new(true);
    let mut host = MockMonsterHost::new(true);
    host.origins.insert(1, [0.0, 0.0, 0.0]);
    host.origins.insert(2, [200.0, 0.0, 0.0]);
    host.view_heights.insert(1, 24.0);
    host.view_heights.insert(2, 22.0);
    dir.spawn(&mut host, 1, "monster_soldier", [0.0; 3], 0, false)
        .unwrap();
    dir.get_mut(1).unwrap().enemy = Some(2);

    // Wall blocks trace (`hit_actor != Some(2)`) -> must refuse attack (AttackState::Straight).
    host.trace_result = HostTraceResult {
        fraction: 0.4,
        hit_actor: None,
        hit_world: true,
    };
    let st = dir.check_attack(1, 200.0, &mut host);
    assert_eq!(st, AttackState::Straight);
    let (from, to, mask) = host.last_trace_from_to.borrow().expect("trace called");
    assert_eq!(from, [0.0, 0.0, 24.0]);
    assert_eq!(to, [200.0, 0.0, 22.0]);
    assert_ne!(
        mask & 0x40000000,
        0,
        "rerelease shot mask includes projectileclip"
    );

    // Clear hit on enemy -> Missile allowed.
    host.trace_result = HostTraceResult {
        fraction: 0.9,
        hit_actor: Some(2),
        hit_world: false,
    };
    assert_eq!(dir.check_attack(1, 200.0, &mut host), AttackState::Missile);

    // Fully cloaked enemy (`cloak_alpha == 0.0`) -> Straight.
    host.cloaks.insert(2, 0.0);
    assert_eq!(dir.check_attack(1, 200.0, &mut host), AttackState::Straight);
}

#[test]
fn q2_target_distance_uses_exact_aabb_separation_for_large_monsters() {
    let mut dir = Q2MonsterDirector::new(true);
    let mut host = MockMonsterHost::new(true);
    dir.spawn(&mut host, 1, "monster_tank", [0.0; 3], 0, false)
        .unwrap();
    {
        let m = dir.get_mut(1).unwrap();
        m.enemy = Some(2);
        m.bounds_min = [-32.0, -32.0, -16.0];
        m.bounds_max = [32.0, 32.0, 72.0];
    }
    host.origins.insert(1, [0.0, 0.0, 0.0]);
    host.origins.insert(2, [60.0, 0.0, 0.0]);
    host.bounds
        .insert(2, ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]));
    // Tank max x = 32, player min x = 60 - 16 = 44 -> exact AABB separation is 12.0.
    let d = dir.target_distance(1, &host);
    assert!((d - 12.0).abs() < 1e-6, "expected 12.0, got {d}");
}

#[test]
fn q2_in_front_uses_live_body_yaw_not_ideal_yaw() {
    let mut dir = Q2MonsterDirector::new(false);
    let mut host = MockMonsterHost::new(false);
    dir.spawn(&mut host, 1, "monster_soldier", [0.0; 3], 0, false)
        .unwrap();
    dir.get_mut(1).unwrap().ideal_yaw = 0.0;
    host.body_yaws.insert(1, 180.0);
    host.origins.insert(1, [0.0, 0.0, 0.0]);
    host.origins.insert(2, [100.0, 0.0, 0.0]);
    assert!(!dir.in_front(1, 2, &host));
    host.body_yaws.insert(1, 0.0);
    assert!(dir.in_front(1, 2, &host));
}

#[test]
fn q2_is_visible_classic_vs_rogue_rerelease_and_cloak_alpha() {
    let mut host = MockMonsterHost::new(false);
    host.origins.insert(1, [0.0, 0.0, 0.0]);
    host.origins.insert(2, [100.0, 0.0, 0.0]);
    host.view_heights.insert(1, 20.0);
    host.view_heights.insert(2, 22.0);
    host.trace_result = HostTraceResult {
        fraction: 0.9,
        hit_actor: Some(2),
        hit_world: false,
    };
    let mut classic = Q2MonsterDirector::new(false);
    assert!(!classic.is_visible(1, 2, &mut host));
    let (from, to, _) = host.last_trace_from_to.borrow().expect("trace called");
    assert_eq!(from[2], 20.0);
    assert_eq!(to[2], 22.0);

    classic.set_source_combat_rules(CombatRules::Rogue, None);
    assert!(classic.is_visible(1, 2, &mut host));

    let rr = Q2MonsterDirector::new(true);
    host.rerelease = true;
    host.cloaks.insert(2, 0.5);
    host.rng = 0.8;
    assert!(!rr.is_visible(1, 2, &mut host));
    host.rng = 0.3;
    assert!(rr.is_visible(1, 2, &mut host));
}

#[test]
fn q2_ranged_allowed_enables_parasite_mutant_and_rerelease_brain() {
    let mut dir = Q2MonsterDirector::new(true);
    let mut host = MockMonsterHost::new(true);
    dir.spawn(&mut host, 1, "monster_parasite", [0.0; 3], 0, false)
        .unwrap();
    dir.spawn(&mut host, 2, "monster_mutant", [0.0; 3], 0, false)
        .unwrap();
    dir.spawn(&mut host, 3, "monster_brain", [0.0; 3], 0, false)
        .unwrap();
    dir.spawn(&mut host, 4, "monster_berserk", [0.0; 3], 0, false)
        .unwrap();
    assert!(dir.get(1).unwrap().ranged_allowed(false, false));
    assert!(dir.get(2).unwrap().ranged_allowed(false, false));
    assert!(!dir.get(3).unwrap().ranged_allowed(false, false));
    assert!(dir.get(3).unwrap().ranged_allowed(true, false));
    assert!(dir.get(3).unwrap().ranged_allowed(false, true));
    assert!(!dir.get(4).unwrap().ranged_allowed(true, true));
}

#[test]
fn q2_guncmdr_can_advance_and_ballistic_pitch_use_live_traces() {
    let mut dir = Q2MonsterDirector::new(true);
    let mut host = MockMonsterHost::new(true);
    dir.spawn(&mut host, 1, "monster_guncmdr", [0.0; 3], 0, false)
        .unwrap();
    host.origins.insert(1, [0.0, 0.0, 0.0]);
    host.body_yaws.insert(1, 0.0);
    assert!(dir.can_advance_step(1, &host));
    host.trace_result.hit_world = true;
    host.trace_result.fraction = 0.2;
    assert!(!dir.can_advance_step(1, &host));

    host.trace_result = HostTraceResult {
        fraction: 1.0,
        hit_actor: None,
        hit_world: false,
    };
    assert!(dir
        .calculate_pitch_to_fire(1, [300.0, 0.0, 0.0], 600.0, false, &host)
        .is_some());
    assert!(dir
        .calculate_pitch_to_fire(1, [5000.0, 0.0, 0.0], 600.0, false, &host)
        .is_none());
    host.trace_result = HostTraceResult {
        fraction: 0.3,
        hit_actor: None,
        hit_world: true,
    };
    assert!(dir
        .calculate_pitch_to_fire(1, [300.0, 0.0, 0.0], 600.0, true, &host)
        .is_none());
}

// ---------------------------------------------------------------------------
// 2. Guncmdr scale, species dedup, 8 missing entities, Horde, MissionPack bolts
// ---------------------------------------------------------------------------

#[test]
fn q2_guncmdr_scale_and_rerelease_species_unique() {
    assert!((GUNCMDR_SCALE - 1.25).abs() < 1e-9);
    let mut seen = HashSet::new();
    let mut guncmdr_scale = None;
    for row in SPECIES {
        assert!(
            seen.insert(row.classname),
            "duplicate species classname in SPECIES: {}",
            row.classname
        );
        if row.classname == "monster_guncmdr" {
            guncmdr_scale = Some(row.scale);
        }
    }
    assert_eq!(guncmdr_scale, Some(1.25));
}

#[test]
fn q2_eight_missing_entities_and_horde_roster() {
    // 1. turret_invisible_brain
    assert!(turret_brain_spawn_valid(Some("t1"), Some("k1")).is_ok());
    assert!(turret_brain_spawn_valid(None, Some("k1")).is_err());
    let offset = turret_brain_link_offset([10.0, 20.0, 30.0], [4.0, 5.0, 6.0]);
    assert!((offset[0] - (6.0_f64.hypot(15.0))).abs() < 1e-6);
    assert!((offset[2] - 24.0).abs() < 1e-6);
    let mut brain = TurretInvisibleBrain::spawn(
        Some("breach1"),
        Some("target1"),
        Some("brain1"),
        SPAWNFLAG_TURRET_BRAIN_IGNORE_SIGHT,
        0.5,
        1.0,
    )
    .expect("spawn brain");
    assert!(brain.trigger(Some(7), 20.0));
    assert_eq!(brain.enemy, Some(7));
    assert_eq!(
        brain.link([100.0, 0.0, 0.0], [100.0, 0.0, 0.0], None),
        Some(7)
    );
    let out = brain.think(
        22.0,
        2,
        [0.0, 0.0, 0.0],
        true,
        true,
        100.0,
        [180.0, -10.0, -10.0],
        [220.0, 10.0, 10.0],
        true,
    );
    assert!(out.breach_move_angles.is_some());
    assert!(out.fire_breach);

    // 2 & 3. trigger_ctf_teleport + info_ctf_teleport_destination
    assert_eq!(
        ctf_teleport_destination_origin([10.0, 20.0, 30.0]),
        [10.0, 20.0, 46.0]
    );
    assert_eq!(
        ctf_teleport_noise_origin([0.0, 0.0, 0.0], [10.0, 20.0, 30.0]),
        [5.0, 10.0, 15.0]
    );
    let tel = spawn_trigger_ctf_teleport(Some("dest1"), [0.0; 3], [64.0; 3]).unwrap();
    assert_eq!(tel.noise_sound, "world/hum1.wav");
    let plan = ctf_teleport_touch_plan([10.0, 20.0, 30.0], [0.0, 90.0, 0.0], Some(1), true);
    assert_eq!(plan.velocity, [0.0; 3]);
    assert_eq!(plan.pm_time, 20);
    assert_eq!(plan.pm_flags, PMF_TIME_TELEPORT);
    assert_eq!(plan.dropped_flag, Some(1));
    assert_eq!(plan.relocated_sphere_origin, Some([10.0, 20.0, 30.0]));

    // 4-8. func_animation, info_nav_lock, misc_hologram, misc_lavaball, misc_player_mannequin
    let mut anim =
        FuncAnimationState::spawn(true, 0, 10, 12, 20, 22, 100.0, 100.0, false, false).unwrap();
    anim.use_toggle();
    assert_eq!(anim.step(1.0), 20);
    assert_eq!(anim.step(1.2), 21);

    let flags = nav_lock_toggle_door(SVF_DOOR, 0).unwrap();
    assert_ne!(flags & FL_LOCKED, 0);
    let flags2 = nav_lock_toggle_door(SVF_DOOR, flags).unwrap();
    assert_eq!(flags2 & FL_LOCKED, 0);
    assert!(nav_lock_toggle_door(0, 0).is_err());

    let holo = misc_hologram_think(100.0, 0.1, 0.5);
    assert!((holo.yaw - 110.0).abs() < 1e-9);
    assert!((holo.alpha - hologram_alpha(0.5)).abs() < 1e-9);

    assert_eq!(lavaball_speed(0.0), 185.0);
    let fly = lavaball_fire_fly([0.0; 3], 0.0, 0, 0.0, 0.0, [0.0; 3], 0.0, 0.5);
    assert_eq!(fly.velocity[2], 185.0 * 1.75);
    let touch = lavaball_touch(SPAWNFLAG_LAVABALL_NO_EXPLODE, false, 0);
    assert!(touch.free);
    assert!(!touch.explode);

    let man = PlayerMannequinState::spawn(10.0, 2, 1, None, None, 0.0, 0.0, 256);
    assert_eq!(man.setup.model, "players/male/tris.md2");

    for cn in [
        "func_animation",
        "info_nav_lock",
        "misc_hologram",
        "misc_lavaball",
        "misc_player_mannequin",
    ] {
        assert!(
            RERELEASE_ENTITY_CLASSNAMES.contains(&cn),
            "missing classname in RERELEASE_ENTITY_CLASSNAMES: {cn}"
        );
    }

    let all_horde: HashSet<&str> = WAVE_POOLS.iter().flat_map(|p| p.iter().copied()).collect();
    for expected in [
        "monster_gekk",
        "monster_stalker",
        "monster_guncmdr",
        "monster_daedalus",
        "monster_arachnid",
        "monster_shambler",
        "monster_carrier",
        "monster_widow",
    ] {
        assert!(
            all_horde.contains(expected),
            "WAVE_POOLS missing {expected}"
        );
    }
}

struct MockBoltHost {
    now: f64,
    next_id: i32,
    origins: HashMap<i32, [f64; 3]>,
    healths: HashMap<i32, f64>,
    gib_healths: HashMap<i32, f64>,
    dodges: Vec<BoltDodge>,
    damages: Vec<BoltDamage>,
    schedules: Vec<(i32, f64, String)>,
    beams: Vec<BeamPlan>,
    trace_hit: Option<(i32, [f64; 3])>,
}

impl BoltLiveHost for MockBoltHost {
    fn now(&self) -> f64 {
        self.now
    }
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    fn rerelease(&self) -> bool {
        false
    }
    fn spawn_projectile(&mut self, spawn: &ProjectileSpawn, _touch_name: Option<&str>) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        self.origins.insert(id, spawn.origin);
        id
    }
    fn spawn_pain_daemon(&mut self, _owner: i32, _enemy: i32, _damage: f64, _now: f64) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    fn schedule(&mut self, entity: i32, delay: f64, callback: &str) {
        self.schedules.push((entity, delay, callback.to_string()));
    }
    fn remove(&mut self, entity: i32) {
        self.origins.remove(&entity);
    }
    fn set_velocity_and_angles(&mut self, _entity: i32, _velocity: [f64; 3], _angles: [f64; 3]) {}
    fn set_effect_bit(&mut self, _entity: i32, _bit: i32, _enabled: bool) {}
    fn emit_effect(&mut self, _origin: [f64; 3], _effect: &EffectPlan) {}
    fn emit_sound(&mut self, _entity: i32, _sound: &str) {}
    fn apply_damage(&mut self, damage: &BoltDamage) {
        self.damages.push(*damage);
        let h = *self.healths.get(&damage.target).unwrap_or(&0.0) - damage.amount;
        self.healths.insert(damage.target, h);
    }
    fn apply_radius_damage(&mut self, _damage: &BoltRadiusDamage) {}
    fn check_dodge(&mut self, dodge: &BoltDodge) {
        self.dodges.push(*dodge);
    }
    fn player_noise_for_actor(&mut self, _owner: i32, _origin: [f64; 3]) {}
    fn entity_origin(&self, entity: i32) -> Option<[f64; 3]> {
        self.origins.get(&entity).copied()
    }
    fn entity_health(&self, entity: i32) -> Option<f64> {
        self.healths.get(&entity).copied()
    }
    fn entity_is_player(&self, _entity: i32) -> bool {
        false
    }
    fn entity_view_height(&self, _entity: i32) -> f64 {
        22.0
    }
    fn entity_bounds_center(&self, entity: i32) -> [f64; 3] {
        *self.origins.get(&entity).unwrap_or(&[0.0; 3])
    }
    fn monster_gib_health(&self, entity: i32) -> f64 {
        *self.gib_healths.get(&entity).unwrap_or(&-40.0)
    }
    fn trace(&self, _start: [f64; 3], end: [f64; 3], _ignore: i32, _mask: i32) -> BoltTrace {
        if let Some((hit_id, hit_pos)) = self.trace_hit {
            BoltTrace {
                fraction: 0.25,
                end: hit_pos,
                contents: 0,
                kind: TRACE_Q2,
                hit: Some(hit_id),
                plane: true,
                plane_normal: [-1.0, 0.0, 0.0],
                surface: false,
                surface_name: String::new(),
                surface_flags: 0,
                surface_value: 0,
                q3_surface_flags: 0,
            }
        } else {
            BoltTrace {
                fraction: 1.0,
                end,
                contents: 0,
                kind: TRACE_Q2,
                hit: None,
                plane: false,
                plane_normal: [0.0; 3],
                surface: false,
                surface_name: String::new(),
                surface_flags: 0,
                surface_value: 0,
                q3_surface_flags: 0,
            }
        }
    }
    fn emit_beam(&mut self, beam: &BeamPlan) {
        self.beams.push(*beam);
    }
}

#[test]
fn q2_missionpack_tracker_fly_and_pain_daemon_gib_overkill() {
    assert!((tracker_fly_schedule() - 0.1).abs() < 1e-9);
    let host = MockBoltHost {
        now: 1.0,
        next_id: 100,
        origins: HashMap::from([(1, [0.0; 3]), (2, [100.0, 0.0, 0.0])]),
        healths: HashMap::from([(2, 5.0)]),
        gib_healths: HashMap::from([(2, -80.0)]),
        dodges: Vec::new(),
        damages: Vec::new(),
        schedules: Vec::new(),
        beams: Vec::new(),
        trace_hit: None,
    };
    let mut live = Q2MissionPackBoltsLive::new(host);
    let services = Q2GameServices {
        edition: Edition::Classic,
    };
    live.fire_tracker(
        (1, 0),
        &services,
        [0.0; 3],
        [1.0, 0.0, 0.0],
        30.0,
        450.0,
        Some((2, 0)),
    );
    assert_eq!(live.trackers.len(), 1);
    assert!(!live.host.dodges.is_empty());
    let bolt_id = *live.trackers.keys().next().unwrap();
    live.tracker_fly_think(bolt_id);
    assert!(live
        .host
        .schedules
        .iter()
        .any(|(id, delay, _)| *id == bolt_id && (*delay - 0.1).abs() < 1e-9));

    let daemon = live.spawn_tracker_pain_daemon(1, 2, 100.0, [100.0, 0.0, 0.0]);
    live.tracker_pain_daemon_think(daemon);
    let max_dmg = live
        .host
        .damages
        .iter()
        .map(|d| d.amount)
        .fold(0.0_f64, f64::max);
    assert!(
        max_dmg >= 80.0,
        "expected gib overkill damage >= 80 (-gib_health), got {max_dmg}"
    );
}

#[test]
fn q2_missionpack_heat_beam_traces_and_applies_damage() {
    let host = MockBoltHost {
        now: 2.0,
        next_id: 200,
        origins: HashMap::from([(1, [0.0; 3]), (2, [120.0, 0.0, 0.0])]),
        healths: HashMap::from([(2, 100.0)]),
        gib_healths: HashMap::from([(2, -40.0)]),
        dodges: Vec::new(),
        damages: Vec::new(),
        schedules: Vec::new(),
        beams: Vec::new(),
        trace_hit: Some((2, [120.0, 0.0, 0.0])),
    };
    let mut live = Q2MissionPackBoltsLive::new(host);
    let services = Q2GameServices {
        edition: Edition::Classic,
    };
    live.fire_heat_beam(
        (1, 0),
        &services,
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0; 3],
        15.0,
        20.0,
    );
    assert_eq!(live.host.damages.len(), 1);
    assert_eq!(live.host.damages[0].target, 2);
    assert!((live.host.damages[0].amount - 15.0).abs() < 1e-6);
    assert!(!live.host.beams.is_empty());
}

// ---------------------------------------------------------------------------
// 3. LMCTF 6.0 fixes
// ---------------------------------------------------------------------------

#[test]
fn lmctf_chat_macros_and_location_match_g_replace_c() {
    let landmarks = [
        LmctfLandmark {
            classname: "weapon_railgun",
            pickup_name: Some("Railgun"),
            message: None,
            origin: [40.0, 0.0, 0.0],
            spawnflags: 0,
            visible: true,
            is_item: true,
            carried_by_speaker: false,
        },
        LmctfLandmark {
            classname: "info_position",
            pickup_name: None,
            message: Some("Upper Bridge"),
            origin: [10.0, 0.0, 0.0],
            spawnflags: 0,
            visible: false,
            is_item: false,
            carried_by_speaker: false,
        },
    ];
    let loc = lmctf_replace_location([0.0; 3], None, None, &landmarks, false, true);
    let pos = lmctf_replace_location([0.0; 3], None, None, &landmarks, true, false);
    assert!(loc.contains("Railgun"), "expected LOS Railgun, got {loc}");
    assert!(
        pos.contains("Upper Bridge"),
        "expected non-LOS info_position, got {pos}"
    );

    let ctx = LmctfChatContext {
        location: &loc,
        position: &pos,
        armor: 75,
        armor_name: "Combat Armor",
        power_armor_kind: "shield",
        power_armor_cells: 40,
        health: 90,
        max_health: 100,
        nearby_health: 25,
        rune: "Haste Artifact",
        weapon: "Railgun",
        ammo_count: 10,
        ammo_name: "Slugs",
        nearby_weapon: "Rocket Launcher",
        team: 1,
        flag_status: "Red flag at base",
        crosshair_player: "Bitterman",
        carrier_name: "Ranger",
        carrier_location: "Red Base",
        userinfo: "",
    };
    let out = lmctf_string_replace("%a|%h|%w|%l|%p|%c|%f|%n|%r|%v|%z", &ctx);
    assert!(out.contains("Combat Armor"));
    assert!(out.contains("power shield"));
    assert!(out.contains("Railgun"));
    assert!(out.contains("Upper Bridge"));
    assert!(out.contains("Ranger"));
    assert!(out.contains("Red flag at base"));
    assert!(out.contains("red"));
    assert!(out.contains("Haste Artifact"));
    assert!(out.contains("Bitterman"));
    assert!(out.ends_with('|'), "unknown %z must expand to empty string");
}

#[test]
fn lmctf_grapple_attach_rules_votes_and_railgun_shootout() {
    assert!(LmctfGrapple::can_attach_classname(
        "worldspawn",
        false,
        true
    ));
    assert!(LmctfGrapple::can_attach_classname(
        "func_door",
        false,
        false
    ));
    assert!(!LmctfGrapple::can_attach_classname(
        "item_health",
        false,
        false
    ));
    assert!(LmctfGrapple::team_can_attach(Some(1), None));
    assert!(!LmctfGrapple::team_can_attach(Some(1), Some(1)));
    assert!(LmctfGrapple::team_can_attach(Some(1), Some(2)));

    let mut vote = LmctfVote::new();
    let mut ballot = 0;
    assert!(vote.start_jump_level(4, 10.0, &mut ballot).unwrap());
    assert_eq!(vote.kind, LmctfVoteKind::JumpLevel);
    let mut vote_ref = LmctfVote::new();
    let mut ballot_ref = 0;
    assert!(vote_ref.start_ref_player(4, 10.0, &mut ballot_ref).unwrap());
    assert_eq!(vote_ref.kind, LmctfVoteKind::RefPlayer);
    let menu = LmctfVote::new().menu(0);
    assert!(menu
        .iter()
        .any(|e| e.command.as_deref() == Some("lmctf-vote jump")));
    assert!(menu
        .iter()
        .any(|e| e.command.as_deref() == Some("lmctf-vote ref")));

    // Check LMCTF spawn routing for info_position and 59 HP hook bolt constant.
    assert_eq!(
        quake_content::q2_lmctf_runtime::lmctf_spawn_route("info_position"),
        quake_content::q2_lmctf_runtime::LmctfSpawnRoute::Position
    );
    assert_eq!(HOOK_HEALTH, 59);

    // Gate 2/4: `minutes >= 1` ticks emit ONLY the minute countdown line, while
    // `minutes == 0` emits the frag-limit line (`lmctf60/g_tourney.c:411-419`).
    let mut tourney = LmctfMatch::new();
    tourney.start(1.0, 0.0, false);
    tourney.remaining = 0;
    let start_frag_only = tourney.frame(1.0, 0, 0, 0, 15, 0.0);
    assert!(start_frag_only
        .messages
        .contains(&"15 frags until match ends.\n".to_string()));
    assert!(!start_frag_only
        .messages
        .iter()
        .any(|s| s.contains("minutes until match ends")));

    tourney.remaining = 120;
    let tick_2min = tourney.frame(2.0, 0, 0, 5, 15, 10.0);
    assert!(tick_2min
        .messages
        .contains(&"2 minutes until match ends.\n".to_string()));
    assert!(!tick_2min
        .messages
        .iter()
        .any(|s| s.contains("frags until match ends")));

    // Gate 2/4: `launch_live` spawns a 59 HP hook bolt bound to `lmctf:hook_touch` AND
    // `lmctf:hook_die`, plays `"weapons/grapple/grfire.wav"`, and `gravity_scale` returns
    // `0` when latched `< 50u` and `1` otherwise.
    let mut game = Q2Foundation::new(MockQ2Host::new(10.0, 1), Q2GameOptions::classic_coop(1));
    let player = game.create("player", Vec::new());
    let hook = {
        let mut mp = LiveMpHost::new(&mut game);
        let mut equip = LmctfGrappleEquipment::new();
        equip
            .launch_live(&mut mp, &player, "right")
            .expect("hook spawned")
    };
    let hook_ent = game.entity(&hook).expect("hook entity exists");
    assert_eq!(hook_ent.health, 59.0);
    assert_eq!(hook_ent.touch.as_deref(), Some(HOOK_TOUCH_CALLBACK));
    assert_eq!(hook_ent.die.as_deref(), Some(HOOK_DIE_CALLBACK));
    assert!(
        game.host()
            .emitted
            .iter()
            .any(|ev| ev.contains("weapons/grapple/grfire.wav")),
        "launch_live must emit weapons/grapple/grfire.wav"
    );

    let mut grapple = LmctfGrapple::from_shared(None, 0);
    let key = (player.slot() as i32, player.generation() as i32);
    assert_eq!(grapple.gravity_scale(key), 1);
    {
        let st = grapple.equipment.as_mut().unwrap().state(key);
        st.hook_state = 2;
        st.hook_length = 40.0;
    }
    assert_eq!(grapple.gravity_scale(key), 0);
    {
        let st = grapple.equipment.as_mut().unwrap().state(key);
        st.hook_length = 60.0;
    }
    assert_eq!(grapple.gravity_scale(key), 1);

    let mut m = LmctfMatch::new();
    m.start_railgun_shootout(60.0, 1.0);
    assert_eq!(m.phase, MatchPhase::RailgunCountdown);
    assert_eq!(m.remaining, 16);
    assert!(LmctfMatch::one_man_left(1));
    assert!(!LmctfMatch::one_man_left(2));
    assert!(m.finish_railgun_shootout("Alpha").contains("Alpha"));

    let mvps = compute_lmctf_mvps(&[
        LmctfMvpCandidate {
            name: "Sarge".into(),
            team: 1,
            defense_flag: 3,
            ..Default::default()
        },
        LmctfMvpCandidate {
            name: "Anarki".into(),
            team: 2,
            captures: 2,
            ..Default::default()
        },
    ]);
    assert_eq!(mvps.defense_mvp_team, Some(1));
    assert_eq!(lmctf_team_string(mvps.defense_mvp_team.unwrap()), "red");
    assert_eq!(mvps.offense_mvp_team, Some(2));
}

// ---------------------------------------------------------------------------
// 4. Q3 lower-crate fixes: hitscan Q3TraceHost + spread + Gauntlet + Tourney + Arenas
// ---------------------------------------------------------------------------

struct WallTraceHost {
    wall_x: f64,
    surface_flags: i32,
    rng_seq: Vec<f64>,
    idx: usize,
}

impl Q3TraceHost for WallTraceHost {
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        _mins: [f64; 3],
        _maxs: [f64; 3],
        _excluded: &[usize],
        _mask: i32,
    ) -> Q3TraceResult {
        let dx = end[0] - start[0];
        if dx > 0.0 && start[0] < self.wall_x && end[0] >= self.wall_x {
            let t = (self.wall_x - start[0]) / dx;
            return Q3TraceResult {
                fraction: t,
                end: [
                    start[0] + dx * t,
                    start[1] + (end[1] - start[1]) * t,
                    start[2] + (end[2] - start[2]) * t,
                ],
                normal: [-1.0, 0.0, 0.0],
                surface_flags: self.surface_flags,
                contents: 1,
                entity_num: None,
            };
        }
        Q3TraceResult {
            fraction: 1.0,
            end,
            normal: [-1.0, 0.0, 0.0],
            surface_flags: 0,
            contents: 0,
            entity_num: None,
        }
    }

    fn random(&mut self) -> f64 {
        let v = self.rng_seq[self.idx % self.rng_seq.len()];
        self.idx += 1;
        v
    }
}

#[test]
fn q3_hitscan_respects_bsp_wall_occlusion_noimpact_spread_and_gauntlet() {
    let mut pool = EntityPool::new("baseq3", 8);
    pool.entities[0].inuse = true;
    pool.entities[1].inuse = true;
    pool.entities[1].health = 100;
    pool.entities[1].origin = quake_contracts::math::Vec3 {
        x: 100.0,
        y: 0.0,
        z: 0.0,
    };
    let attack = WeaponAttack {
        muzzle: [0.0, 0.0, 0.0],
        forward: [1.0, 0.0, 0.0],
        right: [0.0, 1.0, 0.0],
        up: [0.0, 0.0, 1.0],
        quad: 1.0,
    };

    let mut wall = WallTraceHost {
        wall_x: 50.0,
        surface_flags: 0,
        rng_seq: vec![0.125, 0.9, 0.8],
        idx: 0,
    };
    let rt = HitscanRuntime::new(false, 0);
    let mut atk = attack;
    let out = rt
        .bullet_fire_with_host(
            &mut pool,
            &mut wall,
            0,
            1000,
            0,
            &mut atk,
            DEFAULT_BULLET_SPREAD,
            7.0,
        )
        .unwrap();
    assert_eq!(out.hit_slot, None);
    assert_eq!(pool.entities[1].health, 100);
    assert!((out.impact_end[0] - 50.0).abs() < 1e-4);
    assert!(
        out.impact_end[1].abs() > 1e-4 || out.impact_end[2].abs() > 1e-4,
        "expected non-zero polar spread lateral offset"
    );
    assert!(pool
        .entities
        .iter()
        .any(|e| e.inuse && e.event == EV_BULLET_HIT_WALL));

    let mut pool_sky = EntityPool::new("baseq3", 8);
    pool_sky.entities[0].inuse = true;
    let mut sky = WallTraceHost {
        wall_x: 50.0,
        surface_flags: SURF_NOIMPACT,
        rng_seq: vec![0.25, 0.5, 0.5],
        idx: 0,
    };
    let wrt = WeaponRuntime::new(false, 3.0, 0);
    wrt.fire_live_with_host(&mut pool_sky, &mut sky, 0, 1000, 0, WP_MACHINEGUN, &attack)
        .unwrap();
    assert!(!pool_sky
        .entities
        .iter()
        .any(|e| e.inuse && e.event == EV_BULLET_HIT_WALL));

    let mut pool_g = EntityPool::new("baseq3", 8);
    pool_g.entities[0].inuse = true;
    pool_g.entities[1].inuse = true;
    pool_g.entities[1].health = 100;
    pool_g.entities[1].origin = quake_contracts::math::Vec3 {
        x: 24.0,
        y: 0.0,
        z: 0.0,
    };
    wrt.fire_live(&mut pool_g, 0, 1000, 0, WP_GAUNTLET, &attack)
        .unwrap();
    assert_eq!(pool_g.entities[1].health, 50);
    assert!(pool_g
        .entities
        .iter()
        .any(|e| e.inuse && e.event == EV_MISSILE_HIT));
}

#[test]
fn q3_tourney_promotes_spectator_free_and_skips_scoreboard() {
    let candidates = [
        RankInput {
            client_num: 0,
            team: TEAM_SPECTATOR,
            score: 0,
            spectator_time: 100,
            spectator_client: 0,
            spectator_state: SPECTATOR_SCOREBOARD,
            connected: 2,
        },
        RankInput {
            client_num: 1,
            team: TEAM_SPECTATOR,
            score: 0,
            spectator_time: 200,
            spectator_client: 0,
            spectator_state: SPECTATOR_FREE,
            connected: 2,
        },
        RankInput {
            client_num: 2,
            team: TEAM_SPECTATOR,
            score: 0,
            spectator_time: 50,
            spectator_client: 0,
            spectator_state: SPECTATOR_NOT,
            connected: 2,
        },
    ];
    // Slot 0 is SPECTATOR_SCOREBOARD (skipped); slot 1 (SPECTATOR_FREE) beats or is eligible;
    // verify SPECTATOR_SCOREBOARD is never picked even with earlier spectator_time.
    let only_free_and_scoreboard = [candidates[0], candidates[1]];
    assert_eq!(
        select_tournament_candidate(&only_free_and_scoreboard),
        Some(1)
    );
}

#[test]
fn q3_perfect_score_and_postgame_stats() {
    assert_eq!(perfect_score(true, 0, Some(0)), 1);
    assert_eq!(perfect_score(true, 1, Some(0)), 0);
    assert_eq!(perfect_score(false, 0, Some(1)), 0);

    let stats = PostgameStats {
        accuracy: 62,
        impressive: 3,
        excellent: 2,
        defend: 1,
        assist: 4,
        gauntlet: 1,
        score: 20,
        perfect: 1,
        score1: 20,
        score2: 12,
        level_time: 180_000,
        captures: 3,
    };
    let text = ArenaRuntime::postgame_text(true, 2, 0, false, Some(&stats), &[]);
    assert!(text.starts_with("postgame "));
    assert!(text.contains(" 62 3 2 1 4 1 20 1 20 12 180000 3"));
    let base_text = ArenaRuntime::postgame_text(false, 2, 0, false, Some(&stats), &[]);
    assert_eq!(base_text, "postgame 2 0 62 3 2 1 20 1");
}
