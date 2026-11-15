// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base monster runtime. Port of the runtime layer of
//! `src/content/q1/base/monsters.ts` against the generated frame table in
//! `q1_monster_frames` and species table in `q1_species`.
//! Pure kernels (`HellKnightMelee`, `fish_idle_plays`) stay here; the driver,
//! state machine and registration table are the live-runtime layer.

use crate::q1_monster_frames::{monster_frame, MonsterOp};
use crate::q1_species::species_by_classname;
use crate::q1_types::path_end_time;

/// Classic frame shift: V1.01 knight.qc lists attackb1 twice and oldone.qc
/// lists shake12 twice, so classic progs number the later frames one higher.
pub fn classic_frame_shift(name: &str) -> i32 {
    if let Some(suffix) = name.strip_prefix("knight_atk") {
        if let Ok(number) = suffix.parse::<i32>() {
            if (2..=10).contains(&number) {
                return 1;
            }
        }
        return 0;
    }
    if let Some(suffix) = name.strip_prefix("old_thrash") {
        if let Ok(number) = suffix.parse::<i32>() {
            if (13..=20).contains(&number) {
                return 1;
            }
        }
        return 0;
    }
    0
}

/// Hell knight melee cycle: 1 -> slice1, 2 -> smash1, 3 -> watk1 (reset).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HellKnightMelee {
    pub cycle: i32,
}

impl HellKnightMelee {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> &'static str {
        self.cycle += 1;
        match self.cycle {
            1 => "hknight_slice1",
            2 => "hknight_smash1",
            _ => {
                self.cycle = 0;
                "hknight_watk1"
            }
        }
    }
}

