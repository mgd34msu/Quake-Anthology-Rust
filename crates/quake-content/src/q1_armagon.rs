// SPDX-License-Identifier: GPL-2.0-or-later
//! Armagon (Hipnotic boss): split-body targeting, weapon sequences
//! and staged death. Port of
//! `src/content/q1/missionpacks/monsters/armagon.ts`
//! (`armagonDefinition`). Spawn/spec live in
//! `q1_missionpack_species_live`, frames in `q1_missionpack_frames`
//! (`hiparma` table).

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
    if r < 0.5 {
        "armagon_watk1"
    } else {
        "armagon_wlaseratk1"
    }
}

// --- Live action bodies (missionpacks/monsters/armagon.ts) ---
// think / walkThink / overThink / launch / repulse / clearShot /
// standAttack / checkAttack / locomotion / staged body death and
// the `armagonDefinition` hooks over Q1EntityServices. Body sync
// uses linked `armagon_body` actors (`trigger_field`).

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 {
    (x as f32) as f64
}
fn emit_a(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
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
fn num_a(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}
fn set_a(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert(key.to_string(), format!("{}", f32(v)));
    }
}
fn origin_a(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3])
}

fn body_part(game: &Q1EntityServices, token: u64) -> Option<u64> {
    game.entity(token)
        .and_then(|e| e.fields.get("trigger_field"))
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|t| game.contains(*t))
}

fn sync_body_walking(game: &mut Q1EntityServices, token: u64, walking: bool) -> Option<u64> {
    let body = body_part(game, token)?;
    let origin = origin_a(game, token);
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let fix = num_a(game, token, "fixangle");
    let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
    let rerelease = game.edition_rerelease;
    if let Some(a) = game.entity_mut(body) {
        a.origin = origin;
        if walking && rerelease {
            a.movement = "step".to_string();
        }
        a.angles = [angles[0], f32(angles[1] + fix), angles[2]];
        a.frame = frame;
    }
    Some(body)
}
fn sync_body(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    sync_body_walking(game, token, false)
}

fn sound_a(game: &Q1EntityServices, token: u64, path: &str) {
    emit_a(game, "sound", path, Some(token));
}
fn servo_a(game: &Q1EntityServices, token: u64) {
    sound_a(game, token, "armagon/servo.wav");
}
fn foot_a(game: &Q1EntityServices, token: u64) {
    sound_a(game, token, "armagon/footfall.wav");
}

/// `eye` (helpers.ts): origin + view_ofs, else 22/10/25 by kind.
pub fn armagon_eye(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    let origin = origin_a(game, token);
    let Some(a) = game.entity(token) else {
        return origin;
    };
    if a.fields.contains_key("view_ofs") {
        return crate::q1_types::vadd(origin, a.vector("view_ofs"));
    }
    let z = if game.host.is_player(token) {
        22.0
    } else if a.movement_flags & 2 != 0 {
        10.0
    } else {
        25.0
    };
    [origin[0], origin[1], f32(origin[2] + z)]
}
fn enemy_eye_a(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    match game.entity(token).and_then(|e| e.monster_enemy) {
        Some(enemy) if game.contains(enemy) => armagon_eye(game, enemy),
        _ => [0.0; 3],
    }
}
fn enemy_origin_a(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .and_then(|e| e.monster_enemy)
        .map(|t| origin_a(game, t))
        .unwrap_or([0.0; 3])
}

/// `visible`: eye-to-eye trace (water contents stay a host remainder).
pub fn armagon_visible(game: &Q1EntityServices, token: u64, target: u64) -> bool {
    game.trace(
        armagon_eye(game, token),
        armagon_eye(game, target),
        Some(token),
        false,
    )
    .fraction
        == 1.0
}

fn play_a(game: &mut Q1EntityServices, token: u64, frame: &str) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
    emit_a(game, "frame", frame, Some(token));
    game.schedule(token, 0.1, "hipnotic:monster_frame");
}
fn delay_a(game: &mut Q1EntityServices, token: u64, seconds: f64) {
    game.schedule(token, seconds, "hipnotic:monster_frame");
}

