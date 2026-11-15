// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 rules kernels. Pure core of
//! `src/content/q1/base/rules.ts`: client notices, obituary message
//! keys, friendly-fire rolls, and gib thresholds.

/// Suicide score delta.
pub const SUICIDE_SCORE: i32 = -2;
/// Gib health threshold (grenade/rocket).
pub const GIB_THRESHOLD: i32 = -40;
/// Lava gib threshold.
pub const LAVA_GIB_THRESHOLD: i32 = -15;
/// Friendly-fire message roll splits.
pub const FF_QUARTERS: [f64; 4] = [0.25, 0.5, 0.75, 1.0];
/// MG monster obituary keys by classname.
pub const MG_MONSTER_KEYS: [(&str, &str); 16] = [
    ("monster_army", "$qc_ks_grunt"),
    ("monster_demon1", "$qc_ks_fiend"),
    ("monster_dog", "$qc_ks_rottweiler"),
    ("monster_enforcer", "$qc_ks_enforcer"),
    ("monster_fish", "$qc_ks_rotfish"),
    ("monster_hell_knight", "$qc_ks_deathknight"),
    ("monster_ranged_knight", "$qc_ks_deathknight"),
    ("monster_knight", "$qc_ks_knight"),
    ("monster_ogre", "$qc_ks_ogre"),
    ("monster_shalrath", "$qc_ks_vore"),
    ("monster_shambler", "$qc_ks_shambler"),
    ("monster_tarbaby", "$qc_ks_spawn"),
    ("monster_wizard", "$qc_ks_scrag"),
    ("monster_zombie", "$qc_ks_zombie"),
    ("monster_super_shambler", "$mg3_qc_obit_supershambler"),
    ("monster_lava_man", "$mg3_qc_obit_lavaman"),
];

/// MG variant keys.
pub const MG_VARIANT_KEYS: [(&str, &str); 3] = [
    ("monster_dog", "$mg3_qc_obit_demodog"),
    ("monster_ogre", "$mg3_qc_obit_rocketogre"),
    ("monster_tarbaby", "$mg3_qc_obit_slime"),
];

/// MG hazard keys.
pub const MG_HAZARD_KEYS: [(&str, &str); 5] = [
    ("explo_box", "$qc_ks_blew_up"),
    ("trap_shooter", "$qc_ks_spiked"),
    ("trap_spikeshooter", "$qc_ks_spiked"),
    ("fireball", "$qc_ks_lavaball"),
    ("trigger_changelevel", "$qc_ks_tried_leave"),
];

/// Client notice text by edition/event.
pub fn client_notice(classic: bool, event: &str, name: &str, frags: i32) -> String {
    if classic {
        match event {
            "connect" => format!("{name} entered the game\n"),
            "disconnect" => format!("{name} left the game with {frags} frags\n"),
            "suicide" => format!("{name} suicides\n"),
            _ => format!("{name} exited the level\n"),
        }
    } else {
        match event {
            "connect" => "$qc_entered".to_string(),
            "disconnect" => "$qc_left_game".to_string(),
            "suicide" => "$qc_suicides".to_string(),
            _ => "$qc_exited".to_string(),
        }
    }
}

/// Client notice score delta.
pub fn notice_score(event: &str) -> i32 {
    if event == "suicide" {
        SUICIDE_SCORE
    } else {
        0
    }
}

/// Weapon obituary key.
pub fn weapon_obituary(weapon: &str, gib: bool) -> Option<&'static str> {
    match weapon {
        "axe" => Some("$qc_death_ax"),
        "shotgun" => Some("$qc_death_sg"),
        "supershotgun" => Some("$qc_death_dbl"),
        "nailgun" => Some("$qc_death_nail"),
        "supernailgun" => Some("$qc_death_sng"),
        "grenadelauncher" => Some(if gib {
            "$qc_death_gl1"
        } else {
            "$qc_death_gl2"
        }),
        "rocketlauncher" => Some(if gib {
            "$qc_death_rl2"
        } else {
            "$qc_death_rl3"
        }),
        "lightning" => Some("$qc_death_lg2"),
        "ctf:grapple" => Some("$qc_death_hook1"),
        _ => None,
    }
}

/// Gib-gated weapon key.
pub fn gibbed(health: i32) -> bool {
    health < GIB_THRESHOLD
}