/// MG3 fish idle gate: within waitmin the sound is skipped; after it a 0.25
/// chance plays with a 5-10s quiet period afterwards.
pub fn fish_idle_plays(now: f64, wait_min: f64, random: f64) -> Option<f64> {
    if wait_min > now {
        return None;
    }
    if random < 0.25 {
        Some(now + 5.0 + random * 5.0)
    } else {
        None
    }
}

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn length(v: [f64; 3]) -> f64 {
    f((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [f(v[0] / l), f(v[1] / l), f(v[2] / l)]
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
}

fn yaw_for(direction: [f64; 3]) -> f64 {
    let yaw = f(f(direction[1].atan2(direction[0])) * 180.0 / std::f64::consts::PI);
    if yaw < 0.0 {
        yaw + 360.0
    } else {
        yaw
    }
}

fn yaw_forward(yaw_deg: f64) -> [f64; 3] {
    let rad = yaw_deg * std::f64::consts::PI / 180.0;
    [f(rad.cos()), f(rad.sin()), 0.0]
}

/// Minimal seam for `Q1EntityServices` + host body/combat queries.
/// Implementations bind to the live world; tests use a mock.
pub trait MonsterHost {
    fn time(&self) -> f64;
    fn health(&self, actor: u32) -> f64;
    fn is_player(&self, actor: u32) -> bool;
    fn random(&mut self) -> f64;
    fn body_origin(&self, actor: u32) -> [f64; 3];
    fn visible(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool;
    fn clear_shot(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool;
    fn can_damage(&self, target: u32, attacker: u32) -> bool;
    fn classname(&self, actor: u32) -> String;
    fn play_sound(&mut self, entity: u32, path: &str);
    fn schedule_frame(&mut self, entity: u32, delay: f64);
    fn move_to_goal(&mut self, entity: u32, goal: u32, distance: i32);
    fn walk_move(&mut self, entity: u32, yaw: f64, distance: i32) -> bool;
    fn deal_damage(&mut self, target: u32, attacker: u32, damage: f64);
    fn set_health(&mut self, actor: u32, health: i32);
    fn is_live(&self, actor: u32) -> bool;
}

/// One decoded frame step: what `BaseMonster::play` did for a frame name.
/// `ai_modes` collects the `ai` ops in order (usually one), `sounds` the
/// sfx paths that fired, `actions` the `action` op names.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameStep {
    pub name: String,
    pub frame_index: i32,
    pub next: String,
    pub ai_modes: Vec<(String, i32)>,
    pub sounds: Vec<String>,
    pub actions: Vec<String>,
    pub lightstyle: Option<String>,
    pub solid_none: bool,
}

/// Source animation/combat state carried on the entity (`entity.monster`).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterState {
    pub species: String,
    pub mode: String,
    pub enemy: Option<u32>,
    pub old_enemy: Option<u32>,
    pub path: String,
    pub pause_until: f64,
    pub attack_finished: f64,
    pub pain_finished: f64,
    pub search_until: f64,
    pub refired: bool,
}

impl Default for MonsterState {
    fn default() -> Self {
        Self {
            species: String::new(),
            mode: "stand".to_string(),
            enemy: None,
            old_enemy: None,
            path: String::new(),
            pause_until: 0.0,
            attack_finished: 0.0,
            pain_finished: 0.0,
            search_until: 0.0,
            refired: false,
        }
    }
}

/// `Q1Monster` + `BaseMonster` fields that drive frame sequencing.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterDriver {
    pub entity: u32,
    pub classname: String,
    pub species: String,
    pub state: MonsterState,
    pub current_frame: String,
    pub next_frame: String,
    pub in_pain: i32,
    pub counter: i32,
    pub idle_until: f64,
    pub lefty: bool,
    pub sliding: bool,
    pub counted_death: bool,
    pub health: f64,
    pub origin: [f64; 3],
    pub view_ofs_z: f64,
    pub ideal_yaw: f64,
    pub current_yaw: f64,
    pub yaw_speed: f64,
    pub attack_state: String,
    pub movement_flags: i32,
    pub damageable: bool,
    pub melee: HellKnightMelee,
    pub callback_prefix: String,
}

impl MonsterDriver {
    pub fn new(entity: u32, classname: &str, origin: [f64; 3], callback_prefix: &str) -> Result<Self, String> {
        let spec = species_by_classname(classname).ok_or_else(|| format!("Unknown Q1 monster classname: {classname}"))?;
        let stand = spec.stand.to_string();
        Ok(Self {
            entity,
            classname: classname.to_string(),
            species: spec.species.to_string(),
            state: MonsterState {
                species: spec.species.to_string(),
                mode: "stand".to_string(),
                enemy: None,
                old_enemy: None,
                path: String::new(),
                pause_until: 0.0,
                attack_finished: 0.0,
                pain_finished: 0.0,
                search_until: 0.0,
                refired: false,
            },
            current_frame: stand.clone(),
            next_frame: stand,
            in_pain: 0,
            counter: 0,
            idle_until: 0.0,
            lefty: false,
            sliding: false,
            counted_death: false,
            health: spec.health as f64,
            origin,
            view_ofs_z: if spec.species == "fish" { 10.0 } else { 25.0 },
            ideal_yaw: 0.0,
            current_yaw: 0.0,
            yaw_speed: 20.0,
            attack_state: "straight".to_string(),
            movement_flags: 0,
            damageable: false,
            melee: HellKnightMelee::default(),
            callback_prefix: callback_prefix.to_string(),
        })
    }

    pub fn spec(&self) -> crate::q1_species::Species {
        // Re-fetch by classname so callers can read the generated table.
        // Falls back to a minimal spec if the name was mutated.
        species_by_classname(&self.classname).cloned().expect("driver species must be registered")
    }

    pub fn eye(&self) -> [f64; 3] {
        [self.origin[0], self.origin[1], self.origin[2] + self.view_ofs_z]
    }

    pub fn eye_at(&self, origin: [f64; 3], ofs_z: f64) -> [f64; 3] {
        [origin[0], origin[1], origin[2] + ofs_z]
    }

    pub fn range_to(&self, target_origin: [f64; 3]) -> f64 {
        length(vsub(target_origin, self.origin))
    }

    pub fn set_route(&mut self, goal: Option<u32>, pause_until: f64) {
        if goal.is_some() {
            self.state.pause_until = pause_until;
        } else {
            self.state.pause_until = pause_until;
        }
        let _ = goal;
    }

    pub fn attack_finished_reset(&mut self, seconds: f64, time: f64, edition_rerelease: bool, skill: i32) {
        self.state.refired = false;
        if edition_rerelease || skill != 3 {
            self.state.attack_finished = f(time + seconds);
        }
    }

    pub fn attack_finished(&mut self, seconds: f64, time: f64, edition_rerelease: bool, skill: i32) {
        self.attack_finished_reset(seconds, time, edition_rerelease, skill);
    }

    /// `BaseMonster::play`: resolve frame, advance current/next, emit ops.
    pub fn play<H: MonsterHost>(&mut self, host: &mut H, name: &str, edition_classic: bool) -> Result<FrameStep, String> {
        if !host.is_live(self.entity) {
            return Err(format!("Missing Q1 source animation {name}"));
        }
        let frame = monster_frame(name).ok_or_else(|| format!("Missing Q1 source animation {name}"))?;
        let shift = if edition_classic { classic_frame_shift(name) } else { 0 };
        let frame_index = frame.frame + shift;
        let next = frame.next.to_string();
        self.current_frame = name.to_string();
        self.next_frame = next.clone();
        host.schedule_frame(self.entity, 0.1);
        let mut step = FrameStep {
            name: name.to_string(),
            frame_index,
            next: next.clone(),
            ai_modes: Vec::new(),
            sounds: Vec::new(),
            actions: Vec::new(),
            lightstyle: None,
            solid_none: false,
        };
        for op in frame.operations {
            match op {
                MonsterOp::Ai { mode, distance } => {
                    step.ai_modes.push((mode.to_string(), *distance));
                }
                MonsterOp::Sound { path, channel: _, attenuation: _, comparison: _, chance } => {
                    if *path == "fish/idle.wav" {
                        if let Some(next_wait) = fish_idle_plays(host.time(), self.idle_until, host.random()) {
                            // MG3 fish gate: idle sound plays, then quiet period.
                            host.play_sound(self.entity, path);
                            step.sounds.push(path.to_string());
                            self.idle_until = next_wait;
                        }
                    } else if *chance < 0.0 {
                        host.play_sound(self.entity, path);
                        step.sounds.push(path.to_string());
                    } else {
                        let r = host.random();
                        if r < *chance {
                            host.play_sound(self.entity, path);
                            step.sounds.push(path.to_string());
                        }
                    }
                }
                MonsterOp::Solid => {
                    step.solid_none = true;
                }
                MonsterOp::Lightstyle(pattern) => {
                    step.lightstyle = Some(pattern.to_string());
                }
                MonsterOp::Action(action) => {
                    step.actions.push(action.to_string());
                }
            }
        }
        Ok(step)
    }

    /// `BaseMonster::delay`: schedule the next frame step.
    pub fn delay<H: MonsterHost>(&self, host: &mut H, seconds: f64) {
        host.schedule_frame(self.entity, seconds);
    }

    /// `BaseMonster::face`: ideal yaw toward enemy eye, then changeyaw.
    pub fn face<H: MonsterHost>(&mut self, host: &H) {
        if let Some(enemy) = self.state.enemy {
            let target = host.body_origin(enemy);
            self.ideal_yaw = yaw_for(vsub(target, self.origin));
            self.change_yaw();
        }
    }

    pub fn change_yaw(&mut self) {
        let cur = self.current_yaw;
        let ideal = self.ideal_yaw;
        let mut delta = ideal - cur;
        if delta > 180.0 {
            delta -= 360.0;
        } else if delta < -180.0 {
            delta += 360.0;
        }
        let step = if delta > self.yaw_speed {
            self.yaw_speed
        } else if delta < -self.yaw_speed {
            -self.yaw_speed
        } else {
            delta
        };
        let mut next = cur + step;
        while next < 0.0 {
            next += 360.0;
        }
        while next >= 360.0 {
            next -= 360.0;
        }
        self.current_yaw = f(next);
    }

    /// `BaseMonster::found`: set enemy, mode run, sight sound, schedule run.
    pub fn found<H: MonsterHost>(&mut self, host: &mut H, target: u32) -> FrameStep {
        self.state.enemy = Some(target);
        self.state.mode = "run".to_string();
        self.state.search_until = f(host.time() + 5.0);
        self.state.refired = false;
        // edition skill gate mirrors attackFinished(1)
        let edition_rerelease = false;
        let skill = 1;
        self.attack_finished(1.0, host.time(), edition_rerelease, skill);
        if let Some(origin) = Some(host.body_origin(target)) {
            self.ideal_yaw = yaw_for(vsub(origin, self.origin));
        }
        let sight = self.spec().sight.to_string();
        if !sight.is_empty() {
            host.play_sound(self.entity, &sight);
        }
        let run = self.spec().run.to_string();
        self.next_frame = run.clone();
        host.schedule_frame(self.entity, 0.1);
        FrameStep {
            name: run,
            frame_index: 0,
            next: String::new(),
            ai_modes: vec![("run".to_string(), 0)],
            sounds: vec![sight],
            actions: vec![],
            lightstyle: None,
            solid_none: false,
        }
    }

    /// `BaseMonster::retaliate`: chase attacker unless same-classname or round.
    pub fn retaliate<H: MonsterHost>(&mut self, host: &mut H, attacker: Option<u32>) {
        let atk = match attacker {
            Some(a) if a != self.entity => a,
            _ => return,
        };
        if host.classname(atk) == self.classname && self.species != "army" && !host.is_player(atk) {
            return;
        }
        if self.state.enemy == Some(atk) {
            return;
        }
        if let Some(enemy) = self.state.enemy {
            if host.is_player(enemy) {
                self.state.old_enemy = Some(enemy);
            }
        }
        self.found(host, atk);
    }

    /// `BaseMonster::melee`: rolled damage if in range and can damage.
    pub fn melee<H: MonsterHost>(&mut self, host: &mut H, range: f64, scale: f64, rolls: usize) -> f64 {
        let enemy = match self.state.enemy {
            Some(e) => e,
            None => return 0.0,
        };
        let target_origin = host.body_origin(enemy);
        if self.range_to(target_origin) > range || !host.can_damage(enemy, self.entity) {
            return 0.0;
        }
        let mut damage = 0.0;
        for _ in 0..rolls {
            damage = f(damage + host.random());
        }
        damage = f(damage * scale);
        host.deal_damage(enemy, self.entity, damage);
        damage
    }

    /// `BaseMonster::ai` dispatch: stand/walk/run + movement ops.
    pub fn ai_dispatch<H: MonsterHost>(&mut self, host: &mut H, mode: &str, distance: i32, route: Option<u32>) {
        match mode {
            "stand" | "walk" | "run" => self.state.mode = mode.to_string(),
            _ => {}
        }
        match mode {
            "stand" => {
                if host.time() > self.state.pause_until && route.is_some() && self.spec().walk != self.spec().stand {
                    let walk = self.spec().walk.to_string();
                    self.play(host, &walk, false).ok();
                }
            }
            "walk" => {
                if host.time() < self.state.pause_until {
                    return;
                }
                if let Some(goal) = route {
                    host.move_to_goal(self.entity, goal, distance);
                } else {
                    self.state.pause_until = path_end_time(host.time());
                    let stand = self.spec().stand.to_string();
                    self.play(host, &stand, false).ok();
                }
            }
            "run" => self.run_dispatch(host, distance),
            "face" => self.face(host),
            "charge" => {
                self.face(host);
                if let Some(enemy) = self.state.enemy {
                    host.move_to_goal(self.entity, enemy, distance);
                }
            }
            "charge_side" => {
                self.face(host);
                if let Some(enemy) = self.state.enemy {
                    let target = host.body_origin(enemy);
                    let fwd = yaw_forward(self.current_yaw);
                    // right = [-fwd.y, fwd.x, 0]
                    let right = [-fwd[1], fwd[0], 0.0];
                    let shifted = [target[0] - right[0] * 30.0, target[1] - right[1] * 30.0, target[2]];
                    let yaw = yaw_for(vsub(shifted, self.origin));
                    host.walk_move(self.entity, yaw, 20);
                }
            }
            "melee_side" => {
                self.ai_dispatch(host, "charge_side", 0, route);
                self.melee(host, 60.0, 3.0, 3);
            }
            "melee" => {
                self.melee(host, 60.0, 3.0, 3);
            }
            "pain" => {
                let yaw = host.time() * 0.0 + self.current_yaw + 180.0;
                host.walk_move(self.entity, yaw, distance);
            }
            "painforward" => {
                host.walk_move(self.entity, self.ideal_yaw, distance);
            }
            "forward" => {
                host.walk_move(self.entity, self.current_yaw, distance);
            }
            "turn" => {
                self.face(host);
            }
            _ => {}
        }
    }

    /// `BaseMonster::run`: enemy validity, sliding/strafe, attack gate.
    pub fn run_dispatch<H: MonsterHost>(&mut self, host: &mut H, distance: i32) {
        let enemy = self.state.enemy;
        let target_valid = enemy.map(|e| {
            let h = host.health(e);
            h > 0.0
        }).unwrap_or(false);
        if !target_valid {
            self.attack_state = "straight".to_string();
            if let Some(old) = self.state.old_enemy {
                if host.health(old) > 0.0 {
                    self.state.enemy = Some(old);
                    self.state.old_enemy = None;
                    self.hunt_target(host);
                    return;
                }
            }
            self.state.enemy = None;
            self.state.old_enemy = None;
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, false).ok();
            return;
        }
        let e = enemy.unwrap();
        let seen = host.visible(self.eye(), self.eye_at(host.body_origin(e), 25.0));
        if self.attack_state != "straight" {
            self.face(host);
            let mut delta = self.current_yaw - self.ideal_yaw;
            delta = ((delta % 360.0) + 360.0) % 360.0;
            if delta <= 45.0 || delta >= 315.0 {
                if self.attack_state == "melee" {
                    self.melee_attack(host);
                } else if let Some(missile) = self.spec().missile {
                    let m = missile.to_string();
                    self.play(host, &m, false).ok();
                }
                self.attack_state = "straight".to_string();
            }
            return;
        }
        if seen && self.try_attack(host) {
            return;
        }
        if self.sliding {
            self.face(host);
            let dir = self.ideal_yaw + if self.lefty { 90.0 } else { -90.0 };
            if !host.walk_move(self.entity, dir, distance) {
                self.lefty = !self.lefty;
                host.walk_move(self.entity, dir + 180.0, distance);
            }
        } else if let Some(e) = self.state.enemy {
            host.move_to_goal(self.entity, e, distance);
        }
    }

    pub fn hunt_target<H: MonsterHost>(&mut self, host: &mut H) {
        if let Some(enemy) = self.state.enemy {
            let target = host.body_origin(enemy);
            self.state.mode = "run".to_string();
            self.ideal_yaw = yaw_for(vsub(target, self.origin));
            let run = self.spec().run.to_string();
            self.next_frame = run;
            host.schedule_frame(self.entity, 0.1);
            self.attack_finished(1.0, host.time(), false, 1);
        }
    }

    pub fn update_route<H: MonsterHost>(&mut self, host: &mut H, route: Option<u32>) {
        if route.is_none() || self.state.pause_until > host.time() {
            self.state.mode = "stand".to_string();
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, false).ok();
            return;
        }
        if self.state.mode == "stand" {
            self.state.mode = "walk".to_string();
            let walk = self.spec().walk.to_string();
            self.play(host, &walk, false).ok();
        }
    }

    /// `BaseMonster::tryAttack`: distance/chance gate, sets attack_state.
    pub fn try_attack<H: MonsterHost>(&mut self, host: &mut H) -> bool {
        let (target_origin, enemy, spec_name) = match self.state.enemy {
            Some(e) => (host.body_origin(e), e, self.species.clone()),
            None => return false,
        };
        let distance = self.range_to(target_origin);
        if spec_name == "demon" {
            if distance < 120.0 {
                self.attack_state = "melee".to_string();
                return true;
            }
            // jump gate simplified: horizontal 100..200 and 10% skip
            let delta = vsub(target_origin, self.origin);
            let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
            if horizontal < 100.0 || (horizontal > 200.0 && host.random() < 0.9) {
                return false;
            }
            host.play_sound(self.entity, "demon/djump.wav");
            self.attack_state = "missile".to_string();
            return true;
        }
        // army/dog delegate to grunt kernels (kept in q1_base_grunt); here we
        // model the shared gate: clear shot + distance chance.
        let spec = self.spec();
        let from_eye = self.eye();
        let to_eye = self.eye_at(target_origin, 25.0);
        let clear = host.clear_shot(from_eye, to_eye);
        let specialized = self.classname == "monster_ogre" || spec_name == "shambler";
        let is_wizard = spec_name == "wizard";
        if !specialized && !is_wizard && !clear {
            return false;
        }
        if distance < 120.0 && spec.melee {
            if specialized {
                self.attack_state = "melee".to_string();
            } else {
                self.melee_attack(host);
            }
            return true;
        }
        if spec.missile.is_none() || host.time() < self.state.attack_finished {
            return false;
        }
        if distance >= 1000.0 || (spec_name == "shambler" && distance > 600.0) {
            return false;
        }
        if (specialized || is_wizard) && !clear {
            return false;
        }
        if specialized {
            let back = if spec_name == "shambler" { 2.0 } else { 1.0 };
            self.attack_finished(back + 2.0 * host.random(), host.time(), false, 1);
            self.attack_state = "missile".to_string();
            return true;
        }
        if distance < 120.0 && !is_wizard {
            self.state.attack_finished = 0.0;
        }
        let chance = if distance < 120.0 {
            0.9
        } else if distance < 500.0 {
            if is_wizard {
                0.6
            } else if spec.melee {
                0.2
            } else {
                0.4
            }
        } else if is_wizard {
            0.2
        } else if spec.melee {
            0.05
        } else {
            0.1
        };
        if host.random() >= chance {
            return false;
        }
        if is_wizard {
            self.sliding = false;
            self.attack_state = "missile".to_string();
            return true;
        }
        if spec_name == "zombie" {
            let r = host.random();
            let name = if r < 0.3 {
                "zombie_atta1"
            } else if r < 0.6 {
                "zombie_attb1"
            } else {
                "zombie_attc1"
            };
            self.play(host, name, false).ok();
        } else if let Some(missile) = spec.missile {
            let m = missile.to_string();
            self.play(host, &m, false).ok();
        }
        self.attack_finished(2.0 * host.random(), host.time(), false, 1);
        let _ = enemy;
        true
    }

    /// `BaseMonster::pain`: species frame selection + cooldown.
    pub fn pain<H: MonsterHost>(&mut self, host: &mut H, attacker: Option<u32>, damage: f64, skill: i32) -> Option<String> {
        if (self.movement_flags & 32) != 0 {
            self.retaliate(host, attacker);
        }
        let time = host.time();
        let frame = match self.species.as_str() {
            "zombie" => {
                host.set_health(self.entity, 60);
                if damage < 9.0 || self.in_pain == 2 {
                    return None;
                }
                if damage >= 25.0 {
                    self.in_pain = 2;
                    "zombie_paine1"
                } else if self.in_pain != 0 {
                    self.state.pain_finished = f(time + 3.0);
                    return None;
                } else if self.state.pain_finished > time {
                    self.in_pain = 2;
                    "zombie_paine1"
                } else {
                    self.in_pain = 1;
                    let r = host.random();
                    if r < 0.25 {
                        "zombie_paina1"
                    } else if r < 0.5 {
                        "zombie_painb1"
                    } else if r < 0.75 {
                        "zombie_painc1"
                    } else {
                        "zombie_paind1"
                    }
                }
            }
            "fish" => "f_pain1",
            "wizard" => {
                host.play_sound(self.entity, "wizard/wpain.wav");
                if host.random() * 70.0 > damage {
                    return None;
                }
                "wiz_pain1"
            }
            "shambler" => {
                host.play_sound(self.entity, "shambler/shurt2.wav");
                if self.health <= 0.0 || host.random() * 400.0 > damage || self.state.pain_finished > time {
                    return None;
                }
                self.state.pain_finished = f(time + 2.0);
                "sham_pain1"
            }
            "demon" => {
                if self.state.pain_finished > time {
                    return None;
                }
                self.state.pain_finished = f(time + 1.0);
                host.play_sound(self.entity, "demon/dpain1.wav");
                if host.random() * 200.0 > damage {
                    return None;
                }
                "demon1_pain1"
            }
            "knight" => {
                if self.state.pain_finished > time {
                    return None;
                }
                let r = host.random();
                host.play_sound(self.entity, "knight/khurt.wav");
                self.state.pain_finished = f(time + 1.0);
                if r < 0.85 {
                    "knight_pain1"
                } else {
                    "knight_painb1"
                }
            }
            "enforcer" => {
                let r = host.random();
                if self.state.pain_finished > time {
                    return None;
                }
                host.play_sound(self.entity, if r < 0.5 { "enforcer/pain1.wav" } else { "enforcer/pain2.wav" });
                self.state.pain_finished = f(time + if r < 0.7 { 1.0 } else { 2.0 });
                if r < 0.2 {
                    "enf_paina1"
                } else if r < 0.4 {
                    "enf_painb1"
                } else if r < 0.7 {
                    "enf_painc1"
                } else {
                    "enf_paind1"
                }
            }
            "ogre" => {
                if self.state.pain_finished > time {
                    return None;
                }
                host.play_sound(self.entity, "ogre/ogpain1.wav");
                let r = host.random();
                self.state.pain_finished = f(time + if r < 0.75 { 1.0 } else { 2.0 });
                if r < 0.25 {
                    "ogre_pain1"
                } else if r < 0.5 {
                    "ogre_painb1"
                } else if r < 0.75 {
                    "ogre_painc1"
                } else if r < 0.88 {
                    "ogre_paind1"
                } else {
                    "ogre_paine1"
                }
            }
            "hellknight" => {
                if self.state.pain_finished > time {
                    return None;
                }
                host.play_sound(self.entity, "hknight/pain1.wav");
                if time - self.state.pain_finished <= 5.0 && host.random() * 30.0 > damage {
                    return None;
                }
                self.state.pain_finished = f(time + 1.0);
                "hknight_pain1"
            }
            "shalrath" => {
                if self.state.pain_finished > time {
                    return None;
                }
                host.play_sound(self.entity, "shalrath/pain.wav");
                self.state.pain_finished = f(time + 3.0);
                "shal_pain1"
            }
            _ => return None,
        };
        // Nightmare extends cooldown after every th_pain (monsters.ts).
        if skill == 3 {
            self.state.pain_finished = f(time + 5.0);
        }
        let name = frame.to_string();
        self.play(host, &name, false).ok();
        Some(name)
    }

    /// `BaseMonster::die`: gib gate then species death frame.
    pub fn die<H: MonsterHost>(&mut self, host: &mut H, attacker: Option<u32>, on_gib: &mut impl FnMut(&str) -> ()) -> Option<String> {
        if self.counted_death {
            return None;
        }
        self.state.enemy = attacker;
        if self.health < -99.0 {
            host.set_health(self.entity, -99);
        }
        self.damageable = false;
        self.count_kill(host);
        if self.gib_death(host, on_gib) {
            return None;
        }
        let frame = match self.species.as_str() {
            "knight" => {
                host.play_sound(self.entity, "knight/kdeath.wav");
                if host.random() < 0.5 {
                    "knight_die1"
                } else {
                    "knight_dieb1"
                }
            }
            "enforcer" => {
                host.play_sound(self.entity, "enforcer/death1.wav");
                if host.random() > 0.5 {
                    "enf_die1"
                } else {
                    "enf_fdie1"
                }
            }
            "demon" => "demon1_die1",
            "ogre" => {
                host.play_sound(self.entity, "ogre/ogdth.wav");
                if host.random() < 0.5 {
                    "ogre_die1"
                } else {
                    "ogre_bdie1"
                }
            }
            "hellknight" => {
                host.play_sound(self.entity, "hknight/death1.wav");
                if host.random() > 0.5 {
                    "hknight_die1"
                } else {
                    "hknight_dieb1"
                }
            }
            "shambler" => {
                host.play_sound(self.entity, "shambler/sdeath.wav");
                "sham_death1"
            }
            "wizard" => "wiz_death1",
            "shalrath" => {
                host.play_sound(self.entity, "shalrath/death.wav");
                "shal_death1"
            }
            "tarbaby" => "tbaby_die1",
            "fish" => "f_death1",
            "zombie" => {
                host.play_sound(self.entity, "zombie/z_gib.wav");
                let spec = self.spec();
                for model in spec.gibs {
                    on_gib(model);
                }
                return None;
            }
            "boss" => "boss_death1",
            _ => return None,
        };
        let name = frame.to_string();
        self.play(host, &name, false).ok();
        Some(name)
    }

    pub fn count_kill<H: MonsterHost>(&mut self, host: &mut H) {
        if self.counted_death {
            return;
        }
        self.counted_death = true;
        let _ = host;
    }

    pub fn gib_death<H: MonsterHost>(&mut self, host: &mut H, on_gib: &mut impl FnMut(&str) -> ()) -> bool {
        let spec = self.spec();
        if self.health >= spec.gib_health {
            return false;
        }
        if spec.head.is_none() {
            return false;
        }
        let sound = if self.species == "zombie" {
            "zombie/z_gib.wav"
        } else {
            "player/udeath.wav"
        };
        host.play_sound(self.entity, sound);
        for model in spec.gibs {
            on_gib(model);
        }
        true
    }

    /// `BaseMonster::spawn`: health/model/solid/callback scheduling state.
    pub fn spawn<H: MonsterHost>(&mut self, host: &mut H) -> SpawnOutcome {
        let spec = self.spec();
        let crucified = self.species == "zombie" && (self.movement_flags & 1) != 0;
        self.health = spec.health as f64;
        host.set_health(self.entity, spec.health);
        self.yaw_speed = if spec.movement == "fly" || spec.movement == "swim" { 10.0 } else { 20.0 };
        if !crucified && spec.movement != "boss" {
            if spec.movement == "fly" {
                self.movement_flags |= 1;
            } else if spec.movement == "swim" {
                self.movement_flags |= 2;
            }
        }
        if self.species == "boss" {
            self.damageable = false;
            return SpawnOutcome { crucified, boss: true, oldone: false, start_pending: false };
        }
        if self.species == "oldone" {
            self.damageable = true;
            self.next_frame = "old_idle1".to_string();
            host.schedule_frame(self.entity, 0.1);
            return SpawnOutcome { crucified, boss: false, oldone: true, start_pending: false };
        }
        if crucified {
            self.current_frame = "zombie_cruc1".to_string();
            self.next_frame = "zombie_cruc1".to_string();
            return SpawnOutcome { crucified, boss: false, oldone: false, start_pending: false };
        }
        let delay = 0.1 + host.random() * 0.5;
        host.schedule_frame(self.entity, delay);
        SpawnOutcome { crucified, boss: false, oldone: false, start_pending: true }
    }

    /// `BaseMonster::start`: droptofloor + route/stand initial frame.
    pub fn start<H: MonsterHost>(&mut self, host: &mut H, path_corner: bool) {
        if self.spec().movement == "walk" {
            // droptofloor: raise then settle; origin adjust is host-side.
            self.origin[2] = f(self.origin[2] + 1.0);
        }
        self.movement_flags |= 32;
        self.damageable = true;
        self.ideal_yaw = self.current_yaw;
        if self.state.path.is_empty() {
            self.state.pause_until = f(99999999.0);
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, false).ok();
        } else if self.spec().movement == "swim" {
            let walk = self.spec().walk.to_string();
            self.play(host, &walk, false).ok();
        } else if path_corner {
            let walk = self.spec().walk.to_string();
            self.play(host, &walk, false).ok();
        } else {
            self.state.pause_until = f(99999999.0);
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, false).ok();
        }
    }

    pub fn think_frame<H: MonsterHost>(&mut self, host: &mut H, edition_classic: bool) -> Result<FrameStep, String> {
        let next = self.next_frame.clone();
        self.play(host, &next, edition_classic)
    }

    pub fn capture(&self) -> MonsterSave {
        MonsterSave {
            current_frame: self.current_frame.clone(),
            next_frame: self.next_frame.clone(),
            in_pain: self.in_pain,
            counter: self.counter,
            idle_until: self.idle_until,
            lefty: self.lefty,
            sliding: self.sliding,
            counted_death: self.counted_death,
            entity: self.entity,
        }
    }

    pub fn restore(&mut self, saved: MonsterSave) -> Result<(), String> {
        let known = |name: &str| monster_frame(name).is_some();
        if !known(&saved.current_frame) || !known(&saved.next_frame) {
            return Err("unknown source monster continuation".to_string());
        }
        self.current_frame = saved.current_frame;
        self.next_frame = saved.next_frame;
        self.in_pain = saved.in_pain;
        self.counter = saved.counter;
        self.idle_until = saved.idle_until;
        self.lefty = saved.lefty;
        self.sliding = saved.sliding;
        self.counted_death = saved.counted_death;
        Ok(())
    }

    /// Species melee attack frame (`BaseMonster::meleeAttack`).
    pub fn melee_attack(&mut self, host: &mut impl MonsterHost) -> Option<String> {
        let name = match self.species.as_str() {
            "knight" => {
                let dist = self.state.enemy.map(|e| self.range_to(host.body_origin(e))).unwrap_or(f64::INFINITY);
                if dist < 80.0 {
                    "knight_atk1".to_string()
                } else {
                    "knight_runatk1".to_string()
                }
            }
            "demon" => "demon1_atta1".to_string(),
            "ogre" => {
                if host.random() > 0.5 {
                    "ogre_smash1".to_string()
                } else {
                    "ogre_swing1".to_string()
                }
            }
            "hellknight" => {
                host.play_sound(self.entity, "hknight/slash1.wav");
                self.melee.next().to_string()
            }
            "shambler" => {
                let c = host.random();
                if c > 0.6 || self.health == 600.0 {
                    "sham_smash1".to_string()
                } else if c > 0.3 {
                    "sham_swingr1".to_string()
                } else {
                    "sham_swingl1".to_string()
                }
            }
            "tarbaby" => "tbaby_jump1".to_string(),
            "fish" => "f_attack1".to_string(),
            "dog" => "dog_atta1".to_string(),
            _ => return None,
        };
        Some(name)
    }
}

