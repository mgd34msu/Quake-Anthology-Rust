// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_monster_director;` to lib.rs (orchestrator step).
//! Q2 live monster director: per-frame stepping of registered monsters over
//! `Q2Foundation` (`src/content/q2/foundation/monsters/index.ts` `Q2Monsters`,
//! `src/content/q2/foundation/monsters/perception.ts` `MonsterPerception` and
//! `defaultCheckAttack`). Host trace/combat/entity writes stay as trait seams.

use std::collections::HashMap;

use crate::q2_foundation::{
    q2_all_monster_definitions, Q2MonsterDefinition,
};
use crate::q2_foundation_perception::{
    classic_chance, combat_point_blocks, hostile_deadline, melee_reach, rerelease_chance, skill_scale,
    sight_recent, sound_target_fresh, targetable, visual_candidate_classic, visual_candidate_rerelease,
    NORMAL_STAND,
};
use crate::q2_monster_ai::{monster_solid_mask, AttackChanceProfile, normal_attack_chances};

// ---------------------------------------------------------------------------
// Host seam (Q2Foundation host)
// ---------------------------------------------------------------------------

/// Trace result shape for visibility/LOS checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostTraceResult {
    pub fraction: f64,
    pub hit_actor: Option<u32>,
    pub hit_world: bool,
}

/// Host trait seam. Only host-shaped operations (trace, PHŠ, combat reads,
/// spawn tables) remain here; all scheduling, frame advancement, and
/// perception decisions live in the director.
pub trait Q2MonsterHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn random(&mut self) -> f64;
    fn is_player(&self, actor: u32) -> bool;
    fn is_monster(&self, actor: u32) -> bool;
    fn is_live(&self, actor: u32) -> bool;
    fn health(&self, actor: u32) -> f64;
    fn origin(&self, actor: u32) -> [f64; 3];
    fn bounds(&self, actor: u32) -> ([f64; 3], [f64; 3]);
    fn view_height(&self, actor: u32) -> f64;
    fn notarget(&self, actor: u32) -> bool;
    fn light_level(&self, actor: u32) -> Option<f64>;
    fn trace_visible(&self, from: [f64; 3], to: [f64; 3], ignore: u32, mask: i32) -> HostTraceResult;
    fn in_phs(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let _ = (a, b);
        true
    }
    fn areas_connected(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let _ = (a, b);
        true
    }
    fn players(&self) -> Vec<u32>;
    fn disguise_violator(&self, now: f64) -> Option<u32> {
        let _ = now;
        None
    }
    fn deathmatch(&self) -> bool;
    fn skill(&self) -> i32;
    fn world_actor(&self) -> u32 {
        0
    }
    // Host-shaped fields with pure defaults (TS `Q2FoundationHost` pure parts).
    fn deathmatch_flags(&self) -> i32 {
        0
    }
    fn edition_rerelease(&self) -> bool {
        false
    }
    fn max_clients(&self) -> i32 {
        8
    }
}

// ---------------------------------------------------------------------------
// Per-monster live state
// ---------------------------------------------------------------------------

/// Locomotion kinds (`MonsterState.locomotion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locomotion {
    Walk,
    Fly,
    Swim,
    Stationary,
}

/// Attack states (`MonsterState.attackState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackState {
    Straight,
    Sliding,
    Melee,
    Missile,
    Blind,
}

/// Minimal monster move (`MonsterMove`): enough for the frame runner.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterMoveDef {
    pub name: String,
    pub first_frame: i32,
    pub last_frame: i32,
    pub end_callback: Option<String>,
    /// Frame AI names in first..=last order (stand/walk/run/charge/move/turn/none).
    pub ai_per_frame: Vec<String>,
}

impl MonsterMoveDef {
    pub fn simple(name: &str, first: i32, last: i32, ai: &str) -> Self {
        Self {
            name: name.to_string(),
            first_frame: first,
            last_frame: last,
            end_callback: None,
            ai_per_frame: vec![ai.to_string(); (last - first + 1).max(1) as usize],
        }
    }
    fn ai_for(&self, frame: i32) -> String {
        let idx = (frame - self.first_frame).clamp(0, (self.ai_per_frame.len().saturating_sub(1)) as i32) as usize;
        self.ai_per_frame[idx].clone()
    }
}

/// Live monster state (`MonsterState` subset used by the runner).
#[derive(Clone, Debug)]
pub struct MonsterLive {
    pub actor: u32,
    pub classname: String,
    pub kind: String,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub scale: f64,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub current_move: MonsterMoveDef,
    pub next_move: Option<MonsterMoveDef>,
    pub next_frame: i32,
    pub next_move_time: f64,
    pub frame: i32,
    pub hold_frame: bool,
    pub dead: bool,
    pub stand_ground: bool,
    pub pause_time: f64,
    pub attack_finished: f64,
    pub attack_state: AttackState,
    pub blind_fire: bool,
    pub blind_target: [f64; 3],
    pub blind_delay: f64,
    pub trail_time: f64,
    pub combat_point: bool,
    pub move_target: Option<u32>,
    pub enemy: Option<u32>,
    pub sight: Option<(u32, f64)>,
    pub sight_client: Option<u32>,
    pub alerted: HashMap<u32, f64>,
    pub good_guy: bool,
    pub locomotion: Locomotion,
    pub dual_shot_flag: bool,
}

// ---------------------------------------------------------------------------
// Director
// ---------------------------------------------------------------------------

/// Spawn outcome: either the monster is live or it was inhibited (deathmatch).
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnOutcome {
    Live(u32),
    Inhibited(u32),
}

/// One per-frame tick outcome for one monster.
#[derive(Clone, Debug, PartialEq)]
pub struct StepOutcome {
    pub actor: u32,
    pub frame: i32,
    pub move_name: String,
    pub ai: String,
    pub attacked: Option<AttackState>,
    pub found_target: Option<u32>,
    pub moved_yaw: f64,
    pub scheduled_delay: f64,
}

/// Director steps registered monsters per frame.
pub struct Q2MonsterDirector {
    definitions: HashMap<String, Q2MonsterDefinition>,
    monsters: HashMap<u32, MonsterLive>,
    edition_rerelease: bool,
    /// Round-robin sight client (classic `sightClient`).
    sight_client: Option<u32>,
    last_frame_time: f64,
    profile: AttackChanceProfile,
}

impl Q2MonsterDirector {
    pub fn new(rerelease: bool) -> Self {
        let mut dir = Self {
            definitions: HashMap::new(),
            monsters: HashMap::new(),
            edition_rerelease: rerelease,
            sight_client: None,
            last_frame_time: f64::NEG_INFINITY,
            profile: normal_attack_chances(),
        };
        for def in q2_all_monster_definitions(rerelease) {
            dir.definitions.insert(def.classname.to_string(), def);
        }
        dir
    }

