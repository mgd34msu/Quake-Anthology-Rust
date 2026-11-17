// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 charmed monster kernels. Pure core of
//! `src/content/q1/missionpacks/monsters/charmed-base.ts`, plus the
//! live bodies of `charm.ts` and `charmed-base.ts` (over
//! `base/grunt.ts`) on [`crate::q1_entity_services::Q1EntityServices`].

/// Charmed health.
pub const CHARMED_HEALTH: i32 = 30;
/// Charmed gib threshold.
pub const CHARMED_GIB_HEALTH: i32 = -35;
/// Charm range gate.
pub const CHARM_RANGE_GATE: f64 = 10.0;
/// Charmed species.
pub const CHARMED_SPECIES: [&str; 2] = ["soldier", "zombie"];

/// Gib due by health.
pub fn charmed_gib(health: i32) -> bool {
    health < CHARMED_GIB_HEALTH
}
/// Charm target gate: dead.
pub fn charm_target_dead(health: i32) -> bool {
    health <= 0
}

/// Charmer present when the charmed flag is set (`charm.ts` `charmer`).
pub fn charmer_present(charmed: i32) -> bool {
    charmed != 0
}

/// Distance band driving `huntCharmer` from `findCharmedTarget`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CharmedBand {
    /// Flee the charmer (distance under 120).
    HuntFlee,
    /// Hunt the charmer (distance over 200).
    Hunt,
    /// Search for a target in between.
    Search,
}

/// `findCharmedTarget` distance bands.
pub fn charmed_band(distance: f64) -> CharmedBand {
    if distance < 120.0 {
        CharmedBand::HuntFlee
    } else if distance > 200.0 {
        CharmedBand::Hunt
    } else {
        CharmedBand::Search
    }
}

/// Target range gate shared by charmed and hipnotic targeting.
pub fn target_too_far(distance: f64) -> bool {
    distance >= 1000.0
}

/// Hipnotic field-of-view gate: beyond 120, a target outside the
/// forward cone (dot at most 0.3) is rejected unless it is hostile
/// and closer than 500.
pub fn hipnotic_fov_reject(distance: f64, dot: f64, hostile_active: bool) -> bool {
    if distance < 120.0 {
        return false;
    }
    (distance >= 500.0 || !hostile_active) && dot <= 0.3
}

/// `armyCheckAttack` distance ladder (grunt kind).
pub fn charmed_army_chance(distance: f64) -> f64 {
    if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    }
}

/// `dogCheckAttack` bands (grunt kind): melee under 120, leap 80-150.
pub const CHARMED_DOG_MELEE_DISTANCE: f64 = 120.0;
pub const CHARMED_DOG_LEAP_MIN: f64 = 80.0;
pub const CHARMED_DOG_LEAP_MAX: f64 = 150.0;

/// `dogCheckAttack` horizontal band gate.
pub fn charmed_dog_leap_band(horizontal: f64, vertical_overlap: bool) -> bool {
    vertical_overlap && horizontal >= CHARMED_DOG_LEAP_MIN && horizontal <= CHARMED_DOG_LEAP_MAX
}

/// Morph fire spread: tight beyond 400, wide otherwise.
pub fn morph_fire_spread(distance: f64) -> f64 {
    if distance > 400.0 {
        0.04
    } else {
        0.1
    }
}

/// Morph stab melee range.
pub const MORPH_STAB_RANGE: f64 = 90.0;
/// Morph smack range.
pub const MORPH_SMACK_RANGE: f64 = 100.0;

// --- Live charm actions (missionpacks/monsters/charm.ts) ---
// huntCharmer / updateGoal / walkWithCharmer / findCharmedTarget /
// findHipnoticTarget over Q1EntityServices. Charmer identity lives in
// `fields["charmer"]` (token); goals in `charmed_goal` actors.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }
fn emit_charm(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}
fn num_c(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_c(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}
fn origin_c(game: &Q1EntityServices, token: u64) -> [f64; 3] { game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]) }
fn vlen_c(d: [f64; 3]) -> f64 { f32((f32(d[0]*d[0]) + f32(d[1]*d[1]) + f32(d[2]*d[2])).sqrt()) }
fn yaw_c(d: [f64; 3]) -> f64 { let x = f32(d[0]); let y = f32(d[1]); if x == 0.0 && y == 0.0 { 0.0 } else { (y.atan2(x).to_degrees() + 360.0) % 360.0 } }

/// `charmer(monster)`: owner when charmed flag is set.
pub fn charmer_live(game: &Q1EntityServices, token: u64) -> Option<u64> {
    if num_c(game, token, "charmed") == 0.0 { return None; }
    game.entity(token).and_then(|e| e.fields.get("charmer")).and_then(|v| v.parse::<u64>().ok())
}

