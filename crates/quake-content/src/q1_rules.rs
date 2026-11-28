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

/// CTF log weapon tokens.
pub const CTF_LOG_WEAPONS: [(&str, &str); 3] = [
    ("grenadelauncher", "grenade"),
    ("rocketlauncher", "rocket"),
    ("ctf:grapple", "hook"),
];

/// CTF log monster tokens.
pub const CTF_LOG_MONSTERS: [(&str, &str); 16] = [
    ("monster_army", "grunt"),
    ("monster_demon1", "fiend"),
    ("monster_dog", "dog"),
    ("monster_dragon", "dragon"),
    ("monster_enforcer", "enforcer"),
    ("monster_fish", "fish"),
    ("monster_hell_knight", "deathknight"),
    ("monster_knight", "knight"),
    ("monster_ogre", "ogre"),
    ("monster_oldone", "shub"),
    ("monster_shalrath", "vore"),
    ("monster_shambler", "shambler"),
    ("monster_tarbaby", "spawn"),
    ("monster_vomit", "vomitus"),
    ("monster_wizard", "scrag"),
    ("monster_zombie", "zombie"),
];

/// MG deathmatch rotation (`mgDeathmatchRotation`).
pub fn mg_deathmatch_rotation(map: &str) -> Option<&'static str> {
    match map {
        "mgdm1" => Some("mgdm2"),
        "mgdm2" => Some("mgdm3"),
        "mgdm3" => Some("mgdm4"),
        "mgdm4" => Some("mgdm1"),
        _ => None,
    }
}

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

fn f32(x: f64) -> f64 {
    (x as f32) as f64
}

fn emit_rule(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token
            .and_then(|t| game.entity(t))
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]),
    });
}

fn vdist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = f32(a[0] - b[0]);
    let dy = f32(a[1] - b[1]);
    let dz = f32(a[2] - b[2]);
    f32((dx * dx + dy * dy + dz * dz).sqrt())
}

/// Spawn selector state (TS `Q1SpawnSelector`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SpawnSelectorState {
    pub last_spawn: Option<u64>,
    pub selections: Vec<String>,
}

impl Default for Q1SpawnSelectorState {
    fn default() -> Self {
        Self::new()
    }
}

impl Q1SpawnSelectorState {
    pub fn new() -> Self {
        Self {
            last_spawn: None,
            selections: Vec::new(),
        }
    }
    pub fn register_selection(&mut self, id: &str) -> Result<(), String> {
        if self.selections.iter().any(|s| s == id) {
            return Err(format!("Duplicate Q1 source spawn selector {id}"));
        }
        self.selections.push(id.to_string());
        Ok(())
    }
}

fn player_center(game: &Q1EntityServices, player: u64) -> Option<[f64; 3]> {
    let a = game.entity(player)?;
    Some([
        f32(a.origin[0] + (a.bounds_min[0] + a.bounds_max[0]) * 0.5),
        f32(a.origin[1] + (a.bounds_min[1] + a.bounds_max[1]) * 0.5),
        f32(a.origin[2] + (a.bounds_min[2] + a.bounds_max[2]) * 0.5),
    ])
}

/// `nearby(point, radius, living)` live.
pub fn spawn_nearby_live(game: &Q1EntityServices, point: u64, radius: f64, living: bool) -> bool {
    let at = game.entity(point).map(|e| e.origin).unwrap_or([0.0; 3]);
    for e in &game.entities {
        if !game.host.is_player(e.token) {
            continue;
        }
        if living && game.host.health_of(e.token) <= 0.0 {
            continue;
        }
        if let Some(c) = player_center(game, e.token) {
            if vdist(c, at) <= radius {
                return true;
            }
        }
    }
    false
}

/// `visible(point)` live: LOS check via host seam.
pub fn spawn_visible_live(game: &Q1EntityServices, point: u64) -> bool {
    let start = game
        .entity(point)
        .map(|e| [f32(e.origin[0]), f32(e.origin[1]), f32(e.origin[2] + 22.0)])
        .unwrap_or([0.0; 3]);
    for e in &game.entities {
        if !game.host.is_player(e.token) || game.host.health_of(e.token) <= 0.0 {
            continue;
        }
        let end = [f32(e.origin[0]), f32(e.origin[1]), f32(e.origin[2] + 22.0)];
        if game.host.visible(start, end) {
            return true;
        }
    }
    false
}