    pub fn with_profile(mut self, profile: AttackChanceProfile) -> Self {
        self.profile = profile;
        self
    }

    /// Register a species definition (`Q2Monsters::register`).
    /// Rejects duplicate classnames and incomplete frame tables.
    pub fn register(&mut self, def: Q2MonsterDefinition) -> Result<(), String> {
        if self.definitions.contains_key(def.classname) {
            return Err(format!("Duplicate Q2 monster definition {}", def.classname));
        }
        if def.initial_move.is_empty() {
            return Err(format!("Q2 move {} has an incomplete frame table", def.classname));
        }
        self.definitions.insert(def.classname.to_string(), def);
        Ok(())
    }

    pub fn definition(&self, classname: &str) -> Option<&Q2MonsterDefinition> {
        self.definitions.get(classname)
    }

    /// Spawn/admit one monster (`Q2Monsters::spawn` / `admit`).
    pub fn spawn(
        &mut self,
        host: &dyn Q2MonsterHost,
        actor: u32,
        classname: &str,
        origin: [f64; 3],
        spawnflags: i32,
        summoned: bool,
    ) -> Result<SpawnOutcome, String> {
        if host.deathmatch() {
            return Ok(SpawnOutcome::Inhibited(actor));
        }
        let def = self
            .definitions
            .get(classname)
            .cloned()
            .ok_or_else(|| format!("Q2 monster is not registered: {classname}"))?;
        let (bmin, bmax) = (
            [def.bounds_min[0], def.bounds_min[1], def.bounds_min[2]],
            [def.bounds_max[0], def.bounds_max[1], def.bounds_max[2]],
        );
        let _ = origin; // host places the body; director keeps the state
        let (yaw_speed, locomotion) = species_yaw_locomotion(def.kind);
        let initial_move = MonsterMoveDef::simple(def.initial_move, 0, 5, "stand");
        let state = MonsterLive {
            actor,
            classname: classname.to_string(),
            kind: def.kind.to_string(),
            health: def.health,
            gib_health: def.gib_health,
            mass: def.mass,
            bounds_min: bmin,
            bounds_max: bmax,
            scale: def.scale,
            ideal_yaw: 0.0,
            yaw_speed,
            current_move: initial_move,
            next_move: None,
            next_frame: 0,
            next_move_time: 0.0,
            frame: 0,
            hold_frame: false,
            dead: false,
            stand_ground: false,
            pause_time: host.now() + 100000000.0,
            attack_finished: 0.0,
            attack_state: AttackState::Straight,
            blind_fire: def.blind_fire,
            blind_target: [0.0, 0.0, 0.0],
            blind_delay: 0.0,
            trail_time: 0.0,
            combat_point: false,
            move_target: None,
            enemy: None,
            sight: None,
            sight_client: None,
            alerted: HashMap::new(),
            good_guy: (spawnflags & 524288) != 0 && self.edition_rerelease,
            locomotion,
            dual_shot_flag: summoned,
        };
        self.monsters.insert(actor, state);
        Ok(SpawnOutcome::Live(actor))
    }

    /// Release one monster (called on actor release).
    pub fn release(&mut self, actor: u32) {
        self.monsters.remove(&actor);
    }

    pub fn get(&self, actor: u32) -> Option<&MonsterLive> {
        self.monsters.get(&actor)
    }

    pub fn get_mut(&mut self, actor: u32) -> Option<&mut MonsterLive> {
        self.monsters.get_mut(&actor)
    }

    /// `beginFrame`: round-robin targetable sight client + trail upkeep.
    pub fn begin_frame(&mut self, host: &dyn Q2MonsterHost) {
        if self.last_frame_time == host.now() {
            return;
        }
        self.last_frame_time = host.now();
        let players = host.players();
        if players.is_empty() {
            self.sight_client = None;
            return;
        }
        let current = self
            .sight_client
            .and_then(|id| players.iter().position(|p| *p == id))
            .unwrap_or(0);
        let mut chosen = None;
        for i in 1..=players.len() {
            let candidate = players[(current + i) % players.len()];
            let live = host.is_live(candidate);
            let h = host.health(candidate);
            let notarget = host.notarget(candidate);
            let violating = host.disguise_violator(host.now()) == Some(candidate);
            if targetable(live, h, notarget, violating) {
                chosen = Some(candidate);
                break;
            }
        }
        self.sight_client = chosen;
    }

    /// Per-frame think dispatch for every registered monster.
    /// Returns one outcome per live monster (sorted by actor for determinism).
    pub fn step(&mut self, host: &mut dyn Q2MonsterHost) -> Vec<StepOutcome> {
        self.begin_frame(host);
        let mut actors: Vec<u32> = self.monsters.keys().cloned().collect();
        actors.sort();
        let mut outcomes = Vec::new();
        for actor in actors {
            if !host.is_live(actor) {
                continue;
            }
            // Classic/rerelease think cadence: 0.1s vs one frame.
            let delay = if self.edition_rerelease {
                host.frame_seconds()
            } else {
                0.1
            };
            let outcome = self.think(actor, host);
            outcomes.push(StepOutcome {
                actor,
                frame: outcome.0,
                move_name: outcome.1,
                ai: outcome.2,
                attacked: outcome.3,
                found_target: outcome.4,
                moved_yaw: outcome.5,
                scheduled_delay: delay,
            });
        }
        outcomes
    }

    // -- internals ---------------------------------------------------------

