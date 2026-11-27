// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_live_classes;` to lib.rs (orchestrator step).
//! MG3/boss live classes as real structs with state machines over the
//! existing kernels: `Mg3Monster` (`monsters/ai/controller.ts`),
//! `Q1FinalBoss` (`monsters/bosses/final.ts`), `Q1Oldnew`
//! (`monsters/bosses/oldnew.ts`), `Q1Ghost` (`bosses/ghost.ts`),
//! `Q1Orb` (`bosses/orb.ts`), `Q1ShubZombie` (`bosses/szombie.ts`),
//! `Q1Demodog` (`monsters/demodog.ts`), `Q1OrdinaryMonster`
//! (`monsters/ordinary/*.ts`), and `Q1CtfSession` (CTF session surface over
//! `q1_addon_ctf_runtime::Q1Ctf` + `q1_addon_ctf_live`).
//!
//! Frame stepping goes through the existing generated tables
//! (`q1_monster_frames::monster_frame` for ordinary monsters and
//! `q1_addon_frames::{ghost,orb,szombie,final,oldnew}_frame` for bosses,
//! `q1_addon_frames::demodog_frame_table` for the demodog). Monster AI
//! policy goes through `q1_monster_runtime` (`mg3_*` kernels); boss
//! decisions go through `q1_addon_oldnew` (`boss_phase`, `autogun_allowed`,
//! `final_*`) and `q1_addon_bosses` (`orb_*`); ordinary attack/pain go
//! through `q1_addon_monsters` (`army_*`, `dog_*`, `mg3_ordinary_attack`).
//!
//! Host-bound seams (trace/walk bodies, game.world sight publish, player
//! bodies) stay host events / actor-field words, exactly as in the sibling
//! live modules: `monster_enemy` / `monster_*` clocks on the actor, source
//! words (`enemy_range`, `enemy_visible`, `movedist`) via
//! `mg3_source_word`/`mg3_word`, vision via `host.visible`, and sounds /
//! frame advances via `host.emit`.

use crate::q1_addon_frames::{
    demodog_frame_table, final_frame, ghost_frame, oldnew_frame, orb_frame, szombie_frame, OwnedOp,
};
use crate::q1_addon_oldnew::{
    autogun_allowed, boss_phase, final_bullet_count, final_spike_count, final_spike_speed,
    FINAL_HEALTH, OLDNEW_HEALTH,
};
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_monster_frames::{monster_frame, MonsterOp};
use crate::q1_monster_runtime::{
    mg3_ai, mg3_attack_finished, mg3_check_attack, mg3_contents_damage, mg3_find_target, mg3_found,
    mg3_hunt_target, mg3_in_front, mg3_move_to_enemy, mg3_path_to_goal, mg3_range_category,
    mg3_sight_sound_live, mg3_source_word, mg3_update_run_knowledge, mg3_word, Mg3AttackOutcome,
    Mg3Navigation, RangeCategory,
};
use crate::q1_types::yaw_for;

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn num(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn set_num(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor
            .fields
            .insert(key.to_string(), format!("{}", f(value)));
    }
}

fn text(game: &Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn set_text(game: &mut Q1EntityServices, token: u64, key: &str, value: &str) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
    }
}

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
}

fn health(game: &Q1EntityServices, token: u64) -> f64 {
    game.host.health_of(token)
}

fn vlen(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn vnorm(a: [f64; 3]) -> [f64; 3] {
    let l = vlen(a);
    if l == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

/// Result of advancing one frame through a generated table.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameStep {
    pub current: String,
    pub next: String,
    pub frame_index: i32,
}

/// Advance `current` through `lookup`: set the actor frame, emit sound/ai/
/// action ops as host events, and return the next frame name.
pub fn step_frame(
    game: &mut Q1EntityServices,
    token: u64,
    current: &str,
    lookup: impl Fn(&str) -> Option<&'static crate::q1_monster_frames::MonsterFrameLine>,
) -> Option<FrameStep> {
    let line = lookup(current)?;
    let at = origin(game, token);
    if let Some(actor) = game.entity_mut(token) {
        actor.frame = line.frame;
    }
    for op in line.operations {
        match op {
            MonsterOp::Ai { mode, distance } => {
                emit(game, "ai", &format!("{mode}:{distance}"), Some(token), at)
            }
            MonsterOp::Sound { path, .. } => emit(game, "sound", path, Some(token), at),
            MonsterOp::Action(name) => emit(game, "frame-action", name, Some(token), at),
            MonsterOp::Solid => emit(game, "solid", "none", Some(token), at),
            MonsterOp::Lightstyle(p) => emit(game, "lightstyle", p, Some(token), at),
        }
    }
    Some(FrameStep {
        current: current.to_string(),
        next: line.next.to_string(),
        frame_index: line.frame,
    })
}

// ---- Mg3Monster (ai/controller.ts) ----

/// MG3 AI modes (`MonsterAi`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mg3AiMode {
    Stand,
    Walk,
    Turn,
    PainForward,
    Pain,
    Run,
    Charge,
    Face,
}

impl Mg3AiMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mg3AiMode::Stand => "stand",
            Mg3AiMode::Walk => "walk",
            Mg3AiMode::Turn => "turn",
            Mg3AiMode::PainForward => "painforward",
            Mg3AiMode::Pain => "pain",
            Mg3AiMode::Run => "run",
            Mg3AiMode::Charge => "charge",
            Mg3AiMode::Face => "face",
        }
    }
}

/// MG3 monster controller: species config plus the AI state machine.
/// State (`monster_*` clocks, enemy, sliding/lefty) lives on the actor;
/// this struct carries the spec (frames, flags) TS keeps on `this.spec`.
#[derive(Clone, Debug)]
pub struct Mg3Monster {
    pub token: u64,
    pub classname: String,
    pub stand_frame: &'static str,
    pub walk_frame: &'static str,
    pub run_frame: &'static str,
    pub missile_frame: Option<&'static str>,
    pub melee: bool,
    pub sight_sound: &'static str,
    pub current_frame: String,
    pub next_frame: String,
}

impl Mg3Monster {
    pub fn new(
        token: u64,
        classname: &str,
        stand: &'static str,
        walk: &'static str,
        run: &'static str,
        missile: Option<&'static str>,
        melee: bool,
        sight: &'static str,
    ) -> Self {
        Self {
            token,
            classname: classname.to_string(),
            stand_frame: stand,
            walk_frame: walk,
            run_frame: run,
            missile_frame: missile,
            melee,
            sight_sound: sight,
            current_frame: stand.to_string(),
            next_frame: stand.to_string(),
        }
    }

    pub fn attack_finished_reset(&mut self, game: &mut Q1EntityServices, seconds: f64) {
        let until = mg3_attack_finished(game.time, seconds);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_attack_finished = until;
            actor.monster_refired = false;
        }
    }

    /// `sightSound`: огре armagon / hell-knight corpse / enforcer ladder.
    pub fn sight_sound(&self, game: &Q1EntityServices) -> Option<String> {
        mg3_sight_sound_live(game, self.token, self.sight_sound)
    }

    /// `found(target)`: enemy acquire + sight publish + hunt.
    pub fn found(&mut self, game: &mut Q1EntityServices, target: u64) -> Result<(), String> {
        mg3_found(game, self.token, target)
    }

    /// `checkAttack`: trace + range + chance gates over `mg3_check_attack`.
    pub fn check_attack(&mut self, game: &mut Q1EntityServices) -> Mg3AttackOutcome {
        let enemy = game.entity(self.token).and_then(|e| e.monster_enemy);
        let Some(enemy) = enemy else {
            return Mg3AttackOutcome::None;
        };
        let range = mg3_range_category(game, self.token, Some(enemy));
        let trace_hit = game
            .host
            .visible(origin(game, self.token), origin(game, enemy));
        let crossed_water = false;
        let finished = game
            .entity(self.token)
            .map(|e| e.monster_attack_finished)
            .unwrap_or(0.0);
        let missile_present = self.missile_frame.is_some();
        let outcome = mg3_check_attack(
            range,
            self.melee,
            missile_present,
            finished,
            game.time,
            trace_hit,
            crossed_water,
            game.host.random(),
        );
        match outcome {
            Mg3AttackOutcome::Melee => {
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.attack_state = "melee".to_string();
                }
            }
            Mg3AttackOutcome::Missile => {
                if let Some(frame) = self.missile_frame {
                    self.play(game, frame);
                }
                self.attack_finished_reset(game, 2.0 * game.host.random());
            }
            Mg3AttackOutcome::None => {}
        }
        outcome
    }

    pub fn range_category(&self, game: &Q1EntityServices, target: Option<u64>) -> RangeCategory {
        mg3_range_category(game, self.token, target)
    }

    pub fn in_front(&self, game: &Q1EntityServices, target: u64) -> bool {
        mg3_in_front(game, self.token, target)
    }

    /// `findTarget`: sight-publish / checkClient admission over the kernel.
    pub fn find_target(&mut self, game: &mut Q1EntityServices) -> bool {
        mg3_find_target(game, self.token)
    }

    /// `checkContentsDamage`: lava/water tick; true when deadly.
    pub fn check_contents_damage(&mut self, game: &mut Q1EntityServices) -> Result<bool, String> {
        mg3_contents_damage(game, self.token)
    }

    /// `ai(mode, distance)`: stand/walk/turn/painforward dispatch.
    pub fn ai(
        &mut self,
        game: &mut Q1EntityServices,
        mode: Mg3AiMode,
        distance: f64,
    ) -> Result<(), String> {
        if self.check_contents_damage(game)? {
            return Ok(());
        }
        match mode {
            Mg3AiMode::Stand => {
                if self.find_target(game) {
                    return Ok(());
                }
                let pause = game
                    .entity(self.token)
                    .map(|e| e.monster_pause_until)
                    .unwrap_or(0.0);
                if game.time > pause {
                    self.play(game, self.walk_frame);
                }
                Ok(())
            }
            Mg3AiMode::Walk => {
                mg3_source_word(game, self.token, "movedist", distance);
                if self.find_target(game) {
                    return Ok(());
                }
                let goal = game
                    .entity(self.token)
                    .map(|e| e.monster_path.clone())
                    .unwrap_or_default();
                if !goal.is_empty() {
                    emit(
                        game,
                        "move-to-goal",
                        &goal,
                        Some(self.token),
                        origin(game, self.token),
                    );
                } else if let Some(world) = game.world_token {
                    emit(
                        game,
                        "move-to-goal",
                        &format!("{world}"),
                        Some(self.token),
                        origin(game, self.token),
                    );
                }
                Ok(())
            }
            Mg3AiMode::Turn => {
                if !self.find_target(game) {
                    emit(
                        game,
                        "change-yaw",
                        "",
                        Some(self.token),
                        origin(game, self.token),
                    );
                }
                Ok(())
            }
            Mg3AiMode::PainForward => {
                let yaw = game.entity(self.token).map(|e| e.ideal_yaw).unwrap_or(0.0);
                emit(
                    game,
                    "walk-move",
                    &format!("{}:{}", f(yaw), f(distance)),
                    Some(self.token),
                    origin(game, self.token),
                );
                Ok(())
            }
            _ => mg3_ai(game, self.token, mode.as_str(), distance),
        }
    }

    /// `huntTarget`: face the target and enter run.
    pub fn hunt_target(&mut self, game: &mut Q1EntityServices) -> Result<(), String> {
        mg3_hunt_target(game, self.token)
    }

    /// `updateRunKnowledge`: enemy_range / enemy_yaw source words.
    pub fn update_run_knowledge(&mut self, game: &mut Q1EntityServices) {
        mg3_update_run_knowledge(game, self.token)
    }

    /// `run(distance)`: enemy liveness, visibility search, sliding strafe.
    pub fn run(
        &mut self,
        game: &mut Q1EntityServices,
        distance: f64,
        nav: &mut Mg3Navigation,
    ) -> Result<(), String> {
        crate::q1_monster_runtime::mg3_run(game, self.token, distance, nav)
    }

    /// `pathToGoal(distance)`: horde/nav branch else straight run.
    pub fn path_to_goal(
        &mut self,
        game: &mut Q1EntityServices,
        distance: f64,
        nav: &mut Mg3Navigation,
    ) -> Result<i32, String> {
        let allow = num(game, self.token, "allowPathFind") != 0.0;
        if !allow {
            return Ok(mg3_move_to_enemy(game, self.token, distance));
        }
        let seen = mg3_word(game, self.token, "enemy_visible") != 0.0;
        let range = mg3_word(game, self.token, "enemy_range") as i32;
        let style = num(game, self.token, "combat_style") as i32;
        if !seen || (style == 2 && range > 1) || (style == 3 && range > 2) {
            let code = mg3_path_to_goal(game, self.token, distance, nav, false)?;
            if code == 1 {
                return Ok(code);
            }
        }
        Ok(mg3_move_to_enemy(game, self.token, distance))
    }

    /// Play a frame: resolve through the base table and record the step.
    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        self.current_frame = name.to_string();
        if let Some(step) = step_frame(game, self.token, name, monster_frame) {
            self.next_frame = step.next;
        } else {
            self.next_frame = name.to_string();
        }
    }
}