fn campaign_flags_of(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0)
}

/// Live `select(force_spawn)` dispatch (testplayerstart > coop/deathmatch > start).
/// Returns the chosen spawn token, or None (deferred) — errors mirror TS.
pub fn spawn_select_live(
    game: &Q1EntityServices,
    state: &mut Q1SpawnSelectorState,
    force_spawn: bool,
) -> Result<Option<u64>, String> {
    let entities = &game.entities;
    if let Some(test) = entities.iter().find(|e| e.classname == "testplayerstart") {
        return Ok(Some(test.token));
    }
    if game.coop {
        let after = state
            .last_spawn
            .map(|last| {
                entities
                    .iter()
                    .position(|e| e.token == last)
                    .unwrap_or(usize::MAX)
            })
            .unwrap_or(usize::MAX);
        let activated = entities
            .iter()
            .any(|e| e.classname == "info_player_coop" && e.activated);
        let mut iter: Vec<&crate::q1_entity::Q1Actor> = if after == usize::MAX {
            entities.iter().collect()
        } else {
            entities.iter().skip(after + 1).collect()
        };
        iter.extend(
            entities
                .iter()
                .take(if after == usize::MAX { 0 } else { after + 1 }),
        );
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
        let points: Vec<&crate::q1_entity::Q1Actor> = entities
            .iter()
            .filter(|e| e.classname == "info_player_deathmatch")
            .collect();
        if points.is_empty() {
            if !game.edition_rerelease {
                return Err("No info_player_deathmatch on level".to_string());
            }
            if !force_spawn {
                return Ok(None);
            }
            return Ok(entities
                .iter()
                .find(|e| e.classname == "info_player_start")
                .map(|e| e.token));
        }
        if !game.edition_rerelease {
            // classic: rotate from last, first point not within 32.
            let start = state
                .last_spawn
                .map(|last| {
                    points
                        .iter()
                        .position(|e| e.token == last)
                        .unwrap_or(usize::MAX)
                })
                .unwrap_or(usize::MAX);
            for i in 1..=points.len() {
                let idx = if start == usize::MAX {
                    i - 1
                } else {
                    (start + i) % points.len()
                };
                let point = points[idx];
                if Some(point.token) == state.last_spawn
                    || !spawn_nearby_live(game, point.token, 32.0, false)
                {
                    state.last_spawn = Some(point.token);
                    return Ok(Some(point.token));
                }
            }
            if force_spawn {
                return Ok(points.first().map(|e| e.token));
            }
            return Ok(None);
        }
        // rerelease: prefer not-nearby(384) & not-visible, reverse order.
        let mut available: Vec<&crate::q1_entity::Q1Actor> = points
            .iter()
            .copied()
            .filter(|p| {
                !spawn_nearby_live(game, p.token, 384.0, true) && !spawn_visible_live(game, p.token)
            })
            .collect();
        available.reverse();
        if available.is_empty() {
            available = points
                .iter()
                .copied()
                .filter(|p| !spawn_nearby_live(game, p.token, 84.0, true))
                .collect();
            available.reverse();
        }
        if available.is_empty() {
            if !force_spawn {
                return Ok(None);
            }
            let idx = (game.host.random() * (points.len() as f64 - 1.0) + 0.5) as usize;
            return Ok(points.get(idx).map(|e| e.token));
        }
        let idx = (game.host.random() * (available.len() as f64 - 1.0) + 0.5) as usize;
        return Ok(available.get(idx).map(|e| e.token));
    }
    if campaign_flags_of(game) != 0 {
        if let Some(ret) = entities
            .iter()
            .find(|e| e.classname == "info_player_start2")
        {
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

impl Default for Q1LevelRulesState {
    fn default() -> Self {
        Self::new()
    }
}

impl Q1LevelRulesState {
    pub fn new() -> Self {
        Self {
            next_map: String::new(),
            stage: 0,
            exit_after: 0.0,
            registered: true,
            official_campaign: true,
            player_stats: std::collections::HashMap::new(),
        }
    }
    pub fn reset_player(&mut self, actor: u64) {
        self.player_stats.insert(actor, (false, false));
    }
    pub fn note_attack(&mut self, actor: u64, axe_only: bool) {
        if !axe_only {
            self.player_stats.entry(actor).or_insert((false, false)).0 = true;
        }
    }
    pub fn note_damage(&mut self, actor: u64, health_damage: f64) {
        if health_damage != 0.0 {
            self.player_stats.entry(actor).or_insert((false, false)).1 = true;
        }
    }
}

/// `begin(map, cause)`: intermission entry + rerelease achievements.
pub fn level_begin(
    game: &mut Q1EntityServices,
    state: &mut Q1LevelRulesState,
    map: &str,
    cause: Option<u64>,
) {
    state.next_map = map.to_string();
    state.stage = 1;
    state.exit_after = f32(game.time + if game.deathmatch != 0 { 5.0 } else { 2.0 });
    emit_rule(game, "begin-intermission", map, cause);
    if game.edition_rerelease {
        if game.skill == 3 {
            let players: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| game.host.is_player(e.token))
                .map(|e| e.token)
                .collect();
            let map_name = game.map_name.clone();
            for player in players {
                let stats = state
                    .player_stats
                    .get(&player)
                    .copied()
                    .unwrap_or((false, false));
                if map_name == "e1m1" && !stats.0 {
                    emit_rule(game, "achievement", "ACH_PACIFIST", Some(player));
                }
                if map_name == "e4m6" && !stats.1 {
                    emit_rule(game, "achievement", "ACH_PAINLESS_MAZE", Some(player));
                }
            }
        }
        let completed = if state.official_campaign
            && ["e1m7", "e2m6", "e3m6", "e4m7"].contains(&game.map_name.as_str())
        {
            Some(format!("ACH_COMPLETE_{}", game.map_name.to_uppercase()))
        } else {
            None
        };
        if let Some(id) = completed {
            emit_rule(game, "achievement", &id, None);
        }
        let secret = (game.map_name == "e1m4" && map == "e1m8")
            || (game.map_name == "e2m3" && map == "e2m7")
            || (game.map_name == "e3m4" && map == "e3m7")
            || (game.map_name == "e4m5" && map == "e4m8");
        if secret {
            emit_rule(
                game,
                "achievement",
                &format!("ACH_FIND_{}", map.to_uppercase()),
                None,
            );
        }
    }
}

/// `checkLimits`: timelimit/fraglimit rotation then nextlevel schedule.
pub fn level_check_limits(
    game: &mut Q1EntityServices,
    state: &mut Q1LevelRulesState,
    seconds: f64,
    scores: &[i32],
    timelimit_minutes: i32,
    fraglimit: i32,
) -> bool {
    if !state.next_map.is_empty() || (timelimit_minutes == 0 && fraglimit == 0) {
        return false;
    }
    let time_hit = timelimit_minutes != 0 && seconds >= timelimit_minutes as f64 * 60.0;
    let frag_hit = fraglimit != 0 && scores.iter().any(|s| *s >= fraglimit);
    if !time_hit && !frag_hit {
        return false;
    }
    game.time = f32(seconds);
    let mut next = game.map_name.clone();
    if next == "start" {
        let flags = campaign_flags_of(game);
        if !state.registered {
            next = "e1m1".to_string();
        } else if (flags & 1) == 0 {
            next = "e1m1".to_string();
            set_campaign(game, flags | 1);
        } else if (flags & 2) == 0 {
            next = "e2m1".to_string();
            set_campaign(game, flags | 2);
        } else if (flags & 4) == 0 {
            next = "e3m1".to_string();
            set_campaign(game, flags | 4);
        } else if (flags & 8) == 0 {
            next = "e4m1".to_string();
            set_campaign(game, flags - 7);
        }
    } else if let Some(rot) = mg_deathmatch_rotation(&next) {
        // `Q1EntityServices` carries no `sourceGrenadeFix`; MG maps only
        // ship under MG programs, so the rotation always applies.
        next = rot.to_string();
    } else {
        next = game
            .entities
            .iter()
            .find(|e| e.classname == "trigger_changelevel")
            .map(|e| e.text("map"))
            .filter(|m| !m.is_empty())
            .unwrap_or(next);
    }
    state.next_map = next.clone();
    let timer = game.create("nextlevel", None, None);
    game.schedule(timer, 0.1, "base:next_level");
    true
}

fn set_campaign(game: &mut Q1EntityServices, flags: i32) {
    if let Some(w) = game.world_token {
        if let Some(a) = game.entity_mut(w) {
            a.fields.insert(
                "campaign_flags".to_string(),
                format!("{}", f32(flags as f64)),
            );
        }
    }
}

/// `requestExit`: waiting / travel / finale / sell-screen.
#[derive(Clone, Debug, PartialEq)]
pub enum IntermissionResult {
    Waiting,
    Travel(String),
    Finale(String, i32),
    SellScreen,
}

pub fn level_request_exit(
    game: &mut Q1EntityServices,
    state: &mut Q1LevelRulesState,
    seconds: f64,
    pressed: bool,
    same_level: bool,
) -> IntermissionResult {
    if state.stage == 0 || !pressed || seconds < state.exit_after {
        return IntermissionResult::Waiting;
    }
    if game.deathmatch != 0 {
        let map = if same_level {
            game.map_name.clone()
        } else {
            state.next_map.clone()
        };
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
            "e1m7" => Some(if state.registered {
                "$qc_finale_e1"
            } else {
                "$qc_finale_e1_shareware"
            }),
            "e2m6" => Some("$qc_finale_e2"),
            "e3m6" => Some("$qc_finale_e3"),
            "e4m7" => Some("$qc_finale_e4"),
            _ => None,
        };
        if let Some(t) = text {
            return IntermissionResult::Finale(t.to_string(), 2);
        }
        let map = state.next_map.clone();
        game.time = f32(seconds);
        state.stage = 0;
        emit_rule(game, "travel", &map, None);
        return IntermissionResult::Travel(map);
    }
    if state.stage == 3 && !state.registered {
        return IntermissionResult::SellScreen;
    }
    if state.stage == 3 && (campaign_flags_of(game) & 15) == 15 {
        return IntermissionResult::Finale("$qc_finale_all_runes".to_string(), 2);
    }
    let map = if same_level {
        game.map_name.clone()
    } else {
        state.next_map.clone()
    };
    game.time = f32(seconds);
    state.stage = 0;
    emit_rule(game, "travel", &map, None);
    IntermissionResult::Travel(map)
}

/// `Q1ObituaryActor` input row (TS `Q1ObituaryActor`).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryActorInput {
    pub token: u64,
    pub name: String,
    pub classname: String,
    pub is_player: bool,
    pub is_monster: bool,
    pub team: i32,
    pub health: i32,
    pub water_type: String,
    pub water_level: i32,
    pub weapon: Option<String>,
    pub quad_expires: f64,
    pub invulnerable_expires: f64,
    pub brush: bool,
    pub kill_string: String,
    pub aflag: f64,
}