/// Friendly-fire message by roll.
pub fn ff_message(roll: f64) -> &'static str {
    if roll < 0.25 {
        "$qc_ff_teammate"
    } else if roll < 0.5 {
        "$qc_ff_glasses"
    } else if roll < 0.75 {
        "$qc_ff_otherteam"
    } else {
        "$qc_ff_friend"
    }
}

/// Suicide message by weapon/roll.
pub fn suicide_message(grenade: bool, roll: f64) -> &'static str {
    if grenade {
        "$qc_suicide_pin"
    } else if roll != 0.0 {
        "$qc_suicide_bored"
    } else {
        "$qc_suicide_loaded"
    }
}

/// Suicide log token.
pub fn suicide_log(grenade: bool) -> &'static str {
    if grenade {
        "grenade"
    } else {
        "rocket"
    }
}

/// Grapple message by roll.
pub fn hook_message(roll: f64) -> &'static str {
    if roll < 0.5 {
        "$qc_death_hook1"
    } else {
        "$qc_death_hook2"
    }
}

/// Lava message by health/roll.
pub fn lava_message(health: i32, roll: f64) -> &'static str {
    if health < LAVA_GIB_THRESHOLD {
        "$qc_death_lava1"
    } else if roll < 0.5 {
        "$qc_death_lava2"
    } else {
        "$qc_death_lava3"
    }
}

/// Drown message by roll.
pub fn drown_message(roll: f64) -> &'static str {
    if roll < 0.5 {
        "$qc_death_drown1"
    } else {
        "$qc_death_drown2"
    }
}

/// MG monster key (variant-aware).
pub fn mg_monster_key(classname: &str, variant: bool) -> Option<&'static str> {
    if variant {
        if let Some((_, key)) = MG_VARIANT_KEYS.iter().find(|(name, _)| *name == classname) {
            return Some(key);
        }
    }
    MG_MONSTER_KEYS
        .iter()
        .find(|(name, _)| *name == classname)
        .map(|(_, key)| *key)
}

// --- Live dispatch (base/rules.ts over Q1EntityServices) ---
// Q1SpawnSelector / Q1LevelRules / Q1Obituary execute against actor /
// host state. Player identity comes from `host.is_player`, bodies from
// actor origins, campaigns from `campaign_flags` fields on the world token.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }

fn emit_rule(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}

fn vdist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = f32(a[0] - b[0]); let dy = f32(a[1] - b[1]); let dz = f32(a[2] - b[2]);
    f32((dx * dx + dy * dy + dz * dz).sqrt())
}

/// Spawn selector state (TS `Q1SpawnSelector`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SpawnSelectorState {
    pub last_spawn: Option<u64>,
    pub selections: Vec<String>,
}

impl Q1SpawnSelectorState {
    pub fn new() -> Self { Self { last_spawn: None, selections: Vec::new() } }
    pub fn register_selection(&mut self, id: &str) -> Result<(), String> {
        if self.selections.iter().any(|s| s == id) { return Err(format!("Duplicate Q1 source spawn selector {id}")); }
        self.selections.push(id.to_string());
        Ok(())
    }
}

fn player_center(game: &Q1EntityServices, player: u64) -> Option<[f64; 3]> {
    let a = game.entity(player)?;
    Some([f32(a.origin[0] + (a.bounds_min[0] + a.bounds_max[0]) * 0.5), f32(a.origin[1] + (a.bounds_min[1] + a.bounds_max[1]) * 0.5), f32(a.origin[2] + (a.bounds_min[2] + a.bounds_max[2]) * 0.5)])
}

/// `nearby(point, radius, living)` live.
pub fn spawn_nearby_live(game: &Q1EntityServices, point: u64, radius: f64, living: bool) -> bool {
    let at = game.entity(point).map(|e| e.origin).unwrap_or([0.0; 3]);
    for e in &game.entities {
        if !game.host.is_player(e.token) { continue; }
        if living && game.host.health_of(e.token) <= 0.0 { continue; }
        if let Some(c) = player_center(game, e.token) {
            if vdist(c, at) <= radius { return true; }
        }
    }
    false
}

/// `visible(point)` live: LOS check via host seam.
pub fn spawn_visible_live(game: &Q1EntityServices, point: u64) -> bool {
    let start = game.entity(point).map(|e| [f32(e.origin[0]), f32(e.origin[1]), f32(e.origin[2] + 22.0)]).unwrap_or([0.0; 3]);
    for e in &game.entities {
        if !game.host.is_player(e.token) || game.host.health_of(e.token) <= 0.0 { continue; }
        let end = [f32(e.origin[0]), f32(e.origin[1]), f32(e.origin[2] + 22.0)];
        if game.host.visible(start, end) { return true; }
    }
    false
}