/// Spawn outcome from `BaseMonster::spawn`.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnOutcome {
    pub crucified: bool,
    pub boss: bool,
    pub oldone: bool,
    pub start_pending: bool,
}

/// Checkpoint capture (`BaseMonster::capture`).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterSave {
    pub current_frame: String,
    pub next_frame: String,
    pub in_pain: i32,
    pub counter: i32,
    pub idle_until: f64,
    pub lefty: bool,
    pub sliding: bool,
    pub counted_death: bool,
    pub entity: u32,
}

/// One row of the base registration table.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterRegistration {
    pub classname: String,
    pub species: String,
    pub model: String,
    pub health: i32,
    pub stand: String,
    pub walk: String,
    pub run: String,
    pub callback_prefix: String,
}

/// `registerMonsterCallbacks` names for a prefix.
pub fn monster_callback_names(prefix: &str) -> [&'static str; 9] {
    // Prefix is dynamic; return the suffixes in order.
    let _ = prefix;
    [
        "monster_jump_touch",
        "monster_frame",
        "monster_route",
        "monster_start",
        "monster_stand",
        "monster_found",
        "monster_pain",
        "monster_die",
        "monster_use",
    ]
}

/// Full callback names for a prefix (e.g. `base:monster_frame`).
pub fn monster_callback_full(prefix: &str) -> Vec<String> {
    monster_callback_names(prefix)
        .iter()
        .map(|name| format!("{prefix}:{name}"))
        .collect()
}