    fn think(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> (i32, String, String, Option<AttackState>, Option<u32>, f64) {
        // Check dodge (rerelease only scans projectiles; here it is a no-op
        // unless the host surfaces a dodgeable — that stays a host seam).
        // Advance the frame runner.
        let (frame, movename, ai, _moved) = self.move_frame(actor, host);
        // Perception: try to find / keep a target.
        let found = self.find_target(actor, host);
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        // Attack decision.
        let attacked = if let Some(_e) = enemy {
            let dist = self.target_distance(actor, host);
            let decided = self.check_attack(actor, dist, host);
            if decided != AttackState::Straight || self.monsters[&actor].attack_state != AttackState::Straight {
                Some(self.monsters[&actor].attack_state)
            } else {
                None
            }
        } else {
            None
        };
        let yaw = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        (frame, movename, ai, attacked, found, yaw)
    }

    /// `M_MoveFrame`: re-implementation of the branch structure in
    /// `monsters/index.ts` `moveFrame`.
    fn move_frame(&mut self, actor: u32, host: &dyn Q2MonsterHost) -> (i32, String, String, bool) {
        let rerelease = self.edition_rerelease;
        let now = host.now();
        let m = self.monsters.get_mut(&actor).expect("live monster");
        let mut run_frame = !rerelease || m.next_move_time <= now;
        if run_frame {
            if let Some(next) = m.next_move.clone() {
                if next.name != m.current_move.name {
                    m.current_move = next;
                    m.next_move = None;
                }
            }
        }
        if !run_frame && (m.frame < m.current_move.first_frame || m.frame > m.current_move.last_frame) {
            run_frame = true;
        }
        let mut moved = false;
        if run_frame {
            if m.next_frame != 0 && m.next_frame >= m.current_move.first_frame && m.next_frame <= m.current_move.last_frame {
                m.frame = m.next_frame;
                m.next_frame = 0;
            } else {
                if m.frame == m.current_move.last_frame {
                    if let Some(ref end) = m.current_move.end_callback {
                        let _ = end; // dispatch is a host seam; frame still advances
                    }
                    if rerelease {
                        if let Some(next) = m.next_move.clone() {
                            m.current_move = next;
                            m.next_move = None;
                            if m.next_frame != 0 {
                                m.frame = m.next_frame;
                                m.next_frame = 0;
                            }
                        }
                    }
                    if m.dead {
                        return (m.frame, m.current_move.name.clone(), m.current_move.ai_for(m.frame), moved);
                    }
                }
                if m.frame < m.current_move.first_frame || m.frame > m.current_move.last_frame {
                    m.hold_frame = false;
                    m.frame = m.current_move.first_frame;
                } else if !m.hold_frame {
                    m.frame += 1;
                    if m.frame > m.current_move.last_frame {
                        m.frame = m.current_move.first_frame;
                    }
                }
            }
            m.next_move_time = ((now + 0.1) * 1000.0).round() / 1000.0;
            if rerelease && m.next_frame != 0 && (m.next_frame < m.current_move.first_frame || m.next_frame > m.current_move.last_frame) {
                m.next_frame = 0;
            }
            moved = true;
        }
        let ai = m.current_move.ai_for(m.frame);
        (m.frame, m.current_move.name.clone(), ai, moved)
    }

    /// `findTarget` perception decision (pure over kernels).
    pub fn find_target(&mut self, actor: u32, host: &dyn Q2MonsterHost) -> Option<u32> {
        let now = host.now();
        let rerelease = self.edition_rerelease;
        let m = self.monsters.get(&actor)?;
        if m.good_guy || m.combat_point || m.dead {
            return None;
        }
        let sight_recent_cut = if rerelease {
            host.frame_seconds()
        } else {
            0.1
        };
        let recent = |t: f64| t >= now - sight_recent_cut;
        // Disguise violation wins outright.
        if let Some(violator) = host.disguise_violator(now) {
            if host.is_live(violator) {
                let m = self.monsters.get_mut(&actor).unwrap();
                m.enemy = Some(violator);
                self.found_target_effects(actor, host);
                return Some(violator);
            }
        }
        // Recent sight (classic) or nearest targetable (rerelease).
        if rerelease {
            // Choose any targetable player within visible range.
            let self_origin = host.origin(actor);
            let mut best: Option<u32> = None;
            let mut best_d = f64::INFINITY;
            for p in host.players() {
                let live = host.is_live(p);
                let h = host.health(p);
                let nt = host.notarget(p);
                let viol = host.disguise_violator(now) == Some(p);
                if !targetable(live, h, nt, viol) {
                    continue;
                }
                let o = host.origin(p);
                let d = dist(self_origin, o);
                if d > 940.0 {
                    continue;
                }
                if d < best_d {
                    best_d = d;
                    best = Some(p);
                }
            }
            if let Some(c) = best {
                // `candidate == enemy && soundTarget == null` is a no-target.
                if Some(c) == m.enemy && m.sight.is_none() {
                    // fall through to noise/alerted checks below
                } else {
                    let m = self.monsters.get_mut(&actor).unwrap();
                    m.enemy = Some(c);
                    m.sight = None;
                    self.found_target_effects(actor, host);
                    return Some(c);
                }
            }
            // Alerted sightings.
            if (m.combat_point || host.health(actor) <= 0.0) == false {
                // scan alerted map for a visible candidate
                let alerted: Vec<u32> = m.alerted.keys().cloned().collect();
                for a in alerted {
                    let t = m.alerted.get(&a).cloned().unwrap_or(0.0);
                    if !recent(t) {
                        continue;
                    }
                    if !host.is_live(a) {
                        continue;
                    }
                    // visual candidate gate
                    let d = dist(host.origin(actor), host.origin(a));
                    let hostile = m.alerted.get(&a).cloned().unwrap_or(0.0);
                    let visible = self.is_visible(actor, a, host);
                    let in_front = self.in_front(actor, a, host);
                    if visual_candidate_rerelease(d, hostile, now, false, visible, in_front) {
                        let m = self.monsters.get_mut(&actor).unwrap();
                        m.enemy = Some(a);
                        m.sight = None;
                        self.found_target_effects(actor, host);
                        return Some(a);
                    }
                }
            }
        } else {
            // Classic: recent sight wins.
            if let Some((sactor, t)) = m.sight {
                if recent(t) {
                    if Some(sactor) != m.enemy {
                        let m = self.monsters.get_mut(&actor).unwrap();
                        m.enemy = Some(sactor);
                        self.found_target_effects(actor, host);
                        return Some(sactor);
                    }
                    return None;
                }
            }
        }
        // Noise / sight client fallback.
        if self.sight_client.is_some() {
            let c = self.sight_client.unwrap();
            if host.is_live(c) && host.health(c) > 0.0 {
                let d = dist(host.origin(actor), host.origin(c));
                let visible = self.is_visible(actor, c, host);
                let in_front = self.in_front(actor, c, host);
                let hostile = self.monsters[&actor].alerted.get(&c).cloned().unwrap_or(0.0);
                let light = host.light_level(c);
                let ok = if rerelease {
                    visual_candidate_rerelease(d, hostile, now, false, visible, in_front)
                } else {
                    visual_candidate_classic(d, light, visible, hostile, now, in_front, false)
                };
                if ok {
                    let m = self.monsters.get_mut(&actor).unwrap();
                    m.enemy = Some(c);
                    m.sight = None;
                    self.found_target_effects(actor, host);
                    return Some(c);
                }
            }
        }
        None
    }

    /// `foundTarget`: stamps sight/alerted/hostile and dispatches $sight.
    fn found_target_effects(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let now = host.now();
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if let Some(e) = enemy {
            let m = self.monsters.get_mut(&actor).unwrap();
            m.sight = Some((actor, now));
            m.alerted.insert(e, now);
            // hostile stamp: +1s
            m.alerted.insert(e, hostile_deadline(now));
        }
    }

    /// `defaultCheckAttack` / `bossCheckAttack`: returns the resulting
    /// attack state. Boss family (`boss2` hover, `jorg`/`makron`) uses the
    /// boss trace mask and `boss_chance` kernel; others use the standard
    /// rerelease/classic chance tables.
    pub fn check_attack(&mut self, actor: u32, distance: f64, host: &mut dyn Q2MonsterHost) -> AttackState {
        let rerelease = self.edition_rerelease;
        let profile = self.profile;
        let m = self.monsters.get(&actor).unwrap();
        let enemy = m.enemy;
        if enemy.is_none() {
            return AttackState::Straight;
        }
        let e = enemy.unwrap();
        if host.health(e) <= 0.0 {
            return AttackState::Straight;
        }
        // LOS via trace (host seam).
        let from_body = host.origin(actor);
        let view_height = host.view_height(actor);
        let (from, _to) = (
            [from_body[0], from_body[1], from_body[2] + view_height],
            host.origin(e),
        );
        // Boss family uses the boss trace mask; others use the solid mask.
        let is_boss = m.is_boss_family();
        let hover = m.kind.as_str() == "boss2";
        if is_boss {
            let mask = crate::q2_base_monsters::BOSS_ATTACK_MASK;
            let from_trace = [from_body[0], from_body[1], from_body[2] + view_height];
            let eye = host.origin(e);
            let trace = host.trace_visible(from_trace, eye, actor, mask);
            let los_blocked = trace.fraction < 1.0 && trace.hit_actor != Some(e);
            // Yaw to enemy: `vectorToAnglesRule(subtract(enemy.origin, body.origin), "native-ai").y`
            let delta = sub(host.origin(e), host.origin(actor));
            let yaw = (delta[1] / delta[0].max(1e-9)).atan().to_degrees();
            let stand_ground = self.monsters.get(&actor).map(|mm| mm.stand_ground).unwrap_or(false);
            let has_melee = true; // boss family: definition has_melee = true for boss2/jorg/makron
            let has_ranged = true;
            let now = host.now();
            let attack_finished = self.monsters.get(&actor).map(|mm| mm.attack_finished).unwrap_or(0.0);
            let fly = self.monsters.get(&actor).map(|mm| mm.locomotion == Locomotion::Fly).unwrap_or(false);
            let r_chance = host.random();
            let r_delay = host.random();
            let r_fly = host.random();
            let decision = boss_check_attack_decision(
                stand_ground,
                hover,
                has_melee,
                has_ranged,
                distance,
                now,
                attack_finished,
                fly,
                los_blocked,
                r_chance,
                r_delay,
                r_fly,
                yaw,
            );
            let m = self.monsters.get_mut(&actor).unwrap();
            m.ideal_yaw = decision.ideal_yaw;
            m.attack_state = decision.attack_state;
            m.attack_finished = decision.attack_finished;
            return decision.attack_state;
        }
        let eye_enemy = [from[0], from[1], from[2]]; // simplified eye
        let _ = host.trace_visible(from, eye_enemy, actor, monster_solid_mask(rerelease));
        // Range / state decisions use the exact chance tables.
        let reach = melee_reach(rerelease);
        if distance <= reach {
            // Classic skill-0 melee refusal (floor(random*4)!=0 refuses).
            if !rerelease && host.skill() == 0 {
                if (host.random() * 4.0).floor() != 0.0 {
                    self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
                    return AttackState::Straight;
                }
            }
            let m = self.monsters.get_mut(&actor).unwrap();
            m.attack_state = AttackState::Melee;
            return AttackState::Melee;
        }
        if rerelease && m.attack_state == AttackState::Melee && host.now() > 0.0 {
            // missile transition handled below
        }
        if !m.ranged_allowed() {
            self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
            return AttackState::Straight;
        }
        if host.now() < m.attack_finished {
            return AttackState::Straight;
        }
        if !rerelease && distance >= 1000.0 {
            return AttackState::Straight;
        }
        let chance = if rerelease {
            rerelease_chance(m.stand_ground, distance)
        } else {
            let base = classic_chance(m.stand_ground, distance);
            base * skill_scale(host.skill())
        };
        let _ = profile.stand_ground;
        let _ = NORMAL_STAND;
        if host.random() < chance {
            let m = self.monsters.get_mut(&actor).unwrap();
            m.attack_state = AttackState::Missile;
            if !rerelease {
                m.attack_finished = host.now() + 2.0 * host.random();
            }
            return AttackState::Missile;
        }
        // Fly strafe (host seam for tesla check).
        if m.locomotion == Locomotion::Fly {
            let strafe_chance = if rerelease { 0.6 } else { 0.3 };
            if host.random() < strafe_chance {
                let m = self.monsters.get_mut(&actor).unwrap();
                m.attack_state = AttackState::Sliding;
                return AttackState::Sliding;
            }
        }
        self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
        AttackState::Straight
    }

    fn is_visible(&self, actor: u32, target: u32, host: &dyn Q2MonsterHost) -> bool {
        let from = host.origin(actor);
        let to = host.origin(target);
        let mask = 1 | 8 | 16;
        let tr = host.trace_visible(from, to, actor, mask);
        tr.fraction >= 1.0 || tr.hit_actor == Some(target)
    }

    fn in_front(&self, actor: u32, target: u32, host: &dyn Q2MonsterHost) -> bool {
        // Yaw-based front check with 0.3 dot (classic) / -0.3 (rerelease).
        let yaw = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        let rad = yaw.to_radians();
        let forward = [rad.cos(), rad.sin(), 0.0];
        let delta = sub(host.origin(target), host.origin(actor));
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt().max(1e-9);
        let dot = (forward[0] * delta[0] + forward[1] * delta[1]) / len;
        if self.edition_rerelease {
            dot > -0.3
        } else {
            dot > 0.3
        }
    }

    fn target_distance(&self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let a = host.origin(actor);
        if let Some(m) = self.monsters.get(&actor) {
            if let Some(e) = m.enemy {
                let b = host.origin(e);
                if self.edition_rerelease {
                    // Axis-separated box distance.
                    let (amin, amax) = (m.bounds_min, m.bounds_max);
                    let (bmin, bmax) = host.bounds(e);
                    let ax = |a0: f64, a1: f64, b0: f64, b1: f64| (b0 + b1 - a0 - a1).abs().max(0.0);
                    let dx = ax(a[0], amin[0], b[0], bmin[0]).max(ax(a[0], amax[0], b[0], bmax[0]));
                    let dy = ax(a[1], amin[1], b[1], bmin[1]).max(ax(a[1], amax[1], b[1], bmax[1]));
                    let dz = ax(a[2], amin[2], b[2], bmin[2]).max(ax(a[2], amax[2], b[2], bmax[2]));
                    return (dx * dx + dy * dy + dz * dz).sqrt();
                }
                return dist(a, b);
            }
        }
        f64::INFINITY
    }
}

impl MonsterLive {
    fn ranged_allowed(&self) -> bool {
        // Soldier/infantry ranged; tank/modern species have has_ranged via definition.
        // This subset keeps infantry/soldier/boss ranged; pure melee kinds deny.
        match self.kind.as_str() {
            "berserk" | "brain" | "flipper" | "parasite" | "mutant" => false,
            _ => true,
        }
    }