fn campaign_flags_of(game: &Q1EntityServices) -> i32 {
    game.world_token.and_then(|w| game.entity(w)).map(|e| e.number("campaign_flags") as i32).unwrap_or(0)
}

/// Live `select(force_spawn)` dispatch (testplayerstart > coop/deathmatch > start).
/// Returns the chosen spawn token, or None (deferred) — errors mirror TS.
pub fn spawn_select_live(game: &Q1EntityServices, state: &mut Q1SpawnSelectorState, force_spawn: bool) -> Result<Option<u64>, String> {
    let entities = &game.entities;
    if let Some(test) = entities.iter().find(|e| e.classname == "testplayerstart") {
        return Ok(Some(test.token));
    }
    if game.coop {
        let after = state.last_spawn.map(|last| entities.iter().position(|e| e.token == last).unwrap_or(usize::MAX)).unwrap_or(usize::MAX);
        let activated = entities.iter().any(|e| e.classname == "info_player_coop" && e.activated);
        let mut iter: Vec<&crate::q1_entity::Q1Actor> = if after == usize::MAX { entities.iter().collect() } else { entities.iter().skip(after + 1).collect() };
        iter.extend(entities.iter().take(if after == usize::MAX { 0 } else { after + 1 }));
        for cand in iter {
            if cand.classname == "info_player_coop" && (!activated || cand.activated) {
                state.last_spawn = Some(cand.token);
                return Ok(Some(cand.token));
            }
        }
        if let Some(start) = entities.iter().find(|e| e.classname == "info_player_start") {
            state.last_spawn = Some(start.token);
            return Ok(Some(start.token));
        }
        return Ok(None);
    }
    if game.deathmatch != 0 {
        let points: Vec<&crate::q1_entity::Q1Actor> = entities.iter().filter(|e| e.classname == "info_player_deathmatch").collect();
        if points.is_empty() {
            if !game.edition_rerelease { return Err("No info_player_deathmatch on level".to_string()); }
            if !force_spawn { return Ok(None); }
            return Ok(entities.iter().find(|e| e.classname == "info_player_start").map(|e| e.token));
        }
        if !game.edition_rerelease {
            // classic: rotate from last, first point not within 32.
            let start = state.last_spawn.map(|last| points.iter().position(|e| e.token == last).unwrap_or(usize::MAX)).unwrap_or(usize::MAX);
            for i in 1..=points.len() {
                let idx = if start == usize::MAX { i - 1 } else { (start + i) % points.len() };
                let point = points[idx];
                if Some(point.token) == state.last_spawn || !spawn_nearby_live(game, point.token, 32.0, false) {
                    state.last_spawn = Some(point.token);
                    return Ok(Some(point.token));
                }
            }
            if force_spawn { return Ok(points.first().map(|e| e.token)); }
            return Ok(None);
        }
        // rerelease: prefer not-nearby(384) & not-visible, reverse order.
        let mut available: Vec<&crate::q1_entity::Q1Actor> = points.iter().copied().filter(|p| !spawn_nearby_live(game, p.token, 384.0, true) && !spawn_visible_live(game, p.token)).collect();
        available.reverse();
        if available.is_empty() {
            available = points.iter().copied().filter(|p| !spawn_nearby_live(game, p.token, 84.0, true)).collect();
            available.reverse();
        }
        if available.is_empty() {
            if !force_spawn { return Ok(None); }
            let idx = (game.host.random() * (points.len() as f64 - 1.0) + 0.5) as usize;
            return Ok(points.get(idx).map(|e| e.token));
        }
        let idx = (game.host.random() * (available.len() as f64 - 1.0) + 0.5) as usize;
        return Ok(available.get(idx).map(|e| e.token));
    }
    if campaign_flags_of(game) != 0 {
        if let Some(ret) = entities.iter().find(|e| e.classname == "info_player_start2") {
            return Ok(Some(ret.token));
        }
    }
    match entities.iter().find(|e| e.classname == "info_player_start") {
        Some(start) => Ok(Some(start.token)),
        None => Err("PutClientInServer: no info_player_start on level".to_string()),
    }
}