fn attack_finished_a(game: &mut Q1EntityServices, token: u64, seconds: f64) {
    let (t, skill, rerelease) = (game.time, game.skill, game.edition_rerelease);
    if let Some(a) = game.entity_mut(token) {
        a.monster_refired = false;
        if rerelease || skill != 3 {
            a.monster_attack_finished = f32(t + seconds);
        }
    }
}

fn idle_sound_a(game: &mut Q1EntityServices, token: u64) {
    if game.host.health_of(token) < 0.0 || game.time <= num_a(game, token, "super_time") {
        return;
    }
    let t = game.time;
    set_a(game, token, "super_time", t + IDLE_SOUND_INTERVAL);
    if game.host.random() < 0.5 {
        let r = game.host.random();
        sound_a(
            game,
            token,
            &format!(
                "armagon/idle{}.wav",
                if r < 0.25 {
                    1
                } else if r < 0.5 {
                    2
                } else if r < 0.75 {
                    3
                } else {
                    4
                }
            ),
        );
    }
}

fn check_client_a(game: &Q1EntityServices, token: u64) -> Option<u64> {
    let from = origin_a(game, token);
    let mut best: Option<(f64, u64)> = None;
    for a in &game.entities {
        if !game.host.is_player(a.token) {
            continue;
        }
        let d = crate::q1_types::length(crate::q1_types::vsub(a.origin, from));
        if best.map(|(bd, _)| d < bd).unwrap_or(true) {
            best = Some((d, a.token));
        }
    }
    best.map(|(_, t)| t)
}

/// `think`: yaw toward enemy + fixangle turn + idle sound gate.
pub fn armagon_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let body = sync_body(game, token);
    let yaw = crate::q1_types::yaw_for(crate::q1_types::vsub(
        enemy_origin_a(game, token),
        origin_a(game, token),
    ));
    if let Some(a) = game.entity_mut(token) {
        a.ideal_yaw = yaw;
    }
    let current = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
    set_a(game, token, "cnt", 0.0);
    let mut delta = f32(yaw - current);
    if delta > 180.0 {
        delta = f32(delta - 360.0);
    }
    if delta < -180.0 {
        delta = f32(delta + 360.0);
    }
    if delta.abs() > 90.0 {
        delta = 0.0;
        set_a(game, token, "cnt", 1.0);
    }
    let fix = num_a(game, token, "fixangle");
    let next = armagon_turn(fix, f32(delta - fix), delta);
    set_a(game, token, "fixangle", next);
    emit_a(game, "armagon-think", &format!("{next}"), Some(token));
    if game.host.health_of(token) < 0.0 {
        return Ok(());
    }
    idle_sound_a(game, token);
    if game.edition_rerelease {
        if let Some(body) = body {
            let old = game
                .entity(body)
                .map(|e| e.vector("oldorigin"))
                .unwrap_or([0.0; 3]);
            if crate::q1_types::length(crate::q1_types::vsub(old, origin_a(game, body))) > 50.0 {
                if let Some(a) = game.entity_mut(body) {
                    a.movement = "step".to_string();
                }
            }
        }
    }
    Ok(())
}

/// `walkThink`: walking sync + turn to zero + idle + client find.
pub fn armagon_walk_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    sync_body_walking(game, token, true);
    emit_a(game, "change-yaw", "", Some(token));
    set_a(game, token, "cnt", 0.0);
    let fix = num_a(game, token, "fixangle");
    set_a(game, token, "fixangle", armagon_turn(fix, f32(-fix), 0.0));
    emit_a(game, "armagon-walkthink", "", Some(token));
    if game.host.health_of(token) < 0.0 {
        return Ok(());
    }
    idle_sound_a(game, token);
    if let Some(client) = check_client_a(game, token) {
        if armagon_visible(game, token, client) {
            armagon_found(game, token, client);
        }
    }
    Ok(())
}