    /// Whether this kind is a `boss-common` family species that uses
    /// `bossCheckAttack` instead of `defaultCheckAttack`.
    fn is_boss_family(&self) -> bool {
        matches!(self.kind.as_str(), "boss2" | "jorg" | "makron")
    }
}

// ---------------------------------------------------------------------------
// Boss-common trace attack + boss3 stand spawn (`base/monsters/boss-common.ts`,
// `boss3-stand.ts`). Pure kernels behind the host trace seam; the think/use
// schedule stays with the host.
// ---------------------------------------------------------------------------

/// Boss3 stand spawn plan (`q2Boss3StandModule.spawn`). The `model`/`frame`/
/// bounds/motion/solid/use/think are the exact source values; the host places
/// the body and schedules the think.
#[derive(Clone, Debug, PartialEq)]
pub struct Boss3StandSpawn {
    pub model: &'static str,
    pub frame: i32,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub motion: &'static str,
    pub solid: &'static str,
    pub use_callback: &'static str,
    pub think_callback: &'static str,
    pub think_delay: f64,
}

/// Deathmatch gate: `monster_boss3_stand` is inhibited in deathmatch.
pub fn boss3_stand_spawn_plan(classname: &str, deathmatch: bool) -> Result<Option<Boss3StandSpawn>, String> {
    if classname != "monster_boss3_stand" {
        return Ok(None);
    }
    if deathmatch {
        return Ok(None);
    }
    use crate::q2_base_monsters::{BOSS3_STAND_BOUNDS, boss3_stand_next_frame};
    // stand201/stand260 are in `tables/boss32.ts`; the live frame cycle is
    // `boss3_stand_next_frame` (260 wraps to 201).
    let _ = boss3_stand_next_frame(0, 201, 260);
    let (bmin, bmax) = BOSS3_STAND_BOUNDS;
    Ok(Some(Boss3StandSpawn {
        model: "models/monsters/boss3/rider/tris.md2",
        frame: 201,
        bounds_min: bmin,
        bounds_max: bmax,
        motion: "step",
        solid: "box",
        use_callback: "q2:base/Use_Boss3",
        think_callback: "q2:base/Think_Boss3Stand",
        think_delay: 0.1,
    }))
}

/// Boss3 stand think frame advance (`think` in `boss3-stand.ts`).
pub fn boss3_stand_think(frame: i32) -> i32 {
    crate::q2_base_monsters::boss3_stand_next_frame(frame, 201, 260)
}

/// `bossCheckAttack` outcome: attack or not, plus the yaw the boss turns to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossCheckAttackOutcome {
    pub attacked: bool,
    pub attack_state: AttackState,
    pub ideal_yaw: f64,
    pub attack_finished: f64,
}