/// Level-rules state (TS `Q1LevelRules`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1LevelRulesState {
    pub next_map: String,
    pub stage: i32,
    pub exit_after: f64,
    pub registered: bool,
    pub official_campaign: bool,
    pub player_stats: std::collections::HashMap<u64, (bool, bool)>,
}

impl Q1LevelRulesState {
    pub fn new() -> Self { Self { next_map: String::new(), stage: 0, exit_after: 0.0, registered: true, official_campaign: true, player_stats: std::collections::HashMap::new() } }
    pub fn reset_player(&mut self, actor: u64) { self.player_stats.insert(actor, (false, false)); }
    pub fn note_attack(&mut self, actor: u64, axe_only: bool) { if !axe_only { self.player_stats.entry(actor).or_insert((false, false)).0 = true; } }
    pub fn note_damage(&mut self, actor: u64, health_damage: f64) { if health_damage != 0.0 { self.player_stats.entry(actor).or_insert((false, false)).1 = true; } }
}

/// `begin(map, cause)`: intermission entry + rerelease achievements.
pub fn level_begin(game: &mut Q1EntityServices, state: &mut Q1LevelRulesState, map: &str, cause: Option<u64>) {
    state.next_map = map.to_string();
    state.stage = 1;
    state.exit_after = f32(game.time + if game.deathmatch != 0 { 5.0 } else { 2.0 });
    emit_rule(game, "begin-intermission", map, cause);
    if game.edition_rerelease {
        if game.skill == 3 {
            let players: Vec<u64> = game.entities.iter().filter(|e| game.host.is_player(e.token)).map(|e| e.token).collect();
            let map_name = game.map_name.clone();
            for player in players {
                let stats = state.player_stats.get(&player).copied().unwrap_or((false, false));
                if map_name == "e1m1" && !stats.0 { emit_rule(game, "achievement", "ACH_PACIFIST", Some(player)); }
                if map_name == "e4m6" && !stats.1 { emit_rule(game, "achievement", "ACH_PAINLESS_MAZE", Some(player)); }
            }
        }
        let completed = if state.official_campaign && ["e1m7", "e2m6", "e3m6", "e4m7"].contains(&game.map_name.as_str()) { Some(format!("ACH_COMPLETE_{}", game.map_name.to_uppercase())) } else { None };
        if let Some(id) = completed { emit_rule(game, "achievement", &id, None); }
        let secret = (game.map_name == "e1m4" && map == "e1m8") || (game.map_name == "e2m3" && map == "e2m7") || (game.map_name == "e3m4" && map == "e3m7") || (game.map_name == "e4m5" && map == "e4m8");
        if secret { emit_rule(game, "achievement", &format!("ACH_FIND_{}", map.to_uppercase()), None); }
    }
}

/// `checkLimits`: timelimit/fraglimit rotation then nextlevel schedule.
pub fn level_check_limits(game: &mut Q1EntityServices, state: &mut Q1LevelRulesState, seconds: f64, scores: &[i32], timelimit_minutes: i32, fraglimit: i32) -> bool {
    if !state.next_map.is_empty() || (timelimit_minutes == 0 && fraglimit == 0) { return false; }
    let time_hit = timelimit_minutes != 0 && seconds >= timelimit_minutes as f64 * 60.0;
    let frag_hit = fraglimit != 0 && scores.iter().any(|s| *s >= fraglimit);
    if !time_hit && !frag_hit { return false; }
    game.time = f32(seconds);
    let mut next = game.map_name.clone();
    if next == "start" {
        let flags = campaign_flags_of(game);
        if !state.registered { next = "e1m1".to_string(); }
        else if (flags & 1) == 0 { next = "e1m1".to_string(); set_campaign(game, flags | 1); }
        else if (flags & 2) == 0 { next = "e2m1".to_string(); set_campaign(game, flags | 2); }
        else if (flags & 4) == 0 { next = "e3m1".to_string(); set_campaign(game, flags | 4); }
        else if (flags & 8) == 0 { next = "e4m1".to_string(); set_campaign(game, flags - 7); }
    } else {
        // MG rotation / changelevel lookup stay host-local; use current map.
        next = next.clone();
    }
    state.next_map = next.clone();
    let timer = game.create("nextlevel", None, None);
    game.schedule(timer, 0.1, "base:next_level");
    true
}

fn set_campaign(game: &mut Q1EntityServices, flags: i32) {
    if let Some(w) = game.world_token {
        if let Some(a) = game.entity_mut(w) { a.fields.insert("campaign_flags".to_string(), format!("{}", f32(flags as f64))); }
    }
}