/// `overThink(left)`: shoulder sweep or shoulder fire.
pub fn armagon_over_think(
    game: &mut Q1EntityServices,
    token: u64,
    left: bool,
) -> Result<(), String> {
    emit_a(game, "change-yaw", "", Some(token));
    emit_a(
        game,
        "walk-move",
        &format!(
            "{}:14",
            game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0)
        ),
        Some(token),
    );
    sync_body(game, token);
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
    let mut delta = 0.0;
    if count == 0.0 {
        let yaw = crate::q1_types::yaw_for(crate::q1_types::vsub(
            enemy_origin_a(game, token),
            origin_a(game, token),
        ));
        if let Some(a) = game.entity_mut(token) {
            a.ideal_yaw = yaw;
        }
        let current = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
        delta = f32(yaw - current + if left { -165.0 } else { 165.0 });
        if delta > 180.0 {
            delta = f32(delta - 360.0);
        }
        if delta < -180.0 {
            delta = f32(delta + 360.0);
        }
    } else if count == 1.0 {
        return armagon_launch(
            game,
            token,
            if left { 40.0 } else { -40.0 },
            if left { 1 } else { 2 },
            false,
        );
    }
    let fix = num_a(game, token, "fixangle");
    set_a(
        game,
        token,
        "fixangle",
        armagon_turn(fix, f32(delta - fix), delta),
    );
    Ok(())
}

/// `launch(offset, turn_dir, laser)`: shoulder missile/laser at the led eye.
pub fn armagon_launch(
    game: &mut Q1EntityServices,
    token: u64,
    offset: f64,
    turn_dir: i32,
    laser: bool,
) -> Result<(), String> {
    use crate::q1_types::{dot, length, normalize, vadd, vectors, vscale, vsub};
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let fix = num_a(game, token, "fixangle");
    let extra = match turn_dir {
        1 => 165.0,
        2 => -165.0,
        _ => 0.0,
    };
    let basis = vectors([angles[0], f32(angles[1] + fix + extra), angles[2]]);
    let origin = vadd(
        vadd(
            vadd(origin_a(game, token), [0.0, 0.0, 66.0]),
            vscale(basis.right, offset),
        ),
        vscale(basis.forward, 84.0),
    );
    let mut target = enemy_eye_a(game, token);
    if game.skill != 0 {
        let velocity = game
            .entity(token)
            .and_then(|e| e.monster_enemy)
            .and_then(|t| game.entity(t))
            .map(|e| e.velocity)
            .unwrap_or([0.0; 3]);
        target = vadd(
            target,
            vscale(velocity, f32(length(vsub(target, origin)) / 1000.0)),
        );
    }
    let mut direction = normalize(vsub(target, origin));
    if dot(direction, basis.forward) < num_a(game, token, "worldtype") {
        direction = basis.forward;
    }
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    if laser {
        crate::q1_hipnotic_live::launch_hipnotic_laser_default(
            game, token, origin, direction, false,
        );
    } else {
        sound_a(game, token, "weapons/sgun1.wav");
        let punch = game
            .entity(token)
            .map(|e| e.vector("punchangle"))
            .unwrap_or([0.0; 3]);
        if let Some(a) = game.entity_mut(token) {
            a.fields.insert(
                "punchangle".to_string(),
                format!("-2 {} {}", punch[1], punch[2]),
            );
        }
        let shot = crate::q1_base_live::create_missile(
            game,
            Some(token),
            "missile",
            "missile",
            origin,
            vscale(direction, 1000.0),
            5.0,
        );
        if let Some(a) = game.entity_mut(shot) {
            a.projectile = Some("rocket".to_string());
            a.touch = Some("projectile_touch".to_string());
        }
    }
    Ok(())
}

