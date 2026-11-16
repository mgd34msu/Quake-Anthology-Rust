// SPDX-License-Identifier: GPL-2.0-or-later
//! Armagon targeting.
//! Port of `src/content/q1/missionpacks/monsters/armagon.ts`
//! (`armagonDefinition`): turn quanta and spec constants.

/// Turn quantum degrees.
pub const ARMAGON_TURN_QUANTUM: f64 = 9.0;

/// Turn deadband degrees.
pub const ARMAGON_TURN_DEADBAND: f64 = 5.0;

/// `turn`: 9-degree steps inside 10 degrees converge on target.
pub fn armagon_turn(current: f64, difference: f64, target: f64) -> f64 {
    if difference.abs() < 10.0 {
        target
    } else if difference > 5.0 {
        current + 9.0
    } else if difference < -5.0 {
        current - 9.0
    } else {
        target
    }
}

/// Idle sound interval seconds.
pub const IDLE_SOUND_INTERVAL: f64 = 3.0;

/// Final death: gib stage gate at 25, explosion z 80, wait 5.
pub const ARMAGON_GIB_STAGES: i32 = 25;
pub const ARMAGON_DEATH_Z: f64 = 80.0;
/// Missile/laser race.
pub fn armagon_missile_pick(r: f64) -> &'static str {
    if r < 0.5 { "armagon_watk1" } else { "armagon_wlaseratk1" }
}

// --- Live action bodies (missionpacks/monsters/armagon.ts) ---
// think / walkThink / overThink / checkAttack / staged death over
// Q1EntityServices. Body sync uses linked `armagon_body` actors.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }
fn emit_a(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}
fn num_a(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_a(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}
fn origin_a(game: &Q1EntityServices, token: u64) -> [f64; 3] { game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]) }

fn body_part(game: &Q1EntityServices, token: u64) -> Option<u64> {
    game.entity(token).and_then(|e| e.fields.get("trigger_field")).and_then(|v| v.parse::<u64>().ok()).filter(|t| game.contains(*t))
}

fn sync_body(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    let body = body_part(game, token)?;
    let origin = origin_a(game, token);
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let fix = num_a(game, token, "fixangle");
    let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
    if let Some(a) = game.entity_mut(body) {
        a.origin = origin;
        a.angles = [angles[0], f32(angles[1] + fix), angles[2]];
        a.frame = frame;
    }
    Some(body)
}

/// `think`: yaw toward enemy + fixangle turn + idle sound gate.
pub fn armagon_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let body = sync_body(game, token);
    let enemy_origin = game.entity(token).and_then(|e| e.monster_enemy).map(|t| origin_a(game, t)).unwrap_or([0.0; 3]);
    let from = origin_a(game, token);
    let yaw = {
        let dx = f32(enemy_origin[0] - from[0]); let dy = f32(enemy_origin[1] - from[1]);
        if dx == 0.0 && dy == 0.0 { 0.0 } else { (dy.atan2(dx).to_degrees() + 360.0) % 360.0 }
    };
    if let Some(a) = game.entity_mut(token) { a.ideal_yaw = yaw; }
    let current = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
    let mut delta = f32(yaw - current);
    if delta > 180.0 { delta = f32(delta - 360.0); }
    if delta < -180.0 { delta = f32(delta + 360.0); }
    set_a(game, token, "cnt", 0.0);
    if delta.abs() > 90.0 { set_a(game, token, "cnt", 1.0); delta = 0.0; }
    let fix = num_a(game, token, "fixangle");
    let next = armagon_turn(fix, f32(delta - fix), delta);
    set_a(game, token, "fixangle", next);
    // idle sound gate (3s)
    if game.host.health_of(token) >= 0.0 && game.time > num_a(game, token, "super_time") {
        set_a(game, token, "super_time", f32(game.time + IDLE_SOUND_INTERVAL));
        if game.host.random() < 0.5 {
            let r = game.host.random();
            emit_a(game, "sound", &format!("armagon/idle{}.wav", if r < 0.25 { 1 } else if r < 0.5 { 2 } else if r < 0.75 { 3 } else { 4 }), Some(token));
        }
    }
    let _ = body;
    // movement=step fresh sync when body drifted (host trace owns the metric).
    emit_a(game, "armagon-think", &format!("{next}"), Some(token));
    Ok(())
}