// ---- Q1FinalBoss (bosses/final.ts) ----

/// Final-boss state machine phases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalBossPhase {
    Dormant,
    Rise,
    Idle,
    Mg,
    Missile,
    Shock,
    Death,
    Done,
}

impl FinalBossPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            FinalBossPhase::Dormant => "dormant",
            FinalBossPhase::Rise => "rise",
            FinalBossPhase::Idle => "idle",
            FinalBossPhase::Mg => "mg",
            FinalBossPhase::Missile => "missile",
            FinalBossPhase::Shock => "shock",
            FinalBossPhase::Death => "death",
            FinalBossPhase::Done => "done",
        }
    }
}

/// Final-boss live class: spawn/awake/decide/pain/die over
/// `q1_addon_oldnew` kernels, frame stepping via `final_frame`.
#[derive(Clone, Debug)]
pub struct Q1FinalBoss {
    pub token: u64,
    pub phase: FinalBossPhase,
    pub frags: i32,
    pub wait: i32,
    pub immune: bool,
    pub current_frame: String,
    pub next_frame: String,
}

impl Q1FinalBoss {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            phase: FinalBossPhase::Dormant,
            frags: 0,
            wait: 0,
            immune: true,
            current_frame: "boss_final_idle1".to_string(),
            next_frame: "boss_final_idle1".to_string(),
        }
    }

    pub fn sync_from_actor(&mut self, game: &Q1EntityServices) {
        self.frags = num(game, self.token, "frags") as i32;
        self.wait = num(game, self.token, "wait") as i32;
        self.immune = num(game, self.token, "boss_immune") != 0.0;
    }

    pub fn sync_to_actor(&self, game: &mut Q1EntityServices) {
        set_num(game, self.token, "frags", self.frags as f64);
        set_num(game, self.token, "wait", self.wait as f64);
        set_num(
            game,
            self.token,
            "boss_immune",
            if self.immune { 1.0 } else { 0.0 },
        );
    }

    /// `spawn`: deathmatch removal, boss classname, immune, traits.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) -> Result<(), String> {
        if game.deathmatch != 0 {
            return game.remove(self.token);
        }
        if let Some(actor) = game.entity_mut(self.token) {
            actor.classname = "monster_boss".to_string();
            actor.model = "progs/boss.mdl".to_string();
            actor.movement_flags = 32;
            actor.max_health = FINAL_HEALTH as f64;
            actor.use_ = Some("mg3:final:boss_awake".to_string());
            actor.frame = 0;
        }
        self.phase = FinalBossPhase::Dormant;
        self.immune = true;
        self.sync_to_actor(game);
        emit(
            game,
            "combat-set-traits",
            "q1:monsters",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "monster-count",
            &format!("{}", game.entities.len()),
            Some(self.token),
            origin(game, self.token),
        );
        Ok(())
    }

    /// `awake(activator)`: slidebox/step, health, rise frame.
    pub fn awake(
        &mut self,
        game: &mut Q1EntityServices,
        activator: Option<u64>,
    ) -> Result<(), String> {
        let now = game.time;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.solid = "slidebox".to_string();
            actor.movement = "step".to_string();
            actor.damageable = true;
            actor.aimed_damage = true;
            actor.model = "progs/boss.mdl".to_string();
            actor.monster_enemy = activator;
            actor.die = Some("mg3:final:monster_die".to_string());
            actor.pain = Some("mg3:final:monster_pain".to_string());
            actor.use_ = Some("mg3:final:monster_use".to_string());
            actor.yaw_speed = 20.0;
            actor.bounds_min = [-128.0, -128.0, -24.0];
            actor.bounds_max = [128.0, 128.0, 256.0];
            actor.monster_attack_finished = f(now + 3.0);
        }
        self.phase = FinalBossPhase::Rise;
        self.play(game, "boss_final_rise1");
        emit(
            game,
            "combat-set-health",
            &format!("{}", FINAL_HEALTH),
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "lava-splash",
            "",
            Some(self.token),
            origin(game, self.token),
        );
        Ok(())
    }

    /// `boss_final_decide`: MG volley when waiting, else missile.
    pub fn decide(&self, roll: f64) -> &'static str {
        if self.wait > 0 && roll < 0.3 {
            "boss_final_mg1"
        } else {
            "boss_final_missile1"
        }
    }

    /// `bossFace`: re-pick enemy across players, face.
    pub fn face_enemy(&mut self, game: &mut Q1EntityServices) {
        let enemy = game.entity(self.token).and_then(|e| e.monster_enemy);
        let dead = enemy.map(|e| health(game, e) <= 0.0).unwrap_or(true);
        if dead || game.host.random() < 0.02 {
            let mut players: Vec<u64> = game
                .entities
                .iter()
                .map(|e| e.token)
                .filter(|t| game.host.is_player(*t))
                .collect();
            players.sort_unstable();
            let cur_slot = enemy
                .and_then(|e| game.entity(e))
                .map(|e| e.slot)
                .unwrap_or(0);
            let pick = players
                .iter()
                .copied()
                .find(|t| game.entity(*t).map(|e| e.slot) > Some(cur_slot))
                .or_else(|| players.first().copied());
            if let Some(actor) = game.entity_mut(self.token) {
                actor.monster_enemy = pick;
            }
        }
        emit(game, "face", "", Some(self.token), origin(game, self.token));
    }

    /// `pain`: frags ladder, immune window, shock frame.
    pub fn pain(
        &mut self,
        game: &mut Q1EntityServices,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        if let Some(actor) = game.entity_mut(self.token) {
            if attacker.is_some() && actor.monster_enemy.is_none() {
                actor.monster_enemy = attacker;
            }
        }
        let (attack_until, pain_until) = game
            .entity(self.token)
            .map(|e| (e.monster_attack_finished, e.monster_pain_finished))
            .unwrap_or((0.0, 0.0));
        if attack_until > game.time || pain_until > game.time || self.immune {
            return Ok(());
        }
        let mut event = "";
        if self.frags == 0 {
            event = "boss_final_shocka1";
            self.frags = 1;
        }
        let hp = health(game, self.token);
        let max_hp = game
            .entity(self.token)
            .map(|e| e.max_health)
            .unwrap_or(FINAL_HEALTH as f64);
        for (step, fraction, frame) in [
            (1, 0.83, "boss_final_shocka1"),
            (2, 0.66, "boss_final_shocka1"),
            (3, 0.5, "boss_final_shockb1"),
            (4, 0.33, "boss_final_shocka1"),
            (5, 0.16, "boss_final_shockb1"),
        ] {
            if self.frags == step && hp < f(f(max_hp * f(fraction))) {
                event = frame;
                self.frags += 1;
            }
        }
        if event.is_empty() {
            self.sync_to_actor(game);
            return Ok(());
        }
        self.immune = true;
        self.phase = FinalBossPhase::Shock;
        self.sync_to_actor(game);
        emit(
            game,
            "sound",
            "boss1/pain.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let now2 = game.time;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_pain_finished = f(now2 + 3.0);
        }
        self.play(game, event);
        Ok(())
    }

    /// `die`: counted death into the death frame.
    pub fn die(
        &mut self,
        game: &mut Q1EntityServices,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_enemy = attacker;
            actor.damageable = false;
            actor.touch = None;
            actor.movement_flags &= !3;
        }
        self.phase = FinalBossPhase::Death;
        emit(
            game,
            "monster-die",
            "",
            Some(self.token),
            origin(game, self.token),
        );
        self.play(game, "boss_final_death1");
        Ok(())
    }

    /// `upgrade`: wait ladder wave1/tele/wave2/wave3/spiral.
    pub fn upgrade(&mut self, game: &mut Q1EntityServices) {
        self.wait += 1;
        self.immune = self.wait == 3;
        let target = match self.wait {
            2 => text(game, self.token, "wave1"),
            3 => text(game, self.token, "tele_target"),
            4 => text(game, self.token, "wave2"),
            5 => text(game, self.token, "wave3"),
            _ => String::new(),
        };
        set_num(game, self.token, "wait", self.wait as f64);
        if !target.is_empty() {
            let original = game
                .entity(self.token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            if let Some(actor) = game.entity_mut(self.token) {
                actor.target = target;
            }
            let _ = game.use_targets(
                self.token,
                game.entity(self.token).and_then(|e| e.activator),
            );
            if let Some(actor) = game.entity_mut(self.token) {
                actor.target = original;
            }
        }
        self.sync_to_actor(game);
    }

    /// `mg7`: shell/nail ammo over skill, 5s readiness on skill.
    pub fn mg_ammo(&mut self, game: &mut Q1EntityServices) -> i32 {
        let shells = f(f((game.skill as f64 + 3.0) / 6.0) * 30.0) + game.host.random().floor();
        let shells = shells as i32;
        set_num(game, self.token, "ammo_shells", shells as f64);
        set_num(game, self.token, "ammo_nails", shells as f64);
        if game.skill > 0 {
            let now3 = game.time;
            if let Some(actor) = game.entity_mut(self.token) {
                actor.monster_attack_finished = f(now3 + 5.0);
            }
        }
        self.phase = FinalBossPhase::Mg;
        shells
    }

    /// `missile(offset)`: lavaball rocket or line spread on spawnflags&2.
    pub fn fire_missile(&mut self, game: &mut Q1EntityServices, offset: [f64; 3]) {
        self.phase = FinalBossPhase::Missile;
        self.immune = false;
        self.sync_to_actor(game);
        let at = origin(game, self.token);
        let spawnflags = game
            .entity(self.token)
            .map(|e| e.spawnflags as i64)
            .unwrap_or(0);
        if (spawnflags & 2) != 0 {
            let _ = game.host.random();
            self.blast_line(game, offset);
            return;
        }
        emit(
            game,
            "projectile",
            &format!(
                "lavaball:{}:{}:{}",
                f(offset[0]),
                f(offset[1]),
                f(offset[2])
            ),
            Some(self.token),
            at,
        );
        emit(game, "sound", "boss1/throw.wav", Some(self.token), at);
    }

    /// `blast(offset, spread, effect)`: spike fan over final kernels.
    pub fn blast(
        &mut self,
        game: &mut Q1EntityServices,
        offset: [f64; 3],
        spread: f64,
        effect: bool,
    ) {
        let speed = final_spike_speed(game.skill);
        let count = final_spike_count(game.host.random());
        let _ = (offset, spread, effect, speed, count);
        emit(
            game,
            "boss-blast",
            &format!("{count}:{speed}"),
            Some(self.token),
            origin(game, self.token),
        );
        self.face_enemy(game);
    }

    /// `line(offset)`: bullet line over `final_bullet_count`.
    pub fn blast_line(&mut self, game: &mut Q1EntityServices, offset: [f64; 3]) {
        let count = final_bullet_count(game.skill);
        emit(
            game,
            "boss-line",
            &format!("{count}:{}", f(offset[1])),
            Some(self.token),
            origin(game, self.token),
        );
        self.face_enemy(game);
    }

    /// Frame action dispatch for the final-boss table.
    pub fn frame_action(&mut self, game: &mut Q1EntityServices, name: &str) {
        if name.starts_with("boss_final_idle") {
            self.phase = FinalBossPhase::Idle;
            self.face_enemy(game);
            return;
        }
        if name.starts_with("boss_final_shock") {
            if name.ends_with("10") {
                self.upgrade(game);
            } else {
                emit(
                    game,
                    "pain-lightning",
                    "100",
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            return;
        }
        match name {
            "boss_final_mg7" => {
                self.mg_ammo(game);
            }
            "boss_final_mg8" => {
                let nails = num(game, self.token, "ammo_nails");
                let wide = (nails as i64) % 2 == 0;
                let spread = f(1.0 - f(f(nails) / num(game, self.token, "ammo_shells").max(1.0)));
                self.blast(game, [270.0, 60.0, 210.0], f(spread * spread), wide);
                if nails != 0.0 {
                    self.next_frame = "boss_final_mg8".to_string();
                }
                set_num(game, self.token, "ammo_nails", nails - 1.0);
            }
            "boss_final_missile1" => {
                self.immune = false;
                self.sync_to_actor(game);
                self.phase = FinalBossPhase::Missile;
                self.face_enemy(game);
            }
            "boss_final_missile10" => self.fire_missile(game, [200.0, 100.0, 60.0]),
            "boss_final_missile21" => self.fire_missile(game, [200.0, -100.0, 60.0]),
            _ => {
                if name.starts_with("boss_final_missile") || name.starts_with("boss_final_mg") {
                    self.face_enemy(game);
                }
            }
        }
    }

    /// Step one frame through `final_frame`.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let current = self.current_frame.clone();
        let step = step_frame(game, self.token, &current, final_frame)?;
        for op in final_op_names(&current) {
            self.frame_action(game, &op);
        }
        self.next_frame = step.next.clone();
        self.current_frame = step.next.clone();
        Some(step)
    }

    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        self.current_frame = name.to_string();
        if let Some(step) = step_frame(game, self.token, name, final_frame) {
            self.next_frame = step.next;
        }
    }
}