/// `checkAttack`: missile/stand gate (dot + delta + distance).
pub fn armagon_check_attack(
    clear: bool,
    crossed_water: bool,
    time: f64,
    attack_finished: f64,
    delta: f64,
    distance: f64,
    charmed: bool,
    is_player: bool,
) -> &'static str {
    if (!clear && !charmed) || crossed_water || time < attack_finished {
        return "none";
    }
    if (delta.abs() > 10.0 && distance > 200.0) || !is_player {
        return "none";
    }
    if distance < 400.0 {
        return "stand";
    }
    "lefty"
}

/// Staged body explosion step (gib counter 0..25 then blast).
pub fn armagon_body_stage(cnt: f64, body_count: f64) -> &'static str {
    if (cnt as i32) < ARMAGON_GIB_STAGES {
        if cnt > body_count {
            "gib"
        } else {
            "wait"
        }
    } else {
        "blast"
    }
}

/// `repulse`: close-range knockback (1500 velocity + 60 radius).
pub fn armagon_repulse_live(game: &mut Q1EntityServices, token: u64) {
    use crate::q1_types::{normalize, vadd, vscale, vsub};
    armagon_think(game, token).unwrap_or(());
    let state = num_a(game, token, "state");
    if state == 0.0 {
        attack_finished_a(game, token, 0.5);
        sound_a(game, token, "armagon/repel.wav");
        set_a(game, token, "state", 1.0);
        return;
    }
    if state != 1.0 {
        return;
    }
    let origin = origin_a(game, token);
    let base = vsub(origin, [0.0, 0.0, 24.0]);
    for actor in crate::q1_missionpack_helpers::radius_actors_live(game, origin, 300.0) {
        if !game.host.is_player(actor) {
            continue;
        }
        if game
            .entity(actor)
            .map(|e| e.movement_flags & 128 != 0)
            .unwrap_or(false)
        {
            continue;
        }
        if !armagon_visible(game, token, actor) || game.host.health_of(actor) <= 0.0 {
            continue;
        }
        let direction = normalize(vsub(origin_a(game, actor), base));
        if let Some(a) = game.entity_mut(actor) {
            a.velocity = vadd(a.velocity, vscale(direction, 1500.0));
        }
    }
    let _ = game.radius_damage(token, Some(token), 60.0, Some(token), "direct");
    set_a(game, token, "state", 0.0);
    attack_finished_a(game, token, 0.1);
}

/// `standAttack`: repulse under 200, run over 450, else missile/laser frame.
pub fn armagon_stand_attack_decision(
    clear: bool,
    crossed_water: bool,
    distance: f64,
    time: f64,
    attack_finished: f64,
) -> &'static str {
    if !clear || crossed_water {
        return "run";
    }
    if time < attack_finished {
        return "wait";
    }
    if distance < 200.0 {
        return "repulse";
    }
    if distance > 450.0 {
        return "run";
    }
    "missile-laser"
}

/// `finalDeath`: multi-explosion + cancel both bodies.
pub fn armagon_final_death(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    armagon_think(game, token)?;
    let from = origin_a(game, token);
    crate::q1_missionpack_registers::multi_explosion(
        game,
        token,
        [from[0], from[1], f32(from[2] + ARMAGON_DEATH_Z)],
        20.0,
        10.0,
        3.0,
        0.1,
        0.5,
    );
    game.cancel(token);
    let t = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.movement = "none".to_string();
        a.damageable = false;
        a.solid = "none".to_string();
        a.bounds_min = [-32.0, -32.0, -24.0];
        a.bounds_max = [32.0, 32.0, 32.0];
        a.movement_flags = 0;
        a.wait = f32(t + 5.0);
    }
    set_a(game, token, "gorging", 1.0);
    emit_a(game, "armagon-death", "z80", Some(token));
    if let Some(body) = body_part(game, token) {
        game.cancel(body);
        if let Some(a) = game.entity_mut(body) {
            a.damageable = false;
            a.solid = "none".to_string();
        }
        set_a(game, body, "gorging", 1.0);
        game.schedule(body, 0.1, "hipnotic:armagon_body_explode1");
    }
    Ok(())
}