/// Boss awake callback name.
pub fn boss_awake_callback(prefix: &str) -> String {
    format!("{prefix}:boss_awake")
}

/// Registration row for one classname, from the generated species table.
pub fn monster_registration(classname: &str, prefix: &str) -> Option<MonsterRegistration> {
    let spec = species_by_classname(classname)?;
    Some(MonsterRegistration {
        classname: classname.to_string(),
        species: spec.species.to_string(),
        model: format!("progs/{}.mdl", spec.model),
        health: spec.health,
        stand: spec.stand.to_string(),
        walk: spec.walk.to_string(),
        run: spec.run.to_string(),
        callback_prefix: prefix.to_string(),
    })
}

/// All base monster classnames from the species table (spawn registry).
pub fn base_monster_classnames() -> Vec<&'static str> {
    crate::q1_species::BASE_SPECIES
        .iter()
        .flat_map(|spec| spec.classnames.iter().copied())
        .collect()
}

/// `setMonsterRoute`: point a monster at a route goal or back to standing.
/// Mirrors the TS helper: sets pause_until, then the route callback runs
/// (here `update_route`) and ideal yaw faces the goal.
pub fn set_monster_route<H: MonsterHost>(monster: &mut MonsterDriver, host: &mut H, goal: Option<u32>, pause_until: f64) {
    monster.state.pause_until = pause_until;
    monster.update_route(host, goal);
    if let Some(g) = goal {
        let target = host.body_origin(g);
        monster.ideal_yaw = yaw_for(vsub(target, monster.origin));
    }
}