/// `updateGoal`: (re)create the charmed goal actor at the charmer body.
/// State 1 always creates a fresh goal and advances to 2 (TS parity);
/// state 2 tracks the charmer only through a clear trace, any other
/// state parks the goal 300 units past the charmer, away from it.
pub fn update_goal_live(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    let owner = charmer_live(game, token)?;
    if !game.contains(owner) { return None; }
    let body_at = origin_c(game, owner);
    let mut goal = game.entity(token).and_then(|e| e.fields.get("trigger_field")).and_then(|v| v.parse::<u64>().ok()).filter(|t| game.contains(*t));
    if num_c(game, token, "huntingcharmer") == 1.0 {
        let g = game.create("charmed_goal", None, None);
        if let Some(a) = game.entity_mut(token) { a.fields.insert("trigger_field".to_string(), g.to_string()); }
        game.set_origin(g, body_at);
        set_c(game, token, "huntingcharmer", 2.0);
        if let Some(a) = game.entity_mut(token) { a.fields.insert("goalentity".to_string(), g.to_string()); }
        goal = Some(g);
    }
    let goal = goal?;
    if num_c(game, token, "huntingcharmer") == 2.0 {
        let from = origin_c(game, token);
        if game.trace(from, body_at, Some(token), false).fraction == 1.0 {
            game.set_origin(goal, body_at);
        }
    } else {
        // flee offset 300 along away-from-charmer direction
        let from = origin_c(game, token);
        let d = [f32(from[0]-body_at[0]), f32(from[1]-body_at[1]), f32(from[2]-body_at[2])];
        let l = vlen_c(d);
        let off = if l == 0.0 { [0.0; 3] } else { [f32(d[0]/l*300.0), f32(d[1]/l*300.0), f32(d[2]/l*300.0)] };
        game.set_origin(goal, [f32(body_at[0]+off[0]), f32(body_at[1]+off[1]), f32(body_at[2]+off[2])]);
    }
    Some(goal)
}

/// `huntCharmer(monster, flee)` live.
pub fn hunt_charmer_live(game: &mut Q1EntityServices, token: u64, flee: bool) {
    set_c(game, token, "huntingcharmer", 1.0);
    let goal = update_goal_live(game, token);
    if flee { set_c(game, token, "huntingcharmer", 3.0); }
    else if let Some(g) = goal {
        let from = origin_c(game, token);
        let to = origin_c(game, g);
        if let Some(a) = game.entity_mut(token) { a.ideal_yaw = yaw_c([f32(to[0]-from[0]), f32(to[1]-from[1]), 0.0]); }
    }
    emit_charm(game, "frame", "walk", Some(token));
    // charmed frame is host-driven think (no unregistered schedule)
}

/// `walkWithCharmer(monster, distance)` live. The hipnotic
/// `findTarget` dispatch (`findCharmedTarget ?? findHipnoticTarget`)
/// runs first and short-circuits the walk on a find or a stopped hunt.
pub fn walk_with_charmer_live(game: &mut Q1EntityServices, token: u64, distance: f64) -> bool {
    if charmer_live(game, token).is_none() { return false; }
    let found = match find_charmed_target_live(game, token) {
        CharmedTargetResult::Found | CharmedTargetResult::Stopped => true,
        CharmedTargetResult::Searching => false,
        CharmedTargetResult::NoCharmer => find_hipnotic_target_live(game, token),
    };
    if found { return true; }
    let goal = game.entity(token).and_then(|e| e.fields.get("goalentity")).and_then(|v| v.parse::<u64>().ok()).filter(|t| game.contains(*t));
    let goal = goal.or_else(|| game.path_goal(&game.entity(token).map(|e| e.monster_path.clone()).unwrap_or_default()));
    if goal.is_some() { emit_charm(game, "move-to-goal", &format!("{distance}"), Some(token)); }
    if num_c(game, token, "huntingcharmer") != 0.0 {
        // TS halves the remaining think while hunting; cadence stays
        // host-driven, so the delay is observable as an event only.
        let next = game.entity(token).map(|e| e.next_think).unwrap_or(game.time);
        emit_charm(game, "delay", &format!("{}", f32((next - game.time) / 2.0)), Some(token));
    }
    true
}

/// `stopHunting`: tear down the charmed goal and resume stand.
pub fn stop_hunting_live(game: &mut Q1EntityServices, token: u64) {
    let goal = game.entity(token).and_then(|e| e.fields.get("trigger_field")).and_then(|v| v.parse::<u64>().ok()).filter(|t| game.contains(*t));
    if num_c(game, token, "huntingcharmer") > 1.0 {
        if let Some(g) = goal {
            let _ = game.remove(g);
        }
    }
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("goalentity".to_string(), "null".to_string());
    }
    set_c(game, token, "huntingcharmer", 0.0);
    emit_charm(game, "frame", "stand", Some(token));
}