// --- Locomotion, targeting and definition hooks (armagon.ts) ---

/// `walk` (`movetogoal(14)`): path goal or world, host move remainder.
pub fn armagon_walk_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let path = game
        .entity(token)
        .map(|e| e.monster_path.clone())
        .unwrap_or_default();
    let goal = game.find(&path).first().copied().or(game.world_token);
    if goal.is_some() {
        emit_a(game, "move-to-goal", "14", Some(token));
    }
    Ok(())
}

/// `run`: RUN_STRAIGHT world word + ai run + think.
pub fn armagon_run_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let Some(world) = game.world_token else {
        return Err("Armagon requires a world entity".to_string());
    };
    emit_a(game, "change-yaw", "", Some(token));
    if let Some(a) = game.entity_mut(world) {
        a.fields.insert("RUN_STRAIGHT".to_string(), "1".to_string());
    }
    emit_a(game, "ai", "run:14", Some(token));
    armagon_think(game, token)
}

/// `walkingAttack`: yaw + walk-move 14 + think.
pub fn armagon_walking_attack(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit_a(game, "change-yaw", "", Some(token));
    emit_a(
        game,
        "walk-move",
        &format!(
            "{}:14",
            game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0)
        ),
        Some(token),
    );
    armagon_think(game, token)
}

/// `clearShot` result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmagonClearShot {
    pub clear: bool,
    pub crossed_water: bool,
    pub distance: f64,
}

/// `clearShot`: eye-to-enemy-eye trace (water contents host remainder).
pub fn armagon_clear_shot(game: &Q1EntityServices, token: u64) -> ArmagonClearShot {
    let start = armagon_eye(game, token);
    let end = enemy_eye_a(game, token);
    let enemy = game
        .entity(token)
        .and_then(|e| e.monster_enemy)
        .or(game.world_token);
    let trace = game.trace(start, end, Some(token), true);
    ArmagonClearShot {
        clear: enemy.is_some() && trace.actor == enemy,
        crossed_water: false,
        distance: crate::q1_types::length(crate::q1_types::vsub(end, start)),
    }
}

/// `standAttack` live: run / repulse / planted missile-laser choice.
pub fn armagon_stand_attack_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let shot = armagon_clear_shot(game, token);
    if !shot.clear || shot.crossed_water {
        play_a(game, token, "armagon_run1");
        return Ok(());
    }
    if game.time
        < game
            .entity(token)
            .map(|e| e.monster_attack_finished)
            .unwrap_or(0.0)
    {
        return Ok(());
    }
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    if shot.distance < 200.0 && enemy.is_some_and(|e| game.host.is_player(e)) {
        armagon_repulse_live(game, token);
        return Ok(());
    }
    set_a(game, token, "state", 0.0);
    if shot.distance > 450.0 {
        play_a(game, token, "armagon_run1");
        return Ok(());
    }
    play_a(
        game,
        token,
        if game.host.random() < 0.5 {
            "armagon_satk1"
        } else {
            "armagon_slaser1"
        },
    );
    if num_a(game, token, "cnt") == 1.0 {
        play_a(game, token, "armagon_run1");
    }
    Ok(())
}

/// `checkAttack` live: stop inside 400, else flag the walking attack.
pub fn armagon_check_attack_live(game: &mut Q1EntityServices, token: u64) -> bool {
    set_a(game, token, "lefty", 0.0);
    let shot = armagon_clear_shot(game, token);
    let finished = game
        .entity(token)
        .map(|e| e.monster_attack_finished)
        .unwrap_or(0.0);
    if (!shot.clear && num_a(game, token, "charmed") == 0.0)
        || shot.crossed_water
        || game.time < finished
    {
        return false;
    }
    let (ideal, yaw) = game
        .entity(token)
        .map(|e| (e.ideal_yaw, e.angles[1]))
        .unwrap_or((0.0, 0.0));
    let delta = f32(ideal - f32(yaw + num_a(game, token, "fixangle")));
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    if (delta.abs() > 10.0 && shot.distance > 200.0)
        || enemy.is_none_or(|e| !game.host.is_player(e))
    {
        return false;
    }
    if shot.distance < 400.0 {
        play_a(game, token, "armagon_stop1");
        return true;
    }
    set_a(game, token, "lefty", 1.0);
    false
}