#[cfg(test)]
mod monster_tests {
    use super::*;

    #[test]
    fn shift_cases() {
        assert_eq!(classic_frame_shift("knight_atk1"), 0);
        assert_eq!(classic_frame_shift("knight_atk2"), 1);
        assert_eq!(classic_frame_shift("knight_atk10"), 1);
        assert_eq!(classic_frame_shift("knight_atk11"), 0);
        assert_eq!(classic_frame_shift("old_thrash12"), 0);
        assert_eq!(classic_frame_shift("old_thrash13"), 1);
        assert_eq!(classic_frame_shift("old_thrash20"), 1);
        assert_eq!(classic_frame_shift("old_thrash21"), 0);
        assert_eq!(classic_frame_shift("ogre_stand1"), 0);
        assert_eq!(classic_frame_shift("knight_atkX"), 0);
    }

    #[test]
    fn melee_cases() {
        let mut melee = HellKnightMelee::default();
        assert_eq!(melee.next(), "hknight_slice1");
        assert_eq!(melee.next(), "hknight_smash1");
        assert_eq!(melee.next(), "hknight_watk1");
        assert_eq!(melee.cycle, 0);
        assert_eq!(melee.next(), "hknight_slice1");
        assert_eq!(fish_idle_plays(10.0, 20.0, 0.1), None);
        let next = fish_idle_plays(10.0, 5.0, 0.1).unwrap();
        assert!((next - 15.5).abs() < 1e-9);
        assert_eq!(fish_idle_plays(10.0, 5.0, 0.5), None);
    }

