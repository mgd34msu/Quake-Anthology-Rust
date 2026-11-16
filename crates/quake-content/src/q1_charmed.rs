// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 charmed monster kernels. Pure core of
//! `src/content/q1/missionpacks/monsters/charmed-base.ts`.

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
pub fn update_goal_live(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    let owner = charmer_live(game, token)?;
    let body_at = origin_c(game, owner);
    // existing goal via trigger_field
    let existing = game.entity(token).and_then(|e| e.fields.get("trigger_field")).and_then(|v| v.parse::<u64>().ok()).filter(|t| game.contains(*t));
    let goal = match existing { Some(g) => g, None => {
        if num_c(game, token, "huntingcharmer") != 1.0 { return None; }
        let g = game.create("charmed_goal", None, None);
        if let Some(a) = game.entity_mut(g) { a.origin = body_at; }
        if let Some(a) = game.entity_mut(token) { a.fields.insert("trigger_field".to_string(), g.to_string()); a.fields.insert("goalentity".to_string(), g.to_string()); }
        set_c(game, token, "huntingcharmer", 2.0);
        g
    }};
    if num_c(game, token, "huntingcharmer") == 2.0 {
        // Move goal to charmer (LOS check omitted here; host trace owns it).
        if let Some(a) = game.entity_mut(goal) { a.origin = body_at; }
    } else {
        // flee offset 300 along away-from-charmer direction
        let from = origin_c(game, token);
        let d = [f32(from[0]-body_at[0]), f32(from[1]-body_at[1]), f32(from[2]-body_at[2])];
        let l = vlen_c(d);
        let off = if l == 0.0 { [0.0; 3] } else { [f32(d[0]/l*300.0), f32(d[1]/l*300.0), f32(d[2]/l*300.0)] };
        if let Some(a) = game.entity_mut(goal) { a.origin = [f32(body_at[0]+off[0]), f32(body_at[1]+off[1]), f32(body_at[2]+off[2])]; }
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

/// `walkWithCharmer(monster, distance)` live.
pub fn walk_with_charmer_live(game: &mut Q1EntityServices, token: u64, distance: f64) -> bool {
    if charmer_live(game, token).is_none() { return false; }
    let goal = game.entity(token).and_then(|e| e.fields.get("goalentity")).and_then(|v| v.parse::<u64>().ok()).filter(|t| game.contains(*t));
    let goal = goal.or_else(|| game.path_goal(&game.entity(token).map(|e| e.monster_path.clone()).unwrap_or_default()));
    if let Some(g) = goal { emit_charm(game, "move-to-goal", &format!("{distance}"), Some(token)); }
    if num_c(game, token, "huntingcharmer") != 0.0 {
        let next = game.entity(token).map(|e| e.next_think).unwrap_or(game.time);
        let _ = next; // frame cadence is host-driven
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
    if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(pick); }
    emit_charm(game, "found", &format!("{pick}"), Some(token));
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
        let hostile_active = hostile > game.time;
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
                if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(s); }
                emit_charm(game, "found", &format!("{s}"), Some(token));
                return true;
            }
            _ => return false,
        }
    }
    if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(cand); }
    emit_charm(game, "found", &format!("{cand}"), Some(token));
    true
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