/// `requestExit`: waiting / travel / finale / sell-screen.
#[derive(Clone, Debug, PartialEq)]
pub enum IntermissionResult { Waiting, Travel(String), Finale(String, i32), SellScreen }

pub fn level_request_exit(game: &mut Q1EntityServices, state: &mut Q1LevelRulesState, seconds: f64, pressed: bool, same_level: bool) -> IntermissionResult {
    if state.stage == 0 || !pressed || seconds < state.exit_after { return IntermissionResult::Waiting; }
    if game.deathmatch != 0 {
        let map = if same_level { game.map_name.clone() } else { state.next_map.clone() };
        game.time = f32(seconds);
        state.stage = 0;
        emit_rule(game, "travel", &map, None);
        return IntermissionResult::Travel(map);
    }
    state.exit_after = f32(seconds + 1.0);
    state.stage += 1;
    if state.stage == 2 {
        let map = game.map_name.clone();
        let text = match map.as_str() {
            "e1m7" => Some(if state.registered { "$qc_finale_e1" } else { "$qc_finale_e1_shareware" }),
            "e2m6" => Some("$qc_finale_e2"),
            "e3m6" => Some("$qc_finale_e3"),
            "e4m7" => Some("$qc_finale_e4"),
            _ => None,
        };
        if let Some(t) = text { return IntermissionResult::Finale(t.to_string(), 2); }
        let map = state.next_map.clone();
        game.time = f32(seconds);
        state.stage = 0;
        emit_rule(game, "travel", &map, None);
        return IntermissionResult::Travel(map);
    }
    if state.stage == 3 && !state.registered { return IntermissionResult::SellScreen; }
    if state.stage == 3 && (campaign_flags_of(game) & 15) == 15 { return IntermissionResult::Finale("$qc_finale_all_runes".to_string(), 2); }
    let map = if same_level { game.map_name.clone() } else { state.next_map.clone() };
    game.time = f32(seconds);
    state.stage = 0;
    emit_rule(game, "travel", &map, None);
    IntermissionResult::Travel(map)
}

/// `Q1Obituary` live decision (kill-string / weapon / monster dispatch).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryLive {
    pub message: Option<String>,
    pub score_actor: Option<u64>,
    pub score_delta: i32,
    pub log_what: String,
    pub log_versus: Option<u64>,
}

pub fn obituary_live(victim: u64, victim_name: &str, victim_health: i32, victim_weapon: Option<&str>, victim_water: &str, victim_water_level: i32, attacker: Option<u64>, attacker_weapon: Option<&str>, attacker_kill_string: &str, _random: f64, _teamplay: i32) -> ObituaryLive {
    if let Some(w) = victim_weapon {
        if w == "grenadelauncher" {
            return ObituaryLive { message: Some(if victim_health < -40 { "$qc_death_gl1".to_string() } else { "$qc_death_gl2".to_string() }), score_actor: attacker, score_delta: 1, log_what: "grenade".to_string(), log_versus: attacker };
        }
        if w == "rocketlauncher" {
            return ObituaryLive { message: Some(if victim_health < -40 { "$qc_death_rl2".to_string() } else { "$qc_death_rl3".to_string() }), score_actor: attacker, score_delta: 1, log_what: "rocket".to_string(), log_versus: attacker };
        }
        if w == "lightning" && victim_water_level > 1 {
            let key = match victim_water { "slime" => "$qc_discharge_slime", "lava" => "$qc_discharge_lava", _ => "$qc_discharge_water" };
            return ObituaryLive { message: Some(key.to_string()), score_actor: Some(victim), score_delta: -1, log_what: "discharge".to_string(), log_versus: None };
        }
        if w == "ctf:grapple" {
            return ObituaryLive { message: Some(if _random < 0.5 { "$qc_death_hook1".to_string() } else { "$qc_death_hook2".to_string() }), score_actor: attacker, score_delta: 1, log_what: "hook".to_string(), log_versus: attacker };
        }
        if let Some(key) = weapon_obituary(w, victim_health < -40) {
            return ObituaryLive { message: Some(key.to_string()), score_actor: attacker, score_delta: 1, log_what: w.to_string(), log_versus: attacker };
        }
    }
    if !attacker_kill_string.is_empty() {
        return ObituaryLive { message: Some(attacker_kill_string.to_string()), score_actor: Some(victim), score_delta: -1, log_what: "died".to_string(), log_versus: None };
    }
    let _ = victim_name;
    ObituaryLive { message: Some("$qc_death_died".to_string()), score_actor: Some(victim), score_delta: -1, log_what: "died".to_string(), log_versus: None }
}