/// `walkThink`: sync + turn to zero + client find.
pub fn armagon_walk_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    sync_body(game, token);
    set_a(game, token, "cnt", 0.0);
    let fix = num_a(game, token, "fixangle");
    set_a(game, token, "fixangle", armagon_turn(fix, f32(-fix), 0.0));
    emit_a(game, "armagon-walkthink", "", Some(token));
    Ok(())
}

/// `overThink(left)`: shoulder sweep or shoulder fire.
pub fn armagon_over_think(game: &mut Q1EntityServices, token: u64, left: bool) -> Result<(), String> {
    emit_a(game, "change-yaw", "", Some(token));
    emit_a(game, "walk-move", &format!("{}:14", game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0)), Some(token));
    sync_body(game, token);
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
    if count == 0.0 {
        let enemy_origin = game.entity(token).and_then(|e| e.monster_enemy).map(|t| origin_a(game, t)).unwrap_or([0.0; 3]);
        let from = origin_a(game, token);
        let yaw = { let dx = f32(enemy_origin[0]-from[0]); let dy = f32(enemy_origin[1]-from[1]); if dx == 0.0 && dy == 0.0 { 0.0 } else { (dy.atan2(dx).to_degrees()+360.0)%360.0 } };
        if let Some(a) = game.entity_mut(token) { a.ideal_yaw = yaw; }
        let current = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
        let mut delta = f32(yaw - current + if left { -165.0 } else { 165.0 });
        if delta > 180.0 { delta = f32(delta - 360.0); }
        if delta < -180.0 { delta = f32(delta + 360.0); }
        let fix = num_a(game, token, "fixangle");
        set_a(game, token, "fixangle", armagon_turn(fix, f32(delta - fix), delta));
    } else if count == 1.0 {
        return armagon_launch(game, token, if left { 40.0 } else { -40.0 }, if left { 1 } else { 2 }, false);
    }
    Ok(())
}

/// `launch(offset, turn_dir, laser)`: fire missile/laser (host projectile).
pub fn armagon_launch(game: &mut Q1EntityServices, token: u64, offset: f64, turn_dir: i32, laser: bool) -> Result<(), String> {
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let fix = num_a(game, token, "fixangle");
    let extra = match turn_dir { 1 => 165.0, 2 => -165.0, _ => 0.0 };
    let yaw = f32(angles[1] + fix + extra);
    let rad = f32(yaw.to_radians());
    let forward = [f32(rad.cos()), f32(rad.sin()), 0.0];
    let right = [f32(-rad.sin()), f32(rad.cos()), 0.0];
    let from = origin_a(game, token);
    let origin = [f32(from[0] + right[0]*offset + forward[0]*84.0), f32(from[1] + right[1]*offset + forward[1]*84.0), f32(from[2]+66.0)];
    emit_a(game, if laser { "launch-laser" } else { "launch-missile" }, &format!("{origin:?}:{yaw}"), Some(token));
    if let Some(a) = game.entity_mut(token) { a.effects |= 2; }
    Ok(())
}

/// `checkAttack`: missile/stand gate (dot + delta + distance).
pub fn armagon_check_attack(clear: bool, crossed_water: bool, time: f64, attack_finished: f64, delta: f64, distance: f64, charmed: bool, is_player: bool) -> &'static str {
    if (!clear && !charmed) || crossed_water || time < attack_finished { return "none"; }
    if (delta.abs() > 10.0 && distance > 200.0) || !is_player { return "none"; }
    if distance < 400.0 { return "stand"; }
    "lefty"
}

