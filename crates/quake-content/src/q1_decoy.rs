// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 decoy monster.
//! Port of `src/content/q1/missionpacks/monsters/decoy.ts`
//! (`decoyDefinition`): spec constants, walk cycler, and the live
//! `setup`/`spawn`/`becomeDecoy` bodies.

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

/// Decoy hull bounds (`helpers.ts` `hullBounds`, `setup`/`spec.bounds`).
pub const DECOY_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);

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
        at: token
            .and_then(|t| game.entity(t))
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]),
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
        a.fields
            .insert("walkframe".to_string(), format!("{}", f32d(stored as f64)));
    }
    let pause = game
        .entity(token)
        .map(|e| e.monster_pause_until)
        .unwrap_or(0.0);
    if game.time > pause {
        if let Some(a) = game.entity_mut(token) {
            a.fields
                .insert("pack.frame".to_string(), "decoy_walk1".to_string());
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
    let path_a = game
        .entity(token)
        .map(|e| e.monster_path.clone())
        .unwrap_or_default();
    let path_b = game
        .entity(token)
        .map(|e| e.text("pack.path"))
        .unwrap_or_default();
    let goal = goal_field
        .or_else(|| {
            if path_a.is_empty() {
                None
            } else {
                game.path_goal(&path_a)
            }
        })
        .or_else(|| {
            if path_b.is_empty() {
                None
            } else {
                game.path_goal(&path_b)
            }
        });
    if let Some(g) = goal {
        game.host.emit(&Q1HostEvent {
            kind: "move-to-goal".to_string(),
            detail: "12".to_string(),
            token: Some(token),
            at: game.entity(g).map(|e| e.origin).unwrap_or([0.0; 3]),
        });
    }
    if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("weaponframe".to_string(), format!("{}", f32d(0.0)));
    }
    let raw = num_d(game, token, "walkframe") as i64;
    let walk = if raw == 6 { 0 } else { raw };
    if walk == 2 || walk == 5 {
        let step = crate::q1_grunt::decoy_footstep(game.host.random());
        emit_d(
            game,
            "sound",
            &format!("misc/foot{step}.wav:voice:0.5:1"),
            Some(token),
        );
    }
    if let Some(a) = game.entity_mut(token) {
        a.frame += walk as i32;
        a.fields.insert(
            "walkframe".to_string(),
            format!("{}", f32d((walk + 1) as f64)),
        );
    }
}

/// `decoy.ts` pain/die wrappers: hold the stand pose.
pub fn decoy_pain_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("pack.frame".to_string(), "decoy_stand1".to_string());
    }
    emit_d(game, "frame", "decoy_stand1", Some(token));
}

/// `decoy.ts` die wrapper: hold the stand pose.
pub fn decoy_die_live(game: &mut Q1EntityServices, token: u64) {
    decoy_pain_live(game, token);
}

/// `play` for the spawn/become legs: frame word plus the 0.1s
/// `hipnotic:monster_frame` think TS `BaseMonster::play` schedules.
fn play_d(game: &mut Q1EntityServices, token: u64, frame: &str) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
    emit_d(game, "frame", frame, Some(token));
    game.schedule(token, 0.1, "hipnotic:monster_frame");
}

/// `decoy.ts` `setup`: player model/hull/view offset, pinned health,
/// first player's colormap.
pub fn decoy_setup_live(game: &mut Q1EntityServices, token: u64) {
    let colormap = game
        .entities
        .iter()
        .map(|e| e.token)
        .find(|t| game.host.is_player(*t))
        .and_then(|t| game.entity(t))
        .map(|p| p.number("colormap"))
        .unwrap_or(0.0);
    if let Some(a) = game.entity_mut(token) {
        a.model = "progs/player.mdl".to_string();
        a.bounds_min = DECOY_BOUNDS.0;
        a.bounds_max = DECOY_BOUNDS.1;
        a.fields
            .insert("view_ofs".to_string(), "0 0 22".to_string());
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.max_health = DECOY_SPEC.health as f64;
        a.fields
            .insert("colormap".to_string(), format!("{}", f32d(colormap)));
    }
    game.set_health(token, DECOY_SPEC.health as f64);
}

/// `decoy.ts` `spawn`: `setup`, framework body, view-offset re-pin.
/// The trailing `totalMonsters--` has no counter on `Q1EntityServices`
/// (host seam remainder, as in `q1_missionpack_species_live`).
pub fn decoy_spawn_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    decoy_setup_live(game, token);
    let spec = crate::q1_missionpack_species_live::species_by_classname("monster_decoy")
        .ok_or_else(|| "Unknown mission pack monster monster_decoy".to_string())?;
    crate::q1_missionpack_species_live::spawn_default(game, token, spec)?;
    if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("view_ofs".to_string(), "0 0 22".to_string());
    }
    Ok(())
}

/// `decoy.ts` `becomeDecoy`: create a decoy at `origin` routed to
/// `target`. The `runtime.monsters` registry and the world
/// `references` `ActorId` map have no in-crate home; the world leg
/// records the token in the world actor's `hipdecoy` field.
pub fn become_decoy_live(
    game: &mut Q1EntityServices,
    target: &str,
    origin: [f64; 3],
) -> Result<u64, String> {
    let token = game.create("monster_decoy", None, None);
    if let Some(world) = game.world_token {
        if let Some(a) = game.entity_mut(world) {
            a.fields.insert("hipdecoy".to_string(), token.to_string());
        }
    }
    decoy_setup_live(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.origin = origin;
        a.target = target.to_string();
        a.monster_path = target.to_string();
        a.fields.insert("pack.path".to_string(), target.to_string());
        a.damageable = true;
        a.aimed_damage = true;
        a.ideal_yaw = a.angles[1];
        if a.yaw_speed == 0.0 {
            a.yaw_speed = 20.0;
        }
        a.use_ = Some("hipnotic:monster_use".to_string());
        a.movement_flags |= 32;
    }
    let destination = game.find(target).into_iter().next();
    if !target.is_empty() {
        match destination {
            Some(dest) => {
                if let Some(a) = game.entity_mut(token) {
                    a.fields.insert("goalentity".to_string(), dest.to_string());
                    a.fields.insert("movetarget".to_string(), dest.to_string());
                }
            }
            None => {
                if let Some(a) = game.entity_mut(token) {
                    a.fields.remove("goalentity");
                    a.fields.remove("movetarget");
                }
            }
        }
        let dest_origin = destination
            .and_then(|d| game.entity(d))
            .map(|e| e.origin)
            .or_else(|| {
                game.world_token
                    .and_then(|w| game.entity(w))
                    .map(|e| e.origin)
            })
            .unwrap_or([0.0; 3]);
        let yaw = crate::q1_types::yaw_for(crate::q1_types::vsub(dest_origin, origin));
        if let Some(a) = game.entity_mut(token) {
            a.ideal_yaw = yaw;
        }
        if destination.map(|d| game.classname(d)).as_deref() == Some("path_corner") {
            play_d(game, token, "decoy_walk1");
        } else if let Some(a) = game.entity_mut(token) {
            a.monster_pause_until = 99999999.0;
        }
        play_d(game, token, "decoy_stand1");
    } else {
        if let Some(a) = game.entity_mut(token) {
            a.monster_pause_until = 99999999.0;
        }
        play_d(game, token, "decoy_stand1");
    }
    let next_think = game.entity(token).map(|e| e.next_think).unwrap_or(0.0);
    game.schedule(
        token,
        next_think - game.time + game.host.random() * 0.5,
        "hipnotic:monster_frame",
    );
    Ok(token)
}