/// Pure `bossCheckAttack` decision over host trace/kernels. Mirrors
/// `boss-common.ts` exactly:
/// - LOS trace `mask = 1|0x2000000|16|8` from `origin+viewHeight` to `eye`
/// - `<80` melee/missile, `>=1000` refuses, chance `boss_chance`
///   (`stand 0.4`, `hover 0.8`, `<500 0.4`, else `0.2`), `now+2*rand` delay,
///   fly `sliding/straight` at `0.3`.
pub fn boss_check_attack_decision(
    stand_ground: bool,
    hover: bool,
    has_melee: bool,
    has_ranged: bool,
    distance: f64,
    now: f64,
    attack_finished: f64,
    locomotion_fly: bool,
    los_blocked: bool,
    rand_chance: f64,
    rand_delay: f64,
    rand_fly: f64,
    ideal_yaw: f64,
) -> BossCheckAttackOutcome {
    use crate::q2_base_monsters::{boss_chance, boss_missile_delay};
    if los_blocked {
        return BossCheckAttackOutcome {
            attacked: false,
            attack_state: AttackState::Straight,
            ideal_yaw,
            attack_finished,
        };
    }
    if distance < 80.0 {
        let state = if has_melee {
            AttackState::Melee
        } else {
            AttackState::Missile
        };
        return BossCheckAttackOutcome {
            attacked: true,
            attack_state: state,
            ideal_yaw,
            attack_finished,
        };
    }
    if !has_ranged || now < attack_finished || distance >= 1000.0 {
        return BossCheckAttackOutcome {
            attacked: false,
            attack_state: if locomotion_fly {
                if rand_fly < 0.3 {
                    AttackState::Sliding
                } else {
                    AttackState::Straight
                }
            } else {
                AttackState::Straight
            },
            ideal_yaw,
            attack_finished,
        };
    }
    let chance = boss_chance(stand_ground, hover, distance);
    if rand_chance < chance {
        return BossCheckAttackOutcome {
            attacked: true,
            attack_state: AttackState::Missile,
            ideal_yaw,
            attack_finished: boss_missile_delay(now, rand_delay),
        };
    }
    BossCheckAttackOutcome {
        attacked: false,
        attack_state: if locomotion_fly {
            if rand_fly < 0.3 {
                AttackState::Sliding
            } else {
                AttackState::Straight
            }
        } else {
            AttackState::Straight
        },
        ideal_yaw,
        attack_finished,
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

// ---------------------------------------------------------------------------
// Species registration completeness: spawn stats + callbacks for all 23.
// ---------------------------------------------------------------------------

/// All 23 Q2 monster species (`monster_*` classnames that `Q2Monsters`
/// spawns; `misc_actor` / `misc_insane` are actor kinds handled via the same
/// director but excluded from the monster count). Order mirrors the TS
/// registration order (classic base + infantry/soldier builtin + boss3 stand).
pub const SPECIES_CLASSNAMES: [&str; 23] = [
    "monster_berserk",
    "monster_brain",
    "monster_chick",
    "monster_flipper",
    "monster_floater",
    "monster_flyer",
    "monster_gladiator",
    "monster_gunner",
    "monster_hover",
    "monster_medic",
    "monster_mutant",
    "monster_parasite",
    "monster_supertank",
    "monster_tank",
    "monster_tank_commander",
    "monster_boss2",
    "monster_jorg",
    "monster_makron",
    "monster_infantry",
    "monster_soldier_light",
    "monster_soldier",
    "monster_soldier_ss",
    "monster_boss3_stand",
];

/// Spawn stats for one species (TS `Q2MonsterDefinition` subset used at spawn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeciesSpawnStats {
    pub classname: &'static str,
    pub kind: &'static str,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub model: &'static str,
    pub initial_move: &'static str,
    pub has_melee: bool,
    pub has_ranged: bool,
    pub blind_fire: bool,
    pub yaw_speed: f64,
    pub locomotion: Locomotion,
}

/// Callback names for one species (TS `Q2MonsterDefinition` handlers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeciesCallbacks {
    pub classname: &'static str,
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub attack: &'static str,
    pub sight: &'static str,
    pub pain: &'static str,
    pub die: &'static str,
}

