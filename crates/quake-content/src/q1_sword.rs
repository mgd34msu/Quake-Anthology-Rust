// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 sword monster.
//! Port of `src/content/q1/missionpacks/monsters/sword.ts`
//! (`swordDefinition`) and the frames in
//! `./tables/invis_sw.ts`: spec constants and frame names.

/// `swordDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwordSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub health: i32,
    pub melee: bool,
    pub movement: &'static str,
}

pub const SWORD_SPEC: SwordSpec = SwordSpec {
    species: "sword",
    classnames: &["monster_sword"],
    health: 150,
    melee: true,
    movement: "walk",
};

pub const SWORD_FRAME_COUNT: usize = 40;
pub const SWORD_RUN_FRAMES: usize = 8;
pub const SWORD_ATK_FRAMES: usize = 10;

/// Spawn delay default.
pub const SWORD_SPAWN_DELAY: f64 = 10.0;

/// Death frame pick by roll.
pub fn sword_die_pick(r: f64) -> &'static str {
    if r < 0.5 { "sword_die1" } else { "sword_dieb1" }
}

#[inline]
pub fn sword_frame_name(frame: usize) -> Option<&'static str> {
    match frame {
        0 => Some("sword_stand1"),
        1 => Some("sword_run1"),
        2..=8 => Some("sword_run"), // placeholders never returned as full names
        _ => None,
    }
}

// --- Live action bodies (missionpacks/monsters/sword.ts) ---
// Real invis_sw frame names + pause/run/attack/die over Q1EntityServices.
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }
fn emit_s(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}
fn num_s(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_s(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}

/// Real frame names from `tables/invis_sw.ts`.
pub const SWORD_STAND: &str = "sword_stand1";
pub const SWORD_RUN: &str = "sword_run1";
pub const SWORD_ATK: &str = "sword_atk1";
pub const SWORD_DIE_A: &str = "sword_die1";
pub const SWORD_DIE_B: &str = "sword_dieb1";
pub const SWORD_PAUSE: &str = "sword_pause";

/// `sword_pause`: wake on first paint, re-arm spawn delay.
pub fn sword_pause_live(game: &mut Q1EntityServices, token: u64) {
    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
    if let Some(a) = game.entity_mut(token) { a.delay = 0.0; }
    set_s(game, token, "sword:awakened", 1.0);
    emit_s(game, "frame", SWORD_RUN, Some(token));
    emit_s(game, "schedule", &format!("{delay}"), Some(token));
}

/// `sword_run1`: invisible run + ai step.
pub fn sword_run_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) { a.effects = 8; }
    emit_s(game, "ai-run", "14", Some(token));
}

/// `sword_atk1`: swing sound + charge step.
pub fn sword_attack_live(game: &mut Q1EntityServices, token: u64) {
    emit_s(game, "sound", "knight/sword1.wav", Some(token));
    emit_s(game, "ai-charge", "14", Some(token));
}

/// `found`: default found + pause when unawakened.
pub fn sword_found_live(game: &mut Q1EntityServices, token: u64, target: u64) {
    if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(target); }
    if num_s(game, token, "sword:awakened") == 0.0 { emit_s(game, "frame", SWORD_PAUSE, Some(token)); }
}

/// `pain`: once-only wake to run.
pub fn sword_pain_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if num_s(game, token, "sword:pain-disabled") != 0.0 { return Ok(()); }
    set_s(game, token, "sword:pain-disabled", 1.0);
    set_s(game, token, "sword:awakened", 1.0);
    if let Some(a) = game.entity_mut(token) { a.delay = 0.0; }
    emit_s(game, "frame", SWORD_RUN, Some(token));
    emit_s(game, "schedule", "0.1", Some(token));
    Ok(())
}

/// `die`: clear invisibility + pick death frame.
pub fn sword_die_live(game: &mut Q1EntityServices, token: u64, roll: f64) {
    if let Some(a) = game.entity_mut(token) { a.effects = 0; }
    emit_s(game, "frame", sword_die_pick(roll), Some(token));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sword_definition() {
        assert_eq!(SWORD_SPEC.species, "sword");
        assert_eq!(SWORD_SPEC.health, 150);
        assert!(SWORD_SPEC.melee);
        assert_eq!(SWORD_FRAME_COUNT, 40);
        assert_eq!(sword_frame_name(1), Some("sword_run1"));
        assert_eq!(sword_die_pick(0.7), "sword_dieb1");
        assert_eq!(SWORD_SPAWN_DELAY, 10.0);
    }
}


#[cfg(test)]
mod live_sword_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn sword_actions() {
        assert_eq!(SWORD_STAND, "sword_stand1");
        assert_eq!(SWORD_RUN, "sword_run1");
        assert_eq!(SWORD_ATK, "sword_atk1");
        let mut game = Q1EntityServices::default();
        let t = game.create("monster_sword", None, None);
        sword_pause_live(&mut game, t);
        sword_run_live(&mut game, t);
        sword_attack_live(&mut game, t);
        sword_found_live(&mut game, t, 1);
        let _ = sword_pain_live(&mut game, t);
        sword_die_live(&mut game, t, 0.2);
        assert_eq!(sword_die_pick(0.2), "sword_die1");
    }
}

