// SPDX-License-Identifier: GPL-2.0-or-later
//! Regression tests covering every audited fix in `quake-bots`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_bots::behavior::director::{
    DirectorHost, DirectorOptions, DirectorRound, RoundPhase, SourceBotDirector,
};
use quake_bots::behavior::library::log::BotLogStream;
use quake_bots::behavior::library::weights::BotRandom;
use quake_bots::behavior::q3::ai_context::GameAiContext;
use quake_bots::behavior::q3::ai_state::{AiNode, BotActivateGoal};
use quake_bots::behavior::q3::library::{BotLibrary, SourceBotLibraryOptions};
use quake_bots::behavior::rerelease::aim::BotAimState;
use quake_bots::behavior::rerelease::brain::{
    BotBrain, BotBrainConfig, BotGameMode, BotMovement, ExplicitGoal,
};
use quake_bots::behavior::rerelease::checkpoint::{
    read_rerelease_behavior, write_rerelease_behavior, PendingChatCheckpoint,
    RereleaseBehaviorCheckpoint,
};
use quake_bots::behavior::rerelease::data::knowledge::{BotDataFiles, BotKnowledge};
use quake_bots::behavior::rerelease::nav::{NavGraphLink, NavLinkType, NavPath, NavTraversal};
use quake_bots::behavior::rerelease::path_follow::BotPathState;
use quake_bots::behavior::rerelease::profile::BotChatEvent;
use quake_bots::behavior::rerelease::rng::Xorshift32;
use quake_bots::behavior::rerelease::senses::BotAwareness;
use quake_bots::behavior::rerelease::world::BotUsercmd;
use quake_contracts::identity::{create_identity_owner, IdentityOwner, OwnedActor};
use quake_contracts::math::Vec3;
use quake_contracts::session::SavedActorId;

struct FixedRng;
impl BotRandom for FixedRng {
    fn next_int(&mut self) -> i64 {
        1
    }
}