fn final_op_names(current: &str) -> Vec<String> {
    final_frame(current)
        .map(|l| {
            l.operations
                .iter()
                .filter_map(|op| match op {
                    MonsterOp::Action(n) => Some(n.to_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---- Q1Oldnew (bosses/oldnew.ts) ----

/// Old/new phase machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldnewPhase {
    Awakening,
    Phase1,
    Phase2,
    Phase3,
    Phase4,
    Dying,
}

impl OldnewPhase {
    pub fn code(self) -> i32 {
        match self {
            OldnewPhase::Awakening => 0,
            OldnewPhase::Phase1 => 1,
            OldnewPhase::Phase2 => 2,
            OldnewPhase::Phase3 => 3,
            OldnewPhase::Phase4 => 4,
            OldnewPhase::Dying => 4,
        }
    }
    pub fn from_code(code: i32) -> Self {
        match code {
            0 => OldnewPhase::Awakening,
            1 => OldnewPhase::Phase1,
            2 => OldnewPhase::Phase2,
            3 => OldnewPhase::Phase3,
            _ => OldnewPhase::Phase4,
        }
    }
}

/// Old/new live class: phase thresholds over `boss_phase`, autogun gate
/// over `autogun_allowed`, frame stepping via `oldnew_frame`.
#[derive(Clone, Debug)]
pub struct Q1Oldnew {
    pub token: u64,
    pub phase: OldnewPhase,
    pub cnt: i32,
    pub count: i32,
    pub immune: bool,
    pub current_frame: String,
    pub next_frame: String,
}

impl Q1Oldnew {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            phase: OldnewPhase::Awakening,
            cnt: 0,
            count: 0,
            immune: false,
            current_frame: "oldnew_idle1".to_string(),
            next_frame: "oldnew_idle1".to_string(),
        }
    }

    pub fn sync_from_actor(&mut self, game: &Q1EntityServices) {
        self.phase = OldnewPhase::from_code(num(game, self.token, "boss_phase") as i32);
        self.cnt = num(game, self.token, "cnt") as i32;
        self.count = num(game, self.token, "count") as i32;
        self.immune = num(game, self.token, "boss_immune") != 0.0;
    }

    pub fn sync_to_actor(&self, game: &mut Q1EntityServices) {
        set_num(game, self.token, "boss_phase", self.phase.code() as f64);
        set_num(game, self.token, "cnt", self.cnt as f64);
        set_num(game, self.token, "count", self.count as f64);
        set_num(
            game,
            self.token,
            "boss_immune",
            if self.immune { 1.0 } else { 0.0 },
        );
    }

    /// `spawn`: slidebox/step, 12000 health, stand delay.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) -> Result<(), String> {
        if game.deathmatch != 0 {
            return game.remove(self.token);
        }
        let narrow = game
            .entity(self.token)
            .map(|e| (e.spawnflags as i64 & 128) != 0)
            .unwrap_or(false);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.solid = "slidebox".to_string();
            actor.movement = "step".to_string();
            actor.model = "progs/oldone.mdl".to_string();
            actor.max_health = OLDNEW_HEALTH as f64;
            actor.damageable = true;
            actor.aimed_damage = true;
            actor.movement_flags = 32;
            actor.pain = Some("mg3:oldnew:monster_pain".to_string());
            actor.die = Some("mg3:oldnew:monster_die".to_string());
            actor.use_ = Some("mg3:oldnew:monster_use".to_string());
            actor.yaw_speed = 10.0;
            actor.ideal_yaw = actor.angles[1];
            actor.bounds_min = if narrow {
                [1.0, 1.0, -24.0]
            } else {
                [-128.0, -128.0, -24.0]
            };
            actor.bounds_max = if narrow {
                [1.0, 1.0, 0.0]
            } else {
                [128.0, 128.0, 256.0]
            };
            actor.monster_species = Some("oldone".to_string());
            actor.monster_mode = "stand".to_string();
        }
        self.phase = OldnewPhase::Awakening;
        self.sync_to_actor(game);
        emit(
            game,
            "combat-set-traits",
            "q1:monsters",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "combat-set-health",
            &format!("{}", OLDNEW_HEALTH),
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "monster-total",
            &format!("{}", game.entities.len()),
            Some(self.token),
            origin(game, self.token),
        );
        self.play(game, "oldnew_idle1");
        Ok(())
    }

    /// `wave(field)`: swap target, use targets, restore.
    pub fn wave(&mut self, game: &mut Q1EntityServices, field: &str) {
        let target = text(game, self.token, field);
        if target.is_empty() {
            return;
        }
        let prev = game
            .entity(self.token)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        if let Some(actor) = game.entity_mut(self.token) {
            actor.target = target;
        }
        let _ = game.use_targets(
            self.token,
            game.entity(self.token).and_then(|e| e.activator),
        );
        if let Some(actor) = game.entity_mut(self.token) {
            actor.target = prev;
        }
    }

    /// `pain`: phase ladder 0->1->2->3->4 with eye/wave spawns.
    pub fn pain(
        &mut self,
        game: &mut Q1EntityServices,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        if let Some(actor) = game.entity_mut(self.token) {
            if attacker.is_some() && actor.monster_enemy.is_none() {
                actor.monster_enemy = attacker;
            }
        }
        if self.immune {
            return Ok(());
        }
        let hp = health(game, self.token);
        let max_hp = game
            .entity(self.token)
            .map(|e| e.max_health)
            .unwrap_or(OLDNEW_HEALTH as f64);
        let cur = self.phase.code();
        let next = boss_phase(cur.max(1), hp, max_hp);
        let mut trigger = false;
        if cur == 0 {
            self.phase = OldnewPhase::Phase1;
            trigger = true;
        } else if next != cur {
            self.phase = OldnewPhase::from_code(next);
            trigger = true;
            if (cur, next) == (1, 2) {
                emit(
                    game,
                    "boss-wave",
                    "wave1",
                    Some(self.token),
                    origin(game, self.token),
                );
                self.wave(game, "wave1");
            } else {
                self.wave(game, "wave2");
            }
        }
        if !trigger {
            return Ok(());
        }
        self.immune = true;
        self.sync_to_actor(game);
        emit(
            game,
            "sound",
            "orb/orb_pain.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let now4 = game.time;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_pain_finished = f(now4 + 2.1);
        }
        self.play(game, "oldnew_thrash1");
        Ok(())
    }

    /// `attack`: chunk-manager / child spawn cycle over cnt.
    pub fn attack(&mut self, game: &mut Q1EntityServices) {
        if self.immune {
            return;
        }
        let phase = self.phase.code();
        if self.cnt % 3 != 0 {
            emit(
                game,
                "sphere-chunk",
                &format!("{}", if phase <= 3 { 1 } else { 2 }),
                Some(self.token),
                origin(game, self.token),
            );
        } else if phase == 0 {
            emit(
                game,
                "sphere-chunk",
                "1",
                Some(self.token),
                origin(game, self.token),
            );
        } else {
            let child = match phase {
                1 => {
                    if self.count == 0 {
                        "spammer"
                    } else if self.count == 1 {
                        "swiper"
                    } else {
                        ""
                    }
                }
                2 => {
                    if self.count == 0 {
                        "vortex"
                    } else if self.count == 1 {
                        "swiper"
                    } else if self.count == 2 {
                        "spammer"
                    } else {
                        ""
                    }
                }
                3 => {
                    if self.count == 0 {
                        "blaster"
                    } else if (1..=3).contains(&self.count) {
                        "swiper"
                    } else {
                        ""
                    }
                }
                _ => match self.count {
                    0 => "spammer",
                    1 => "eye",
                    2 => "swiper",
                    3 => "blaster",
                    _ => "",
                },
            };
            if !child.is_empty() {
                emit(
                    game,
                    "oldnew-child",
                    child,
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            self.count += 1;
            if self.count
                > match phase {
                    1 => 1,
                    2 => 2,
                    _ => 3,
                }
            {
                self.count = 0;
            }
        }
        self.cnt += 1;
        self.sync_to_actor(game);
    }

    /// `autoGun(side, offset, count)`: immune/skill gates over `autogun_allowed`.
    pub fn autogun(&mut self, game: &mut Q1EntityServices, side: f64, offset: f64, count: i32) {
        if self.immune || !autogun_allowed(count, self.phase.code(), game.skill) {
            return;
        }
        emit(
            game,
            "sound",
            "weapons/spike2.wav",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "autogun",
            &format!("{}:{}:{count}", f(side), f(offset)),
            Some(self.token),
            origin(game, self.token),
        );
    }

    /// `die`: counted-death guard, children cleanup, sphere finale.
    pub fn die(
        &mut self,
        game: &mut Q1EntityServices,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        if num(game, self.token, "boss_counted") != 0.0 {
            return Ok(());
        }
        set_num(game, self.token, "boss_counted", 1.0);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.damageable = false;
            actor.touch = None;
            actor.monster_enemy = attacker;
        }
        self.phase = OldnewPhase::Dying;
        self.immune = true;
        self.cnt = 0;
        self.sync_to_actor(game);
        emit(
            game,
            "frame",
            "oldnew_death1",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "oldnew-cleanup",
            "",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "sphere-manager",
            &format!("{}", if game.skill > 2 { self.phase.code() } else { 1 }),
            Some(self.token),
            origin(game, self.token),
        );
        self.credits(game);
        Ok(())
    }

    /// `oldnewCredits`: intermission text + travel start.
    pub fn credits(&mut self, game: &mut Q1EntityServices) {
        if let Some(world) = game.world_token {
            if let Some(actor) = game.entity_mut(world) {
                actor.fields.insert(
                    "addon.intermissiontext".to_string(),
                    "$map_dopa_endtext_final".to_string(),
                );
            }
        }
        emit(game, "travel", "start", None, [0.0, 0.0, 0.0]);
    }

    pub fn frame_action(&mut self, game: &mut Q1EntityServices, name: &str) {
        let short = name.strip_prefix("oldnew:").unwrap_or(name);
        match short {
            "oldnew_idle1" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "stand", 0.0);
            }
            "oldnew_walk1" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.immune = false;
                self.sync_to_actor(game);
            }
            "oldnew_walk2" => emit(game, "face", "", Some(self.token), origin(game, self.token)),
            "oldnew_walk14" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.attack(game);
            }
            "oldnew_walk21" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, 1.0, 0.05, 1);
            }
            "oldnew_walk22" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, 1.0, 0.0, 2);
            }
            "oldnew_walk23" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                emit(
                    game,
                    "spawn-szombie",
                    "",
                    Some(self.token),
                    origin(game, self.token),
                );
                self.autogun(game, 1.0, -0.05, 3);
            }
            "oldnew_walk24" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, 1.0, -0.1, 4);
            }
            "oldnew_walk25" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, 1.0, -0.15, 5);
            }
            "oldnew_walk36" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, -1.0, -0.05, 1);
            }
            "oldnew_walk37" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, -1.0, 0.0, 2);
            }
            "oldnew_walk38" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, -1.0, 0.05, 3);
            }
            "oldnew_walk39" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, -1.0, 0.1, 4);
            }
            "oldnew_walk40" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.autogun(game, -1.0, 0.15, 5);
            }
            "oldnew_walk45" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                emit(
                    game,
                    "spawn-szombie",
                    "",
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            "oldnew_thrash4" => emit(
                game,
                "pain-lightning",
                "100",
                Some(self.token),
                origin(game, self.token),
            ),
            "oldnew_thrash14" => {
                self.immune = true;
                self.sync_to_actor(game);
                emit(
                    game,
                    "sphere-manager",
                    &format!("{}", if game.skill > 2 { self.phase.code() } else { 1 }),
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            "oldnew_thrash15" => {
                self.immune = false;
                self.sync_to_actor(game);
            }
            "oldnew_death15" => {
                self.cnt += 1;
                self.sync_to_actor(game);
                if self.cnt != 3 {
                    self.next_frame = "oldnew_death1".to_string();
                }
            }
            "oldnew_death16" => emit(
                game,
                "lightstyle",
                "g",
                Some(self.token),
                origin(game, self.token),
            ),
            "oldnew_death17" => emit(
                game,
                "lightstyle",
                "c",
                Some(self.token),
                origin(game, self.token),
            ),
            "oldnew_death18" => emit(
                game,
                "lightstyle",
                "b",
                Some(self.token),
                origin(game, self.token),
            ),
            "oldnew_death19" => emit(
                game,
                "lightstyle",
                "a",
                Some(self.token),
                origin(game, self.token),
            ),
            "oldnew_death20" => emit(
                game,
                "finish",
                "",
                Some(self.token),
                origin(game, self.token),
            ),
            _ => {}
        }
    }

    /// Step one frame through `oldnew_frame`.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let current = self.current_frame.clone();
        let step = step_frame(game, self.token, &current, oldnew_frame)?;
        for op in oldnew_op_names(&current) {
            self.frame_action(game, &op);
        }
        self.next_frame = step.next.clone();
        self.current_frame = step.next.clone();
        Some(step)
    }

    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        self.current_frame = name.to_string();
        if let Some(step) = step_frame(game, self.token, name, oldnew_frame) {
            self.next_frame = step.next;
        }
    }
}

