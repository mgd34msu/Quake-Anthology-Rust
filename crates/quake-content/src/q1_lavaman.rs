// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 lavaman monster.
//! Port of `src/content/q1/missionpacks/monsters/lavaman.ts`
//! (`lavamanDefinition`): spec constants.

/// `lavamanDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LavamanSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub health: i32,
    pub melee: bool,
    pub movement: &'static str,
}

pub const LAVAMAN_SPEC: LavamanSpec = LavamanSpec {
    species: "lava-man",
    classnames: &["monster_lava_man"],
    model: "lavaman",
    health: 1500,
    melee: true,
    movement: "walk",
};

/// Lavaman bounds.
pub const LAVAMAN_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);
/// Lavaman touch damage.
pub const LAVAMAN_ROCK_DAMAGE: f64 = 40.0;
pub const LAVAMAN_SHAMBLER_DAMAGE: f64 = 20.0;

/// Fireball time scale: clamp(distance/380, 1, 1.75).
pub fn lavaman_fire_scale(distance: f64) -> f64 {
    (distance / 380.0).clamp(1.0, 1.75)
}

/// Fire offsets (forward, right, up) by side (`mg3_lavaman.qc`: `(40, ±65, 90)`).
pub fn lavaman_offset(side: i32) -> (f64, f64, f64) {
    if side == 1 {
        (40.0, 65.0, 90.0)
    } else {
        (40.0, -65.0, 90.0)
    }
}

/// Attack cooldown: 1 + r.
pub fn lavaman_cooldown(r: f64) -> f64 {
    1.0 + r
}

// --- Live action bodies (missionpacks/monsters/lavaman.ts) ---
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 {
    (x as f32) as f64
}
fn emit_l(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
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

/// `checkAttack`: bone trace + cooldown gate.
pub fn lavaman_check_attack(
    clear: bool,
    crossed_water: bool,
    time: f64,
    attack_finished: f64,
) -> bool {
    clear && !crossed_water && time >= attack_finished
}

/// `fire(side)`: ballistic origin + time-scaled velocity.
pub fn lavaman_fire_origin(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    side: i32,
) -> [f64; 3] {
    let (fo, ro, uo) = lavaman_offset(side);
    [
        f32(origin[0] + forward[0] * fo + right[0] * ro),
        f32(origin[1] + forward[1] * fo + right[1] * ro),
        f32(origin[2] + forward[2] * fo + right[2] * ro + uo),
    ]
}

/// `fire` velocity: 600*t toward target + 200*t up.
pub fn lavaman_fire_velocity(dir: [f64; 3], distance: f64) -> [f64; 3] {
    let t = lavaman_fire_scale(distance);
    [
        f32(dir[0] * 600.0 * t),
        f32(dir[1] * 600.0 * t),
        f32(dir[2] * 600.0 * t + 200.0 * t),
    ]
}

/// `hunt`: next-player rotation when enemy dead/absent.
pub fn lavaman_hunt_next(players: &[u64], current: Option<u64>) -> Option<u64> {
    let idx = current
        .and_then(|c| players.iter().position(|p| *p == c))
        .map(|i| i as i32 + 1)
        .unwrap_or(0);
    players.get(idx as usize).copied()
}

/// Touch damage: shambler 20 else 40, radius 40.
pub fn lavaman_touch_damage(classname: &str) -> (f64, f64) {
    let direct = if classname == "monster_shambler" {
        LAVAMAN_SHAMBLER_DAMAGE
    } else {
        LAVAMAN_ROCK_DAMAGE
    };
    (direct, 40.0)
}

/// Awake health.
pub fn lavaman_awake_health(skill: i32) -> f64 {
    1250.0 + 250.0 * skill as f64
}

/// Pain gate: 5% roll + 2s window.
pub fn lavaman_pain_gate(pain_finished: f64, time: f64, roll: f64) -> bool {
    !matches!(
        pain_finished.partial_cmp(&time),
        Some(std::cmp::Ordering::Greater)
    ) && roll < 0.05
}

/// Live pain body: guaranteed first-hit shock (`count == 0`), 2s cooldown, then 5% roll.
pub fn lavaman_pain(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let t = game.time;
    let (count, pain_finished) = game
        .entity(token)
        .map(|e| (e.count, e.monster_pain_finished))
        .unwrap_or((0.0, 0.0));
    if count == 0.0 {
        if let Some(a) = game.entity_mut(token) {
            a.count += 1.0;
            a.monster_pain_finished = f32(t + 2.0);
        }
        emit_l(game, "frame", "lavaman_shocka1", Some(token));
        return Ok(());
    }
    if pain_finished > t {
        return Ok(());
    }
    if game.host.random() >= 0.05 {
        return Ok(());
    }
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = f32(t + 2.0);
    }
    emit_l(game, "frame", "lavaman_shocka1", Some(token));
    Ok(())
}