impl ObituaryActorInput {
    pub fn player(token: u64, name: &str) -> Self {
        Self {
            token,
            name: name.to_string(),
            classname: "player".to_string(),
            is_player: true,
            is_monster: false,
            team: 0,
            health: 100,
            water_type: "empty".to_string(),
            water_level: 0,
            weapon: None,
            quad_expires: 0.0,
            invulnerable_expires: 0.0,
            brush: false,
            kill_string: String::new(),
            aflag: 0.0,
        }
    }
    pub fn monster(token: u64, classname: &str) -> Self {
        Self {
            token,
            name: classname.to_string(),
            classname: classname.to_string(),
            is_player: false,
            is_monster: true,
            team: 0,
            health: 100,
            water_type: "empty".to_string(),
            water_level: 0,
            weapon: None,
            quad_expires: 0.0,
            invulnerable_expires: 0.0,
            brush: false,
            kill_string: String::new(),
            aflag: 0.0,
        }
    }
}

/// `Q1Obituary` input (TS `q1Obituary` arguments).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryInput {
    pub classic: bool,
    pub victim: ObituaryActorInput,
    pub attacker: Option<ObituaryActorInput>,
    pub telefrag_owner: Option<ObituaryActorInput>,
    pub teamplay: i32,
    pub death_type: String,
    pub variant: Option<String>,
    pub roll: f64,
}