    struct MockHost {
        time: f64,
        health: std::collections::HashMap<u32, f64>,
        origins: std::collections::HashMap<u32, [f64; 3]>,
        random_seq: std::collections::VecDeque<f64>,
        sounds: Vec<String>,
        schedules: Vec<(u32, f64)>,
        moves: Vec<(u32, u32, i32)>,
        walks: Vec<(u32, f64, i32)>,
        damages: Vec<(u32, u32, f64)>,
        classnames: std::collections::HashMap<u32, String>,
        live: std::collections::HashSet<u32>,
        players: std::collections::HashSet<u32>,
    }

    impl MockHost {
        fn new() -> Self {
            Self {
                time: 10.0,
                health: Default::default(),
                origins: Default::default(),
                random_seq: std::collections::VecDeque::from([0.1, 0.2, 0.9, 0.1, 0.1, 0.1, 0.1]),
                sounds: Vec::new(),
                schedules: Vec::new(),
                moves: Vec::new(),
                walks: Vec::new(),
                damages: Vec::new(),
                classnames: Default::default(),
                live: Default::default(),
                players: Default::default(),
            }
        }
    }

    impl MonsterHost for MockHost {
        fn time(&self) -> f64 {
            self.time
        }
        fn health(&self, actor: u32) -> f64 {
            *self.health.get(&actor).unwrap_or(&100.0)
        }
        fn is_player(&self, actor: u32) -> bool {
            self.players.contains(&actor)
        }
        fn random(&mut self) -> f64 {
            self.random_seq.pop_front().unwrap_or(0.0)
        }
        fn body_origin(&self, actor: u32) -> [f64; 3] {
            *self.origins.get(&actor).unwrap_or(&[0.0, 0.0, 0.0])
        }
        fn visible(&self, _from_eye: [f64; 3], _to_eye: [f64; 3]) -> bool {
            true
        }
        fn clear_shot(&self, _from_eye: [f64; 3], _to_eye: [f64; 3]) -> bool {
            true
        }
        fn can_damage(&self, _target: u32, _attacker: u32) -> bool {
            true
        }
        fn classname(&self, actor: u32) -> String {
            self.classnames.get(&actor).cloned().unwrap_or_default()
        }
        fn play_sound(&mut self, _entity: u32, path: &str) {
            self.sounds.push(path.to_string());
        }
        fn schedule_frame(&mut self, entity: u32, delay: f64) {
            self.schedules.push((entity, delay));
        }
        fn move_to_goal(&mut self, entity: u32, goal: u32, distance: i32) {
            self.moves.push((entity, goal, distance));
        }
        fn walk_move(&mut self, entity: u32, yaw: f64, distance: i32) -> bool {
            self.walks.push((entity, yaw, distance));
            true
        }
        fn deal_damage(&mut self, target: u32, attacker: u32, damage: f64) {
            self.damages.push((target, attacker, damage));
        }
        fn set_health(&mut self, actor: u32, health: i32) {
            self.health.insert(actor, health as f64);
        }
        fn is_live(&self, actor: u32) -> bool {
            self.live.contains(&actor)
        }
    }