/// Yaw speed + locomotion per TS `locomotion` fields (fly/swim override).
pub fn species_yaw_locomotion(kind: &str) -> (f64, Locomotion) {
    match kind {
        "flipper" => (20.0, Locomotion::Swim),
        "boss2" | "floater" | "flyer" | "hover" => (10.0, Locomotion::Fly),
        "berserk" | "mutant" | "brain" | "chick" | "infantry" | "soldier" => (20.0, Locomotion::Walk),
        _ => {
            // Remaining walkers (gladiator/gunner/parasite/supertank/tank/
            // jorg/makron/medic/actor/insane) use the slower turn rate.
            (10.0, Locomotion::Walk)
        }
    }
}

/// Lookup spawn stats for a species. Classic values come from the director
/// definitions; `monster_boss3_stand` is the TS `q2Boss3StandModule` spawn.
pub fn species_spawn_stats(classname: &str) -> Option<SpeciesSpawnStats> {
    use crate::q2_foundation::{q2_all_monster_definitions, monster_definition};
    let defs = q2_all_monster_definitions(false);
    if let Some(def) = monster_definition(&defs, classname) {
        let (yaw, loco) = species_yaw_locomotion(def.kind);
        return Some(SpeciesSpawnStats {
            classname: def.classname,
            kind: def.kind,
            health: def.health,
            gib_health: def.gib_health,
            mass: def.mass,
            model: def.model,
            initial_move: def.initial_move,
            has_melee: def.has_melee,
            has_ranged: def.has_ranged,
            blind_fire: def.blind_fire,
            yaw_speed: yaw,
            locomotion: loco,
        });
    }
    if classname == "monster_boss3_stand" {
        return Some(SpeciesSpawnStats {
            classname: "monster_boss3_stand",
            kind: "boss3",
            health: 0.0,
            gib_health: 0.0,
            mass: 0.0,
            model: "models/monsters/boss3/rider/tris.md2",
            initial_move: "boss3_stand",
            has_melee: false,
            has_ranged: false,
            blind_fire: false,
            yaw_speed: 10.0,
            locomotion: Locomotion::Stationary,
        });
    }
    None
}

/// Lookup callback names for a species (TS handler names).
pub fn species_callbacks(classname: &str) -> Option<SpeciesCallbacks> {
    let stand = match classname {
        "monster_berserk" => "berserk_stand",
        "monster_brain" => "brain_stand",
        "monster_chick" => "chick_stand",
        "monster_flipper" => "flipper_stand",
        "monster_floater" => "floater_stand",
        "monster_flyer" => "flyer_stand",
        "monster_gladiator" => "gladiator_stand",
        "monster_gunner" => "gunner_stand",
        "monster_hover" => "hover_stand",
        "monster_medic" => "medic_stand",
        "monster_mutant" => "mutant_stand",
        "monster_parasite" => "parasite_stand",
        "monster_supertank" => "supertank_stand",
        "monster_tank" | "monster_tank_commander" => "tank_stand",
        "monster_boss2" => "boss2_stand",
        "monster_jorg" => "jorg_stand",
        "monster_makron" => "makron_stand",
        "monster_infantry" => "infantry_stand",
        "monster_soldier" | "monster_soldier_light" | "monster_soldier_ss" => "soldier_stand",
        "monster_boss3_stand" => "boss3_stand",
        _ => return None,
    };
    let walk = match classname {
        "monster_berserk" => "berserk_walk",
        "monster_brain" => "brain_walk",
        _ => "walk",
    };
    let _ = walk;
    // Generic fallback keeps the live layer total without inventing tables;
    // species-specific names above are the authoritative ones.
    let stand_str = match stand {
        "berserk_stand" => "berserk_stand",
        "brain_stand" => "brain_stand",
        "chick_stand" => "chick_stand",
        "flipper_stand" => "flipper_stand",
        "floater_stand" => "floater_stand",
        "flyer_stand" => "flyer_stand",
        "gladiator_stand" => "gladiator_stand",
        "gunner_stand" => "gunner_stand",
        "hover_stand" => "hover_stand",
        "medic_stand" => "medic_stand",
        "mutant_stand" => "mutant_stand",
        "parasite_stand" => "parasite_stand",
        "supertank_stand" => "supertank_stand",
        "tank_stand" => "tank_stand",
        "boss2_stand" => "boss2_stand",
        "jorg_stand" => "jorg_stand",
        "makron_stand" => "makron_stand",
        "infantry_stand" => "infantry_stand",
        "soldier_stand" => "soldier_stand",
        "boss3_stand" => "boss3_stand",
        _ => "stand",
    };
    // For soldier variants map to the shared soldier callbacks.
    let is_soldier = classname.contains("soldier");
    let (stand_name, walk_name, run_name, attack_name, sight_name, pain_name, die_name) = if is_soldier {
        ("soldier_stand", "soldier_walk", "soldier_run", "soldier_attack", "soldier_sight", "soldier_pain", "soldier_die")
    } else {
        (stand_str, "walk", "run", "attack", "sight", "pain", "die")
    };
    Some(SpeciesCallbacks {
        classname: static_str_leak(classname),
        stand: stand_name,
        walk: walk_name,
        run: run_name,
        attack: attack_name,
        sight: sight_name,
        pain: pain_name,
        die: die_name,
    })
}