/// `findCharmedTarget` return code (TS `boolean | null`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharmedTargetResult {
    /// No charmer: TS returns null.
    NoCharmer,
    /// A target was found and `found()` was invoked.
    Found,
    /// Searching continues without a target.
    Searching,
    /// The hunt is close enough to stop.
    Stopped,
}

fn range_distance_c(game: &Q1EntityServices, from: u64, to: u64) -> f64 {
    let a = origin_c(game, from);
    let b = origin_c(game, to);
    vlen_c([f32(b[0] - a[0]), f32(b[1] - a[1]), f32(b[2] - a[2])])
}

/// `findCharmedTarget`: chase/flee the charmer or pick the nearest
/// visible rival within 1500 (adopted only under 1000, invisible exempt).
pub fn find_charmed_target_live(game: &mut Q1EntityServices, token: u64) -> CharmedTargetResult {
    let owner = match charmer_live(game, token) {
        Some(o) => o,
        None => return CharmedTargetResult::NoCharmer,
    };
    // TS reads the owner body here: a missing owner searches no further.
    if !game.contains(owner) { return CharmedTargetResult::Searching; }
    if let Some(a) = game.entity_mut(token) { a.effects |= 8; }
    if num_c(game, token, "huntingcharmer") > 0.0 {
        let goal = update_goal_live(game, token);
        let distance = match goal {
            Some(g) => range_distance_c(game, token, g),
            None => f64::INFINITY,
        };
        if distance < 150.0 {
            if num_c(game, token, "huntingcharmer") == 3.0 && distance > 120.0 {
                return CharmedTargetResult::Searching;
            }
            stop_hunting_live(game, token);
            return CharmedTargetResult::Stopped;
        }
    } else {
        let d = range_distance_c(game, token, owner);
        match charmed_band(d) {
            CharmedBand::HuntFlee => {
                hunt_charmer_live(game, token, true);
                return CharmedTargetResult::Searching;
            }
            CharmedBand::Hunt => {
                hunt_charmer_live(game, token, false);
                return CharmedTargetResult::Searching;
            }
            CharmedBand::Search => {}
        }
    }
    let mut selected: Option<u64> = None;
    let mut best = 1500.0;
    let from = origin_c(game, token);
    let tokens: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
    for actor in tokens {
        if actor == token || actor == owner {
            continue;
        }
        let candidate = match game.entity(actor) {
            Some(c) => c,
            None => continue,
        };
        if (candidate.movement_flags & 128) != 0 || (candidate.movement_flags & 32) == 0 {
            continue;
        }
        if candidate.fields.get("charmer").and_then(|v| v.parse::<u64>().ok()) == Some(owner) {
            continue;
        }
        if game.host.health_of(actor) <= 0.0 {
            continue;
        }
        // `monster.visible` is a host LOS + range gate; the Null host keeps
        // this false so pure-kernel tests exercise the band logic only.
        if !game.host.visible(from, candidate.origin) {
            continue;
        }
        let r = range_distance_c(game, token, actor);
        if r < best {
            best = r;
            selected = Some(actor);
        }
    }
    let Some(pick) = selected else { return CharmedTargetResult::Searching };
    if Some(pick) == game.entity(token).and_then(|e| e.monster_enemy) || best >= 1000.0 {
        return CharmedTargetResult::Searching;
    }
    let invisible_until = game.entity(pick).map(|e| e.number("powerup:invisibility")).unwrap_or(0.0);
    if invisible_until > game.time {
        return CharmedTargetResult::Searching;
    }
    found_c(game, token, pick);
    CharmedTargetResult::Found
}