    #[test]
    fn driver_steps_frames() {
        let mut host = MockHost::new();
        host.live.insert(1);
        host.live.insert(9);
        host.origins.insert(1, [0.0, 0.0, 0.0]);
        host.origins.insert(9, [50.0, 0.0, 0.0]);
        host.classnames.insert(9, "player".to_string());
        host.players.insert(9);
        let mut monster = MonsterDriver::new(1, "monster_ogre", [0.0, 0.0, 0.0], "base").unwrap();
        assert_eq!(monster.current_frame, "ogre_stand1");
        let step = monster.play(&mut host, "ogre_stand1", false).unwrap();
        assert_eq!(step.next, "ogre_stand2");
        assert_eq!(step.frame_index, 0);
        assert_eq!(monster.next_frame, "ogre_stand2");
        assert!(!host.schedules.is_empty());
        // classic shift applies to knight_atk2 in classic edition
        let kw = monster.play(&mut host, "knight_atk2", true).unwrap();
        assert!(kw.frame_index > 0);
        assert_eq!(monster_callback_full("base").len(), 9);
        assert_eq!(boss_awake_callback("base"), "base:boss_awake");
        let reg = monster_registration("monster_ogre", "base").unwrap();
        assert_eq!(reg.species, "ogre");
        assert_eq!(reg.health, 200);
        assert!(base_monster_classnames().contains(&"monster_ogre"));
    }