/// `armagon_body_explode1`: staged gibs while `cnt` climbs to 25.
pub fn armagon_body_explode(game: &mut Q1EntityServices, body: u64) -> Result<(), String> {
    game.schedule(body, 0.1, "hipnotic:armagon_body_explode1");
    let count = num_a(game, body, "cnt");
    if count == 0.0 {
        if let Some(a) = game.entity_mut(body) {
            a.count = 0.0;
        }
    }
    if count < 25.0 {
        if count > game.entity(body).map(|e| e.count).unwrap_or(0.0) {
            let at = origin_a(game, body);
            for model in ["gib1", "gib2", "gib3"] {
                crate::q1_base_live::throw_gib(game, at, model, -100.0);
            }
            if let Some(a) = game.entity_mut(body) {
                a.count = count + 1.0;
            }
        }
        set_a(game, body, "cnt", count + 1.0);
    } else {
        set_a(game, body, "cnt", 0.0);
        game.schedule(body, 0.1, "hipnotic:armagon_body_explode2");
    }
    Ok(())
}

/// `armagon_body_explode2`: final gib burst into the explosion sprite.
pub fn armagon_body_explosion(game: &mut Q1EntityServices, body: u64) -> Result<(), String> {
    sound_a(game, body, "misc/longexpl.wav");
    let at = origin_a(game, body);
    for _ in 0..3 {
        for model in ["gib1", "gib2", "gib3"] {
            crate::q1_base_live::throw_gib(game, at, model, -200.0);
        }
    }
    if let Some(a) = game.entity_mut(body) {
        a.movement = "none".to_string();
        a.model = "progs/s_explod.spr".to_string();
        a.solid = "none".to_string();
        a.frame = 0;
    }
    game.schedule(body, 0.1, "base:explosion_frame");
    Ok(())
}

/// Definition `callbacks`: the two staged body-explosion actions.
pub fn register_armagon_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    use crate::q1_callbacks::Q1CallbackHandlers;
    if !game.named.contains("hipnotic:armagon_body_explode1") {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(std::sync::Arc::new(armagon_body_explode));
        game.named.register("hipnotic:armagon_body_explode1", h)?;
    }
    if !game.named.contains("hipnotic:armagon_body_explode2") {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(std::sync::Arc::new(armagon_body_explosion));
        game.named.register("hipnotic:armagon_body_explode2", h)?;
    }
    Ok(())
}

/// `found`: hipnotic found-default plus the sight sound.
pub fn armagon_found(game: &mut Q1EntityServices, token: u64, target: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.monster_enemy = Some(target);
    }
    if game.host.is_player(target) {
        emit_a(game, "sight", &format!("{target}"), Some(token));
        set_a(game, token, "sight_time", game.time);
    }
    set_a(game, token, "show_hostile", game.time + 1.0);
    let yaw = crate::q1_types::yaw_for(crate::q1_types::vsub(
        origin_a(game, target),
        origin_a(game, token),
    ));
    if let Some(a) = game.entity_mut(token) {
        a.monster_mode = "run".to_string();
        a.ideal_yaw = yaw;
        a.fields
            .insert("goalentity".to_string(), target.to_string());
        a.fields
            .insert("pack.frame".to_string(), "armagon_run1".to_string());
    }
    delay_a(game, token, 0.1);
    attack_finished_a(game, token, 1.0);
    sound_a(game, token, "armagon/sight.wav");
}