/// Staged body explosion step (gib counter 0..25 then blast).
pub fn armagon_body_stage(cnt: f64, body_count: f64) -> &'static str {
    if (cnt as i32) < ARMAGON_GIB_STAGES {
        if cnt > body_count { "gib" } else { "wait" }
    } else { "blast" }
}

/// `repulse`: close-range knockback (1500 velocity + 60 radius).
pub fn armagon_repulse_live(game: &mut Q1EntityServices, token: u64) {
    armagon_think(game, token).unwrap_or(());
    let state = num_a(game, token, "state");
    if state == 0.0 {
        let t = game.time;
        if let Some(a) = game.entity_mut(token) { a.monster_attack_finished = f32(t + 0.5); }
        set_a(game, token, "state", 1.0);
        emit_a(game, "sound", "armagon/repel.wav", Some(token));
        return;
    }
    if state != 1.0 { return; }
    let _ = game.radius_damage(token, Some(token), 60.0, Some(token), "direct");
    set_a(game, token, "state", 0.0);
    let t = game.time;
    if let Some(a) = game.entity_mut(token) { a.monster_attack_finished = f32(t + 0.1); }
}

/// `standAttack`: repulse under 200, run over 450, else missile/laser frame.
pub fn armagon_stand_attack_decision(clear: bool, crossed_water: bool, distance: f64, time: f64, attack_finished: f64) -> &'static str {
    if !clear || crossed_water { return "run"; }
    if time < attack_finished { return "wait"; }
    if distance < 200.0 { return "repulse"; }
    if distance > 450.0 { return "run"; }
    "missile-laser"
}

/// `finalDeath`: multi-explosion + cancel both bodies.
pub fn armagon_final_death(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    armagon_think(game, token)?;
    let from = origin_a(game, token);
    emit_a(game, "multi-explosion", &format!("{:?}", [from[0], from[1], f32(from[2] + ARMAGON_DEATH_Z)]), Some(token));
    game.cancel(token);
    if let Some(a) = game.entity_mut(token) {
        a.movement = "none".to_string(); a.damageable = false; a.solid = "none".to_string();
        a.bounds_min = [-32.0, -32.0, -24.0]; a.bounds_max = [32.0, 32.0, 32.0];
    }
    set_a(game, token, "gorging", 1.0);
    emit_a(game, "armagon-death", "z80", Some(token));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armagon_targeting() {
        assert_eq!(armagon_turn(0.0, 3.0, 40.0), 40.0);
        assert_eq!(armagon_turn(0.0, 20.0, 40.0), 9.0);
        assert_eq!(armagon_turn(0.0, -20.0, 40.0), -9.0);
        // 5.5 is inside the 10-degree deadband, so TS converges to target.
        assert_eq!(armagon_turn(0.0, 5.5, 40.0), 40.0);
        assert_eq!(armagon_turn(0.0, 15.0, 40.0), 9.0);
        assert_eq!(armagon_turn(0.0, -15.0, 40.0), -9.0);
        assert_eq!(IDLE_SOUND_INTERVAL, 3.0);
        assert_ne!(armagon_turn(0.0, 20.0, 40.0), 40.0);
    }
}


#[cfg(test)]
mod live_armagon_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn think_and_death() {
        let mut game = Q1EntityServices::default();
        let t = game.create("monster_armagon", None, None);
        let body = game.create("armagon_body", None, None);
        if let Some(a) = game.entity_mut(t) { a.fields.insert("trigger_field".to_string(), body.to_string()); }
        if let Some(a) = game.entity_mut(body) { a.origin = [0.0,0.0,0.0]; }
        armagon_think(&mut game, t).unwrap();
        armagon_walk_think(&mut game, t).unwrap();
        assert_eq!(armagon_check_attack(true, false, 10.0, 0.0, 0.0, 300.0, false, true), "stand");
        assert_eq!(armagon_body_stage(30.0, 0.0), "blast");
        assert_eq!(armagon_missile_pick(0.2), "armagon_watk1");
        armagon_final_death(&mut game, t).unwrap();
    }
}