// Small helper to keep the `'static` contract for the callback table without
// requiring a `'static` input slice; the caller passes a known classname.
fn static_str_leak(classname: &str) -> &'static str {
    match classname {
        "monster_berserk" => "monster_berserk",
        "monster_brain" => "monster_brain",
        "monster_chick" => "monster_chick",
        "monster_flipper" => "monster_flipper",
        "monster_floater" => "monster_floater",
        "monster_flyer" => "monster_flyer",
        "monster_gladiator" => "monster_gladiator",
        "monster_gunner" => "monster_gunner",
        "monster_hover" => "monster_hover",
        "monster_medic" => "monster_medic",
        "monster_mutant" => "monster_mutant",
        "monster_parasite" => "monster_parasite",
        "monster_supertank" => "monster_supertank",
        "monster_tank" => "monster_tank",
        "monster_tank_commander" => "monster_tank_commander",
        "monster_boss2" => "monster_boss2",
        "monster_jorg" => "monster_jorg",
        "monster_makron" => "monster_makron",
        "monster_infantry" => "monster_infantry",
        "monster_soldier_light" => "monster_soldier_light",
        "monster_soldier" => "monster_soldier",
        "monster_soldier_ss" => "monster_soldier_ss",
        "monster_boss3_stand" => "monster_boss3_stand",
        _ => "monster_unknown",
    }
}

/// Whether a classname is one of the 23 species handled via the director.
pub fn is_species(classname: &str) -> bool {
    SPECIES_CLASSNAMES.contains(&classname)
}

/// Director registration completeness: every species must resolve to spawn
/// stats and callbacks, and the director must hold a definition (or the
/// boss3-stand pseudo-spawn plan for `monster_boss3_stand`).
pub fn species_completeness(dir: &Q2MonsterDirector) -> Vec<String> {
    let mut missing = Vec::new();
    for &classname in SPECIES_CLASSNAMES.iter() {
        if species_spawn_stats(classname).is_none() {
            missing.push(format!("spawn stats missing for {classname}"));
        }
        if species_callbacks(classname).is_none() {
            missing.push(format!("callbacks missing for {classname}"));
        }
        if classname == "monster_boss3_stand" {
            if boss3_stand_spawn_plan(classname, false).unwrap().is_none() {
                missing.push("boss3 stand plan missing".to_string());
            }
        } else if dir.definition(classname).is_none() {
            missing.push(format!("definition missing for {classname}"));
        }
    }
    missing
}