/// `pain`: 25-damage gate, 2s window, pain sound only.
pub fn armagon_pain(
    game: &mut Q1EntityServices,
    token: u64,
    _attacker: Option<u64>,
    damage: f64,
) -> Result<(), String> {
    let finished = game
        .entity(token)
        .map(|e| e.monster_pain_finished)
        .unwrap_or(0.0);
    if game.host.health_of(token) <= 0.0 || damage < 25.0 || finished > game.time {
        return Ok(());
    }
    let t = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = f32(t + 2.0);
    }
    sound_a(game, token, "armagon/pain.wav");
    Ok(())
}

/// `melee`: plant and use the stand attack.
pub fn armagon_melee(game: &mut Q1EntityServices, token: u64) {
    play_a(game, token, "armagon_stop1");
}

/// `die`: enter the death sequence.
pub fn armagon_die(game: &mut Q1EntityServices, token: u64) {
    play_a(game, token, "armagon_die1");
}

/// `armagon_missile_attack`: walking missile or laser sequence.
pub fn armagon_missile_attack(game: &mut Q1EntityServices, token: u64) {
    let frame = armagon_missile_pick(game.host.random());
    play_a(game, token, frame);
}

fn set_count_a(game: &mut Q1EntityServices, token: u64, count: f64) {
    if let Some(a) = game.entity_mut(token) {
        a.count = count;
    }
}

fn armagon_run12(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    armagon_run_live(game, token)?;
    let finished = game
        .entity(token)
        .map(|e| e.monster_attack_finished)
        .unwrap_or(0.0);
    if num_a(game, token, "cnt") == 1.0 && game.time > finished {
        let (ideal, yaw) = game
            .entity(token)
            .map(|e| (e.ideal_yaw, e.angles[1]))
            .unwrap_or((0.0, 0.0));
        let mut delta = f32(ideal - yaw);
        if delta > 180.0 {
            delta = f32(delta - 360.0);
        }
        if delta < -180.0 {
            delta = f32(delta + 360.0);
        }
        play_a(
            game,
            token,
            if delta > 0.0 {
                "armagon_overleft1"
            } else {
                "armagon_overright1"
            },
        );
    } else if num_a(game, token, "lefty") != 0.0 {
        set_a(game, token, "lefty", 0.0);
        armagon_missile_attack(game, token);
    }
    Ok(())
}