/// `findHipnoticTarget`: sight-cache / checkClient with the 1000/120/500
/// range and 0.3 forward-cone gates, deferring non-players to their enemy.
pub fn find_hipnotic_target_live(game: &mut Q1EntityServices, token: u64) -> bool {
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    let sight_time = num_c(game, token, "sight_time");
    let mut candidate: Option<u64> = None;
    if sight_time >= game.time - 0.1 && (flags & 3) == 0 {
        let sight = game.entity(token).and_then(|e| e.fields.get("sight_entity")).and_then(|v| v.parse::<u64>().ok());
        if let Some(s) = sight {
            if game.entity(s).and_then(|e| e.monster_enemy) == game.entity(token).and_then(|e| e.monster_enemy) {
                return false;
            }
        }
        candidate = sight;
    } else {
        let from = origin_c(game, token);
        let mut best: Option<(f64, u64)> = None;
        for a in &game.entities {
            if !game.host.is_player(a.token) {
                continue;
            }
            let d = vlen_c([f32(a.origin[0] - from[0]), f32(a.origin[1] - from[1]), f32(a.origin[2] - from[2])]);
            if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, a.token));
            }
        }
        candidate = best.map(|(_, t)| t);
    }
    let cand = match candidate {
        Some(c) if Some(c) != game.entity(token).and_then(|e| e.monster_enemy) => c,
        _ => return false,
    };
    let flags_of = game.entity(cand).map(|e| e.movement_flags).unwrap_or(0);
    if (flags_of & 128) != 0 {
        return false;
    }
    if game.entity(cand).map(|e| e.number("powerup:invisibility")).unwrap_or(0.0) > game.time {
        return false;
    }
    let distance = range_distance_c(game, token, cand);
    if distance >= 1000.0 {
        return false;
    }
    if !game.host.visible(origin_c(game, token), origin_c(game, cand)) {
        return false;
    }
    if distance >= 120.0 {
        let hostile = game.entity(cand).map(|e| e.number("show_hostile")).unwrap_or(0.0);
        // TS rejects on `hostile < game.time`, so equality still shields.
        let hostile_active = hostile >= game.time;
        // Forward dot against body yaw.
        let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
        let yaw = f32(angles[1].to_radians());
        let forward = [f32(yaw.cos()), f32(yaw.sin()), 0.0];
        let d = [f32(origin_c(game, cand)[0] - origin_c(game, token)[0]), f32(origin_c(game, cand)[1] - origin_c(game, token)[1]), f32(origin_c(game, cand)[2] - origin_c(game, token)[2])];
        let l = vlen_c(d);
        let dot = if l == 0.0 { 0.0 } else { f32(f32(d[0] / l) * forward[0] + f32(d[1] / l) * forward[1]) };
        if hipnotic_fov_reject(distance, dot as f64, hostile_active) {
            return false;
        }
    }
    if game.entity(cand).map(|e| e.number("charmed")).unwrap_or(0.0) == 0.0 && !game.host.is_player(cand) {
        match game.entity(cand).and_then(|e| e.monster_enemy) {
            Some(s) if game.host.is_player(s) => {
                found_c(game, token, s);
                return true;
            }
            _ => return false,
        }
    }
    found_c(game, token, cand);
    true
}

// --- Hipnotic army/dog live bodies (`charmed-base.ts` over
// `base/grunt.ts`) ---
// Definition bodies only: the `MissionMonster` pain/die wrappers
// (retaliate, counted death, kill counting) and frame-operation
// playback stay with the monster runtime. `fireBullets` ballistics
// and `walkMove`/`checkBottom`/`changeYaw` physics are host seams,
// emitted here exactly as the sibling live layers emit them.

/// Hipnotic dog health (`hipnoticDogDefinition` spec).
pub const CHARMED_DOG_HEALTH: i32 = 25;
/// Hipnotic army head gib model.
pub const HIPNOTIC_ARMY_HEAD: &str = "h_guard";
/// Hipnotic dog head gib model.
pub const HIPNOTIC_DOG_HEAD: &str = "h_dog";
/// Hipnotic army gib models, in throw order.
pub const HIPNOTIC_ARMY_GIBS: [&str; 3] = ["gib1", "gib2", "gib3"];
/// Hipnotic dog gib models, in throw order.
pub const HIPNOTIC_DOG_GIBS: [&str; 3] = ["gib3", "gib3", "gib3"];
/// Hipnotic army bounds (`humanBounds`).
pub const HIPNOTIC_ARMY_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]);
/// Hipnotic dog bounds.
pub const HIPNOTIC_DOG_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 40.0]);

/// Army death pick: `random() < 0.5` falls, otherwise crumples.
pub fn hipnotic_army_die_frame(roll: f64) -> &'static str {
    if roll < 0.5 { "army_die1" } else { "army_cdie1" }
}

/// Dog death pick: `random() > 0.5` falls, otherwise rolls.
pub fn hipnotic_dog_die_frame(roll: f64) -> &'static str {
    if roll > 0.5 { "dog_die1" } else { "dog_dieb1" }
}

/// `dogCheckAttack` vertical overlap over actual body bounds: own
/// span must cross the target's lower three-quarter band.
pub fn dog_vertical_overlap(
    own_origin_z: f64,
    own_min_z: f64,
    own_max_z: f64,
    target_origin_z: f64,
    target_min_z: f64,
    target_max_z: f64,
) -> bool {
    let height = f32(target_max_z - target_min_z);
    f32(own_origin_z + own_min_z) <= f32(f32(target_origin_z + target_min_z) + f32(height * 0.75))
        && f32(own_origin_z + own_max_z) >= f32(f32(target_origin_z + target_min_z) + f32(height * 0.25))
}

fn sub_c(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f32(a[0] - b[0]), f32(a[1] - b[1]), f32(a[2] - b[2])]
}

/// `BaseMonster.eye`: origin plus `view_ofs`, else 25 high. The fish
/// height and host view-height table have no army/dog case here.
fn eye_c(game: &Q1EntityServices, token: u64) -> Option<[f64; 3]> {
    let e = game.entity(token)?;
    let off = if e.fields.contains_key("view_ofs") { e.vector("view_ofs") } else { [0.0, 0.0, 25.0] };
    Some([f32(e.origin[0] + off[0]), f32(e.origin[1] + off[1]), f32(e.origin[2] + off[2])])
}