/// `Q1Obituary` live decision (kill-string / weapon / monster dispatch).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryLive {
    pub message: Option<String>,
    pub score_actor: Option<u64>,
    pub score_delta: i32,
    pub log_what: String,
    pub log_versus: Option<u64>,
    pub achievement: Option<(u64, String)>,
    pub args: Vec<String>,
}

fn ctf_log_weapon(weapon: Option<&String>) -> String {
    match weapon {
        Some(w) => CTF_LOG_WEAPONS
            .iter()
            .find(|(k, _)| *k == w.as_str())
            .map(|(_, v)| (*v).to_string())
            .unwrap_or_else(|| w.clone()),
        None => String::new(),
    }
}

fn mg_hazard_key(classname: &str) -> Option<&'static str> {
    MG_HAZARD_KEYS
        .iter()
        .find(|(k, _)| *k == classname)
        .map(|(_, v)| *v)
}

/// Full `q1Obituary` dispatch (TS `base/rules.ts`).
pub fn q1_obituary_full(input: &ObituaryInput) -> ObituaryLive {
    let victim = &input.victim;
    let attacker = input.attacker.as_ref();
    let roll = input.roll;
    let classic = input.classic;
    fn mk(
        msg: Option<String>,
        actor: Option<u64>,
        delta: i32,
        what: String,
        versus: Option<u64>,
        achievement: Option<(u64, String)>,
        args: Vec<String>,
    ) -> ObituaryLive {
        ObituaryLive {
            message: msg,
            score_actor: actor,
            score_delta: delta,
            log_what: what,
            log_versus: versus,
            achievement,
            args,
        }
    }
    if !victim.is_player {
        return mk(None, None, 0, String::new(), None, None, Vec::new());
    }
    // Telefrag branches.
    if let Some(att) = attacker {
        if att.classname == "teledeath" {
            if let Some(owner) = &input.telefrag_owner {
                return mk(
                    Some("$qc_telefragged".to_string()),
                    Some(owner.token),
                    1,
                    "telefrag".to_string(),
                    Some(owner.token),
                    None,
                    vec![victim.name.clone(), owner.name.clone()],
                );
            }
        }
        if att.classname == "teledeath2" {
            return mk(
                Some("$qc_satans_power".to_string()),
                Some(victim.token),
                -1,
                "telefrag".to_string(),
                None,
                None,
                vec![victim.name.clone()],
            );
        }
    }
    if let Some(att) = attacker {
        if att.is_player {
            if victim.token == att.token {
                if victim.weapon.as_deref() == Some("lightning") && victim.water_level > 1 {
                    let key = match victim.water_type.as_str() {
                        "slime" => "$qc_discharge_slime",
                        "lava" => "$qc_discharge_lava",
                        _ => "$qc_discharge_water",
                    };
                    return mk(
                        Some(key.to_string()),
                        Some(victim.token),
                        -1,
                        "discharge".to_string(),
                        None,
                        None,
                        vec![victim.name.clone()],
                    );
                }
                if input.variant.as_deref() == Some("ctf")
                    && victim.weapon.as_deref() != Some("grenadelauncher")
                    && input.death_type == "ctf:teamchange"
                {
                    let key = if (input.teamplay & 64) != 0 {
                        "$qc_ks_tried_change_teams"
                    } else {
                        "$qc_ks_changed_teams"
                    };
                    return mk(
                        Some(key.to_string()),
                        Some(victim.token),
                        -1,
                        "teamchange".to_string(),
                        None,
                        None,
                        vec![victim.name.clone()],
                    );
                }
                let key = if victim.weapon.as_deref() == Some("grenadelauncher") {
                    "$qc_suicide_pin"
                } else if roll != 0.0 {
                    "$qc_suicide_bored"
                } else {
                    "$qc_suicide_loaded"
                };
                let what = if victim.weapon.as_deref() == Some("grenadelauncher") {
                    "grenade"
                } else {
                    "rocket"
                };
                return mk(
                    Some(key.to_string()),
                    Some(victim.token),
                    -1,
                    what.to_string(),
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
            if input.teamplay == 2
                && victim.team == att.team
                && (if classic {
                    victim.team > 0
                } else {
                    att.team != 0
                })
            {
                let key = ff_message(roll);
                return mk(
                    Some(key.to_string()),
                    Some(att.token),
                    -1,
                    ctf_log_weapon(att.weapon.as_ref()),
                    Some(att.token),
                    None,
                    vec![att.name.clone()],
                );
            }
            let log_what = ctf_log_weapon(att.weapon.as_ref());
            let log_versus = Some(att.token);
            let achievement = if att.weapon.as_deref() == Some("lightning")
                && !classic
                && att.water_level > 1
                && att.invulnerable_expires != 0.0
            {
                Some((att.token, "ACH_SURVIVE_DISCHARGE".to_string()))
            } else {
                None
            };
            let key: String = match att.weapon.as_deref() {
                Some("axe") => "$qc_death_ax".to_string(),
                Some("shotgun") => "$qc_death_sg".to_string(),
                Some("supershotgun") => "$qc_death_dbl".to_string(),
                Some("nailgun") => "$qc_death_nail".to_string(),
                Some("supernailgun") => "$qc_death_sng".to_string(),
                Some("grenadelauncher") => if victim.health < -40 {
                    "$qc_death_gl1"
                } else {
                    "$qc_death_gl2"
                }
                .to_string(),
                Some("rocketlauncher") => {
                    if !classic
                        && input.variant.as_deref() != Some("mg")
                        && att.quad_expires > 0.0
                        && victim.health < -40
                    {
                        quad_rocket_message(roll).to_string()
                    } else if victim.health < -40 {
                        "$qc_death_rl2".to_string()
                    } else {
                        "$qc_death_rl3".to_string()
                    }
                }
                Some("lightning") => if att.water_level > 1 {
                    "$qc_death_lg1"
                } else {
                    "$qc_death_lg2"
                }
                .to_string(),
                _ => att.kill_string.clone(),
            };
            return mk(
                Some(key),
                Some(att.token),
                1,
                log_what,
                log_versus,
                achievement,
                vec![victim.name.clone(), att.name.clone()],
            );
        }
    }
    if input.variant.as_deref() == Some("mg") {
        if let Some(att) = attacker {
            if att.is_monster {
                let variant = att.aflag != 0.0;
                let key = mg_monster_key(&att.classname, variant);
                let msg = key.map(|s| s.to_string());
                return mk(
                    msg,
                    Some(victim.token),
                    -1,
                    String::new(),
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
            if let Some(h) = mg_hazard_key(&att.classname) {
                return mk(
                    Some(h.to_string()),
                    Some(victim.token),
                    -1,
                    String::new(),
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
            if att.brush && att.classname != "worldspawn" {
                return mk(
                    Some("$qc_death_squish".to_string()),
                    Some(victim.token),
                    -1,
                    String::new(),
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
        }
    }
    if victim.water_type == "water" {
        let key = if roll < 0.5 {
            "$qc_death_drown1"
        } else {
            "$qc_death_drown2"
        };
        return mk(
            Some(key.to_string()),
            Some(victim.token),
            -1,
            "drowned".to_string(),
            None,
            None,
            vec![victim.name.clone()],
        );
    }
    if victim.water_type == "slime" {
        let key = if roll < 0.5 {
            "$qc_death_slime1"
        } else {
            "$qc_death_slime2"
        };
        return mk(
            Some(key.to_string()),
            Some(victim.token),
            -1,
            "slimed".to_string(),
            None,
            None,
            vec![victim.name.clone()],
        );
    }
    if victim.water_type == "lava" {
        let key = if victim.health < -15 {
            "$qc_death_lava1"
        } else if roll < 0.5 {
            "$qc_death_lava2"
        } else {
            "$qc_death_lava3"
        };
        return mk(
            Some(key.to_string()),
            Some(victim.token),
            -1,
            "melted".to_string(),
            None,
            None,
            vec![victim.name.clone()],
        );
    }
    if classic {
        if let Some(att) = attacker {
            if att.is_monster {
                let suffix = crate::q1_messages::classic_monster_obituaries()
                    .get(&att.classname)
                    .cloned()
                    .unwrap_or_default();
                let what = CTF_LOG_MONSTERS
                    .iter()
                    .find(|(k, _)| *k == att.classname.as_str())
                    .map(|(_, v)| (*v).to_string())
                    .unwrap_or_default();
                let msg = format!("{}{}", victim.name, suffix);
                // Classic monster obituary carries the formatted line, not a $qc key.
                return mk(
                    Some(msg),
                    Some(victim.token),
                    -1,
                    what,
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
            let (trap, trap_log) = if att.classname == "explo_box"
                || att.classname == "misc_explobox"
                || att.classname == "misc_explobox2"
            {
                (
                    Some(format!("{} blew up\n", victim.name)),
                    "explosion".to_string(),
                )
            } else if att.brush && att.classname != "worldspawn" {
                (
                    Some(format!("{} was squished\n", victim.name)),
                    "squished".to_string(),
                )
            } else if att.classname == "trap_shooter" || att.classname == "trap_spikeshooter" {
                (
                    Some(format!("{} was spiked\n", victim.name)),
                    "spiked".to_string(),
                )
            } else if att.classname == "fireball" || att.classname == "misc_fireball" {
                (
                    Some(format!("{} ate a lavaball\n", victim.name)),
                    "fireball".to_string(),
                )
            } else if att.classname == "trigger_changelevel" {
                (
                    Some(format!("{} tried to leave\n", victim.name)),
                    "noexit".to_string(),
                )
            } else {
                (None, "noexit".to_string())
            };
            if let Some(msg) = trap {
                return mk(
                    Some(msg),
                    Some(victim.token),
                    -1,
                    trap_log,
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
        }
    }
    if let Some(att) = attacker {
        if att.brush && att.classname != "worldspawn" {
            return mk(
                Some("$qc_death_squish".to_string()),
                Some(victim.token),
                -1,
                "squished".to_string(),
                None,
                None,
                vec![victim.name.clone()],
            );
        }
        if !att.kill_string.is_empty() {
            return mk(
                Some(att.kill_string.clone()),
                Some(victim.token),
                -1,
                "died".to_string(),
                None,
                None,
                vec![victim.name.clone()],
            );
        }
        if !classic {
            if att.is_monster {
                let variant = att.aflag != 0.0;
                if let Some(key) = mg_monster_key(&att.classname, variant) {
                    let what = CTF_LOG_MONSTERS
                        .iter()
                        .find(|(k, _)| *k == att.classname.as_str())
                        .map(|(_, v)| (*v).to_string())
                        .unwrap_or_else(|| "died".to_string());
                    return mk(
                        Some(key.to_string()),
                        Some(victim.token),
                        -1,
                        what,
                        None,
                        None,
                        vec![victim.name.clone()],
                    );
                }
            }
            let rerelease_hazard = mg_hazard_key(&att.classname)
                .map(|k| {
                    let what = match att.classname.as_str() {
                        "explo_box" => "explosion",
                        "trap_shooter" | "trap_spikeshooter" => "spiked",
                        "fireball" => "fireball",
                        "trigger_changelevel" => "noexit",
                        _ => "died",
                    };
                    (k, what)
                })
                .or(match att.classname.as_str() {
                    "misc_explobox" | "misc_explobox2" => Some(("$qc_ks_blew_up", "explosion")),
                    "misc_fireball" => Some(("$qc_ks_lavaball", "fireball")),
                    _ => None,
                });
            if let Some((key, what)) = rerelease_hazard {
                return mk(
                    Some(key.to_string()),
                    Some(victim.token),
                    -1,
                    what.to_string(),
                    None,
                    None,
                    vec![victim.name.clone()],
                );
            }
        }
    }
    let key = if input.death_type == "falling" {
        "$qc_death_fall"
    } else {
        "$qc_death_died"
    };
    let what = if input.death_type == "falling" {
        "falling"
    } else {
        "died"
    };
    mk(
        Some(key.to_string()),
        Some(victim.token),
        -1,
        what.to_string(),
        None,
        None,
        vec![victim.name.clone()],
    )
}

/// `clientConnected`: a late joiner advances the intermission clock.
pub fn level_client_connected(
    game: &mut Q1EntityServices,
    state: &mut Q1LevelRulesState,
    seconds: f64,
    same_level: bool,
) -> IntermissionResult {
    if state.stage == 0 {
        return IntermissionResult::Waiting;
    }
    state.exit_after = f32(seconds);
    level_request_exit(game, state, seconds, true, same_level)
}

/// `advanceFinale`: finale stage advance.
pub fn level_advance_finale(
    game: &mut Q1EntityServices,
    state: &mut Q1LevelRulesState,
    seconds: f64,
) -> IntermissionResult {
    level_client_connected(game, state, seconds, false)
}

/// `deferExit`: push the exit window without travelling.
pub fn level_defer_exit(game: &Q1EntityServices, state: &mut Q1LevelRulesState, until: f64) {
    state.exit_after = f32(until);
    if let Some(w) = game.world_token {
        if let Some(a) = game.entity(w) {
            let _ = a;
        }
    }
}

/// `beginCutscene`: stage a cutscene exit.
pub fn level_begin_cutscene(state: &mut Q1LevelRulesState, map: &str, exit_after: f64) {
    state.next_map = map.to_string();
    state.stage = 1;
    state.exit_after = f32(exit_after);
}

/// Thin `obituary_live` wrapper (legacy call shape) over `q1_obituary_full`.
/// The attacker row is treated as a player killer; telefrag/suicide/FF
/// need the full input type (`q1_obituary_full`).
pub fn obituary_live(
    victim: u64,
    victim_name: &str,
    victim_health: i32,
    victim_weapon: Option<&str>,
    victim_water: &str,
    victim_water_level: i32,
    attacker: Option<u64>,
    attacker_weapon: Option<&str>,
    attacker_kill_string: &str,
    _random: f64,
    _teamplay: i32,
) -> ObituaryLive {
    // Victim weapon suicide (grenade/rocket) is the only self-branch this
    // thin shape can see; player-vs-player weapon dispatch mirrors TS.
    let victim_w = victim_weapon.map(|s| s.to_string());
    let attacker_w = attacker_weapon.map(|s| s.to_string());
    let mut victim_row = ObituaryActorInput::player(victim, victim_name);
    victim_row.health = victim_health;
    victim_row.weapon = victim_w.clone();
    victim_row.water_type = victim_water.to_string();
    victim_row.water_level = victim_water_level;
    let attacker_row = attacker.map(|t| {
        let mut a = ObituaryActorInput::player(t, "");
        a.weapon = attacker_w.clone();
        a.kill_string = attacker_kill_string.to_string();
        a
    });
    let input = ObituaryInput {
        classic: true,
        victim: victim_row,
        attacker: attacker_row,
        telefrag_owner: None,
        teamplay: _teamplay,
        death_type: String::new(),
        variant: None,
        roll: _random,
    };
    // NOTE: TS `q1Obituary` keys player kills by the *attacker's* weapon,
    // not the victim's (the old stub keyed the victim). Delegating to the
    // full dispatch is TS-correct; the old tests pass equal weapons so
    // they stay green either way.
    let _ = (victim_w, attacker_w);
    q1_obituary_full(&input)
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
