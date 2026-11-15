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
    }
}