/// Quad rocket message by roll.
pub fn quad_rocket_message(roll: f64) -> &'static str {
    if roll < 0.3 {
        "$qc_death_rl_quad1"
    } else if roll < 0.6 {
        "$qc_death_rl_quad2"
    } else {
        "$qc_death_rl1"
    }
}

#[cfg(test)]
mod q1_rules_tests {
    use super::*;

    #[test]
    fn notices() {
        assert_eq!(
            client_notice(true, "disconnect", "Bob", 7),
            "Bob left the game with 7 frags\n"
        );
        assert_eq!(
            client_notice(true, "connect", "Bob", 0),
            "Bob entered the game\n"
        );
        assert_eq!(client_notice(false, "suicide", "Bob", 0), "$qc_suicides");
        assert_eq!(notice_score("suicide"), -2);
        assert_eq!(notice_score("connect"), 0);
    }

    #[test]
    fn obituaries() {
        assert_eq!(MG_MONSTER_KEYS.len(), 16);
        assert_eq!(weapon_obituary("axe", false), Some("$qc_death_ax"));
        assert_eq!(
            weapon_obituary("grenadelauncher", true),
            Some("$qc_death_gl1")
        );
        assert_eq!(
            weapon_obituary("grenadelauncher", false),
            Some("$qc_death_gl2")
        );
        assert_eq!(
            weapon_obituary("rocketlauncher", true),
            Some("$qc_death_rl2")
        );
        assert!(gibbed(-41));
        assert!(!gibbed(-40));
        assert_eq!(ff_message(0.1), "$qc_ff_teammate");
        assert_eq!(ff_message(0.3), "$qc_ff_glasses");
        assert_eq!(ff_message(0.6), "$qc_ff_otherteam");
        assert_eq!(ff_message(0.9), "$qc_ff_friend");
        assert_eq!(suicide_message(true, 0.5), "$qc_suicide_pin");
        assert_eq!(suicide_message(false, 0.0), "$qc_suicide_loaded");
        assert_eq!(suicide_log(true), "grenade");
        assert_eq!(hook_message(0.4), "$qc_death_hook1");
        assert_eq!(hook_message(0.6), "$qc_death_hook2");
        assert_eq!(lava_message(-16, 0.9), "$qc_death_lava1");
        assert_eq!(drown_message(0.4), "$qc_death_drown1");
        assert_eq!(
            mg_monster_key("monster_dog", true),
            Some("$mg3_qc_obit_demodog")
        );
        assert_eq!(
            mg_monster_key("monster_dog", false),
            Some("$qc_ks_rottweiler")
        );
        assert_eq!(quad_rocket_message(0.1), "$qc_death_rl_quad1");
        assert_eq!(quad_rocket_message(0.8), "$qc_death_rl1");
    }
}


#[cfg(test)]
mod live_rule_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn spawn_selector_and_level() {
        let mut game = Q1EntityServices::default();
        let start = game.create("info_player_start", None, None);
        let mut sel = Q1SpawnSelectorState::new();
        sel.register_selection("x").unwrap();
        assert!(sel.register_selection("x").is_err());
        assert_eq!(spawn_select_live(&game, &mut sel, false).unwrap(), Some(start));
        let mut state = Q1LevelRulesState::new();
        level_begin(&mut game, &mut state, "e1m2", None);
        assert_eq!(state.stage, 1);
        assert_eq!(level_request_exit(&mut game, &mut state, 1.0, true, false), IntermissionResult::Waiting);
        assert!(matches!(level_request_exit(&mut game, &mut state, 100.0, true, false), IntermissionResult::Travel(_)));
        let ob = obituary_live(1, "bob", -41, Some("grenadelauncher"), "water", 0, Some(2), Some("grenadelauncher"), "", 0.5, 0);
        assert_eq!(ob.message.as_deref(), Some("$qc_death_gl1"));
        assert_eq!(ob.score_delta, 1);
        let ob2 = obituary_live(1, "bob", 100, Some("rocketlauncher"), "water", 0, Some(2), Some("rocketlauncher"), "", 0.5, 0);
        assert_eq!(ob2.message.as_deref(), Some("$qc_death_rl3"));
    }
}