struct NullLog;
impl BotLogStream for NullLog {
    fn write(&mut self, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn flush(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn close(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn make_library() -> BotLibrary {
    BotLibrary::new(SourceBotLibraryOptions {
        files: Rc::new(|path| {
            (path.ends_with("weapons.c") || path.ends_with("items.c")).then(Vec::new)
        }),
        random: Rc::new(RefCell::new(FixedRng)),
        debug: false,
        print: Rc::new(|_, _| {}),
        client_command: Rc::new(|_, _| {}),
        open_log: Rc::new(|_| Ok(Box::new(NullLog))),
        resume_log: None,
    })
}

fn make_host(
    product: &'static str,
    max_clients: usize,
    actor_slot0: Option<OwnedActor>,
) -> DirectorHost {
    let provider = "test:bots".to_string();
    DirectorHost {
        allocate_client: Box::new(|| 0),
        actor: Box::new(move |client| {
            if client == 0 {
                actor_slot0.clone()
            } else {
                None
            }
        }),
        encode_command: Box::new(|_, cmd| (cmd.clone(), None)),
        snapshot_entity: Box::new(|_, _| -1),
        console_message: Box::new(|_| None),
        point_contents: Box::new(|_| 0),
        max_clients,
        entity_count: 64,
        product,
        provider,
        entity_generation: Box::new(|_| Some(1)),
    }
}

fn make_round() -> DirectorRound {
    DirectorRound {
        setup: Box::new(|| Ok(())),
        load_map: Box::new(|| Ok(())),
        initialize_bots: Box::new(|_| {}),
        start_frame: Box::new(|_| {}),
    }
}

fn make_owned_actor(
    owner: &IdentityOwner,
    slot: u32,
    generation: u32,
    owner_ns: &str,
) -> OwnedActor {
    owner.owned_actor(owner.actor(slot, generation), format!("{owner_ns}:bots"))
}

#[test]
fn director_clear_goal_actually_clears_activate_goal_stack() {
    let id_owner = create_identity_owner("test-clear-goal");
    let actor = make_owned_actor(&id_owner, 0, 1, "test");
    let states = Rc::new(RefCell::new(GameAiContext::new()));
    {
        let mut ctx = states.borrow_mut();
        ctx.time = 12.5;
        let st = ctx.states.acquire(0);
        st.inuse = true;
        st.ai_node = Some(AiNode::SeekActivateEntity);
        let mut goal = BotActivateGoal::new();
        goal.inuse = true;
        goal.next = None;
        st.activate_goal_heap.push(goal);
        st.activate_stack = Some(0);
    }
    let mut director = SourceBotDirector::new(
        DirectorOptions {
            host: make_host("baseq3", 8, Some(actor)),
            library: make_library(),
            entities: "{ \"classname\" \"worldspawn\" }".to_string(),
            restoring: false,
            states: states.clone(),
            reset_avoid_reach: Box::new(|_| {}),
        },
        make_round(),
    );
    director.load(false);
    assert_eq!(
        director.request_move_to_point(
            0,
            Vec3 {
                x: 100.0,
                y: 200.0,
                z: 0.0
            }
        ),
        2
    );
    // `set_order` -> `clear_activate_and_reset` MUST pop activate_stack and switch SeekActivateEntity -> SeekLtg.
    let ctx = states.borrow();
    let st0 = ctx.states.get(0).expect("client 0 state");
    assert_eq!(st0.activate_stack, None);
    assert_eq!(st0.ai_node, Some(AiNode::SeekLtg));
}

#[test]
fn director_round_restart_lifecycle_and_close() {
    let id_owner = create_identity_owner("test-restart");
    let actor = make_owned_actor(&id_owner, 0, 1, "test");
    let states = Rc::new(RefCell::new(GameAiContext::new()));
    let mut director = SourceBotDirector::new(
        DirectorOptions {
            host: make_host("baseq3", 8, Some(actor.clone())),
            library: make_library(),
            entities: "{ \"classname\" \"worldspawn\" }".to_string(),
            restoring: false,
            states,
            reset_avoid_reach: Box::new(|_| {}),
        },
        make_round(),
    );
    director.load(false);
    assert_eq!(director.round_phase(), RoundPhase::Active);

    let mut shutdown_called = false;
    director
        .begin_round_restart(&mut |restart| {
            shutdown_called = restart;
        })
        .expect("begin_round_restart");
    assert!(shutdown_called);
    assert_eq!(director.round_phase(), RoundPhase::Detached);

    // Mismatched product or max_clients must be rejected.
    assert!(director
        .bind_restarted_round(
            make_host("missionpack", 8, Some(actor.clone())),
            make_round()
        )
        .is_err());
    assert!(director
        .bind_restarted_round(make_host("baseq3", 16, Some(actor.clone())), make_round())
        .is_err());

    director
        .bind_restarted_round(make_host("baseq3", 8, Some(actor)), make_round())
        .expect("bind_restarted_round");
    assert_eq!(director.round_phase(), RoundPhase::Bound);
    // Checkpoint must fail while Bound (not Active).
    assert!(director.try_checkpoint_orchestration().is_err());

    director.resume_round_bots().expect("resume_round_bots");
    assert_eq!(director.round_phase(), RoundPhase::Active);

    let mut closed_clients = Vec::new();
    director.close(false, |client, _| closed_clients.push(client));
    assert!(director.is_closed());
    assert_eq!(closed_clients, vec![0]);
}

#[test]
fn director_restore_orchestration_strictly_rejects_malformed_and_wrong_owner() {
    let id_owner = create_identity_owner("test-orch");
    let actor = make_owned_actor(&id_owner, 0, 1, "test");
    let states = Rc::new(RefCell::new(GameAiContext::new()));
    let mut director = SourceBotDirector::new(
        DirectorOptions {
            host: make_host("baseq3", 8, Some(actor.clone())),
            library: make_library(),
            entities: "{ \"classname\" \"worldspawn\" }".to_string(),
            restoring: false,
            states,
            reset_avoid_reach: Box::new(|_| {}),
        },
        make_round(),
    );
    director.load(false);

    let resolve = |saved: &SavedActorId| {
        if saved.slot == 0 && saved.generation == 1 {
            Some(actor.clone())
        } else {
            None
        }
    };

    // Malformed sequences field must return Err (never silently unwrap_or_default!).
    let malformed = serde_json::json!({ "version": 1, "sequences": "not-a-list" });
    assert!(director
        .try_restore_orchestration(&malformed, &resolve)
        .is_err());

    // Wrong owner must be rejected.
    let wrong_owner = serde_json::json!({
        "version": 1,
        "sequences": [{
            "actor": { "slot": 0, "generation": 1 },
            "owner": "other:bots",
            "next": 7,
        }]
    });
    assert!(director
        .try_restore_orchestration(&wrong_owner, &resolve)
        .is_err());

    // Valid payload succeeds.
    let valid = serde_json::json!({
        "version": 1,
        "sequences": [{
            "actor": { "slot": 0, "generation": 1 },
            "owner": actor.owner().to_string(),
            "next": 7,
        }]
    });
    director
        .try_restore_orchestration(&valid, &resolve)
        .expect("valid restore_orchestration");
}

#[test]
fn director_capture_and_restore_save_state_v1_and_v2_provenance() {
    let id_owner = create_identity_owner("test-save");
    let actor = make_owned_actor(&id_owner, 0, 1, "test");
    let states = Rc::new(RefCell::new(GameAiContext::new()));
    let mut lib = make_library();
    lib.setup();
    let mut director = SourceBotDirector::new(
        DirectorOptions {
            host: make_host("baseq3", 8, Some(actor.clone())),
            library: lib,
            entities: "{ \"classname\" \"worldspawn\" }".to_string(),
            restoring: false,
            states: states.clone(),
            reset_avoid_reach: Box::new(|_| {}),
        },
        make_round(),
    )
    .with_provenance("prov-v2", Some("prov-v1".to_string()));
    director.load(false);

    let saved = director
        .capture_save_state(
            serde_json::json!({ "ai": 1 }),
            serde_json::json!({ "catalog": 2 }),
        )
        .expect("capture_save_state");
    assert_eq!(saved["version"], 2);
    assert_eq!(saved["assets"], "prov-v2");

    // Restore v2 into an inert restoring director.
    let mut restored_v2 = SourceBotDirector::new(
        DirectorOptions {
            host: make_host("baseq3", 8, Some(actor.clone())),
            library: make_library(),
            entities: String::new(),
            restoring: true,
            states: Rc::new(RefCell::new(GameAiContext::new())),
            reset_avoid_reach: Box::new(|_| {}),
        },
        make_round(),
    )
    .with_provenance("prov-v2", Some("prov-v1".to_string()));

    let mut ai_seen = false;
    let mut cat_seen = false;
    restored_v2
        .restore_save_state(
            &saved,
            true,
            None,
            &|s| id_owner.actor(s.slot as u32, s.generation as u32),
            &|s| (s.slot == 0 && s.generation == 1).then(|| actor.clone()),
            &mut |v| {
                ai_seen = v["ai"] == 1;
                Ok(())
            },
            &mut |v| {
                cat_seen = v["catalog"] == 2;
                Ok(())
            },
        )
        .expect("restore v2");
    assert!(restored_v2.is_loaded());
    assert!(ai_seen && cat_seen);

    // Restore v1 using legacy_provenance.
    let mut saved_v1 = saved.clone();
    saved_v1["version"] = serde_json::json!(1);
    saved_v1["assets"] = serde_json::json!("prov-v1");
    let mut restored_v1 = SourceBotDirector::new(
        DirectorOptions {
            host: make_host("baseq3", 8, Some(actor.clone())),
            library: make_library(),
            entities: String::new(),
            restoring: true,
            states: Rc::new(RefCell::new(GameAiContext::new())),
            reset_avoid_reach: Box::new(|_| {}),
        },
        make_round(),
    )
    .with_provenance("prov-v2", Some("prov-v1".to_string()));
    restored_v1
        .restore_save_state(
            &saved_v1,
            true,
            None,
            &|s| id_owner.actor(s.slot as u32, s.generation as u32),
            &|s| (s.slot == 0 && s.generation == 1).then(|| actor.clone()),
            &mut |_| Ok(()),
            &mut |_| Ok(()),
        )
        .expect("restore v1 with legacy_provenance");
    assert!(restored_v1.is_loaded());
}

#[test]
fn rerelease_brain_full_35_field_checkpoint_roundtrip() {
    let settings_txt = "skill medium\n{\n}\n";
    let make_brain = || {
        let files = BotDataFiles {
            weapons: String::new(),
            settings: settings_txt.to_string(),
            characters: String::new(),
            items: String::new(),
            monsters: String::new(),
            interactables: String::new(),
            game_rules: String::new(),
            teams: String::new(),
            chats: String::new(),
            dangers: String::new(),
        };
        let knowledge = BotKnowledge::new(&files, "q2", &|_| None);
        BotBrain::new(BotBrainConfig {
            skill: "medium".to_string(),
            game_mode: BotGameMode {
                game_type: "ctf".to_string(),
                weapon_stay: true,
                has_teams: Some(true),
                team_damage: Some(false),
            },
            game_mode_str: "ctf".to_string(),
            rng: RefCell::new(Xorshift32::new(1337)),
            max_health: 100,
            run_speed: 320.0,
            walk_speed: 160.0,
            movement: BotMovement {
                gravity: 800.0,
                jump_velocity: 270.0,
                jump_air_seconds: 0.7,
                maximum_landing_rise: 40.0,
                start_above: 56.0,
                body_mins: (-16.0, -16.0, -24.0),
                body_maxs: (16.0, 16.0, 32.0),
            },
            on_chat: None,
            weapon_impulse: None,
            on_weapon_select: None,
            human_teammate_near: false,
            knowledge,
        })
    };

    let mut brain = make_brain();
    brain.state.trigger_weapon = 7;
    brain.state.trigger_held_since = 1.25;
    brain.state.trigger_ready_at = 2.5;
    brain.state.target_id = 9;
    brain.state.goal_point = Some((10.0, 20.0, 30.0));
    brain.state.goal_entity_id = 42;
    brain.state.stuck_trips = 2;
    brain.state.goal_is_live = true;
    brain.state.unstick_until = 4.5;
    brain.state.press_until = 3.2;
    brain.state.unstick_side = -1;
    brain.state.explicit_goal_done = false;
    brain.state.explicit_goal_failed = true;
    brain.state.wedge_origin = Some((1.0, 2.0, 3.0));
    brain.state.wedge_since = 5.0;
    brain.state.last_safe_origin = Some((4.0, 5.0, 6.0));
    brain.state.rest_point = Some((7.0, 8.0, 9.0));
    brain.state.rest_until = 6.5;
    brain.state.guard_refusals = 3;
    brain.state.last_guard_refused = true;
    brain.state.gap_jumps = 4;
    brain.state.hazard_frames = 5;
    brain.state.own_objective_home = Some((100.0, 0.0, 0.0));
    brain.state.enemy_objective_home = Some((-100.0, 0.0, 0.0));
    brain.state.objective_role = "attack".to_string();
    brain.state.touch_goal = true;
    brain.state.hold_position = true;
    brain.state.gate_shoot_at = Some((50.0, 50.0, 10.0));
    brain.state.gate_fired_at = 7.75;
    brain.state.coop_regrouping = true;
    brain.state.coop_regroup_at = 8.0;
    brain.state.coop_regroup_until = 12.0;
    brain.state.level_started = true;
    brain.state.check_six_until = 9.0;
    brain.state.check_six_yaw = 180.0;
    brain.state.check_six_next_at = 15.0;
    brain.state.roam_point = Some((200.0, 300.0, 16.0));
    brain.state.roam_until = 22.0;
    brain.state.spawned_once = true;
    brain.state.last_weapon_number = 5;
    brain.state.dead_since = 0.5;
    brain.state.respawn_wait = 1.5;
    brain.state.respawn_press = true;
    brain.state.aim = BotAimState {
        pitch: -12.5,
        yaw: 87.0,
        pitch_velocity: 1.5,
        yaw_velocity: -2.5,
        modifier_until: 14.0,
    };
    brain.state.path_state = BotPathState {
        path: Some(NavPath {
            nodes: vec![0, 1, 2],
            points: vec![(0.0, 0.0, 0.0), (64.0, 0.0, 0.0), (128.0, 0.0, 16.0)],
            links: vec![
                None,
                Some(NavGraphLink {
                    from: 0,
                    to: 1,
                    link_type: NavLinkType::LongJump as i32,
                    traversal: Some(NavTraversal {
                        funnel: (32.0, 0.0, 0.0),
                        start: (16.0, 0.0, 0.0),
                        end: (48.0, 0.0, 8.0),
                    }),
                    entity_bounds: Some(((-16.0, -16.0, 0.0), (16.0, 16.0, 32.0))),
                }),
            ],
            cost: 144.5,
            generation: 3,
            map_digest: "q2dm1-sha".to_string(),
        }),
        index: 1,
        stuck_origin: (10.0, 10.0, 0.0),
        stuck_since: 2.0,
        stuck_count: 1,
        lift_wait_since: 3.0,
        lift_wait_z: 64.0,
        jump_ready_at: 4.0,
        planned_at: 1.0,
    };
    brain.state.awareness = HashMap::from([(
        9,
        BotAwareness {
            id: 9,
            sight: 0.9,
            weapon: 0.4,
            last_contact: 10.0,
            last_seen: 9.8,
            last_heard: 9.5,
            last_known_origin: (80.0, 20.0, 0.0),
        },
    )]);
    brain.state.unreachable_until = HashMap::from([(12, 30.0)]);
    brain.state.objective_home = HashMap::from([(20, (500.0, 0.0, 0.0))]);
    brain.state.said_this_level = HashSet::from(["greeting".to_string()]);
    brain.explicit_goal = Some(ExplicitGoal::Entity {
        owner: "objective".to_string(),
        point: (10.0, 20.0, 30.0),
        entity_id: 42,
    });
    brain.state.last_cmd = BotUsercmd {
        forwardmove: 320,
        sidemove: -160,
        upmove: 200,
        buttons: 3,
        impulse: 7,
        view_angles: (-12.5, 87.0, 0.0),
    };

    let envelope = RereleaseBehaviorCheckpoint {
        version: 1,
        source: "q2-rerelease".to_string(),
        definition: "bot_grunt".to_string(),
        rng: 987654,
        brain: brain.capture_checkpoint(),
        pending_chats: vec![PendingChatCheckpoint {
            time: 15.5,
            event: BotChatEvent {
                locstring: "bot_taunt_1".to_string(),
                kind: "taunt".to_string(),
                delay_ms: 500.0,
                team_only: false,
            },
        }],
    };
    let encoded = write_rerelease_behavior(&envelope);
    let decoded = read_rerelease_behavior(&encoded).expect("decode full rerelease checkpoint");
    assert_eq!(decoded, envelope);

    let mut brain2 = make_brain();
    brain2
        .restore_checkpoint(&decoded.brain)
        .expect("restore_checkpoint");
    assert_eq!(brain2.capture_checkpoint(), brain.capture_checkpoint());

    // Invalid link type (99) and invalid source must be rejected.
    let mut bad_source = encoded.clone();
    bad_source["source"] = serde_json::json!("q3-arena");
    assert!(read_rerelease_behavior(&bad_source).is_err());

    let mut bad_link = encoded;
    bad_link["brain"]["memory"]["pathState"]["path"]["links"][1]["type"] = serde_json::json!(99);
    assert!(read_rerelease_behavior(&bad_link).is_err());
}