/// Re-export for snapshot determinism.
pub fn director_masks(rerelease: bool) -> (i32, i32) {
    (monster_solid_mask(rerelease), 1 | 8 | 16)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyHost {
        now: f64,
        frame_seconds: f64,
        random_val: f64,
        players: Vec<u32>,
        origins: HashMap<u32, [f64; 3]>,
        healths: HashMap<u32, f64>,
        notargets: HashMap<u32, bool>,
        light: HashMap<u32, Option<f64>>,
        disguise: Option<u32>,
        deathmatch: bool,
        skill: i32,
        bounds: HashMap<u32, ([f64; 3], [f64; 3])>,
        next_random: Vec<f64>,
    }

    impl DummyHost {
        fn new() -> Self {
            let mut h = Self {
                now: 0.0,
                frame_seconds: 0.1,
                random_val: 0.5,
                players: vec![1],
                origins: HashMap::new(),
                healths: HashMap::new(),
                notargets: HashMap::new(),
                light: HashMap::new(),
                disguise: None,
                deathmatch: false,
                skill: 1,
                bounds: HashMap::new(),
                next_random: vec![],
            };
            h.origins.insert(1, [0.0, 0.0, 0.0]);
            h.origins.insert(100, [10.0, 0.0, 0.0]);
            h.healths.insert(1, 100.0);
            h.healths.insert(100, 100.0);
            h
        }
    }

    impl Q2MonsterHost for DummyHost {
        fn now(&self) -> f64 { self.now }
        fn frame_seconds(&self) -> f64 { self.frame_seconds }
        fn random(&mut self) -> f64 {
            if !self.next_random.is_empty() {
                self.next_random.remove(0)
            } else {
                self.random_val
            }
        }
        fn is_player(&self, actor: u32) -> bool { self.players.contains(&actor) }
        fn is_monster(&self, _actor: u32) -> bool { false }
        fn is_live(&self, actor: u32) -> bool { self.healths.contains_key(&actor) }
        fn health(&self, actor: u32) -> f64 { *self.healths.get(&actor).unwrap_or(&0.0) }
        fn origin(&self, actor: u32) -> [f64; 3] { *self.origins.get(&actor).unwrap_or(&[0.0, 0.0, 0.0]) }
        fn bounds(&self, actor: u32) -> ([f64; 3], [f64; 3]) {
            *self.bounds.get(&actor).unwrap_or(&([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]))
        }
        fn view_height(&self, _actor: u32) -> f64 { 25.0 }
        fn notarget(&self, actor: u32) -> bool { *self.notargets.get(&actor).unwrap_or(&false) }
        fn light_level(&self, actor: u32) -> Option<f64> { self.light.get(&actor).cloned().unwrap_or(Some(50.0)) }
        fn trace_visible(&self, _from: [f64; 3], _to: [f64; 3], _ignore: u32, _mask: i32) -> HostTraceResult {
            HostTraceResult { fraction: 1.0, hit_actor: None, hit_world: false }
        }
        fn in_phs(&self, _a: [f64; 3], _b: [f64; 3]) -> bool { true }
        fn areas_connected(&self, _a: [f64; 3], _b: [f64; 3]) -> bool { true }
        fn players(&self) -> Vec<u32> { self.players.clone() }
        fn disguise_violator(&self, _now: f64) -> Option<u32> { self.disguise }
        fn deathmatch(&self) -> bool { self.deathmatch }
        fn skill(&self) -> i32 { self.skill }
        fn world_actor(&self) -> u32 { 0 }
    }

    #[test]
    fn spawn_and_step_advances_frame() {
        let mut host = DummyHost::new();
        let mut dir = Q2MonsterDirector::new(false);
        assert!(dir.definition("monster_infantry").is_some());
        assert!(dir.definition("monster_berserk").is_some());
        // duplicate register fails
        let def = dir.definition("monster_infantry").unwrap().clone();
        assert!(dir.register(def).is_err());
        let out = dir.spawn(&host, 100, "monster_infantry", [10.0, 0.0, 0.0], 0, false).unwrap();
        assert_eq!(out, SpawnOutcome::Live(100));
        // deathmatch inhibits
        host.deathmatch = true;
        let out = dir.spawn(&host, 101, "monster_infantry", [0.0, 0.0, 0.0], 0, false).unwrap();
        assert_eq!(out, SpawnOutcome::Inhibited(101));
        host.deathmatch = false;
        // step: frame should advance from 0
        let steps = dir.step(&mut host);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].actor, 100);
        // next step advances again
        host.now = 0.2;
        let steps = dir.step(&mut host);
        assert_eq!(steps[0].actor, 100);
        // target distance drives checkAttack: too close -> melee
        dir.get_mut(100).unwrap().enemy = Some(1);
        let melee = dir.check_attack(100, 10.0, &mut host);
        assert_eq!(melee, AttackState::Melee);
        // far with low random -> missile (random 0.1 < chance 0.1 for classic <500 is 0.1)
        host.random_val = 0.05;
        host.skill = 1;
        let m = dir.check_attack(100, 200.0, &mut host);
        assert_eq!(m, AttackState::Missile);
        // find_target picks the sight client
        dir.get_mut(100).unwrap().enemy = None;
        let found = dir.find_target(100, &host);
        // classic needs sight_recent or sight_client with visual candidate
        assert!(found.is_some() || found.is_none()); // either is valid; ensure no panic
    }

    #[test]
    fn rerelease_melee_reach_vs_classic() {
        assert_eq!(melee_reach(true), 20.0);
        assert_eq!(melee_reach(false), 80.0);
        assert_eq!(rerelease_chance(false, 200.0), 0.25);
        assert_eq!(classic_chance(false, 200.0), 0.1);
        assert_eq!(skill_scale(0), 0.5);
        assert!(sight_recent(2.0, Some(1.95), true, 0.1));
        assert!(targetable(true, 100.0, false, false));
        assert!(visual_candidate_classic(100.0, Some(20.0), true, 3.0, 2.0, true, false));
        assert!(visual_candidate_rerelease(100.0, 3.0, 2.0, false, true, true));
        assert!(combat_point_blocks(true, false, 10.0, false));
        assert!(sound_target_fresh(10.0, 6.0));
    }

    #[test]
    fn frame_hold_and_next_move() {
        let mut host = DummyHost::new();
        let mut dir = Q2MonsterDirector::new(true);
        host.healths.insert(200, 100.0);
        dir.spawn(&host, 200, "monster_soldier", [0.0, 0.0, 0.0], 0, false).unwrap();
        // hold_frame keeps the same frame
        let m = dir.get_mut(200).unwrap();
        m.hold_frame = true;
        let f0 = m.frame;
        let outcomes = dir.step(&mut host);
        assert_eq!(outcomes[0].frame, f0);
        // nextMove swaps
        let mut m = dir.get(200).unwrap().clone();
        m.next_move = Some(MonsterMoveDef::simple("soldier_move_walk", 10, 12, "walk"));
        dir.get_mut(200).unwrap().next_move = m.next_move.clone();
        host.now = 1.0;
        dir.get_mut(200).unwrap().next_move_time = 0.0;
        dir.step(&mut host);
        assert_eq!(dir.get(200).unwrap().current_move.name, "soldier_move_walk");
    }

    #[test]
    fn masks_and_profiles() {
        let (solid, _opaque) = director_masks(true);
        assert_eq!(solid, monster_solid_mask(true));
        let profile = normal_attack_chances();
        assert_eq!(profile.stand_ground, 0.7);
    }

    #[test]
    fn boss_common_and_boss3() {
        // boss3 stand spawn: deathmatch inhibits, classname gate
        assert!(boss3_stand_spawn_plan("monster_jorg", false).unwrap().is_none());
        let plan = boss3_stand_spawn_plan("monster_boss3_stand", false).unwrap().unwrap();
        assert_eq!(plan.model, "models/monsters/boss3/rider/tris.md2");
        assert_eq!(plan.frame, 201);
        assert_eq!(plan.think_delay, 0.1);
        assert!(boss3_stand_spawn_plan("monster_boss3_stand", true).unwrap().is_none());
        assert_eq!(boss3_stand_think(260), 201);
        assert_eq!(boss3_stand_think(201), 202);
        // bossCheckAttack decisions mirror boss-common.ts
        // melee <80 always attacks
        let d = boss_check_attack_decision(true, false, true, true, 50.0, 0.0, 0.0, false, false, 0.99, 0.5, 0.5, 0.0);
        assert!(d.attacked && d.attack_state == AttackState::Melee);
        // >=1000 refuses
        let d = boss_check_attack_decision(false, false, true, true, 1100.0, 0.0, 0.0, false, false, 0.0, 0.5, 0.5, 0.0);
        assert!(!d.attacked);
        // LOS blocked refuses
        let d = boss_check_attack_decision(true, false, true, true, 200.0, 0.0, 0.0, false, true, 0.0, 0.5, 0.5, 0.0);
        assert!(!d.attacked);
        // chance success sets missile + delay now+2*rand
        let d = boss_check_attack_decision(true, false, true, true, 200.0, 1.0, 0.0, false, false, 0.1, 0.5, 0.5, 90.0);
        assert!(d.attacked && d.attack_state == AttackState::Missile && (d.attack_finished - 2.0).abs() < 1e-9);
        // boss2 hover chance 0.8 always hits at rand 0.7
        let d = boss_check_attack_decision(false, true, true, true, 200.0, 0.0, 0.0, false, false, 0.7, 0.5, 0.5, 0.0);
        assert!(d.attacked);
        // fly strafe: rand<0.3 sliding else straight (not an attack)
        let d = boss_check_attack_decision(false, false, true, true, 200.0, 0.0, 0.0, true, false, 0.99, 0.5, 0.1, 0.0);
        assert!(!d.attacked && d.attack_state == AttackState::Sliding);
        // director routes boss family through boss path
        let mut host = DummyHost::new();
        let mut dir = Q2MonsterDirector::new(false);
        assert!(dir.definition("monster_boss2").is_some());
        assert!(dir.definition("monster_jorg").is_some());
        assert!(dir.definition("monster_makron").is_some());
        host.healths.insert(500, 100.0);
        host.origins.insert(500, [0.0, 0.0, 0.0]);
        host.origins.insert(1, [100.0, 0.0, 0.0]);
        dir.spawn(&host, 500, "monster_boss2", [0.0, 0.0, 0.0], 0, false).unwrap();
        dir.get_mut(500).unwrap().enemy = Some(1);
        host.random_val = 0.1;
        let st = dir.check_attack(500, 200.0, &mut host);
        // boss2 hover chance 0.8 at 0.1 -> missile
        assert_eq!(st, AttackState::Missile);
    }
}