/// `rangeDistance`: eye-to-eye length, infinite without both bodies.
fn range_eye_c(game: &Q1EntityServices, from: u64, to: u64) -> f64 {
    match (eye_c(game, from), eye_c(game, to)) {
        (Some(a), Some(b)) => vlen_c(sub_c(b, a)),
        _ => f64::INFINITY,
    }
}

/// `visible`: clear eye trace, monsters do not block. The TS
/// `inOpen && inWater` contents leg has no `Q1Trace` field yet.
fn visible_c(game: &Q1EntityServices, token: u64, target: u64) -> bool {
    let (Some(a), Some(b)) = (eye_c(game, token), eye_c(game, target)) else { return false };
    game.trace(a, b, Some(token), false).fraction == 1.0
}

/// `face`: aim `ideal_yaw` at the enemy origin (`changeYaw` turning
/// itself is a host physics seam).
fn face_c(game: &mut Q1EntityServices, token: u64) {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else { return };
    if !game.contains(enemy) { return; }
    let d = sub_c(origin_c(game, enemy), origin_c(game, token));
    if let Some(a) = game.entity_mut(token) { a.ideal_yaw = yaw_c(d); }
}

fn play_c(game: &mut Q1EntityServices, token: u64, frame: &str) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert("pack.frame".to_string(), frame.to_string()); }
    emit_charm(game, "frame", frame, Some(token));
}

fn sound_c(game: &Q1EntityServices, token: u64, path: &str) {
    emit_charm(game, "sound", path, Some(token));
}

/// `attackFinished(seconds)`: always clears the refire latch; classic
/// nightmare stamps no cooldown.
fn attack_finished_c(game: &mut Q1EntityServices, token: u64, seconds: f64) {
    set_c(game, token, "monster_refired", 0.0);
    let stamp = game.edition_rerelease || game.skill != 3;
    let until = f32(game.time + seconds);
    if let Some(a) = game.entity_mut(token) {
        a.monster_refired = false;
        if stamp { a.monster_attack_finished = until; }
    }
}

/// `MissionMonster.found` + hipnotic `foundDefault`: never adopt the
/// charmer or a fellow charmed monster; otherwise run at the target
/// with a one-second hostile window and attack delay. The global
/// sight cache TS publishes for players has only the per-actor
/// `sight_*` adaptation in this crate, so it is not restamped here.
fn found_c(game: &mut Q1EntityServices, token: u64, target: u64) {
    if let Some(owner) = charmer_live(game, token) {
        let fellow = game.entity(target).and_then(|e| e.fields.get("charmer")).and_then(|v| v.parse::<u64>().ok()) == Some(owner);
        if target == owner || fellow {
            if let Some(a) = game.entity_mut(token) { a.monster_enemy = None; }
            return;
        }
    }
    if let Some(a) = game.entity_mut(token) {
        a.monster_enemy = Some(target);
        a.monster_mode = "run".to_string();
        a.fields.insert("goalentity".to_string(), target.to_string());
    }
    set_c(game, token, "show_hostile", game.time + 1.0);
    let classname = game.classname(token);
    let (sight, run) = match classname.as_str() {
        "monster_army" => ("soldier/sight1.wav", "army_run1"),
        "monster_dog" => ("dog/dsight.wav", "dog_run1"),
        _ => ("", "run"),
    };
    if !sight.is_empty() { sound_c(game, token, sight); }
    play_c(game, token, run);
    let d = sub_c(origin_c(game, target), origin_c(game, token));
    if let Some(a) = game.entity_mut(token) { a.ideal_yaw = yaw_c(d); }
    attack_finished_c(game, token, 1.0);
    emit_charm(game, "found", &format!("{target}"), Some(token));
}

/// `armyFire` (`charmed-base.ts`): face, rifle sound even without an
/// enemy, then four lead-aimed bullets at 0.1 spread. Unlike the
/// base grunt, this kind adds no muzzleflash effect of its own;
/// ballistics stay a `fire-bullets` host remainder.
pub fn hipnotic_army_fire_live(game: &mut Q1EntityServices, token: u64) {
    face_c(game, token);
    sound_c(game, token, "soldier/sattck1.wav");
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else { return };
    if !game.contains(enemy) { return; }
    let vel = game.entity(enemy).map(|e| e.velocity).unwrap_or([0.0; 3]);
    let lead = [f32(vel[0] * 0.2), f32(vel[1] * 0.2), f32(vel[2] * 0.2)];
    let aim = sub_c(sub_c(origin_c(game, enemy), lead), origin_c(game, token));
    let len = vlen_c(aim);
    let dir = if len == 0.0 { [0.0; 3] } else { [f32(aim[0] / len), f32(aim[1] / len), f32(aim[2] / len)] };
    let angle = game.entity(token).map(|e| e.vector("v_angle")).unwrap_or([0.0; 3]);
    emit_charm(game, "fire-bullets", &format!("charmed-army:{dir:?}:{angle:?}"), Some(token));
}