/// `armagonDefinition` frame actions (`actions` map).
pub fn armagon_frame_action(
    game: &mut Q1EntityServices,
    token: u64,
    name: &str,
) -> Result<(), String> {
    match name {
        "armagon_think" => armagon_think(game, token),
        "armagon_walkthink" => armagon_walk_think(game, token),
        "armagon_overleft_think" => armagon_over_think(game, token, true),
        "armagon_overright_think" => armagon_over_think(game, token, false),
        "armagon_stand_attack" => armagon_stand_attack_live(game, token),
        "armagon_missile_attack" => {
            armagon_missile_attack(game, token);
            Ok(())
        }
        "movetogoal(14)" => armagon_walk_live(game, token),
        "hiparma:armagon_stand1" => {
            emit_a(game, "ai", "stand:0", Some(token));
            armagon_think(game, token)?;
            delay_a(game, token, 0.2);
            Ok(())
        }
        "hiparma:armagon_stand2" => {
            armagon_think(game, token)?;
            delay_a(game, token, 0.2);
            Ok(())
        }
        "hiparma:armagon_walk3" => {
            servo_a(game, token);
            armagon_walk_live(game, token)?;
            armagon_walk_think(game, token)
        }
        "hiparma:armagon_walk5" => {
            foot_a(game, token);
            armagon_walk_live(game, token)?;
            armagon_walk_think(game, token)
        }
        "hiparma:armagon_run1" => armagon_run_live(game, token),
        "hiparma:armagon_run3" => {
            servo_a(game, token);
            armagon_run_live(game, token)
        }
        "hiparma:armagon_run5" => {
            foot_a(game, token);
            armagon_run_live(game, token)
        }
        "hiparma:armagon_run12" => armagon_run12(game, token),
        "hiparma:armagon_watk1" => armagon_walking_attack(game, token),
        "hiparma:armagon_watk2" => {
            servo_a(game, token);
            armagon_walking_attack(game, token)
        }
        "hiparma:armagon_watk4" => {
            foot_a(game, token);
            armagon_walking_attack(game, token)
        }
        "hiparma:armagon_watk6" => {
            armagon_walking_attack(game, token)?;
            armagon_launch(game, token, 40.0, 0, false)
        }
        "hiparma:armagon_watk11" => {
            armagon_walking_attack(game, token)?;
            armagon_launch(game, token, -40.0, 0, false)
        }
        "hiparma:armagon_watk13" => {
            armagon_walking_attack(game, token)?;
            attack_finished_a(game, token, 1.0);
            Ok(())
        }
        "hiparma:armagon_wlaseratk6" => {
            armagon_walking_attack(game, token)?;
            armagon_launch(game, token, 40.0, 0, true)
        }
        "hiparma:armagon_wlaseratk11" => {
            armagon_walking_attack(game, token)?;
            armagon_launch(game, token, -40.0, 0, true)
        }
        "SUB_AttackFinished(1)" => {
            attack_finished_a(game, token, 1.0);
            Ok(())
        }
        "SUB_AttackFinished(0.3)" => {
            attack_finished_a(game, token, 0.3);
            Ok(())
        }
        "hiparma:armagon_stop2" | "hiparma:armagon_satk6" => {
            foot_a(game, token);
            armagon_think(game, token)
        }
        "hiparma:armagon_satk9" => {
            armagon_think(game, token)?;
            armagon_launch(game, token, 40.0, 0, false)?;
            armagon_launch(game, token, -40.0, 0, false)
        }
        "armagon_launch_laser(40)" => armagon_launch(game, token, 40.0, 0, true),
        "armagon_launch_laser(-40)" => armagon_launch(game, token, -40.0, 0, true),
        "hiparma:armagon_die4" => {
            armagon_think(game, token)?;
            let from = origin_a(game, token);
            crate::q1_missionpack_registers::multi_explosion(
                game,
                token,
                crate::q1_types::vadd(from, [0.0, 0.0, 48.0]),
                48.0,
                10.0,
                6.0,
                0.3,
                0.3,
            );
            sound_a(game, token, "armagon/death.wav");
            delay_a(game, token, 0.2);
            Ok(())
        }
        "hiparma:armagon_die8" => {
            armagon_think(game, token)?;
            delay_a(game, token, 2.0);
            Ok(())
        }
        "hiparma:armagon_die14" => armagon_final_death(game, token),
        "hiparma:armagon_overleft1" => {
            set_count_a(game, token, 0.0);
            armagon_over_think(game, token, true)
        }
        "hiparma:armagon_overleft3" => {
            servo_a(game, token);
            armagon_over_think(game, token, true)
        }
        "hiparma:armagon_overleft5" => {
            foot_a(game, token);
            armagon_over_think(game, token, true)
        }
        "hiparma:armagon_overleft11" => {
            set_count_a(game, token, 1.0);
            armagon_over_think(game, token, true)
        }
        "hiparma:armagon_overleft12" => {
            set_count_a(game, token, 2.0);
            armagon_over_think(game, token, true)
        }
        "hiparma:armagon_overright1" => {
            set_count_a(game, token, 0.0);
            armagon_over_think(game, token, false)
        }
        "hiparma:armagon_overright3" => {
            servo_a(game, token);
            armagon_over_think(game, token, false)
        }
        "hiparma:armagon_overright5" => {
            foot_a(game, token);
            set_count_a(game, token, 1.0);
            armagon_over_think(game, token, false)
        }
        "hiparma:armagon_overright6" => {
            set_count_a(game, token, 2.0);
            armagon_over_think(game, token, false)
        }
        "hiparma:armagon_overright10" => {
            foot_a(game, token);
            armagon_over_think(game, token, false)
        }
        _ => Ok(()),
    }
}