/// Live check-attack body: emit fire frame + cooldown.
pub fn lavaman_check_attack_live(game: &mut Q1EntityServices, token: u64, clear: bool) -> bool {
    if !clear {
        return false;
    }
    let finished = game
        .entity(token)
        .map(|e| e.monster_attack_finished)
        .unwrap_or(0.0);
    if game.time < finished {
        return false;
    }
    emit_l(game, "frame", "lavaman_fire1", Some(token));
    let t = game.time;
    let roll = game.host.random();
    if let Some(a) = game.entity_mut(token) {
        a.monster_attack_finished = f32(t + lavaman_cooldown(roll));
    }
    true
}

/// `locomotion`: stand/walk/run with the hunt + check-attack front door.
pub fn lavaman_locomotion_live(game: &mut Q1EntityServices, token: u64, mode: &str, distance: f64) {
    let has_enemy = game
        .entity(token)
        .map(|e| e.monster_enemy.is_some())
        .unwrap_or(false);
    if has_enemy {
        let _ = lavaman_check_attack_live(game, token, true);
    }
    match mode {
        "walk" if has_enemy => {
            emit_l(game, "move-to-goal", &format!("{distance}"), Some(token));
        }
        _ => {
            emit_l(game, "ai", &format!("{mode}:{distance}"), Some(token));
        }
    }
}

/// `awake`: triggered emergence (solid/fly/bounds/health/use) + rise frame.
pub fn lavaman_awake_live(game: &mut Q1EntityServices, token: u64, skill: i32) {
    if let Some(a) = game.entity_mut(token) {
        a.solid = "slidebox".to_string();
        a.movement = "fly".to_string();
        a.damageable = true;
        a.aimed_damage = true;
        a.max_health = lavaman_awake_health(skill);
        a.model = "progs/lavaman.mdl".to_string();
        a.bounds_min = LAVAMAN_BOUNDS.0;
        a.bounds_max = LAVAMAN_BOUNDS.1;
        a.use_ = Some("lavaman_force_death".to_string());
        a.fields
            .insert("view_ofs".to_string(), "0 0 48".to_string());
    }
    emit_l(game, "effect", "lava-splash", Some(token));
    emit_l(game, "frame", "lavaman_rise1", Some(token));
}

/// Ball touch: 40 direct (20 on shamblers) + 40 radius + TE_EXPLOSION.
pub fn lavaman_touch_live(game: &mut Q1EntityServices, token: u64, other: u64) {
    let owner = game.entity(token).and_then(|e| e.owner);
    if Some(other) == owner {
        return;
    }
    let direct = if game.classname(other) == "monster_shambler" {
        LAVAMAN_SHAMBLER_DAMAGE
    } else {
        LAVAMAN_ROCK_DAMAGE
    };
    let _ = game.damage(other, token, owner, direct, "direct");
    let _ = game.radius_damage(token, owner, 40.0, Some(other), "direct");
    emit_l(game, "effect", "explosion", Some(token));
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::{Arc, Mutex};

    struct LavaHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for LavaHost {
        fn random(&self) -> f64 {
            0.9
        }
        fn emit(&self, event: &Q1HostEvent) {
            self.0.lock().unwrap().push(event.clone());
        }
        fn damage(&self, _: u64, _: u64, _: Option<u64>, _: f64, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn lavaman_mg3_offsets_first_hit_pain_fly_and_explosion() {
        assert_eq!(lavaman_offset(1), (40.0, 65.0, 90.0));
        assert_eq!(lavaman_offset(2), (40.0, -65.0, 90.0));
        let host = Arc::new(LavaHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        let boss = game.create("monster_lava_man", None, None);
        lavaman_awake_live(&mut game, boss, 2);
        assert_eq!(game.entity(boss).map(|e| e.movement.as_str()), Some("fly"));
        assert_eq!(
            game.entity(boss).and_then(|e| e.use_.as_deref()),
            Some("lavaman_force_death")
        );
        assert_eq!(game.entity(boss).map(|e| e.max_health), Some(1750.0));
        // First hit always triggers lavaman_shocka1 even with random=0.9.
        host.0.lock().unwrap().clear();
        lavaman_pain(&mut game, boss).unwrap();
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "frame" && e.detail == "lavaman_shocka1"));
        // Second hit within 2s cooldown is gated.
        host.0.lock().unwrap().clear();
        lavaman_pain(&mut game, boss).unwrap();
        assert!(host.0.lock().unwrap().is_empty());
        // Fireball touch emits TE_EXPLOSION ("explosion"), not "lava-splash".
        let ball = game.create("lavaman_ball", None, None);
        let victim = game.create("player", None, None);
        lavaman_touch_live(&mut game, ball, victim);
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "effect" && e.detail == "explosion"));
    }
}