/// `grunt:army_atk5`: face, fire, muzzle effect bit.
pub fn hipnotic_army_atk5_live(game: &mut Q1EntityServices, token: u64) {
    face_c(game, token);
    hipnotic_army_fire_live(game, token);
    if let Some(a) = game.entity_mut(token) { a.effects |= 2; }
}

/// `grunt:army_atk7`: nightmare refires once while the enemy shows.
pub fn hipnotic_army_atk7_live(game: &mut Q1EntityServices, token: u64) {
    face_c(game, token);
    let refired = game.entity(token).map(|e| e.monster_refired).unwrap_or(false) || num_c(game, token, "monster_refired") != 0.0;
    if game.skill != 3 || refired { return; }
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else { return };
    if !visible_c(game, token, enemy) { return; }
    set_c(game, token, "monster_refired", 1.0);
    if let Some(a) = game.entity_mut(token) { a.monster_refired = true; }
    play_c(game, token, "army_atk1");
}

/// `armyCheckAttack`: the eye trace must reach the enemy (monsters
/// block), then the distance ladder rolls; committing clears the
/// refire latch through `attackFinished`. The trace contents leg
/// (`inOpen && inWater`) remains a world-host remainder.
pub fn hipnotic_army_check_attack_live(game: &mut Q1EntityServices, token: u64) -> bool {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else { return false };
    let (Some(start), Some(end)) = (eye_c(game, token), eye_c(game, enemy)) else { return false };
    let distance = range_eye_c(game, token, enemy);
    let until = game.entity(token).map(|e| e.monster_attack_finished).unwrap_or(0.0);
    if game.time < until || target_too_far(distance) { return false; }
    if game.trace(start, end, Some(token), true).actor != Some(enemy) { return false; }
    if game.host.random() >= charmed_army_chance(distance) { return false; }
    play_c(game, token, "army_atk1");
    let roll = game.host.random();
    attack_finished_c(game, token, 1.0 + roll);
    if game.host.random() < 0.3 {
        let lefty = num_c(game, token, "lefty") == 0.0;
        set_c(game, token, "lefty", if lefty { 1.0 } else { 0.0 });
    }
    true
}

/// `armyPain`: one roll drives window, frame and sound together.
pub fn hipnotic_army_pain_live(game: &mut Q1EntityServices, token: u64) {
    let until = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
    if until > game.time { return; }
    let r = game.host.random();
    let next = f32(game.time + if r < 0.2 { 0.6 } else { 1.1 });
    if let Some(a) = game.entity_mut(token) { a.monster_pain_finished = next; }
    play_c(game, token, if r < 0.2 { "army_pain1" } else if r < 0.6 { "army_painb1" } else { "army_painc1" });
    sound_c(game, token, if r < 0.2 { "soldier/pain1.wav" } else { "soldier/pain2.wav" });
}

/// `dropShells`: go non-solid and leave five shells behind.
pub fn hipnotic_drop_shells_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) { a.solid = "none".to_string(); }
    game.link(token);
    let _ = crate::q1_base_live::drop_backpack(game, origin_c(game, token), None, 5, 0, 0, 0);
}

/// `walkBack` (`ai_back`): step away backwards (host `walkMove`).
pub fn hipnotic_walk_back_live(game: &mut Q1EntityServices, token: u64, distance: f64) {
    let yaw = f32(game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0) + 180.0);
    emit_charm(game, "walk-back", &format!("{yaw}:{distance}"), Some(token));
}

/// `grunt:army_die3`: drop the shells.
pub fn hipnotic_army_die3_live(game: &mut Q1EntityServices, token: u64) {
    hipnotic_drop_shells_live(game, token);
}

/// `grunt:army_cdie3`: drop the shells, then stagger back 4.
pub fn hipnotic_army_cdie3_live(game: &mut Q1EntityServices, token: u64) {
    hipnotic_drop_shells_live(game, token);
    hipnotic_walk_back_live(game, token, 4.0);
}

/// Hipnotic army `die`: gib in place under -35 (head first, so TS
/// reads the gib origin from the thrown head), else fall or crumple.
pub fn hipnotic_army_die_live(game: &mut Q1EntityServices, token: u64) {
    let health = game.health(token);
    if health < CHARMED_GIB_HEALTH as f64 {
        sound_c(game, token, "player/udeath.wav");
        let _ = crate::q1_base_live::throw_head(game, token, HIPNOTIC_ARMY_HEAD, health);
        let at = origin_c(game, token);
        for model in HIPNOTIC_ARMY_GIBS {
            let _ = crate::q1_base_live::throw_gib(game, at, model, health);
        }
        return;
    }
    sound_c(game, token, "soldier/death1.wav");
    let frame = hipnotic_army_die_frame(game.host.random());
    play_c(game, token, frame);
}

