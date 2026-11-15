// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-context cells.
use super::*;
#[test]
fn cvar_update_and_write() {
    let mut c = BotCvar::new();
    c.register("bot_rocketjump", Some(("1", 1.0, 1, 7)));
    assert_eq!(c.value, "1");
    assert_eq!(c.integer_value, 1);
    c.update_from(Some(("0", 0.0, 0, 7)));
    assert_eq!(
        c.integer_value, 1,
        "same modification count must not update"
    );
    c.update_from(Some(("0", 0.0, 0, 8)));
    assert_eq!(c.integer_value, 0);
    assert!(c.write_integer(42.0).is_ok());
    assert_eq!(c.integer_value, 42);
    assert!(c.write_integer(1e20).is_err());
}
#[test]
fn cvar_defaults() {
    let c = BotCvar::new();
    assert_eq!(c.value, "");
    assert_eq!(c.modification_count, 0);
}

#[test]
fn cvar_save_restore_matches_oracle() {
    let mut c = BotCvar::new();
    c.register("bot_rocketjump", Some(("1", 1.0, 1, 7)));
    let saved = c.capture_save_state();
    assert_eq!(saved["name"], "bot_rocketjump");
    assert_eq!(saved["value"], "1");
    assert_eq!(saved["integerValue"], 1);
    let mut fresh = BotCvar::new();
    fresh.restore_save_state(&saved).expect("restore");
    assert_eq!(fresh.name.as_deref(), Some("bot_rocketjump"));
    assert_eq!(fresh.value, "1");
    assert_eq!(fresh.numeric_value, 1.0);
    assert_eq!(fresh.integer_value, 1);
    assert_eq!(fresh.modification_count, 7);
    // Empty (null) name round-trips.
    let empty = BotCvar::new();
    let saved = empty.capture_save_state();
    let mut fresh = BotCvar::new();
    fresh.restore_save_state(&saved).expect("restore");
    assert_eq!(fresh.name, None);
    // Overlong cached value is rejected.
    let mut bad = serde_json::json!({
        "name": null, "value": "x".repeat(300),
        "numericValue": 0.0, "integerValue": 0, "modificationCount": 0,
    });
    let mut fresh = BotCvar::new();
    assert!(fresh.restore_save_state(&bad).is_err());
    bad["value"] = serde_json::json!("ok");
    fresh.restore_save_state(&bad).expect("restore");
    assert_eq!(fresh.value, "ok");
}

#[test]
fn context_save_restore_matches_oracle() {
    let mut ctx = GameAiContext::new();
    ctx.states.acquire(3).enemy = 9;
    ctx.states.acquire(3).inuse = true;
    ctx.states.acquire(3).think_time = 12.5;
    ctx.states.acquire(3).team_leader = "alice".to_string();
    assert_eq!(ctx.states.slot_count(), 128);
    ctx.time = 12.5;
    ctx.regular_update_time = 3.0;
    ctx.num_bots = 4;
    ctx.interbreed = true;
    ctx.interbreed_match_count = 9;
    ctx.node_switches.push("a".to_string());
    ctx.deathmatch.gametype = 5;
    ctx.deathmatch.maxclients = 8;
    ctx.deathmatch.last_teleport_time = 7.5;
    ctx.deathmatch.max_bsp_model_index = 42;
    ctx.deathmatch.alternate_routes_setup = true;
    ctx.deathmatch.ctf_red_flag.area = 11;
    ctx.deathmatch.last_teleport_origin.x = 1.0;
    ctx.team.num_team_mates_max_clients = 3;
    ctx.team.task_preferences[2].name = "bob".to_string();
    ctx.team.task_preferences[2].preference = 1;
    ctx.chat.max_clients.insert("pb".to_string(), 16);
    ctx.command.set_not_leader(1, true);
    {
        let cell = ctx.cvar("bot_test");
        cell.register("bot_test", Some(("5", 5.0, 5, 2)));
    }
    assert_eq!(ctx.game_type(), 5);
    assert_eq!(ctx.max_clients(), 8);
    let saved = ctx.capture_save_state();
    let mut fresh = GameAiContext::new();
    fresh.restore_save_state(&saved).expect("restore");
    assert_eq!(fresh.time, 12.5);
    assert_eq!(fresh.regular_update_time, 3.0);
    assert_eq!(fresh.num_bots, 4);
    assert!(fresh.interbreed);
    assert_eq!(fresh.interbreed_match_count, 9);
    assert_eq!(fresh.node_switches, vec!["a".to_string()]);
    assert_eq!(fresh.deathmatch.gametype, 5);
    assert_eq!(fresh.deathmatch.maxclients, 8);
    assert_eq!(fresh.deathmatch.last_teleport_time, 7.5);
    assert_eq!(fresh.deathmatch.max_bsp_model_index, 42);
    assert!(fresh.deathmatch.alternate_routes_setup);
    assert_eq!(fresh.deathmatch.ctf_red_flag.area, 11);
    assert_eq!(fresh.deathmatch.last_teleport_origin.x, 1.0);
    assert_eq!(fresh.team.num_team_mates_max_clients, 3);
    assert_eq!(fresh.team.task_preferences[2].name, "bob");
    assert_eq!(fresh.team.task_preferences[2].preference, 1);
    assert_eq!(fresh.chat.max_clients.get("pb"), Some(&16));
    assert_eq!(fresh.states.get(3).expect("state").enemy, 9);
    assert!(fresh.states.get(3).expect("state").inuse);
    assert_eq!(fresh.states.get(3).expect("state").think_time, 12.5);
    assert_eq!(fresh.states.get(3).expect("state").team_leader, "alice");
    assert!(fresh.states.get(4).is_none());
    assert!(fresh.command.is_not_leader(1));
    assert_eq!(fresh.cvars.get("bot_test").expect("cell").value, "5");
    // Capture is a fixpoint.
    assert_eq!(fresh.capture_save_state(), saved);
    // Tampered extent is rejected.
    let mut bad = saved.clone();
    bad["deathmatch"]["waypoints"] = serde_json::json!([]);
    let mut fresh2 = GameAiContext::new();
    assert!(fresh2.restore_save_state(&bad).is_err());
    // Duplicate cvar cells are rejected.
    let mut bad = saved.clone();
    bad["cvars"] = serde_json::json!([
        { "name": "x", "state": BotCvar::new().capture_save_state() },
        { "name": "x", "state": BotCvar::new().capture_save_state() },
    ]);
    let mut fresh3 = GameAiContext::new();
    assert!(fresh3.restore_save_state(&bad).is_err());
}