fn oldnew_op_names(current: &str) -> Vec<String> {
    oldnew_frame(current)
        .map(|l| {
            l.operations
                .iter()
                .filter_map(|op| match op {
                    MonsterOp::Action(n) => Some(n.to_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---- Q1Ghost (bosses/ghost.ts) ----

/// Ghost flight states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhostState {
    Standing,
    Running,
    Dying,
}

#[derive(Clone, Debug)]
pub struct Q1Ghost {
    pub token: u64,
    pub state: GhostState,
    pub current_frame: String,
    pub next_frame: String,
}

impl Q1Ghost {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            state: GhostState::Standing,
            current_frame: "ghost_stand1".to_string(),
            next_frame: "ghost_stand1".to_string(),
        }
    }

    /// `spawn`: health 10, death-frame roll, fly bounds, stand.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) {
        let roll = game.host.random() * 5.0;
        let death = crate::q1_addon_monsters::ghost_death(roll);
        if let Some(actor) = game.entity_mut(self.token) {
            actor
                .fields
                .insert("ghost.death".to_string(), death.to_string());
            if actor.wait == 0.0 {
                actor.wait = 128.0;
            }
            actor.max_health = 10.0;
            actor.solid = "slidebox".to_string();
            actor.model = "progs/player.mdl".to_string();
            actor.damageable = true;
            actor.aimed_damage = false;
            actor.path_end = Some("mg3:ghost:monster_stand".to_string());
            actor.touch = Some("mg3:ghost:touch".to_string());
            actor.die = Some("mg3:ghost:monster_die".to_string());
            actor.movement = "fly".to_string();
            actor.bounds_min = [-16.0, -16.0, -24.0];
            actor.bounds_max = [16.0, 16.0, 32.0];
            actor.dest1 = actor.origin;
            let wait = actor.wait;
            actor.dest2 = [actor.origin[0] + wait, actor.origin[1], actor.origin[2]];
        }
        set_num(
            game,
            self.token,
            "count",
            (game.host.random() * 5.0 + 0.5).floor() + 3.0,
        );
        emit(
            game,
            "health",
            "10",
            Some(self.token),
            origin(game, self.token),
        );
        self.state = GhostState::Standing;
        self.play(game, "ghost_stand1");
    }

    /// `die`: non-damageable, play the rolled death frame.
    pub fn die(&mut self, game: &mut Q1EntityServices) {
        if let Some(actor) = game.entity_mut(self.token) {
            actor.damageable = false;
            actor.touch = None;
        }
        self.state = GhostState::Dying;
        let death = text(game, self.token, "ghost.death");
        let name = if death.is_empty() {
            "ghost_diea1"
        } else {
            death.as_str()
        };
        self.play(game, name);
    }

    pub fn frame_action(&mut self, game: &mut Q1EntityServices, name: &str) {
        let short = name.strip_prefix("ghost:").unwrap_or(name);
        match short {
            "ghost_stand1" => {
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.velocity = [0.0, 0.0, 0.0];
                }
            }
            "ghost_stand5" => {
                let count = if let Some(actor) = game.entity_mut(self.token) {
                    actor.count -= 1.0;
                    actor.count
                } else {
                    -1.0
                };
                if count == 0.0 {
                    if let Some(actor) = game.entity_mut(self.token) {
                        let wait = actor.wait;
                        actor.dest2 = [actor.dest1[0] + wait, actor.dest1[1], actor.dest1[2]];
                    }
                    self.next_frame = "ghost_run1".to_string();
                    self.state = GhostState::Running;
                }
            }
            "ghost_run1" => {
                let (dest2, orig) = game
                    .entity(self.token)
                    .map(|e| (e.dest2, e.origin))
                    .unwrap_or(([0.0; 3], [0.0; 3]));
                let delta = [dest2[0] - orig[0], dest2[1] - orig[1], 0.0];
                let dir = vnorm(delta);
                let yaw = yaw_for(dir);
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.angles = [0.0, yaw, 0.0];
                    actor.velocity = [dir[0] * 150.0, dir[1] * 150.0, 0.0];
                }
            }
            "ghost_run6" => {
                set_num(
                    game,
                    self.token,
                    "count",
                    (game.host.random() * 5.0 + 0.5).floor() + 3.0,
                );
                self.state = GhostState::Standing;
            }
            "ghost_diea1" => {
                let water = game.entity(self.token).map(|e| e.water_level).unwrap_or(0);
                if water == 3 {
                    emit(
                        game,
                        "sound",
                        "player/h2odeath.wav",
                        Some(self.token),
                        origin(game, self.token),
                    );
                    emit(
                        game,
                        "death-bubbles",
                        "20",
                        Some(self.token),
                        origin(game, self.token),
                    );
                } else {
                    let path = format!(
                        "player/death{}.wav",
                        (game.host.random() * 4.0 + 1.5).floor() as i64
                    );
                    set_text(game, self.token, "noise", &path);
                    emit(
                        game,
                        "sound",
                        &path,
                        Some(self.token),
                        origin(game, self.token),
                    );
                }
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.velocity = [0.0, 0.0, 0.0];
                }
            }
            "ghost_diea11" => {
                emit(
                    game,
                    "teleport-fog",
                    "",
                    Some(self.token),
                    origin(game, self.token),
                );
                let _ = game.remove(self.token);
            }
            _ => {}
        }
    }

    /// `touch`: player touch kills the ghost.
    pub fn touch(&mut self, game: &mut Q1EntityServices, other: u64) {
        let _ = game.host.random();
        if health(game, other) == 0.0 || !game.host.is_player(other) {
            return;
        }
        let pain_until = game
            .entity(self.token)
            .map(|e| e.monster_pain_finished)
            .unwrap_or(0.0);
        if pain_until > game.time {
            return;
        }
        self.die(game);
    }

    /// Step one frame through `ghost_frame`.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let current = self.current_frame.clone();
        let ops: Vec<String> = ghost_frame(&current)
            .map(|l| {
                l.operations
                    .iter()
                    .filter_map(|op| match op {
                        MonsterOp::Action(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let step = step_frame(game, self.token, &current, ghost_frame)?;
        for op in ops {
            self.frame_action(game, &op);
        }
        self.next_frame = step.next.clone();
        self.current_frame = step.next.clone();
        Some(step)
    }

    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        self.current_frame = name.to_string();
        if let Some(step) = step_frame(game, self.token, name, ghost_frame) {
            self.next_frame = step.next;
        }
    }
}

// ---- Q1Orb (bosses/orb.ts) ----

/// Orb flight/attack states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbState {
    Standing,
    Walking,
    Side,
    Running,
    Fast,
    Pain,
    Death,
}

#[derive(Clone, Debug)]
pub struct Q1Orb {
    pub token: u64,
    pub state: OrbState,
    pub sliding: bool,
    pub current_frame: String,
    pub next_frame: String,
}

impl Q1Orb {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            state: OrbState::Standing,
            sliding: false,
            current_frame: "orb_stand1".to_string(),
            next_frame: "orb_stand1".to_string(),
        }
    }

    /// `spawn`: 300 health, pain/die hooks, combat style 1.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) {
        if let Some(actor) = game.entity_mut(self.token) {
            actor.max_health = 300.0;
            actor.pain = Some("mg3:orb:monster_pain".to_string());
            actor.die = Some("mg3:orb:monster_die".to_string());
            actor.path_end = Some("mg3:orb:monster_stand".to_string());
        }
        set_num(game, self.token, "combat_style", 1.0);
        emit(
            game,
            "combat-set-health",
            "300",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "combat-set-traits",
            "q1:monsters",
            Some(self.token),
            origin(game, self.token),
        );
        self.state = OrbState::Standing;
        self.play(game, "orb_stand1");
    }

    /// `pain`: retaliate + 200-scale gate, 8s window.
    pub fn pain(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>, damage: f64) {
        if let Some(actor) = game.entity_mut(self.token) {
            if attacker.is_some() && actor.monster_enemy.is_none() {
                actor.monster_enemy = attacker;
            }
        }
        let pain_until = game
            .entity(self.token)
            .map(|e| e.monster_pain_finished)
            .unwrap_or(0.0);
        if pain_until > game.time || game.host.random() * 200.0 > damage {
            return;
        }
        emit(
            game,
            "sound",
            "orb/orb_pain.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let now5 = game.time;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_pain_finished = f(now5 + 8.0);
        }
        self.state = OrbState::Pain;
        self.play(game, "orb_pain1");
    }

    /// `die`: counted death into orb_death1.
    pub fn die(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>) -> bool {
        if num(game, self.token, "boss_counted") != 0.0 {
            return false;
        }
        set_num(game, self.token, "boss_counted", 1.0);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_enemy = attacker;
            actor.damageable = false;
            actor.touch = None;
        }
        self.state = OrbState::Death;
        self.play(game, "orb_death1");
        true
    }

    /// `tryAttack`: orb ranged ladder (0:0.9, 1:0.6, 2:0.2) + side strafe.
    pub fn try_attack(&mut self, game: &mut Q1EntityServices) -> bool {
        let enemy = game.entity(self.token).and_then(|e| e.monster_enemy);
        let range = mg3_word(game, self.token, "enemy_range") as i32;
        let visible = mg3_word(game, self.token, "enemy_visible") != 0.0;
        let until = game
            .entity(self.token)
            .map(|e| e.monster_attack_finished)
            .unwrap_or(0.0);
        if game.time < until || !visible {
            return false;
        }
        if range == 3 {
            if self.sliding
                || game
                    .entity(self.token)
                    .map(|e| e.attack_state.clone() != "straight")
                    .unwrap_or(false)
            {
                self.sliding = false;
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.attack_state = "straight".to_string();
                }
                self.play(game, "orb_run1");
            }
            return false;
        }
        let Some(enemy) = enemy else { return false };
        if !game
            .host
            .visible(origin(game, self.token), origin(game, enemy))
        {
            if self.sliding {
                self.sliding = false;
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.attack_state = "straight".to_string();
                }
                self.play(game, "orb_run1");
            }
            return false;
        }
        let chance = match range {
            0 => 0.9,
            1 => 0.6,
            2 => 0.2,
            _ => 0.0,
        };
        if game.host.random() < chance {
            self.sliding = false;
            if let Some(actor) = game.entity_mut(self.token) {
                actor.attack_state = "missile".to_string();
            }
            return true;
        }
        if range == 2 {
            if self.sliding {
                self.sliding = false;
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.attack_state = "straight".to_string();
                }
                self.play(game, "orb_run1");
            }
        } else if !self.sliding {
            if let Some(actor) = game.entity_mut(self.token) {
                actor.attack_state = "straight".to_string();
            }
            self.sliding = true;
            self.state = OrbState::Side;
            self.play(game, "orb_side1");
        }
        false
    }

    fn idle_sound(&mut self, game: &mut Q1EntityServices) {
        let waitmin = num(game, self.token, "waitmin");
        if waitmin < game.time {
            let next = f(game.time + 15.0 + game.host.random() * 10.0);
            set_num(game, self.token, "waitmin", next);
            emit(
                game,
                "sound",
                "boss2/sight.wav",
                Some(self.token),
                origin(game, self.token),
            );
        }
    }

    /// `blast`: spike fan over `orb_spike_speed`/`orb_spike_count`.
    pub fn blast(&mut self, game: &mut Q1EntityServices) {
        let speed = crate::q1_addon_bosses::orb_spike_speed(game.skill);
        let count = crate::q1_addon_bosses::orb_spike_count(game.host.random());
        emit(
            game,
            "orb-blast",
            &format!("{count}:{speed}"),
            Some(self.token),
            origin(game, self.token),
        );
    }

    pub fn frame_action(&mut self, game: &mut Q1EntityServices, name: &str) {
        let short = name.strip_prefix("orb:").unwrap_or(name);
        match short {
            "orb_stand1" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "stand", 0.0);
            }
            "orb_walk1" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "walk", 8.0);
                self.idle_sound(game);
            }
            "orb_side1" | "orb_run1" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 16.0);
                self.idle_sound(game);
            }
            "orb_fast1" => {
                set_num(
                    game,
                    self.token,
                    "ammo_nails",
                    crate::q1_addon_bosses::orb_nails(game.host.random()) as f64,
                );
                emit(game, "face", "", Some(self.token), origin(game, self.token));
            }
            "orb_fast3" => {
                game.schedule(self.token, 0.3, "mg3:orb:orb_fast3");
                emit(game, "face", "", Some(self.token), origin(game, self.token));
            }
            "orb_fast4" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.blast(game);
                game.schedule(self.token, 0.2, "mg3:orb:orb_fast4");
                let nails = num(game, self.token, "ammo_nails") - 1.0;
                set_num(game, self.token, "ammo_nails", nails);
                if nails != 0.0 {
                    self.next_frame = "orb_fast2".to_string();
                }
            }
            "orb_fast5" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                let now6 = game.time;
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.monster_attack_finished = f(now6 + 2.0);
                    actor.attack_state = "straight".to_string();
                }
                let range = mg3_word(game, self.token, "enemy_range");
                let visible = mg3_word(game, self.token, "enemy_visible") != 0.0;
                self.sliding = range < 2.0 && visible;
                self.next_frame = if self.sliding {
                    "orb_side1".to_string()
                } else {
                    "orb_run1".to_string()
                };
            }
            "orb_pain1" => {
                set_num(game, self.token, "ammo_shells", 3.0);
                game.schedule(self.token, 0.2, "mg3:orb:orb_pain1");
            }
            "orb_pain2" => {
                emit(
                    game,
                    "pain-lightning",
                    "0",
                    Some(self.token),
                    origin(game, self.token),
                );
                game.schedule(self.token, 0.3, "mg3:orb:orb_pain2");
                let shells = num(game, self.token, "ammo_shells") - 1.0;
                set_num(game, self.token, "ammo_shells", shells);
                if shells != 0.0 {
                    self.next_frame = "orb_pain2".to_string();
                }
            }
            "orb_death1" => {
                let vel = [
                    -200.0 + 400.0 * game.host.random(),
                    -200.0 + 400.0 * game.host.random(),
                    150.0 + 150.0 * game.host.random(),
                ];
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.velocity = vel;
                    actor.ground = None;
                    actor.movement_flags &= !512;
                    actor.solid = "bbox".to_string();
                    actor.bounds_min = [0.0, 0.0, 0.0];
                    actor.bounds_max = [0.0, 0.0, 0.0];
                }
                emit(
                    game,
                    "sound",
                    "orb/orb_death.wav",
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            "orb_death3" => {
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.touch = Some("mg3:orb:death_touch".to_string());
                }
            }
            "orb_death4" => game.schedule(self.token, 9999.0, "mg3:orb:orb_death4"),
            _ => {}
        }
    }

    /// Step one frame through `orb_frame`.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let current = self.current_frame.clone();
        let ops: Vec<String> = orb_frame(&current)
            .map(|l| {
                l.operations
                    .iter()
                    .filter_map(|op| match op {
                        MonsterOp::Action(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let step = step_frame(game, self.token, &current, orb_frame)?;
        for op in ops {
            self.frame_action(game, &op);
        }
        self.next_frame = step.next.clone();
        self.current_frame = step.next.clone();
        Some(step)
    }

    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        self.current_frame = name.to_string();
        if let Some(step) = step_frame(game, self.token, name, orb_frame) {
            self.next_frame = step.next;
        }
    }
}

// ---- Q1ShubZombie (bosses/szombie.ts) ----

/// Shub-zombie rise/attack states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SzombieState {
    Rising,
    Waking,
    Active,
    Dying,
}

pub const SZOMBIE_HEALTH: f64 = 60.0;

#[derive(Clone, Debug)]
pub struct Q1ShubZombie {
    pub token: u64,
    pub state: SzombieState,
    pub in_pain: i32,
    pub current_frame: String,
    pub next_frame: String,
}

impl Q1ShubZombie {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            state: SzombieState::Rising,
            in_pain: 2,
            current_frame: "szombie_paine10".to_string(),
            next_frame: "szombie_paine11".to_string(),
        }
    }

    /// `spawn`: hp 60, rise at the owner origin, combat style 2, 2s delay.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) {
        let owner = game.entity(self.token).and_then(|e| e.owner);
        let at = owner.map(|o| origin(game, o)).unwrap_or([0.0, 0.0, 0.0]);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.classname = "monster_szombie".to_string();
            actor.max_health = SZOMBIE_HEALTH;
            actor.solid = "none".to_string();
            actor.movement = "step".to_string();
            actor.model = "progs/zombie.mdl".to_string();
            actor.origin = at;
            actor.damageable = true;
            actor.aimed_damage = true;
            actor.ideal_yaw = actor.angles[1];
            actor.movement_flags |= 32;
            if actor.yaw_speed == 0.0 {
                actor.yaw_speed = 20.0;
            }
            actor.bounds_min = [-16.0, -16.0, -24.0];
            actor.bounds_max = [16.0, 16.0, 32.0];
            actor.pain = Some("mg3:szombie:monster_pain".to_string());
            actor.die = Some("mg3:szombie:monster_die".to_string());
            actor.frame = 174;
        }
        set_num(game, self.token, "combat_style", 2.0);
        emit(game, "combat-set-health", "60", Some(self.token), at);
        emit(
            game,
            "combat-set-traits",
            "q1:monsters",
            Some(self.token),
            at,
        );
        emit(
            game,
            "monster-total",
            &format!("{}", game.entities.len()),
            Some(self.token),
            at,
        );
        let first_player = game
            .entities
            .iter()
            .map(|e| e.token)
            .find(|t| game.host.is_player(*t));
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_enemy = first_player;
        }
        self.state = SzombieState::Rising;
        self.current_frame = "szombie_paine10".to_string();
        self.next_frame = "szombie_paine11".to_string();
        game.schedule(self.token, 2.0, "mg3:szombie:monster_frame");
    }

    /// `play(name)`: zombie_ prefix maps to szombie_.
    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        let resolved = if let Some(rest) = name.strip_prefix("zombie_") {
            format!("szombie_{rest}")
        } else {
            name.to_string()
        };
        self.current_frame = resolved.clone();
        if let Some(step) = step_frame(game, self.token, &resolved, szombie_frame) {
            self.next_frame = step.next;
        }
    }

    /// `meleeAttack`: 0.3/0.6 thirds.
    pub fn melee_attack(&mut self, game: &mut Q1EntityServices) {
        let r = game.host.random();
        if r < 0.3 {
            self.play(game, "szombie_atta1");
        } else if r < 0.6 {
            self.play(game, "szombie_attb1");
        } else {
            self.play(game, "szombie_attc1");
        }
    }

    /// `die`: counted death, zombie gib sound + 3 gibs.
    pub fn die(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>) -> bool {
        if num(game, self.token, "boss_counted") != 0.0 {
            return false;
        }
        set_num(game, self.token, "boss_counted", 1.0);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_enemy = attacker;
            actor.damageable = false;
            actor.touch = None;
        }
        self.state = SzombieState::Dying;
        emit(
            game,
            "sound",
            "zombie/z_gib.wav",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "gibs",
            "gib1:gib2:gib3",
            Some(self.token),
            origin(game, self.token),
        );
        let _ = game.remove(self.token);
        true
    }

    /// `grenade(offset)`: 600-speed homing-ish throw, 2.5s fuse.
    pub fn grenade(&mut self, game: &mut Q1EntityServices, offset: [f64; 3]) {
        emit(
            game,
            "sound",
            "zombie/z_shot1.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let enemy = game.entity(self.token).and_then(|e| e.monster_enemy);
        let target = enemy.map(|e| origin(game, e)).unwrap_or([0.0, 0.0, 0.0]);
        let from = origin(game, self.token);
        let angles = game
            .entity(self.token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]);
        let basis = crate::q1_addon_ctf_live::basis_q1(angles);
        let muzzle = crate::q1_addon_bosses::szombie_grenade_muzzle(
            from,
            basis.forward,
            basis.right,
            basis.up,
            offset,
        );
        let velocity = crate::q1_addon_bosses::szombie_grenade_velocity(target, muzzle);
        let token = game.create("szombie_grenade", None, None);
        if let Some(actor) = game.entity_mut(token) {
            actor.classname = String::new();
            actor.owner = Some(self.token);
            actor.movement = "bounce".to_string();
            actor.solid = "bbox".to_string();
            actor.origin = muzzle;
            actor.velocity = velocity;
            actor.angular_velocity = [3000.0, 1000.0, 2000.0];
            actor.model = "progs/zom_gib.mdl".to_string();
            actor.touch = Some("mg3:szombie:grenade_touch".to_string());
            actor.bounds_min = [0.0, 0.0, 0.0];
            actor.bounds_max = [0.0, 0.0, 0.0];
        }
        game.schedule(token, 2.5, "SUB_Remove");
        emit(
            game,
            "grenade",
            &format!("{}:{}", f(velocity[0]), f(velocity[1])),
            Some(token),
            muzzle,
        );
    }

    pub fn frame_action(&mut self, game: &mut Q1EntityServices, name: &str) {
        let short = name.strip_prefix("szombie:").unwrap_or(name);
        match short {
            "szombie_stand1" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "stand", 0.0);
            }
            "szombie_walk1" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "walk", 0.0);
            }
            "szombie_walk2" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "walk", 2.0);
            }
            "szombie_walk3" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "walk", 3.0);
            }
            "szombie_walk5" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "walk", 1.0);
            }
            "szombie_walk19" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "walk", 0.0);
                if game.host.random() < 0.2 {
                    emit(
                        game,
                        "sound",
                        "zombie/z_idle.wav",
                        Some(self.token),
                        origin(game, self.token),
                    );
                }
            }
            "szombie_run1" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 1.0);
                self.state = SzombieState::Active;
                self.in_pain = 0;
            }
            "szombie_run2" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 1.0);
            }
            "szombie_run3" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 0.0);
            }
            "szombie_run5" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 2.0);
            }
            "szombie_run6" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 3.0);
            }
            "szombie_run7" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 4.0);
            }
            "szombie_run15" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 6.0);
            }
            "szombie_run16" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 7.0);
            }
            "szombie_run18" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 8.0);
                if game.host.random() < 0.2 {
                    emit(
                        game,
                        "sound",
                        "zombie/z_idle.wav",
                        Some(self.token),
                        origin(game, self.token),
                    );
                }
                if game.host.random() > 0.8 {
                    emit(
                        game,
                        "sound",
                        "zombie/z_idle1.wav",
                        Some(self.token),
                        origin(game, self.token),
                    );
                }
            }
            "szombie_atta1" => emit(game, "face", "", Some(self.token), origin(game, self.token)),
            "szombie_atta13" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.grenade(game, [-10.0, -22.0, 30.0]);
            }
            "szombie_attb14" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.grenade(game, [-10.0, -24.0, 29.0]);
            }
            "szombie_attc12" => {
                emit(game, "face", "", Some(self.token), origin(game, self.token));
                self.grenade(game, [-12.0, -19.0, 29.0]);
            }
            "szombie_paina1" => emit(
                game,
                "sound",
                "zombie/z_pain.wav",
                Some(self.token),
                origin(game, self.token),
            ),
            "szombie_painb1" => emit(
                game,
                "sound",
                "zombie/z_pain1.wav",
                Some(self.token),
                origin(game, self.token),
            ),
            "szombie_paina2" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "painforward", 3.0);
            }
            "szombie_paina3" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "painforward", 1.0);
            }
            "szombie_paina4" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "pain", 1.0);
            }
            "szombie_paina5" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "pain", 3.0);
            }
            "szombie_painb2" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "pain", 2.0);
            }
            "szombie_painb3" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "pain", 8.0);
            }
            "szombie_painb4" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "pain", 6.0);
            }
            "szombie_painb9" => emit(
                game,
                "sound",
                "zombie/z_fall.wav",
                Some(self.token),
                origin(game, self.token),
            ),
            "szombie_paine1" => {
                emit(
                    game,
                    "sound",
                    "zombie/z_pain.wav",
                    Some(self.token),
                    origin(game, self.token),
                );
                emit(
                    game,
                    "combat-set-health",
                    "60",
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            "szombie_paine3" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "pain", 5.0);
            }
            "szombie_paine10" => {
                emit(
                    game,
                    "sound",
                    "zombie/z_fall.wav",
                    Some(self.token),
                    origin(game, self.token),
                );
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.solid = "none".to_string();
                }
                game.link(self.token);
            }
            "szombie_paine11" => {
                let next_think = game.entity(self.token).map(|e| e.next_think).unwrap_or(0.0);
                game.schedule(
                    self.token,
                    crate::q1_addon_bosses::szombie_paine11_delay(next_think, game.time),
                    "mg3:szombie:monster_frame",
                );
                emit(
                    game,
                    "combat-set-health",
                    "60",
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            "szombie_paine12" => {
                emit(
                    game,
                    "combat-set-health",
                    "60",
                    Some(self.token),
                    origin(game, self.token),
                );
                emit(
                    game,
                    "sound",
                    "zombie/z_idle.wav",
                    Some(self.token),
                    origin(game, self.token),
                );
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.solid = "slidebox".to_string();
                }
                emit(
                    game,
                    "walk-move",
                    "0:0",
                    Some(self.token),
                    origin(game, self.token),
                );
                let walk_ok = num(game, self.token, "walk_blocked") == 0.0;
                let (solid, retry) = crate::q1_addon_bosses::szombie_paine12_outcome(walk_ok);
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.solid = solid.to_string();
                }
                if let Some(frame) = retry {
                    self.next_frame = frame.to_string();
                } else {
                    self.state = SzombieState::Active;
                }
                game.link(self.token);
            }
            "szombie_paine25" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "painforward", 5.0);
            }
            _ => {}
        }
    }

    /// Step one frame through `szombie_frame`.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let current = self.current_frame.clone();
        let ops: Vec<String> = szombie_frame(&current)
            .map(|l| {
                l.operations
                    .iter()
                    .filter_map(|op| match op {
                        MonsterOp::Action(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let step = step_frame(game, self.token, &current, szombie_frame)?;
        for op in ops {
            self.frame_action(game, &op);
        }
        self.next_frame = step.next.clone();
        self.current_frame = step.next.clone();
        Some(step)
    }
}

// ---- Q1Demodog (monsters/demodog.ts) ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemodogState {
    Active,
    Leaping,
    Dying,
}

#[derive(Clone, Debug)]
pub struct Q1Demodog {
    pub token: u64,
    pub state: DemodogState,
    pub current_frame: String,
    pub next_frame: String,
}

impl Q1Demodog {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            state: DemodogState::Active,
            current_frame: "demodog_stand1".to_string(),
            next_frame: "demodog_stand1".to_string(),
        }
    }

    /// `spawn`: dog classname, aflag, explosive model, style 2.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) -> Result<(), String> {
        if let Some(actor) = game.entity_mut(self.token) {
            actor.classname = "monster_dog".to_string();
            actor.wait = 0.0;
            actor.max_health = crate::q1_addon_monsters::DEMODOG_HEALTH;
            actor.pain = Some("mg3:demodog:monster_pain".to_string());
            actor.die = Some("mg3:demodog:monster_die".to_string());
            actor.path_end = Some("mg3:demodog:monster_stand".to_string());
        }
        set_num(game, self.token, "aflag", 1.0);
        set_text(game, self.token, "allowPathFind", "1");
        set_text(game, self.token, "combat_style", "2");
        crate::q1_addon_boss_runtime::init_mg3_monster(
            game,
            self.token,
            "progs/dog_explosive.mdl",
            1,
            2,
            "mg3:demodog",
        );
        emit(
            game,
            "combat-set-health",
            "25",
            Some(self.token),
            origin(game, self.token),
        );
        self.state = DemodogState::Active;
        self.play(game, "demodog_stand1");
        Ok(())
    }

    /// `tryAttack`: melee at range 0, else the 80..150 leap band.
    pub fn try_attack(&mut self, game: &mut Q1EntityServices) -> bool {
        let enemy = game.entity(self.token).and_then(|e| e.monster_enemy);
        let Some(enemy) = enemy else { return false };
        let range = mg3_word(game, self.token, "enemy_range") as i32;
        let dist2d = {
            let a = origin(game, self.token);
            let b = origin(game, enemy);
            ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
        };
        match crate::q1_addon_monsters::demodog_try_attack(range, dist2d) {
            Some("melee") => {
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.attack_state = "melee".to_string();
                }
                true
            }
            Some(_) => {
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.attack_state = "missile".to_string();
                }
                true
            }
            None => false,
        }
    }

    /// `meleeAttack`: demodog_atta1.
    pub fn melee_attack(&mut self, game: &mut Q1EntityServices) {
        self.play(game, "demodog_atta1");
    }

    /// `pain`: retaliate + pain sound + 50/50 pain frame.
    pub fn pain(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>) {
        if let Some(actor) = game.entity_mut(self.token) {
            if attacker.is_some() && actor.monster_enemy.is_none() {
                actor.monster_enemy = attacker;
            }
        }
        emit(
            game,
            "sound",
            "dog/dpain1.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let frame = if game.host.random() > 0.5 {
            "demodog_pain1"
        } else {
            "demodog_painb1"
        };
        self.play(game, frame);
    }

    /// `die`: counted death, -50 health, tripwire grenades + gibs.
    pub fn die(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>) -> bool {
        if num(game, self.token, "boss_counted") != 0.0 {
            return false;
        }
        set_num(game, self.token, "boss_counted", 1.0);
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_enemy = attacker;
            actor.damageable = false;
            actor.touch = None;
        }
        self.state = DemodogState::Dying;
        emit(
            game,
            "combat-set-health",
            "-50",
            Some(self.token),
            origin(game, self.token),
        );
        self.grenade(game, false);
        self.grenade(game, false);
        self.grenade(game, false);
        if game.skill > 2 && game.host.random() > 0.7 {
            self.grenade(game, true);
        }
        emit(
            game,
            "sound",
            "player/udeath.wav",
            Some(self.token),
            origin(game, self.token),
        );
        emit(
            game,
            "gibs",
            "gib3:gib3:gib3:h_dog",
            Some(self.token),
            origin(game, self.token),
        );
        true
    }

    /// `grenade(vertical)`: 60-damage timed grenade.
    pub fn grenade(&mut self, game: &mut Q1EntityServices, vertical: bool) {
        let r1 = game.host.random() * 2.0 - 1.0;
        let r2 = game.host.random() * 2.0 - 1.0;
        let r3 = game.host.random();
        let mut velocity = [
            100.0 * r1 * 1.5,
            100.0 * r2 * 1.5,
            (200.0 + 100.0 * r3) * 1.5,
        ];
        if vertical {
            velocity = [0.0, 0.0, velocity[2]];
        }
        emit(
            game,
            "sound",
            "weapons/grenade.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let at = origin(game, self.token);
        let token = game.create("grenade", None, None);
        if let Some(actor) = game.entity_mut(token) {
            actor.owner = Some(self.token);
            actor.movement = "bounce".to_string();
            actor.solid = "bbox".to_string();
            actor.damage = 60.0;
            actor.model = "progs/grenade.mdl".to_string();
            actor.angular_velocity = [300.0, 300.0, 300.0];
            actor.origin = at;
            actor.velocity = velocity;
            actor.touch = Some("mg3:demodog:grenade_touch".to_string());
        }
        game.schedule(token, 2.5 + 0.25 * r1, "mg3:demodog:grenade_explode");
        emit(
            game,
            "grenade",
            &format!("{}:{}", f(velocity[0]), f(velocity[1])),
            Some(token),
            at,
        );
    }

    /// `jumpTouch`: fast airborne bite; grounded reset to run.
    pub fn jump_touch(&mut self, game: &mut Q1EntityServices, other: u64) -> Result<(), String> {
        if health(game, self.token) <= 0.0 {
            return Ok(());
        }
        let until = game
            .entity(self.token)
            .map(|e| e.monster_attack_finished)
            .unwrap_or(0.0);
        let speed = game
            .entity(self.token)
            .map(|e| vlen(e.velocity))
            .unwrap_or(0.0);
        if game.entity(other).map(|e| e.damageable).unwrap_or(false)
            && until < game.time
            && speed > 300.0
        {
            let dmg = 10.0 + 10.0 * game.host.random();
            game.damage(other, self.token, Some(self.token), dmg, "dog_jump")?;
            let now7 = game.time;
            if let Some(actor) = game.entity_mut(self.token) {
                actor.monster_attack_finished = f(now7 + 0.5);
            }
        }
        let grounded = (game
            .entity(self.token)
            .map(|e| e.movement_flags)
            .unwrap_or(0)
            & 512)
            != 0;
        if !grounded {
            if let Some(actor) = game.entity_mut(self.token) {
                actor.touch = None;
            }
            self.next_frame = "demodog_leap1".to_string();
            game.schedule(self.token, 0.1, "mg3:demodog:demodog_leap1");
            return Ok(());
        }
        if let Some(actor) = game.entity_mut(self.token) {
            actor.wait = 0.0;
            actor.touch = None;
        }
        self.next_frame = "demodog_run1".to_string();
        self.state = DemodogState::Active;
        game.schedule(self.token, 0.1, "mg3:demodog:demodog_run1");
        Ok(())
    }

    fn demodog_op_names(current: &str) -> Vec<String> {
        demodog_frame_table()
            .into_iter()
            .find(|(n, _)| n == current)
            .map(|(_, f)| {
                f.operations
                    .iter()
                    .filter_map(|op| match op {
                        OwnedOp::Action { name } => Some(name.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Step one frame through the demodog table.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let table = demodog_frame_table();
        let (frame_index, next) = table
            .iter()
            .find(|(n, _)| n == &self.current_frame)
            .map(|(_, f)| (f.frame, f.next.clone()))?;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.frame = frame_index;
        }
        let ops: Vec<String> = Self::demodog_op_names(&self.current_frame);
        for op in ops {
            self.demodog_action(game, &op);
        }
        self.current_frame = next.clone();
        self.next_frame = next;
        Some(FrameStep {
            current: self.current_frame.clone(),
            next: self.next_frame.clone(),
            frame_index,
        })
    }

    fn demodog_action(&mut self, game: &mut Q1EntityServices, name: &str) {
        match name {
            "demodog_bite" => {
                let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "charge", 10.0);
                emit(
                    game,
                    "melee",
                    "100:8:3",
                    Some(self.token),
                    origin(game, self.token),
                );
            }
            "demodog_jump" => {
                let at = origin(game, self.token);
                if let Some(actor) = game.entity_mut(self.token) {
                    actor.touch = Some("mg3:demodog:jump_touch".to_string());
                    actor.movement_flags &= !512;
                    actor.origin = [at[0], at[1], at[2] + 1.0];
                    actor.velocity = [300.0, 0.0, 200.0];
                    actor.ground = None;
                }
                self.state = DemodogState::Leaping;
            }
            _ => {
                if name.starts_with("demodog_") {
                    let _ = crate::q1_monster_runtime::mg3_ai(game, self.token, "run", 1.0);
                }
            }
        }
    }

    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        self.current_frame = name.to_string();
        if let Some(actor) = game.entity_mut(self.token) {
            let _ = actor;
        }
    }
}

// ---- Q1OrdinaryMonster (monsters/ordinary/*.ts) ----

/// Ordinary-monster live class: species-dispatched overrides over the
/// `q1_addon_monsters` kernels (`army_*`, `dog_*`, `mg3_ordinary_attack`,
/// `nightmare_*`, `rocket_ogre_frame`) with base-table frame stepping.
#[derive(Clone, Debug)]
pub struct Q1OrdinaryMonster {
    pub token: u64,
    pub species: String,
    pub program: String,
    pub current_frame: String,
    pub next_frame: String,
    pub counted_death: bool,
}

impl Q1OrdinaryMonster {
    pub fn new(token: u64, species: &str, program: &str, stand: &'static str) -> Self {
        Self {
            token,
            species: species.to_string(),
            program: program.to_string(),
            current_frame: stand.to_string(),
            next_frame: stand.to_string(),
            counted_death: false,
        }
    }

    pub fn spec_model(&self) -> &'static str {
        match self.species.as_str() {
            "army" => "soldier",
            "dog" => "dog",
            "zombie" => "zombie",
            "ogre" => "ogre",
            "demon" => "demon",
            "shambler" => "shambler",
            "wizard" => "wizard",
            "enforcer" => "enforcer",
            _ => "ogre",
        }
    }

    /// `spawnOrdinary`: crucified/hang zombie, style fields, monster init.
    pub fn spawn(&mut self, game: &mut Q1EntityServices) -> Result<(), String> {
        let flags = game
            .entity(self.token)
            .map(|e| e.spawnflags as i64)
            .unwrap_or(0);
        if self.species == "zombie"
            && (((flags & 1) != 0) || (self.program == "mg3" && (flags & 8388608) != 0))
        {
            if let Some(actor) = game.entity_mut(self.token) {
                actor.solid = "slidebox".to_string();
                actor.movement = "none".to_string();
                actor.model = "progs/zombie.mdl".to_string();
                actor.bounds_min = [-16.0, -16.0, -24.0];
                actor.bounds_max = [16.0, 16.0, 40.0];
            }
            game.link(self.token);
            let frame = if self.program == "mg3" && (flags & 8388608) != 0 {
                "zombie_hang1"
            } else {
                "zombie_cruc1"
            };
            self.play(game, frame);
            return Ok(());
        }
        if self.species == "fish" {
            if let Some(actor) = game.entity_mut(self.token) {
                actor.spawnflags += 16384.0;
            }
        }
        if self.species != "wizard" && self.species != "fish" {
            set_text(game, self.token, "allowPathFind", "1");
        }
        let style = match self.species.as_str() {
            "knight" | "demon" | "tarbaby" | "fish" | "dog" => 2.0,
            "ogre" | "hellknight" | "shambler" => 3.0,
            _ => 1.0,
        };
        set_num(game, self.token, "combat_style", style);
        if let Some(actor) = game.entity_mut(self.token) {
            if actor.pain.is_none() {
                actor.pain = Some(format!("{}:ordinary:monster_pain", self.program));
            }
            if actor.die.is_none() {
                actor.die = Some(format!("{}:ordinary:monster_die", self.program));
            }
            actor.path_end = Some(format!("{}:ordinary:monster_stand", self.program));
        }
        emit(
            game,
            "combat-set-health",
            &format!(
                "{}",
                game.entity(self.token).map(|e| e.max_health).unwrap_or(0.0)
            ),
            Some(self.token),
            origin(game, self.token),
        );
        Ok(())
    }

    /// `pain`: chthon/army/dog/enforcer/rocket overrides else base pain.
    pub fn pain(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>, damage: f64) {
        if self.species == "chthon" {
            emit(
                game,
                "chthon-pain",
                &format!("{}", f(damage)),
                Some(self.token),
                origin(game, self.token),
            );
            return;
        }
        if self.species == "army" {
            crate::q1_addon_monsters::army_pain(
                game,
                self.token,
                attacker,
                damage,
                self.program == "mg3",
            );
            return;
        }
        if self.species == "dog" {
            crate::q1_addon_monsters::dog_pain(game, self.token, attacker);
            return;
        }
        if self.species == "enforcer" && self.program == "mg3" {
            if let Some(actor) = game.entity_mut(self.token) {
                if attacker.is_some() && actor.monster_enemy.is_none() {
                    actor.monster_enemy = attacker;
                }
            }
            let until = game
                .entity(self.token)
                .map(|e| e.monster_pain_finished)
                .unwrap_or(0.0);
            if until > game.time || (game.skill > 2 && game.host.random() * 200.0 > damage) {
                return;
            }
            let r = game.host.random();
            emit(
                game,
                "sound",
                if r < 0.5 {
                    "enforcer/pain1.wav"
                } else {
                    "enforcer/pain2.wav"
                },
                Some(self.token),
                origin(game, self.token),
            );
            let now8 = game.time;
            if let Some(actor) = game.entity_mut(self.token) {
                actor.monster_pain_finished = f(now8 + if r < 0.7 { 1.0 } else { 2.0 });
            }
            let frame = if r < 0.2 {
                "enf_paina1"
            } else if r < 0.4 {
                "enf_painb1"
            } else if r < 0.7 {
                "enf_painc1"
            } else {
                "enf_paind1"
            };
            self.play(game, frame);
            return;
        }
        if self.spec_model() != "ogre_rocket" {
            emit(
                game,
                "monster-pain",
                &format!("{}", f(damage)),
                Some(self.token),
                origin(game, self.token),
            );
            return;
        }
        let flags = game
            .entity(self.token)
            .map(|e| e.movement_flags)
            .unwrap_or(0);
        if (flags & 32) != 0 {
            if let Some(actor) = game.entity_mut(self.token) {
                if attacker.is_some() && actor.monster_enemy.is_none() {
                    actor.monster_enemy = attacker;
                }
            }
        }
        let until = game
            .entity(self.token)
            .map(|e| e.monster_pain_finished)
            .unwrap_or(0.0);
        if until > game.time || game.host.random() * 200.0 > damage {
            return;
        }
        emit(
            game,
            "sound",
            "armagon/pain.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let r = game.host.random();
        let now9 = game.time;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_pain_finished = f(now9 + if r < 0.75 { 3.0 } else { 4.0 });
        }
        let frame = if r < 0.25 {
            "ogre_pain1"
        } else if r < 0.5 {
            "ogre_painb1"
        } else if r < 0.75 {
            "ogre_painc1"
        } else if r < 0.88 {
            "ogre_paind1"
        } else {
            "ogre_paine1"
        };
        self.play(game, frame);
    }

    /// `die`: chthon/rocket overrides else base death.
    pub fn die(&mut self, game: &mut Q1EntityServices, attacker: Option<u64>) -> bool {
        if self.species == "chthon" {
            if let Some(actor) = game.entity_mut(self.token) {
                actor.monster_enemy = attacker;
                actor.damageable = false;
                actor.touch = None;
            }
            self.play(game, "boss_death1");
            return true;
        }
        if self.spec_model() != "ogre_rocket" || health(game, self.token) >= -80.0 {
            emit(
                game,
                "monster-die",
                "",
                Some(self.token),
                origin(game, self.token),
            );
            return true;
        }
        if self.counted_death {
            return false;
        }
        self.counted_death = true;
        if let Some(actor) = game.entity_mut(self.token) {
            actor.monster_enemy = attacker;
            actor.damageable = false;
            actor.touch = None;
        }
        emit(
            game,
            "sound",
            "armagon/sight2.wav",
            Some(self.token),
            origin(game, self.token),
        );
        let frame = if game.host.random() < 0.5 {
            "ogre_die1"
        } else {
            "ogre_bdie1"
        };
        self.play(game, frame);
        true
    }

    /// `use`: mg1/dopa require a player; mg3 checks stealth before wake.
    pub fn use_monster(&mut self, game: &mut Q1EntityServices, activator: Option<u64>) -> bool {
        if matches!(self.program.as_str(), "dopa" | "mg1") {
            return activator.map(|a| game.host.is_player(a)).unwrap_or(false);
        }
        let observed = activator.filter(|a| game.host.is_player(*a));
        if let Some(obs) = observed {
            if num(game, obs, "invisible") != 0.0 || text(game, obs, "notarget") == "1" {
                return false;
            }
        }
        emit(
            game,
            "monster-use",
            "",
            Some(self.token),
            origin(game, self.token),
        );
        true
    }

    /// `tryAttack`: MG3 ordinary ladder over `mg3_ordinary_attack`.
    pub fn try_attack(&mut self, game: &mut Q1EntityServices) -> bool {
        crate::q1_addon_monsters::mg3_ordinary_attack(game, self.token)
    }

    /// `play(name)`: zombie_missile -> melee; rocket-ogre frame hook.
    pub fn play(&mut self, game: &mut Q1EntityServices, name: &str) {
        if name == "zombie_missile" {
            self.melee_attack(game);
            return;
        }
        self.current_frame = name.to_string();
        if let Some(step) = step_frame(game, self.token, name, monster_frame) {
            self.next_frame = step.next;
        }
        if self.spec_model() == "ogre_rocket" && name != "ogre_stand5" {
            crate::q1_addon_monsters::rocket_ogre_frame(game, self.token, name);
        }
    }

    /// `meleeAttack`: dog / zombie thirds else base melee.
    pub fn melee_attack(&mut self, game: &mut Q1EntityServices) {
        if self.species == "dog" {
            self.play(game, "dog_atta1");
            return;
        }
        if self.species != "zombie" {
            emit(
                game,
                "melee-attack",
                "",
                Some(self.token),
                origin(game, self.token),
            );
            return;
        }
        let r = game.host.random();
        if r < 0.3 {
            self.play(game, "zombie_atta1");
        } else if r < 0.6 {
            self.play(game, "zombie_attb1");
        } else {
            self.play(game, "zombie_attc1");
        }
    }

    /// Step one frame through the base table.
    pub fn step(&mut self, game: &mut Q1EntityServices) -> Option<FrameStep> {
        let current = self.current_frame.clone();
        let ops: Vec<String> = monster_frame(&current)
            .map(|l| {
                l.operations
                    .iter()
                    .filter_map(|op| match op {
                        MonsterOp::Action(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let step = step_frame(game, self.token, &current, monster_frame)?;
        for op in ops {
            if op == "army_fire" {
                crate::q1_addon_monsters::army_fire(game, self.token);
            } else if op == "army_refire" {
                crate::q1_addon_monsters::army_refire(game, self.token);
            }
        }
        self.next_frame = step.next.clone();
        self.current_frame = step.next.clone();
        Some(step)
    }
}

// ---- Q1CtfSession (ctf session class surface) ----

/// CTF session class: composition over the existing `Q1Ctf` runtime and
/// the `q1_addon_ctf_live` helpers (teams, runes, flags, observer,
/// status). State lives in `ctf.team` fields plus the `Q1Ctf` lifecycle
/// flags (`teamplay`, `start_map`, `native_grapple_enabled`); observer
/// state is the `Q1CtfServices` trait object the caller supplies.
#[derive(Clone, Debug)]
pub struct Q1CtfSession {
    pub teamplay: i32,
    pub start_map: bool,
    pub native_grapple_enabled: bool,
}

impl Q1CtfSession {
    pub fn new(teamplay: i32, start_map: bool, native_grapple_enabled: bool) -> Self {
        Self {
            teamplay,
            start_map,
            native_grapple_enabled,
        }
    }

    /// View as the existing runtime struct for delegated lifecycle calls.
    pub fn as_runtime(&self) -> crate::q1_addon_ctf_runtime::Q1Ctf {
        crate::q1_addon_ctf_runtime::Q1Ctf {
            teamplay: self.teamplay,
            start_map: self.start_map,
            native_grapple_enabled: self.native_grapple_enabled,
            grapple: None,
            shared_grapple: None,
        }
    }

    /// `CtfState::team`: live team word.
    pub fn team_of(&self, game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
        crate::q1_addon_ctf_live::live_team(game, actor)
    }

    pub fn set_team(&self, game: &mut Q1EntityServices, actor: u64, team: &str) {
        crate::q1_addon_ctf_live::live_set_team(game, actor, team);
    }

    /// `CtfState::lastTeam` via the `ctf.lastteam` word.
    pub fn last_team(
        &self,
        ctx: &crate::q1_addon_context::Q1AddonContext,
        actor: u64,
    ) -> Option<&'static str> {
        crate::q1_addon_ctf_live::live_last_team(ctx, actor)
    }

    /// `CtfState::flag(team)`.
    pub fn home_flag(&self, game: &Q1EntityServices, team: &str) -> Option<u64> {
        crate::q1_addon_ctf_live::home_flag(game, team)
    }

    /// `CtfState::carried(actor)`.
    pub fn carried_flag(&self, game: &Q1EntityServices, actor: u64) -> Option<u64> {
        crate::q1_addon_ctf_live::carried_flag(game, actor)
    }

    /// `CtfState::rune(actor)`.
    pub fn rune_of(&self, game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
        crate::q1_addon_ctf_live::rune_of(game, actor)
    }

    /// `CtfState::update`: flag bits over the two homes.
    pub fn status_flags(&self, game: &Q1EntityServices) -> i32 {
        crate::q1_addon_ctf_live::status_flags(game)
    }

    /// `CtfState::update` rune bits.
    pub fn status_rune_bits(&self, rune: Option<&str>) -> i32 {
        crate::q1_addon_ctf_live::status_rune_bits(rune)
    }

    /// Observer composition gate: 100..=104 set observer (103 clears).
    pub fn observer_impulse(
        &self,
        services: &dyn crate::q1_addon_ctf_runtime::Q1CtfServices,
        actor: u64,
    ) -> bool {
        self.as_runtime().observer_impulse(services, actor)
    }

    /// `spawnPlayer` admission (arsenal, words, team balance).
    pub fn spawn_player(
        &mut self,
        ctx: &mut crate::q1_addon_context::Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn crate::q1_addon_ctf_runtime::Q1CtfServices,
        actor: u64,
        first_admission: bool,
    ) -> Result<(), String> {
        let mut runtime = self.as_runtime();
        runtime.spawn_player(ctx, game, services, actor, first_admission)
    }

    /// `checkTeam`: balance by live counts.
    pub fn check_team(
        &self,
        ctx: &crate::q1_addon_context::Q1AddonContext,
        game: &mut Q1EntityServices,
        actor: u64,
    ) {
        self.as_runtime().check_team(ctx, game, actor);
    }

    /// `selectSpawn` classname.
    pub fn select_spawn(
        &self,
        ctx: &crate::q1_addon_context::Q1AddonContext,
        game: &Q1EntityServices,
        actor: u64,
    ) -> &'static str {
        self.as_runtime().select_spawn(ctx, game, actor)
    }

    /// `playerFrame`: motd ladder + observer gate.
    pub fn player_frame(
        &mut self,
        ctx: &mut crate::q1_addon_context::Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn crate::q1_addon_ctf_runtime::Q1CtfServices,
        actor: u64,
    ) -> Result<(), String> {
        let mut runtime = self.as_runtime();
        runtime.player_frame(ctx, game, services, actor)
    }

    /// `impulse`: CTF-specific command gate.
    pub fn impulse(
        &mut self,
        ctx: &mut crate::q1_addon_context::Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn crate::q1_addon_ctf_runtime::Q1CtfServices,
        actor: u64,
    ) -> Result<bool, String> {
        let runtime = self.as_runtime();
        runtime.impulse(ctx, game, services, actor)
    }

    /// `death`: score first, then flag/rune drops.
    pub fn death(
        &self,
        ctx: &mut crate::q1_addon_context::Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn crate::q1_addon_ctf_runtime::Q1CtfServices,
        victim: u64,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        self.as_runtime()
            .death(ctx, game, services, victim, attacker)
    }

    /// `disconnectPlayer`: drop flag/rune.
    pub fn disconnect_player(&self, game: &mut Q1EntityServices, actor: u64) {
        crate::q1_addon_ctf_live::drop_flag(game, actor);
        crate::q1_addon_ctf_live::drop_rune(game, actor);
    }
}