/// `dogBite`: charge the enemy, then bite for triple-random damage
/// when it can be hurt inside origin distance 100 (the charge step
/// itself is host movement; mode plus event record the call).
pub fn hipnotic_dog_bite_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else { return Ok(()) };
    if let Some(a) = game.entity_mut(token) { a.monster_mode = "charge".to_string(); }
    emit_charm(game, "ai-charge", "10", Some(token));
    if !game.contains(enemy) { return Ok(()); }
    let distance = range_distance_c(game, token, enemy);
    if game.can_damage(enemy, token) && distance <= 100.0 {
        let damage = f32((game.host.random() + game.host.random() + game.host.random()) * 8.0);
        game.damage(enemy, token, Some(token), damage, "dog_bite")?;
    }
    Ok(())
}

/// `rottweiler:dog_leap2` (`dogLeap` with the hipnotic touch):
/// hop one unit up and throw forward 300, rising 200, airborne.
pub fn hipnotic_dog_leap_live(game: &mut Q1EntityServices, token: u64) {
    face_c(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.touch = Some("hipnotic:Dog_JumpTouch".to_string());
        let forward = crate::q1_addon_ctf_live::basis_q1(a.angles).forward;
        a.origin = [a.origin[0], a.origin[1], f32(a.origin[2] + 1.0)];
        a.velocity = [f32(forward[0] * 300.0), f32(forward[1] * 300.0), f32(f32(forward[2] * 300.0) + 200.0)];
        a.ground = None;
        a.movement_flags &= !512;
    }
}

/// Hipnotic `Dog_JumpTouch`: damage anything hittable over speed
/// 300; land running with ground below, leap again off a grounded
/// edge, otherwise keep flying. The host `checkBottom` probe is
/// approximated by the body ground actor in this crate.
pub fn hipnotic_dog_jump_touch_live(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if game.health(token) <= 0.0 { return Ok(()); }
    let speed = vlen_c(game.entity(token).map(|e| e.velocity).unwrap_or([0.0; 3]));
    if game.can_take_damage(other) && speed > 300.0 {
        let damage = f32(10.0 + 10.0 * game.host.random());
        game.damage(other, token, Some(token), damage, "dog_jump")?;
    }
    let grounded = game.entity(token).map(|e| e.ground.is_some()).unwrap_or(false);
    let onground = (game.entity(token).map(|e| e.movement_flags).unwrap_or(0) & 512) != 0;
    if !grounded {
        if onground {
            if let Some(a) = game.entity_mut(token) { a.touch = None; }
            play_c(game, token, "dog_leap1");
        }
        return Ok(());
    }
    if let Some(a) = game.entity_mut(token) { a.touch = None; }
    play_c(game, token, "dog_run1");
    Ok(())
}

/// `dogCheckAttack`: bite inside eye range 120, else leap through
/// the 80-150 horizontal band when the vertical spans overlap.
pub fn hipnotic_dog_check_attack_live(game: &mut Q1EntityServices, token: u64) -> bool {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else { return false };
    if range_eye_c(game, token, enemy) < CHARMED_DOG_MELEE_DISTANCE {
        if let Some(a) = game.entity_mut(token) { a.attack_state = "melee".to_string(); }
        return true;
    }
    let (vertical, horizontal) = match (game.entity(token), game.entity(enemy)) {
        (Some(own), Some(tgt)) => {
            let vertical = dog_vertical_overlap(
                own.origin[2], own.bounds_min[2], own.bounds_max[2],
                tgt.origin[2], tgt.bounds_min[2], tgt.bounds_max[2],
            );
            let dx = f32(tgt.origin[0] - own.origin[0]);
            let dy = f32(tgt.origin[1] - own.origin[1]);
            (vertical, f32((f32(dx * dx) + f32(dy * dy)).sqrt()))
        }
        _ => return false,
    };
    if !charmed_dog_leap_band(horizontal, vertical) { return false; }
    if let Some(a) = game.entity_mut(token) { a.attack_state = "missile".to_string(); }
    true
}

/// Hipnotic dog `melee`: enter the bite sequence.
pub fn hipnotic_dog_melee_live(game: &mut Q1EntityServices, token: u64) {
    play_c(game, token, "dog_atta1");
}

/// `dogPain`: yelp, then either pain sequence at even odds.
pub fn hipnotic_dog_pain_live(game: &mut Q1EntityServices, token: u64) {
    sound_c(game, token, "dog/dpain1.wav");
    let frame = if game.host.random() > 0.5 { "dog_pain1" } else { "dog_painb1" };
    play_c(game, token, frame);
}

