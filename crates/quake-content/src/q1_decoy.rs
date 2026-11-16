// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 decoy monster.
//! Port of `src/content/q1/missionpacks/monsters/decoy.ts`
//! (`decoyDefinition`): spec constants and walk cycler.

/// `decoyDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecoySpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub health: i32,
    pub melee: bool,
    pub movement: &'static str,
    pub missile: &'static str,
}

pub const DECOY_SPEC: DecoySpec = DecoySpec {
    species: "decoy",
    classnames: &["monster_decoy"],
    model: "player",
    health: 3_000_000,
    melee: false,
    movement: "walk",
    missile: "decoy_stand1",
};

/// Decoy view offset.
pub const DECOY_VIEW_OFFSET: [f64; 3] = [0.0, 0.0, 22.0];

/// Walk cycler: frames 12 + walk, wrapping at 5.
pub fn decoy_walk_frame(walkframe: i64) -> i64 {
    let walk = if walkframe >= 5 { 0 } else { walkframe };
    12 + walk
}

// --- Live action bodies (missionpacks/monsters/decoy.ts hipdecoy) ---
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32d(x: f64) -> f64 {
    (x as f32) as f64
}
fn emit_d(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]),
    });
}
fn num_d(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

/// `BaseMonster::changeYaw`: step body yaw toward `ideal_yaw` by `yaw_speed`.
pub fn decoy_change_yaw(game: &mut Q1EntityServices, token: u64) {
    let (current, ideal, speed) = game
        .entity(token)
        .map(|e| (e.angles[1], e.ideal_yaw, e.yaw_speed))
        .unwrap_or((0.0, 0.0, 20.0));
    let mut delta = ideal - current;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    let step = if delta > speed {
        speed
    } else if delta < -speed {
        -speed
    } else {
        delta
    };
    let mut next = current + step;
    while next < 0.0 {
        next += 360.0;
    }
    while next >= 360.0 {
        next -= 360.0;
    }
    if let Some(a) = game.entity_mut(token) {
        a.angles[1] = f32d(next);
    }
    emit_d(game, "change-yaw", "", Some(token));
}

/// `hipdecoy:decoy_stand1`: yaw cycle, walk frame, pause to walk.
pub fn decoy_stand_live(game: &mut Q1EntityServices, token: u64) {
    decoy_change_yaw(game, token);
    let walk = num_d(game, token, "walkframe") as i64;
    let frame = decoy_walk_frame(walk);
    let stored = if walk >= 5 { 1 } else { walk + 1 };
    if let Some(a) = game.entity_mut(token) {
        a.frame = frame as i32;
        a.fields.insert("walkframe".to_string(), format!("{}", f32d(stored as f64)));
    }
    let pause = game.entity(token).map(|e| e.monster_pause_until).unwrap_or(0.0);
    if game.time > pause {
        if let Some(a) = game.entity_mut(token) {
            a.fields.insert("pack.frame".to_string(), "decoy_walk1".to_string());
        }
        emit_d(game, "frame", "decoy_walk1", Some(token));
    }
}

/// `hipdecoy:decoy_walk1`: move toward goal, weapon reset, footsteps.
pub fn decoy_walk_live(game: &mut Q1EntityServices, token: u64) {
    let goal_field = game
        .entity(token)
        .and_then(|e| e.fields.get("goalentity"))
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|g| game.is_live(*g));
    let path_a = game.entity(token).map(|e| e.monster_path.clone()).unwrap_or_default();
    let path_b = game.entity(token).map(|e| e.text("pack.path")).unwrap_or_default();
    let goal = goal_field
        .or_else(|| if path_a.is_empty() { None } else { game.path_goal(&path_a) })
        .or_else(|| if path_b.is_empty() { None } else { game.path_goal(&path_b) });
    if let Some(g) = goal {
        game.host.emit(&Q1HostEvent {
            kind: "move-to-goal".to_string(),
            detail: "12".to_string(),
            token: Some(token),
            at: game.entity(g).map(|e| e.origin).unwrap_or([0.0; 3]),
        });
    }
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("weaponframe".to_string(), format!("{}", f32d(0.0)));
    }
    let raw = num_d(game, token, "walkframe") as i64;
    let walk = if raw == 6 { 0 } else { raw };
    if walk == 2 || walk == 5 {
        let step = crate::q1_grunt::decoy_footstep(game.host.random());
        emit_d(game, "sound", &format!("misc/foot{step}.wav:voice:0.5:1"), Some(token));
    }
    if let Some(a) = game.entity_mut(token) {
        a.frame += walk as i32;
        a.fields.insert("walkframe".to_string(), format!("{}", f32d((walk + 1) as f64)));
    }
}

/// `decoy.ts` pain/die wrappers: hold the stand pose.
pub fn decoy_pain_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), "decoy_stand1".to_string());
    }
    emit_d(game, "frame", "decoy_stand1", Some(token));
}

/// `decoy.ts` die wrapper: hold the stand pose.
pub fn decoy_die_live(game: &mut Q1EntityServices, token: u64) {
    decoy_pain_live(game, token);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoy_definition() {
        assert_eq!(DECOY_SPEC.species, "decoy");
        assert_eq!(DECOY_SPEC.health, 3_000_000);
        assert_eq!(decoy_walk_frame(0), 12);
        assert_eq!(decoy_walk_frame(3), 15);
        assert_eq!(decoy_walk_frame(5), 12);
        assert_eq!(DECOY_VIEW_OFFSET[2], 22.0);
    }
}