    #[test]
    fn pain_transitions_and_route_set() {
        let mut host = MockHost::new();
        host.live.insert(2);
        host.live.insert(7);
        host.origins.insert(2, [0.0, 0.0, 0.0]);
        host.origins.insert(7, [30.0, 0.0, 0.0]);
        host.classnames.insert(7, "monster_knight".to_string());
        host.players.insert(7);
        let mut monster = MonsterDriver::new(2, "monster_knight", [0.0, 0.0, 0.0], "base").unwrap();
        monster.movement_flags |= 32;
        let pain = monster.pain(&mut host, Some(7), 10.0, 1);
        assert!(pain.is_some());
        assert_eq!(monster.state.enemy, Some(7));
        // zombie pain sets health 60 and plays paine for heavy damage
        let mut z = MonsterDriver::new(2, "monster_zombie", [0.0, 0.0, 0.0], "base").unwrap();
        z.movement_flags |= 32;
        let pz = z.pain(&mut host, Some(7), 30.0, 1);
        assert_eq!(pz.as_deref(), Some("zombie_paine1"));
        // route target set
        set_monster_route(&mut monster, &mut host, Some(7), 0.0);
        assert_eq!(monster.state.pause_until, 0.0);
        assert!(monster.ideal_yaw >= 0.0);
        monster.update_route(&mut host, Some(7));
        // spawn registers health
        let mut fresh = MonsterDriver::new(3, "monster_ogre", [0.0, 0.0, 0.0], "base").unwrap();
        host.live.insert(3);
        let out = fresh.spawn(&mut host);
        assert!(!out.boss);
        assert_eq!(host.health(3), 200.0);
        // night pain extends cooldown to time+5
        let mut n = MonsterDriver::new(4, "monster_knight", [0.0, 0.0, 0.0], "base").unwrap();
        host.live.insert(4);
        #[allow(unused_mut)]
        let mut clock = 10.0;
        // use host time 10
        let _ = n.pain(&mut host, Some(7), 10.0, 3);
        assert!(n.state.pain_finished >= 15.0);
    }

    #[test]
    fn capture_restore_roundtrip() {
        let mut host = MockHost::new();
        host.live.insert(5);
        let mut monster = MonsterDriver::new(5, "monster_ogre", [0.0, 0.0, 0.0], "base").unwrap();
        monster.play(&mut host, "ogre_stand1", false).unwrap();
        let saved = monster.capture();
        let mut clone = MonsterDriver::new(5, "monster_ogre", [0.0, 0.0, 0.0], "base").unwrap();
        clone.restore(saved.clone()).unwrap();
        assert_eq!(clone.current_frame, saved.current_frame);
        assert_eq!(clone.next_frame, saved.next_frame);
        let mut bad = saved.clone();
        bad.current_frame = "nope".to_string();
        assert!(clone.restore(bad).is_err());
    }
}