/// Hipnotic dog `die`: gib under -35 (meat first, head last), else
/// go non-solid at once and fall or roll.
pub fn hipnotic_dog_die_live(game: &mut Q1EntityServices, token: u64) {
    let health = game.health(token);
    if health < CHARMED_GIB_HEALTH as f64 {
        sound_c(game, token, "player/udeath.wav");
        let at = origin_c(game, token);
        for model in HIPNOTIC_DOG_GIBS {
            let _ = crate::q1_base_live::throw_gib(game, at, model, health);
        }
        let _ = crate::q1_base_live::throw_head(game, token, HIPNOTIC_DOG_HEAD, health);
        return;
    }
    sound_c(game, token, "dog/ddeath.wav");
    if let Some(a) = game.entity_mut(token) { a.solid = "none".to_string(); }
    game.link(token);
    let frame = hipnotic_dog_die_frame(game.host.random());
    play_c(game, token, frame);
}

#[cfg(test)]
mod q1_charmed_tests {
    use super::*;

    #[test]
    fn health() {
        assert_eq!(CHARMED_HEALTH, 30);
        assert_eq!(CHARMED_GIB_HEALTH, -35);
        assert!(charmed_gib(-36));
        assert!(!charmed_gib(-35));
        assert_eq!(CHARM_RANGE_GATE, 10.0);
        assert_eq!(CHARMED_SPECIES, ["soldier", "zombie"]);
    }

    #[test]
    fn targets() {
        assert!(charm_target_dead(0));
        assert!(charm_target_dead(-10));
        assert!(!charm_target_dead(1));
    }

    #[test]
    fn charm_bands() {
        assert!(charmer_present(1));
        assert!(!charmer_present(0));
        assert_eq!(charmed_band(100.0), CharmedBand::HuntFlee);
        assert_eq!(charmed_band(120.0), CharmedBand::Search);
        assert_eq!(charmed_band(200.0), CharmedBand::Search);
        assert_eq!(charmed_band(201.0), CharmedBand::Hunt);
        assert!(target_too_far(1000.0));
        assert!(!target_too_far(999.0));
        assert!(!hipnotic_fov_reject(100.0, -1.0, false));
        assert!(hipnotic_fov_reject(120.0, 0.3, false));
        assert!(!hipnotic_fov_reject(120.0, 0.31, false));
        assert!(!hipnotic_fov_reject(499.0, 0.0, true));
        assert!(hipnotic_fov_reject(500.0, 0.0, true));
    }

    #[test]
    fn attack_ladders() {
        assert_eq!(charmed_army_chance(100.0), 0.9);
        assert_eq!(charmed_army_chance(120.0), 0.4);
        assert_eq!(charmed_army_chance(500.0), 0.05);
        assert!(charmed_dog_leap_band(100.0, true));
        assert!(!charmed_dog_leap_band(79.0, true));
        assert!(!charmed_dog_leap_band(151.0, true));
        assert!(!charmed_dog_leap_band(100.0, false));
        assert_eq!(morph_fire_spread(401.0), 0.04);
        assert_eq!(morph_fire_spread(400.0), 0.1);
        assert_eq!(MORPH_STAB_RANGE, 90.0);
        assert_eq!(MORPH_SMACK_RANGE, 100.0);
    }
}


#[cfg(test)]
mod live_charm_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn charm_actions() {
        let mut game = Q1EntityServices::default();
        let charmer = game.create("player", None, None);
        let m = game.create("monster_army", None, None);
        if let Some(a) = game.entity_mut(m) { a.fields.insert("charmer".to_string(), charmer.to_string()); a.fields.insert("charmed".to_string(), "1".to_string()); }
        if let Some(a) = game.entity_mut(charmer) { a.origin = [0.0,0.0,0.0]; }
        if let Some(a) = game.entity_mut(m) { a.origin = [10.0,0.0,0.0]; }
        assert_eq!(charmer_live(&game, m), Some(charmer));
        hunt_charmer_live(&mut game, m, false);
        assert!(update_goal_live(&mut game, m).is_some());
        assert!(walk_with_charmer_live(&mut game, m, 5.0));
        stop_hunting_live(&mut game, m);
        // Band-driven: too close -> flee hunt; too far -> hunt.
        let m2 = game.create("monster_army", None, None);
        if let Some(a) = game.entity_mut(m2) { a.fields.insert("charmer".to_string(), charmer.to_string()); a.fields.insert("charmed".to_string(), "1".to_string()); a.origin = [100.0,0.0,0.0]; }
        if let Some(a) = game.entity_mut(charmer) { a.origin = [0.0,0.0,0.0]; }
        let r = find_charmed_target_live(&mut game, m2);
        assert_eq!(r, CharmedTargetResult::Searching);
        assert_eq!(num_c(&game, m2, "huntingcharmer"), 3.0); // flee under 120
        // No charmer -> null.
        let m3 = game.create("monster_army", None, None);
        assert_eq!(find_charmed_target_live(&mut game, m3), CharmedTargetResult::NoCharmer);
        // Hipnotic target with no players -> false.
        assert!(!find_hipnotic_target_live(&mut game, m3));
    }
}

