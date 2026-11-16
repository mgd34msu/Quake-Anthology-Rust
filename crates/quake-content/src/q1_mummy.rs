// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 mummy monster.
//! Port of `src/content/q1/missionpacks/monsters/mummy.ts`
//! (`mummyDefinition`): spec constants and grenade physics.

/// `mummyDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MummySpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub health: i32,
    pub gib_health: i32,
    pub gibs: &'static [&'static str],
    pub melee: bool,
    pub movement: &'static str,
}

pub const MUMMY_SPEC: MummySpec = MummySpec {
    species: "mummy",
    classnames: &["monster_mummy"],
    model: "mummy",
    health: 500,
    gib_health: 0,
    gibs: &["gib1", "gib2", "gib3"],
    melee: false,
    movement: "walk",
};

/// Grenade throw speed.
pub const GRENADE_SPEED: f64 = 600.0;

/// Grenade upward kick.
pub const GRENADE_UP: f64 = 200.0;

/// Grenade fuse seconds.
pub const GRENADE_FUSE: f64 = 2.5;

/// Missile pick by roll.
pub fn mummy_attack_pick(r: f64) -> &'static str {
    if r < 0.3 { "mummy_atta1" } else if r < 0.6 { "mummy_attb1" } else { "mummy_attc1" }
}

/// Spawn health by ambush flag.
pub fn mummy_spawn_health(ambush: bool) -> i32 {
    if ambush { 1000 } else { 500 }
}

// --- Live action bodies (missionpacks/monsters/mummy.ts) ---
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }
fn emit_m(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}
fn num_m(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_m(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}

/// `fire(offset)`: grenade origin from basis + bounce velocity.
pub fn mummy_fire_origin(origin: [f64; 3], forward: [f64; 3], right: [f64; 3], up: [f64; 3], offset: (f64, f64, f64)) -> [f64; 3] {
    [f32(origin[0] + forward[0]*offset.0 + right[0]*offset.1 + up[0]*(offset.2 - 24.0)),
     f32(origin[1] + forward[1]*offset.0 + right[1]*offset.1 + up[1]*(offset.2 - 24.0)),
     f32(origin[2] + forward[2]*offset.0 + right[2]*offset.1 + up[2]*(offset.2 - 24.0))]
}

/// Grenade velocity: 600 toward target + 200 up.
pub fn mummy_fire_velocity(dir: [f64; 3]) -> [f64; 3] {
    [f32(dir[0] * GRENADE_SPEED), f32(dir[1] * GRENADE_SPEED), f32(dir[2] * GRENADE_SPEED + GRENADE_UP)]
}

/// Grenade touch damage: 15 + 15*r.
pub fn mummy_grenade_damage(r: f64) -> f64 { f32(15.0 + 15.0 * r) }

/// `mummy_missile` live pick.
pub fn mummy_missile_frame(sleeping: bool, r: f64) -> &'static str {
    if sleeping { "mummy_wake" } else { mummy_attack_pick(r) }
}

/// Pain gate: 24% roll + 2.5s window.
pub fn mummy_pain_gate(pain_finished: f64, time: f64, r: f64) -> Option<&'static str> {
    if pain_finished > time || r > 0.24 { return None; }
    Some(if r < 0.06 { "mummy_paina1" } else if r < 0.12 { "mummy_painb1" } else if r < 0.18 { "mummy_painc1" } else { "mummy_paind1" })
}

/// Live pain body (sleeping wakes first).
pub fn mummy_pain_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if num_m(game, token, "mummy:asleep") != 0.0 {
        set_m(game, token, "mummy:asleep", 0.0);
        emit_m(game, "frame", "mummy_paine12", Some(token));
        return Ok(());
    }
    let r = game.host.random();
    if let Some(frame) = mummy_pain_gate(num_m(game, token, "pain"), game.time, r) {
        let t = game.time;
        if let Some(a) = game.entity_mut(token) { a.monster_pain_finished = f32(t + 2.5); }
        emit_m(game, "frame", frame, Some(token));
    }
    Ok(())
}

/// Live die: fixed -35 gib burst.
pub fn mummy_die_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit_m(game, "sound", "zombie/z_gib.wav", Some(token));
    emit_m(game, "gib", "h_zombie:-35", Some(token));
    Ok(())
}

/// Wake helper.
pub fn mummy_wake_live(game: &mut Q1EntityServices, token: u64) {
    set_m(game, token, "mummy:asleep", 0.0);
    emit_m(game, "frame", "mummy_paine12", Some(token));
}

/// `fire(offset)`: spawn the bounce grenade projectile entity.
pub fn mummy_fire_spawn(game: &mut Q1EntityServices, token: u64, offset: [f64; 3]) -> u64 {
    let grenade = game.create("mummy_grenade", None, None);
    if let Some(a) = game.entity_mut(grenade) {
        a.owner = Some(token);
        a.movement = "bounce".to_string();
        a.solid = "bbox".to_string();
        a.model = "progs/zom_gib.mdl".to_string();
        a.origin = offset;
    }
    game.schedule(grenade, GRENADE_FUSE, "SUB_Remove");
    emit_m(game, "sound", "zombie/z_shot1.wav", Some(token));
    grenade
}

/// Grenade touch: damage the victim or settle and arm the remove touch.
pub fn mummy_grenade_touch(game: &mut Q1EntityServices, token: u64, other: u64) {
    let owner = game.entity(token).and_then(|e| e.owner);
    if Some(other) == owner { return; }
    let can = game.entity(other).map(|e| e.damageable).unwrap_or(false);
    if can {
        let r = game.host.random();
        let _ = game.damage(other, token, owner, mummy_grenade_damage(r), "direct");
        emit_m(game, "sound", "zombie/z_hit.wav", Some(token));
        let _ = game.remove(token);
    } else {
        emit_m(game, "sound", "zombie/z_miss.wav", Some(token));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mummy_definition() {
        assert_eq!(MUMMY_SPEC.species, "mummy");
        assert_eq!(MUMMY_SPEC.health, 500);
        assert!(!MUMMY_SPEC.melee);
        assert_eq!(GRENADE_SPEED, 600.0);
        assert_eq!(GRENADE_UP, 200.0);
        assert_eq!(GRENADE_FUSE, 2.5);
        assert_eq!(mummy_attack_pick(0.7), "mummy_attc1");
        assert_eq!(mummy_spawn_health(true), 1000);
    }
}


#[cfg(test)]
mod live_mummy_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn mummy_actions() {
        let org = mummy_fire_origin([0.0,0.0,0.0], [1.0,0.0,0.0], [0.0,1.0,0.0], [0.0,0.0,1.0], (-10.0,-22.0,30.0));
        assert!(org[0] < 0.0);
        let vel = mummy_fire_velocity([1.0,0.0,0.0]);
        assert_eq!(vel[2], GRENADE_UP);
        assert_eq!(mummy_grenade_damage(0.0), 15.0);
        assert_eq!(mummy_missile_frame(true, 0.5), "mummy_wake");
        assert!(mummy_pain_gate(0.0, 10.0, 0.1).is_some());
        let mut game = Q1EntityServices::default();
        let t = game.create("monster_mummy", None, None);
        mummy_wake_live(&mut game, t);
        let _ = mummy_pain_live(&mut game, t);
        let _ = mummy_die_live(&mut game, t);
    }
}

